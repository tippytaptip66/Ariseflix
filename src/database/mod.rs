pub mod models;

use argon2::{
    password_hash::{rand_core::OsRng, PasswordHasher, SaltString},
    Argon2,
};
use sqlx::mysql::MySqlPoolOptions;
use sqlx::MySqlPool;

pub async fn connect_and_migrate(
    database_url: &str,
    default_admin_user: &str,
    default_admin_pass: &str,
) -> Result<MySqlPool, sqlx::Error> {
    let pool = MySqlPoolOptions::new()
        .max_connections(16)
        .connect(database_url)
        .await?;

    sqlx::migrate!("./migrations").run(&pool).await?;

    ensure_default_admin(&pool, default_admin_user, default_admin_pass).await?;
    Ok(pool)
}

async fn ensure_default_admin(
    pool: &MySqlPool,
    username: &str,
    password: &str,
) -> Result<(), sqlx::Error> {
    let existing: Option<(i32,)> =
        sqlx::query_as("SELECT id FROM admins WHERE username = ? LIMIT 1")
            .bind(username)
            .fetch_optional(pool)
            .await?;

    if existing.is_none() {
        let salt = SaltString::generate(&mut OsRng);
        let hash = Argon2::default()
            .hash_password(password.as_bytes(), &salt)
            .map(|h| h.to_string())
            .unwrap_or_default();

        sqlx::query("INSERT INTO admins (username, password_hash) VALUES (?, ?)")
            .bind(username)
            .bind(hash)
            .execute(pool)
            .await?;
    }

    Ok(())
}
