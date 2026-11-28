use crate::middleware::auth::{has_gate_access, sign_gate_token, GATE_COOKIE};
use crate::state::AppState;
use crate::views_engine::render_ejs_file;
use axum::extract::{Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{Html, IntoResponse, Json, Redirect, Response};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
pub struct GateQuery {
    pub next: Option<String>,
}

#[derive(Deserialize)]
pub struct VerifyGatePayload {
    pub answer: String,
}

pub async fn page_gate(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<GateQuery>,
) -> Result<Response, StatusCode> {
    let next_url = query
        .next
        .filter(|u| u.starts_with('/') && !u.starts_with("//"))
        .unwrap_or_else(|| "/".to_string());

    if has_gate_access(&headers, &state.config.session_secret) {
        return Ok(Redirect::to(&next_url).into_response());
    }

    let html = render_ejs_file(
        "gate.ejs",
        &json!({
            "pageTitle": "Security Check — AriseFlix",
            "nextUrl": next_url,
        }),
    )
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(Html(html).into_response())
}

pub async fn api_verify_gate(
    State(state): State<AppState>,
    Json(payload): Json<VerifyGatePayload>,
) -> Result<Response, (StatusCode, String)> {
    let normalized = payload.answer.trim();
    if !normalized.eq_ignore_ascii_case("lucky") {
        return Err((
            StatusCode::UNAUTHORIZED,
            "Incorrect security code. Please try again.".to_string(),
        ));
    }

    let token = sign_gate_token(&state.config.session_secret);
    let cookie = format!("{GATE_COOKIE}={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age=2592000");
    let mut res = Json(json!({ "ok": true })).into_response();
    res.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_str(&cookie)
            .map_err(|_| (StatusCode::INTERNAL_SERVER_ERROR, "Cookie error".to_string()))?,
    );
    Ok(res)
}
