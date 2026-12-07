use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use naru_core::application::drive_service::DriveService;
use naru_core::domain::drive::TrashItemSummary;
use naru_core::domain::error::DomainError;

use crate::AppState;
use crate::error::ApiError;
use crate::extractors::{AuthenticatedSession, CsrfVerifiedSession};
use crate::routes::drive::DriveItemDto;

const DEFAULT_TRASH_LIMIT: i64 = 50;

fn require_drive_service<'a>(
    state: &'a AppState,
    request_id: &str,
) -> Result<&'a Arc<DriveService>, ApiError> {
    state.drive_service.as_ref().ok_or_else(|| {
        ApiError::from_domain(
            DomainError::Internal("DriveService가 초기화되지 않았습니다.".to_string()),
            request_id,
        )
    })
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TrashItemDto {
    pub id: Uuid,
    pub kind: String,
    pub name: String,
    pub mime_type: Option<String>,
    pub size_bytes: Option<i64>,
    pub is_litpage_doc: bool,
    pub trashed_at: DateTime<Utc>,
    pub remaining_calendar_days: i64,
    pub original_path: String,
}

impl From<TrashItemSummary> for TrashItemDto {
    fn from(t: TrashItemSummary) -> Self {
        Self {
            id: t.id,
            kind: t.kind.as_str().to_string(),
            name: t.name,
            mime_type: t.mime_type,
            size_bytes: t.size_bytes,
            is_litpage_doc: t.is_litpage_doc,
            trashed_at: t.trashed_at,
            remaining_calendar_days: t.remaining_calendar_days,
            original_path: t.original_path,
        }
    }
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TrashListResponse {
    pub items: Vec<TrashItemDto>,
    pub next_cursor: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
pub struct ListTrashQuery {
    pub cursor: Option<String>,
    pub limit: Option<i64>,
}

#[utoipa::path(
    delete,
    path = "/api/v1/drive/items/{itemId}",
    tag = "Trash",
    params(("itemId" = Uuid, Path, description = "휴지통으로 이동할 항목 ID")),
    responses(
        (status = 204, description = "단건 항목 휴지통 이동 완료"),
        (status = 403, description = "CSRF 거부", body = crate::error::ErrorBody),
        (status = 404, description = "항목 없음", body = crate::error::ErrorBody)
    )
)]
pub async fn trash_item(
    State(state): State<AppState>,
    session: CsrfVerifiedSession,
    Path(item_id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    let service = require_drive_service(&state, &session.request_id)?;
    service
        .trash_item(session.context.member.id, item_id)
        .await
        .map_err(|e| ApiError::from_domain(e, &session.request_id))?;

    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    path = "/api/v1/drive/trash",
    tag = "Trash",
    params(ListTrashQuery),
    responses(
        (status = 200, description = "휴지통 목록 조회 (Asia/Seoul 자정 경계 30일 기준 남은 일수 포함)", body = TrashListResponse),
        (status = 401, description = "로그인 필요", body = crate::error::ErrorBody)
    )
)]
pub async fn list_trash(
    State(state): State<AppState>,
    session: AuthenticatedSession,
    Query(query): Query<ListTrashQuery>,
) -> Result<Json<TrashListResponse>, ApiError> {
    let service = require_drive_service(&state, &session.request_id)?;
    let limit = query.limit.unwrap_or(DEFAULT_TRASH_LIMIT);

    let page = service
        .list_trash(session.context.member.id, query.cursor.as_deref(), limit)
        .await
        .map_err(|e| ApiError::from_domain(e, &session.request_id))?;

    Ok(Json(TrashListResponse {
        items: page.items.into_iter().map(TrashItemDto::from).collect(),
        next_cursor: page.next_cursor,
    }))
}

#[utoipa::path(
    post,
    path = "/api/v1/drive/trash/{itemId}/restore",
    tag = "Trash",
    params(("itemId" = Uuid, Path, description = "복원할 휴지통 항목 ID")),
    responses(
        (status = 200, description = "휴지통 항목 단건 복원 완료 (원폴더 소멸 시 루트 복원 및 충돌 자동 넘버링)", body = DriveItemDto),
        (status = 403, description = "CSRF 거부", body = crate::error::ErrorBody),
        (status = 404, description = "항목 없음 또는 보관 기간 만료", body = crate::error::ErrorBody)
    )
)]
pub async fn restore_trash_item(
    State(state): State<AppState>,
    session: CsrfVerifiedSession,
    Path(item_id): Path<Uuid>,
) -> Result<Json<DriveItemDto>, ApiError> {
    let service = require_drive_service(&state, &session.request_id)?;
    let restored = service
        .restore_item(session.context.member.id, item_id)
        .await
        .map_err(|e| ApiError::from_domain(e, &session.request_id))?;

    Ok(Json(DriveItemDto::from(restored)))
}
