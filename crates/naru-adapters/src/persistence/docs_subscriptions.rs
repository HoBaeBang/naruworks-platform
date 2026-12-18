use super::*;

// 문서 잠금을 먼저 획득한다. 구독과 무관한 댓글·본문·복원 파일 순번은 올리지 않는다.
pub(super) async fn configure(
    tx: &mut Transaction<'_, Postgres>,
    a: DocumentAccess,
    change: Option<Subscription>,
) -> Result<Subscription, DomainError> {
    let current: Option<(bool, Uuid)> = sqlx::query_as(
        "SELECT enabled,version FROM docs_page_subscriptions
         WHERE document_id=$1 AND page_id IS NOT DISTINCT FROM $2 AND member_id=$3",
    )
    .bind(a.document_id)
    .bind(a.page_id)
    .bind(a.member_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_error)?;
    let state = Subscription {
        enabled: current.is_some_and(|r| r.0),
        version: current.map(|r| r.1),
    };
    let Some(next) = change.filter(|c| c.enabled != state.enabled) else {
        return Ok(state);
    };
    if next.version != state.version {
        return Err(DomainError::Conflict {
            code: "SUBSCRIPTION_CHANGED",
            message: "다른 기기에서 바꾼 구독 상태를 확인하세요.".into(),
        });
    }
    let version=sqlx::query_scalar(
        "INSERT INTO docs_page_subscriptions(document_id,page_id,member_id,enabled) VALUES ($1,$2,$3,$4)
         ON CONFLICT(document_id,page_id,member_id) DO UPDATE SET enabled=excluded.enabled,version=excluded.version
         RETURNING version")
        .bind(a.document_id).bind(a.page_id).bind(a.member_id).bind(next.enabled)
        .fetch_one(&mut **tx).await.map_err(db_error)?;
    Ok(Subscription {
        enabled: next.enabled,
        version: Some(version),
    })
}

pub(super) async fn deliver(
    tx: &mut Transaction<'_, Postgres>,
    a: DocumentAccess,
    thread: Uuid,
    comment: Uuid,
    mentioned: Option<Uuid>,
) -> Result<(), DomainError> {
    // 세션은 댓글 작성자의 요청에서만 확인한다. 받는 사람은 오프라인이어도 현재 원문을 읽을 수 있어야 한다.
    let subscribers=sqlx::query(
        "SELECT s.member_id,s.version,s.owner_id,s.file_id,s.head_seq,t.property_id,r.source_id
         FROM docs_active_subscriptions s
         JOIN members m ON m.id=s.member_id AND m.withdrawn_at IS NULL AND NOT m.suspended AND m.purged_at IS NULL
         JOIN docs_threads t ON t.id=$3 AND t.document_id=s.document_id AND t.page_id IS NOT DISTINCT FROM s.page_id
         LEFT JOIN docs_rows r ON r.document_id=s.document_id AND r.page_id=s.page_id
         WHERE s.document_id=$1 AND s.member_id<>$2 AND s.member_id IS DISTINCT FROM $4 AND NOT t.property_deleted
         ORDER BY s.member_id FOR SHARE OF m")
        .bind(a.document_id).bind(a.member_id).bind(thread).bind(mentioned).fetch_all(&mut **tx).await.map_err(db_error)?;
    let mut versions = Vec::new();
    for s in subscribers {
        if let Some(id) = s.get::<Option<Uuid>, _>("property_id") {
            let Some(source) = s.get::<Option<Uuid>, _>("source_id") else {
                continue;
            };
            let target = DocumentAccess {
                member_id: s.get("member_id"),
                ..a
            };
            let mut head = match PgDocsRepository::authorize_locked(
                tx,
                target,
                false,
                s.get("file_id"),
                s.get("owner_id"),
                s.get("head_seq"),
            )
            .await
            {
                Ok((_, head)) => head,
                Err(DomainError::NotFound { .. }) => continue,
                Err(e) => return Err(e),
            };
            if !thread_store::fields(tx, target, &mut head, vec![source])
                .await?
                .iter()
                .any(|f| f.0 == id)
            {
                continue;
            }
        }
        versions.push(s.get::<Uuid, _>("version"));
    }
    if !versions.is_empty() {
        // 공유 회수는 문서 잠금 없이 구독 버전을 교체할 수 있다. 공유 권한 검사를 모두 끝낸 뒤
        // 같은 버전만 잠가 회수된 수신자 때문에 다른 사람의 댓글이 실패하지 않도록 한다.
        sqlx::query(
            "WITH current_subscriptions AS MATERIALIZED (
                SELECT version FROM docs_page_subscriptions
                WHERE document_id=$1 AND version=ANY($2) AND enabled
                ORDER BY version FOR KEY SHARE
            )
            INSERT INTO docs_comment_notifications(document_id,subscription,comment_id)
            SELECT $1,version,$3 FROM current_subscriptions
            ON CONFLICT(document_id,subscription,comment_id) DO NOTHING",
        )
        .bind(a.document_id)
        .bind(versions)
        .bind(comment)
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;
    }
    Ok(())
}

pub(super) async fn visible_fields(
    tx: &mut Transaction<'_, Postgres>,
    a: DocumentAccess,
    head: &mut DocumentHead,
    notice: Option<Uuid>,
) -> Result<Vec<Uuid>, DomainError> {
    let sources=sqlx::query_scalar(
        "SELECT DISTINCT r.source_id FROM docs_inbox i JOIN docs_rows r ON r.document_id=i.document_id AND r.page_id=i.page_id
         WHERE i.document_id=$1 AND i.recipient_id=$2 AND i.property_id IS NOT NULL AND ($3::uuid IS NULL OR i.id=$3)")
        .bind(a.document_id).bind(a.member_id).bind(notice).fetch_all(&mut **tx).await.map_err(db_error)?;
    Ok(thread_store::fields(tx, a, head, sources)
        .await?
        .into_iter()
        .map(|f| f.0)
        .collect())
}
