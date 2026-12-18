use super::*;
use naru_core::application::docs::AssigneeChoice;

pub(crate) fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.chars().count() <= 100
        && !name.contains(['@', '＠'])
        && !name.contains(char::is_control)
}

pub(crate) async fn search(
    tx: &mut Transaction<'_, Postgres>,
    access: DocumentAccess,
    head: &DocumentHead,
    row: Uuid,
    property: Uuid,
    name: Option<&str>,
) -> Result<Vec<AssigneeChoice>, DomainError> {
    let doc = access.document_id;
    let page = access.page_id.ok_or_else(invalid)?;
    let (source, target):(Uuid,Uuid) = sqlx::query_as(
        "SELECT r.source_id,r.page_id FROM docs_rows r JOIN docs_properties p USING(document_id,source_id)
         WHERE r.document_id=$1 AND r.id=$2 AND p.id=$3 AND p.kind='assignee'
           AND $4 IN (r.source_page_id,r.page_id)")
        .bind(doc).bind(row).bind(property).bind(page)
        .fetch_optional(&mut **tx).await.map_err(db_error)?.ok_or_else(invalid)?;
    let cell = DatabaseChange::ClearValue {
        property_id: property,
        row_id: row,
    };
    columns::authorize(tx, doc, source, access.member_id, &cell, head).await?;
    pages::ensure_active(tx, doc, Some(target)).await?;
    let name = name.map(str::trim);
    if name.is_some_and(|n| !valid_name(n)) {
        return Err(invalid());
    }
    let choices=sqlx::query(
        "SELECT label,choice FROM docs_assignee_choices($1,$2,$3,$4)
         WHERE CASE WHEN $5::text IS NULL THEN member_id=$6 ELSE display_name=$5 END ORDER BY label")
        .bind(doc).bind(source).bind(row).bind(property).bind(name).bind(access.member_id)
        .fetch_all(&mut **tx).await.map_err(db_error)?;
    Ok(choices
        .into_iter()
        .map(|r| AssigneeChoice {
            label: r.get("label"),
            choice: r.get("choice"),
        })
        .collect())
}

fn unavailable_choice() -> DomainError {
    DomainError::Unprocessable {
        code: "ASSIGNEE_UNAVAILABLE",
        message: "지정할 수 없습니다. 담당자를 다시 찾아 주세요.".into(),
    }
}

pub(super) async fn set(
    tx: &mut Transaction<'_, Postgres>,
    doc: Uuid,
    source: Uuid,
    row: Uuid,
    property: Uuid,
    change: &DatabaseChange,
) -> Result<bool, DomainError> {
    let choice = match change {
        DatabaseChange::ClearValue { .. } => {
            let result = sqlx::query(
                "DELETE FROM docs_assignees WHERE document_id=$1 AND row_id=$2 AND property_id=$3",
            )
            .bind(doc)
            .bind(row)
            .bind(property)
            .execute(&mut **tx)
            .await
            .map_err(db_error)?;
            return Ok(result.rows_affected() > 0);
        }
        DatabaseChange::SetValue {
            value: PropertyValue::Text(text),
            ..
        } if text.len() == 64 && text.bytes().all(|c| c.is_ascii_hexdigit()) => text,
        _ => return Err(unavailable_choice()),
    };
    // 문서와 드라이브 항목 잠금 안에서 후보 회원과 해당 공유를 잠근 뒤 유효성을 다시 확인한다.
    let member: Uuid = sqlx::query_scalar(
        "SELECT m.id FROM docs_assignee_choices($1,$2,$3,$4) a JOIN members m ON m.id=a.member_id
         WHERE a.choice=$5 FOR SHARE OF m",
    )
    .bind(doc)
    .bind(source)
    .bind(row)
    .bind(property)
    .bind(choice)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_error)?
    .ok_or_else(unavailable_choice)?;
    sqlx::query(
        "SELECT 1 FROM member_file_shares s JOIN docs_documents d ON d.file_id=s.file_id
        WHERE d.id=$1 AND s.grantee_member_id=$2 FOR SHARE OF s",
    )
    .bind(doc)
    .bind(member)
    .fetch_optional(&mut **tx)
    .await
    .map_err(db_error)?;
    let changed:bool=sqlx::query_scalar(
        "WITH candidate AS (
            SELECT member_id FROM docs_assignee_choices($1,$2,$3,$4) WHERE member_id=$5 AND choice=$6
        ), written AS (
            INSERT INTO docs_assignees(document_id,source_id,row_id,property_id,member_id)
            SELECT $1,$2,$3,$4,member_id FROM candidate
            ON CONFLICT(document_id,row_id,property_id) DO UPDATE SET member_id=excluded.member_id
            WHERE docs_assignees.member_id IS DISTINCT FROM excluded.member_id RETURNING 1
        ) SELECT EXISTS(SELECT 1 FROM written) FROM candidate")
        .bind(doc).bind(source).bind(row).bind(property).bind(member).bind(choice)
        .fetch_optional(&mut **tx).await.map_err(db_error)?.ok_or_else(unavailable_choice)?;
    Ok(changed)
}
