use super::*;
use form::{Answer, Configure, Definition, Form, Prompt, Settings, Submission};
use naru_core::application::docs::{DatabaseChange, PropertyOption, PropertyValue};
use std::collections::HashSet;

fn invalid() -> DomainError {
    DomainError::Unprocessable {
        code: "INVALID_FORM",
        message: "질문과 필수 응답을 확인해 주세요.".into(),
    }
}

fn stale() -> DomainError {
    DomainError::Conflict {
        code: "FORM_CHANGED",
        message: "폼이 변경되었습니다. 다시 열어 주세요.".into(),
    }
}

async fn active_source(
    tx: &mut Transaction<'_, Postgres>,
    doc: Uuid,
    source: Uuid,
) -> Result<Uuid, DomainError> {
    let page:Uuid=sqlx::query_scalar(
        "SELECT page_id FROM docs_databases WHERE document_id=$1 AND id=$2 AND NOT structure_locked"
    )
    .bind(doc)
    .bind(source)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_error)?
    .ok_or_else(unavailable)?;
    pages::ensure_active(tx, doc, Some(page)).await?;
    Ok(page)
}

async fn load(
    tx: &mut Transaction<'_, Postgres>,
    doc: Uuid,
    source: Uuid,
) -> Result<Option<Settings>, DomainError> {
    let record=sqlx::query_as::<_,(Uuid,Option<Uuid>,Json<Definition>,Uuid,bool)>(
        "SELECT version,publication,definition,link_version,link_digest IS NOT NULL FROM docs_forms WHERE document_id=$1 AND source_id=$2"
    ).bind(doc).bind(source).fetch_optional(&mut **tx).await.map_err(db_error)?;
    Ok(record.map(
        |(version, publication, Json(definition), link_version, link_enabled)| Settings {
            link_version,
            link_enabled,
            version,
            publication,
            definition,
        },
    ))
}

// 선택지 이름·순서도 게시 당시와 같아야 한다. 편집자가 바꾼 값은 자동 공개하지 않는다.
async fn validate(
    tx: &mut Transaction<'_, Postgres>,
    doc: Uuid,
    member: Option<Uuid>,
    source: Uuid,
    definition: &Definition,
) -> Result<(), DomainError> {
    let Definition {
        title,
        description,
        questions,
    } = definition;
    pages::title(title).map_err(|_| invalid())?;
    if description.chars().count() > 2048
        || description.contains(|c: char| c.is_control() && c != '\n')
        || !(1..=100).contains(&questions.len())
    {
        return Err(invalid());
    }
    let mut seen = HashSet::new();
    let mut has_title = false;
    for q in questions {
        if !seen.insert(q.id) || pages::title(&q.label).is_err() {
            return Err(invalid());
        }
        match q.kind.as_str() {
            "title" if q.required => has_title = true,
            "number" | "text" | "checkbox" | "date" | "url" | "email" | "phone" => (),
            "select" | "multiSelect" | "status" if !q.options.is_empty() => (),
            _ => return Err(invalid()),
        }
    }
    if !has_title {
        return Err(invalid());
    }
    let fields=sqlx::query_as::<_,(Uuid,String,Json<Vec<PropertyOption>>)>(
        "SELECT p.id,p.kind,COALESCE((SELECT jsonb_agg(jsonb_build_object('id',o.id,'name',o.name,'stage',o.stage) ORDER BY o.position)
            FROM docs_property_options o WHERE o.document_id=p.document_id AND o.property_id=p.id),'[]'::jsonb)
         FROM docs_properties p
         WHERE p.document_id=$1 AND p.source_id=$2 AND p.id=ANY($3)
           AND NOT EXISTS(SELECT 1 FROM docs_column_limits c
             WHERE c.document_id=p.document_id AND c.property_id=p.id AND c.member_id=$4)"
    ).bind(doc).bind(source).bind(seen.into_iter().collect::<Vec<_>>()).bind(member)
        .fetch_all(&mut **tx).await.map_err(db_error)?;
    if questions.iter().any(|q| {
        !fields
            .iter()
            .any(|(id, kind, opts)| *id == q.id && *kind == q.kind && opts.0 == q.options)
    }) {
        return Err(stale());
    }
    Ok(())
}

impl PgDocsRepository {
    pub(super) async fn configure(
        &self,
        access: DocumentAccess,
        source: Uuid,
        update: Option<Configure>,
    ) -> Result<Option<Settings>, DomainError> {
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let (_, head) = self.authorize(&mut tx, access, update.is_some()).await?;
        if !head.is_owner {
            return Err(unavailable());
        }
        let doc = access.document_id;
        active_source(&mut tx, doc, source).await?;
        let mut current = load(&mut tx, doc, source).await?;
        if let Some(req) = update {
            if current.as_ref().map(|s| s.version) != req.version {
                return Err(stale());
            }
            if let Some(definition) = req.definition {
                validate(&mut tx, doc, Some(access.member_id), source, &definition).await?;
                sqlx::query("INSERT INTO docs_forms(document_id,source_id,definition,publication)
                    VALUES($1,$2,$3,CASE WHEN $4 THEN gen_random_uuid() END)
                    ON CONFLICT(document_id,source_id) DO UPDATE SET definition=excluded.definition,version=excluded.version,
                    link_version=excluded.link_version,link_digest=NULL,link_sealed=NULL,
                    publication=CASE WHEN $4 THEN COALESCE(docs_forms.publication,excluded.publication) END")
                    .bind(doc).bind(source).bind(Json(definition)).bind(req.publish).execute(&mut *tx).await.map_err(db_error)?;
            } else if !req.publish && current.is_some() {
                sqlx::query("UPDATE docs_forms SET publication=NULL,version=gen_random_uuid(),link_version=gen_random_uuid(),link_digest=NULL,link_sealed=NULL WHERE document_id=$1 AND source_id=$2")
                    .bind(doc).bind(source).execute(&mut *tx).await.map_err(db_error)?;
            } else {
                return Err(invalid());
            }
            current = load(&mut tx, doc, source).await?;
        }
        tx.commit().await.map_err(db_error)?;
        Ok(current)
    }

    pub(super) async fn edit_link(
        &self,
        access: DocumentAccess,
        source: Uuid,
        change: form::LinkChange,
    ) -> Result<form::LinkState, DomainError> {
        use form::LinkAction;
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let (_, head) = self.authorize(&mut tx, access, true).await?;
        if !head.is_owner {
            return Err(unavailable());
        }
        let doc = access.document_id;
        let settings = load(&mut tx, doc, source)
            .await?
            .filter(|s| s.publication.is_some())
            .ok_or_else(unavailable)?;
        if settings.version != change.version || settings.link_version != change.link_version {
            return Err(stale());
        }
        // 질문이 깨졌거나 잠금이 걸린 뒤에도 기존 공개 권한 회수는 허용한다.
        if !matches!(change.action, LinkAction::Revoke) {
            active_source(&mut tx, doc, source).await?;
            validate(
                &mut tx,
                doc,
                Some(access.member_id),
                source,
                &settings.definition,
            )
            .await?;
        }
        let (link_version, sealed) = match change.action {
            LinkAction::Copy if settings.link_enabled => sqlx::query_as(
                "SELECT link_version,link_sealed FROM docs_forms WHERE document_id=$1 AND source_id=$2")
                .bind(doc).bind(source).fetch_one(&mut *tx).await.map_err(db_error)?,
            LinkAction::Copy => return Err(unavailable()),
            action => {
                let (digest, sealed) = if let LinkAction::Issue { digest, sealed } = action {
                    (Some(digest.to_vec()), Some(sealed))
                } else {
                    (None, None)
                };
                sqlx::query_as("UPDATE docs_forms SET link_version=gen_random_uuid(),link_digest=$3,link_sealed=$4
                    WHERE document_id=$1 AND source_id=$2 RETURNING link_version,link_sealed")
                    .bind(doc).bind(source).bind(digest).bind(sealed).fetch_one(&mut *tx).await.map_err(db_error)?
            }
        };
        tx.commit().await.map_err(db_error)?;
        Ok(form::LinkState {
            link_version,
            sealed,
        })
    }

    pub(super) async fn published_link(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        digest: [u8; 32],
        write: bool,
    ) -> Result<Published, DomainError> {
        let lock = if write {
            "FOR UPDATE OF d,i"
        } else {
            "FOR SHARE OF d,i"
        };
        let (doc,file,source,head_seq,link_version):(Uuid,Uuid,Uuid,i64,Uuid)=sqlx::query_as(&format!(
            "SELECT d.id,d.file_id,f.source_id,d.head_seq,f.link_version
             FROM docs_forms f JOIN docs_documents d ON d.id=f.document_id
             JOIN drive_items i ON i.id=d.file_id
             JOIN members m ON m.id=i.owner_id
             JOIN services svc ON svc.slug='naru-docs' AND svc.kind='native' AND svc.visible
             WHERE f.link_digest=$1 AND f.publication IS NOT NULL AND d.schema_version=1
               AND i.trashed_at IS NULL AND i.kind='file' AND m.withdrawn_at IS NULL AND NOT m.suspended
             {lock} FOR SHARE OF svc,m"))
            .bind(digest.as_slice()).fetch_optional(&mut **tx).await.map_err(db_error)?.ok_or_else(unavailable)?;
        if !PgSharingRepository::is_item_active_chain_tx(tx, file).await? {
            return Err(unavailable());
        }
        // 잠금 대기 중 링크나 게시본이 바뀌면 이전 주소로 새 질문을 읽을 수 없다.
        let mut settings = load(tx, doc, source)
            .await?
            .filter(|s| s.link_enabled && s.link_version == link_version)
            .ok_or_else(unavailable)?;
        settings.version = link_version;
        let page = active_source(tx, doc, source)
            .await
            .map_err(|_| unavailable())?;
        validate(tx, doc, None, source, &settings.definition)
            .await
            .map_err(|_| unavailable())?;
        Ok(Published {
            settings,
            doc,
            actor: None,
            file,
            source,
            page,
            head_seq,
        })
    }

    pub(super) async fn published(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        session: &SessionRecord,
        publication: Uuid,
        write: bool,
    ) -> Result<Published, DomainError> {
        let (document_id, source): (Uuid, Uuid) =
            sqlx::query_as("SELECT document_id,source_id FROM docs_forms WHERE publication=$1")
                .bind(publication)
                .fetch_optional(&mut **tx)
                .await
                .map_err(db_error)?
                .ok_or_else(unavailable)?;
        let access = DocumentAccess {
            document_id,
            session_id: session.id,
            member_id: session.member_id,
            page_id: None,
        };
        let (file, owner, head_seq) = self.lock_document(tx, access, write).await?;
        // 문서 잠금을 기다리는 동안 중지·재게시될 수 있다.
        let settings = load(tx, document_id, source)
            .await?
            .filter(|s| s.publication == Some(publication))
            .ok_or_else(unavailable)?;
        let (page, row_seq): (Uuid, i64) = sqlx::query_as(
            "SELECT page_id, (SELECT COALESCE(MAX(changed_seq),0) FROM docs_row_limits
                WHERE document_id=$1 AND member_id=$4)
             FROM docs_databases
            WHERE document_id=$1 AND id=$2 AND NOT structure_locked
              AND EXISTS (SELECT 1 FROM members WHERE id=$3 AND NOT suspended)",
        )
        .bind(document_id)
        .bind(source)
        .bind(owner)
        .bind(access.member_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_error)?
        .ok_or_else(unavailable)?;
        pages::ensure_active(tx, document_id, Some(page))
            .await
            .map_err(|_| unavailable())?;
        let limits = rows::load(tx, access, row_seq).await?;
        if limits.hidden.contains(&page) || limits.read_only.contains(&page) {
            return Err(unavailable());
        }
        validate(
            tx,
            document_id,
            Some(access.member_id),
            source,
            &settings.definition,
        )
        .await
        .map_err(|_| unavailable())?;
        Ok(Published {
            settings,
            doc: document_id,
            actor: Some(access.member_id),
            file,
            source,
            page,
            head_seq,
        })
    }
}

pub(super) struct Published {
    settings: Settings,
    doc: Uuid,
    actor: Option<Uuid>,
    file: Uuid,
    source: Uuid,
    page: Uuid,
    head_seq: i64,
}

impl Published {
    pub(super) fn prompts(self) -> Form {
        let Definition {
            title,
            description,
            questions,
        } = self.settings.definition;
        Form {
            version: self.settings.version,
            title,
            description,
            questions: questions
                .into_iter()
                .map(|q| Prompt {
                    label: q.label,
                    kind: q.kind,
                    required: q.required,
                    options: q.options.into_iter().map(|o| o.name).collect(),
                })
                .collect(),
        }
    }

    pub(super) async fn accept(
        self,
        tx: &mut Transaction<'_, Postgres>,
        request: Submission,
    ) -> Result<form::SubmissionResult, DomainError> {
        let Self {
            settings,
            doc,
            actor,
            file,
            source,
            page,
            head_seq,
        } = self;

        if request.version != settings.version {
            return Err(stale());
        }
        let questions = settings.definition.questions;
        if request.request_id.is_nil() || questions.len() != request.answers.len() {
            return Err(invalid());
        }
        let hash = Sha256::digest(serde_json::to_vec(&request).map_err(|_| invalid())?);
        let mut entry = serde_json::json!({"action":"database","form":hex::encode(hash)});
        if actor.is_none() {
            entry["anonymous"] = true.into();
        }
        let operation = entry.to_string();
        let previous = if let Some(member) = actor {
            sqlx::query_scalar::<_,Option<String>>(
                "SELECT block_operation FROM docs_changes WHERE document_id=$1 AND actor_id=$2 AND change_id=$3")
                .bind(doc).bind(member).bind(request.request_id).fetch_optional(&mut **tx).await.map_err(db_error)?
        } else {
            sqlx::query_scalar::<_,Option<String>>(
                "SELECT block_operation FROM docs_changes WHERE document_id=$1 AND actor_id IS NULL AND page_id=$2 AND change_id=$3")
                .bind(doc).bind(page).bind(request.request_id).fetch_optional(&mut **tx).await.map_err(db_error)?
        };
        if let Some(previous) = previous {
            return if previous.as_ref() == Some(&operation) {
                Ok(form::SubmissionResult::Accepted)
            } else {
                Err(stale())
            };
        }
        // 문서 잠금 안에서 재전송을 먼저 판정한다. 주소를 교체해도 같은 원본의 한도를 유지한다.
        if actor.is_none() && sqlx::query_scalar::<_,bool>(
            "SELECT EXISTS(SELECT 1 FROM docs_changes WHERE document_id=$1 AND actor_id IS NULL AND page_id=$2
                AND created_at>statement_timestamp()-interval '1 minute' OFFSET 29)")
            .bind(doc).bind(page).fetch_one(&mut **tx).await.map_err(db_error)?{
            return Ok(form::SubmissionResult::Limited);
        }
        let mut title = None;
        let mut values = Vec::new();
        for (question, answer) in questions.into_iter().zip(request.answers) {
            let value = match answer {
                None if !question.required => continue,
                None => return Err(invalid()),
                Some(Answer::Text(text)) if text.trim().is_empty() => return Err(invalid()),
                Some(Answer::Text(text)) if question.kind == "title" => {
                    title = Some(text);
                    continue;
                }
                Some(Answer::Text(text)) => PropertyValue::Text(text),
                Some(Answer::Checked(false)) if question.required => return Err(invalid()),
                Some(Answer::Checked(checked)) => PropertyValue::Checked(checked),
                Some(Answer::Choices(indices)) => PropertyValue::Options(
                    indices
                        .into_iter()
                        .map(|i| question.options.get(i).map(|o| o.id).ok_or_else(invalid))
                        .collect::<Result<_, _>>()?,
                ),
            };
            values.push((question.id, value));
        }
        let title = title.ok_or_else(invalid)?;
        let seq = head_seq + 1;
        let id = Uuid::new_v4();
        let row_id = pages::insert_page(tx, doc, Some(page), id, &title, Some(source), seq)
            .await?
            .ok_or_else(invalid)?;
        // 새 행에만 한정한다. 허용한 질문의 열 제한은 validate에서 재검사했다.
        let head = DocumentHead {
            review: Default::default(),
            is_owner: false,
            can_edit: false,
            head_seq,
            rows: Default::default(),
            limited_sources: vec![source],
            column_seq: 0,
            hidden_calculations: vec![],
        };
        for (property_id, value) in values {
            properties::apply(
                tx,
                doc,
                page,
                source,
                &DatabaseChange::SetValue {
                    property_id,
                    row_id,
                    value,
                },
                actor.unwrap_or_else(Uuid::nil),
                &head,
            )
            .await?;
        }
        properties::automations::fire(tx, doc, source, seq, None, None).await?;
        properties::calculations::refresh(
            tx,
            doc,
            &BlockOperation::CreateRow {
                source_id: source,
                id,
                title,
                inline: false,
                linked: false,
            },
        )
        .await?;
        sqlx::query("INSERT INTO docs_changes(document_id,seq,actor_id,change_id,block_id,base_seq,body,body_sha256,block_operation,page_id)
            SELECT $1,$2,$3,$4,id,$5,'',$6,$7,$8 FROM docs_blocks WHERE document_id=$1 AND page_id=$8 AND position=0 AND parent_id IS NULL")
            .bind(doc).bind(seq).bind(actor).bind(request.request_id).bind(head_seq).bind(Sha256::digest([]).to_vec()).bind(operation).bind(page)
            .execute(&mut **tx).await.map_err(db_error)?;
        sqlx::query("UPDATE docs_documents SET head_seq=$2,structure_seq=$2 WHERE id=$1")
            .bind(doc)
            .bind(seq)
            .execute(&mut **tx)
            .await
            .map_err(db_error)?;
        sqlx::query("UPDATE drive_items SET updated_at=now() WHERE id=$1")
            .bind(file)
            .execute(&mut **tx)
            .await
            .map_err(db_error)?;
        Ok(form::SubmissionResult::Accepted)
    }
}
