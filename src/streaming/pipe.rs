//! Directly pipes Telegram MTProto download bytes into an ffmpeg child's stdin,
//! bypassing the self-HTTP-call that caused "Stream ends prematurely" errors.

use crate::database::models::Movie;
use crate::services::telegram_service;
use crate::telegram::client::TelegramDocumentRef;
use crate::telegram::TelegramManager;
use grammers_client::Client;
use sqlx::MySqlPool;
use std::sync::Arc;
use tokio::io::AsyncWriteExt;
use tokio::process::Child;
use tokio::sync::OwnedSemaphorePermit;

/// Spawn a background task that downloads the entire file from Telegram (starting at
/// `byte_offset`) and writes it into `child`'s stdin pipe.  The task owns the semaphore
/// `permit` and drops it when done, freeing the slot for other streams.
///
/// Returns a `JoinHandle` the caller can `.abort()` if the ffmpeg process is killed early.
pub fn spawn_telegram_to_stdin(
    child: &mut Child,
    client: Client,
    tg: Arc<TelegramManager>,
    db: MySqlPool,
    movie: Movie,
    byte_offset: u64,
    chunk_size: usize,
    permit: OwnedSemaphorePermit,
) -> tokio::task::JoinHandle<()> {
    let mut stdin = child
        .stdin
        .take()
        .expect("ffmpeg child must be spawned with Stdio::piped() stdin");

    let movie_id = movie.id;

    tokio::spawn(async move {
        let _permit = permit; // held until this task ends

        let result = feed_stdin(
            &mut stdin, &client, &tg, &db, movie, byte_offset, chunk_size,
        )
        .await;

        // Always close stdin so ffmpeg sees EOF and finishes muxing.
        let _ = stdin.shutdown().await;

        if let Err(e) = result {
            tracing::warn!(movie_id, "Telegram→stdin feeder ended: {e}");
        }
    })
}

async fn feed_stdin(
    stdin: &mut tokio::process::ChildStdin,
    client: &Client,
    tg: &TelegramManager,
    db: &MySqlPool,
    mut movie: Movie,
    byte_offset: u64,
    raw_chunk_size: usize,
) -> Result<(), String> {
    let aligned_chunk = ((raw_chunk_size / 4096).max(1) * 4096).min(512 * 1024) as i32;
    let chunk_u64 = aligned_chunk as u64;
    let chunks_to_skip = (byte_offset / chunk_u64) as i32;
    let aligned_offset = (chunks_to_skip as u64) * chunk_u64;
    let mut leading_skip = (byte_offset - aligned_offset) as usize;

    let doc_ref = TelegramDocumentRef {
        document_id: movie.telegram_document_id,
        access_hash: movie.telegram_access_hash,
        file_reference: movie.file_reference.clone(),
        file_size: movie.file_size,
    };

    let mut iter = client
        .iter_download(&doc_ref)
        .chunk_size(aligned_chunk)
        .skip_chunks(chunks_to_skip);

    let mut refreshed_ref = false;
    let mut retries: u8 = 0;
    let mut cursor = byte_offset;

    loop {
        match iter.next().await {
            Ok(Some(raw_chunk)) => {
                retries = 0;
                if leading_skip >= raw_chunk.len() {
                    leading_skip -= raw_chunk.len();
                    continue;
                }
                let start_idx = leading_skip;
                leading_skip = 0;
                let data = &raw_chunk[start_idx..];
                cursor += data.len() as u64;
                if stdin.write_all(data).await.is_err() {
                    // ffmpeg closed its stdin (killed or finished) — normal.
                    return Ok(());
                }
            }
            Ok(None) => {
                // End of file.
                return Ok(());
            }
            Err(grammers_client::InvocationError::Rpc(ref rpc))
                if rpc.name.contains("FILE_REFERENCE") && !refreshed_ref =>
            {
                refreshed_ref = true;
                tracing::warn!(
                    movie.id,
                    "FILE_REFERENCE_EXPIRED in pipe feeder; refreshing at byte {cursor}"
                );
                match telegram_service::refresh_file_reference_for_movie(tg, db, &movie).await {
                    Ok(new_ref) => {
                        movie.file_reference = new_ref.clone();
                        let new_doc_ref = TelegramDocumentRef {
                            document_id: movie.telegram_document_id,
                            access_hash: movie.telegram_access_hash,
                            file_reference: new_ref,
                            file_size: movie.file_size,
                        };
                        let new_skip_chunks = (cursor / chunk_u64) as i32;
                        let new_aligned = (new_skip_chunks as u64) * chunk_u64;
                        leading_skip = (cursor - new_aligned) as usize;
                        iter = client
                            .iter_download(&new_doc_ref)
                            .chunk_size(aligned_chunk)
                            .skip_chunks(new_skip_chunks);
                        continue;
                    }
                    Err(e) => return Err(format!("file_reference refresh failed: {e}")),
                }
            }
            Err(grammers_client::InvocationError::Rpc(ref rpc))
                if rpc.name.starts_with("FLOOD_WAIT") && retries < 3 =>
            {
                retries += 1;
                let wait_secs = rpc.value.unwrap_or(2).min(15) as u64;
                tracing::warn!("FLOOD_WAIT ({wait_secs}s) in pipe feeder; backing off");
                tokio::time::sleep(std::time::Duration::from_secs(wait_secs)).await;
                continue;
            }
            Err(err) if retries < 2 => {
                retries += 1;
                tracing::warn!(
                    movie.id,
                    "Transient MTProto error in pipe feeder at byte {cursor}: {err}. Rebuilding…"
                );
                tokio::time::sleep(std::time::Duration::from_millis(350)).await;
                let doc_ref = TelegramDocumentRef {
                    document_id: movie.telegram_document_id,
                    access_hash: movie.telegram_access_hash,
                    file_reference: movie.file_reference.clone(),
                    file_size: movie.file_size,
                };
                let new_skip_chunks = (cursor / chunk_u64) as i32;
                let new_aligned = (new_skip_chunks as u64) * chunk_u64;
                leading_skip = (cursor - new_aligned) as usize;
                iter = client
                    .iter_download(&doc_ref)
                    .chunk_size(aligned_chunk)
                    .skip_chunks(new_skip_chunks);
                continue;
            }
            Err(err) => {
                return Err(format!("Telegram stream error after retries: {err}"));
            }
        }
    }
}
