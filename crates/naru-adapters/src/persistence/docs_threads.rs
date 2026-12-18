use super::*;
use threads::{Action, Anchor, Comment, Selection, Thread, ThreadPage};

fn forbidden() -> DomainError {
    DomainError::Forbidden {
        code: "COMMENT_FORBIDDEN",
        message: "현재 댓글 권한을 확인하세요.".into(),
    }
}
fn conflict() -> DomainError {
    DomainError::Conflict {
        code: "THREAD_CHANGED",
        message: "최신 댓글과 해결 상태를 확인하세요.".into(),
    }
}

struct Policy {
    owner: bool,
    editor: bool,
    can_write: bool,
    seq: i64,
    visible: Vec<Uuid>,
    writable: Vec<Uuid>,
}

impl Policy {
    fn check(&self, property: Option<Uuid>) -> Result<(), DomainError> {
        if let Some(id) = property {
            if !self.visible.contains(&id) {
                return Err(unavailable());
            }
            if !self.writable.contains(&id) {
                return Err(forbidden());
            }
        }
        Ok(())
    }

    async fn row_fields(
        &mut self,
        tx: &mut Transaction<'_, Postgres>,
        a: DocumentAccess,
        head: &mut DocumentHead,
    ) -> Result<(), DomainError> {
        let Some(page) = a.page_id else { return Ok(()) };
        let source: Option<Uuid> = sqlx::query_scalar(
            "SELECT source_id FROM docs_rows WHERE document_id=$1 AND page_id=$2",
        )
        .bind(a.document_id)
        .bind(page)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_error)?;
        let Some(source) = source else { return Ok(()) };
        for (id, read_only) in fields(tx, a, head, vec![source]).await? {
            self.visible.push(id);
            if self.can_write && !read_only {
                self.writable.push(id);
            }
        }
        Ok(())
    }
}

// 댓글과 알림 모두 역방향 관계·계산 입력까지 판정한다. 알림함에서는 원본별로 한꺼번에 조회한다.
pub(super) async fn fields(
    tx: &mut Transaction<'_, Postgres>,
    a: DocumentAccess,
    head: &mut DocumentHead,
    sources: Vec<Uuid>,
) -> Result<Vec<(Uuid, bool)>, DomainError> {
    if sources.is_empty() {
        return Ok(Vec::new());
    }
    if !head.is_owner {
        properties::calculations::restrictions(tx, a, head).await?;
    }
    let mut current = pages::list(tx, a.document_id, &head.limited_sources, &head.rows).await?;
    current.retain(|p| !p.effective.inactive());
    if sources.iter().any(|s| {
        !current
            .iter()
            .any(|p| p.source_id == Some(*s) && p.title_property_id.is_some())
    }) {
        return Err(unavailable());
    }
    properties::thread_fields(
        tx,
        a.document_id,
        &mut current,
        properties::Scope::Page(a.page_id, a.member_id, head),
        sources,
    )
    .await?;
    Ok(current
        .into_iter()
        .filter(|p| p.title_property_id.is_some())
        .flat_map(|p| p.properties)
        .filter(|f| !head.hidden_calculations.contains(&f.id))
        .map(|f| (f.id, f.read_only))
        .collect())
}

impl PgDocsRepository {
    async fn thread_policy(
        &self,
        tx: &mut Transaction<'_, Postgres>,
        a: DocumentAccess,
        write: bool,
    ) -> Result<Policy, DomainError> {
        let (file, owner, seq) = self.lock_document(tx, a, write).await?;
        // 댓글 권한으로 본문 쓰기 검사를 통과시키지 않는다. 원문 읽기와 상위 행 범위를 먼저 판정한다.
        let (_, mut head) = Self::authorize_locked(tx, a, false, file, owner, seq).await?;
        let can_write =
            review_active(tx, a, &head).await? && (head.can_edit || head.review.comment);
        let mut policy = Policy {
            owner: head.is_owner,
            editor: head.can_edit,
            can_write,
            seq,
            visible: Vec::new(),
            writable: Vec::new(),
        };
        policy.row_fields(tx, a, &mut head).await?;
        Ok(policy)
    }

    async fn mention_target(
        tx: &mut Transaction<'_, Postgres>,
        a: DocumentAccess,
        policy: &Policy,
        property: Option<Uuid>,
        thread: Option<Uuid>,
    ) -> Result<Option<Uuid>, DomainError> {
        if property.is_some() && thread.is_some() {
            return Err(DomainError::Unprocessable {
                code: "INVALID_COMMENT_TARGET",
                message: "댓글 대상을 한 곳만 선택하세요.".into(),
            });
        }
        let property = if let Some(id) = thread {
            let row = sqlx::query(
                "SELECT property_id,resolved FROM docs_threads WHERE document_id=$1 AND id=$2
                AND page_id IS NOT DISTINCT FROM $3 AND NOT property_deleted",
            )
            .bind(a.document_id)
            .bind(id)
            .bind(a.page_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_error)?
            .ok_or_else(unavailable)?;
            let prop = row.get("property_id");
            policy.check(prop)?;
            if row.get("resolved") {
                return Err(conflict());
            }
            prop
        } else {
            policy.check(property)?;
            property
        };
        Ok(property)
    }

    pub(super) async fn preview_editors(
        &self,
        a: DocumentAccess,
        property: Option<Uuid>,
        thread: Option<Uuid>,
    ) -> Result<String, DomainError> {
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let policy = self.thread_policy(&mut tx, a, false).await?;
        if !policy.owner || !policy.can_write {
            return Err(forbidden());
        }
        let property = Self::mention_target(&mut tx, a, &policy, property, thread).await?;
        let (choice, _) = comment_mentions::editors(&mut tx, a, property, thread).await?;
        tx.commit().await.map_err(db_error)?;
        Ok(choice)
    }

    pub(super) async fn find_comment_members(
        &self,
        a: DocumentAccess,
        property: Option<Uuid>,
        thread: Option<Uuid>,
        name: &str,
    ) -> Result<Vec<naru_core::application::docs::AssigneeChoice>, DomainError> {
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let policy = self.thread_policy(&mut tx, a, false).await?;
        if !policy.can_write {
            return Err(forbidden());
        }
        let name = name.trim();
        if !properties::assignees::valid_name(name) {
            return Err(DomainError::Unprocessable {
                code: "INVALID_COMMENT_SEARCH",
                message: "표시 이름 전체와 댓글 대상을 확인하세요.".into(),
            });
        }
        let property = Self::mention_target(&mut tx, a, &policy, property, thread).await?;
        let items = comment_mentions::search(&mut tx, a, property, thread, name).await?;
        tx.commit().await.map_err(db_error)?;
        Ok(items)
    }

    pub(super) async fn page_threads(
        &self,
        a: DocumentAccess,
        change: Option<(Uuid, Action)>,
    ) -> Result<ThreadPage, DomainError> {
        let mut tx = self.pool.begin().await.map_err(db_error)?;
        let policy = self.thread_policy(&mut tx, a, change.is_some()).await?;
        let can_write = policy.can_write;
        let seq = policy.seq;
        if let Some((id, action)) = change {
            if !can_write {
                return Err(forbidden());
            }
            if !policy.owner
                && matches!(&action,Action::Create{mention:Some(c),..}|Action::Reply{mention:Some(c),..} if c.starts_with("editors:"))
            {
                return Err(forbidden());
            }
            action.validate()?;
            apply(&mut tx, a, id, action, &policy).await?;
        }
        let threads = load(&mut tx, a, &policy).await?;
        tx.commit().await.map_err(db_error)?;
        Ok(ThreadPage {
            can_mention_editors: policy.owner && can_write,
            head_seq: seq,
            writable_properties: policy.writable,
            can_write,
            threads,
        })
    }
}

async fn attach(
    tx: &mut Transaction<'_, Postgres>,
    a: DocumentAccess,
    thread: Uuid,
    seq: i64,
    selection: &Selection,
) -> Result<(), DomainError> {
    let body: String = sqlx::query_scalar(
        "SELECT body FROM docs_blocks WHERE document_id=$1 AND id=$2
         AND page_id IS NOT DISTINCT FROM $3 AND docs_thread_text_kind(kind)",
    )
    .bind(a.document_id)
    .bind(selection.block_id)
    .bind(a.page_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_error)?
    .ok_or_else(unavailable)?;
    let range = selection.range();
    if selection.base_seq != seq || range.selected(&body)? != selection.quote {
        return Err(DomainError::Conflict {
            code: "STALE_THREAD_SELECTION",
            message: "본문이 바뀌었습니다. 다시 선택하세요.".into(),
        });
    }
    sqlx::query(
        "UPDATE docs_threads SET anchor_block_id=$3,anchor_base_seq=$4,
         anchor_start=$5,anchor_end=$6,anchor_state='active' WHERE document_id=$1 AND id=$2",
    )
    .bind(a.document_id)
    .bind(thread)
    .bind(selection.block_id)
    .bind(seq)
    .bind(selection.start)
    .bind(selection.end)
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    Ok(())
}

fn anchor(row: &sqlx::postgres::PgRow, seq: i64) -> Option<Anchor> {
    if row.get("property_deleted") {
        return Some(Anchor::DeletedProperty);
    }
    if let Some(id) = row.get::<Option<Uuid>, _>("property_id") {
        return Some(Anchor::Property(id));
    }
    match row.get::<Option<&str>, _>("anchor_state")? {
        "deleted" => Some(Anchor::Deleted),
        "active" => {
            let Some(body) = row.get::<Option<&str>, _>("selected_body") else {
                return Some(Anchor::Deleted);
            };
            let range = TextRange {
                start: row.get("anchor_start"),
                end: row.get("anchor_end"),
            };
            let Ok(quote) = range.selected(body) else {
                return Some(Anchor::Changed);
            };
            Some(Anchor::Active(Selection {
                block_id: row.get("anchor_block_id"),
                start: range.start,
                end: range.end,
                base_seq: seq,
                quote: quote.to_string(),
            }))
        }
        _ => Some(Anchor::Changed),
    }
}

async fn apply(
    tx: &mut Transaction<'_, Postgres>,
    a: DocumentAccess,
    id: Uuid,
    action: Action,
    policy: &Policy,
) -> Result<(), DomainError> {
    let doc = a.document_id;
    let encoded = serde_json::to_vec(&(a.page_id, &action)).map_err(|_| conflict())?;
    let fingerprint = Sha256::digest(encoded).to_vec();
    let replay = is_replay(tx, a, id, &fingerprint, conflict).await?;
    let target = match &action {
        Action::Create { .. } => None,
        Action::Reply { thread, .. } | Action::Resolve { thread, .. } => Some(*thread),
        Action::React { comment, .. } => Some(
            sqlx::query_scalar(
                "SELECT thread_id FROM docs_thread_comments WHERE document_id=$1 AND id=$2",
            )
            .bind(doc)
            .bind(comment)
            .fetch_optional(&mut **tx)
            .await
            .map_err(db_error)?
            .ok_or_else(unavailable)?,
        ),
    };
    let thread = if let Some(thread) = target {
        let row = sqlx::query(
            "SELECT t.version,t.resolved,c.author_id,t.property_id FROM docs_threads t
             JOIN docs_thread_comments c ON c.document_id=t.document_id AND c.id=t.id
             WHERE t.document_id=$1 AND t.id=$2 AND t.page_id IS NOT DISTINCT FROM $3 AND NOT t.property_deleted",
        )
        .bind(doc)
        .bind(thread)
        .bind(a.page_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_error)?
        .ok_or_else(unavailable)?;
        // 재전송도 현재 행과 열을 확인한다. 해결은 작성자 권한까지 다시 확인한다.
        policy.check(row.get("property_id"))?;
        if replay && !matches!(action, Action::Resolve { .. }) {
            return Ok(());
        }
        let closed = row.get::<bool, _>("resolved");
        let next = match &action {
            Action::Resolve {
                version, resolved, ..
            } => {
                if !policy.editor && row.get::<Option<Uuid>, _>("author_id") != Some(a.member_id) {
                    return Err(forbidden());
                }
                if replay {
                    return Ok(());
                }
                if *version != row.get::<i64, _>("version") || *resolved == closed {
                    return Err(conflict());
                }
                *resolved
            }
            _ if closed => return Err(conflict()),
            _ => false,
        };
        sqlx::query(
            "UPDATE docs_threads SET version=version+1,resolved=$3 WHERE document_id=$1 AND id=$2",
        )
        .bind(doc)
        .bind(thread)
        .bind(next)
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;
        thread
    } else {
        let Action::Create { property_id, .. } = &action else {
            return Err(unavailable());
        };
        policy.check(*property_id)?;
        if replay {
            return Ok(());
        }
        let thread = Uuid::new_v4();
        sqlx::query(
            "INSERT INTO docs_threads(document_id,id,page_id,property_id) VALUES ($1,$2,$3,$4)",
        )
        .bind(doc)
        .bind(thread)
        .bind(a.page_id)
        .bind(property_id)
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;
        thread
    };
    if let Action::Create {
        anchor: Some(selection),
        ..
    } = &action
    {
        attach(tx, a, thread, policy.seq, selection).await?;
    }
    match action {
        Action::Create { text, mention, .. } | Action::Reply { text, mention, .. } => {
            let comment = if target.is_some() {
                Uuid::new_v4()
            } else {
                thread
            };
            let group = mention.as_ref().is_some_and(|c| c.starts_with("editors:"));
            let recipients = if let Some(choice) = mention {
                comment_mentions::resolve(tx, a, thread, target, &choice).await?
            } else {
                Vec::new()
            };
            sqlx::query(
                "INSERT INTO docs_thread_comments(document_id,thread_id,id,author_id,body,mentioned,editor_mention)
                 VALUES ($1,$2,$3,$4,$5,$6,$7)",
            )
            .bind(doc)
            .bind(thread)
            .bind(comment)
            .bind(a.member_id)
            .bind(text)
            .bind(!recipients.is_empty()).bind(group)
            .execute(&mut **tx)
            .await
            .map_err(db_error)?;
            if !recipients.is_empty() {
                sqlx::query("INSERT INTO docs_comment_mentions(document_id,comment_id,recipient_id,editor_mention)
                    SELECT $1,$2,unnest($3::uuid[]),$4")
                    .bind(doc).bind(comment).bind(&recipients).bind(group).execute(&mut **tx).await.map_err(db_error)?;
            }
            subscriptions::deliver(tx, a, thread, comment, &recipients).await?;
        }
        Action::React {
            comment,
            kind,
            active,
        } => {
            let sql = if active {
                "INSERT INTO docs_thread_reactions(document_id,comment_id,member_id,kind)
                 VALUES ($1,$2,$3,$4) ON CONFLICT DO NOTHING"
            } else {
                "DELETE FROM docs_thread_reactions
                 WHERE document_id=$1 AND comment_id=$2 AND member_id=$3 AND kind=$4"
            };
            sqlx::query(sql)
                .bind(doc)
                .bind(comment)
                .bind(a.member_id)
                .bind(kind)
                .execute(&mut **tx)
                .await
                .map_err(db_error)?;
        }
        Action::Resolve { .. } => {}
    }
    record_review(tx, a, id, &fingerprint).await
}

pub(super) async fn is_replay(
    tx: &mut Transaction<'_, Postgres>,
    a: DocumentAccess,
    id: Uuid,
    fingerprint: &[u8],
    on_collision: fn() -> DomainError,
) -> Result<bool, DomainError> {
    let doc = a.document_id;
    // 같은 사용자의 동일 명령은 저장 후 응답을 잃었더라도 한 번만 실행한다.
    let saved: Option<Vec<u8>> = sqlx::query_scalar(
        "SELECT fingerprint FROM docs_thread_changes
         WHERE document_id=$1 AND member_id=$2 AND change_id=$3",
    )
    .bind(doc)
    .bind(a.member_id)
    .bind(id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_error)?;
    let replay = saved.is_some();
    if saved.is_some_and(|value| value != fingerprint) {
        return Err(on_collision());
    }
    Ok(replay)
}

pub(super) async fn record_review(
    tx: &mut Transaction<'_, Postgres>,
    a: DocumentAccess,
    id: Uuid,
    fingerprint: &[u8],
) -> Result<(), DomainError> {
    let doc = a.document_id;
    sqlx::query(
        "INSERT INTO docs_thread_changes(document_id,member_id,change_id,fingerprint)
                 VALUES ($1,$2,$3,$4)",
    )
    .bind(doc)
    .bind(a.member_id)
    .bind(id)
    .bind(fingerprint)
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    sqlx::query("UPDATE docs_documents SET thread_seq=thread_seq+1 WHERE id=$1")
        .bind(doc)
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;
    Ok(())
}

async fn load(
    tx: &mut Transaction<'_, Postgres>,
    a: DocumentAccess,
    policy: &Policy,
) -> Result<Vec<Thread>, DomainError> {
    let rows = sqlx::query(
        "SELECT t.id,t.version,t.resolved,t.property_id,t.property_deleted,c.id AS comment_id,c.body,c.mentioned,c.editor_mention,
                EXISTS(SELECT 1 FROM docs_comment_mentions n WHERE n.document_id=c.document_id
                    AND n.comment_id=c.id AND n.recipient_id=$3) AS mentioned_me,
                t.anchor_state,t.anchor_block_id,t.anchor_start,t.anchor_end,b.body AS selected_body,
                CASE WHEN COALESCE(ms.display_name,m.google_name) !~* '[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}'
                     THEN COALESCE(ms.display_name,m.google_name) END AS author,
                COALESCE(c.author_id=$3,false) AS mine,
                EXTRACT(EPOCH FROM c.created_at)::bigint AS created_at,
                COALESCE((
                    SELECT jsonb_agg(stats ORDER BY stats.kind) FROM (
                        SELECT kind,count(*) AS count,bool_or(member_id=$3) AS mine
                        FROM docs_thread_reactions r
                        WHERE r.document_id=c.document_id AND r.comment_id=c.id
                        GROUP BY kind
                    ) stats
                ),'[]'::jsonb) AS reactions
         FROM docs_threads t
         JOIN docs_thread_comments c ON c.document_id=t.document_id AND c.thread_id=t.id
         LEFT JOIN docs_blocks b ON t.anchor_state='active' AND c.id=t.id
            AND b.document_id=t.document_id AND b.id=t.anchor_block_id
            AND b.page_id IS NOT DISTINCT FROM t.page_id AND docs_thread_text_kind(b.kind)
         LEFT JOIN members m ON m.id=c.author_id AND m.withdrawn_at IS NULL AND NOT m.suspended
         LEFT JOIN member_settings ms ON ms.member_id=m.id
         WHERE t.document_id=$1 AND t.page_id IS NOT DISTINCT FROM $2
           AND (NOT t.property_deleted OR $4)
           AND (t.property_id IS NULL OR t.property_id=ANY($5))
         ORDER BY t.created_at DESC,t.id,c.id<>t.id,c.created_at,c.id",
    )
    .bind(a.document_id)
    .bind(a.page_id)
    .bind(a.member_id)
    .bind(policy.owner)
    .bind(&policy.visible)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_error)?;
    let mut threads: Vec<Thread> = Vec::new();
    for row in rows {
        let id = row.get("id");
        let mine = row.get("mine");
        let comment_id = row.get("comment_id");
        if comment_id == id {
            let can_write = policy.can_write
                && !row.get::<bool, _>("property_deleted")
                && row
                    .get::<Option<Uuid>, _>("property_id")
                    .is_none_or(|id| policy.writable.contains(&id));
            threads.push(Thread {
                can_write,
                anchor: anchor(&row, policy.seq),
                id,
                version: row.get("version"),
                resolved: row.get("resolved"),
                can_resolve: can_write && (policy.editor || mine),
                comments: Vec::new(),
            });
        }
        let thread = threads
            .last_mut()
            .filter(|t| t.id == id)
            .ok_or_else(unavailable)?;
        thread.comments.push(Comment {
            id: comment_id,
            mine,
            mentioned: row.get("mentioned"),
            editor_mention: row.get("editor_mention"),
            mentioned_me: row.get("mentioned_me"),
            text: row.get("body"),
            author: row
                .get::<Option<String>, _>("author")
                .filter(|name| !name.contains(['@', '＠']) && !name.trim().is_empty()),
            created_at: row.get("created_at"),
            reactions: row.get::<Json<Vec<threads::Reaction>>, _>("reactions").0,
        });
    }
    Ok(threads)
}

// 댓글과 제안은 페이지 자신뿐 아니라 잠긴 상위 페이지와 제한된 상위 행도 따른다.
pub(super) async fn review_active(
    tx: &mut Transaction<'_, Postgres>,
    a: DocumentAccess,
    head: &DocumentHead,
) -> Result<bool, DomainError> {
    let Some(page) = a.page_id else {
        return Ok(true);
    };
    let (unavailable_page, locked) = sqlx::query_as::<_, (bool, bool)>(
        "WITH RECURSIVE path(id,parent_id,state) AS (
            SELECT id,parent_id,state FROM docs_pages WHERE document_id=$1 AND id=$2
            UNION
            SELECT p.id,p.parent_id,p.state FROM docs_pages p JOIN path c ON c.parent_id=p.id
            WHERE p.document_id=$1
        ) SELECT bool_or(state IN ('archived','trashed')),bool_or(state<>'active') FROM path",
    )
    .bind(a.document_id)
    .bind(page)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_error)?;
    if unavailable_page {
        return Err(unavailable());
    }
    Ok(!locked && !head.rows.read_only.contains(&page))
}
