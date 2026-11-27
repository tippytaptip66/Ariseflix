use crate::config::AppConfig;
use grammers_client::media::Downloadable;
use grammers_client::{Client, SenderPool};
use grammers_session::storages::SqliteSession;
use grammers_tl_types as tl;
use std::path::Path;
use std::sync::Arc;
use tokio::sync::RwLock;

#[derive(Clone)]
pub struct TelegramDocumentRef {
    pub document_id: i64,
    pub access_hash: i64,
    pub file_reference: Vec<u8>,
    pub file_size: u64,
}

impl Downloadable for TelegramDocumentRef {
    fn to_raw_input_location(&self) -> Option<tl::enums::InputFileLocation> {
        Some(
            tl::types::InputDocumentFileLocation {
                id: self.document_id,
                access_hash: self.access_hash,
                file_reference: self.file_reference.clone(),
                thumb_size: String::new(),
            }
            .into(),
        )
    }

    fn size(&self) -> Option<usize> {
        usize::try_from(self.file_size).ok()
    }
}

pub struct TelegramManager {
    pub client: RwLock<Option<Client>>,
    pub session_path: String,
    pub api_id: Option<i32>,
    pub api_hash: String,
    pub channel_username: String,
}

impl TelegramManager {
    pub async fn connect_from_config(config: &AppConfig) -> Arc<Self> {
        let manager = Arc::new(Self {
            client: RwLock::new(None),
            session_path: config.telegram_session_file.clone(),
            api_id: config.telegram_api_id,
            api_hash: config.telegram_api_hash.clone(),
            channel_username: config.telegram_channel_username.clone(),
        });

        let Some(api_id) = config.telegram_api_id else {
            tracing::warn!("TELEGRAM_API_ID not set; Telegram MTProto client starting in offline/unconfigured mode");
            return manager;
        };

        if config.telegram_api_hash.trim().is_empty() {
            tracing::warn!("TELEGRAM_API_HASH not set; Telegram MTProto client starting in offline/unconfigured mode");
            return manager;
        }

        if let Some(parent) = Path::new(&config.telegram_session_file).parent() {
            let _ = std::fs::create_dir_all(parent);
        }

        match SqliteSession::open(&config.telegram_session_file).await {
            Ok(session) => {
                let session = Arc::new(session);
                let pool = SenderPool::new(Arc::clone(&session), api_id);
                let client = Client::new(pool.handle);
                tokio::spawn(async move {
                    let _ = pool.runner.run().await;
                });
                let mut guard = manager.client.write().await;
                *guard = Some(client);
                tracing::info!("Telegram MTProto SenderPool connected (session: {})", config.telegram_session_file);
            }
            Err(err) => {
                tracing::error!("Failed to open Telegram SQLite session: {err}");
            }
        }

        manager
    }

    pub async fn get_client(&self) -> Option<Client> {
        self.client.read().await.clone()
    }

    pub async fn status(&self) -> serde_json::Value {
        let client = self.get_client().await;
        let (connected, authorized) = match client {
            Some(c) => match c.is_authorized().await {
                Ok(auth) => (true, auth),
                Err(_) => (false, false),
            },
            None => (false, false),
        };
        serde_json::json!({
            "configured": self.api_id.is_some() && !self.api_hash.is_empty(),
            "connected": connected,
            "authorized": authorized,
            "channel_username": self.channel_username,
        })
    }
}
