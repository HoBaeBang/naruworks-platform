use super::*;
use naru_core::application::docs::AssigneeChoice;

fn stale() -> DomainError {
    DomainError::Conflict {
        code: "COMMENT_MENTION_UNAVAILABLE",
        message: "멘션할 회원을 다시 확인하세요.".into(),
    }
}

// 이름 일치 여부 외에는 동일한 선택 검증을 쓴다. 공유를 잠근 다음 다시 선택값을 비교한다.
async fn eligible(
    tx: &mut Transaction<'_, Postgres>,
    a: DocumentAccess,
    property: Option<Uuid>,
    reply: Option<Uuid>,
    name: Option<&str>,
    choice: Option<&str>,
) -> Result<Vec<(Uuid, AssigneeChoice)>, DomainError> {
    let rows=sqlx::query(
        "SELECT c.member_id,c.label,c.choice,d.file_id,i.owner_id,d.head_seq,r.source_id
         FROM docs_comment_choices($1,$2,$3,$4,$5) c JOIN docs_documents d ON d.id=$1
         JOIN drive_items i ON i.id=d.file_id
         JOIN members m ON m.id=c.member_id AND NOT m.suspended AND m.withdrawn_at IS NULL AND m.purged_at IS NULL
         LEFT JOIN docs_rows r ON r.document_id=d.id AND r.page_id=$2
         WHERE ($6::text IS NOT NULL AND c.display_name=$6) OR ($7::text IS NOT NULL AND c.choice=$7)
         ORDER BY c.label LIMIT 10 FOR SHARE OF m")
        .bind(a.document_id).bind(a.page_id).bind(a.member_id).bind(property).bind(reply)
        .bind(name).bind(choice).fetch_all(&mut **tx).await.map_err(db_error)?;
    let mut out = Vec::new();
    for r in rows {
        let target = DocumentAccess {
            member_id: r.get("member_id"),
            ..a
        };
        let mut head = match PgDocsRepository::authorize_locked(
            tx,
            target,
            false,
            r.get("file_id"),
            r.get("owner_id"),
            r.get("head_seq"),
        )
        .await
        {
            Ok((_, head)) => head,
            Err(DomainError::NotFound { .. }) => continue,
            Err(e) => return Err(e),
        };
        if let Some(id) = property {
            let Some(source) = r.get::<Option<Uuid>, _>("source_id") else {
                continue;
            };
            if !thread_store::fields(tx, target, &mut head, vec![source])
                .await?
                .iter()
                .any(|f| f.0 == id)
            {
                continue;
            }
        }
        let candidate = AssigneeChoice {
            label: r.get("label"),
            choice: r.get("choice"),
        };
        let current = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM docs_comment_choices($1,$2,$3,$4,$5)
            WHERE member_id=$6 AND choice=$7)",
        )
        .bind(a.document_id)
        .bind(a.page_id)
        .bind(a.member_id)
        .bind(property)
        .bind(reply)
        .bind(target.member_id)
        .bind(&candidate.choice)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_error)?;
        if current {
            out.push((target.member_id, candidate));
        }
    }
    Ok(out)
}

pub(super) async fn search(
    tx: &mut Transaction<'_, Postgres>,
    a: DocumentAccess,
    property: Option<Uuid>,
    reply: Option<Uuid>,
    name: &str,
) -> Result<Vec<AssigneeChoice>, DomainError> {
    Ok(eligible(tx, a, property, reply, Some(name), None)
        .await?
        .into_iter()
        .map(|(_, member)| member)
        .collect())
}

pub(super) async fn resolve(
    tx: &mut Transaction<'_, Postgres>,
    a: DocumentAccess,
    thread: Uuid,
    reply: Option<Uuid>,
    choice: &str,
) -> Result<Uuid, DomainError> {
    let property =
        sqlx::query_scalar("SELECT property_id FROM docs_threads WHERE document_id=$1 AND id=$2")
            .bind(a.document_id)
            .bind(thread)
            .fetch_one(&mut **tx)
            .await
            .map_err(db_error)?;
    let candidates = eligible(tx, a, property, reply, None, Some(choice)).await?;
    match candidates.as_slice() {
        [(id, _)] => Ok(*id),
        _ => Err(stale()),
    }
}
