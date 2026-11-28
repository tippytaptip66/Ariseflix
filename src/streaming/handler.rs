use crate::middleware::auth::{extract_viewer_token, generate_viewer_token, has_gate_access, VIEWER_COOKIE};
use crate::services::movie_service;
use crate::state::AppState;
use crate::streaming::chunks::stream_telegram_range;
use crate::streaming::errors::StreamError;
use crate::streaming::range::parse_range_header;
use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Json, Response};
use serde::Deserialize;
use serde_json::json;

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

#[derive(Deserialize)]
pub struct HlsStartPayload {
    pub ss: Option<u64>,
    pub allow_hevc: Option<bool>,
}

pub async fn start_hls_compat(
    Path(movie_id): Path<i64>,
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<HlsStartPayload>,
) -> Result<Response, StatusCode> {
    if !has_gate_access(&headers, &state.config.session_secret) {
        return Err(StatusCode::UNAUTHORIZED);
    }

    let _movie = movie_service::get_published_movie_by_id(&state.db, movie_id)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::NOT_FOUND)?;

    let (viewer_key, is_new) = match extract_viewer_token(&headers) {
        Some(v) => (v, false),
        None => (generate_viewer_token(), true),
    };

    let info = state
        .hls
        .start_session_async(
            state.config.server_port,
            movie_id,
            payload.ss.unwrap_or(0),
            payload.allow_hevc.unwrap_or(false),
            &viewer_key,
        )
        .await
        .map_err(|err| {
            tracing::error!(movie_id, "Failed to queue HLS compat stream: {err}");
            StatusCode::SERVICE_UNAVAILABLE
        })?;

    let mut res = Json(json!(info)).into_response();
    if is_new {
        let cookie = format!(
            "{VIEWER_COOKIE}={viewer_key}; Path=/; HttpOnly; SameSite=Lax; Max-Age=31536000"
        );
        if let Ok(val) = HeaderValue::from_str(&cookie) {
            res.headers_mut().insert(header::SET_COOKIE, val);
        }
    }
    Ok(res)
}

pub async fn status_hls_compat(
    Path((movie_id, session_id)): Path<(i64, String)>,
    State(state): State<AppState>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let status = state
        .hls
        .get_status(movie_id, &session_id)
        .await
        .ok_or(StatusCode::NOT_FOUND)?;
    Ok(Json(json!(status)))
}

pub async fn stop_hls_compat(
    Path((_movie_id, session_id)): Path<(i64, String)>,
    State(state): State<AppState>,
) -> StatusCode {
    state.hls.stop_session(&session_id).await;
    StatusCode::NO_CONTENT
}

pub async fn serve_hls_file(
    Path((movie_id, session_id, file)): Path<(i64, String, String)>,
    State(state): State<AppState>,
) -> Result<Response, StatusCode> {
    let (bytes, content_type) = state
        .hls
        .read_hls_file(movie_id, &session_id, &file)
        .await
        .ok_or(StatusCode::NOT_FOUND)?;

    let cache = if file.ends_with(".m3u8") {
        "no-store, no-cache, must-revalidate"
    } else {
        "public, max-age=300"
    };

    let mut response = Response::new(Body::from(bytes));
    *response.status_mut() = StatusCode::OK;
    let hdrs = response.headers_mut();
    hdrs.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    hdrs.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    Ok(response)
}
