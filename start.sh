#!/bin/sh
# AriseFlix cloud startup script
# Handles Telegram session restore from env var if provided

mkdir -p /app/data /app/public/images/posters

# If a base64-encoded session is provided as env var, restore it
if [ -n "$TELEGRAM_SESSION_B64" ]; then
    echo "[AriseFlix] Restoring Telegram session from environment..."
    echo "$TELEGRAM_SESSION_B64" | base64 -d > /app/data/telegram.session
    echo "[AriseFlix] Session restored ($(wc -c < /app/data/telegram.session) bytes)."
fi

echo "[AriseFlix] Starting server..."
/app/telegram-movie-streaming > /tmp/app.log 2>&1
CODE=$?
echo "[AriseFlix] Server exited with code: $CODE"
cat /tmp/app.log
exit $CODE
