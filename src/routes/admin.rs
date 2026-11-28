use crate::database::models::{AdminUser, UpdateMoviePayload};
use crate::middleware::auth::{require_admin, sign_admin_token, ADMIN_COOKIE};
use crate::services::{movie_service, telegram_service};
use crate::state::AppState;
use crate::views_engine::render_ejs_file;
use argon2::{Argon2, PasswordHash, PasswordVerifier};
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{Html, IntoResponse, Json, Redirect, Response};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
pub struct AdminLoginPayload {
    pub username: String,
    pub password: String,
}

#[derive(Deserialize)]
pub struct CreateCategoryPayload {
    pub name: String,
}

pub async fn page_admin_login() -> Result<Html<String>, StatusCode> {
    let html = render_ejs_file(
        "admin/login.ejs",
        &json!({ "pageTitle": "Admin Login — AriseFlix" }),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Html(html))
}

pub async fn page_admin_dashboard(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Response, StatusCode> {
    if require_admin(&headers, &state.config.session_secret).is_err() {
        return Ok(Redirect::to("/admin/login").into_response());
    }

    let (total_movies, total_views) = movie_service::get_stats(&state.db)
        .await
        .unwrap_or((0, 0));
    let movies = movie_service::list_movies(&state.db, None, 1000, 0, false)
        .await
        .unwrap_or_default();
    let published_count = movies.iter().filter(|m| m.is_published).count();
    let pending_count = movies.len().saturating_sub(published_count);
    let categories = movie_service::list_categories(&state.db)
        .await
        .unwrap_or_default();
    let logs = movie_service::list_sync_logs(&state.db)
        .await
        .unwrap_or_default();
    let tg_status = state.telegram.status().await;

    let html = render_ejs_file(
        "admin/dashboard.ejs",
        &json!({
            "pageTitle": "Admin Dashboard — AriseFlix",
            "totalMovies": total_movies,
            "publishedCount": published_count,
            "pendingCount": pending_count,
            "totalViews": total_views,
            "movies": movies,
            "categories": categories,
            "syncLogs": logs,
            "telegramStatus": tg_status,
        }),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok(Html(html).into_response())
}

pub async fn api_admin_login(
    State(state): State<AppState>,
    Json(payload): Json<AdminLoginPayload>,
) -> Result<Response, StatusCode> {
    let admin = sqlx::query_as::<_, AdminUser>(
        "SELECT * FROM admins WHERE username = ? LIMIT 1",
    )
    .bind(payload.username.trim())
    .fetch_optional(&state.db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    .ok_or(StatusCode::UNAUTHORIZED)?;

    let parsed = PasswordHash::new(&admin.password_hash)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Argon2::default()
        .verify_password(payload.password.as_bytes(), &parsed)
        .map_err(|_| StatusCode::UNAUTHORIZED)?;

    let token = sign_admin_token(&admin.username, &state.config.session_secret);
    let cookie = format!("{ADMIN_COOKIE}={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age=86400");
    let mut res = Json(json!({ "ok": true })).into_response();
    res.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_str(&cookie).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?,
    );
    Ok(res)
}

pub async fn api_admin_logout() -> Response {
    let cookie = format!("{ADMIN_COOKIE}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0");
    let mut res = Json(json!({ "ok": true })).into_response();
    if let Ok(val) = HeaderValue::from_str(&cookie) {
        res.headers_mut().insert(header::SET_COOKIE, val);
    }
    res
}

pub async fn api_telegram_status(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, StatusCode> {
    require_admin(&headers, &state.config.session_secret)?;
    Ok(Json(state.telegram.status().await))
}

pub async fn api_telegram_sync(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    require_admin(&headers, &state.config.session_secret)
        .map_err(|s| (s, "Unauthorized".to_string()))?;
    let report = telegram_service::run_channel_sync(&state.telegram, &state.db)
        .await
        .map_err(|e| (StatusCode::BAD_GATEWAY, e))?;
    Ok(Json(json!({ "ok": true, "report": report })))
}

pub async fn api_admin_list_movies(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, StatusCode> {
    require_admin(&headers, &state.config.session_secret)?;
    let movies = movie_service::list_movies(&state.db, None, 1000, 0, false)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let (total_movies, total_views) = movie_service::get_stats(&state.db)
        .await
        .unwrap_or((0, 0));
    Ok(Json(json!({
        "movies": movies,
        "stats": { "total_movies": total_movies, "total_views": total_views }
    })))
}

#[derive(Deserialize)]
pub struct PublishPayload {
    pub is_published: bool,
}

pub async fn api_admin_publish_movie(
    Path(id): Path<i64>,
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<PublishPayload>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    require_admin(&headers, &state.config.session_secret)?;
    let ok = movie_service::set_movie_published(&state.db, id, payload.is_published)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if !ok {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok(Json(json!({ "ok": true, "is_published": payload.is_published })))
}

pub async fn api_admin_approve_all(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, StatusCode> {
    require_admin(&headers, &state.config.session_secret)?;
    let updated = movie_service::approve_all_pending_movies(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(json!({ "ok": true, "approved_count": updated })))
}

pub async fn api_admin_clear_chat(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, StatusCode> {
    require_admin(&headers, &state.config.session_secret)?;
    sqlx::query("DELETE FROM chat_messages")
        .execute(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn api_admin_upload_poster(
    Path(id): Path<i64>,
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    require_admin(&headers, &state.config.session_secret)
        .map_err(|s| (s, "Unauthorized".to_string()))?;

    if body.is_empty() || body.len() > 10 * 1024 * 1024 {
        return Err((
            StatusCode::BAD_REQUEST,
            "Poster image must be between 1 byte and 10 MB.".to_string(),
        ));
    }

    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("image/jpeg")
        .split(';')
        .next()
        .unwrap_or("image/jpeg")
        .trim()
        .to_string();

    if !content_type.starts_with("image/") {
        return Err((
            StatusCode::BAD_REQUEST,
            "Only image files (JPG, PNG, WebP) are supported.".to_string(),
        ));
    }

    sqlx::query(
        "INSERT INTO movie_posters (movie_id, mime_type, image_data) VALUES (?, ?, ?) ON DUPLICATE KEY UPDATE mime_type = VALUES(mime_type), image_data = VALUES(image_data)",
    )
    .bind(id)
    .bind(&content_type)
    .bind(body.as_ref())
    .execute(&state.db)
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("DB error: {e}")))?;

    let ver = chrono::Utc::now().timestamp();
    let poster_url = format!("/posters/{id}?v={ver}");

    let res = sqlx::query("UPDATE movies SET poster = ? WHERE id = ?")
        .bind(&poster_url)
        .bind(id)
        .execute(&state.db)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("DB error: {e}")))?;

    if res.rows_affected() == 0 {
        return Err((StatusCode::NOT_FOUND, "Movie not found.".to_string()));
    }

    Ok(Json(json!({
        "ok": true,
        "poster": poster_url,
    })))
}

pub async fn api_admin_update_movie(
    Path(id): Path<i64>,
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<UpdateMoviePayload>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    require_admin(&headers, &state.config.session_secret)?;
    let ok = movie_service::update_movie(&state.db, id, &payload)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if !ok {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok(Json(json!({ "ok": true })))
}

pub async fn api_admin_delete_movie(
    Path(id): Path<i64>,
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, StatusCode> {
    require_admin(&headers, &state.config.session_secret)?;
    let ok = movie_service::delete_movie(&state.db, id)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    if !ok {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok(Json(json!({ "ok": true })))
}

pub async fn api_admin_add_category(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<CreateCategoryPayload>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    require_admin(&headers, &state.config.session_secret)?;
    if payload.name.trim().is_empty() {
        return Err(StatusCode::BAD_REQUEST);
    }
    movie_service::add_category(&state.db, &payload.name)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(json!({ "ok": true })))
}

pub async fn api_admin_sync_logs(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, StatusCode> {
    require_admin(&headers, &state.config.session_secret)?;
    let logs = movie_service::list_sync_logs(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(json!({ "logs": logs })))
}
