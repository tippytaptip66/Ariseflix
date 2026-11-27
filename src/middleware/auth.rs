use axum::http::{HeaderMap, StatusCode};
use sha2::{Digest, Sha256};

pub const ADMIN_COOKIE: &str = "ariseflix_admin_session";

pub fn sign_admin_token(username: &str, secret: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"ariseflix-admin-v1:");
    hasher.update(username.as_bytes());
    hasher.update(b":");
    hasher.update(secret.as_bytes());
    let sig = hex::encode(hasher.finalize());
    format!("{username}:{sig}")
}

pub fn verify_admin_token(token: &str, secret: &str) -> Option<String> {
    let (user, _sig) = token.split_once(':')?;
    let expected = sign_admin_token(user, secret);
    if token == expected {
        Some(user.to_string())
    } else {
        None
    }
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
