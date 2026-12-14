use super::*;
use naru_core::application::docs::RowLimits;

pub(super) fn forbidden() -> DomainError {
    DomainError::Forbidden {
        code: "ROW_EDIT_FORBIDDEN",
        message: "이 행 또는 하위 페이지를 변경할 수 없습니다.".into(),
    }
}

fn invalid() -> DomainError {
    DomainError::Unprocessable {
        code: "INVALID_ROW_ACCESS",
        message: "현재 공유 회원과 데이터베이스 행을 확인해 주세요.".into(),
    }
}

// 중첩 원본의 제한이 상위 행보다 약해도 숨김이 우선한다.
// 문서 잠금을 획득한 뒤 읽어 변경 승인·재전송·첨부 조회에도 같은 범위를 사용한다.
pub(super) async fn load(
    tx: &mut Transaction<'_, Postgres>,
    access: DocumentAccess,
    seq: i64,
) -> Result<RowLimits, DomainError> {
    let mut limits = RowLimits {
        seq,
        ..Default::default()
    };
    if seq == 0 {
        return Ok(limits);
    }
    let rows = sqlx::query(
        "WITH RECURSIVE restricted(id,hidden) AS (
            SELECT r.page_id,c.mode='hidden' FROM docs_row_limits c
            JOIN docs_rows r ON r.document_id=c.document_id AND r.id=c.row_id
            WHERE c.document_id=$1 AND c.member_id=$2
            UNION
            SELECT p.id,t.hidden FROM restricted t JOIN docs_pages p ON p.parent_id=t.id
            WHERE p.document_id=$1
        )
        SELECT t.id,bool_or(t.hidden) AS hidden,r.source_id
        FROM restricted t LEFT JOIN docs_rows r ON r.document_id=$1 AND r.page_id=t.id
        GROUP BY t.id,r.source_id",
    )
    .bind(access.document_id)
    .bind(access.member_id)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_error)?;
    let mut sources = std::collections::HashSet::new();
    for row in rows {
        if let Some(source) = row.get::<Option<Uuid>, _>("source_id") {
            sources.insert(source);
        }
        if row.get("hidden") {
            limits.hidden.push(row.get("id"));
        } else {
            limits.read_only.insert(row.get("id"));
        }
    }
    limits.sources = sources.into_iter().collect();
    Ok(limits)
}

pub(super) async fn ensure_target(
    tx: &mut Transaction<'_, Postgres>,
    doc: Uuid,
    source: Uuid,
    row: Uuid,
    member: Uuid,
) -> Result<(), DomainError> {
    sqlx::query(
        "SELECT 1 FROM docs_rows r JOIN docs_documents d ON d.id=r.document_id
         JOIN member_file_shares s ON s.file_id=d.file_id AND s.grantee_member_id=$4
         JOIN members m ON m.id=s.grantee_member_id AND m.withdrawn_at IS NULL
         WHERE r.document_id=$1 AND r.source_id=$2 AND r.id=$3 FOR SHARE OF s,m",
    )
    .bind(doc)
    .bind(source)
    .bind(row)
    .bind(member)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_error)?
    .ok_or_else(invalid)?;
    Ok(())
}

// 신규 요청과 재전송 모두 같은 문서 잠금 안에서 대상 검사를 마친다.
pub(super) async fn set(
    tx: &mut Transaction<'_, Postgres>,
    doc: Uuid,
    source: Uuid,
    row: Uuid,
    member: Uuid,
    mode: &str,
    seq: i64,
) -> Result<(), DomainError> {
    let query = match mode {
        "inherit" => sqlx::query(
            "DELETE FROM docs_row_limits WHERE document_id=$1 AND source_id=$2 AND row_id=$3 AND member_id=$4"
        ).bind(doc).bind(source).bind(row).bind(member),
        "readOnly" | "hidden" => sqlx::query(
            "INSERT INTO docs_row_limits(document_id,source_id,row_id,member_id,mode,changed_seq)
             VALUES($1,$2,$3,$4,$5,$6)
             ON CONFLICT(document_id,member_id,source_id,row_id)
             DO UPDATE SET mode=excluded.mode,changed_seq=excluded.changed_seq
             WHERE docs_row_limits.mode<>excluded.mode"
        ).bind(doc).bind(source).bind(row).bind(member).bind(mode).bind(seq),
        _ => return Err(invalid()),
    };
    if query
        .execute(&mut **tx)
        .await
        .map_err(db_error)?
        .rows_affected()
        == 0
    {
        return Err(DomainError::Conflict {
            code: "ROW_ACCESS_UNCHANGED",
            message: "이미 적용된 행 권한입니다.".into(),
        });
    }
    Ok(())
}

pub(super) async fn check_replay(
    tx: &mut Transaction<'_, Postgres>,
    access: DocumentAccess,
    head: &DocumentHead,
    operation: &BlockOperation,
) -> Result<(), DomainError> {
    use BlockOperation::*;
    let target = match operation {
        CreatePage { id, .. }
        | CreateDatabase { id, .. }
        | CreateRow { id, .. }
        | SetPageState { id, .. } => Some(*id),
        MovePage { parent_id, .. } => *parent_id,
        DuplicatePage { id, .. } => Some(*id),
        RenamePage { .. } => None,
        _ => return Ok(()),
    };
    let pages = pages::list(tx, access.document_id, &head.limited_sources, &head.rows).await?;
    if let Some(id) = target {
        let target = pages.iter().find(|p| p.id == id).ok_or_else(unavailable)?;
        if target.row_read_only
            || (target.protected_branch
                && matches!(operation, SetPageState { .. } | DuplicatePage { .. }))
        {
            return Err(forbidden());
        }
    }
    if let Some(page) = pages.iter().find(|p| Some(p.id) == access.page_id)
        && ((page.rows_limited && matches!(operation, RenamePage { .. }))
            || (page.protected_branch
                && matches!(operation, MovePage { .. } | DuplicatePage { .. })))
    {
        return Err(forbidden());
    }
    Ok(())
}
