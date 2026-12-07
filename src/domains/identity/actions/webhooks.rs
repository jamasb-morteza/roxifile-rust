use crate::domains::identity;
pub use crate::domains::identity::dto::webhooks::{ClaimedWebhookDelivery, WebhookDispatchReport};
use crate::domains::identity::dto::webhooks::{
    CreatedWebhookSubscription, WebhookDeliverySummary, WebhookSubscriptionSummary, hmac_sha256_hex, is_forbidden_ip,
    validate_webhook_events, validate_webhook_name, validate_webhook_url,
};
use crate::models::User;
use laravel::db;
use serde_json::Value;
use std::future::Future;
use std::time::Duration;
use url::Url;

fn generate_signing_secret() -> laravel::Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| laravel::abort_with(500, "Random generator failed."))?;
    let mut hex = String::with_capacity(64);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(hex, "{b:02x}");
    }
    Ok(format!("whsec_{hex}"))
}

fn map_subscription(row: &laravel::db::AnyRow) -> laravel::Result<WebhookSubscriptionSummary> {
    let events: Vec<String> = serde_json::from_str(&row.try_get::<String>("events")?)?;
    Ok(WebhookSubscriptionSummary {
        id: row.try_get::<i64>("id")?.to_string(),
        name: row.try_get("name")?,
        target_url: row.try_get("target_url")?,
        events,
        enabled: row.try_get("enabled")?,
        max_retries: row.try_get("max_retries")?,
    })
}

fn map_delivery(row: &laravel::db::AnyRow) -> laravel::Result<WebhookDeliverySummary> {
    Ok(WebhookDeliverySummary {
        id: row.try_get::<i64>("id")?.to_string(),
        subscription_id: row.try_get::<i64>("subscription_id")?.to_string(),
        event_type: row.try_get("event_type")?,
        signature: row.try_get("signature")?,
        timestamp_unix: row.try_get("timestamp_unix")?,
        status: row.try_get("status")?,
        attempts: row.try_get("attempts")?,
        last_http_status: row.try_get("last_http_status")?,
    })
}

pub(crate) async fn list_webhooks(user: &User) -> laravel::Result<Vec<WebhookSubscriptionSummary>> {
    let owner = identity::owner(user)?;
    let rows = db::query!(
        "SELECT id, name, target_url, events::text AS events, enabled, max_retries
         FROM webhook_subscriptions
         WHERE user_id = {owner}
         ORDER BY id DESC"
    )
    .select()
    .await?;
    rows.iter().map(map_subscription).collect()
}

pub(crate) async fn create_webhook(
    user: &User,
    name: &str,
    target_url: &str,
    events: Vec<String>,
    max_retries: i16,
) -> laravel::Result<CreatedWebhookSubscription> {
    let owner = identity::owner(user)?;
    let valid_name = validate_webhook_name(name)?;
    let valid_url = validate_webhook_url(target_url)?;
    let valid_events = validate_webhook_events(&events)?;
    if !(0..=10).contains(&max_retries) {
        return Err(laravel::abort_with(422, "max_retries must be between 0 and 10."));
    }

    let signing_secret = generate_signing_secret()?;
    let events_json = serde_json::to_string(&valid_events)?;
    let row = db::query!(
        "INSERT INTO webhook_subscriptions (user_id, name, target_url, events, signing_secret, max_retries)
         VALUES ({owner}, {valid_name}, {valid_url}, CAST({events_json} AS jsonb), {signing_secret}, {max_retries})
         RETURNING id, name, target_url, events::text AS events, enabled, max_retries"
    )
    .insert_returning()
    .await?
    .ok_or_else(|| laravel::abort_with(500, "Webhook subscription creation failed."))?;

    Ok(CreatedWebhookSubscription {
        subscription: map_subscription(&row)?,
        signing_secret,
    })
}

pub(crate) async fn delete_webhook(user: &User, id: i64) -> laravel::Result<()> {
    let owner = identity::owner(user)?;
    if id <= 0 {
        return Err(laravel::abort_with(422, "Invalid webhook identifier."));
    }
    let deleted = db::query!("DELETE FROM webhook_subscriptions WHERE id = {id} AND user_id = {owner}")
        .delete()
        .await?;
    if deleted == 0 {
        return Err(laravel::abort_with(404, "Webhook subscription unavailable."));
    }
    Ok(())
}

pub(crate) async fn enqueue_delivery(
    user: &User,
    subscription_id: i64,
    event_type: &str,
    payload: Value,
) -> laravel::Result<WebhookDeliverySummary> {
    let owner = identity::owner(user)?;
    if subscription_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid webhook identifier."));
    }
    let validated_event = validate_webhook_events(&[event_type.to_owned()])?;
    let event = validated_event[0].as_str();

    let sub = db::query!(
        "SELECT id, events::text AS events, signing_secret, enabled,
            extract(epoch from clock_timestamp())::bigint AS now_unix
         FROM webhook_subscriptions
         WHERE id = {subscription_id} AND user_id = {owner}"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort_with(404, "Webhook subscription unavailable."))?;

    if !sub.try_get::<bool>("enabled")? {
        return Err(laravel::abort_with(422, "Webhook subscription is disabled."));
    }
    let subscribed_events: Vec<String> = serde_json::from_str(&sub.try_get::<String>("events")?)?;
    if !subscribed_events.iter().any(|e| e == event) {
        return Err(laravel::abort_with(422, "Webhook is not subscribed to this event."));
    }

    let secret: String = sub.try_get("signing_secret")?;
    let ts: i64 = sub.try_get("now_unix")?;
    let payload_json = serde_json::to_string(&payload)?;
    let signature = hmac_sha256_hex(&secret, &format!("{ts}.{payload_json}"));

    let row = db::query!(
        "INSERT INTO webhook_deliveries (subscription_id, user_id, event_type, payload, payload_raw, signature, timestamp_unix, status, attempts)
         VALUES ({subscription_id}, {owner}, {event}, CAST({payload_json} AS jsonb), {payload_json}, {signature}, {ts}, 'queued', 1)
         RETURNING id, subscription_id, event_type, signature, timestamp_unix, status, attempts, last_http_status"
    )
    .insert_returning()
    .await?
    .ok_or_else(|| laravel::abort_with(500, "Webhook delivery insert failed."))?;

    map_delivery(&row)
}

pub(crate) async fn list_deliveries(user: &User, subscription_id: i64) -> laravel::Result<Vec<WebhookDeliverySummary>> {
    let owner = identity::owner(user)?;
    if subscription_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid webhook identifier."));
    }
    let exists = db::query!(
        "SELECT EXISTS(SELECT 1 FROM webhook_subscriptions WHERE id = {subscription_id} AND user_id = {owner})"
    )
    .scalar::<bool>()
    .await?;
    if exists != Some(true) {
        return Err(laravel::abort_with(404, "Webhook subscription unavailable."));
    }
    let rows = db::query!(
        "SELECT id, subscription_id, event_type, signature, timestamp_unix, status, attempts, last_http_status
         FROM webhook_deliveries
         WHERE subscription_id = {subscription_id} AND user_id = {owner}
         ORDER BY id DESC
         LIMIT 50"
    )
    .select()
    .await?;
    rows.iter().map(map_delivery).collect()
}

pub fn webhook_request_headers(delivery: &ClaimedWebhookDelivery) -> [(&'static str, String); 6] {
    [
        ("content-type", "application/json".to_owned()),
        ("user-agent", "RoxiFile-Webhook/1.0".to_owned()),
        ("x-roxifile-event", delivery.event_type.clone()),
        ("x-roxifile-delivery", delivery.id.to_string()),
        ("x-roxifile-timestamp", delivery.timestamp_unix.to_string()),
        ("x-roxifile-signature", format!("sha256={}", delivery.signature)),
    ]
}

pub async fn claim_due_deliveries(limit: i64) -> laravel::Result<Vec<ClaimedWebhookDelivery>> {
    let clamped = limit.clamp(1, 50);
    db::transaction(async |_| {
        let rows = db::query!(
            "WITH due AS (
                 SELECT d.id
                 FROM webhook_deliveries d
                 JOIN webhook_subscriptions s ON s.id = d.subscription_id
                 WHERE s.enabled = true
                   AND d.status IN ('queued', 'retrying')
                   AND (d.next_retry_at IS NULL OR d.next_retry_at <= clock_timestamp())
                 ORDER BY d.id ASC
                 LIMIT {clamped}
                 FOR UPDATE OF d SKIP LOCKED
             )
             UPDATE webhook_deliveries d
             SET next_retry_at = clock_timestamp() + interval '60 seconds'
             FROM due
             JOIN webhook_deliveries cur ON cur.id = due.id
             JOIN webhook_subscriptions sub ON sub.id = cur.subscription_id
             WHERE d.id = due.id
             RETURNING d.id, d.subscription_id, sub.target_url, d.event_type,
                       COALESCE(d.payload_raw, d.payload::text) AS payload_json, d.signature, d.timestamp_unix,
                       d.attempts, sub.max_retries"
        )
        .select()
        .await?;

        rows.into_iter()
            .map(|row| {
                Ok(ClaimedWebhookDelivery {
                    id: row.try_get("id")?,
                    subscription_id: row.try_get("subscription_id")?,
                    target_url: row.try_get("target_url")?,
                    event_type: row.try_get("event_type")?,
                    payload_json: row.try_get("payload_json")?,
                    signature: row.try_get("signature")?,
                    timestamp_unix: row.try_get("timestamp_unix")?,
                    attempts: row.try_get("attempts")?,
                    max_retries: row.try_get("max_retries")?,
                })
            })
            .collect()
    })
    .await
}

pub async fn deliver_http(delivery: &ClaimedWebhookDelivery) -> Result<u16, Option<u16>> {
    let Ok(validated_url) = validate_webhook_url(&delivery.target_url) else {
        return Err(None);
    };
    let Ok(parsed) = Url::parse(&validated_url) else {
        return Err(None);
    };
    let Some(host) = parsed.host_str() else {
        return Err(None);
    };
    let port = parsed.port_or_known_default().unwrap_or(443);
    let Ok(resolved) = tokio::net::lookup_host((host, port)).await else {
        return Err(None);
    };
    let mut has_address = false;
    for addr in resolved {
        has_address = true;
        if is_forbidden_ip(addr.ip()) {
            return Err(None);
        }
    }
    if !has_address {
        return Err(None);
    }

    let _ = rustls::crypto::ring::default_provider().install_default();
    let Ok(client) = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()
    else {
        return Err(None);
    };

    let mut request = client.post(validated_url).body(delivery.payload_json.clone());
    for (name, value) in webhook_request_headers(delivery) {
        request = request.header(name, value);
    }

    match request.send().await {
        Ok(response) => {
            let status = response.status().as_u16();
            if (200..=299).contains(&status) {
                Ok(status)
            } else {
                Err(Some(status))
            }
        }
        Err(_) => Err(None),
    }
}

pub async fn record_delivery_result(
    id: i64,
    attempts: i16,
    max_retries: i16,
    result: Result<u16, Option<u16>>,
) -> laravel::Result<&'static str> {
    match result {
        Ok(status_code) => {
            let http_status = i16::try_from(status_code).ok();
            db::query!(
                "UPDATE webhook_deliveries
                 SET status = 'delivered',
                     last_http_status = {http_status},
                     next_retry_at = NULL
                 WHERE id = {id}"
            )
            .update()
            .await?;
            Ok("delivered")
        }
        Err(status_code) => {
            let http_status = status_code.and_then(|c| i16::try_from(c).ok());
            if attempts <= max_retries {
                let shift = u32::try_from((attempts - 1).clamp(0, 8)).unwrap_or(0);
                let backoff_seconds = (15_i64 << shift).min(3600) as f64;
                db::query!(
                    "UPDATE webhook_deliveries
                     SET status = 'retrying',
                         attempts = attempts + 1,
                         last_http_status = {http_status},
                         next_retry_at = clock_timestamp() + make_interval(secs => {backoff_seconds})
                     WHERE id = {id}"
                )
                .update()
                .await?;
                Ok("retrying")
            } else {
                db::query!(
                    "UPDATE webhook_deliveries
                     SET status = 'failed',
                         last_http_status = {http_status},
                         next_retry_at = NULL
                     WHERE id = {id}"
                )
                .update()
                .await?;
                Ok("failed")
            }
        }
    }
}

pub async fn dispatch_due_deliveries(limit: i64) -> laravel::Result<WebhookDispatchReport> {
    dispatch_due_deliveries_with(limit, |delivery| {
        let delivery = delivery.clone();
        async move { deliver_http(&delivery).await }
    })
    .await
}

pub async fn dispatch_due_deliveries_with<F, Fut>(limit: i64, mut sender: F) -> laravel::Result<WebhookDispatchReport>
where
    F: FnMut(&ClaimedWebhookDelivery) -> Fut,
    Fut: Future<Output = Result<u16, Option<u16>>>,
{
    let batch = claim_due_deliveries(limit).await?;
    let mut report = WebhookDispatchReport::default();
    for delivery in batch {
        let outcome = sender(&delivery).await;
        match record_delivery_result(delivery.id, delivery.attempts, delivery.max_retries, outcome).await? {
            "delivered" => report.delivered += 1,
            "retrying" => report.retrying += 1,
            _ => report.failed += 1,
        }
    }
    Ok(report)
}
