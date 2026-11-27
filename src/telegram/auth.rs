use grammers_client::{Client, SignInError};
use std::io::{self, Write};

/// Interactive CLI helper for first-time Telegram MTProto phone + OTP/2FA sign-in.
/// Once completed, the session is persisted in `TELEGRAM_SESSION_FILE` so restarts need no login.
#[allow(dead_code)]
pub async fn interactive_login_if_needed(
    client: &Client,
    phone: &str,
    api_hash: &str,
) -> Result<(), String> {
    if client
        .is_authorized()
        .await
        .map_err(|e| format!("Failed checking Telegram auth: {e}"))?
    {
        return Ok(());
    }

    if phone.trim().is_empty() {
        return Err("TELEGRAM_PHONE_NUMBER is required for initial MTProto sign-in.".to_string());
    }

    let token = client
        .request_login_code(phone, api_hash)
        .await
        .map_err(|e| format!("Failed to request login code: {e}"))?;

    print!("Enter Telegram login code sent to {phone}: ");
    io::stdout().flush().ok();
    let mut code = String::new();
    io::stdin()
        .read_line(&mut code)
        .map_err(|e| format!("Failed to read code: {e}"))?;

    match client.sign_in(&token, code.trim()).await {
        Ok(_) => Ok(()),
        Err(SignInError::PasswordRequired(password_token)) => {
            print!("Enter Telegram 2FA password: ");
            io::stdout().flush().ok();
            let mut pass = String::new();
            io::stdin()
                .read_line(&mut pass)
                .map_err(|e| format!("Failed to read 2FA password: {e}"))?;
            client
                .check_password(password_token, pass.trim())
                .await
                .map_err(|e| format!("2FA check failed: {e}"))?;
            Ok(())
        }
        Err(err) => Err(format!("Telegram sign-in failed: {err}")),
    }
}
