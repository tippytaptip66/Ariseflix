use crate::database::models::{Category, Movie, SyncLog, UpdateMoviePayload};
use sqlx::MySqlPool;

pub async fn list_movies(
    pool: &MySqlPool,
    category: Option<&str>,
    limit: i64,
    offset: i64,
    published_only: bool,
) -> Result<Vec<Movie>, sqlx::Error> {
    let has_cat = category.filter(|c| !c.is_empty() && *c != "All");
    match (has_cat, published_only) {
        (Some(cat), true) => {
            sqlx::query_as::<_, Movie>(
                "SELECT * FROM movies WHERE is_published = 1 AND category = ? ORDER BY created_at DESC LIMIT ? OFFSET ?",
            )
            .bind(cat)
            .bind(limit)
            .bind(offset)
            .fetch_all(pool)
            .await
        }
        (Some(cat), false) => {
            sqlx::query_as::<_, Movie>(
                "SELECT * FROM movies WHERE category = ? ORDER BY is_published ASC, created_at DESC LIMIT ? OFFSET ?",
            )
            .bind(cat)
            .bind(limit)
            .bind(offset)
            .fetch_all(pool)
            .await
        }
        (None, true) => {
            sqlx::query_as::<_, Movie>(
                "SELECT * FROM movies WHERE is_published = 1 ORDER BY created_at DESC LIMIT ? OFFSET ?",
            )
            .bind(limit)
            .bind(offset)
            .fetch_all(pool)
            .await
        }
        (None, false) => {
            sqlx::query_as::<_, Movie>(
                "SELECT * FROM movies ORDER BY is_published ASC, created_at DESC LIMIT ? OFFSET ?",
            )
            .bind(limit)
            .bind(offset)
            .fetch_all(pool)
            .await
        }
    }
}

pub async fn get_movie_by_id(pool: &MySqlPool, id: i64) -> Result<Option<Movie>, sqlx::Error> {
    sqlx::query_as::<_, Movie>("SELECT * FROM movies WHERE id = ? LIMIT 1")
        .bind(id)
        .fetch_optional(pool)
        .await
}

pub async fn get_published_movie_by_id(pool: &MySqlPool, id: i64) -> Result<Option<Movie>, sqlx::Error> {
    sqlx::query_as::<_, Movie>("SELECT * FROM movies WHERE id = ? AND is_published = 1 LIMIT 1")
        .bind(id)
        .fetch_optional(pool)
        .await
}

pub async fn search_movies(pool: &MySqlPool, q: &str) -> Result<Vec<Movie>, sqlx::Error> {
    let like = format!("%{}%", q.trim());
    sqlx::query_as::<_, Movie>(
        "SELECT * FROM movies WHERE is_published = 1 AND (title LIKE ? OR description LIKE ? OR category LIKE ?) ORDER BY created_at DESC LIMIT 500",
    )
    .bind(&like)
    .bind(&like)
    .bind(&like)
    .fetch_all(pool)
    .await
}

pub async fn list_categories(pool: &MySqlPool) -> Result<Vec<Category>, sqlx::Error> {
    sqlx::query_as::<_, Category>("SELECT * FROM categories ORDER BY name ASC")
        .fetch_all(pool)
        .await
}

pub async fn add_category(pool: &MySqlPool, name: &str) -> Result<(), sqlx::Error> {
    let trimmed = name.trim();
    let slug = trimmed
        .to_lowercase()
        .replace(|c: char| !c.is_alphanumeric(), "-")
        .trim_matches('-')
        .to_string();
    sqlx::query("INSERT IGNORE INTO categories (name, slug) VALUES (?, ?)")
        .bind(trimmed)
        .bind(slug)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn update_movie(
    pool: &MySqlPool,
    id: i64,
    payload: &UpdateMoviePayload,
) -> Result<bool, sqlx::Error> {
    let res = sqlx::query(
        "UPDATE movies SET title = ?, description = ?, poster = ?, category = ?, release_year = ?, duration = COALESCE(?, duration), is_published = COALESCE(?, is_published) WHERE id = ?",
    )
    .bind(payload.title.trim())
    .bind(payload.description.trim())
    .bind(payload.poster.trim())
    .bind(payload.category.trim())
    .bind(payload.release_year)
    .bind(payload.duration)
    .bind(payload.is_published)
    .bind(id)
    .execute(pool)
    .await?;
    Ok(res.rows_affected() > 0)
}

pub async fn set_movie_published(
    pool: &MySqlPool,
    id: i64,
    published: bool,
) -> Result<bool, sqlx::Error> {
    let res = sqlx::query("UPDATE movies SET is_published = ? WHERE id = ?")
        .bind(published)
        .bind(id)
        .execute(pool)
        .await?;
    Ok(res.rows_affected() > 0)
}

pub async fn approve_all_pending_movies(pool: &MySqlPool) -> Result<u64, sqlx::Error> {
    let res = sqlx::query("UPDATE movies SET is_published = 1 WHERE is_published = 0")
        .execute(pool)
        .await?;
    Ok(res.rows_affected())
}

pub async fn delete_movie(pool: &MySqlPool, id: i64) -> Result<bool, sqlx::Error> {
    let res = sqlx::query("DELETE FROM movies WHERE id = ?")
        .bind(id)
        .execute(pool)
        .await?;
    Ok(res.rows_affected() > 0)
}

pub async fn record_movie_view(
    pool: &MySqlPool,
    movie_id: i64,
    viewer_ip: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT INTO movie_views (movie_id, viewer_ip) VALUES (?, ?)")
        .bind(movie_id)
        .bind(viewer_ip)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn get_stats(pool: &MySqlPool) -> Result<(i64, i64), sqlx::Error> {
    let (total_movies,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM movies")
        .fetch_one(pool)
        .await?;
    let (total_views,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM movie_views")
        .fetch_one(pool)
        .await?;
    Ok((total_movies, total_views))
}

pub async fn list_sync_logs(pool: &MySqlPool) -> Result<Vec<SyncLog>, sqlx::Error> {
    sqlx::query_as::<_, SyncLog>("SELECT * FROM sync_logs ORDER BY created_at DESC LIMIT 25")
        .fetch_all(pool)
        .await
}

pub async fn refresh_movie_file_reference(
    pool: &MySqlPool,
    movie_id: i64,
    new_ref: &[u8],
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE movies SET file_reference = ? WHERE id = ?")
        .bind(new_ref)
        .bind(movie_id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn get_watch_progress(
    pool: &MySqlPool,
    viewer_token: &str,
    movie_id: i64,
) -> Result<Option<(f64, f64)>, sqlx::Error> {
    sqlx::query_as::<_, (f64, f64)>(
        "SELECT position_seconds, duration_seconds FROM watch_history WHERE viewer_token = ? AND movie_id = ? LIMIT 1",
    )
    .bind(viewer_token)
    .bind(movie_id)
    .fetch_optional(pool)
    .await
}

pub async fn upsert_watch_progress(
    pool: &MySqlPool,
    viewer_token: &str,
    movie_id: i64,
    position_seconds: f64,
    duration_seconds: f64,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO watch_history (viewer_token, movie_id, position_seconds, duration_seconds) VALUES (?, ?, ?, ?) ON DUPLICATE KEY UPDATE position_seconds = VALUES(position_seconds), duration_seconds = VALUES(duration_seconds)",
    )
    .bind(viewer_token)
    .bind(movie_id)
    .bind(position_seconds.max(0.0))
    .bind(duration_seconds.max(0.0))
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn upsert_movie_rating(
    pool: &MySqlPool,
    viewer_token: &str,
    movie_id: i64,
    rating: i8,
) -> Result<(), sqlx::Error> {
    let clamped = rating.clamp(1, 5);
    sqlx::query(
        "INSERT INTO movie_ratings (viewer_token, movie_id, rating) VALUES (?, ?, ?) ON DUPLICATE KEY UPDATE rating = VALUES(rating)",
    )
    .bind(viewer_token)
    .bind(movie_id)
    .bind(clamped)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn get_movie_rating_summary(
    pool: &MySqlPool,
    movie_id: i64,
    viewer_token: Option<&str>,
) -> Result<(f64, i64, i32), sqlx::Error> {
    let (avg_opt, count): (Option<f64>, i64) = sqlx::query_as(
        "SELECT CAST(AVG(rating) AS DOUBLE), COUNT(*) FROM movie_ratings WHERE movie_id = ?",
    )
    .bind(movie_id)
    .fetch_one(pool)
    .await?;

    let user_rating = if let Some(vt) = viewer_token {
        let row: Option<(i8,)> = sqlx::query_as(
            "SELECT rating FROM movie_ratings WHERE viewer_token = ? AND movie_id = ? LIMIT 1",
        )
        .bind(vt)
        .bind(movie_id)
        .fetch_optional(pool)
        .await?;
        row.map(|r| r.0 as i32).unwrap_or(0)
    } else {
        0
    };

    Ok((avg_opt.unwrap_or(0.0), count, user_rating))
}
