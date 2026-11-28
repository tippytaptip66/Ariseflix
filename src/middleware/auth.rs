use axum::http::{HeaderMap, StatusCode};
use sha2::{Digest, Sha256};

pub const ADMIN_COOKIE: &str = "ariseflix_admin_session";
pub const USER_COOKIE: &str = "ariseflix_user_session";
pub const GATE_COOKIE: &str = "ariseflix_gate_pass";
pub const VIEWER_COOKIE: &str = "ariseflix_viewer_token";

fn sign_token(prefix: &str, username: &str, secret: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(prefix.as_bytes());
    hasher.update(username.as_bytes());
    hasher.update(b":");
    hasher.update(secret.as_bytes());
    let sig = hex::encode(hasher.finalize());
    format!("{username}:{sig}")
}

fn verify_token(prefix: &str, token: &str, secret: &str) -> Option<String> {
    let (user, _sig) = token.split_once(':')?;
    let expected = sign_token(prefix, user, secret);
    if token == expected {
        Some(user.to_string())
    } else {
        None
    }
}

pub fn sign_admin_token(username: &str, secret: &str) -> String {
    sign_token("ariseflix-admin-v1:", username, secret)
}

pub fn verify_admin_token(token: &str, secret: &str) -> Option<String> {
    verify_token("ariseflix-admin-v1:", token, secret)
}

pub fn sign_user_token(username: &str, secret: &str) -> String {
    sign_token("ariseflix-user-v1:", username, secret)
}

pub fn verify_user_token(token: &str, secret: &str) -> Option<String> {
    verify_token("ariseflix-user-v1:", token, secret)
}

pub fn extract_cookie<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let raw = headers.get(axum::http::header::COOKIE)?.to_str().ok()?;
    for part in raw.split(';') {
        let trimmed = part.trim();
        if let Some((k, v)) = trimmed.split_once('=') {
            if k.trim() == name {
                return Some(v.trim());
            }
        }
    }
    None
}

pub fn require_admin(headers: &HeaderMap, secret: &str) -> Result<String, StatusCode> {
    let cookie = extract_cookie(headers, ADMIN_COOKIE).ok_or(StatusCode::UNAUTHORIZED)?;
    verify_admin_token(cookie, secret).ok_or(StatusCode::UNAUTHORIZED)
}

pub fn optional_user(headers: &HeaderMap, secret: &str) -> Option<String> {
    let cookie = extract_cookie(headers, USER_COOKIE)?;
    verify_user_token(cookie, secret)
}

pub fn require_user(headers: &HeaderMap, secret: &str) -> Result<String, StatusCode> {
    optional_user(headers, secret).ok_or(StatusCode::UNAUTHORIZED)
}

pub fn sign_gate_token(secret: &str) -> String {
    sign_token("ariseflix-gate-v1:", "unlocked", secret)
}

pub fn has_gate_access(headers: &HeaderMap, secret: &str) -> bool {
    let Some(cookie) = extract_cookie(headers, GATE_COOKIE) else {
        return false;
    };
    verify_token("ariseflix-gate-v1:", cookie, secret).is_some()
}

pub fn extract_viewer_token(headers: &HeaderMap) -> Option<String> {
    extract_cookie(headers, VIEWER_COOKIE)
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && s.len() <= 120)
}

pub fn generate_viewer_token() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let mut hasher = Sha256::new();
    hasher.update(nanos.to_le_bytes());
    hex::encode(hasher.finalize())[..32].to_string()
}
