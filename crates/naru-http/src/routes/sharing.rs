use std::sync::Arc;

use axum::Json;
use axum::body::Body;
use axum::extract::{Path, Query, Request, State};
use axum::http::header::{
    CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_TYPE, X_CONTENT_TYPE_OPTIONS,
};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use base64::{Engine, engine::general_purpose::STANDARD};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use naru_core::application::sharing_service::SharingService;
use naru_core::domain::error::DomainError;
use naru_core::domain::sharing::{
    EditableFileContent, FileRevisionSummary, MemberFileShareRecord, PublicLinkAccessInfo,
    PublicLinkConfig, SaveRevisionOutcome, ScreenPreview, ScreenViewPayload, ShareRecipientInfo,
    ShareRole, SharedWithMeItem,
};

use crate::AppState;
use crate::error::ApiError;
use crate::extractors::{
    AuthenticatedSession, CsrfVerifiedSession, PollingSession, extract_request_id, read_session,
};
use crate::routes::drive::{DriveItemDto, build_content_disposition};

const DEFAULT_SHARED_LIMIT: i64 = 50;

fn require_sharing_service<'a>(
    state: &'a AppState,
    request_id: &str,
) -> Result<&'a Arc<SharingService>, ApiError> {
    state.sharing_service.as_ref().ok_or_else(|| {
        ApiError::from_domain(
            DomainError::Internal("SharingService가 초기화되지 않았습니다.".to_string()),
            request_id,
        )
    })
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct LookupRecipientRequest {
    pub email: String,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ShareRecipientDto {
    pub member_id: Uuid,
    pub effective_name: String,
    pub email: String,
    pub photo_url: Option<String>,
}

impl From<ShareRecipientInfo> for ShareRecipientDto {
    fn from(info: ShareRecipientInfo) -> Self {
        Self {
            member_id: info.member_id,
            effective_name: info.effective_name,
            email: info.email,
            photo_url: info.photo_url,
        }
    }
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct MemberShareDto {
    pub file_id: Uuid,
    pub member_id: Uuid,
    pub effective_name: String,
    pub email: String,
    pub photo_url: Option<String>,
    pub role: String,
    pub download_allowed: bool,
    /// 나루닥스 보기 회원에게 따로 부여한 댓글 권한
    pub comment_allowed: bool,
    /// 나루닥스 보기 회원에게 따로 부여한 제안 권한
    pub suggestion_allowed: bool,
    pub updated_at: DateTime<Utc>,
}

impl From<MemberFileShareRecord> for MemberShareDto {
    fn from(r: MemberFileShareRecord) -> Self {
        Self {
            file_id: r.file_id,
            member_id: r.grantee_member_id,
            effective_name: r.effective_name,
            email: r.email,
            photo_url: r.photo_url,
            role: r.role.as_str().to_string(),
            download_allowed: r.download_allowed,
            comment_allowed: r.review.comment,
            suggestion_allowed: r.review.suggestion,
            updated_at: r.updated_at,
        }
    }
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct MemberShareListResponse {
    pub items: Vec<MemberShareDto>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UpsertShareRequest {
    pub role: String,
    pub download_allowed: Option<bool>,
    /// 나루닥스 보기·다운로드 허용 시에만 설정할 수 있다. 생략하면 해제한다.
    #[serde(default)]
    pub comment_allowed: bool,
    /// 댓글과 독립적이다. 생략하면 해제한다.
    #[serde(default)]
    pub suggestion_allowed: bool,
}

#[derive(Debug, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
pub struct ListSharedWithMeQuery {
    /// 열린 공유 파일의 권한을 자동 재확인할 때만 true. 유휴 기한은 연장하지 않는다.
    pub poll: Option<bool>,
    pub cursor: Option<String>,
    pub limit: Option<i64>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SharedWithMeItemDto {
    pub retained_view: bool,
    pub document_id: Option<Uuid>,
    pub file_id: Uuid,
    pub name: String,
    pub mime_type: String,
    pub size_bytes: i64,
    pub is_litpage_doc: bool,
    pub thumbnail_status: String,
    pub owner_name: String,
    pub owner_email: String,
    pub role: String,
    pub effective_role: String,
    pub download_allowed: bool,
    pub can_edit: bool,
    pub updated_at: DateTime<Utc>,
}

impl From<SharedWithMeItem> for SharedWithMeItemDto {
    fn from(i: SharedWithMeItem) -> Self {
        Self {
            retained_view: i.retained_view,
            file_id: i.file_id,
            name: i.name,
            mime_type: i.mime_type,
            size_bytes: i.size_bytes,
            document_id: i.document_id,
            is_litpage_doc: i.is_litpage_doc,
            thumbnail_status: i.thumbnail_status,
            owner_name: i.owner_name,
            owner_email: i.owner_email,
            role: i.role.as_str().to_string(),
            effective_role: i.effective_role.as_str().to_string(),
            download_allowed: i.download_allowed,
            can_edit: i.can_edit,
            updated_at: i.updated_at,
        }
    }
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SharedWithMeListResponse {
    pub items: Vec<SharedWithMeItemDto>,
    pub next_cursor: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct EditContentResponse {
    pub file_id: Uuid,
    pub name: String,
    pub mime_type: String,
    pub current_revision_id: Uuid,
    pub revision_no: i32,
    pub size_bytes: i64,
    pub sha256: String,
    pub content_text: String,
    pub updated_at: DateTime<Utc>,
}

impl From<EditableFileContent> for EditContentResponse {
    fn from(c: EditableFileContent) -> Self {
        Self {
            file_id: c.file_id,
            name: c.name,
            mime_type: c.mime_type,
            current_revision_id: c.current_revision_id,
            revision_no: c.revision_no,
            size_bytes: c.size_bytes,
            sha256: c.sha256,
            content_text: c.content_text,
            updated_at: c.updated_at,
        }
    }
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FileRevisionDto {
    pub id: Uuid,
    pub revision_no: i32,
    pub size_bytes: i64,
    pub sha256: String,
    pub created_by: Option<Uuid>,
    pub created_at: DateTime<Utc>,
}

impl From<FileRevisionSummary> for FileRevisionDto {
    fn from(r: FileRevisionSummary) -> Self {
        Self {
            id: r.id,
            revision_no: r.revision_no,
            size_bytes: r.size_bytes,
            sha256: r.sha256,
            created_by: r.created_by,
            created_at: r.created_at,
        }
    }
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FileRevisionListResponse {
    pub items: Vec<FileRevisionDto>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SaveRevisionRequest {
    pub expected_revision_id: Uuid,
    pub content_text: String,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SaveRevisionResponse {
    pub outcome: String,
    pub file: DriveItemDto,
    pub revision_id: Uuid,
    pub revision_no: i32,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PreviewQuery {
    /// PDF 쪽 번호(1부터 시작, 기본값 1)
    pub page: Option<i32>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ScreenViewResponse {
    pub file_id: Uuid,
    pub name: String,
    pub mime_type: String,
    pub size_bytes: i64,
    pub render_mode: String,
    pub download_allowed: bool,
    pub preview_text: Option<String>,
    /// 원본과 별도로 변환한 WebP 또는 PNG 데이터 URL
    pub preview_data_url: Option<String>,
    pub page: Option<i32>,
    pub truncated: bool,
    pub notice: Option<String>,
}

impl From<ScreenViewPayload> for ScreenViewResponse {
    fn from(p: ScreenViewPayload) -> Self {
        let mut response = Self {
            file_id: p.file_id,
            name: p.name,
            mime_type: p.mime_type,
            size_bytes: p.size_bytes,
            render_mode: "metadata_only".into(),
            download_allowed: p.download_allowed,
            preview_text: None,
            preview_data_url: None,
            page: None,
            truncated: false,
            notice: (!p.download_allowed)
                .then(|| "화면 보기 전용 파일입니다. 원본 다운로드는 제한되어 있습니다.".into()),
        };
        match p.preview {
            ScreenPreview::Text { text, truncated } => {
                response.render_mode = "text_preview".into();
                response.preview_text = Some(text);
                response.truncated = truncated;
            }
            ScreenPreview::ImageWebp(webp) => {
                response.render_mode = "image_preview".into();
                response.preview_data_url =
                    Some(format!("data:image/webp;base64,{}", STANDARD.encode(webp)));
            }
            ScreenPreview::PdfPng { page, png } => {
                response.render_mode = "pdf_preview".into();
                response.preview_data_url =
                    Some(format!("data:image/png;base64,{}", STANDARD.encode(png)));
                response.page = Some(page);
            }
            ScreenPreview::MetadataOnly => {}
        }
        response
    }
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PublicLinkConfigDto {
    pub file_id: Uuid,
    pub exists: bool,
    pub enabled: bool,
    pub download_allowed: bool,
    pub link_key: Option<String>,
    pub updated_at: Option<DateTime<Utc>>,
}

impl PublicLinkConfigDto {
    fn from_opt(file_id: Uuid, opt: Option<PublicLinkConfig>) -> Self {
        match opt {
            Some(c) => Self {
                file_id: c.file_id,
                exists: true,
                enabled: c.enabled,
                download_allowed: c.download_allowed,
                link_key: c.link_key,
                updated_at: Some(c.updated_at),
            },
            None => Self {
                file_id,
                exists: false,
                enabled: false,
                download_allowed: false,
                link_key: None,
                updated_at: None,
            },
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UpsertPublicLinkRequest {
    pub enabled: bool,
    pub download_allowed: bool,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PublicLinkMetadataResponse {
    pub file_id: Uuid,
    pub name: String,
    pub mime_type: String,
    pub size_bytes: i64,
    pub view_only: bool,
    pub download_allowed: bool,
    pub updated_at: DateTime<Utc>,
}

impl From<PublicLinkAccessInfo> for PublicLinkMetadataResponse {
    fn from(info: PublicLinkAccessInfo) -> Self {
        Self {
            file_id: info.file_id,
            name: info.name,
            mime_type: info.mime_type,
            size_bytes: info.size_bytes,
            view_only: true,
            download_allowed: info.download_allowed,
            updated_at: info.updated_at,
        }
    }
}

#[utoipa::path(
    post,
    path = "/api/v1/drive/files/{fileId}/share-recipient-lookup",
    tag = "Sharing",
    params(("fileId" = Uuid, Path, description = "공유할 파일 ID")),
    request_body = LookupRecipientRequest,
    responses(
        (status = 200, description = "활동 회원 전체 이메일 완전 일치 조회 성공", body = ShareRecipientDto),
        (status = 403, description = "CSRF 거부", body = crate::error::ErrorBody),
        (status = 404, description = "파일 또는 대상 회원 없음", body = crate::error::ErrorBody),
        (status = 422, description = "이메일 형식 오류 또는 본인 공유 시도", body = crate::error::ErrorBody)
    )
)]
pub async fn lookup_share_recipient(
    State(state): State<AppState>,
    session: CsrfVerifiedSession,
    Path(file_id): Path<Uuid>,
    Json(req): Json<LookupRecipientRequest>,
) -> Result<Json<ShareRecipientDto>, ApiError> {
    let service = require_sharing_service(&state, &session.request_id)?;
    let info = service
        .lookup_recipient(session.context.member.id, file_id, &req.email)
        .await
        .map_err(|e| ApiError::from_domain(e, &session.request_id))?;

    Ok(Json(ShareRecipientDto::from(info)))
}

#[utoipa::path(
    get,
    path = "/api/v1/drive/files/{fileId}/shares",
    tag = "Sharing",
    params(("fileId" = Uuid, Path, description = "파일 ID")),
    responses(
        (status = 200, description = "파일 회원 공유 목록 조회", body = MemberShareListResponse),
        (status = 404, description = "파일 없음", body = crate::error::ErrorBody)
    )
)]
pub async fn list_file_shares(
    State(state): State<AppState>,
    session: AuthenticatedSession,
    Path(file_id): Path<Uuid>,
) -> Result<Json<MemberShareListResponse>, ApiError> {
    let service = require_sharing_service(&state, &session.request_id)?;
    let shares = service
        .list_file_shares(session.context.member.id, file_id)
        .await
        .map_err(|e| ApiError::from_domain(e, &session.request_id))?;

    Ok(Json(MemberShareListResponse {
        items: shares.into_iter().map(MemberShareDto::from).collect(),
    }))
}

#[utoipa::path(
    put,
    path = "/api/v1/drive/files/{fileId}/shares/{memberId}",
    tag = "Sharing",
    params(
        ("fileId" = Uuid, Path, description = "파일 ID"),
        ("memberId" = Uuid, Path, description = "공유 대상 회원 ID")
    ),
    request_body = UpsertShareRequest,
    responses(
        (status = 200, description = "회원 공유 부여 또는 권한 수정 완료", body = MemberShareDto),
        (status = 403, description = "CSRF 거부", body = crate::error::ErrorBody),
        (status = 404, description = "파일 또는 대상 회원 없음", body = crate::error::ErrorBody),
        (status = 422, description = "권한 값 오류, 본인 공유 또는 허용되지 않는 댓글·제안 권한", body = crate::error::ErrorBody)
    )
)]
pub async fn upsert_file_share(
    State(state): State<AppState>,
    session: CsrfVerifiedSession,
    Path((file_id, member_id)): Path<(Uuid, Uuid)>,
    Json(req): Json<UpsertShareRequest>,
) -> Result<Json<MemberShareDto>, ApiError> {
    let service = require_sharing_service(&state, &session.request_id)?;
    let role =
        ShareRole::parse(&req.role).map_err(|e| ApiError::from_domain(e, &session.request_id))?;

    let saved = service
        .upsert_file_share(
            session.context.member.id,
            file_id,
            member_id,
            role,
            req.download_allowed,
            naru_core::domain::sharing::ReviewAccess {
                comment: req.comment_allowed,
                suggestion: req.suggestion_allowed,
            },
        )
        .await
        .map_err(|e| ApiError::from_domain(e, &session.request_id))?;

    Ok(Json(MemberShareDto::from(saved)))
}

#[utoipa::path(
    delete,
    path = "/api/v1/drive/files/{fileId}/shares/{memberId}",
    tag = "Sharing",
    params(
        ("fileId" = Uuid, Path, description = "파일 ID"),
        ("memberId" = Uuid, Path, description = "해제할 회원 ID")
    ),
    responses(
        (status = 204, description = "회원 공유 해제 완료"),
        (status = 403, description = "CSRF 거부", body = crate::error::ErrorBody),
        (status = 404, description = "파일 또는 공유 항목 없음", body = crate::error::ErrorBody)
    )
)]
pub async fn delete_file_share(
    State(state): State<AppState>,
    session: CsrfVerifiedSession,
    Path((file_id, member_id)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    let service = require_sharing_service(&state, &session.request_id)?;
    service
        .delete_file_share(session.context.member.id, file_id, member_id)
        .await
        .map_err(|e| ApiError::from_domain(e, &session.request_id))?;

    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    path = "/api/v1/drive/shared-with-me",
    tag = "Sharing",
    params(ListSharedWithMeQuery),
    responses(
        (status = 200, description = "공유받은 파일 목록 조회 (소유자 탈퇴 보관 시 보기 전용 전환)", body = SharedWithMeListResponse),
        (status = 401, description = "로그인 필요", body = crate::error::ErrorBody)
    )
)]
pub async fn list_shared_with_me(
    State(state): State<AppState>,
    Query(query): Query<ListSharedWithMeQuery>,
    request: Request,
) -> Result<Json<SharedWithMeListResponse>, ApiError> {
    let (context, request_id) = read_session(&state, request, query.poll.unwrap_or(false)).await?;
    let service = require_sharing_service(&state, &request_id)?;
    let limit = query.limit.unwrap_or(DEFAULT_SHARED_LIMIT);
    let page = service
        .list_shared_with_me(context.member.id, query.cursor.as_deref(), limit)
        .await
        .map_err(|e| ApiError::from_domain(e, request_id))?;

    Ok(Json(SharedWithMeListResponse {
        items: page
            .items
            .into_iter()
            .map(SharedWithMeItemDto::from)
            .collect(),
        next_cursor: page.next_cursor,
    }))
}

#[utoipa::path(
    get,
    path = "/api/v1/drive/files/{fileId}/edit-content",
    tag = "Sharing",
    params(("fileId" = Uuid, Path, description = "편집할 파일 ID")),
    responses(
        (status = 200, description = "편집 가능한 파일 본문 및 현재 리비전 ID 조회", body = EditContentResponse),
        (status = 403, description = "편집 권한 없음", body = crate::error::ErrorBody),
        (status = 404, description = "파일 없음", body = crate::error::ErrorBody),
        (status = 422, description = "텍스트 편집 불가 형식", body = crate::error::ErrorBody)
    )
)]
pub async fn get_edit_content(
    State(state): State<AppState>,
    session: AuthenticatedSession,
    Path(file_id): Path<Uuid>,
) -> Result<Json<EditContentResponse>, ApiError> {
    let service = require_sharing_service(&state, &session.request_id)?;
    let content = service
        .get_edit_content(session.context.member.id, file_id)
        .await
        .map_err(|e| ApiError::from_domain(e, &session.request_id))?;

    Ok(Json(EditContentResponse::from(content)))
}

#[utoipa::path(
    get,
    path = "/api/v1/drive/files/{fileId}/revisions",
    tag = "Sharing",
    params(("fileId" = Uuid, Path, description = "파일 ID")),
    responses(
        (status = 200, description = "파일 버전 이력 조회 (최근 10개 · 30일 보관)", body = FileRevisionListResponse),
        (status = 404, description = "파일 없음", body = crate::error::ErrorBody)
    )
)]
pub async fn list_file_revisions(
    State(state): State<AppState>,
    session: AuthenticatedSession,
    Path(file_id): Path<Uuid>,
) -> Result<Json<FileRevisionListResponse>, ApiError> {
    let service = require_sharing_service(&state, &session.request_id)?;
    let items = service
        .list_revisions(session.context.member.id, file_id)
        .await
        .map_err(|e| ApiError::from_domain(e, &session.request_id))?;

    Ok(Json(FileRevisionListResponse {
        items: items.into_iter().map(FileRevisionDto::from).collect(),
    }))
}

#[utoipa::path(
    post,
    path = "/api/v1/drive/files/{fileId}/revisions",
    tag = "Sharing",
    params(("fileId" = Uuid, Path, description = "저장할 파일 ID")),
    request_body = SaveRevisionRequest,
    responses(
        (status = 200, description = "새 버전 저장 완료 (최근 10개·30일 외 자동 정리)", body = SaveRevisionResponse),
        (status = 201, description = "동시 편집 충돌 감지: 원본 폴더에 충돌 사본 생성 (DEC-124)", body = SaveRevisionResponse),
        (status = 403, description = "편집 권한 없음 또는 CSRF 거부", body = crate::error::ErrorBody),
        (status = 404, description = "파일 없음", body = crate::error::ErrorBody),
        (status = 422, description = "0바이트 본문 거부", body = crate::error::ErrorBody)
    )
)]
pub async fn save_file_revision(
    State(state): State<AppState>,
    session: CsrfVerifiedSession,
    Path(file_id): Path<Uuid>,
    Json(req): Json<SaveRevisionRequest>,
) -> Result<(StatusCode, Json<SaveRevisionResponse>), ApiError> {
    let service = require_sharing_service(&state, &session.request_id)?;
    let outcome = service
        .save_revision(
            session.context.member.id,
            file_id,
            req.expected_revision_id,
            &req.content_text,
        )
        .await
        .map_err(|e| ApiError::from_domain(e, &session.request_id))?;

    match outcome {
        SaveRevisionOutcome::Updated {
            file,
            revision_id,
            revision_no,
            ..
        } => Ok((
            StatusCode::OK,
            Json(SaveRevisionResponse {
                outcome: "updated".to_string(),
                file: DriveItemDto::from(file),
                revision_id,
                revision_no,
            }),
        )),
        SaveRevisionOutcome::ConflictCopyCreated {
            conflict_copy,
            revision_id,
            revision_no,
        } => Ok((
            StatusCode::CREATED,
            Json(SaveRevisionResponse {
                outcome: "conflict_copy_created".to_string(),
                file: DriveItemDto::from(conflict_copy),
                revision_id,
                revision_no,
            }),
        )),
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/drive/files/{fileId}/thumbnail",
    tag = "Sharing",
    params(("fileId" = Uuid, Path, description = "회원용 썸네일 대상 파일 ID")),
    responses(
        (status = 200, description = "현재 버전의 축소 이미지", content_type = "image/webp", body = Vec<u8>),
        (status = 204, description = "생성 중 또는 썸네일 없음"),
        (status = 401, description = "로그인 필요", body = crate::error::ErrorBody),
        (status = 404, description = "조회할 수 없는 파일", body = crate::error::ErrorBody)
    )
)]
pub async fn get_thumbnail(
    State(state): State<AppState>,
    session: PollingSession,
    Path(file_id): Path<Uuid>,
) -> Result<Response, ApiError> {
    let service = require_sharing_service(&state, &session.request_id)?;
    let response = match service.thumbnail(session.context.member.id, file_id).await {
        Ok(Some(bytes)) => ([(CONTENT_TYPE, "image/webp")], bytes).into_response(),
        Ok(None) => StatusCode::NO_CONTENT.into_response(),
        Err(err) => ApiError::from_domain(err, &session.request_id).into_response(),
    };
    Ok((
        [
            (CACHE_CONTROL, "private, no-store"),
            (X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        response,
    )
        .into_response())
}

#[utoipa::path(
    get,
    path = "/api/v1/drive/files/{fileId}/view",
    tag = "Sharing",
    params(("fileId" = Uuid, Path, description = "화면용 보기 대상 파일 ID"),
        ("page" = Option<i32>, Query, description = "PDF 쪽 번호(1부터 시작, 기본값 1)")),
    responses(
        (status = 400, description = "잘못된 쪽 번호"),
        (status = 422, description = "변환할 수 없는 파일 또는 쪽"),
        (status = 200, description = "화면용 콘텐츠 반환 (다운로드 금지 시 원본 보호)", body = ScreenViewResponse),
        (status = 401, description = "로그인 필요", body = crate::error::ErrorBody),
        (status = 404, description = "파일 없음", body = crate::error::ErrorBody)
    )
)]
pub async fn view_member_file(
    State(state): State<AppState>,
    session: AuthenticatedSession,
    Path(file_id): Path<Uuid>,
    Query(query): Query<PreviewQuery>,
) -> Result<Response, ApiError> {
    let service = require_sharing_service(&state, &session.request_id)?;
    let payload = service
        .view_member_file(session.context.member.id, file_id, query.page)
        .await
        .map_err(|e| ApiError::from_domain(e, &session.request_id))?;

    Ok(build_screen_view_response(payload))
}

#[utoipa::path(
    get,
    path = "/api/v1/drive/files/{fileId}/link",
    tag = "PublicLinks",
    params(("fileId" = Uuid, Path, description = "파일 ID")),
    responses(
        (status = 200, description = "비회원 공개 링크 설정 조회 (소유자 전용)", body = PublicLinkConfigDto),
        (status = 404, description = "파일 없음", body = crate::error::ErrorBody)
    )
)]
pub async fn get_file_public_link(
    State(state): State<AppState>,
    session: AuthenticatedSession,
    Path(file_id): Path<Uuid>,
) -> Result<Response, ApiError> {
    let service = require_sharing_service(&state, &session.request_id)?;
    let cfg = service
        .get_public_link(session.context.member.id, file_id)
        .await
        .map_err(|e| ApiError::from_domain(e, &session.request_id))?;

    let mut resp = Json(PublicLinkConfigDto::from_opt(file_id, cfg)).into_response();
    resp.headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(resp)
}

#[utoipa::path(
    put,
    path = "/api/v1/drive/files/{fileId}/link",
    tag = "PublicLinks",
    params(("fileId" = Uuid, Path, description = "파일 ID")),
    request_body = UpsertPublicLinkRequest,
    responses(
        (status = 200, description = "비회원 공개 링크 생성 또는 활성화/다운로드 허용 변경 완료", body = PublicLinkConfigDto),
        (status = 403, description = "CSRF 거부", body = crate::error::ErrorBody),
        (status = 404, description = "파일 없음", body = crate::error::ErrorBody)
    )
)]
pub async fn upsert_file_public_link(
    State(state): State<AppState>,
    session: CsrfVerifiedSession,
    Path(file_id): Path<Uuid>,
    Json(req): Json<UpsertPublicLinkRequest>,
) -> Result<Response, ApiError> {
    let service = require_sharing_service(&state, &session.request_id)?;
    let saved = service
        .upsert_public_link(
            session.context.member.id,
            file_id,
            req.enabled,
            req.download_allowed,
        )
        .await
        .map_err(|e| ApiError::from_domain(e, &session.request_id))?;

    let mut resp = Json(PublicLinkConfigDto::from_opt(file_id, Some(saved))).into_response();
    resp.headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(resp)
}

#[utoipa::path(
    delete,
    path = "/api/v1/drive/files/{fileId}/link",
    tag = "PublicLinks",
    params(("fileId" = Uuid, Path, description = "파일 ID")),
    responses(
        (status = 204, description = "비회원 공개 링크 영구 삭제 완료"),
        (status = 403, description = "CSRF 거부", body = crate::error::ErrorBody),
        (status = 404, description = "파일 또는 링크 없음", body = crate::error::ErrorBody)
    )
)]
pub async fn delete_file_public_link(
    State(state): State<AppState>,
    session: CsrfVerifiedSession,
    Path(file_id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    let service = require_sharing_service(&state, &session.request_id)?;
    service
        .delete_public_link(session.context.member.id, file_id)
        .await
        .map_err(|e| ApiError::from_domain(e, &session.request_id))?;

    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    path = "/api/v1/public/links/{linkKey}",
    tag = "PublicLinks",
    params(("linkKey" = String, Path, description = "공개 링크 키")),
    responses(
        (status = 200, description = "비회원 공개 링크 메타데이터 (보기 전용)", body = PublicLinkMetadataResponse),
        (status = 404, description = "열 수 없는 링크 (꺼짐·휴지통·삭제·만료 등 사유 무관 단일 응답)", body = crate::error::ErrorBody)
    )
)]
pub async fn get_public_link_metadata(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(link_key): Path<String>,
) -> Result<Response, ApiError> {
    let request_id = extract_request_id(&headers);
    let service = require_sharing_service(&state, &request_id)?;
    let info = service
        .get_public_link_metadata(&link_key)
        .await
        .map_err(|e| ApiError::from_domain(e, &request_id))?;

    let mut resp = Json(PublicLinkMetadataResponse::from(info)).into_response();
    resp.headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(resp)
}

#[utoipa::path(
    get,
    path = "/api/v1/public/links/{linkKey}/view",
    tag = "PublicLinks",
    params(("linkKey" = String, Path, description = "공개 링크 키"),
        ("page" = Option<i32>, Query, description = "PDF 쪽 번호(1부터 시작, 기본값 1)")),
    responses(
        (status = 400, description = "잘못된 쪽 번호"),
        (status = 422, description = "변환할 수 없는 파일 또는 쪽"),
        (status = 200, description = "비회원 링크 화면용 콘텐츠 반환 (원본 보호)", body = ScreenViewResponse),
        (status = 404, description = "열 수 없는 링크 (사유 무관 단일 응답)", body = crate::error::ErrorBody)
    )
)]
pub async fn view_public_link(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(link_key): Path<String>,
    Query(query): Query<PreviewQuery>,
) -> Result<Response, ApiError> {
    let request_id = extract_request_id(&headers);
    let service = require_sharing_service(&state, &request_id)?;
    let payload = service
        .view_public_link(&link_key, query.page)
        .await
        .map_err(|e| ApiError::from_domain(e, &request_id))?;

    Ok(build_screen_view_response(payload))
}

#[utoipa::path(
    get,
    path = "/api/v1/public/links/{linkKey}/download",
    tag = "PublicLinks",
    params(("linkKey" = String, Path, description = "공개 링크 키")),
    responses(
        (status = 200, description = "비회원 링크 스트리밍 다운로드 (다운로드 허용 시)"),
        (status = 403, description = "다운로드 금지 링크 또는 소유자 탈퇴 보관 중", body = crate::error::ErrorBody),
        (status = 404, description = "열 수 없는 링크 (사유 무관 단일 응답)", body = crate::error::ErrorBody)
    )
)]
pub async fn download_public_link(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(link_key): Path<String>,
) -> Result<Response, ApiError> {
    let request_id = extract_request_id(&headers);
    let service = require_sharing_service(&state, &request_id)?;
    let (info, stream) = service
        .download_public_link(&link_key)
        .await
        .map_err(|e| ApiError::from_domain(e, &request_id))?;

    let content_type = HeaderValue::from_str(&info.mime_type)
        .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream"));
    let content_length = HeaderValue::from_str(&info.size_bytes.to_string())
        .unwrap_or_else(|_| HeaderValue::from_static("0"));
    let content_disposition = HeaderValue::from_str(&build_content_disposition(&info.name))
        .unwrap_or_else(|_| HeaderValue::from_static("attachment"));

    let mut resp = Response::new(Body::from_stream(stream));
    let hdrs = resp.headers_mut();
    hdrs.insert(CONTENT_TYPE, content_type);
    hdrs.insert(CONTENT_LENGTH, content_length);
    hdrs.insert(CONTENT_DISPOSITION, content_disposition);
    hdrs.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(resp.into_response())
}

fn build_screen_view_response(payload: ScreenViewPayload) -> Response {
    let mut resp = Json(ScreenViewResponse::from(payload)).into_response();
    let hdrs = resp.headers_mut();
    hdrs.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    hdrs.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    hdrs.insert(CONTENT_DISPOSITION, HeaderValue::from_static("inline"));
    resp
}
