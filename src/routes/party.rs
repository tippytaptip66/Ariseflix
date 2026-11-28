use crate::state::{AppState, PartyRoom};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::Json;
use chrono::Utc;
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::collections::HashMap;

#[derive(Deserialize)]
pub struct CreatePartyPayload {
    pub movie_id: i64,
    pub position_seconds: Option<f64>,
    pub is_playing: Option<bool>,
    pub client_id: Option<String>,
}

#[derive(Deserialize)]
pub struct SyncPartyPayload {
    pub host_token: String,
    pub position_seconds: f64,
    pub is_playing: bool,
}

#[derive(Deserialize)]
pub struct PartyClientQuery {
    pub client_id: Option<String>,
}

#[derive(Deserialize)]
pub struct LeavePartyPayload {
    pub client_id: Option<String>,
}

fn now_ms() -> i64 {
    Utc::now().timestamp_millis()
}

fn generate_code_and_token(seed: i64) -> (String, String) {
    let mut hasher = Sha256::new();
    hasher.update(now_ms().to_le_bytes());
    hasher.update(seed.to_le_bytes());
    hasher.update(rand_bytes_fallback());
    let digest = hex::encode(hasher.finalize());
    let code = digest[..6].to_uppercase();
    let token = digest[6..38].to_string();
    (code, token)
}

fn rand_bytes_fallback() -> [u8; 8] {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64)
        .unwrap_or(0);
    nanos.to_le_bytes()
}

fn prune_active_viewers(room: &mut PartyRoom, now: i64) -> usize {
    room.viewers.retain(|_, last_seen| now - *last_seen <= 15_000);
    room.viewers.len().max(1)
}

pub async fn api_party_create(
    State(state): State<AppState>,
    Json(payload): Json<CreatePartyPayload>,
) -> Json<serde_json::Value> {
    let now = now_ms();
    let (code, host_token) = generate_code_and_token(payload.movie_id);
    let mut viewers = HashMap::new();
    if let Some(cid) = payload.client_id.filter(|s| !s.trim().is_empty()) {
        viewers.insert(cid, now);
    }

    let room = PartyRoom {
        code: code.clone(),
        movie_id: payload.movie_id,
        host_token: host_token.clone(),
        position_seconds: payload.position_seconds.unwrap_or(0.0).max(0.0),
        is_playing: payload.is_playing.unwrap_or(false),
        updated_at_ms: now,
        viewers,
    };

    let mut store = state.parties.write().await;
    // Prune rooms inactive for over 6 hours
    store.retain(|_, r| now - r.updated_at_ms <= 6 * 3600 * 1000);
    let viewer_count = room.viewers.len().max(1);
    store.insert(code.clone(), room);

    Json(json!({
        "ok": true,
        "code": code,
        "host_token": host_token,
        "movie_id": payload.movie_id,
        "position_seconds": payload.position_seconds.unwrap_or(0.0).max(0.0),
        "is_playing": payload.is_playing.unwrap_or(false),
        "viewer_count": viewer_count,
    }))
}

pub async fn api_party_state(
    Path(code): Path<String>,
    Query(q): Query<PartyClientQuery>,
    State(state): State<AppState>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let key = code.trim().to_uppercase();
    let now = now_ms();
    let mut store = state.parties.write().await;
    let room = store.get_mut(&key).ok_or(StatusCode::NOT_FOUND)?;

    if let Some(cid) = q.client_id.filter(|s| !s.trim().is_empty()) {
        room.viewers.insert(cid, now);
    }
    let viewer_count = prune_active_viewers(room, now);

    let elapsed_secs = if room.is_playing {
        ((now - room.updated_at_ms).max(0) as f64) / 1000.0
    } else {
        0.0
    };
    let live_position = (room.position_seconds + elapsed_secs).max(0.0);

    Ok(Json(json!({
        "code": room.code,
        "movie_id": room.movie_id,
        "position_seconds": live_position,
        "is_playing": room.is_playing,
        "viewer_count": viewer_count,
        "updated_at_ms": room.updated_at_ms,
    })))
}

pub async fn api_party_sync(
    Path(code): Path<String>,
    State(state): State<AppState>,
    Json(payload): Json<SyncPartyPayload>,
) -> Result<Json<serde_json::Value>, StatusCode> {
    let key = code.trim().to_uppercase();
    let now = now_ms();
    let mut store = state.parties.write().await;
    let room = store.get_mut(&key).ok_or(StatusCode::NOT_FOUND)?;

    if room.host_token != payload.host_token {
        return Err(StatusCode::FORBIDDEN);
    }

    room.position_seconds = payload.position_seconds.max(0.0);
    room.is_playing = payload.is_playing;
    room.updated_at_ms = now;
    let viewer_count = prune_active_viewers(room, now);

    Ok(Json(json!({
        "ok": true,
        "viewer_count": viewer_count,
    })))
}

pub async fn api_party_leave(
    Path(code): Path<String>,
    State(state): State<AppState>,
    Json(payload): Json<LeavePartyPayload>,
) -> Json<serde_json::Value> {
    let key = code.trim().to_uppercase();
    if let Some(cid) = payload.client_id {
        let mut store = state.parties.write().await;
        if let Some(room) = store.get_mut(&key) {
            room.viewers.remove(&cid);
        }
    }
    Json(json!({ "ok": true }))
}
