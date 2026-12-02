use crate::middleware::auth::{extract_viewer_token, generate_viewer_token, has_gate_access, VIEWER_COOKIE};
use crate::services::movie_service;
use crate::state::AppState;
use crate::streaming::chunks::stream_telegram_range;
use crate::streaming::errors::StreamError;
use crate::streaming::hls::mime_to_ffmpeg_input_format;
use crate::streaming::pipe;
use crate::streaming::range::parse_range_header;
use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Json, Response};
use bytes::Bytes;
use futures::stream;
use serde::Deserialize;
use serde_json::json;
use std::process::Stdio;
use tokio::io::AsyncReadExt;
use tokio::process::Command;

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
            state.clone(),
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

#[derive(Deserialize)]
pub struct FastMp4Query {
    pub ss: Option<u64>,
}

/// 25-second preview clip piped directly from Telegram, starting at the middle of the movie.
/// Used for hover previews on movie cards.
pub async fn stream_preview(
    Path(movie_id): Path<i64>,
    State(state): State<AppState>,
) -> Result<Response, StatusCode> {
    let movie = movie_service::get_published_movie_by_id(&state.db, movie_id)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::NOT_FOUND)?;

    let client = state
        .telegram
        .get_client()
        .await
        .ok_or(StatusCode::SERVICE_UNAVAILABLE)?;

    // Use try_acquire so hovering never blocks or delays the main stream
    let permit = state
        .stream_semaphore
        .clone()
        .try_acquire_owned()
        .map_err(|_| StatusCode::TOO_MANY_REQUESTS)?;

    // Seek to the middle of the movie.
    // If duration is stored use it; otherwise fall back to 40% of file bytes.
    let start_sec: u64 = if movie.duration > 60 {
        (movie.duration as u64) / 2
    } else {
        0
    };

    // Byte offset: start at 40% of file when no timestamp seek is needed
    // (ffmpeg will scan forward to the nearest keyframe from this offset)
    let byte_offset: u64 = if start_sec == 0 {
        movie.file_size * 2 / 5
    } else {
        0 // let ffmpeg handle -ss seeking from byte 0
    };

    let input_fmt = mime_to_ffmpeg_input_format(&movie.mime_type);

    let mut args: Vec<String> = vec![
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-probesize".into(),
        "50000000".into(),
        "-analyzeduration".into(),
        "10000000".into(),
    ];

    if start_sec > 0 {
        args.push("-ss".into());
        args.push(start_sec.to_string());
    }

    args.extend([
        "-f".into(),
        input_fmt.into(),
        "-i".into(),
        "pipe:0".into(),
        "-map".into(),
        "0:v:0".into(),
        "-map".into(),
        "0:a:0?".into(),
        "-sn".into(),
        "-dn".into(),
        "-t".into(),
        "25".into(), // 25-second preview clip
        "-c:v".into(),
        "libx264".into(),
        "-preset".into(),
        "ultrafast".into(),
        "-crf".into(),
        "30".into(),
        "-pix_fmt".into(),
        "yuv420p".into(),
        "-vf".into(),
        "scale=640:-2".into(),
        "-c:a".into(),
        "aac".into(),
        "-ac".into(),
        "2".into(),
        "-b:a".into(),
        "96k".into(),
        "-avoid_negative_ts".into(),
        "make_zero".into(),
        "-movflags".into(),
        "frag_keyframe+empty_moov+default_base_moof".into(),
        "-f".into(),
        "mp4".into(),
        "pipe:1".into(),
    ]);

    let mut child = Command::new("ffmpeg")
        .args(&args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| {
            tracing::error!(movie_id, "Failed to spawn ffmpeg for preview: {e}");
            StatusCode::SERVICE_UNAVAILABLE
        })?;

    let _feeder = pipe::spawn_telegram_to_stdin(
        &mut child,
        client,
        state.telegram.clone(),
        state.db.clone(),
        movie,
        byte_offset,
        state.config.stream_chunk_size,
        permit,
    );

    let stdout = child.stdout.take().ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    let byte_stream = stream::unfold((child, stdout), |(mut child, mut stdout)| async move {
        let mut buf = vec![0u8; 32 * 1024];
        match stdout.read(&mut buf).await {
            Ok(0) => {
                let _ = child.wait().await;
                None
            }
            Ok(n) => {
                buf.truncate(n);
                Some((Ok::<Bytes, std::io::Error>(Bytes::from(buf)), (child, stdout)))
            }
            Err(e) => Some((Err(e), (child, stdout))),
        }
    });

    let mut res = Response::new(Body::from_stream(byte_stream));
    *res.status_mut() = StatusCode::OK;
    res.headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static("video/mp4"));
    res.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(res)
}
/// pipes Telegram data directly into ffmpeg stdin (pipe:0) — no self-HTTP call,
/// no disk buffering, no polling delay.
pub async fn stream_fast_mp4(
    Path(movie_id): Path<i64>,
    State(state): State<AppState>,
    Query(query): Query<FastMp4Query>,
) -> Result<Response, StatusCode> {
    let movie = movie_service::get_published_movie_by_id(&state.db, movie_id)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::NOT_FOUND)?;

    let client = state
        .telegram
        .get_client()
        .await
        .ok_or(StatusCode::SERVICE_UNAVAILABLE)?;

    let permit = state
        .stream_semaphore
        .clone()
        .acquire_owned()
        .await
        .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;

    let start_sec = query.ss.unwrap_or(0);

    // Explicit input format hint — tells ffmpeg the container type without probing.
    // Critical for pipe:0 inputs because there's no Content-Type header to rely on.
    let input_fmt = mime_to_ffmpeg_input_format(&movie.mime_type);

    let mut args: Vec<String> = vec![
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-probesize".into(),
        "50000000".into(),
        "-analyzeduration".into(),
        "10000000".into(),
    ];

    if start_sec > 0 {
        args.push("-ss".into());
        args.push(start_sec.to_string());
    }

    args.extend([
        "-f".into(),
        input_fmt.into(),
        "-i".into(),
        "pipe:0".into(),
        "-map".into(),
        "0:v:0".into(),
        "-map".into(),
        "0:a:0?".into(),
        "-sn".into(),
        "-dn".into(),
        "-c:v".into(),
        "copy".into(),
        // Re-encode audio to AAC stereo — universally supported on Android/iOS
        "-c:a".into(),
        "aac".into(),
        "-ac".into(),
        "2".into(),
        "-b:a".into(),
        "128k".into(),
        "-avoid_negative_ts".into(),
        "make_zero".into(),
        "-movflags".into(),
        "frag_keyframe+empty_moov+default_base_moof".into(),
        "-f".into(),
        "mp4".into(),
        "pipe:1".into(),
    ]);

    let mut child = Command::new("ffmpeg")
        .args(&args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| {
            tracing::error!(movie_id, "Failed to spawn ffmpeg for fast.mp4: {e}");
            StatusCode::SERVICE_UNAVAILABLE
        })?;

    // Spawn the Telegram→stdin pipe feeder (runs in background, holds semaphore permit)
    let _feeder = pipe::spawn_telegram_to_stdin(
        &mut child,
        client,
        state.telegram.clone(),
        state.db.clone(),
        movie,
        0, // stream from byte 0; ffmpeg -ss handles seeking
        state.config.stream_chunk_size,
        permit,
    );

    let stdout = child.stdout.take().ok_or(StatusCode::INTERNAL_SERVER_ERROR)?;
    let byte_stream = stream::unfold((child, stdout), |(mut child, mut stdout)| async move {
        let mut buf = vec![0u8; 64 * 1024];
        match stdout.read(&mut buf).await {
            Ok(0) => {
                let _ = child.wait().await;
                None
            }
            Ok(n) => {
                buf.truncate(n);
                Some((Ok::<Bytes, std::io::Error>(Bytes::from(buf)), (child, stdout)))
            }
            Err(e) => Some((Err(e), (child, stdout))),
        }
    });

    let mut res = Response::new(Body::from_stream(byte_stream));
    *res.status_mut() = StatusCode::OK;
    res.headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static("video/mp4"));
    res.headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    Ok(res)
}
