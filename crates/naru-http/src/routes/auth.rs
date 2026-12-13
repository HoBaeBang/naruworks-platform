use axum::Json;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum_extra::extract::CookieJar;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use naru_core::application::ports::CompleteLoginOutcome;
use naru_core::domain::error::DomainError;
use naru_core::domain::session::SESSION_ABSOLUTE_DAYS;

use crate::AppState;
use crate::cookies::{
    CSRF_HEADER_NAME, OAUTH_TX_COOKIE_NAME, SESSION_COOKIE_NAME, build_oauth_tx_cookie,
    build_session_cookie, clear_oauth_tx_cookie, clear_session_cookie,
};
use crate::error::ApiError;
use crate::extractors::{CsrfVerifiedSession, extract_request_id};

#[derive(Debug, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
pub struct StartGoogleLoginQuery {
    pub return_to: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct GoogleCallbackQuery {
    pub state: Option<String>,
    pub code: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SessionResponse {
    pub session_id: Uuid,
    pub member_id: Uuid,
    pub email: String,
    pub google_name: String,
    pub display_name: Option<String>,
    pub effective_name: String,
    pub photo_url: Option<String>,
    pub language: Option<String>,
    pub theme: String,
    pub is_admin: bool,
    pub data_restored: bool,
}

#[utoipa::path(
    get,
    path = "/api/v1/auth/google/start",
    tag = "Auth",
    params(StartGoogleLoginQuery),
    responses(
        (status = 303, description = "Google 인증 화면 또는 기로그인 홈으로 이동")
    )
)]
pub async fn start_google_login(
    State(state): State<AppState>,
    headers: HeaderMap,
    jar: CookieJar,
    Query(query): Query<StartGoogleLoginQuery>,
) -> Result<Response, ApiError> {
    let request_id = extract_request_id(&headers);
    let auth_service = state.auth_service.as_ref().ok_or_else(|| {
        ApiError::from_domain(
            DomainError::Internal("AuthService가 초기화되지 않았습니다.".to_string()),
            &request_id,
        )
    })?;

    // 이미 로그인한 사용자가 로그인 시작에 접근하면 홈으로 이동 (DEC-119)
    if let Some(cookie) = jar.get(SESSION_COOKIE_NAME)
        && auth_service
            .authenticate_session(cookie.value(), false)
            .await
            .is_ok()
    {
        return Ok((
            [(header::CACHE_CONTROL, HeaderValue::from_static("no-store"))],
            Redirect::to("/"),
        )
            .into_response());
    }

    let started = auth_service
        .start_google_login(query.return_to.as_deref())
        .await
        .map_err(|e| ApiError::from_domain(e, &request_id))?;

    let updated_jar = jar.add(build_oauth_tx_cookie(
        started.browser_binding,
        state.cookie_secure,
    ));

    Ok((
        updated_jar,
        [(header::CACHE_CONTROL, HeaderValue::from_static("no-store"))],
        Redirect::to(&started.redirect_url),
    )
        .into_response())
}

// 브라우저의 최상위 문서 이동에서만 안내 화면을 연다. fetch·iframe·일반 API는 JSON 유지.
fn is_html_navigation(headers: &HeaderMap) -> bool {
    headers
        .get("sec-fetch-mode")
        .is_some_and(|v| v == "navigate")
        && headers
            .get("sec-fetch-dest")
            .is_some_and(|v| v == "document")
        && headers
            .get_all(header::ACCEPT)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .flat_map(|value| value.split(','))
            .any(|item| {
                let mut parts = item.split(';').map(str::trim);
                parts
                    .next()
                    .is_some_and(|mime| mime.eq_ignore_ascii_case("text/html"))
                    && parts
                        .filter_map(|param| param.split_once('='))
                        .filter(|(key, _)| key.trim().eq_ignore_ascii_case("q"))
                        .all(|(_, value)| {
                            value
                                .trim()
                                .parse::<f32>()
                                .is_ok_and(|q| q > 0.0 && q <= 1.0)
                        })
            })
}

#[utoipa::path(
    get,
    path = "/api/v1/auth/google/callback",
    tag = "Auth",
    params(GoogleCallbackQuery),
    responses(
        (status = 303, description = "로그인 완료 후 복귀 주소, 취소 시 로그인 화면, 정지 회원의 브라우저 문서 이동 시 차단 안내로 이동"),
        (status = 400, description = "잘못된 콜백 요청", body = crate::error::ErrorBody),
        (status = 403, description = "정지된 계정 (API 요청)", body = crate::error::ErrorBody)
    )
)]
pub async fn complete_google_login(
    State(state): State<AppState>,
    headers: HeaderMap,
    jar: CookieJar,
    Query(query): Query<GoogleCallbackQuery>,
) -> Result<Response, ApiError> {
    let request_id = extract_request_id(&headers);
    let auth_service = state.auth_service.as_ref().ok_or_else(|| {
        ApiError::from_domain(
            DomainError::Internal("AuthService가 초기화되지 않았습니다.".to_string()),
            &request_id,
        )
    })?;

    let state_param = query.state.as_deref().ok_or_else(|| {
        ApiError::from_domain(
            DomainError::InvalidRequest {
                code: "INVALID_LOGIN_CALLBACK",
                message: "state 파라미터가 누락되었습니다.".to_string(),
            },
            &request_id,
        )
    })?;

    let browser_binding = jar.get(OAUTH_TX_COOKIE_NAME).map(|c| c.value().to_string());
    let attempt = auth_service
        .consume_oauth_attempt(state_param, browser_binding.as_deref())
        .await
        .map_err(|e| ApiError::from_domain(e, &request_id))?;

    let cleared_jar = jar.add(clear_oauth_tx_cookie(state.cookie_secure));

    // 사용자가 Google 인증을 취소하거나 오류를 반환한 정상 흐름 -> 로그인 화면 복귀
    if query.error.is_some() {
        return Ok((
            cleared_jar,
            [(header::CACHE_CONTROL, HeaderValue::from_static("no-store"))],
            Redirect::to("/login"),
        )
            .into_response());
    }

    let Some(code) = query.code.as_deref().filter(|c| !c.trim().is_empty()) else {
        return Err(ApiError::from_domain(
            DomainError::InvalidRequest {
                code: "INVALID_LOGIN_CALLBACK",
                message: "인증 코드가 누락되었습니다.".to_string(),
            },
            &request_id,
        ));
    };

    match auth_service.complete_google_login(&attempt, code).await {
        Ok(CompleteLoginOutcome::Authenticated {
            raw_session_token, ..
        }) => {
            let max_age_seconds = SESSION_ABSOLUTE_DAYS * 86_400;
            let final_jar = cleared_jar.add(build_session_cookie(
                raw_session_token,
                max_age_seconds,
                state.cookie_secure,
            ));

            Ok((
                final_jar,
                [(header::CACHE_CONTROL, HeaderValue::from_static("no-store"))],
                Redirect::to(&attempt.return_to),
            )
                .into_response())
        }
        Ok(CompleteLoginOutcome::Suspended { data_restored }) => {
            let response = if is_html_navigation(&headers) {
                Redirect::to("/login/blocked").into_response()
            } else {
                ApiError::from_domain(
                    DomainError::Forbidden {
                        code: "MEMBER_SUSPENDED",
                        message: "정지된 계정입니다. 관리자에게 문의해 주세요.".to_string(),
                    },
                    &request_id,
                )
                .into_response()
            };

            let mut resp = (cleared_jar, response).into_response();
            resp.headers_mut().insert(
                header::REFERRER_POLICY,
                HeaderValue::from_static("no-referrer"),
            );
            resp.headers_mut()
                .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            if data_restored {
                resp.headers_mut()
                    .insert("x-naru-data-restored", HeaderValue::from_static("true"));
            }
            Ok(resp)
        }
        Err(DomainError::Unauthorized { .. }) => Ok((
            cleared_jar,
            [(header::CACHE_CONTROL, HeaderValue::from_static("no-store"))],
            Redirect::to("/login"),
        )
            .into_response()),
        Err(other) => Err(ApiError::from_domain(other, &request_id)),
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/auth/session",
    tag = "Auth",
    responses(
        (status = 200, description = "현재 세션 정보 및 X-CSRF-Token 헤더 반환", body = SessionResponse),
        (status = 401, description = "비로그인 또는 세션 만료", body = crate::error::ErrorBody)
    )
)]
pub async fn get_session(
    State(state): State<AppState>,
    headers: HeaderMap,
    jar: CookieJar,
) -> Result<Response, ApiError> {
    let request_id = extract_request_id(&headers);
    let auth_service = state.auth_service.as_ref().ok_or_else(|| {
        ApiError::from_domain(
            DomainError::Internal("AuthService가 초기화되지 않았습니다.".to_string()),
            &request_id,
        )
    })?;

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

    // 자동 세션 조회는 유휴 시계를 연장하지 않는다 (09-auth §3)
    let ctx = auth_service
        .authenticate_session(&raw_token, false)
        .await
        .map_err(|e| ApiError::from_domain(e, &request_id))?;

    let csrf_token = auth_service.csrf_token_for(&raw_token);
    let effective_name = ctx
        .settings
        .display_name
        .clone()
        .unwrap_or_else(|| ctx.member.google_name.clone());

    let body = SessionResponse {
        session_id: ctx.session.id,
        member_id: ctx.member.id,
        email: ctx.member.google_email,
        google_name: ctx.member.google_name,
        display_name: ctx.settings.display_name,
        effective_name,
        photo_url: ctx.member.photo_url,
        language: ctx.settings.language.map(|l| l.as_str().to_string()),
        theme: ctx.settings.theme.as_str().to_string(),
        is_admin: ctx.is_admin,
        data_restored: ctx.session.data_restored,
    };

    let mut resp = Json(body).into_response();
    resp.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    if let Ok(csrf_val) = HeaderValue::from_str(&csrf_token) {
        resp.headers_mut().insert(CSRF_HEADER_NAME, csrf_val);
    }

    Ok(resp)
}

#[utoipa::path(
    post,
    path = "/api/v1/auth/session/refresh",
    tag = "Auth",
    responses(
        (status = 204, description = "세션 자격 및 CSRF 토큰 회전 완료"),
        (status = 401, description = "세션 만료", body = crate::error::ErrorBody),
        (status = 403, description = "정지된 계정 또는 CSRF 거부", body = crate::error::ErrorBody)
    )
)]
pub async fn refresh_session(
    State(state): State<AppState>,
    jar: CookieJar,
    session: CsrfVerifiedSession,
) -> Result<Response, ApiError> {
    let auth_service = state.auth_service.as_ref().ok_or_else(|| {
        ApiError::from_domain(
            DomainError::Internal("AuthService가 초기화되지 않았습니다.".to_string()),
            &session.request_id,
        )
    })?;

    match auth_service
        .refresh_session(session.context.session.id, &session.raw_token)
        .await
    {
        Ok(refreshed) => {
            let updated_jar = jar.add(build_session_cookie(
                refreshed.raw_session_token,
                refreshed.max_age_seconds,
                state.cookie_secure,
            ));

            let mut resp = (updated_jar, StatusCode::NO_CONTENT).into_response();
            resp.headers_mut()
                .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            if let Ok(csrf_val) = HeaderValue::from_str(&refreshed.csrf_token) {
                resp.headers_mut().insert(CSRF_HEADER_NAME, csrf_val);
            }
            Ok(resp)
        }
        Err(err @ DomainError::Forbidden { .. }) | Err(err @ DomainError::Unauthorized { .. }) => {
            let cleared_jar = jar.add(clear_session_cookie(state.cookie_secure));
            let api_err = ApiError::from_domain(err, &session.request_id).into_response();
            let mut resp = (cleared_jar, api_err).into_response();
            resp.headers_mut()
                .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            Ok(resp)
        }
        Err(other) => Err(ApiError::from_domain(other, &session.request_id)),
    }
}

#[utoipa::path(
    post,
    path = "/api/v1/auth/logout",
    tag = "Auth",
    responses(
        (status = 204, description = "현재 기기 통합 로그아웃 완료 (멱등)"),
        (status = 403, description = "유효 세션의 CSRF 검증 실패", body = crate::error::ErrorBody)
    )
)]
pub async fn logout_current_device(
    State(state): State<AppState>,
    headers: HeaderMap,
    jar: CookieJar,
) -> Result<Response, ApiError> {
    let request_id = extract_request_id(&headers);
    let auth_service = state.auth_service.as_ref().ok_or_else(|| {
        ApiError::from_domain(
            DomainError::Internal("AuthService가 초기화되지 않았습니다.".to_string()),
            &request_id,
        )
    })?;

    let cleared_jar = jar.clone().add(clear_session_cookie(state.cookie_secure));

    let Some(raw_token) = jar
        .get(SESSION_COOKIE_NAME)
        .map(|c| c.value().to_string())
        .filter(|v| !v.is_empty())
    else {
        // 이미 로그아웃된 상태에서는 추가 상태 변경 없이 완료 (FR-AUTH-002)
        return Ok((cleared_jar, StatusCode::NO_CONTENT).into_response());
    };

    // 유효한 세션이 있을 때만 CSRF 검증 후 폐기 (만료·무효 쿠키는 멱등 정리)
    match auth_service.authenticate_session(&raw_token, false).await {
        Ok(ctx) => {
            let provided_csrf = headers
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
            auth_service
                .logout_current_device(ctx.session.id)
                .await
                .map_err(|e| ApiError::from_domain(e, &request_id))?;
            Ok((cleared_jar, StatusCode::NO_CONTENT).into_response())
        }
        Err(_) => Ok((cleared_jar, StatusCode::NO_CONTENT).into_response()),
    }
}
