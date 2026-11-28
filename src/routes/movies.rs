use crate::middleware::auth::{
    extract_viewer_token, generate_viewer_token, has_gate_access, VIEWER_COOKIE,
};
use crate::services::movie_service;
use crate::state::AppState;
use crate::views_engine::render_ejs_file;
use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{Html, IntoResponse, Json, Redirect, Response};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
pub struct ListParams {
    pub category: Option<String>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

#[derive(Deserialize)]
pub struct SearchParams {
    pub q: Option<String>,
}

#[derive(Deserialize)]
pub struct WatchHistoryPayload {
    pub position_seconds: f64,
    pub duration_seconds: Option<f64>,
}

#[derive(Deserialize)]
pub struct RateMoviePayload {
    pub rating: i8,
}

fn gate_redirect(path: &str) -> Response {
    let encoded = urlencoding_path(path);
    Redirect::to(&format!("/gate?next={encoded}")).into_response()
}

fn urlencoding_path(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'/' => {
                out.push(b as char);
            }
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

fn format_resume_label(position_seconds: f64) -> String {
    let secs = position_seconds.max(0.0).floor() as i64;
    if secs < 5 {
        return "Not watched yet".to_string();
    }
    let mins = secs / 60;
    let rem_secs = secs % 60;
    if mins > 0 {
        format!("Resume at {mins} min ({mins}:{rem_secs:02})")
    } else {
        format!("Resume at {rem_secs}s")
    }
}

pub async fn page_home(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Response, StatusCode> {
    if !has_gate_access(&headers, &state.config.session_secret) {
        return Ok(gate_redirect("/"));
    }

    let movies = movie_service::list_movies(&state.db, None, 48, 0, true)
        .await
        .unwrap_or_default();
    let categories = movie_service::list_categories(&state.db)
        .await
        .unwrap_or_default();
    let featured = movies.first().cloned();
    let html = render_ejs_file(
        "home.ejs",
        &json!({
            "pageTitle": "AriseFlix — Private Cloud Streaming",
            "featured": featured,
            "hasFeatured": featured.is_some(),
            "movies": movies,
            "categories": categories,
        }),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Html(html).into_response())
}

pub async fn page_movies(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<ListParams>,
) -> Result<Response, StatusCode> {
    if !has_gate_access(&headers, &state.config.session_secret) {
        return Ok(gate_redirect("/movies"));
    }

    let movies = movie_service::list_movies(
        &state.db,
        params.category.as_deref(),
        params.limit.unwrap_or(1000),
        params.offset.unwrap_or(0),
        true,
    )
    .await
    .unwrap_or_default();
    let categories = movie_service::list_categories(&state.db)
        .await
        .unwrap_or_default();
    let html = render_ejs_file(
        "movies.ejs",
        &json!({
            "pageTitle": "AriseFlix — Browse Movies",
            "selectedCategory": params.category.unwrap_or_else(|| "All".to_string()),
            "movies": movies,
            "categories": categories,
        }),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Html(html).into_response())
}

pub async fn page_movie_details(
    Path(id): Path<i64>,
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Response, StatusCode> {
    if !has_gate_access(&headers, &state.config.session_secret) {
        return Ok(gate_redirect(&format!("/movies/{id}")));
    }

    let movie = movie_service::get_published_movie_by_id(&state.db, id)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::NOT_FOUND)?;

    let viewer_opt = extract_viewer_token(&headers);
    let resume_pos = if let Some(viewer) = viewer_opt.as_deref() {
        movie_service::get_watch_progress(&state.db, viewer, id)
            .await
            .ok()
            .flatten()
            .map(|(p, _)| p)
            .unwrap_or(0.0)
    } else {
        0.0
    };
    let (avg_rating, rating_count, user_rating) =
        movie_service::get_movie_rating_summary(&state.db, id, viewer_opt.as_deref())
            .await
            .unwrap_or((0.0, 0, 0));

    let resume_label = format_resume_label(resume_pos);
    let html = render_ejs_file(
        "movie-details.ejs",
        &json!({
            "pageTitle": format!("{} — AriseFlix", movie.title),
            "movie": movie,
            "resumeLabel": resume_label,
            "hasResume": resume_pos >= 5.0,
            "avgRating": format!("{:.1}", avg_rating),
            "ratingCount": rating_count,
            "userRating": user_rating,
        }),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Html(html).into_response())
}

pub async fn page_watch(
    Path(id): Path<i64>,
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Response, StatusCode> {
    if !has_gate_access(&headers, &state.config.session_secret) {
        return Ok(gate_redirect(&format!("/watch/{id}")));
    }

    let movie = movie_service::get_published_movie_by_id(&state.db, id)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::NOT_FOUND)?;

    let viewer_opt = extract_viewer_token(&headers);
    let resume_pos = if let Some(viewer) = viewer_opt.as_deref() {
        movie_service::get_watch_progress(&state.db, viewer, id)
            .await
            .ok()
            .flatten()
            .map(|(p, _)| p)
            .unwrap_or(0.0)
    } else {
        0.0
    };
    let (avg_rating, rating_count, user_rating) =
        movie_service::get_movie_rating_summary(&state.db, id, viewer_opt.as_deref())
            .await
            .unwrap_or((0.0, 0, 0));
    let resume_seconds = resume_pos.max(0.0).floor() as i64;
    let resume_label = format_resume_label(resume_pos);

    let html = render_ejs_file(
        "watch.ejs",
        &json!({
            "pageTitle": format!("Watch {} — AriseFlix", movie.title),
            "movie": movie,
            "resumeSeconds": resume_seconds,
            "resumeLabel": resume_label,
            "avgRating": format!("{:.1}", avg_rating),
            "ratingCount": rating_count,
            "userRating": user_rating,
        }),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Html(html).into_response())
}

pub async fn api_save_watch_progress(
    Path(id): Path<i64>,
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<WatchHistoryPayload>,
) -> Result<Response, StatusCode> {
    if !has_gate_access(&headers, &state.config.session_secret) {
        return Err(StatusCode::UNAUTHORIZED);
    }

    let (viewer, is_new) = match extract_viewer_token(&headers) {
        Some(v) => (v, false),
        None => (generate_viewer_token(), true),
    };

    movie_service::upsert_watch_progress(
        &state.db,
        &viewer,
        id,
        payload.position_seconds,
        payload.duration_seconds.unwrap_or(0.0),
    )
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let mut res = Json(json!({
        "ok": true,
        "resumeLabel": format_resume_label(payload.position_seconds),
    }))
    .into_response();

    if is_new {
        let cookie = format!(
            "{VIEWER_COOKIE}={viewer}; Path=/; HttpOnly; SameSite=Lax; Max-Age=31536000"
        );
        if let Ok(val) = HeaderValue::from_str(&cookie) {
            res.headers_mut().insert(header::SET_COOKIE, val);
        }
    }

    Ok(res)
}

pub async fn api_rate_movie(
    Path(id): Path<i64>,
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<RateMoviePayload>,
) -> Result<Response, StatusCode> {
    if !has_gate_access(&headers, &state.config.session_secret) {
        return Err(StatusCode::UNAUTHORIZED);
    }
    if !(1..=5).contains(&payload.rating) {
        return Err(StatusCode::BAD_REQUEST);
    }

    let (viewer, is_new) = match extract_viewer_token(&headers) {
        Some(v) => (v, false),
        None => (generate_viewer_token(), true),
    };

    movie_service::upsert_movie_rating(&state.db, &viewer, id, payload.rating)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let (avg, count, user_rating) =
        movie_service::get_movie_rating_summary(&state.db, id, Some(&viewer))
            .await
            .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let mut res = Json(json!({
        "ok": true,
        "average": format!("{:.1}", avg),
        "count": count,
        "userRating": user_rating,
    }))
    .into_response();

    if is_new {
        let cookie = format!(
            "{VIEWER_COOKIE}={viewer}; Path=/; HttpOnly; SameSite=Lax; Max-Age=31536000"
        );
        if let Ok(val) = HeaderValue::from_str(&cookie) {
            res.headers_mut().insert(header::SET_COOKIE, val);
        }
    }

    Ok(res)
}

pub async fn api_list_movies(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<ListParams>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    if !has_gate_access(&headers, &state.config.session_secret) {
        return Err(StatusCode::UNAUTHORIZED);
    }
    let movies = movie_service::list_movies(
        &state.db,
        params.category.as_deref(),
        params.limit.unwrap_or(200).min(1000),
        params.offset.unwrap_or(0).max(0),
        true,
    )
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(json!({ "movies": movies })))
}

pub async fn api_get_movie(
    Path(id): Path<i64>,
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, StatusCode> {
    if !has_gate_access(&headers, &state.config.session_secret) {
        return Err(StatusCode::UNAUTHORIZED);
    }
    let movie = movie_service::get_published_movie_by_id(&state.db, id)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
        .ok_or(StatusCode::NOT_FOUND)?;
    Ok(Json(json!({ "movie": movie })))
}

pub async fn api_search_movies(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<SearchParams>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    if !has_gate_access(&headers, &state.config.session_secret) {
        return Err(StatusCode::UNAUTHORIZED);
    }
    let q = params.q.unwrap_or_default();
    let movies = movie_service::search_movies(&state.db, &q)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(json!({ "movies": movies })))
}

pub async fn api_list_categories(
    State(state): State<AppState>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let categories = movie_service::list_categories(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(json!({ "categories": categories })))
}

pub async fn get_uploaded_poster(
    Path(id): Path<i64>,
    State(state): State<AppState>,
) -> Result<Response, StatusCode> {
    let row: Option<(String, Vec<u8>)> = sqlx::query_as(
        "SELECT mime_type, image_data FROM movie_posters WHERE movie_id = ? LIMIT 1",
    )
    .bind(id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let Some((mime_type, data)) = row else {
        return Err(StatusCode::NOT_FOUND);
    };

    let mut res = Response::new(Body::from(data));
    if let Ok(ct) = HeaderValue::from_str(&mime_type) {
        res.headers_mut().insert(header::CONTENT_TYPE, ct);
    }
    res.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=86400"),
    );
    Ok(res)
}
