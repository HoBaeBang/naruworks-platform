use axum_extra::extract::cookie::{Cookie, SameSite};
use time::Duration;

pub const SESSION_COOKIE_NAME: &str = "naru_session";
pub const OAUTH_TX_COOKIE_NAME: &str = "naru_oauth_tx";
pub const CSRF_HEADER_NAME: &str = "x-csrf-token";

pub fn build_session_cookie(
    raw_token: String,
    max_age_seconds: i64,
    secure: bool,
) -> Cookie<'static> {
    Cookie::build((SESSION_COOKIE_NAME, raw_token))
        .path("/")
        .http_only(true)
        .same_site(SameSite::Lax)
        .secure(secure)
        .max_age(Duration::seconds(max_age_seconds.max(0)))
        .build()
}

pub fn clear_session_cookie(secure: bool) -> Cookie<'static> {
    Cookie::build((SESSION_COOKIE_NAME, ""))
        .path("/")
        .http_only(true)
        .same_site(SameSite::Lax)
        .secure(secure)
        .max_age(Duration::ZERO)
        .build()
}

pub fn build_oauth_tx_cookie(binding: String, secure: bool) -> Cookie<'static> {
    Cookie::build((OAUTH_TX_COOKIE_NAME, binding))
        .path("/api/v1/auth/google")
        .http_only(true)
        .same_site(SameSite::Lax)
        .secure(secure)
        .max_age(Duration::seconds(600))
        .build()
}

pub fn clear_oauth_tx_cookie(secure: bool) -> Cookie<'static> {
    Cookie::build((OAUTH_TX_COOKIE_NAME, ""))
        .path("/api/v1/auth/google")
        .http_only(true)
        .same_site(SameSite::Lax)
        .secure(secure)
        .max_age(Duration::ZERO)
        .build()
}
