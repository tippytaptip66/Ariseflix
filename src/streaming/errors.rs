use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};

#[derive(Debug)]
pub enum StreamError {
    NotFound(String),
    InvalidRange(u64),
    TelegramUnavailable(String),
    RateLimited(u64),
    Internal(String),
}

impl IntoResponse for StreamError {
    fn into_response(self) -> Response {
        match self {
            StreamError::NotFound(msg) => (StatusCode::NOT_FOUND, msg).into_response(),
            StreamError::InvalidRange(total) => (
                StatusCode::RANGE_NOT_SATISFIABLE,
                [("Content-Range", format!("bytes */{total}"))],
                "Requested range not satisfiable",
            )
                .into_response(),
            StreamError::TelegramUnavailable(msg) => {
                (StatusCode::SERVICE_UNAVAILABLE, msg).into_response()
            }
            StreamError::RateLimited(secs) => (
                StatusCode::TOO_MANY_REQUESTS,
                [("Retry-After", secs.to_string())],
                format!("Telegram rate limit reached. Retry after {secs}s"),
            )
                .into_response(),
            StreamError::Internal(msg) => {
                (StatusCode::INTERNAL_SERVER_ERROR, msg).into_response()
            }
        }
    }
}
