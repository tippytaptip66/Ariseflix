use crate::telegram::channel::resolve_public_channel;
use grammers_client::media::{Downloadable, Media};
use grammers_client::Client;
use grammers_tl_types as tl;
use sqlx::MySqlPool;
use std::path::Path;

#[derive(Debug, Clone, serde::Serialize)]
pub struct SyncReport {
    pub messages_scanned: i32,
    pub movies_added: i32,
    pub movies_updated: i32,
}

fn parse_title_and_year(raw_name: &str, caption: &str) -> (String, Option<i32>) {
    let source = if !caption.trim().is_empty() {
        caption.lines().next().unwrap_or(raw_name).trim()
    } else {
        raw_name
            .rsplit_once('.')
            .map(|(stem, _)| stem)
            .unwrap_or(raw_name)
    };
    let cleaned = source.replace(['.', '_'], " ");
    let mut year = None;
    let mut parts = Vec::new();
    for tok in cleaned.split_whitespace() {
        let stripped = tok.trim_matches(|c: char| !c.is_alphanumeric());
        if stripped.len() == 4 {
            if let Ok(y) = stripped.parse::<i32>() {
                if (1920..=2035).contains(&y) {
                    year = Some(y);
                    continue;
                }
            }
        }
        parts.push(tok);
    }
    let title = if parts.is_empty() {
        source.to_string()
    } else {
        parts.join(" ")
    };
    (title, year)
}

fn is_video_document(doc: &grammers_client::media::Document) -> bool {
    let mime = doc.mime_type().unwrap_or("");
    let file_name = doc.name().unwrap_or("video.mp4");
    mime.starts_with("video/")
        || matches!(
            file_name.rsplit('.').next().map(|s| s.to_lowercase()).as_deref(),
            Some("mp4" | "mkv" | "webm" | "mov" | "m4v")
        )
}

fn is_image_document(doc: &grammers_client::media::Document) -> bool {
    let mime = doc.mime_type().unwrap_or("");
    let file_name = doc.name().unwrap_or("");
    mime.starts_with("image/")
        || matches!(
            file_name.rsplit('.').next().map(|s| s.to_lowercase()).as_deref(),
            Some("jpg" | "jpeg" | "png" | "webp")
        )
}

async fn download_small_image<D: Downloadable>(
    client: &Client,
    downloadable: &D,
    dest_path: &Path,
) -> Result<(), String> {
    if let Some(parent) = dest_path.parent() {
        let _ = tokio::fs::create_dir_all(parent).await;
    }
    let mut dl = client.iter_download(downloadable);
    let mut buf = Vec::new();
    while let Some(chunk) = dl
        .next()
        .await
        .map_err(|e| format!("Poster download failed: {e}"))?
    {
        buf.extend_from_slice(&chunk);
        if buf.len() > 15 * 1024 * 1024 {
            return Err("Poster image exceeds 15 MB safety limit".to_string());
        }
    }
    if buf.is_empty() {
        return Err("Poster image was empty".to_string());
    }
    tokio::fs::write(dest_path, &buf)
        .await
        .map_err(|e| format!("Failed saving poster file: {e}"))?;
    Ok(())
}

async fn try_save_poster_from_message(
    client: &Client,
    msg: &grammers_client::message::Message,
    doc_id: i64,
) -> Option<String> {
    let rel_url = format!("/images/posters/movie_{doc_id}.jpg");
    let fs_path = Path::new("public/images/posters").join(format!("movie_{doc_id}.jpg"));
    match msg.media()? {
        Media::Photo(photo) => {
            download_small_image(client, &photo, &fs_path).await.ok()?;
            Some(rel_url)
        }
        Media::Document(img_doc) if is_image_document(&img_doc) => {
            download_small_image(client, &img_doc, &fs_path).await.ok()?;
            Some(rel_url)
        }
        _ => None,
    }
}

pub async fn sync_public_channel(
    client: &Client,
    pool: &MySqlPool,
    channel_username: &str,
) -> Result<SyncReport, String> {
    let peer = resolve_public_channel(client, channel_username).await?;
    let channel_id = peer.id().bare_id();
    let peer_ref = peer
        .to_ref()
        .await
        .map_err(|e| format!("Failed resolving peer ref: {e}"))?
        .ok_or_else(|| "Channel peer reference unavailable".to_string())?;
    let mut iter = client.iter_messages(peer_ref).limit(2000);

    let mut fetched = Vec::new();
    while let Some(msg) = iter
        .next()
        .await
        .map_err(|e| format!("Error reading channel messages: {e}"))?
    {
        fetched.push(msg);
    }
    // Reverse to chronological order (oldest -> newest) so the photo uploaded right after a movie is at i + 1
    fetched.reverse();

    let messages_scanned = fetched.len() as i32;
    let mut movies_added = 0i32;
    let mut movies_updated = 0i32;
    let mut claimed_photo_indices = std::collections::HashSet::new();

    for i in 0..fetched.len() {
        let msg = &fetched[i];
        let media = msg.media();
        tracing::info!(
            msg_id = msg.id(),
            has_media = media.is_some(),
            text = msg.text(),
            "Scanned channel message"
        );
        let Some(Media::Document(doc)) = media else {
            continue;
        };

        let mime = doc.mime_type().unwrap_or("").to_string();
        let file_name = doc.name().unwrap_or("video.mp4").to_string();
        if !is_video_document(&doc) {
            continue;
        }
        tracing::info!(
            msg_id = msg.id(),
            mime = %mime,
            file_name = %file_name,
            "Found video document in channel"
        );

        let Some(tl::enums::Document::Document(raw_doc)) = doc.raw.document.as_ref() else {
            continue;
        };

        let existing: Option<(i64, String)> = sqlx::query_as(
            "SELECT id, poster FROM movies WHERE telegram_document_id = ? LIMIT 1",
        )
        .bind(raw_doc.id)
        .fetch_optional(pool)
        .await
        .map_err(|e| format!("DB lookup failed: {e}"))?;

        let has_saved_poster = existing.as_ref().is_some_and(|(_, p)| {
            p.starts_with("/posters/")
                || (p != "/images/arise-banner.jpg"
                    && p.starts_with("/images/posters/")
                    && Path::new("public").join(p.trim_start_matches('/')).exists())
        });

        // Prefer the picture uploaded right after the movie (i + 1),
        // then unclaimed picture right before (i - 1), then the video's embedded Telegram thumb.
        let mut poster_url: Option<String> = None;
        let mut paired_text = String::new();

        if i + 1 < fetched.len() && !claimed_photo_indices.contains(&(i + 1)) {
            if has_saved_poster {
                let adj = &fetched[i + 1];
                if adj.media().is_some_and(|m| matches!(m, Media::Photo(_) | Media::Document(_))) {
                    claimed_photo_indices.insert(i + 1);
                }
            } else if let Some(url) = try_save_poster_from_message(client, &fetched[i + 1], raw_doc.id).await {
                claimed_photo_indices.insert(i + 1);
                poster_url = Some(url);
                let cap = fetched[i + 1].text().trim();
                if !cap.is_empty() {
                    paired_text = cap.to_string();
                }
            }
        }
        // Also check an adjacent plain text message (e.g. description posted right after video or poster)
        for offset in [1usize, 2usize] {
            if i + offset < fetched.len() && !claimed_photo_indices.contains(&(i + offset)) {
                let adj = &fetched[i + offset];
                if adj.media().is_none() && !adj.text().trim().is_empty() {
                    claimed_photo_indices.insert(i + offset);
                    if paired_text.is_empty() {
                        paired_text = adj.text().trim().to_string();
                    } else {
                        paired_text = format!("{}\n{}", paired_text, adj.text().trim());
                    }
                    break;
                }
            }
        }
        if !has_saved_poster && poster_url.is_none() && i > 0 && !claimed_photo_indices.contains(&(i - 1)) {
            if let Some(url) = try_save_poster_from_message(client, &fetched[i - 1], raw_doc.id).await {
                claimed_photo_indices.insert(i - 1);
                poster_url = Some(url);
                if paired_text.is_empty() && !fetched[i - 1].text().trim().is_empty() {
                    paired_text = fetched[i - 1].text().trim().to_string();
                }
            }
        }
        if !has_saved_poster && poster_url.is_none() {
            if let Some(thumb) = doc.thumbs().into_iter().max_by_key(|t| t.size()) {
                let fs_path = Path::new("public/images/posters").join(format!("movie_{}.jpg", raw_doc.id));
                if download_small_image(client, &thumb, &fs_path).await.is_ok() {
                    poster_url = Some(format!("/images/posters/movie_{}.jpg", raw_doc.id));
                }
            }
        }

        let file_size = u64::try_from(raw_doc.size).unwrap_or(0);
        let duration = doc.duration().unwrap_or(0.0).round() as i32;
        let (width, height) = doc.resolution().unwrap_or((0, 0));
        let caption = msg.text().trim();
        let title_source = if !caption.is_empty() { caption } else { "" };
        let (title, release_year) = parse_title_and_year(&file_name, title_source);

        let description = if !paired_text.is_empty() {
            paired_text
        } else if let Some((_first_line, rest)) = caption.split_once('\n') {
            let trimmed_rest = rest.trim();
            if !trimmed_rest.is_empty() {
                trimmed_rest.to_string()
            } else {
                caption.to_string()
            }
        } else if !caption.is_empty() {
            caption.to_string()
        } else {
            "High-definition cloud feature ready to stream on AriseFlix.".to_string()
        };

        if let Some((movie_id, current_poster)) = existing {
            // Preserve admin edits (title, description, category, release_year, is_published, custom poster)
            let final_poster = if current_poster == "/images/arise-banner.jpg" {
                poster_url.unwrap_or(current_poster)
            } else {
                current_poster
            };
            sqlx::query(
                "UPDATE movies SET file_reference = ?, telegram_access_hash = ?, file_size = ?, mime_type = ?, duration = ?, width = ?, height = ?, poster = ? WHERE id = ?",
            )
            .bind(&raw_doc.file_reference)
            .bind(raw_doc.access_hash)
            .bind(file_size)
            .bind(&mime)
            .bind(duration)
            .bind(width)
            .bind(height)
            .bind(&final_poster)
            .bind(movie_id)
            .execute(pool)
            .await
            .map_err(|e| format!("DB update failed: {e}"))?;
            movies_updated += 1;
        } else {
            let final_poster = poster_url.unwrap_or_else(|| "/images/arise-banner.jpg".to_string());
            // Newly synced movies are saved as pending approval (is_published = FALSE)
            sqlx::query(
                "INSERT INTO movies (title, description, poster, category, release_year, telegram_channel_id, telegram_message_id, telegram_document_id, telegram_access_hash, file_reference, file_size, mime_type, duration, width, height, is_published) VALUES (?, ?, ?, 'Action', ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, FALSE)",
            )
            .bind(&title)
            .bind(&description)
            .bind(&final_poster)
            .bind(release_year)
            .bind(channel_id)
            .bind(msg.id())
            .bind(raw_doc.id)
            .bind(raw_doc.access_hash)
            .bind(&raw_doc.file_reference)
            .bind(file_size)
            .bind(if mime.is_empty() { "video/mp4" } else { &mime })
            .bind(duration)
            .bind(width)
            .bind(height)
            .execute(pool)
            .await
            .map_err(|e| format!("DB insert failed: {e}"))?;
            movies_added += 1;
        }
    }

    sqlx::query(
        "INSERT INTO sync_logs (channel_username, status, messages_scanned, movies_added, movies_updated) VALUES (?, 'success', ?, ?, ?)",
    )
    .bind(channel_username)
    .bind(messages_scanned)
    .bind(movies_added)
    .bind(movies_updated)
    .execute(pool)
    .await
    .map_err(|e| format!("Failed writing sync_logs: {e}"))?;

    Ok(SyncReport {
        messages_scanned,
        movies_added,
        movies_updated,
    })
}

/// Fetch fresh `file_reference` from the public Telegram channel message when `FILE_REFERENCE_EXPIRED` occurs.
pub async fn fetch_fresh_file_reference(
    client: &Client,
    channel_username: &str,
    message_id: i32,
) -> Result<Vec<u8>, String> {
    let peer = resolve_public_channel(client, channel_username).await?;
    let peer_ref = peer
        .to_ref()
        .await
        .map_err(|e| format!("Failed resolving peer ref: {e}"))?
        .ok_or_else(|| "Channel peer reference unavailable".to_string())?;
    let msgs = client
        .get_messages_by_id(peer_ref, &[message_id])
        .await
        .map_err(|e| format!("Failed fetching message {message_id}: {e}"))?;
    let Some(Some(msg)) = msgs.into_iter().next() else {
        return Err(format!("Message {message_id} not found in @{channel_username}"));
    };
    let Some(Media::Document(doc)) = msg.media() else {
        return Err("Message has no document media".to_string());
    };
    let Some(tl::enums::Document::Document(raw_doc)) = doc.raw.document.as_ref() else {
        return Err("Document payload empty".to_string());
    };
    Ok(raw_doc.file_reference.clone())
}
