use axum::Json;
use axum::extract::{Path, Query, Request, State};
use axum::http::{HeaderMap, header::CACHE_CONTROL};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use naru_core::application::catalog_service::CatalogService;
use naru_core::domain::auth::Language;
use naru_core::domain::catalog::LegalDocumentKind;
use naru_core::domain::error::DomainError;

use crate::AppState;
use crate::error::ApiError;
use crate::extractors::{PollingSession, extract_request_id, read_session};

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CatalogRevision {
    pub revision: Uuid,
    pub session_id: Uuid,
}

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
    #[serde(flatten)]
    pub version: CatalogRevision,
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
    #[serde(flatten)]
    pub version: CatalogRevision,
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

fn private_json(data: impl Serialize) -> Response {
    ([(CACHE_CONTROL, "private, no-store")], Json(data)).into_response()
}

fn service<'a>(state: &'a AppState, request_id: &str) -> Result<&'a CatalogService, ApiError> {
    state.catalog_service.as_deref().ok_or_else(|| {
        ApiError::from_domain(
            DomainError::Internal("CatalogService가 초기화되지 않았습니다.".to_string()),
            request_id,
        )
    })
}

#[utoipa::path(
    get,
    path = "/api/v1/catalog/revision",
    tag = "Catalog",
    responses(
        (status = 200, description = "회원 세션과 카탈로그 버전 조회", body = CatalogRevision),
        (status = 401, description = "로그인 필요", body = crate::error::ErrorBody)
    )
)]
pub async fn catalog_revision(
    State(state): State<AppState>,
    session: PollingSession,
) -> Result<Response, ApiError> {
    let revision = service(&state, &session.request_id)?
        .revision()
        .await
        .map_err(|e| ApiError::from_domain(e, &session.request_id))?;
    Ok(private_json(CatalogRevision {
        revision,
        session_id: session.context.session.id,
    }))
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct CatalogQuery {
    /// 자동 조회 시 유휴 기한을 유지한다. 직접 조회는 활동으로 기록한다.
    pub poll: Option<bool>,
}

#[utoipa::path(
    get,
    path = "/api/v1/catalog/categories",
    tag = "Catalog",
    params(CatalogQuery),
    responses(
        (status = 200, description = "카테고리 목록 조회", body = CategoryListResponse),
        (status = 401, description = "로그인 필요", body = crate::error::ErrorBody)
    )
)]
pub async fn list_categories(
    State(state): State<AppState>,
    Query(query): Query<CatalogQuery>,
    request: Request,
) -> Result<Response, ApiError> {
    let (context, request_id) = read_session(&state, request, query.poll.unwrap_or(false)).await?;
    let catalog_service = service(&state, &request_id)?;
    let (revision, items) = catalog_service
        .list_categories()
        .await
        .map_err(|e| ApiError::from_domain(e, &request_id))?;
    let items = items
        .into_iter()
        .map(|c| CategoryDto {
            id: c.id,
            name: c.name,
            sort_order: c.sort_order,
        })
        .collect();

    Ok(private_json(CategoryListResponse {
        items,
        version: CatalogRevision {
            revision,
            session_id: context.session.id,
        },
    }))
}

#[utoipa::path(
    get,
    path = "/api/v1/catalog/services",
    tag = "Catalog",
    params(CatalogQuery),
    responses(
        (status = 200, description = "이용 가능한 노출 서비스 목록 조회", body = ServiceListResponse),
        (status = 401, description = "로그인 필요", body = crate::error::ErrorBody)
    )
)]
pub async fn list_services(
    State(state): State<AppState>,
    Query(query): Query<CatalogQuery>,
    request: Request,
) -> Result<Response, ApiError> {
    let (context, request_id) = read_session(&state, request, query.poll.unwrap_or(false)).await?;
    let catalog_service = service(&state, &request_id)?;
    let (revision, items) = catalog_service
        .list_visible_services()
        .await
        .map_err(|e| ApiError::from_domain(e, &request_id))?;
    let items = items
        .into_iter()
        .map(|s| ServiceDto {
            id: s.id,
            slug: s.slug,
            name: s.name,
            category_id: s.category_id,
            kind: s.kind,
        })
        .collect();

    Ok(private_json(ServiceListResponse {
        items,
        version: CatalogRevision {
            revision,
            session_id: context.session.id,
        },
    }))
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
