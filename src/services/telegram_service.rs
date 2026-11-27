use crate::database::models::Movie;
use crate::services::movie_service;
use crate::telegram::sync::{fetch_fresh_file_reference, sync_public_channel, SyncReport};
use crate::telegram::TelegramManager;
use sqlx::MySqlPool;

pub async fn run_channel_sync(
    tg: &TelegramManager,
    pool: &MySqlPool,
) -> Result<SyncReport, String> {
    let client = tg
        .get_client()
        .await
        .ok_or_else(|| "Telegram MTProto client is not connected.".to_string())?;

    if !client
        .is_authorized()
        .await
        .map_err(|e| format!("Telegram auth check failed: {e}"))?
    {
        return Err("Telegram client is not authorized yet. Complete initial login first.".to_string());
    }

    match sync_public_channel(&client, pool, &tg.channel_username).await {
        Ok(report) => Ok(report),
        Err(err) => {
            let _ = sqlx::query(
                "INSERT INTO sync_logs (channel_username, status, error_message) VALUES (?, 'error', ?)",
            )
            .bind(&tg.channel_username)
            .bind(&err)
            .execute(pool)
            .await;
            Err(err)
        }
    }
}

pub async fn refresh_file_reference_for_movie(
    tg: &TelegramManager,
    pool: &MySqlPool,
    movie: &Movie,
) -> Result<Vec<u8>, String> {
    let client = tg
        .get_client()
        .await
        .ok_or_else(|| "Telegram MTProto client is not connected.".to_string())?;
    let new_ref =
        fetch_fresh_file_reference(&client, &tg.channel_username, movie.telegram_message_id).await?;
    movie_service::refresh_movie_file_reference(pool, movie.id, &new_ref)
        .await
        .map_err(|e| format!("Failed saving refreshed file_reference: {e}"))?;
    Ok(new_ref)
}
