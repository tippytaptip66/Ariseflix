use crate::services::movie_service;
use crate::state::AppState;
use crate::streaming::chunks::stream_telegram_range;
use crate::streaming::errors::StreamError;
use crate::streaming::range::parse_range_header;
use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::Response;

pub async fn stream_movie(
    Path(movie_id): Path<i64>,
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Response, StreamError> {
    let movie = movie_service::get_movie_by_id(&state.db, movie_id)
        .await
        .map_err(|e| StreamError::Internal(format!("Database error: {e}")))?
        .ok_or_else(|| StreamError::NotFound(format!("Movie {movie_id} not found")))?;

    if movie.file_size == 0 {
        return Err(StreamError::Internal("Movie has invalid 0-byte size".to_string()));
    }

    let range_hdr = headers
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok());

    let byte_range = parse_range_header(range_hdr, movie.file_size)
        .map_err(StreamError::InvalidRange)?;

    let client = state
        .telegram
        .get_client()
        .await
        .ok_or_else(|| StreamError::TelegramUnavailable("Media stream source is currently unavailable".to_string()))?;

    let permit = state
        .stream_semaphore
        .clone()
        .acquire_owned()
        .await
        .map_err(|_| StreamError::Internal("Stream concurrency limiter closed".to_string()))?;

    // Record view only on initial start request (bytes=0-... or no Range)
    if byte_range.start == 0 {
        let _ = movie_service::record_movie_view(&state.db, movie.id, "viewer").await;
    }

    let content_type = if movie.mime_type.is_empty() {
        "video/mp4".to_string()
    } else {
        movie.mime_type.clone()
    };
    let content_length = byte_range.content_length().to_string();
    let content_range = format!("bytes {}-{}/{}", byte_range.start, byte_range.end, movie.file_size);

    let chunk_stream = stream_telegram_range(
        client,
        state.telegram.clone(),
        state.db.clone(),
        movie,
        byte_range,
        state.config.stream_chunk_size,
        permit,
    );

    let status = if byte_range.is_partial {
        StatusCode::PARTIAL_CONTENT
    } else {
        StatusCode::OK
    };

    let mut response = Response::new(Body::from_stream(chunk_stream));
    *response.status_mut() = status;
    let hdrs = response.headers_mut();
    hdrs.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    if let Ok(ct) = HeaderValue::from_str(&content_type) {
        hdrs.insert(header::CONTENT_TYPE, ct);
    }
    if let Ok(cl) = HeaderValue::from_str(&content_length) {
        hdrs.insert(header::CONTENT_LENGTH, cl);
    }
    if byte_range.is_partial {
        if let Ok(cr) = HeaderValue::from_str(&content_range) {
            hdrs.insert(header::CONTENT_RANGE, cr);
        }
    }

    Ok(response)
}
