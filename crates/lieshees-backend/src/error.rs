use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Value};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum BackendError {
    #[error("config error: {0}")]
    Config(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("crypto error: {0}")]
    Crypto(String),
    #[error("invalid request: {0}")]
    InvalidRequest(String),
    #[error("validation failed: {0}")]
    Validation(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("conflict: {0}")]
    Conflict(String),
    #[error("expired: {0}")]
    Expired(String),
    #[error("unauthorized")]
    Unauthorized,
    #[error("forbidden")]
    Forbidden,
    #[error("forbidden: {0}")]
    ForbiddenMessage(String),
    #[error("rate limited; retry after {retry_after} seconds")]
    RateLimited { retry_after: u64 },
    #[error("snapshot write failed: {0}")]
    SnapshotWrite(String),
    #[error("internal error: {0}")]
    Internal(String),
}

impl BackendError {
    pub fn internal(message: impl Into<String>) -> Self {
        Self::Internal(message.into())
    }
}

/// HTTP-facing error that renders the D-16 error envelope.
#[derive(Debug)]
pub struct ApiError {
    pub status: StatusCode,
    pub code: &'static str,
    pub message: String,
    pub details: Value,
    pub request_id: Option<String>,
    pub retry_after: Option<u64>,
}

impl ApiError {
    pub fn new(status: StatusCode, code: &'static str, message: impl Into<String>) -> Self {
        Self {
            status,
            code,
            message: message.into(),
            details: Value::Null,
            request_id: None,
            retry_after: None,
        }
    }

    pub fn invalid_request(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, "invalid_request", message)
    }

    pub fn validation_failed(message: impl Into<String>) -> Self {
        Self::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation_failed",
            message,
        )
    }

    pub fn unauthorized() -> Self {
        Self::new(
            StatusCode::UNAUTHORIZED,
            "unauthorized",
            "authentication required",
        )
    }

    pub fn forbidden() -> Self {
        Self::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "insufficient permissions",
        )
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, "not_found", message)
    }

    pub fn conflict(message: impl Into<String>) -> Self {
        Self::new(StatusCode::CONFLICT, "conflict", message)
    }

    pub fn with_details(mut self, details: Value) -> Self {
        self.details = details;
        self
    }

    pub fn with_rid(mut self, request_id: impl Into<String>) -> Self {
        self.request_id = Some(request_id.into());
        self
    }

    pub fn with_rid_opt(mut self, request_id: Option<String>) -> Self {
        self.request_id = request_id;
        self
    }

    pub fn from_backend(err: BackendError) -> Self {
        match err {
            BackendError::Config(msg) | BackendError::Crypto(msg) | BackendError::Internal(msg) => {
                tracing::error!(error = %msg, "internal backend error");
                ApiError::new(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal_error",
                    "internal server error",
                )
            }
            BackendError::Io(source) => {
                tracing::error!(error = %source, "io error");
                ApiError::new(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal_error",
                    "internal server error",
                )
            }
            BackendError::Db(source) => {
                tracing::error!(error = %source, "database error");
                ApiError::new(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "internal_error",
                    "internal server error",
                )
            }
            BackendError::InvalidRequest(msg) => ApiError::invalid_request(msg),
            BackendError::Validation(msg) => ApiError::validation_failed(msg),
            BackendError::NotFound(msg) => ApiError::not_found(msg),
            BackendError::Conflict(msg) => ApiError::conflict(msg),
            BackendError::Expired(msg) => ApiError::new(StatusCode::GONE, "conflict", msg),
            BackendError::Unauthorized => ApiError::unauthorized(),
            BackendError::Forbidden => ApiError::forbidden(),
            BackendError::ForbiddenMessage(msg) => {
                ApiError::new(StatusCode::FORBIDDEN, "forbidden", msg)
            }
            BackendError::RateLimited { retry_after } => {
                let mut e = ApiError::new(
                    StatusCode::TOO_MANY_REQUESTS,
                    "rate_limited",
                    "too many failed attempts; retry later",
                );
                e.retry_after = Some(retry_after);
                e
            }
            BackendError::SnapshotWrite(msg) => {
                tracing::warn!(error = %msg, "snapshot write failed");
                ApiError::new(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "snapshot_write_failed",
                    "policy state persisted but snapshot write failed; retry will follow",
                )
            }
        }
    }
}

impl From<BackendError> for ApiError {
    fn from(err: BackendError) -> Self {
        Self::from_backend(err)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let body = json!({
            "error": {
                "code": self.code,
                "message": self.message,
                "details": self.details,
                "request_id": self.request_id.unwrap_or_default(),
            }
        });
        let mut response = (self.status, Json(body)).into_response();
        if let Some(retry_after) = self.retry_after {
            if let Ok(value) = HeaderValue::from_str(&retry_after.to_string()) {
                response.headers_mut().insert(header::RETRY_AFTER, value);
            }
        }
        response
    }
}
