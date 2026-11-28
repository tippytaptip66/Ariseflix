use crate::config::AppConfig;
use crate::streaming::hls::HlsManager;
use crate::telegram::TelegramManager;
use sqlx::MySqlPool;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{RwLock, Semaphore};

#[derive(Debug, Clone)]
pub struct PartyRoom {
    pub code: String,
    pub movie_id: i64,
    pub host_token: String,
    pub position_seconds: f64,
    pub is_playing: bool,
    pub updated_at_ms: i64,
    pub viewers: HashMap<String, i64>,
}

pub type PartyStore = Arc<RwLock<HashMap<String, PartyRoom>>>;

#[derive(Clone)]
pub struct AppState {
    pub config: AppConfig,
    pub db: MySqlPool,
    pub telegram: Arc<TelegramManager>,
    pub stream_semaphore: Arc<Semaphore>,
    pub parties: PartyStore,
    pub hls: Arc<HlsManager>,
}
