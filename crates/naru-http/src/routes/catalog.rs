use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use naru_core::application::catalog_service::CatalogService;
use naru_core::domain::auth::Language;
use naru_core::domain::catalog::LegalDocumentKind;
use naru_core::domain::error::DomainError;

use crate::AppState;
use crate::error::ApiError;
use crate::extractors::{AuthenticatedSession, extract_request_id};

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CategoryDto {
    pub id: Uuid,
    pub name: String,
    pub sort_order: i32,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CategoryListResponse {
    pub items: Vec<CategoryDto>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ServiceDto {
    pub id: Uuid,
    pub slug: String,
    pub name: String,
    pub category_id: Uuid,
    pub kind: String,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ServiceListResponse {
    pub items: Vec<ServiceDto>,
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct LegalDocumentQuery {
    pub lang: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct LegalDocumentResponse {
    pub document: String,
    pub language: String,
    pub title: String,
    pub body_markdown: String,
}

#[utoipa::path(
    get,
    path = "/api/v1/catalog/categories",
    tag = "Catalog",
    responses(
        (status = 200, description = "카테고리 목록 조회", body = CategoryListResponse),
        (status = 401, description = "로그인 필요", body = crate::error::ErrorBody)
    )
)]
pub async fn list_categories(
    State(state): State<AppState>,
    session: AuthenticatedSession,
) -> Result<Json<CategoryListResponse>, ApiError> {
    let catalog_service = state.catalog_service.as_ref().ok_or_else(|| {
        ApiError::from_domain(
            DomainError::Internal("CatalogService가 초기화되지 않았습니다.".to_string()),
            &session.request_id,
        )
    })?;

    let items = catalog_service
        .list_categories()
        .await
        .map_err(|e| ApiError::from_domain(e, &session.request_id))?
        .into_iter()
        .map(|c| CategoryDto {
            id: c.id,
            name: c.name,
            sort_order: c.sort_order,
        })
        .collect();

    Ok(Json(CategoryListResponse { items }))
}

#[utoipa::path(
    get,
    path = "/api/v1/catalog/services",
    tag = "Catalog",
    responses(
        (status = 200, description = "이용 가능한 노출 서비스 목록 조회", body = ServiceListResponse),
        (status = 401, description = "로그인 필요", body = crate::error::ErrorBody)
    )
)]
pub async fn list_services(
    State(state): State<AppState>,
    session: AuthenticatedSession,
) -> Result<Json<ServiceListResponse>, ApiError> {
    let catalog_service = state.catalog_service.as_ref().ok_or_else(|| {
        ApiError::from_domain(
            DomainError::Internal("CatalogService가 초기화되지 않았습니다.".to_string()),
            &session.request_id,
        )
    })?;

    let items = catalog_service
        .list_visible_services()
        .await
        .map_err(|e| ApiError::from_domain(e, &session.request_id))?
        .into_iter()
        .map(|s| ServiceDto {
            id: s.id,
            slug: s.slug,
            name: s.name,
            category_id: s.category_id,
            kind: s.kind,
        })
        .collect();

    Ok(Json(ServiceListResponse { items }))
}

#[utoipa::path(
    get,
    path = "/api/v1/legal/{document}",
    tag = "Legal",
    params(
        ("document" = String, Path, description = "terms | privacy | licenses"),
        LegalDocumentQuery
    ),
    responses(
        (status = 200, description = "법적 문서 한·영 조회", body = LegalDocumentResponse),
        (status = 404, description = "문서 없음", body = crate::error::ErrorBody)
    )
)]
pub async fn get_legal_document(
    headers: HeaderMap,
    Path(document): Path<String>,
    Query(query): Query<LegalDocumentQuery>,
) -> Result<Json<LegalDocumentResponse>, ApiError> {
    let request_id = extract_request_id(&headers);
    let kind =
        LegalDocumentKind::parse(&document).map_err(|e| ApiError::from_domain(e, &request_id))?;
    let lang = match query.lang.as_deref() {
        Some(raw) => Language::parse(raw).map_err(|e| ApiError::from_domain(e, &request_id))?,
        None => Language::Ko,
    };

    let doc = CatalogService::get_legal_document(kind, lang);
    Ok(Json(LegalDocumentResponse {
        document: doc.document.to_string(),
        language: doc.language.to_string(),
        title: doc.title.to_string(),
        body_markdown: doc.body_markdown.to_string(),
    }))
}
