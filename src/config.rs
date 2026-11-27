use std::env;

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub database_url: String,
    pub server_host: String,
    pub server_port: u16,
    pub telegram_api_id: Option<i32>,
    pub telegram_api_hash: String,
    pub telegram_phone_number: String,
    pub telegram_channel_username: String,
    pub telegram_session_file: String,
    pub session_secret: String,
    pub admin_username: String,
    pub admin_password: String,
    pub max_concurrent_streams: usize,
    pub stream_chunk_size: usize,
}

impl AppConfig {
    pub fn from_env() -> Self {
        let _ = dotenvy::dotenv();

        let telegram_api_id = env::var("TELEGRAM_API_ID")
            .ok()
            .and_then(|v| v.trim().parse::<i32>().ok());

        Self {
            database_url: env::var("DATABASE_URL")
                .unwrap_or_else(|_| "mysql://root:@localhost/telegram_movie_streaming".to_string()),
            server_host: env::var("SERVER_HOST").unwrap_or_else(|_| "127.0.0.1".to_string()),
            server_port: env::var("SERVER_PORT")
                .ok()
                .and_then(|v| v.parse::<u16>().ok())
                .unwrap_or(3000),
            telegram_api_id,
            telegram_api_hash: env::var("TELEGRAM_API_HASH").unwrap_or_default(),
            telegram_phone_number: env::var("TELEGRAM_PHONE_NUMBER").unwrap_or_default(),
            telegram_channel_username: env::var("TELEGRAM_CHANNEL_USERNAME")
                .unwrap_or_default()
                .trim_start_matches('@')
                .to_string(),
            telegram_session_file: env::var("TELEGRAM_SESSION_FILE")
                .unwrap_or_else(|_| "data/telegram.session".to_string()),
            session_secret: env::var("SESSION_SECRET")
                .unwrap_or_else(|_| "arise-dev-session-secret-change-me".to_string()),
            admin_username: env::var("ADMIN_USERNAME").unwrap_or_else(|_| "admin".to_string()),
            admin_password: env::var("ADMIN_PASSWORD").unwrap_or_else(|_| "arise2026".to_string()),
            max_concurrent_streams: env::var("MAX_CONCURRENT_STREAMS")
                .ok()
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(32),
            stream_chunk_size: env::var("STREAM_CHUNK_SIZE")
                .ok()
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(512 * 1024)
                .clamp(4096, 512 * 1024),
        }
    }
}
