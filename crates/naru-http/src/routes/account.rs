use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum_extra::extract::CookieJar;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use naru_core::application::ports::{ProfileData, UpdateProfileCommand};
use naru_core::domain::auth::{Language, Theme};
use naru_core::domain::error::DomainError;

use crate::AppState;
use crate::cookies::clear_session_cookie;
use crate::error::ApiError;
use crate::extractors::{AuthenticatedSession, CsrfVerifiedSession};

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ProfileResponse {
    pub member_id: Uuid,
    pub google_name: String,
    pub google_email: String,
    pub photo_url: Option<String>,
    pub display_name: Option<String>,
    pub effective_name: String,
    pub language: Option<String>,
    pub theme: String,
    pub drive_used_bytes: i64,
    pub is_admin: bool,
}

impl From<ProfileData> for ProfileResponse {
    fn from(data: ProfileData) -> Self {
        let effective_name = data
            .settings
            .display_name
            .clone()
            .unwrap_or_else(|| data.member.google_name.clone());
        Self {
            member_id: data.member.id,
            google_name: data.member.google_name,
            google_email: data.member.google_email,
            photo_url: data.member.photo_url,
            display_name: data.settings.display_name,
            effective_name,
            language: data.settings.language.map(|l| l.as_str().to_string()),
            theme: data.settings.theme.as_str().to_string(),
            drive_used_bytes: data.drive_used_bytes,
            is_admin: data.is_admin,
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UpdateProfileRequest {
    pub display_name: Option<String>,
    pub language: Option<String>,
    pub theme: Option<String>,
}

#[utoipa::path(
    get,
    path = "/api/v1/account/profile",
    tag = "Account",
    responses(
        (status = 200, description = "본인 프로필 조회 성공", body = ProfileResponse),
        (status = 401, description = "로그인 필요", body = crate::error::ErrorBody)
    )
)]
pub async fn get_profile(
    State(state): State<AppState>,
    session: AuthenticatedSession,
) -> Result<Json<ProfileResponse>, ApiError> {
    let account_service = state.account_service.as_ref().ok_or_else(|| {
        ApiError::from_domain(
            DomainError::Internal("AccountService가 초기화되지 않았습니다.".to_string()),
            &session.request_id,
        )
    })?;

    let profile = account_service
        .get_profile(session.context.member.id, session.context.is_admin)
        .await
        .map_err(|e| ApiError::from_domain(e, &session.request_id))?;

    Ok(Json(ProfileResponse::from(profile)))
}

#[utoipa::path(
    patch,
    path = "/api/v1/account/profile",
    tag = "Account",
    request_body = UpdateProfileRequest,
    responses(
        (status = 200, description = "프로필 저장 완료", body = ProfileResponse),
        (status = 403, description = "CSRF 거부", body = crate::error::ErrorBody),
        (status = 409, description = "표시 이름 중복/예약", body = crate::error::ErrorBody),
        (status = 422, description = "표시 이름 규칙 위반", body = crate::error::ErrorBody)
    )
)]
pub async fn update_profile(
    State(state): State<AppState>,
    session: CsrfVerifiedSession,
    Json(req): Json<UpdateProfileRequest>,
) -> Result<Json<ProfileResponse>, ApiError> {
    let account_service = state.account_service.as_ref().ok_or_else(|| {
        ApiError::from_domain(
            DomainError::Internal("AccountService가 초기화되지 않았습니다.".to_string()),
            &session.request_id,
        )
    })?;

    let language = match req.language {
        Some(ref raw) => {
            Some(Language::parse(raw).map_err(|e| ApiError::from_domain(e, &session.request_id))?)
        }
        None => None,
    };

    let theme = match req.theme {
        Some(ref raw) => {
            Some(Theme::parse(raw).map_err(|e| ApiError::from_domain(e, &session.request_id))?)
        }
        None => None,
    };

    let updated = account_service
        .update_profile(
            session.context.member.id,
            UpdateProfileCommand {
                display_name: req.display_name,
                language,
                theme,
            },
            session.context.is_admin,
        )
        .await
        .map_err(|e| ApiError::from_domain(e, &session.request_id))?;

    Ok(Json(ProfileResponse::from(updated)))
}

#[utoipa::path(
    delete,
    path = "/api/v1/account",
    tag = "Account",
    responses(
        (status = 204, description = "회원 탈퇴 완료 (30일 보관 시작 및 세션 종료)"),
        (status = 403, description = "CSRF 거부", body = crate::error::ErrorBody)
    )
)]
pub async fn withdraw_account(
    State(state): State<AppState>,
    jar: CookieJar,
    session: CsrfVerifiedSession,
) -> Result<Response, ApiError> {
    let account_service = state.account_service.as_ref().ok_or_else(|| {
        ApiError::from_domain(
            DomainError::Internal("AccountService가 초기화되지 않았습니다.".to_string()),
            &session.request_id,
        )
    })?;

    account_service
        .withdraw_account(session.context.member.id)
        .await
        .map_err(|e| ApiError::from_domain(e, &session.request_id))?;

    let cleared_jar = jar.add(clear_session_cookie(state.cookie_secure));
    Ok((cleared_jar, StatusCode::NO_CONTENT).into_response())
}
