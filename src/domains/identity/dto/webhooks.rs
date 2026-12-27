use serde::Serialize;
use sha2::{Digest, Sha256};
use std::net::IpAddr;
use url::Url;

pub const ALLOWED_WEBHOOK_EVENTS: [&str; 10] = [
    "transfer.completed",
    "file.created",
    "file.deleted",
    "sharing.created",
    "storage.reconciled",
    "managed.pairing.observed",
    "managed.drive.activated",
    "managed.access.revoked",
    "managed.inbox.imported",
    "managed.transfer.verified",
];

#[derive(Clone, Debug, Serialize)]
pub struct WebhookSubscriptionSummary {
    pub id: String,
    pub name: String,
    pub target_url: String,
    pub events: Vec<String>,
    pub enabled: bool,
    pub max_retries: i16,
}

#[derive(Clone, Debug, Serialize)]
pub struct CreatedWebhookSubscription {
    pub subscription: WebhookSubscriptionSummary,
    pub signing_secret: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct WebhookDeliverySummary {
    pub id: String,
    pub subscription_id: String,
    pub event_type: String,
    pub signature: String,
    pub timestamp_unix: i64,
    pub status: String,
    pub attempts: i16,
    pub last_http_status: Option<i16>,
}

#[derive(Clone, Debug)]
pub struct ClaimedWebhookDelivery {
    pub id: i64,
    pub subscription_id: i64,
    pub target_url: String,
    pub event_type: String,
    pub payload_json: String,
    pub signature: String,
    pub timestamp_unix: i64,
    pub attempts: i16,
    pub max_retries: i16,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct WebhookDispatchReport {
    pub delivered: usize,
    pub retrying: usize,
    pub failed: usize,
}

pub fn is_forbidden_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            v4.is_loopback()
                || v4.is_private()
                || v4.is_link_local()
                || v4.is_unspecified()
                || v4.is_broadcast()
                || v4.is_multicast()
        }
        IpAddr::V6(v6) => {
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || v6.is_unique_local()
                || v6.is_unicast_link_local()
        }
    }
}

pub fn validate_webhook_name(raw: &str) -> laravel::Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 100 || trimmed.chars().any(char::is_control) {
        return Err(laravel::abort_with(422, "Invalid webhook name."));
    }
    Ok(trimmed.to_owned())
}

pub fn validate_webhook_url(raw: &str) -> laravel::Result<String> {
    let trimmed = raw.trim();
    let parsed = Url::parse(trimmed).map_err(|_| laravel::abort_with(422, "Invalid webhook URL."))?;
    if parsed.scheme() != "https" || !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(laravel::abort_with(
            422,
            "Webhook URLs must use HTTPS without credentials.",
        ));
    }
    let Some(host) = parsed.host_str() else {
        return Err(laravel::abort_with(422, "Webhook URL requires a host."));
    };
    let lower_host = host.to_ascii_lowercase();
    if lower_host == "localhost" || lower_host.ends_with(".localhost") || lower_host.ends_with(".local") {
        return Err(laravel::abort_with(422, "Webhook host cannot target local addresses."));
    }
    let trimmed_brackets = host.trim_start_matches('[').trim_end_matches(']');
    if let Ok(ip) = trimmed_brackets.parse::<IpAddr>()
        && is_forbidden_ip(ip)
    {
        return Err(laravel::abort_with(
            422,
            "Webhook host cannot target private or link-local IP addresses.",
        ));
    }
    Ok(parsed.to_string())
}

pub fn validate_webhook_events(raw: &[String]) -> laravel::Result<Vec<String>> {
    if raw.is_empty() || raw.len() > ALLOWED_WEBHOOK_EVENTS.len() {
        return Err(laravel::abort_with(
            422,
            format!(
                "Provide between 1 and {} valid webhook events.",
                ALLOWED_WEBHOOK_EVENTS.len()
            ),
        ));
    }
    let mut out = Vec::with_capacity(raw.len());
    for ev in raw {
        let trimmed = ev.trim();
        if !ALLOWED_WEBHOOK_EVENTS.contains(&trimmed) {
            return Err(laravel::abort_with(
                422,
                format!("Unsupported webhook event: {trimmed}"),
            ));
        }
        if !out.iter().any(|existing: &String| existing == trimmed) {
            out.push(trimmed.to_owned());
        }
    }
    Ok(out)
}

/// Computes lowercase hex RFC 2104 HMAC-SHA256 using `sha2::Sha256`.
pub fn hmac_sha256_hex(secret: &str, message: &str) -> String {
    let mut key_block = [0u8; 64];
    let key_bytes = secret.as_bytes();
    if key_bytes.len() > 64 {
        let hashed = Sha256::digest(key_bytes);
        key_block[..32].copy_from_slice(&hashed);
    } else {
        key_block[..key_bytes.len()].copy_from_slice(key_bytes);
    }

    let mut ipad = [0x36u8; 64];
    let mut opad = [0x5cu8; 64];
    for i in 0..64 {
        ipad[i] ^= key_block[i];
        opad[i] ^= key_block[i];
    }

    let mut inner = Sha256::new();
    inner.update(ipad);
    inner.update(message.as_bytes());
    let inner_digest = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(opad);
    outer.update(inner_digest);
    let final_digest = outer.finalize();

    let mut hex = String::with_capacity(64);
    for b in final_digest {
        use std::fmt::Write as _;
        let _ = write!(hex, "{b:02x}");
    }
    hex
}
