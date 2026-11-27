use crate::database::models::Movie;
use crate::services::telegram_service;
use crate::streaming::range::ByteRange;
use crate::telegram::client::TelegramDocumentRef;
use crate::telegram::TelegramManager;
use bytes::Bytes;
use futures::stream::{self, Stream};
use grammers_client::client::DownloadIter;
use grammers_client::{Client, InvocationError};
use sqlx::MySqlPool;
use std::io;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::OwnedSemaphorePermit;

struct ChunkStreamState {
    client: Client,
    tg: Arc<TelegramManager>,
    db: MySqlPool,
    movie: Movie,
    iter: DownloadIter,
    chunk_size: i32,
    cursor: u64,
    leading_skip: usize,
    remaining: u64,
    retries: u8,
    refreshed_ref: bool,
    _permit: OwnedSemaphorePermit,
}

fn build_iter_at_byte_offset(
    client: &Client,
    movie: &Movie,
    file_reference: Vec<u8>,
    chunk_size: i32,
    byte_offset: u64,
) -> (DownloadIter, usize) {
    let doc_ref = TelegramDocumentRef {
        document_id: movie.telegram_document_id,
        access_hash: movie.telegram_access_hash,
        file_reference,
        file_size: movie.file_size,
    };

    let chunk_u64 = chunk_size as u64;
    let chunks_to_skip = (byte_offset / chunk_u64) as i32;
    let aligned_offset = (chunks_to_skip as u64) * chunk_u64;
    let leading_skip = (byte_offset - aligned_offset) as usize;

    let iter = client
        .iter_download(&doc_ref)
        .chunk_size(chunk_size)
        .skip_chunks(chunks_to_skip);

    (iter, leading_skip)
}

/// Streams exact HTTP byte ranges (`u64`, >2 GB safe) directly from Telegram MTProto chunks
/// with backpressure, automatic cancellation on client drop, FloodWait backoff, and file_reference refresh.
pub fn stream_telegram_range(
    client: Client,
    tg: Arc<TelegramManager>,
    db: MySqlPool,
    movie: Movie,
    range: ByteRange,
    raw_chunk_size: usize,
    permit: OwnedSemaphorePermit,
) -> impl Stream<Item = Result<Bytes, io::Error>> + Send {
    // Telegram upload.getFile requires limit divisible by 4096 and <= 524_288 (512 KiB)
    let aligned_chunk = ((raw_chunk_size / 4096).max(1) * 4096).min(512 * 1024) as i32;
    let (iter, leading_skip) = build_iter_at_byte_offset(
        &client,
        &movie,
        movie.file_reference.clone(),
        aligned_chunk,
        range.start,
    );

    let init = ChunkStreamState {
        client,
        tg,
        db,
        movie,
        iter,
        chunk_size: aligned_chunk,
        cursor: range.start,
        leading_skip,
        remaining: range.content_length(),
        retries: 0,
        refreshed_ref: false,
        _permit: permit,
    };

    stream::unfold(init, |mut st| async move {
        if st.remaining == 0 {
            return None;
        }

        loop {
            match st.iter.next().await {
                Ok(Some(raw_chunk)) => {
                    st.retries = 0;
                    if st.leading_skip >= raw_chunk.len() {
                        st.leading_skip -= raw_chunk.len();
                        continue;
                    }

                    let start_idx = st.leading_skip;
                    st.leading_skip = 0;
                    let avail = raw_chunk.len() - start_idx;
                    let take = (avail as u64).min(st.remaining) as usize;
                    let slice = Bytes::copy_from_slice(&raw_chunk[start_idx..start_idx + take]);

                    st.cursor += take as u64;
                    st.remaining -= take as u64;

                    return Some((Ok(slice), st));
                }
                Ok(None) => {
                    return None;
                }
                Err(InvocationError::Rpc(ref rpc))
                    if rpc.name.contains("FILE_REFERENCE") && !st.refreshed_ref =>
                {
                    st.refreshed_ref = true;
                    tracing::warn!(
                        movie_id = st.movie.id,
                        "Telegram FILE_REFERENCE_EXPIRED; refreshing file_reference and resuming at byte {}",
                        st.cursor
                    );
                    match telegram_service::refresh_file_reference_for_movie(
                        &st.tg,
                        &st.db,
                        &st.movie,
                    )
                    .await
                    {
                        Ok(new_ref) => {
                            st.movie.file_reference = new_ref.clone();
                            let (new_iter, new_skip) = build_iter_at_byte_offset(
                                &st.client,
                                &st.movie,
                                new_ref,
                                st.chunk_size,
                                st.cursor,
                            );
                            st.iter = new_iter;
                            st.leading_skip = new_skip;
                            continue;
                        }
                        Err(e) => {
                            return Some((Err(io::Error::other(e)), st));
                        }
                    }
                }
                Err(InvocationError::Rpc(ref rpc))
                    if rpc.name.starts_with("FLOOD_WAIT") && st.retries < 3 =>
                {
                    st.retries += 1;
                    let wait_secs = rpc.value.unwrap_or(2).min(15) as u64;
                    tracing::warn!("Telegram FLOOD_WAIT ({}s) during stream; backing off", wait_secs);
                    tokio::time::sleep(Duration::from_secs(wait_secs)).await;
                    continue;
                }
                Err(err) if st.retries < 2 => {
                    st.retries += 1;
                    tracing::warn!(
                        movie_id = st.movie.id,
                        "Transient MTProto error at byte {}: {err}. Rebuilding iterator...",
                        st.cursor
                    );
                    tokio::time::sleep(Duration::from_millis(350)).await;
                    let (new_iter, new_skip) = build_iter_at_byte_offset(
                        &st.client,
                        &st.movie,
                        st.movie.file_reference.clone(),
                        st.chunk_size,
                        st.cursor,
                    );
                    st.iter = new_iter;
                    st.leading_skip = new_skip;
                    continue;
                }
                Err(err) => {
                    st.remaining = 0;
                    return Some((Err(io::Error::other(format!("Telegram stream error: {err}"))), st));
                }
            }
        }
    })
}
