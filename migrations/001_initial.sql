-- AriseFlix Telegram Movie Streaming Database Schema (MySQL 8 / MariaDB / XAMPP compatible)

CREATE TABLE IF NOT EXISTS categories (
    id INT AUTO_INCREMENT PRIMARY KEY,
    name VARCHAR(120) NOT NULL UNIQUE,
    slug VARCHAR(120) NOT NULL UNIQUE,
    created_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE IF NOT EXISTS movies (
    id BIGINT AUTO_INCREMENT PRIMARY KEY,
    title VARCHAR(255) NOT NULL,
    description TEXT NOT NULL,
    poster VARCHAR(512) NOT NULL DEFAULT '/images/arise-banner.jpg',
    category VARCHAR(120) NOT NULL DEFAULT 'Uncategorized',
    release_year INT NULL,
    telegram_channel_id BIGINT NOT NULL,
    telegram_message_id INT NOT NULL,
    telegram_document_id BIGINT NOT NULL,
    telegram_access_hash BIGINT NOT NULL,
    file_reference VARBINARY(512) NOT NULL,
    file_size BIGINT UNSIGNED NOT NULL,
    mime_type VARCHAR(128) NOT NULL DEFAULT 'video/mp4',
    duration INT NOT NULL DEFAULT 0,
    width INT NOT NULL DEFAULT 0,
    height INT NOT NULL DEFAULT 0,
    created_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,
    UNIQUE KEY uq_channel_message (telegram_channel_id, telegram_message_id),
    UNIQUE KEY uq_document_id (telegram_document_id),
    INDEX idx_movies_category (category),
    INDEX idx_movies_title (title)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE IF NOT EXISTS admins (
    id INT AUTO_INCREMENT PRIMARY KEY,
    username VARCHAR(100) NOT NULL UNIQUE,
    password_hash VARCHAR(255) NOT NULL,
    created_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE IF NOT EXISTS watch_history (
    id BIGINT AUTO_INCREMENT PRIMARY KEY,
    viewer_token VARCHAR(128) NOT NULL,
    movie_id BIGINT NOT NULL,
    position_seconds DOUBLE NOT NULL DEFAULT 0,
    duration_seconds DOUBLE NOT NULL DEFAULT 0,
    updated_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,
    UNIQUE KEY uq_viewer_movie (viewer_token, movie_id),
    CONSTRAINT fk_watch_movie FOREIGN KEY (movie_id) REFERENCES movies(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE IF NOT EXISTS movie_views (
    id BIGINT AUTO_INCREMENT PRIMARY KEY,
    movie_id BIGINT NOT NULL,
    viewer_ip VARCHAR(64) NOT NULL DEFAULT '',
    viewed_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    INDEX idx_views_movie (movie_id),
    CONSTRAINT fk_views_movie FOREIGN KEY (movie_id) REFERENCES movies(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

CREATE TABLE IF NOT EXISTS sync_logs (
    id BIGINT AUTO_INCREMENT PRIMARY KEY,
    channel_username VARCHAR(128) NOT NULL,
    status VARCHAR(32) NOT NULL,
    messages_scanned INT NOT NULL DEFAULT 0,
    movies_added INT NOT NULL DEFAULT 0,
    movies_updated INT NOT NULL DEFAULT 0,
    error_message TEXT NULL,
    created_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;

INSERT IGNORE INTO categories (name, slug) VALUES
  ('Action', 'action'),
  ('Sci-Fi', 'sci-fi'),
  ('Drama', 'drama'),
  ('Thriller', 'thriller'),
  ('Animation', 'animation'),
  ('Documentary', 'documentary');
