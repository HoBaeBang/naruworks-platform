use axum::RequestExt;
use axum::extract::{FromRequestParts, Request};
use axum::http::HeaderMap;
use axum::http::request::Parts;
use axum_extra::extract::CookieJar;

use naru_core::domain::auth::ActiveSessionContext;
use naru_core::domain::error::DomainError;

use crate::AppState;
use crate::cookies::{CSRF_HEADER_NAME, SESSION_COOKIE_NAME};
use crate::error::ApiError;

pub fn extract_request_id(headers: &HeaderMap) -> String {
    headers
        .get("x-request-id")
        .and_then(|v| v.to_str().ok())
        .map(ToString::to_string)
        .unwrap_or_else(|| "unknown".to_string())
}

/// 유효한 나루 세션을 검증하는 Extractor (활동 시각 갱신 포함).
pub type AuthenticatedSession = SessionExtractor<true>;

/// 자동 폴링은 세션을 검증하되 마지막 활동 시각을 연장하지 않는다.
pub type PollingSession = SessionExtractor<false>;

pub struct SessionExtractor<const RECORD_ACTIVITY: bool> {
    pub context: ActiveSessionContext,
    pub raw_token: String,
    pub request_id: String,
}

impl<const RECORD_ACTIVITY: bool> FromRequestParts<AppState> for SessionExtractor<RECORD_ACTIVITY> {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let request_id = extract_request_id(&parts.headers);
        let auth_service = state.auth_service.as_ref().ok_or_else(|| {
            ApiError::from_domain(
                DomainError::Internal("AuthService가 초기화되지 않았습니다.".to_string()),
                &request_id,
            )
        })?;

        let jar = CookieJar::from_headers(&parts.headers);
        let raw_token = jar
            .get(SESSION_COOKIE_NAME)
            .map(|c| c.value().to_string())
            .filter(|v| !v.is_empty())
            .ok_or_else(|| {
                ApiError::from_domain(
                    DomainError::Unauthorized {
                        code: "AUTH_REQUIRED",
                        message: "로그인이 필요합니다.".to_string(),
                    },
                    &request_id,
                )
            })?;

        let context = auth_service
            .authenticate_session(&raw_token, RECORD_ACTIVITY)
            .await
            .map_err(|e| ApiError::from_domain(e, &request_id))?;

        Ok(Self {
            context,
            raw_token,
            request_id,
        })
    }
}

/// 유효한 세션 + X-CSRF-Token 헤더를 함께 검증하는 Extractor (모든 인증 변경 요청용).
pub struct CsrfVerifiedSession {
    pub context: ActiveSessionContext,
    pub raw_token: String,
    pub request_id: String,
}

impl FromRequestParts<AppState> for CsrfVerifiedSession {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let request_id = extract_request_id(&parts.headers);
        let auth_service = state.auth_service.as_ref().ok_or_else(|| {
            ApiError::from_domain(
                DomainError::Internal("AuthService가 초기화되지 않았습니다.".to_string()),
                &request_id,
            )
        })?;

        let jar = CookieJar::from_headers(&parts.headers);
        let raw_token = jar
            .get(SESSION_COOKIE_NAME)
            .map(|c| c.value().to_string())
            .filter(|v| !v.is_empty())
            .ok_or_else(|| {
                ApiError::from_domain(
                    DomainError::Unauthorized {
                        code: "AUTH_REQUIRED",
                        message: "로그인이 필요합니다.".to_string(),
                    },
                    &request_id,
                )
            })?;

        // 세션 갱신 경로는 유휴 시계를 연장하지 않도록 별도 판별
        let is_refresh_path = parts.uri.path().ends_with("/auth/session/refresh");
        let context = auth_service
            .authenticate_session(&raw_token, !is_refresh_path)
            .await
            .map_err(|e| ApiError::from_domain(e, &request_id))?;

        let provided_csrf = parts
            .headers
            .get(CSRF_HEADER_NAME)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");

        if !auth_service.verify_csrf(&raw_token, provided_csrf) {
            return Err(ApiError::from_domain(
                DomainError::Forbidden {
                    code: "CSRF_REJECTED",
                    message: "유효하지 않은 CSRF 토큰입니다.".to_string(),
                },
                &request_id,
            ));
        }

        Ok(Self {
            context,
            raw_token,
            request_id,
        })
    }
}

/// 관리자 전용 조회 요청 Extractor (비관리자는 403 ADMIN_REQUIRED 차단).
pub struct AdminSession {
    pub context: ActiveSessionContext,
    pub request_id: String,
}

impl FromRequestParts<AppState> for AdminSession {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let session = AuthenticatedSession::from_request_parts(parts, state).await?;
        if !session.context.is_admin {
            return Err(ApiError::from_domain(
                DomainError::Forbidden {
                    code: "ADMIN_REQUIRED",
                    message: "관리자 권한이 필요합니다.".to_string(),
                },
                &session.request_id,
            ));
        }
        Ok(Self {
            context: session.context,
            request_id: session.request_id,
        })
    }
}

/// 관리자 전용 변경 요청 Extractor (세션 + CSRF + 관리자 권한 검증).
pub struct AdminCsrfVerifiedSession {
    pub context: ActiveSessionContext,
    pub request_id: String,
}

impl FromRequestParts<AppState> for AdminCsrfVerifiedSession {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let session = CsrfVerifiedSession::from_request_parts(parts, state).await?;
        if !session.context.is_admin {
            return Err(ApiError::from_domain(
                DomainError::Forbidden {
                    code: "ADMIN_REQUIRED",
                    message: "관리자 권한이 필요합니다.".to_string(),
                },
                &session.request_id,
            ));
        }
        Ok(Self {
            context: session.context,
            request_id: session.request_id,
        })
    }
}

/// 같은 조회 경로에서 최초 열기와 자동 갱신의 활동 기록을 구분한다.
pub(crate) async fn read_session(
    state: &AppState,
    mut request: Request,
    polling: bool,
) -> Result<(ActiveSessionContext, String), ApiError> {
    if polling {
        let session: PollingSession = request.extract_parts_with_state(state).await?;
        Ok((session.context, session.request_id))
    } else {
        let session: AuthenticatedSession = request.extract_parts_with_state(state).await?;
        Ok((session.context, session.request_id))
    }
}
