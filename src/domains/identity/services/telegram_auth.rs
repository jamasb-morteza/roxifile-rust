use ring::hmac;
use sha2::{Digest, Sha256};
use std::hint::black_box;

const MAX_WIDGET_AGE_SECONDS: i64 = 300;
const MAX_CLOCK_SKEW_SECONDS: i64 = 60;

#[allow(clippy::too_many_arguments)]
pub(crate) fn verify_telegram_widget_payload(
    id: i64,
    first_name: &str,
    last_name: Option<&str>,
    username: Option<&str>,
    photo_url: Option<&str>,
    auth_date: i64,
    hash_hex: &str,
    bot_token: &str,
    now_unix: i64,
) -> laravel::Result<()> {
    let token = bot_token.trim();
    if token.is_empty() || id <= 0 || first_name.trim().is_empty() {
        return Err(laravel::abort_with(403, "Telegram authentication payload is invalid."));
    }
    if now_unix - auth_date > MAX_WIDGET_AGE_SECONDS || auth_date - now_unix > MAX_CLOCK_SKEW_SECONDS {
        return Err(laravel::abort_with(403, "Telegram login signature expired."));
    }

    let hash_bytes = decode_hex_32(hash_hex)
        .ok_or_else(|| laravel::abort_with(403, "Telegram login signature format is invalid."))?;

    let mut fields: Vec<(&str, String)> = vec![
        ("auth_date", auth_date.to_string()),
        ("first_name", first_name.to_owned()),
        ("id", id.to_string()),
    ];
    if let Some(value) = last_name.filter(|v| !v.is_empty()) {
        fields.push(("last_name", value.to_owned()));
    }
    if let Some(value) = photo_url.filter(|v| !v.is_empty()) {
        fields.push(("photo_url", value.to_owned()));
    }
    if let Some(value) = username.filter(|v| !v.is_empty()) {
        fields.push(("username", value.to_owned()));
    }
    fields.sort_by(|a, b| a.0.cmp(b.0));

    let data_check_string = fields
        .into_iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("\n");

    let secret_key = Sha256::digest(token.as_bytes());
    let key = hmac::Key::new(hmac::HMAC_SHA256, &secret_key);
    hmac::verify(&key, data_check_string.as_bytes(), &hash_bytes)
        .map_err(|_| laravel::abort_with(403, "Telegram login signature verification failed."))
}

pub(crate) async fn send_telegram_bot_message(
    bot_api_url: &str,
    bot_token: &str,
    chat_id: i64,
    text: &str,
) -> laravel::Result<()> {
    let base_url = bot_api_url.trim().trim_end_matches('/');
    let token = bot_token.trim();
    if token.is_empty() || base_url.is_empty() {
        return Err(laravel::abort_with(
            503,
            "Telegram bot authentication is not configured.",
        ));
    }
    if laravel::config().app.env.as_str() == "testing" && base_url == "https://api.telegram.org" {
        return Ok(());
    }

    let target_url = format!("{base_url}/bot{token}/sendMessage");
    let client = super::http_client::json_client(&target_url)
        .map_err(|_| laravel::abort_with(502, "Failed to initialize Telegram HTTP client."))?;
    let body = serde_json::to_string(&serde_json::json!({
        "chat_id": chat_id,
        "text": text,
    }))
    .map_err(|_| laravel::abort_with(500, "Failed to serialize Telegram message payload."))?;

    let response = client
        .post(target_url)
        .header("content-type", "application/json")
        .body(body)
        .send()
        .await
        .map_err(|_| laravel::abort_with(502, "Failed to deliver Telegram verification code."))?;

    if !response.status().is_success() {
        return Err(laravel::abort_with(
            502,
            "Telegram Bot API rejected the verification message.",
        ));
    }
    Ok(())
}

pub(crate) fn sha256_hex(input: &str) -> String {
    let digest = Sha256::digest(input.as_bytes());
    let mut out = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(out, "{byte:02x}");
    }
    out
}

pub(crate) fn constant_time_eq_hex(a: &str, b: &str) -> bool {
    let a_bytes = a.as_bytes();
    let b_bytes = b.as_bytes();
    if a_bytes.len() != b_bytes.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a_bytes.iter().zip(b_bytes.iter()) {
        diff |= x ^ y;
    }
    black_box(diff) == 0
}

fn decode_hex_32(input: &str) -> Option<[u8; 32]> {
    let trimmed = input.trim();
    if trimmed.len() != 64 {
        return None;
    }
    let bytes = trimmed.as_bytes();
    let mut out = [0u8; 32];
    let (chunks, _) = bytes.as_chunks::<2>();
    for (idx, chunk) in chunks.iter().enumerate() {
        let hi = hex_nibble(chunk[0])?;
        let lo = hex_nibble(chunk[1])?;
        out[idx] = (hi << 4) | lo;
    }
    Some(out)
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}
