mod config;
mod database;
mod middleware;
mod routes;
mod services;
mod state;
mod streaming;
mod telegram;
mod views_engine;

use axum::{
    extract::DefaultBodyLimit,
    routing::{get, post, put},
    Router,
};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{RwLock, Semaphore};
use tower_http::services::ServeDir;
use tower_http::trace::TraceLayer;

use crate::config::AppConfig;
use crate::state::AppState;
use crate::telegram::TelegramManager;

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "telegram_movie_streaming=info,tower_http=info".into()),
        )
        .init();

    let config = AppConfig::from_env();
    tracing::info!("Connecting to MySQL at {}", config.database_url);

    let db = database::connect_and_migrate(
        &config.database_url,
        &config.admin_username,
        &config.admin_password,
    )
    .await
    .expect("Failed to connect to MySQL and run migrations");

    let telegram = TelegramManager::connect_from_config(&config).await;

    if let Some(client) = telegram.get_client().await {
        if !config.telegram_phone_number.trim().is_empty() {
            if let Err(err) = telegram::auth::interactive_login_if_needed(
                &client,
                &config.telegram_phone_number,
                &config.telegram_api_hash,
            )
            .await
            {
                tracing::warn!("Telegram interactive sign-in skipped/failed: {err}");
            }
        }
    }

    let app_state = AppState {
        config: config.clone(),
        db,
        telegram,
        stream_semaphore: Arc::new(Semaphore::new(config.max_concurrent_streams)),
        parties: Arc::new(RwLock::new(HashMap::new())),
        hls: Arc::new(streaming::hls::HlsManager::new()),
    };

    let app = Router::new()
        // Security Gate
        .route("/gate", get(routes::gate::page_gate))
        .route("/api/gate/verify", post(routes::gate::api_verify_gate))
        // EJS Page Routes
        .route("/", get(routes::movies::page_home))
        .route("/movies", get(routes::movies::page_movies))
        .route("/movies/:id", get(routes::movies::page_movie_details))
        .route("/watch/:id", get(routes::movies::page_watch))
        .route("/chat", get(routes::chat::page_chat))
        .route("/admin", get(routes::admin::page_admin_dashboard))
        .route("/admin/login", get(routes::admin::page_admin_login))
        // Public Catalog REST API
        .route("/api/movies", get(routes::movies::api_list_movies))
        .route("/api/movies/search", get(routes::movies::api_search_movies))
        .route("/api/movies/:id", get(routes::movies::api_get_movie))
        .route("/api/movies/:id/rate", post(routes::movies::api_rate_movie))
        .route("/api/watch-history/:id", post(routes::movies::api_save_watch_progress))
        .route("/api/categories", get(routes::movies::api_list_categories))
        // Public Chat & User Auth API
        .route("/api/chat/me", get(routes::chat::api_chat_me))
        .route("/api/chat/register", post(routes::chat::api_chat_register))
        .route("/api/chat/login", post(routes::chat::api_chat_login))
        .route("/api/chat/logout", post(routes::chat::api_chat_logout))
        .route(
            "/api/chat/messages",
            get(routes::chat::api_chat_list).post(routes::chat::api_chat_post),
        )
        // Watch Party Synchronization API
        .route("/api/party/create", post(routes::party::api_party_create))
        .route("/api/party/:code", get(routes::party::api_party_state))
        .route("/api/party/:code/sync", post(routes::party::api_party_sync))
        .route("/api/party/:code/leave", post(routes::party::api_party_leave))
        // Admin API
        .route("/api/admin/login", post(routes::admin::api_admin_login))
        .route("/api/admin/logout", post(routes::admin::api_admin_logout))
        .route("/api/admin/source/status", get(routes::admin::api_telegram_status))
        .route("/api/admin/catalog/sync", post(routes::admin::api_telegram_sync))
        .route("/api/admin/movies", get(routes::admin::api_admin_list_movies))
        .route("/api/admin/movies/approve-all", post(routes::admin::api_admin_approve_all))
        .route("/api/admin/movies/:id/publish", post(routes::admin::api_admin_publish_movie))
        .route(
            "/api/admin/movies/:id/poster",
            post(routes::admin::api_admin_upload_poster).layer(DefaultBodyLimit::max(10 * 1024 * 1024)),
        )
        .route(
            "/api/admin/movies/:id",
            put(routes::admin::api_admin_update_movie).delete(routes::admin::api_admin_delete_movie),
        )
        .route("/posters/:id", get(routes::movies::get_uploaded_poster))
        .route("/api/admin/categories", post(routes::admin::api_admin_add_category))
        .route("/api/admin/logs", get(routes::admin::api_admin_sync_logs))
        .route("/api/admin/chat/clear", post(routes::admin::api_admin_clear_chat))
        // >2 GB HTTP Range Video Streaming + Mobile Compatibility Routes
        .route("/stream/:movieId", get(routes::streaming::stream_movie))
        .route("/stream/:movieId/preview", get(routes::streaming::stream_preview))
        .route("/stream/:movieId/fast.mp4", get(routes::streaming::stream_fast_mp4))
        .route("/api/movies/:id/hls/start", post(routes::streaming::start_hls_compat))
        .route(
            "/api/movies/:id/hls/:sessionId/status",
            get(routes::streaming::status_hls_compat),
        )
        .route(
            "/api/movies/:id/hls/:sessionId/stop",
            post(routes::streaming::stop_hls_compat),
        )
        .route(
            "/stream/:movieId/hls/:sessionId/:file",
            get(routes::streaming::serve_hls_file),
        )
        // Static public assets
        .nest_service("/css", ServeDir::new("public/css"))
        .nest_service("/js", ServeDir::new("public/js"))
        .nest_service("/images", ServeDir::new("public/images"))
        .layer(TraceLayer::new_for_http())
        .with_state(app_state);

    let addr = format!("{}:{}", config.server_host, config.server_port);
    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .expect("Failed to bind server address");
    tracing::info!("AriseFlix Telegram Streaming listening on http://{addr}");

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .expect("Server error");
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
    tracing::info!("Graceful shutdown signal received");
}
