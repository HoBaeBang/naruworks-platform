use super::*;
use naru_core::application::docs::{ColumnMember, DatabaseChange};

fn invalid() -> DomainError {
    DomainError::Unprocessable {
        code: "INVALID_COLUMN_ACCESS",
        message: "현재 공유 회원과 데이터베이스 속성을 확인해 주세요.".into(),
    }
}

// 소유자가 권한 창을 열 때만 현재 공유 중인 회원과 이 원본의 예외를 반환한다.
pub(super) async fn members(
    tx: &mut Transaction<'_, Postgres>,
    access: DocumentAccess,
    file: Uuid,
    source: Uuid,
    rows: bool,
) -> Result<Vec<ColumnMember>, DomainError> {
    let doc = access.document_id;
    pages::ensure_active(tx, doc, access.page_id).await?;
    sqlx::query("SELECT 1 FROM docs_databases WHERE document_id=$1 AND id=$2 AND page_id=$3")
        .bind(doc)
        .bind(source)
        .bind(access.page_id)
        .fetch_optional(&mut **tx)
        .await
        .map_err(db_error)?
        .ok_or_else(invalid)?;
    let (table, target) = if rows {
        ("docs_row_limits", "row_id")
    } else {
        ("docs_column_limits", "property_id")
    };
    let rows = sqlx::query(&format!(
        "SELECT m.id, s.role, COALESCE(ms.display_name,m.google_name,'') AS name,
                COALESCE(jsonb_object_agg(c.{target},c.mode) FILTER (WHERE c.{target} IS NOT NULL),'{{}}') AS limits
         FROM member_file_shares s JOIN members m ON m.id=s.grantee_member_id
         LEFT JOIN member_settings ms ON ms.member_id=m.id
         LEFT JOIN {table} c ON c.document_id=$2 AND c.source_id=$3 AND c.member_id=m.id
         WHERE s.file_id=$1 AND m.withdrawn_at IS NULL
         GROUP BY m.id, s.role, ms.display_name ORDER BY name, m.id",
    )).bind(file).bind(doc).bind(source).fetch_all(&mut **tx).await.map_err(db_error)?;
    Ok(rows
        .into_iter()
        .map(|row| {
            let name: String = row.get("name");
            ColumnMember {
                id: row.get("id"),
                name: if name.contains('@') || name.trim().is_empty() {
                    "회원".into()
                } else {
                    name
                },
                role: row.get("role"),
                limits: row.get::<Json<_>, _>("limits").0,
            }
        })
        .collect())
}

pub(super) async fn authorize(
    tx: &mut Transaction<'_, Postgres>,
    doc: Uuid,
    source: Uuid,
    actor: Uuid,
    change: &DatabaseChange,
    head: &DocumentHead,
) -> Result<(), DomainError> {
    use DatabaseChange::*;
    if head.is_owner {
        if let SetRowAccess {
            row_id, member_id, ..
        } = change
        {
            rows::ensure_target(tx, doc, source, *row_id, *member_id).await?;
        }
        return Ok(());
    }
    if matches!(change, SetColumnAccess { .. } | SetRowAccess { .. }) {
        return Err(pages::structure_forbidden());
    }
    if head.rows.sources.contains(&source) {
        let row_id = match change {
            RunButton { row_id, .. }
            | VerifyRow { row_id, .. }
            | CancelVerification { row_id, .. }
            | ChangeRelations { row_id, .. }
            | SetValue { row_id, .. }
            | ClearValue { row_id, .. } => row_id,
            _ => return Err(pages::structure_forbidden()),
        };
        let allowed: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM docs_rows r WHERE document_id=$1 AND source_id=$2 AND id=$3
                AND NOT EXISTS(SELECT 1 FROM docs_row_limits WHERE document_id=$1 AND source_id=$2 AND row_id=$3 AND member_id=$4))"
        ).bind(doc).bind(source).bind(row_id).bind(actor).fetch_one(&mut **tx).await.map_err(db_error)?;
        if !allowed {
            return Err(rows::forbidden());
        }
    }
    if !head.limited_sources.contains(&source) {
        return Ok(());
    }
    let property = match change {
        RunButton { property_id, .. }
        | VerifyRow { property_id, .. }
        | CancelVerification { property_id, .. }
        | ChangeRelations { property_id, .. }
        | SetValue { property_id, .. }
        | ClearValue { property_id, .. } => property_id,
        _ => return Err(pages::structure_forbidden()),
    };
    // 불허한 열과 존재하지 않는 열을 같은 응답으로 처리한다.
    let writable: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM docs_properties p
         WHERE p.document_id=$1 AND p.source_id=$2 AND p.id=$3 AND p.kind<>'title'
           AND NOT EXISTS (SELECT 1 FROM docs_column_limits c WHERE c.document_id=$1
             AND c.source_id=$2 AND c.property_id=$3 AND c.member_id=$4))",
    )
    .bind(doc)
    .bind(source)
    .bind(property)
    .bind(actor)
    .fetch_one(&mut **tx)
    .await
    .map_err(db_error)?;
    if !writable {
        return Err(DomainError::Forbidden {
            code: "COLUMN_EDIT_FORBIDDEN",
            message: "이 값을 변경할 수 없습니다.".into(),
        });
    }
    Ok(())
}

pub(super) async fn set(
    tx: &mut Transaction<'_, Postgres>,
    doc: Uuid,
    source: Uuid,
    property: Uuid,
    member: Uuid,
    mode: &str,
    seq: i64,
) -> Result<(), DomainError> {
    // 공유·속성의 현재 상태를 같은 잠금 안에서 확인한다. 제한은 공유 회수에 연쇄 삭제되지 않는다.
    let kind: String = sqlx::query_scalar(
        "SELECT p.kind FROM docs_properties p
         JOIN docs_documents d ON d.id=p.document_id
         JOIN member_file_shares s ON s.file_id=d.file_id AND s.grantee_member_id=$4
         JOIN members m ON m.id=s.grantee_member_id AND m.withdrawn_at IS NULL
         WHERE p.document_id=$1 AND p.source_id=$2 AND p.id=$3 AND p.kind<>'title'
         FOR SHARE OF s,m",
    )
    .bind(doc)
    .bind(source)
    .bind(property)
    .bind(member)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_error)?
    .ok_or_else(invalid)?;
    let result = match mode {
        "inherit" => {
            sqlx::query(
                "DELETE FROM docs_column_limits
            WHERE document_id=$1 AND source_id=$2 AND property_id=$3 AND member_id=$4",
            )
            .bind(doc)
            .bind(source)
            .bind(property)
            .bind(member)
            .execute(&mut **tx)
            .await
        }
        "readOnly" | "hidden" => {
            sqlx::query(
                "INSERT INTO docs_column_limits
             (document_id,source_id,property_id,member_id,kind,mode,changed_seq)
             VALUES ($1,$2,$3,$4,$5,$6,$7)
             ON CONFLICT(document_id,member_id,source_id,property_id)
             DO UPDATE SET mode=excluded.mode, changed_seq=excluded.changed_seq
             WHERE docs_column_limits.mode<>excluded.mode",
            )
            .bind(doc)
            .bind(source)
            .bind(property)
            .bind(member)
            .bind(kind)
            .bind(mode)
            .bind(seq)
            .execute(&mut **tx)
            .await
        }
        _ => return Err(invalid()),
    }
    .map_err(db_error)?;
    if result.rows_affected() == 0 {
        return Err(DomainError::Conflict {
            code: "COLUMN_ACCESS_UNCHANGED",
            message: "이미 적용된 열 권한입니다.".into(),
        });
    }
    Ok(())
}
