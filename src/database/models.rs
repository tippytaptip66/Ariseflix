use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct Movie {
    pub id: i64,
    pub title: String,
    pub description: String,
    pub poster: String,
    pub category: String,
    pub release_year: Option<i32>,
    #[serde(skip_serializing)]
    pub telegram_channel_id: i64,
    #[serde(skip_serializing)]
    pub telegram_message_id: i32,
    #[serde(skip_serializing)]
    pub telegram_document_id: i64,
    #[serde(skip_serializing)]
    pub telegram_access_hash: i64,
    #[serde(skip_serializing)]
    pub file_reference: Vec<u8>,
    pub file_size: u64,
    pub mime_type: String,
    pub duration: i32,
    pub width: i32,
    pub height: i32,
    pub is_published: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct Category {
    pub id: i32,
    pub name: String,
    pub slug: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct AdminUser {
    pub id: i32,
    pub username: String,
    pub password_hash: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct SyncLog {
    pub id: i64,
    pub channel_username: String,
    pub status: String,
    pub messages_scanned: i32,
    pub movies_added: i32,
    pub movies_updated: i32,
    pub error_message: Option<String>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct WatchHistory {
    pub id: i64,
    pub viewer_token: String,
    pub movie_id: i64,
    pub position_seconds: f64,
    pub duration_seconds: f64,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateMoviePayload {
    pub title: String,
    pub description: String,
    pub poster: String,
    pub category: String,
    pub release_year: Option<i32>,
    pub duration: Option<i32>,
    pub is_published: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct UserAccount {
    pub id: i64,
    pub username: String,
    #[serde(skip_serializing)]
    pub password_hash: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct ChatMessage {
    pub id: i64,
    pub user_id: Option<i64>,
    pub username: String,
    pub message: String,
    pub created_at: DateTime<Utc>,
}
