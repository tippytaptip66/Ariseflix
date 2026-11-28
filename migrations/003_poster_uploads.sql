-- Store admin-uploaded movie posters persistently in MySQL

CREATE TABLE IF NOT EXISTS movie_posters (
    movie_id BIGINT PRIMARY KEY,
    mime_type VARCHAR(128) NOT NULL DEFAULT 'image/jpeg',
    image_data MEDIUMBLOB NOT NULL,
    updated_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,
    CONSTRAINT fk_poster_movie FOREIGN KEY (movie_id) REFERENCES movies(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;
