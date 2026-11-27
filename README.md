# AriseFlix — Rust + Telegram MTProto (>2 GB) + MySQL Streaming Platform

A full-stack **Rust** movie streaming website (`axum` + `tokio` + `sqlx` + `grammers-client`) that uses a **public Telegram channel** as primary video storage and streams videos **above 2 GB** directly from Telegram to the browser via HTTP `206 Partial Content` byte-range requests without permanent local video storage.

---

## 1. Library Verification (`grammers-client 0.10.0`)

Before implementation, we verified `grammers-client v0.10.0` capabilities directly against its source:
* **`upload.getFile` uses `offset: i64` and `limit: i32`**, supporting files well above 2 GB / 4 GB (`u64` byte offsets mapped to 512 KiB aligned chunks via `DownloadIter::chunk_size(524_288).skip_chunks(...)`).
* **DC migration (`303 FILE_MIGRATE_X`) and `AUTH_KEY_UNREGISTERED`** are handled automatically inside `DownloadIter::next()`.
* **Important limitation discovered in `grammers-client 0.10.0`:** `DownloadIter` does not automatically refresh expired `file_reference` tokens (`FILE_REFERENCE_EXPIRED`). To solve this, `src/streaming/chunks.rs` intercepts `FILE_REFERENCE_EXPIRED` errors, calls `telegram_service::refresh_file_reference_for_movie()` to re-fetch the channel message, updates MySQL `movies.file_reference`, and seamlessly resumes streaming at the current `u64` byte cursor.

---

## 2. Prerequisites & Setup

### A. Rust & Cargo
Rust `1.100.0` is installed at `C:\Users\admin\.cargo\bin\cargo.exe`.

### B. MySQL (XAMPP / MySQL 8 / MariaDB)
1. Start MySQL (e.g., via **XAMPP Control Panel → Start MySQL**).
2. Open phpMyAdmin (`http://localhost/phpmyadmin`) or MySQL CLI and create the database:
   ```sql
   CREATE DATABASE telegram_movie_streaming CHARACTER SET utf8mb4 COLLATE utf8mb4_unicode_ci;
   ```
   *(Migrations in `migrations/001_initial.sql` run automatically when the Rust server starts.)*

### C. Telegram API Credentials (`my.telegram.org`)
1. Go to `https://my.telegram.org/auth`, sign in, and create an app under **API development tools** to get `TELEGRAM_API_ID` and `TELEGRAM_API_HASH`.
2. Create your `.env` file from `.env.example`:
   ```powershell
   copy .env.example .env
   ```
3. Fill in `DATABASE_URL`, `TELEGRAM_API_ID`, `TELEGRAM_API_HASH`, `TELEGRAM_PHONE_NUMBER`, `TELEGRAM_CHANNEL_USERNAME`, and `SESSION_SECRET`.

---

## 3. Running the Server

```powershell
cd C:\Users\admin\.gemini\antigravity\scratch\telegram-movie-streaming
C:\Users\admin\.cargo\bin\cargo.exe run --release
```

* Website: `http://127.0.0.1:3000`
* Admin Dashboard: `http://127.0.0.1:3000/admin` (default: `admin` / `arise2026`, hashed with Argon2 in MySQL)

---

## 4. Workflow
1. Upload an authorized movie (>2 GB supported) to your **public** Telegram channel.
2. Log in at `/admin` and click **Sync Telegram Channel** (`POST /api/admin/telegram/sync`).
3. Movie metadata (`telegram_document_id`, `telegram_access_hash`, `file_reference`, `file_size`, `mime_type`, resolution) is saved into MySQL (`movies` table).
4. Visitors browse `/movies` and watch at `/watch/:id`, which streams chunks from `/stream/:movieId` with HTTP `206 Partial Content`, `416 Range Not Satisfiable`, backpressure, and disconnect cancellation.
