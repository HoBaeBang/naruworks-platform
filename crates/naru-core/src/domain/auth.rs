use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::{DateTime, Utc};
use hmac::{Hmac, Mac};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use url::Url;
use uuid::Uuid;

use crate::domain::error::DomainError;

type HmacSha256 = Hmac<Sha256>;

const CSRF_LABEL: &[u8] = b"naru-csrf-v1:";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    Ko,
    En,
}

impl Language {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Ko => "ko",
            Self::En => "en",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, DomainError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "ko" => Ok(Self::Ko),
            "en" => Ok(Self::En),
            _ => Err(DomainError::InvalidRequest {
                code: "INVALID_LANGUAGE",
                message: "지원하지 않는 언어입니다. (ko, en만 허용)".to_string(),
            }),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    System,
    Light,
    Dark,
}

impl Theme {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, DomainError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "system" => Ok(Self::System),
            "light" => Ok(Self::Light),
            "dark" => Ok(Self::Dark),
            _ => Err(DomainError::InvalidRequest {
                code: "INVALID_THEME",
                message: "지원하지 않는 테마입니다. (system, light, dark만 허용)".to_string(),
            }),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Member {
    pub id: Uuid,
    pub google_subject: String,
    pub google_name: String,
    pub google_email: String,
    pub photo_url: Option<String>,
    pub suspended: bool,
    pub withdrawn_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone)]
pub struct MemberSettings {
    pub member_id: Uuid,
    pub display_name: Option<String>,
    pub language: Option<Language>,
    pub theme: Theme,
}

#[derive(Debug, Clone)]
pub struct SessionRecord {
    pub id: Uuid,
    pub member_id: Uuid,
    pub login_started_at: DateTime<Utc>,
    pub last_activity_at: DateTime<Utc>,
    pub data_restored: bool,
}

#[derive(Debug, Clone)]
pub struct ActiveSessionContext {
    pub session: SessionRecord,
    pub member: Member,
    pub settings: MemberSettings,
    pub is_admin: bool,
}

#[derive(Debug, Clone)]
pub struct GoogleOidcIdentity {
    pub subject: String,
    pub email: String,
    pub email_verified: bool,
    pub name: String,
    pub photo_url: Option<String>,
}

/// 256비트 CSPRNG 불투명 토큰 생성 (URL-safe base64).
pub fn generate_random_token() -> String {
    let mut buf = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut buf);
    URL_SAFE_NO_PAD.encode(buf)
}

/// SHA-256 32바이트 다이제스트 계산.
pub fn sha256_bytes(input: &str) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    let digest = hasher.finalize();
    let mut out = [0u8; 32];
    out.copy_from_slice(&digest);
    out
}

/// PKCE S256 코드 챌린지 계산 (43자 URL-safe base64).
pub fn compute_pkce_s256(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(sha256_bytes(verifier))
}

/// 세션 쿠키 값에서 HMAC-SHA-256 CSRF 토큰을 결정적으로 산출한다.
pub fn compute_csrf_token(csrf_secret: &str, session_token: &str) -> String {
    let mut mac =
        HmacSha256::new_from_slice(csrf_secret.as_bytes()).expect("HMAC accepts any key length");
    mac.update(CSRF_LABEL);
    mac.update(session_token.as_bytes());
    URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes())
}

/// 상수 시간 CSRF 검증.
pub fn verify_csrf_token(csrf_secret: &str, session_token: &str, provided: &str) -> bool {
    let expected = compute_csrf_token(csrf_secret, session_token);
    expected.as_bytes().ct_eq(provided.as_bytes()).into()
}

/// 로그인 성공 후 복귀 경로(`returnTo`)를 검증·정규화한다(DEC-118).
/// 허용된 동일 오리진 화면 상대 경로만 통과시키고, 오픈 리다이렉트·API·로그인 경로는 홈(`/`)으로 보정한다.
pub fn sanitize_return_to(raw: Option<&str>) -> String {
    let Some(raw) = raw else {
        return "/".to_string();
    };
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || !trimmed.starts_with('/')
        || trimmed.starts_with("//")
        || trimmed.contains('\\')
        || trimmed.chars().any(|c| c.is_control())
    {
        return "/".to_string();
    }

    let base = Url::parse("https://naru.invalid").expect("static valid url");
    let Ok(parsed) = base.join(trimmed) else {
        return "/".to_string();
    };
    if parsed.host_str() != Some("naru.invalid") || parsed.scheme() != "https" {
        return "/".to_string();
    }

    let path = parsed.path();
    let docs_path = path.strip_suffix('/').unwrap_or(path);
    let is_docs = docs_path == "/docs"
        || docs_path
            .strip_prefix("/docs/")
            .is_some_and(|id| id.len() == 36 && Uuid::try_parse(id).is_ok());
    let allowed = path == "/"
        || path == "/home"
        || path == "/drive"
        || path.starts_with("/drive/")
        || path == "/trash"
        || path == "/shared"
        || path.starts_with("/shared/")
        || path.starts_with("/l/")
        || is_docs
        || path == "/profile"
        || path == "/profile/settings"
        || path == "/settings"
        || path == "/withdraw"
        || path == "/litpage"
        || path.starts_with("/litpage/")
        || path == "/admin"
        || path.starts_with("/admin/");

    if !allowed {
        return "/".to_string();
    }

    match parsed.query() {
        Some(q) if !q.is_empty() => format!("{path}?{q}"),
        _ => path.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csrf_token_roundtrip_and_mismatch() {
        let secret = "test-csrf-secret";
        let session_tok = generate_random_token();
        let csrf = compute_csrf_token(secret, &session_tok);
        assert!(verify_csrf_token(secret, &session_tok, &csrf));
        assert!(!verify_csrf_token(secret, &session_tok, "wrong-token"));
        assert!(!verify_csrf_token("other-secret", &session_tok, &csrf));
    }

    #[test]
    fn pkce_s256_produces_43_char_challenge() {
        let verifier = generate_random_token();
        let challenge = compute_pkce_s256(&verifier);
        assert_eq!(challenge.len(), 43);
    }

    #[test]
    fn sanitize_return_to_accepts_only_known_docs_and_profile_routes() {
        let id = Uuid::new_v4();
        let doc = format!("/docs/{id}");
        for path in [
            "/docs",
            "/docs/",
            &doc,
            &format!("{doc}/"),
            "/profile/settings",
        ] {
            assert_eq!(sanitize_return_to(Some(path)), path);
        }
        for path in [
            "/docs/unknown",
            "/docs//",
            "/docs/------------------------------------",
            &format!("/docs/{}", id.simple()),
            &format!("{doc}/edit"),
            "/profile/settings/extra",
            "/docs/../api/v1/auth/session",
            "//example.invalid/docs",
        ] {
            assert_eq!(sanitize_return_to(Some(path)), "/");
        }
    }

    #[test]
    fn sanitize_return_to_blocks_open_redirect_and_disallowed_paths() {
        assert_eq!(sanitize_return_to(Some("/drive")), "/drive");
        assert_eq!(sanitize_return_to(Some("/l/abc123")), "/l/abc123");
        assert_eq!(
            sanitize_return_to(Some("/drive/folder?sort=name")),
            "/drive/folder?sort=name"
        );
        assert_eq!(sanitize_return_to(Some("https://evil.com")), "/");
        assert_eq!(sanitize_return_to(Some("//evil.com/drive")), "/");
        assert_eq!(sanitize_return_to(Some("/\\evil.com")), "/");
        assert_eq!(sanitize_return_to(Some("/api/v1/auth/logout")), "/");
        assert_eq!(sanitize_return_to(Some("/login")), "/");
        assert_eq!(sanitize_return_to(None), "/");
    }
}
