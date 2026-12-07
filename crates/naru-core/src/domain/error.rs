use thiserror::Error;

/// 나루 플랫폼의 도메인·응용 계층 공통 오류.
/// HTTP 상태 코드나 DB 세부 오류 타입에 의존하지 않는다.
#[derive(Debug, Error)]
pub enum DomainError {
    #[error("{message}")]
    InvalidRequest { code: &'static str, message: String },

    #[error("{message}")]
    Unauthorized { code: &'static str, message: String },

    #[error("{message}")]
    Forbidden { code: &'static str, message: String },

    #[error("{message}")]
    NotFound { code: &'static str, message: String },

    #[error("{message}")]
    Conflict { code: &'static str, message: String },

    #[error("{message}")]
    PayloadTooLarge { code: &'static str, message: String },

    #[error("{message}")]
    Unprocessable { code: &'static str, message: String },

    #[error("내부 처리 오류가 발생했습니다.")]
    Internal(String),
}
