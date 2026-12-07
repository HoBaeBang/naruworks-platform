use std::env;
use std::fmt;
use std::net::SocketAddr;
use std::path::PathBuf;

use naru_core::domain::error::DomainError;

/// 런타임 공통 설정. Debug 출력 시 비밀 값을 마스킹한다(NFR-SEC-005).
#[derive(Clone)]
pub struct AppConfig {
    pub bind_addr: SocketAddr,
    pub database_url: String,
    pub storage_root: PathBuf,
    pub csrf_secret: String,
    pub admin_emails: Vec<String>,
}

impl fmt::Debug for AppConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AppConfig")
            .field("bind_addr", &self.bind_addr)
            .field("database_url", &"[REDACTED]")
            .field("storage_root", &self.storage_root)
            .field("csrf_secret", &"[REDACTED]")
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

        let admin_emails = env::var("NARU_ADMIN_EMAILS")
            .unwrap_or_default()
            .split(',')
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect();

        Ok(Self {
            bind_addr,
            database_url,
            storage_root,
            csrf_secret,
            admin_emails,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_redacts_secrets() {
        let cfg = AppConfig {
            bind_addr: "127.0.0.1:8080".parse().unwrap(),
            database_url: "postgres://user:supersecret@localhost/naru".to_string(),
            storage_root: PathBuf::from("/tmp/naru"),
            csrf_secret: "top-secret-key".to_string(),
            admin_emails: vec!["admin@example.com".to_string()],
        };
        let rendered = format!("{cfg:?}");
        assert!(!rendered.contains("supersecret"));
        assert!(!rendered.contains("top-secret-key"));
        assert!(!rendered.contains("admin@example.com"));
        assert!(rendered.contains("[REDACTED]"));
    }
}
