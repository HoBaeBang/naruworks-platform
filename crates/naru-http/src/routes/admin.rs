use naru_core::domain::admin::VisibilityScope;
use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use naru_core::application::admin_service::AdminService;
use naru_core::domain::admin::{
    AdminAuditLogRecord, AdminCategorySummary, AdminMemberPage, AdminMemberSummary,
    AdminOpenSourceSummary, AdminServiceAssignment,
};
use naru_core::domain::error::DomainError;

use crate::AppState;
use crate::error::ApiError;
use crate::extractors::{AdminCsrfVerifiedSession, AdminSession};

const DEFAULT_AUDIT_LIMIT: i64 = 50;

fn require_admin_service<'a>(
    state: &'a AppState,
    request_id: &str,
) -> Result<&'a Arc<AdminService>, ApiError> {
    state.admin_service.as_ref().ok_or_else(|| {
        ApiError::from_domain(
            DomainError::Internal("AdminService가 초기화되지 않았습니다.".to_string()),
            request_id,
        )
    })
}

/// 회원 목록 쿼리: 20명 고정 페이지 나눔만 지원(검색·정렬 파라미터 없음, 01-SPEC.md §2.5).
#[derive(Debug, Deserialize, IntoParams)]
pub struct ListAdminMembersQuery {
    pub page: Option<i64>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminMemberDto {
    pub member_id: Uuid,
    pub effective_name: String,
    pub email: String,
    pub suspended: bool,
}

impl From<AdminMemberSummary> for AdminMemberDto {
    fn from(m: AdminMemberSummary) -> Self {
        Self {
            member_id: m.member_id,
            effective_name: m.effective_name,
            email: m.email,
            suspended: m.suspended,
        }
    }
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminMemberListResponse {
    pub page: i64,
    pub page_size: i64,
    pub total_count: i64,
    pub total_pages: i64,
    pub items: Vec<AdminMemberDto>,
}

impl From<AdminMemberPage> for AdminMemberListResponse {
    fn from(p: AdminMemberPage) -> Self {
        Self {
            page: p.page,
            page_size: p.page_size,
            total_count: p.total_count,
            total_pages: p.total_pages,
            items: p.items.into_iter().map(AdminMemberDto::from).collect(),
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SetSuspensionRequest {
    pub suspended: bool,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminOpenSourceDto {
    pub id: Uuid,
    pub slug: String,
    pub name: String,
    pub category_id: Uuid,
    pub visible: bool,
}

impl From<AdminOpenSourceSummary> for AdminOpenSourceDto {
    fn from(o: AdminOpenSourceSummary) -> Self {
        Self {
            id: o.id,
            slug: o.slug,
            name: o.name,
            category_id: o.category_id,
            visible: o.visible,
        }
    }
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminOpenSourceListResponse {
    pub items: Vec<AdminOpenSourceDto>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SetOpenSourceVisibilityRequest {
    pub visible: bool,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminCategoryDto {
    pub id: Uuid,
    pub name: String,
    pub sort_order: i32,
    pub assigned_service_count: i64,
}

impl From<AdminCategorySummary> for AdminCategoryDto {
    fn from(c: AdminCategorySummary) -> Self {
        Self {
            id: c.id,
            name: c.name,
            sort_order: c.sort_order,
            assigned_service_count: c.assigned_service_count,
        }
    }
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminCategoryListResponse {
    pub items: Vec<AdminCategoryDto>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CreateCategoryRequest {
    pub name: String,
    pub sort_order: Option<i32>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCategoryRequest {
    pub name: Option<String>,
    pub sort_order: Option<i32>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminServiceAssignmentDto {
    pub id: Uuid,
    pub slug: String,
    pub name: String,
    pub kind: String,
    pub visible: bool,
    pub category_id: Uuid,
    pub category_name: String,
}

impl From<AdminServiceAssignment> for AdminServiceAssignmentDto {
    fn from(s: AdminServiceAssignment) -> Self {
        Self {
            id: s.id,
            slug: s.slug,
            name: s.name,
            kind: s.kind,
            visible: s.visible,
            category_id: s.category_id,
            category_name: s.category_name,
        }
    }
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminServiceAssignmentListResponse {
    pub items: Vec<AdminServiceAssignmentDto>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AssignServiceCategoryRequest {
    pub category_id: Uuid,
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct ListAuditLogsQuery {
    pub limit: Option<i64>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminAuditLogDto {
    pub id: i64,
    pub actor_id: Uuid,
    pub action: String,
    pub target_type: String,
    pub target_id: Uuid,
    pub request_id: String,
    pub occurred_at: DateTime<Utc>,
}

impl From<AdminAuditLogRecord> for AdminAuditLogDto {
    fn from(r: AdminAuditLogRecord) -> Self {
        Self {
            id: r.id,
            actor_id: r.actor_id,
            action: r.action,
            target_type: r.target_type,
            target_id: r.target_id,
            request_id: r.request_id,
            occurred_at: r.occurred_at,
        }
    }
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AdminAuditLogListResponse {
    pub items: Vec<AdminAuditLogDto>,
}

#[utoipa::path(
    get,
    path = "/api/v1/admin/members",
    tag = "Admin",
    params(ListAdminMembersQuery),
    responses(
        (status = 200, description = "관리자 회원 목록 (20명 고정 페이지네이션, 검색·정렬 없음)", body = AdminMemberListResponse),
        (status = 403, description = "관리자 권한 없음", body = crate::error::ErrorBody)
    )
)]
pub async fn list_admin_members(
    State(state): State<AppState>,
    session: AdminSession,
    Query(query): Query<ListAdminMembersQuery>,
) -> Result<Json<AdminMemberListResponse>, ApiError> {
    let service = require_admin_service(&state, &session.request_id)?;
    let page = service
        .list_members(query.page.unwrap_or(1))
        .await
        .map_err(|e| ApiError::from_domain(e, &session.request_id))?;

    Ok(Json(AdminMemberListResponse::from(page)))
}

#[utoipa::path(
    put,
    path = "/api/v1/admin/members/{memberId}/suspension",
    tag = "Admin",
    params(("memberId" = Uuid, Path, description = "대상 회원 ID")),
    request_body = SetSuspensionRequest,
    responses(
        (status = 200, description = "회원 정지·해제 및 감사 기록 저장 완료", body = AdminMemberDto),
        (status = 403, description = "관리자 권한 없음 또는 CSRF 거부", body = crate::error::ErrorBody),
        (status = 404, description = "대상 회원 없음", body = crate::error::ErrorBody),
        (status = 422, description = "관리자 본인 정지 시도", body = crate::error::ErrorBody)
    )
)]
pub async fn set_member_suspension(
    State(state): State<AppState>,
    session: AdminCsrfVerifiedSession,
    Path(member_id): Path<Uuid>,
    Json(req): Json<SetSuspensionRequest>,
) -> Result<Json<AdminMemberDto>, ApiError> {
    let service = require_admin_service(&state, &session.request_id)?;
    let updated = service
        .set_member_suspension(
            session.context.member.id,
            member_id,
            req.suspended,
            &session.request_id,
        )
        .await
        .map_err(|e| ApiError::from_domain(e, &session.request_id))?;

    Ok(Json(AdminMemberDto::from(updated)))
}

#[utoipa::path(
    get,
    path = "/api/v1/admin/open-sources",
    tag = "Admin",
    responses(
        (status = 200, description = "연동 오픈소스 목록 조회", body = AdminOpenSourceListResponse),
        (status = 403, description = "관리자 권한 없음", body = crate::error::ErrorBody)
    )
)]
pub async fn list_admin_open_sources(
    State(state): State<AppState>,
    session: AdminSession,
) -> Result<Json<AdminOpenSourceListResponse>, ApiError> {
    let service = require_admin_service(&state, &session.request_id)?;
    let items = service
        .list_visibility_services(VisibilityScope::OpenSourceOnly)
        .await
        .map_err(|e| ApiError::from_domain(e, &session.request_id))?;

    Ok(Json(AdminOpenSourceListResponse {
        items: items.into_iter().map(AdminOpenSourceDto::from).collect(),
    }))
}

#[utoipa::path(
    put,
    path = "/api/v1/admin/open-sources/{serviceId}/visibility",
    tag = "Admin",
    params(("serviceId" = Uuid, Path, description = "오픈소스 서비스 ID")),
    request_body = SetOpenSourceVisibilityRequest,
    responses(
        (status = 200, description = "오픈소스 노출/숨김 전환 및 감사 기록 저장 완료", body = AdminOpenSourceDto),
        (status = 403, description = "관리자 권한 없음 또는 CSRF 거부", body = crate::error::ErrorBody),
        (status = 404, description = "오픈소스 서비스 없음", body = crate::error::ErrorBody)
    )
)]
pub async fn set_open_source_visibility(
    State(state): State<AppState>,
    session: AdminCsrfVerifiedSession,
    Path(service_id): Path<Uuid>,
    Json(req): Json<SetOpenSourceVisibilityRequest>,
) -> Result<Json<AdminOpenSourceDto>, ApiError> {
    let service = require_admin_service(&state, &session.request_id)?;
    let updated = service
        .set_service_visibility(
            VisibilityScope::OpenSourceOnly,
            session.context.member.id,
            service_id,
            req.visible,
            &session.request_id,
        )
        .await
        .map_err(|e| ApiError::from_domain(e, &session.request_id))?;

    Ok(Json(AdminOpenSourceDto::from(updated)))
}

#[utoipa::path(
    get,
    path = "/api/v1/admin/services",
    tag = "Admin",
    responses(
        (status = 200, description = "연동 관리 서비스 목록 조회", body = AdminOpenSourceListResponse),
        (status = 403, description = "관리자 권한 없음", body = crate::error::ErrorBody)
    )
)]
pub async fn list_admin_services(
    State(state): State<AppState>,
    session: AdminSession,
) -> Result<Json<AdminOpenSourceListResponse>, ApiError> {
    let service = require_admin_service(&state, &session.request_id)?;
    let items = service
        .list_visibility_services(VisibilityScope::ManagedServices)
        .await
        .map_err(|e| ApiError::from_domain(e, &session.request_id))?;

    Ok(Json(AdminOpenSourceListResponse {
        items: items.into_iter().map(AdminOpenSourceDto::from).collect(),
    }))
}

#[utoipa::path(
    put,
    path = "/api/v1/admin/services/{serviceId}/visibility",
    tag = "Admin",
    params(("serviceId" = Uuid, Path, description = "서비스 ID")),
    request_body = SetOpenSourceVisibilityRequest,
    responses(
        (status = 200, description = "관리 서비스 노출/숨김 전환 및 감사 기록 저장 완료", body = AdminOpenSourceDto),
        (status = 403, description = "관리자 권한 없음 또는 CSRF 거부", body = crate::error::ErrorBody),
        (status = 404, description = "서비스 없음", body = crate::error::ErrorBody)
    )
)]
pub async fn set_service_visibility(
    State(state): State<AppState>,
    session: AdminCsrfVerifiedSession,
    Path(service_id): Path<Uuid>,
    Json(req): Json<SetOpenSourceVisibilityRequest>,
) -> Result<Json<AdminOpenSourceDto>, ApiError> {
    let service = require_admin_service(&state, &session.request_id)?;
    let updated = service
        .set_service_visibility(
            VisibilityScope::ManagedServices,
            session.context.member.id,
            service_id,
            req.visible,
            &session.request_id,
        )
        .await
        .map_err(|e| ApiError::from_domain(e, &session.request_id))?;

    Ok(Json(AdminOpenSourceDto::from(updated)))
}

#[utoipa::path(
    get,
    path = "/api/v1/admin/categories",
    tag = "Admin",
    responses(
        (status = 200, description = "카테고리 목록 및 배정 서비스 수 조회", body = AdminCategoryListResponse),
        (status = 403, description = "관리자 권한 없음", body = crate::error::ErrorBody)
    )
)]
pub async fn list_admin_categories(
    State(state): State<AppState>,
    session: AdminSession,
) -> Result<Json<AdminCategoryListResponse>, ApiError> {
    let service = require_admin_service(&state, &session.request_id)?;
    let items = service
        .list_categories()
        .await
        .map_err(|e| ApiError::from_domain(e, &session.request_id))?;

    Ok(Json(AdminCategoryListResponse {
        items: items.into_iter().map(AdminCategoryDto::from).collect(),
    }))
}

#[utoipa::path(
    post,
    path = "/api/v1/admin/categories",
    tag = "Admin",
    request_body = CreateCategoryRequest,
    responses(
        (status = 201, description = "카테고리 추가 완료", body = AdminCategoryDto),
        (status = 403, description = "관리자 권한 없음 또는 CSRF 거부", body = crate::error::ErrorBody),
        (status = 409, description = "중복된 카테고리 이름", body = crate::error::ErrorBody),
        (status = 422, description = "카테고리 이름 길이/형식 위반", body = crate::error::ErrorBody)
    )
)]
pub async fn create_admin_category(
    State(state): State<AppState>,
    session: AdminCsrfVerifiedSession,
    Json(req): Json<CreateCategoryRequest>,
) -> Result<(StatusCode, Json<AdminCategoryDto>), ApiError> {
    let service = require_admin_service(&state, &session.request_id)?;
    let created = service
        .create_category(&req.name, req.sort_order)
        .await
        .map_err(|e| ApiError::from_domain(e, &session.request_id))?;

    Ok((StatusCode::CREATED, Json(AdminCategoryDto::from(created))))
}

#[utoipa::path(
    patch,
    path = "/api/v1/admin/categories/{categoryId}",
    tag = "Admin",
    params(("categoryId" = Uuid, Path, description = "카테고리 ID")),
    request_body = UpdateCategoryRequest,
    responses(
        (status = 200, description = "카테고리 이름/정렬 순서 수정 완료", body = AdminCategoryDto),
        (status = 403, description = "관리자 권한 없음 또는 CSRF 거부", body = crate::error::ErrorBody),
        (status = 404, description = "카테고리 없음", body = crate::error::ErrorBody),
        (status = 409, description = "중복된 카테고리 이름", body = crate::error::ErrorBody),
        (status = 422, description = "카테고리 이름 규칙 위반", body = crate::error::ErrorBody)
    )
)]
pub async fn update_admin_category(
    State(state): State<AppState>,
    session: AdminCsrfVerifiedSession,
    Path(category_id): Path<Uuid>,
    Json(req): Json<UpdateCategoryRequest>,
) -> Result<Json<AdminCategoryDto>, ApiError> {
    let service = require_admin_service(&state, &session.request_id)?;
    let updated = service
        .update_category(category_id, req.name.as_deref(), req.sort_order)
        .await
        .map_err(|e| ApiError::from_domain(e, &session.request_id))?;

    Ok(Json(AdminCategoryDto::from(updated)))
}

#[utoipa::path(
    delete,
    path = "/api/v1/admin/categories/{categoryId}",
    tag = "Admin",
    params(("categoryId" = Uuid, Path, description = "카테고리 ID")),
    responses(
        (status = 204, description = "카테고리 삭제 완료"),
        (status = 403, description = "관리자 권한 없음 또는 CSRF 거부", body = crate::error::ErrorBody),
        (status = 404, description = "카테고리 없음", body = crate::error::ErrorBody),
        (status = 409, description = "배정된 서비스가 있어 삭제 차단", body = crate::error::ErrorBody)
    )
)]
pub async fn delete_admin_category(
    State(state): State<AppState>,
    session: AdminCsrfVerifiedSession,
    Path(category_id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    let service = require_admin_service(&state, &session.request_id)?;
    service
        .delete_category(category_id)
        .await
        .map_err(|e| ApiError::from_domain(e, &session.request_id))?;

    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    path = "/api/v1/admin/service-assignments",
    tag = "Admin",
    responses(
        (status = 200, description = "전체 서비스 카테고리 배정 현황 조회", body = AdminServiceAssignmentListResponse),
        (status = 403, description = "관리자 권한 없음", body = crate::error::ErrorBody)
    )
)]
pub async fn list_service_assignments(
    State(state): State<AppState>,
    session: AdminSession,
) -> Result<Json<AdminServiceAssignmentListResponse>, ApiError> {
    let service = require_admin_service(&state, &session.request_id)?;
    let items = service
        .list_service_assignments()
        .await
        .map_err(|e| ApiError::from_domain(e, &session.request_id))?;

    Ok(Json(AdminServiceAssignmentListResponse {
        items: items
            .into_iter()
            .map(AdminServiceAssignmentDto::from)
            .collect(),
    }))
}

#[utoipa::path(
    put,
    path = "/api/v1/admin/services/{serviceId}/category",
    tag = "Admin",
    params(("serviceId" = Uuid, Path, description = "서비스 ID")),
    request_body = AssignServiceCategoryRequest,
    responses(
        (status = 200, description = "서비스 카테고리 배정 변경 완료", body = AdminServiceAssignmentDto),
        (status = 403, description = "관리자 권한 없음 또는 CSRF 거부", body = crate::error::ErrorBody),
        (status = 404, description = "서비스 또는 대상 카테고리 없음", body = crate::error::ErrorBody)
    )
)]
pub async fn assign_service_category(
    State(state): State<AppState>,
    session: AdminCsrfVerifiedSession,
    Path(service_id): Path<Uuid>,
    Json(req): Json<AssignServiceCategoryRequest>,
) -> Result<Json<AdminServiceAssignmentDto>, ApiError> {
    let service = require_admin_service(&state, &session.request_id)?;
    let updated = service
        .assign_service_category(service_id, req.category_id)
        .await
        .map_err(|e| ApiError::from_domain(e, &session.request_id))?;

    Ok(Json(AdminServiceAssignmentDto::from(updated)))
}

#[utoipa::path(
    get,
    path = "/api/v1/admin/audit-logs",
    tag = "Admin",
    params(ListAuditLogsQuery),
    responses(
        (status = 200, description = "관리자 감사 기록 최신순 조회", body = AdminAuditLogListResponse),
        (status = 403, description = "관리자 권한 없음", body = crate::error::ErrorBody)
    )
)]
pub async fn list_admin_audit_logs(
    State(state): State<AppState>,
    session: AdminSession,
    Query(query): Query<ListAuditLogsQuery>,
) -> Result<Json<AdminAuditLogListResponse>, ApiError> {
    let service = require_admin_service(&state, &session.request_id)?;
    let items = service
        .list_audit_logs(query.limit.unwrap_or(DEFAULT_AUDIT_LIMIT))
        .await
        .map_err(|e| ApiError::from_domain(e, &session.request_id))?;

    Ok(Json(AdminAuditLogListResponse {
        items: items.into_iter().map(AdminAuditLogDto::from).collect(),
    }))
}
