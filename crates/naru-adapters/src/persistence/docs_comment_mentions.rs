use super::*;
use naru_core::application::docs::AssigneeChoice;

fn stale() -> DomainError {
    DomainError::Conflict {
        code: "COMMENT_MENTION_UNAVAILABLE",
        message: "멘션할 회원을 다시 확인하세요.".into(),
    }
}

async fn can_receive(
    tx: &mut Transaction<'_, Postgres>,
    a: DocumentAccess,
    property: Option<Uuid>,
    r: &sqlx::postgres::PgRow,
) -> Result<bool, DomainError> {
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
        Err(DomainError::NotFound { .. }) => return Ok(false),
        Err(e) => return Err(e),
    };
    if let Some(id) = property {
        let Some(source) = r.get::<Option<Uuid>, _>("source_id") else {
            return Ok(false);
        };
        if !thread_store::fields(tx, target, &mut head, vec![source])
            .await?
            .iter()
            .any(|f| f.0 == id)
        {
            return Ok(false);
        }
    }
    Ok(true)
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
        if !can_receive(tx, a, property, &r).await? {
            continue;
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
        .bind(r.get::<Uuid, _>("member_id"))
        .bind(&candidate.choice)
        .fetch_one(&mut **tx)
        .await
        .map_err(db_error)?;
        if current {
            out.push((r.get("member_id"), candidate));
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
) -> Result<Vec<Uuid>, DomainError> {
    let property =
        sqlx::query_scalar("SELECT property_id FROM docs_threads WHERE document_id=$1 AND id=$2")
            .bind(a.document_id)
            .bind(thread)
            .fetch_one(&mut **tx)
            .await
            .map_err(db_error)?;
    if choice.starts_with("editors:") {
        let (current, people) = editors(tx, a, property, reply).await?;
        if current != choice {
            return Err(DomainError::Conflict {
                code: "EDITOR_GROUP_CHANGED",
                message: "편집자 범위가 바뀌었습니다. 다시 선택하세요.".into(),
            });
        }
        return Ok(people);
    }
    let candidates = eligible(tx, a, property, reply, None, Some(choice)).await?;
    match candidates.as_slice() {
        [(id, _)] => Ok(vec![*id]),
        _ => Err(stale()),
    }
}

// 회원 목록과 인원수는 외부에 반환하지 않는다. 전송 시 같은 회원·공유 이력을 잠그고 확인한다.
pub(super) async fn editors(
    tx: &mut Transaction<'_, Postgres>,
    a: DocumentAccess,
    property: Option<Uuid>,
    reply: Option<Uuid>,
) -> Result<(String, Vec<Uuid>), DomainError> {
    let rows=sqlx::query(
        "SELECT s.grantee_member_id AS member_id,d.file_id,i.owner_id,d.head_seq,r.source_id,d.mention_scope,
            extract(epoch FROM s.created_at)::text AS shared, extract(epoch FROM s.updated_at)::text AS modified
         FROM docs_documents d JOIN drive_items i ON i.id=d.file_id AND i.owner_id=$2
         JOIN member_file_shares s ON s.file_id=i.id AND s.role='edit' AND s.grantee_member_id<>$2
         JOIN members m ON m.id=s.grantee_member_id AND NOT m.suspended AND m.withdrawn_at IS NULL AND m.purged_at IS NULL
         LEFT JOIN docs_rows r ON r.document_id=d.id AND r.page_id=$3
         WHERE d.id=$1 AND docs_comment_page_visible(d.id,$3,m.id)
         ORDER BY m.id FOR SHARE OF m,s")
        .bind(a.document_id).bind(a.member_id).bind(a.page_id).fetch_all(&mut **tx).await.map_err(db_error)?;
    let mut people = Vec::new();
    let mut digest = Sha256::new();
    digest.update(
        serde_json::to_vec(&(a.document_id, a.member_id, a.page_id, property, reply))
            .map_err(|_| stale())?,
    );
    for row in rows {
        if property.is_some() && !can_receive(tx, a, property, &row).await? {
            continue;
        }
        let id: Uuid = row.get("member_id");
        digest.update(row.get::<Uuid, _>("mention_scope").as_bytes());
        digest.update(id.as_bytes());
        digest.update(row.get::<&str, _>("shared").as_bytes());
        digest.update(b":");
        digest.update(row.get::<&str, _>("modified").as_bytes());
        people.push(id);
    }
    if people.is_empty() {
        return Err(DomainError::Conflict {
            code: "NO_SHARED_EDITORS",
            message: "이 댓글을 읽을 수 있는 공유 편집자가 없습니다.".into(),
        });
    }
    Ok((
        format!("editors:{}", hex::encode(digest.finalize())),
        people,
    ))
}
