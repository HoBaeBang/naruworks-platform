use super::*;
use naru_core::application::docs::PageStyle;

pub(super) async fn load(
    tx: &mut Transaction<'_, Postgres>,
    access: DocumentAccess,
) -> Result<Option<PageStyle>, DomainError> {
    sqlx::query_scalar::<_, Json<PageStyle>>(
        "SELECT style FROM docs_page_styles WHERE document_id=$1 AND page_id IS NOT DISTINCT FROM $2",
    )
    .bind(access.document_id)
    .bind(access.page_id)
    .fetch_optional(&mut **tx)
    .await
    .map(|value| value.map(|v| v.0))
    .map_err(db_error)
}

pub(super) async fn save(
    tx: &mut Transaction<'_, Postgres>,
    access: DocumentAccess,
    style: &PageStyle,
) -> Result<(), DomainError> {
    if !matches!(
        style.icon.as_str(),
        "none" | "book" | "leaf" | "star" | "flag" | "bulb"
    ) || !matches!(style.cover.as_str(), "none" | "sea" | "forest" | "sunset")
        || !matches!(style.font.as_str(), "default" | "serif" | "mono")
        || !matches!(style.width.as_str(), "normal" | "narrow" | "wide")
    {
        return Err(DomainError::Unprocessable {
            code: "INVALID_PAGE_STYLE",
            message: "목록에서 아이콘, 커버, 글꼴과 본문 폭을 골라 주세요.".into(),
        });
    }
    if style.icon == "none"
        && style.cover == "none"
        && style.font == "default"
        && style.width == "normal"
    {
        sqlx::query(
            "DELETE FROM docs_page_styles WHERE document_id=$1 AND page_id IS NOT DISTINCT FROM $2",
        )
        .bind(access.document_id)
        .bind(access.page_id)
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;
    } else {
        sqlx::query(
            "INSERT INTO docs_page_styles(document_id,page_id,style) VALUES($1,$2,$3)
            ON CONFLICT(document_id,page_id) DO UPDATE SET style=excluded.style",
        )
        .bind(access.document_id)
        .bind(access.page_id)
        .bind(Json(style))
        .execute(&mut **tx)
        .await
        .map_err(db_error)?;
    }
    Ok(())
}
