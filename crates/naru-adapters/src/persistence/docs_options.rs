use super::*;
use naru_core::application::docs::OptionDraft;
use std::collections::HashSet;

pub(super) fn selectable(kind: &str) -> bool {
    matches!(kind, "select" | "multiSelect" | "status")
}

// 목록에 남은 ID는 유지하고 새 항목의 ID만 발급한다. 다른 속성의 ID는 가져올 수 없다.
pub(super) async fn define(
    tx: &mut Transaction<'_, Postgres>,
    doc: Uuid,
    source: Uuid,
    property: Uuid,
    kind: &str,
    options: &[OptionDraft],
) -> Result<(), DomainError> {
    if !selectable(kind) {
        return Err(invalid());
    }
    let mut existing: HashSet<Uuid> = sqlx::query_scalar(
        "SELECT id FROM docs_property_options WHERE document_id=$1 AND source_id=$2 AND property_id=$3",
    )
    .bind(doc)
    .bind(source)
    .bind(property)
    .fetch_all(&mut **tx)
    .await
    .map_err(db_error)?
    .into_iter()
    .collect();
    let mut ids = Vec::new();
    let mut names = Vec::new();
    let mut stages = Vec::new();
    for option in options {
        let label = option.name.trim();
        let valid_stage = match kind {
            "status" => matches!(
                option.stage.as_deref(),
                Some("todo" | "inProgress" | "done")
            ),
            _ => option.stage.is_none(),
        };
        if !valid_stage
            || !(1..=80).contains(&label.chars().count())
            || option.name.contains(char::is_control)
            || option.id.is_some_and(|id| !existing.remove(&id))
        {
            return Err(invalid());
        }
        ids.push(option.id.unwrap_or_else(Uuid::new_v4));
        names.push(label);
        stages.push(option.stage.as_deref());
    }
    if !existing.is_empty() {
        // 외래 키가 보관·휴지통을 포함한 모든 행의 참조를 보호한다.
        sqlx::query("DELETE FROM docs_property_options WHERE document_id=$1 AND id=ANY($2)")
            .bind(doc)
            .bind(existing.into_iter().collect::<Vec<_>>())
            .execute(&mut **tx)
            .await
            .map_err(|e| {
                if e.as_database_error().and_then(|d| d.constraint())
                    == Some("docs_row_template_option")
                {
                    return row_templates::in_use();
                }
                if e.as_database_error().and_then(|d| d.constraint())
                    == Some("docs_automation_option")
                {
                    return automations::in_use();
                }
                if e.as_database_error().and_then(|d| d.constraint()) == Some("docs_button_option")
                {
                    return actions::in_use();
                }
                if e.as_database_error()
                    .is_some_and(|d| d.is_foreign_key_violation())
                {
                    DomainError::Conflict {
                        code: "OPTION_IN_USE",
                        message: "모든 행에서 이 선택값을 지운 뒤 삭제해 주세요.".into(),
                    }
                } else {
                    db_error(e)
                }
            })?;
    }
    // 두 항목의 이름이나 위치를 맞바꾸는 중간 상태가 아닌 최종 목록으로 중복을 판정한다.
    sqlx::query("SET CONSTRAINTS docs_option_names,docs_option_positions DEFERRED")
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;
    sqlx::query(
        "INSERT INTO docs_property_options(document_id,source_id,property_id,kind,id,name,stage,position)
         SELECT $1,$2,$3,$4,id,name,stage,ord::int-1
         FROM unnest($5::uuid[],$6::text[],$7::text[]) WITH ORDINALITY AS input(id,name,stage,ord)
         ON CONFLICT (document_id,id) DO UPDATE SET
            name=excluded.name,stage=excluded.stage,position=excluded.position",
    )
    .bind(doc)
    .bind(source)
    .bind(property)
    .bind(kind)
    .bind(ids)
    .bind(names)
    .bind(stages)
    .execute(&mut **tx)
    .await
    .map_err(entry_error)?;
    sqlx::query("SET CONSTRAINTS docs_option_names,docs_option_positions IMMEDIATE")
        .execute(&mut **tx)
        .await
        .map_err(entry_error)?;
    Ok(())
}

pub(super) async fn set(
    tx: &mut Transaction<'_, Postgres>,
    doc: Uuid,
    source: Uuid,
    property: Uuid,
    row: Uuid,
    kind: &str,
    change: &DatabaseChange,
) -> Result<bool, DomainError> {
    let selected = match change {
        DatabaseChange::ClearValue { .. } => None,
        DatabaseChange::SetValue {
            value: PropertyValue::Options(ids),
            ..
        } if !ids.is_empty() && (kind == "multiSelect" || ids.len() == 1) => Some(ids),
        _ => return Err(invalid()),
    };
    let previous: Vec<Uuid> = sqlx::query_scalar(
        "SELECT option_id FROM docs_option_values WHERE document_id=$1 AND row_id=$2 AND property_id=$3 ORDER BY option_id"
    ).bind(doc).bind(row).bind(property).fetch_all(&mut **tx).await.map_err(db_error)?;
    let mut next = selected.cloned().unwrap_or_default();
    next.sort_unstable();
    if previous == next {
        return Ok(false);
    }
    sqlx::query(
        "DELETE FROM docs_option_values WHERE document_id=$1 AND row_id=$2 AND property_id=$3",
    )
    .bind(doc)
    .bind(row)
    .bind(property)
    .execute(&mut **tx)
    .await
    .map_err(db_error)?;
    if let Some(ids) = selected {
        // 중복, 다른 속성·원본 또는 미등록 ID가 있으면 삽입 수가 달라져 전체 요청이 롤백된다.
        let result = sqlx::query(
            "INSERT INTO docs_option_values(document_id,source_id,row_id,property_id,kind,option_id)
             SELECT document_id,source_id,$4,property_id,kind,id FROM docs_property_options
             WHERE document_id=$1 AND source_id=$2 AND property_id=$3 AND id=ANY($5)",
        )
        .bind(doc)
        .bind(source)
        .bind(property)
        .bind(row)
        .bind(ids)
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;
        if result.rows_affected() != ids.len() as u64 {
            return Err(invalid());
        }
    }
    Ok(true)
}
