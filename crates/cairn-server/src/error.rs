use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};

#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("not found: {0}")]
    NotFound(String),
    #[error("{0}")]
    BadRequest(String),
    #[error("{0}")]
    Conflict(String),
    #[error("sign in first")]
    Unauthorized,
    #[error("wrong username or password")]
    BadLogin,
    #[error("too many attempts, try again in a few minutes")]
    TooManyAttempts,
    #[error("{0}")]
    Forbidden(String),
    #[error("{0}")]
    Internal(String),
    #[error("database: {0}")]
    Database(sqlx::Error),
}

pub type Result<T> = std::result::Result<T, ApiError>;

impl From<cairn_core::Error> for ApiError {
    fn from(e: cairn_core::Error) -> Self {
        match e {
            cairn_core::Error::NotFound(id) => ApiError::NotFound(id),
            cairn_core::Error::Invalid(msg) => ApiError::BadRequest(msg),
            cairn_core::Error::Yaml(e) => ApiError::BadRequest(format!("invalid frontmatter: {e}")),
            other => ApiError::Internal(other.to_string()),
        }
    }
}

impl From<sqlx::Error> for ApiError {
    fn from(e: sqlx::Error) -> Self {
        ApiError::Database(e)
    }
}

impl From<tokio::task::JoinError> for ApiError {
    fn from(e: tokio::task::JoinError) -> Self {
        ApiError::Internal(e.to_string())
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status = match &self {
            ApiError::NotFound(_) => StatusCode::NOT_FOUND,
            ApiError::BadRequest(_) => StatusCode::BAD_REQUEST,
            ApiError::Conflict(_) => StatusCode::CONFLICT,
            ApiError::Unauthorized | ApiError::BadLogin => StatusCode::UNAUTHORIZED,
            ApiError::TooManyAttempts => StatusCode::TOO_MANY_REQUESTS,
            ApiError::Forbidden(_) => StatusCode::FORBIDDEN,
            ApiError::Internal(_) | ApiError::Database(_) => {
                tracing::error!("{self}");
                StatusCode::INTERNAL_SERVER_ERROR
            }
        };
        let message = match &self {
            // Don't leak internals to clients.
            ApiError::Internal(_) | ApiError::Database(_) => {
                "something went wrong on the server".to_string()
            }
            other => other.to_string(),
        };
        (status, Json(serde_json::json!({ "error": message }))).into_response()
    }
}
