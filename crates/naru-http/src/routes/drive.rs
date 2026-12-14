use std::collections::VecDeque;
use std::sync::Arc;

use axum::Json;
use axum::body::Body;
use axum::extract::{Multipart, Path, Query, State};
use axum::http::header::{CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_TYPE};
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use chrono::{DateTime, Utc};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use naru_core::application::drive_service::DriveService;
use naru_core::application::ports::InputByteStream;
use naru_core::domain::drive::{
    Breadcrumb, DriveItemSummary, FolderUploadResult, SkippedUploadFile, UploadSessionRecord,
};
use naru_core::domain::error::DomainError;

use crate::AppState;
use crate::error::ApiError;
use crate::extractors::{AuthenticatedSession, CsrfVerifiedSession};

const DEFAULT_PAGE_LIMIT: i64 = 50;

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

fn deserialize_double_option<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Deserialize::deserialize(deserializer).map(Some)
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BreadcrumbDto {
    pub id: Uuid,
    pub name: String,
}

impl From<Breadcrumb> for BreadcrumbDto {
    fn from(b: Breadcrumb) -> Self {
        Self {
            id: b.id,
            name: b.name,
        }
    }
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DriveItemDto {
    pub document_id: Option<Uuid>,
    pub id: Uuid,
    pub parent_id: Option<Uuid>,
    pub kind: String,
    pub name: String,
    pub mime_type: Option<String>,
    pub size_bytes: Option<i64>,
    pub is_litpage_doc: bool,
    pub thumbnail_status: Option<String>,
    pub shared: bool,
    pub updated_at: DateTime<Utc>,
}

impl From<DriveItemSummary> for DriveItemDto {
    fn from(item: DriveItemSummary) -> Self {
        Self {
            document_id: item.document_id,
            id: item.id,
            parent_id: item.parent_id,
            kind: item.kind.as_str().to_string(),
            name: item.name,
            mime_type: item.mime_type,
            size_bytes: item.size_bytes,
            is_litpage_doc: item.is_litpage_doc,
            thumbnail_status: item.thumbnail_status,
            shared: item.shared,
            updated_at: item.updated_at,
        }
    }
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DriveItemListResponse {
    pub breadcrumbs: Vec<BreadcrumbDto>,
    pub items: Vec<DriveItemDto>,
    pub next_cursor: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
pub struct ListDriveItemsQuery {
    pub parent_id: Option<Uuid>,
    pub cursor: Option<String>,
    pub limit: Option<i64>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CreateFolderRequest {
    pub parent_id: Option<Uuid>,
    pub name: String,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UpdateFolderRequest {
    pub name: Option<String>,
    #[serde(default, deserialize_with = "deserialize_double_option")]
    #[schema(value_type = Option<Uuid>, nullable = true)]
    pub parent_id: Option<Option<Uuid>>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
pub struct UploadParentQuery {
    pub parent_id: Option<Uuid>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SkippedUploadFileDto {
    pub relative_path: String,
    pub reason: String,
}

impl From<SkippedUploadFile> for SkippedUploadFileDto {
    fn from(s: SkippedUploadFile) -> Self {
        Self {
            relative_path: s.relative_path,
            reason: s.reason.to_string(),
        }
    }
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FolderUploadResponse {
    pub root_folder: DriveItemDto,
    pub uploaded_count: usize,
    pub skipped: Vec<SkippedUploadFileDto>,
}

impl From<FolderUploadResult> for FolderUploadResponse {
    fn from(r: FolderUploadResult) -> Self {
        Self {
            root_folder: DriveItemDto::from(r.root_folder),
            uploaded_count: r.uploaded_count,
            skipped: r
                .skipped
                .into_iter()
                .map(SkippedUploadFileDto::from)
                .collect(),
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CreateUploadSessionRequest {
    pub parent_id: Option<Uuid>,
    pub name: String,
    pub mime_type: Option<String>,
    pub expected_size_bytes: Option<i64>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UploadSessionResponse {
    pub upload_id: Uuid,
    pub parent_id: Option<Uuid>,
    pub desired_name: String,
    pub mime_type: String,
    pub expected_size_bytes: Option<i64>,
    pub status: String,
    pub created_at: DateTime<Utc>,
}

impl From<UploadSessionRecord> for UploadSessionResponse {
    fn from(s: UploadSessionRecord) -> Self {
        Self {
            upload_id: s.id,
            parent_id: s.parent_id,
            desired_name: s.desired_name,
            mime_type: s.mime_type,
            expected_size_bytes: s.expected_size_bytes,
            status: s.status,
            created_at: s.created_at,
        }
    }
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UploadPartResponse {
    pub part_number: i32,
    pub size_bytes: u64,
    pub sha256: String,
}

#[utoipa::path(
    get,
    path = "/api/v1/drive/items",
    tag = "Drive",
    params(ListDriveItemsQuery),
    responses(
        (status = 200, description = "내 드라이브 폴더·파일 목록 및 브레드크럼 조회", body = DriveItemListResponse),
        (status = 401, description = "로그인 필요", body = crate::error::ErrorBody),
        (status = 404, description = "대상 폴더 없음", body = crate::error::ErrorBody)
    )
)]
pub async fn list_drive_items(
    State(state): State<AppState>,
    session: AuthenticatedSession,
    Query(query): Query<ListDriveItemsQuery>,
) -> Result<Json<DriveItemListResponse>, ApiError> {
    let service = require_drive_service(&state, &session.request_id)?;
    let limit = query.limit.unwrap_or(DEFAULT_PAGE_LIMIT);

    let page = service
        .list_items(
            session.context.member.id,
            query.parent_id,
            query.cursor.as_deref(),
            limit,
        )
        .await
        .map_err(|e| ApiError::from_domain(e, &session.request_id))?;

    Ok(Json(DriveItemListResponse {
        breadcrumbs: page
            .breadcrumbs
            .into_iter()
            .map(BreadcrumbDto::from)
            .collect(),
        items: page.items.into_iter().map(DriveItemDto::from).collect(),
        next_cursor: page.next_cursor,
    }))
}

#[utoipa::path(
    post,
    path = "/api/v1/drive/folders",
    tag = "Drive",
    request_body = CreateFolderRequest,
    responses(
        (status = 201, description = "폴더 생성 완료", body = DriveItemDto),
        (status = 403, description = "CSRF 거부", body = crate::error::ErrorBody),
        (status = 404, description = "상위 폴더 없음", body = crate::error::ErrorBody),
        (status = 409, description = "동일 위치 이름 중복", body = crate::error::ErrorBody),
        (status = 422, description = "이름 규칙 위반", body = crate::error::ErrorBody)
    )
)]
pub async fn create_folder(
    State(state): State<AppState>,
    session: CsrfVerifiedSession,
    Json(req): Json<CreateFolderRequest>,
) -> Result<(StatusCode, Json<DriveItemDto>), ApiError> {
    let service = require_drive_service(&state, &session.request_id)?;
    let created = service
        .create_folder(session.context.member.id, req.parent_id, &req.name)
        .await
        .map_err(|e| ApiError::from_domain(e, &session.request_id))?;

    Ok((StatusCode::CREATED, Json(DriveItemDto::from(created))))
}

#[utoipa::path(
    patch,
    path = "/api/v1/drive/folders/{folderId}",
    tag = "Drive",
    params(("folderId" = Uuid, Path, description = "수정할 폴더 ID")),
    request_body = UpdateFolderRequest,
    responses(
        (status = 200, description = "폴더 이름 변경 또는 이동 완료", body = DriveItemDto),
        (status = 403, description = "CSRF 거부", body = crate::error::ErrorBody),
        (status = 404, description = "폴더 없음", body = crate::error::ErrorBody),
        (status = 409, description = "대상 위치 이름 중복", body = crate::error::ErrorBody),
        (status = 422, description = "이름 규칙 위반 또는 자기 하위 이동 시도", body = crate::error::ErrorBody)
    )
)]
pub async fn update_folder(
    State(state): State<AppState>,
    session: CsrfVerifiedSession,
    Path(folder_id): Path<Uuid>,
    Json(req): Json<UpdateFolderRequest>,
) -> Result<Json<DriveItemDto>, ApiError> {
    let service = require_drive_service(&state, &session.request_id)?;
    let updated = service
        .update_folder(
            session.context.member.id,
            folder_id,
            req.name.as_deref(),
            req.parent_id,
        )
        .await
        .map_err(|e| ApiError::from_domain(e, &session.request_id))?;

    Ok(Json(DriveItemDto::from(updated)))
}

#[utoipa::path(
    post,
    path = "/api/v1/drive/uploads/file",
    tag = "Drive",
    params(UploadParentQuery),
    responses(
        (status = 201, description = "단일 파일 스트리밍 업로드 완료 (최대 1 GiB, 충돌 시 자동 넘버링)", body = DriveItemDto),
        (status = 403, description = "CSRF 거부", body = crate::error::ErrorBody),
        (status = 404, description = "대상 폴더 없음", body = crate::error::ErrorBody),
        (status = 413, description = "1 GiB 한도 초과", body = crate::error::ErrorBody),
        (status = 422, description = "0바이트 파일 또는 잘못된 이름", body = crate::error::ErrorBody)
    )
)]
pub async fn upload_file(
    State(state): State<AppState>,
    session: CsrfVerifiedSession,
    Query(query): Query<UploadParentQuery>,
    mut multipart: Multipart,
) -> Result<(StatusCode, Json<DriveItemDto>), ApiError> {
    let service = require_drive_service(&state, &session.request_id)?;
    let mut parent_id = query.parent_id;
    let mut override_name: Option<String> = None;

    while let Some(field) = multipart.next_field().await.map_err(|e| {
        ApiError::from_domain(
            DomainError::InvalidRequest {
                code: "INVALID_MULTIPART",
                message: format!("멀티파트 요청을 읽을 수 없습니다: {e}"),
            },
            &session.request_id,
        )
    })? {
        let field_name = field.name().unwrap_or_default().to_string();
        if field_name == "parentId" && field.file_name().is_none() {
            let text = read_text_field(field, &session.request_id).await?;
            let trimmed = text.trim();
            parent_id = if trimmed.is_empty() {
                None
            } else {
                Some(parse_uuid_field(trimmed, "parentId", &session.request_id)?)
            };
            continue;
        }
        if field_name == "name" && field.file_name().is_none() {
            override_name = Some(read_text_field(field, &session.request_id).await?);
            continue;
        }

        if field_name == "file" || field.file_name().is_some() {
            let file_name = override_name
                .take()
                .or_else(|| field.file_name().map(ToString::to_string))
                .ok_or_else(|| {
                    ApiError::from_domain(
                        DomainError::Unprocessable {
                            code: "INVALID_ENTRY_NAME",
                            message: "업로드할 파일 이름이 누락되었습니다.".to_string(),
                        },
                        &session.request_id,
                    )
                })?;
            let mime_type = field
                .content_type()
                .unwrap_or("application/octet-stream")
                .to_string();

            let stream: InputByteStream<'_> = Box::pin(field.map(|chunk| {
                chunk.map_err(|e| DomainError::InvalidRequest {
                    code: "UPLOAD_STREAM_ABORTED",
                    message: format!("업로드 스트림 전송이 중단되었습니다: {e}"),
                })
            }));

            let created = service
                .upload_file(
                    session.context.member.id,
                    parent_id,
                    &file_name,
                    &mime_type,
                    stream,
                )
                .await
                .map_err(|e| ApiError::from_domain(e, &session.request_id))?;

            return Ok((StatusCode::CREATED, Json(DriveItemDto::from(created))));
        }
    }

    Err(ApiError::from_domain(
        DomainError::Unprocessable {
            code: "MISSING_UPLOAD_FILE",
            message: "업로드할 파일 필드가 요청에 포함되지 않았습니다.".to_string(),
        },
        &session.request_id,
    ))
}

#[utoipa::path(
    post,
    path = "/api/v1/drive/uploads/folder",
    tag = "Drive",
    params(UploadParentQuery),
    responses(
        (status = 201, description = "폴더 통째 업로드 완료 (하위 구조 보존, 0B·한도 초과 파일만 제외)", body = FolderUploadResponse),
        (status = 403, description = "CSRF 거부", body = crate::error::ErrorBody),
        (status = 404, description = "대상 폴더 없음", body = crate::error::ErrorBody),
        (status = 422, description = "빈 폴더 업로드 또는 잘못된 상대 경로", body = crate::error::ErrorBody)
    )
)]
pub async fn upload_folder(
    State(state): State<AppState>,
    session: CsrfVerifiedSession,
    Query(query): Query<UploadParentQuery>,
    mut multipart: Multipart,
) -> Result<(StatusCode, Json<FolderUploadResponse>), ApiError> {
    let service = require_drive_service(&state, &session.request_id)?;
    let mut parent_id = query.parent_id;
    let mut pending_paths: VecDeque<String> = VecDeque::new();
    let mut uploader = None;

    while let Some(field) = multipart.next_field().await.map_err(|e| {
        ApiError::from_domain(
            DomainError::InvalidRequest {
                code: "INVALID_MULTIPART",
                message: format!("멀티파트 요청을 읽을 수 없습니다: {e}"),
            },
            &session.request_id,
        )
    })? {
        let field_name = field.name().unwrap_or_default().to_string();
        if field_name == "parentId" && field.file_name().is_none() {
            let text = read_text_field(field, &session.request_id).await?;
            let trimmed = text.trim();
            parent_id = if trimmed.is_empty() {
                None
            } else {
                Some(parse_uuid_field(trimmed, "parentId", &session.request_id)?)
            };
            continue;
        }
        if (field_name == "relativePath" || field_name == "relativePaths")
            && field.file_name().is_none()
        {
            pending_paths.push_back(read_text_field(field, &session.request_id).await?);
            continue;
        }

        if field_name == "files" || field_name == "file" || field.file_name().is_some() {
            if uploader.is_none() {
                uploader = Some(
                    service
                        .begin_folder_upload(session.context.member.id, parent_id)
                        .await
                        .map_err(|e| ApiError::from_domain(e, &session.request_id))?,
                );
            }

            let relative_path = pending_paths
                .pop_front()
                .or_else(|| field.file_name().map(ToString::to_string))
                .ok_or_else(|| {
                    ApiError::from_domain(
                        DomainError::Unprocessable {
                            code: "INVALID_RELATIVE_PATH",
                            message: "파일의 상대 경로가 누락되었습니다.".to_string(),
                        },
                        &session.request_id,
                    )
                })?;

            let mime_type = field
                .content_type()
                .unwrap_or("application/octet-stream")
                .to_string();

            let stream: InputByteStream<'_> = Box::pin(field.map(|chunk| {
                chunk.map_err(|e| DomainError::InvalidRequest {
                    code: "UPLOAD_STREAM_ABORTED",
                    message: format!("업로드 스트림 전송이 중단되었습니다: {e}"),
                })
            }));

            uploader
                .as_mut()
                .expect("uploader initialized")
                .push_file(&relative_path, &mime_type, stream)
                .await
                .map_err(|e| ApiError::from_domain(e, &session.request_id))?;
        }
    }

    let Some(uploader) = uploader else {
        return Err(ApiError::from_domain(
            DomainError::Unprocessable {
                code: "EMPTY_FOLDER_UPLOAD",
                message: "업로드할 파일이 하나 이상 필요합니다.".to_string(),
            },
            &session.request_id,
        ));
    };

    let result = uploader
        .finish()
        .map_err(|e| ApiError::from_domain(e, &session.request_id))?;

    Ok((
        StatusCode::CREATED,
        Json(FolderUploadResponse::from(result)),
    ))
}

#[utoipa::path(
    post,
    path = "/api/v1/drive/uploads/sessions",
    tag = "Drive",
    request_body = CreateUploadSessionRequest,
    responses(
        (status = 201, description = "분할 업로드 세션 시작 (Cloudflare 본문 한도 예외 DEC-122)", body = UploadSessionResponse),
        (status = 403, description = "CSRF 거부", body = crate::error::ErrorBody),
        (status = 404, description = "대상 폴더 없음", body = crate::error::ErrorBody),
        (status = 413, description = "예상 크기가 1 GiB 초과", body = crate::error::ErrorBody),
        (status = 422, description = "0바이트 또는 잘못된 파일명", body = crate::error::ErrorBody)
    )
)]
pub async fn create_upload_session(
    State(state): State<AppState>,
    session: CsrfVerifiedSession,
    Json(req): Json<CreateUploadSessionRequest>,
) -> Result<(StatusCode, Json<UploadSessionResponse>), ApiError> {
    let service = require_drive_service(&state, &session.request_id)?;
    let created = service
        .create_upload_session(
            session.context.member.id,
            req.parent_id,
            &req.name,
            req.mime_type
                .as_deref()
                .unwrap_or("application/octet-stream"),
            req.expected_size_bytes,
        )
        .await
        .map_err(|e| ApiError::from_domain(e, &session.request_id))?;

    Ok((
        StatusCode::CREATED,
        Json(UploadSessionResponse::from(created)),
    ))
}

#[utoipa::path(
    put,
    path = "/api/v1/drive/uploads/sessions/{uploadId}/parts/{partNumber}",
    tag = "Drive",
    params(
        ("uploadId" = Uuid, Path, description = "업로드 세션 ID"),
        ("partNumber" = i32, Path, description = "파트 번호 (1~10000)")
    ),
    responses(
        (status = 200, description = "분할 파트 업로드 완료", body = UploadPartResponse),
        (status = 403, description = "CSRF 거부", body = crate::error::ErrorBody),
        (status = 404, description = "세션 없음", body = crate::error::ErrorBody),
        (status = 409, description = "이미 종료된 세션", body = crate::error::ErrorBody),
        (status = 413, description = "한도 초과", body = crate::error::ErrorBody),
        (status = 422, description = "0바이트 파트", body = crate::error::ErrorBody)
    )
)]
pub async fn upload_session_part(
    State(state): State<AppState>,
    session: CsrfVerifiedSession,
    Path((upload_id, part_number)): Path<(Uuid, i32)>,
    body: Body,
) -> Result<Json<UploadPartResponse>, ApiError> {
    let service = require_drive_service(&state, &session.request_id)?;
    let stream: InputByteStream<'_> = Box::pin(body.into_data_stream().map(|res| {
        res.map_err(|e| DomainError::InvalidRequest {
            code: "UPLOAD_STREAM_ABORTED",
            message: format!("파트 스트림 수신 실패: {e}"),
        })
    }));

    let (part_number, size_bytes, sha256) = service
        .upload_part(session.context.member.id, upload_id, part_number, stream)
        .await
        .map_err(|e| ApiError::from_domain(e, &session.request_id))?;

    Ok(Json(UploadPartResponse {
        part_number,
        size_bytes,
        sha256,
    }))
}

#[utoipa::path(
    post,
    path = "/api/v1/drive/uploads/sessions/{uploadId}/complete",
    tag = "Drive",
    params(("uploadId" = Uuid, Path, description = "업로드 세션 ID")),
    responses(
        (status = 201, description = "분할 파트 병합 및 파일 확정 완료", body = DriveItemDto),
        (status = 403, description = "CSRF 거부", body = crate::error::ErrorBody),
        (status = 404, description = "세션 없음", body = crate::error::ErrorBody),
        (status = 409, description = "이미 종료된 세션", body = crate::error::ErrorBody),
        (status = 413, description = "합산 크기 1 GiB 초과", body = crate::error::ErrorBody),
        (status = 422, description = "업로드된 파트 없음, 누락 또는 크기·내용 불일치", body = crate::error::ErrorBody)
    )
)]
pub async fn complete_upload_session(
    State(state): State<AppState>,
    session: CsrfVerifiedSession,
    Path(upload_id): Path<Uuid>,
) -> Result<(StatusCode, Json<DriveItemDto>), ApiError> {
    let service = require_drive_service(&state, &session.request_id)?;
    let item = service
        .complete_upload_session(session.context.member.id, upload_id)
        .await
        .map_err(|e| ApiError::from_domain(e, &session.request_id))?;

    Ok((StatusCode::CREATED, Json(DriveItemDto::from(item))))
}

#[utoipa::path(
    delete,
    path = "/api/v1/drive/uploads/sessions/{uploadId}",
    tag = "Drive",
    params(("uploadId" = Uuid, Path, description = "업로드 세션 ID")),
    responses(
        (status = 204, description = "분할 업로드 세션 취소 및 임시 파트 정리 완료"),
        (status = 403, description = "CSRF 거부", body = crate::error::ErrorBody),
        (status = 404, description = "세션 없음", body = crate::error::ErrorBody),
        (status = 409, description = "이미 완료된 업로드 세션", body = crate::error::ErrorBody)
    )
)]
pub async fn abort_upload_session(
    State(state): State<AppState>,
    session: CsrfVerifiedSession,
    Path(upload_id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    let service = require_drive_service(&state, &session.request_id)?;
    service
        .abort_upload_session(session.context.member.id, upload_id)
        .await
        .map_err(|e| ApiError::from_domain(e, &session.request_id))?;

    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    path = "/api/v1/drive/files/{fileId}/download",
    tag = "Drive",
    params(("fileId" = Uuid, Path, description = "다운로드할 파일 ID")),
    responses(
        (status = 200, description = "파일 스트리밍 다운로드"),
        (status = 401, description = "로그인 필요", body = crate::error::ErrorBody),
        (status = 403, description = "다운로드 권한 없음 (원본 보호)", body = crate::error::ErrorBody),
        (status = 404, description = "파일 없음 또는 휴지통 이동됨", body = crate::error::ErrorBody)
    )
)]
pub async fn download_file(
    State(state): State<AppState>,
    session: AuthenticatedSession,
    Path(file_id): Path<Uuid>,
) -> Result<Response, ApiError> {
    let service = require_drive_service(&state, &session.request_id)?;
    let (desc, stream) = service
        .download_file(session.context.member.id, file_id)
        .await
        .map_err(|e| ApiError::from_domain(e, &session.request_id))?;

    let content_type = HeaderValue::from_str(&desc.mime_type)
        .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream"));
    let content_length = HeaderValue::from_str(&desc.size_bytes.to_string())
        .unwrap_or_else(|_| HeaderValue::from_static("0"));
    let content_disposition = HeaderValue::from_str(&build_content_disposition(&desc.name))
        .unwrap_or_else(|_| HeaderValue::from_static("attachment"));

    let mut resp = Response::new(Body::from_stream(stream));
    let headers = resp.headers_mut();
    headers.insert(CONTENT_TYPE, content_type);
    headers.insert(CONTENT_LENGTH, content_length);
    headers.insert(CONTENT_DISPOSITION, content_disposition);
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));

    Ok(resp.into_response())
}

async fn read_text_field(
    field: axum::extract::multipart::Field<'_>,
    request_id: &str,
) -> Result<String, ApiError> {
    field.text().await.map_err(|e| {
        ApiError::from_domain(
            DomainError::InvalidRequest {
                code: "INVALID_MULTIPART",
                message: format!("폼 필드를 읽을 수 없습니다: {e}"),
            },
            request_id,
        )
    })
}

fn parse_uuid_field(raw: &str, field_name: &str, request_id: &str) -> Result<Uuid, ApiError> {
    Uuid::parse_str(raw).map_err(|_| {
        ApiError::from_domain(
            DomainError::InvalidRequest {
                code: "INVALID_REQUEST",
                message: format!("{field_name} 값이 올바른 UUID 형식이 아닙니다."),
            },
            request_id,
        )
    })
}

/// RFC 5987/6266 규격에 맞춰 UTF-8 한글·특수문자 파일명을 안전한 Content-Disposition 헤더로 인코딩한다.
pub(crate) fn build_content_disposition(filename: &str) -> String {
    let ascii_fallback: String = filename
        .chars()
        .map(|c| {
            if c.is_ascii_graphic() && c != '"' && c != '\\' && c != ';' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let fallback = if ascii_fallback.trim_matches('_').is_empty() {
        "download".to_string()
    } else {
        ascii_fallback
    };

    let mut encoded = String::with_capacity(filename.len() * 2);
    for &b in filename.as_bytes() {
        let is_attr_char = b.is_ascii_alphanumeric()
            || matches!(
                b,
                b'!' | b'#' | b'$' | b'&' | b'+' | b'-' | b'.' | b'^' | b'_' | b'`' | b'|' | b'~'
            );
        if is_attr_char {
            encoded.push(b as char);
        } else {
            use std::fmt::Write;
            let _ = write!(&mut encoded, "%{b:02X}");
        }
    }

    format!("attachment; filename=\"{fallback}\"; filename*=UTF-8''{encoded}")
}
