use std::env;
use std::fmt;
use std::net::SocketAddr;
use std::path::PathBuf;

use naru_core::domain::error::DomainError;

/// 런타임 공통 설정. Debug 출력 시 비밀 값을 마스킹한다(NFR-SEC-005).
#[derive(Clone)]
pub struct AppConfig {
    pub bind_addr: SocketAddr,
    pub public_origin: String,
    pub cookie_secure: bool,
    pub database_url: String,
    pub storage_root: PathBuf,
    pub csrf_secret: String,
    pub google_client_id: String,
    pub google_client_secret: String,
    pub admin_emails: Vec<String>,
}

impl fmt::Debug for AppConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AppConfig")
            .field("bind_addr", &self.bind_addr)
            .field("public_origin", &self.public_origin)
            .field("cookie_secure", &self.cookie_secure)
            .field("database_url", &"[REDACTED]")
            .field("storage_root", &self.storage_root)
            .field("csrf_secret", &"[REDACTED]")
            .field("google_client_id", &"[REDACTED]")
            .field("google_client_secret", &"[REDACTED]")
            .field("admin_emails_count", &self.admin_emails.len())
            .finish()
    }
}

impl AppConfig {
    pub fn from_env() -> Result<Self, DomainError> {
        let bind_raw = env::var("NARU_BIND_ADDR").unwrap_or_else(|_| "127.0.0.1:8080".to_string());
        let bind_addr: SocketAddr = bind_raw.parse().map_err(|_| {
            DomainError::Internal("NARU_BIND_ADDR 형식이 올바르지 않습니다.".to_string())
        })?;

        let public_origin = env::var("NARU_PUBLIC_ORIGIN")
            .unwrap_or_else(|_| "http://localhost:5173".to_string())
            .trim_end_matches('/')
            .to_string();

        let cookie_secure = env::var("NARU_COOKIE_SECURE")
            .map(|v| matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
            .unwrap_or_else(|_| public_origin.starts_with("https://"));

        let database_url = env::var("DATABASE_URL").map_err(|_| {
            DomainError::Internal("DATABASE_URL 환경 변수가 설정되지 않았습니다.".to_string())
        })?;
        if database_url.trim().is_empty() {
            return Err(DomainError::Internal(
                "DATABASE_URL 값이 비어 있습니다.".to_string(),
            ));
        }

        let storage_root = PathBuf::from(
            env::var("NARU_STORAGE_ROOT").unwrap_or_else(|_| "./data/storage".to_string()),
        );

        let csrf_secret = env::var("NARU_CSRF_SECRET")
            .unwrap_or_else(|_| "dev-only-csrf-secret-change-in-production".to_string());

        let google_client_id = env::var("GOOGLE_CLIENT_ID").unwrap_or_default();
        let google_client_secret = env::var("GOOGLE_CLIENT_SECRET").unwrap_or_default();

        let admin_emails = env::var("NARU_ADMIN_EMAILS")
            .unwrap_or_default()
            .split(',')
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect();

        Ok(Self {
            bind_addr,
            public_origin,
            cookie_secure,
            database_url,
            storage_root,
            csrf_secret,
            google_client_id,
            google_client_secret,
            admin_emails,
        })
    }

    pub fn google_redirect_uri(&self) -> String {
        format!("{}/api/v1/auth/google/callback", self.public_origin)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_redacts_secrets() {
        let cfg = AppConfig {
            bind_addr: "127.0.0.1:8080".parse().unwrap(),
            public_origin: "https://naru.example.com".to_string(),
            cookie_secure: true,
            database_url: "postgres://user:supersecret@localhost/naru".to_string(),
            storage_root: PathBuf::from("/tmp/naru"),
            csrf_secret: "top-secret-key".to_string(),
            google_client_id: "google-cid-123".to_string(),
            google_client_secret: "google-csec-456".to_string(),
            admin_emails: vec!["admin@example.com".to_string()],
        };
        let rendered = format!("{cfg:?}");
        assert!(!rendered.contains("supersecret"));
        assert!(!rendered.contains("top-secret-key"));
        assert!(!rendered.contains("google-cid-123"));
        assert!(!rendered.contains("google-csec-456"));
        assert!(!rendered.contains("admin@example.com"));
        assert!(rendered.contains("[REDACTED]"));
    }
}
