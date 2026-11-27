use crate::config::AppConfig;
use crate::telegram::TelegramManager;
use sqlx::MySqlPool;
use std::sync::Arc;
use tokio::sync::Semaphore;

#[derive(Clone)]
pub struct AppState {
    pub config: AppConfig,
    pub db: MySqlPool,
    pub telegram: Arc<TelegramManager>,
    pub stream_semaphore: Arc<Semaphore>,
}
