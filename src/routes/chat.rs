use crate::database::models::{ChatMessage, UserAccount};
use crate::middleware::auth::{optional_user, require_user, sign_user_token, USER_COOKIE};
use crate::state::AppState;
use crate::views_engine::render_ejs_file;
use argon2::{
    password_hash::{rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Argon2,
};
use axum::extract::State;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{Html, IntoResponse, Json, Response};
use serde::Deserialize;
use serde_json::json;

const MAX_CHAT_HISTORY: i64 = 10;

#[derive(Deserialize)]
pub struct AuthPayload {
    pub username: String,
    pub password: String,
}

#[derive(Deserialize)]
pub struct PostChatPayload {
    pub message: String,
}

fn validate_username(raw: &str) -> Result<String, (StatusCode, String)> {
    let trimmed = raw.trim();
    if trimmed.len() < 3 || trimmed.len() > 32 {
        return Err((
            StatusCode::BAD_REQUEST,
            "Username must be 3–32 characters.".to_string(),
        ));
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err((
            StatusCode::BAD_REQUEST,
            "Username can only contain letters, numbers, _ or -.".to_string(),
        ));
    }
    Ok(trimmed.to_string())
}

fn build_user_cookie(token: &str, max_age: i64) -> Result<HeaderValue, StatusCode> {
    let cookie =
        format!("{USER_COOKIE}={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age}");
    HeaderValue::from_str(&cookie).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)
}

async fn fetch_recent_messages(pool: &sqlx::MySqlPool) -> Result<Vec<ChatMessage>, sqlx::Error> {
    let mut msgs = sqlx::query_as::<_, ChatMessage>(
        "SELECT * FROM chat_messages ORDER BY id DESC LIMIT ?",
    )
    .bind(MAX_CHAT_HISTORY)
    .fetch_all(pool)
    .await?;
    msgs.reverse();
    Ok(msgs)
}

pub async fn page_chat(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Html<String>, StatusCode> {
    let current_user = optional_user(&headers, &state.config.session_secret);
    let messages = fetch_recent_messages(&state.db).await.unwrap_or_default();

    let html = render_ejs_file(
        "chat.ejs",
        &json!({
            "pageTitle": "Live Chat — AriseFlix",
            "currentUser": current_user.clone().unwrap_or_default(),
            "isSignedIn": current_user.is_some(),
            "messages": messages,
            "maxMessages": MAX_CHAT_HISTORY,
        }),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Html(html))
}

pub async fn api_chat_me(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Json<serde_json::Value> {
    let user = optional_user(&headers, &state.config.session_secret);
    Json(json!({
        "authenticated": user.is_some(),
        "username": user,
    }))
}

pub async fn api_chat_register(
    State(state): State<AppState>,
    Json(payload): Json<AuthPayload>,
) -> Result<Response, (StatusCode, String)> {
    let username = validate_username(&payload.username)?;
    if payload.password.len() < 4 || payload.password.len() > 128 {
        return Err((
            StatusCode::BAD_REQUEST,
            "Password must be at least 4 characters.".to_string(),
        ));
    }

    let existing: Option<(i64,)> =
        sqlx::query_as("SELECT id FROM users WHERE username = ? LIMIT 1")
            .bind(&username)
            .fetch_optional(&state.db)
            .await
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    if existing.is_some() {
        return Err((
            StatusCode::CONFLICT,
            "That username is already taken.".to_string(),
        ));
    }

    let salt = SaltString::generate(&mut OsRng);
    let hash = Argon2::default()
        .hash_password(payload.password.as_bytes(), &salt)
        .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "Hash error".to_string()))?
        .to_string();

    sqlx::query("INSERT INTO users (username, password_hash) VALUES (?, ?)")
        .bind(&username)
        .bind(&hash)
        .execute(&state.db)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let token = sign_user_token(&username, &state.config.session_secret);
    let cookie = build_user_cookie(&token, 604800)
        .map_err(|s| (s, "Cookie build failed".to_string()))?;
    let mut res = Json(json!({ "ok": true, "username": username })).into_response();
    res.headers_mut().insert(header::SET_COOKIE, cookie);
    Ok(res)
}

pub async fn api_chat_login(
    State(state): State<AppState>,
    Json(payload): Json<AuthPayload>,
) -> Result<Response, (StatusCode, String)> {
    let username = payload.username.trim();
    let user = sqlx::query_as::<_, UserAccount>(
        "SELECT * FROM users WHERE username = ? LIMIT 1",
    )
    .bind(username)
    .fetch_optional(&state.db)
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    .ok_or((StatusCode::UNAUTHORIZED, "Invalid username or password.".to_string()))?;

    let parsed = PasswordHash::new(&user.password_hash)
        .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "Invalid hash".to_string()))?;
    Argon2::default()
        .verify_password(payload.password.as_bytes(), &parsed)
        .map_err(|_| (StatusCode::UNAUTHORIZED, "Invalid username or password.".to_string()))?;

    let token = sign_user_token(&user.username, &state.config.session_secret);
    let cookie = build_user_cookie(&token, 604800)
        .map_err(|s| (s, "Cookie build failed".to_string()))?;
    let mut res = Json(json!({ "ok": true, "username": user.username })).into_response();
    res.headers_mut().insert(header::SET_COOKIE, cookie);
    Ok(res)
}

pub async fn api_chat_logout() -> Response {
    let mut res = Json(json!({ "ok": true })).into_response();
    if let Ok(cookie) = build_user_cookie("", 0) {
        res.headers_mut().insert(header::SET_COOKIE, cookie);
    }
    res
}

pub async fn api_chat_list(
    State(state): State<AppState>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let messages = fetch_recent_messages(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Json(json!({
        "messages": messages,
        "maxMessages": MAX_CHAT_HISTORY,
    })))
}

pub async fn api_chat_post(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<PostChatPayload>,
) -> Result<Json<serde_json::Value>, (StatusCode, String)> {
    let username = require_user(&headers, &state.config.session_secret)
        .map_err(|s| (s, "Please sign in to send messages.".to_string()))?;

    let text = payload.message.trim();
    if text.is_empty() {
        return Err((StatusCode::BAD_REQUEST, "Message cannot be empty.".to_string()));
    }
    if text.chars().count() > 500 {
        return Err((
            StatusCode::BAD_REQUEST,
            "Message cannot exceed 500 characters.".to_string(),
        ));
    }

    let user_id: Option<(i64,)> =
        sqlx::query_as("SELECT id FROM users WHERE username = ? LIMIT 1")
            .bind(&username)
            .fetch_optional(&state.db)
            .await
            .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    sqlx::query("INSERT INTO chat_messages (user_id, username, message) VALUES (?, ?, ?)")
        .bind(user_id.map(|u| u.0))
        .bind(&username)
        .bind(text)
        .execute(&state.db)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    // Keep at most 10 messages in chat history; automatically clear older messages
    sqlx::query(
        "DELETE FROM chat_messages WHERE id NOT IN (SELECT id FROM (SELECT id FROM chat_messages ORDER BY id DESC LIMIT ?) AS recent)",
    )
    .bind(MAX_CHAT_HISTORY)
    .execute(&state.db)
    .await
    .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    let messages = fetch_recent_messages(&state.db)
        .await
        .map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;

    Ok(Json(json!({
        "ok": true,
        "messages": messages,
        "maxMessages": MAX_CHAT_HISTORY,
    })))
}
