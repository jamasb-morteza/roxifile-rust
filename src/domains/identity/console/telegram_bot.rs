use super::super::services::telegram_auth;
use crate::config::TelegramAuth;
use laravel::console::{Console, command};

/// Register or remove the Telegram verification bot webhook (`POST /api/webhooks/telegram-bot`).
#[command("telegram:bot-webhook")]
async fn bot_webhook(
    #[arg(long)] url: Option<String>,
    #[arg(long)] delete: bool,
    console: &mut Console,
) -> laravel::Result<()> {
    let config = laravel::config()
        .get::<TelegramAuth>()
        .filter(|cfg| cfg.configured())
        .ok_or_else(|| laravel::abort_with(503, "Telegram bot authentication is not configured."))?
        .clone();

    if delete {
        telegram_auth::delete_telegram_bot_webhook(&config.bot_api_url, &config.bot_token).await?;
        console.success("Telegram bot webhook removed.");
        return Ok(());
    }

    let secret = config
        .resolved_webhook_secret()
        .ok_or_else(|| laravel::abort_with(422, "Telegram webhook secret is invalid."))?;
    let app_url = laravel::config().app.url.clone();
    let base_url = app_url.trim().trim_end_matches('/');
    let webhook_url = match url.as_deref().map(str::trim).filter(|value| !value.is_empty()) {
        Some(custom) => custom.to_owned(),
        None => {
            if base_url.is_empty() {
                return Err(laravel::abort_with(422, "APP_URL is empty; provide --url explicitly."));
            }
            format!("{base_url}/api/webhooks/telegram-bot")
        }
    };

    telegram_auth::set_telegram_bot_webhook(&config.bot_api_url, &config.bot_token, &webhook_url, &secret).await?;
    console.success(format!("Telegram bot webhook registered at {webhook_url}."));
    Ok(())
}
