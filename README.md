## 1. Prerequisites & Setup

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
