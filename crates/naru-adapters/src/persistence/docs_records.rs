use super::*;
use chrono::{DateTime, SecondsFormat, Utc};

pub(super) fn computed(kind: &str) -> bool {
    matches!(
        kind,
        "autoNumber" | "createdBy" | "createdAt" | "editedBy" | "editedAt"
    )
}

pub(crate) async fn edit_page(
    tx: &mut Transaction<'_, Postgres>,
    access: DocumentAccess,
    seq: i64,
) -> Result<(), DomainError> {
    if let Some(page) = access.page_id {
        sqlx::query("UPDATE docs_rows SET edited_seq=$3,edited_property_id=NULL WHERE document_id=$1 AND page_id=$2")
            .bind(access.document_id).bind(page).bind(seq).execute(&mut **tx).await.map_err(db_error)?;
    }
    Ok(())
}

pub(super) fn member(name: Option<&str>, withdrawn: bool) -> String {
    if withdrawn {
        return "탈퇴 회원".into();
    }
    let name = name.unwrap_or_default().trim();
    if name.is_empty()
        || name.contains(['@', '＠'])
        || name.contains(char::is_control)
        || name.chars().filter(char::is_ascii_digit).count() >= 7
        || name
            .split_whitespace()
            .any(|part| Uuid::parse_str(part).is_ok())
    {
        return "미확인".into();
    }
    name.into()
}

// 호출자가 현재 화면에 허용한 행과 열만 조회한다. 열 삭제 시 제한도 연쇄 삭제되므로
// 공유 회원에게는 마지막 수정 열이 현재 보이는 경우에만 해당 승인 정보를 제공한다.
pub(super) async fn load(
    tx: &mut Transaction<'_, Postgres>,
    doc: Uuid,
    rows: &[Uuid],
    visible: Option<&[Uuid]>,
    columns: &[Uuid],
    index: &mut HashMap<Uuid, &mut Page>,
) -> Result<(), DomainError> {
    if columns.is_empty() {
        return Ok(());
    }
    let records = sqlx::query(
        "SELECT r.page_id,r.row_number,p.id,p.kind,c.created_at,c.seq IS NOT NULL AND c.actor_id IS NULL AS anonymous,
                COALESCE(ms.display_name,m.google_name) AS name,m.withdrawn_at IS NOT NULL AS withdrawn
         FROM docs_rows r JOIN docs_properties p USING(document_id,source_id)
         LEFT JOIN docs_changes c ON c.document_id=r.document_id AND c.seq=CASE
             WHEN p.kind IN ('createdBy','createdAt') THEN r.created_seq
             WHEN p.kind IN ('editedBy','editedAt') AND ($3::uuid[] IS NULL
                OR r.edited_property_id IS NULL OR r.edited_property_id=ANY($3)) THEN r.edited_seq END
         LEFT JOIN members m ON m.id=c.actor_id AND p.kind IN ('createdBy','editedBy')
         LEFT JOIN member_settings ms ON ms.member_id=m.id
         WHERE r.document_id=$1 AND r.id=ANY($2) AND p.id=ANY($4)")
        .bind(doc).bind(rows).bind(visible).bind(columns)
        .fetch_all(&mut **tx).await.map_err(db_error)?;
    for r in records {
        let value = match r.get::<&str, _>("kind") {
            "autoNumber" => r.get::<i64, _>("row_number").to_string(),
            "createdBy" | "editedBy" if r.get("anonymous") => "비회원".into(),
            "createdBy" | "editedBy" => member(r.get("name"), r.get("withdrawn")),
            "createdAt" | "editedAt" => r
                .get::<Option<DateTime<Utc>>, _>("created_at")
                .map(|t| t.to_rfc3339_opts(SecondsFormat::Micros, true))
                .unwrap_or_else(|| "미확인".into()),
            _ => return Err(invalid()),
        };
        index
            .get_mut(&r.get::<Uuid, _>("page_id"))
            .ok_or_else(invalid)?
            .values
            .insert(r.get("id"), PropertyValue::Text(value));
    }
    Ok(())
}
