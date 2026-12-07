use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use utoipa::ToSchema;

use naru_core::domain::error::DomainError;

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ErrorBody {
    pub code: String,
    pub message: String,
    pub request_id: String,
}

#[derive(Debug)]
pub struct ApiError {
    pub status: StatusCode,
    pub code: &'static str,
    pub message: String,
    pub request_id: String,
}

impl ApiError {
    pub fn from_domain(err: DomainError, request_id: impl Into<String>) -> Self {
        let request_id = request_id.into();
        match err {
            DomainError::InvalidRequest { code, message } => Self {
                status: StatusCode::BAD_REQUEST,
                code,
                message,
                request_id,
            },
            DomainError::Unauthorized { code, message } => Self {
                status: StatusCode::UNAUTHORIZED,
                code,
                message,
                request_id,
            },
            DomainError::Forbidden { code, message } => Self {
                status: StatusCode::FORBIDDEN,
                code,
                message,
                request_id,
            },
            DomainError::NotFound { code, message } => Self {
                status: StatusCode::NOT_FOUND,
                code,
                message,
                request_id,
            },
            DomainError::Conflict { code, message } => Self {
                status: StatusCode::CONFLICT,
                code,
                message,
                request_id,
            },
            DomainError::PayloadTooLarge { code, message } => Self {
                status: StatusCode::PAYLOAD_TOO_LARGE,
                code,
                message,
                request_id,
            },
            DomainError::Unprocessable { code, message } => Self {
                status: StatusCode::UNPROCESSABLE_ENTITY,
                code,
                message,
                request_id,
            },
            DomainError::Internal(detail) => {
                tracing::error!(error_detail = %detail, request_id = %request_id, "internal domain error");
                Self {
                    status: StatusCode::INTERNAL_SERVER_ERROR,
                    code: "INTERNAL_ERROR",
                    message: "요청 처리 중 내부 오류가 발생했습니다.".to_string(),
                    request_id,
                }
            }
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let body = ErrorBody {
            code: self.code.to_string(),
            message: self.message,
            request_id: self.request_id,
        };
        (self.status, Json(body)).into_response()
    }
}
