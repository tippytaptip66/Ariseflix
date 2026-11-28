#!/bin/sh
# AriseFlix cloud startup script
# Handles Telegram session restore from env var if provided

set -e

mkdir -p /app/data /app/public/images/posters

# If a base64-encoded session is provided as env var, restore it
if [ -n "$TELEGRAM_SESSION_B64" ]; then
    echo "[AriseFlix] Restoring Telegram session from environment..."
    echo "$TELEGRAM_SESSION_B64" | base64 -d > /app/data/telegram.session
    echo "[AriseFlix] Session restored."
fi

echo "[AriseFlix] Starting server..."
exec /app/telegram-movie-streaming
