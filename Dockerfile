# Multi-stage build for AriseFlix (Rust + Axum + SQLx + Telegram MTProto)
FROM rust:1-bookworm AS builder

WORKDIR /app
RUN apt-get update && apt-get install -y --no-install-recommends pkg-config libssl-dev && rm -rf /var/lib/apt/lists/*

# Cache dependencies first
COPY Cargo.toml Cargo.lock ./
RUN mkdir -p src && echo "fn main() {}" > src/main.rs
RUN cargo build --release || true
RUN rm -rf src

# Build real application
COPY src ./src
COPY migrations ./migrations
RUN touch src/main.rs && rm -rf target/release/telegram-movie-streaming target/release/deps/telegram_movie_streaming* target/release/.fingerprint/telegram-movie-streaming* && cargo build --release

FROM debian:bookworm-slim AS runtime
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates ffmpeg && rm -rf /var/lib/apt/lists/*

WORKDIR /app
COPY --from=builder /app/target/release/telegram-movie-streaming /app/telegram-movie-streaming
COPY views ./views
COPY public ./public
COPY migrations ./migrations
RUN mkdir -p /app/data /app/public/images/posters
COPY start.sh /app/start.sh
RUN chmod +x /app/start.sh

ENV SERVER_HOST=0.0.0.0
ENV SERVER_PORT=3000
EXPOSE 3000

CMD ["/app/start.sh"]
