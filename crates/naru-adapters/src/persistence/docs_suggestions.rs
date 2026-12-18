use super::*;
use sqlx::Acquire;
use suggestions::{Action, Format, Page, Suggestion};
use threads::Selection;

fn conflict() -> DomainError {
    DomainError::Conflict {
        code: "SUGGESTION_CHANGED",
        message: "본문 또는 제안 상태가 변경되었습니다. 다시 확인하세요.".into(),
    }
}
struct Access {
    file: Uuid,
    head: i64,
    propose: bool,
    decide: bool,
}

impl PgDocsRepository {
    async fn suggestion_access(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        a: DocumentAccess,
        write: bool,
    ) -> Result<Access, DomainError> {
        let (file, owner, seq) = self.lock_document(tx, a, write).await?;
        let (_, head) = Self::authorize_locked(tx, a, false, file, owner, seq).await?;
        let active = thread_store::review_active(tx, a, &head).await?;
        if pages::source_for_page(tx, a.document_id, a.page_id)
            .await?
            .is_some()
        {
            return Err(unavailable());
        }
        Ok(Access {
            file,
            head: seq,
            propose: active && (head.can_edit || head.review.suggestion),
            decide: active && head.can_edit,
        })
    }

    pub(super) async fn page_suggestions(&self, a: DocumentAccess) -> Result<Page, DomainError> {
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let rights = self.suggestion_access(&mut tx, a, false).await?;
        let rows=sqlx::query(
            "SELECT s.id,s.state,s.insertion,s.format,s.block_id,s.anchor_start,s.anchor_end,b.body,
                COALESCE(ms.display_name,m.google_name) AS author,
                COALESCE(s.author_id=$3,false) AS mine,
                EXTRACT(EPOCH FROM s.created_at)::bigint AS created_at
             FROM docs_suggestions s
             LEFT JOIN docs_blocks b ON s.state='pending' AND b.document_id=s.document_id AND b.id=s.block_id
               AND b.page_id IS NOT DISTINCT FROM s.page_id AND docs_thread_text_kind(b.kind)
             LEFT JOIN members m ON m.id=s.author_id AND m.withdrawn_at IS NULL AND NOT m.suspended
             LEFT JOIN member_settings ms ON ms.member_id=m.id
             WHERE s.document_id=$1 AND s.page_id IS NOT DISTINCT FROM $2
             ORDER BY s.created_at DESC,s.id"
        ).bind(a.document_id).bind(a.page_id).bind(a.member_id).fetch_all(&mut *tx).await.map_err(db_error)?;
        let mut suggestions = Vec::new();
        for r in rows {
            let state: String = r.get("state");
            let text: Option<String> = r.get("insertion");
            let anchor = if state == "pending" {
                let body = r.get::<Option<&str>, _>("body").ok_or_else(conflict)?;
                let range = TextRange {
                    start: r.get("anchor_start"),
                    end: r.get("anchor_end"),
                };
                Some(Selection {
                    block_id: r.get("block_id"),
                    base_seq: rights.head,
                    start: range.start,
                    end: range.end,
                    quote: range.selected(body)?.to_owned(),
                })
            } else {
                None
            };
            suggestions.push(Suggestion {
                id: r.get("id"),
                insertion: text.is_some(),
                format: r.get::<Option<Json<Format>>, _>("format").map(|v| v.0),
                text: text.filter(|_| anchor.is_some()),
                anchor,
                state,
                author: r
                    .get::<Option<String>, _>("author")
                    .filter(|name| !name.contains('@') && !name.trim().is_empty()),
                mine: r.get("mine"),
                created_at: r.get("created_at"),
            });
        }
        tx.commit().await.map_err(db_error)?;
        Ok(Page {
            head_seq: rights.head,
            can_propose: rights.propose,
            can_decide: rights.decide,
            suggestions,
        })
    }

    pub(super) async fn apply_suggestion(
        &self,
        a: DocumentAccess,
        id: Uuid,
        action: Action,
    ) -> Result<(), DomainError> {
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let rights = self.suggestion_access(&mut tx, a, true).await?;
        if !rights.propose || (matches!(action, Action::Decide { .. }) && !rights.decide) {
            return Err(DomainError::Forbidden {
                code: "SUGGESTION_FORBIDDEN",
                message: "제안 또는 편집 권한을 확인하세요.".into(),
            });
        }
        action.validate()?;
        let encoded =
            serde_json::to_vec(&("suggestion", a.page_id, &action)).map_err(|_| conflict())?;
        let fingerprint = Sha256::digest(encoded);
        if !thread_store::is_replay(&mut tx, a, id, &fingerprint, conflict).await? {
            match action {
                Action::Insert { anchor, text } => {
                    create(&mut tx, a, rights.head, anchor, Some(text), None).await?
                }
                Action::Delete { anchor } => {
                    create(&mut tx, a, rights.head, anchor, None, None).await?
                }
                Action::Format { anchor, format } => {
                    create(&mut tx, a, rights.head, anchor, None, Some(format)).await?
                }
                Action::Decide {
                    suggestion,
                    base_seq,
                    accept,
                } => {
                    if rights.head != base_seq {
                        return Err(conflict());
                    }
                    decide(self, &mut tx, a, rights, suggestion, accept).await?;
                }
            }
            thread_store::record_review(&mut tx, a, id, &fingerprint).await?;
        }
        tx.commit().await.map_err(db_error)
    }
}

async fn selected_block(
    tx: &mut Transaction<'_, Postgres>,
    a: DocumentAccess,
    block: Uuid,
) -> Result<(String, Json<Vec<InlineMark>>), DomainError> {
    sqlx::query_as(
        "SELECT body,marks FROM docs_blocks WHERE document_id=$1 AND id=$2
         AND page_id IS NOT DISTINCT FROM $3 AND docs_thread_text_kind(kind)",
    )
    .bind(a.document_id)
    .bind(block)
    .bind(a.page_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_error)?
    .ok_or_else(unavailable)
}

async fn create(
    tx: &mut Transaction<'_, Postgres>,
    a: DocumentAccess,
    seq: i64,
    anchor: Selection,
    text: Option<String>,
    format: Option<Format>,
) -> Result<(), DomainError> {
    let (body, marks) = selected_block(tx, a, anchor.block_id).await?;
    if anchor.base_seq != seq || anchor.range().selected(&body)? != anchor.quote {
        return Err(conflict());
    }
    if let Some(f) = &format {
        f.check(&body, marks.0, anchor.range())?;
    } else {
        anchor
            .range()
            .splice(body, text.as_deref().unwrap_or_default())?;
    }
    sqlx::query(
        "INSERT INTO docs_suggestions(document_id,id,page_id,author_id,block_id,base_seq,anchor_start,anchor_end,insertion,format)
         VALUES ($1,gen_random_uuid(),$2,$3,$4,$5,$6,$7,$8,$9)"
    ).bind(a.document_id).bind(a.page_id).bind(a.member_id).bind(anchor.block_id).bind(seq)
    .bind(anchor.start).bind(anchor.end).bind(text).bind(format.map(Json)).execute(&mut **tx).await.map_err(db_error)?;
    Ok(())
}

async fn decide(
    repo: &PgDocsRepository,
    tx: &mut Transaction<'_, Postgres>,
    a: DocumentAccess,
    rights: Access,
    id: Uuid,
    accept: bool,
) -> Result<(), DomainError> {
    let row = sqlx::query(
        "SELECT state,block_id,anchor_start,anchor_end,insertion,format FROM docs_suggestions
         WHERE document_id=$1 AND id=$2 AND page_id IS NOT DISTINCT FROM $3 FOR UPDATE",
    )
    .bind(a.document_id)
    .bind(id)
    .bind(a.page_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_error)?
    .ok_or_else(unavailable)?;
    if row.get::<&str, _>("state") != "pending" {
        return Err(conflict());
    }
    let block_id = row.get("block_id");
    let range = TextRange {
        start: row.get("anchor_start"),
        end: row.get("anchor_end"),
    };
    let accepted = if !accept {
        None
    } else if let Some(Json(format)) = row.get::<Option<Json<Format>>, _>("format") {
        let (body, marks) = selected_block(tx, a, block_id).await?;
        format.check(&body, marks.0, range)?;
        let change = BlockChange {
            change_id: Uuid::new_v4(),
            base_seq: rights.head,
            block_id,
            operation: BlockOperation::Format {
                mark: format.mark(range),
                remove: format.remove,
            },
        };
        let nested = tx.begin().await.map_err(db_error)?;
        Some(repo.apply_structure_tx(nested, a, change).await?.seq)
    } else {
        let change = ParagraphChange {
            change_id: Uuid::new_v4(),
            block_id,
            base_seq: rights.head,
            text: row
                .get::<Option<String>, _>("insertion")
                .unwrap_or_default(),
            range: Some(range),
        };
        change.validate()?;
        let digest = Sha256::digest(change.text.as_bytes()).to_vec();
        Some(
            PgDocsRepository::save_paragraph(tx, a, rights.file, rights.head, change, digest, None)
                .await?
                .ok_or_else(resync)?,
        )
    };
    sqlx::query(
        "UPDATE docs_suggestions SET state=$3,accepted_seq=$4,anchor_start=NULL,anchor_end=NULL
         WHERE document_id=$1 AND id=$2",
    )
    .bind(a.document_id)
    .bind(id)
    .bind(if accept { "accepted" } else { "rejected" })
    .bind(accepted)
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    Ok(())
}
