use grammers_client::peer::Peer;
use grammers_client::Client;

pub async fn resolve_public_channel(client: &Client, username: &str) -> Result<Peer, String> {
    let clean = username.trim().trim_start_matches('@');
    if clean.is_empty() {
        return Err("TELEGRAM_CHANNEL_USERNAME is empty".to_string());
    }
    client
        .resolve_username(clean)
        .await
        .map_err(|e| format!("Failed resolving @{clean}: {e}"))?
        .ok_or_else(|| format!("Public channel @{clean} not found"))
}
