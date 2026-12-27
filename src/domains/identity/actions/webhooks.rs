pub use crate::domains::identity::dto::webhooks::{ClaimedWebhookDelivery, WebhookDispatchReport};
use crate::domains::identity::dto::webhooks::{
    CreatedWebhookSubscription, WebhookDeliverySummary, WebhookSubscriptionSummary, hmac_sha256_hex, is_forbidden_ip,
    validate_webhook_events, validate_webhook_name, validate_webhook_url,
};
use crate::models::{User, WebhookDelivery, WebhookSubscription, WebhookSubscriptionPolicy};
use laravel::auth::Authorizable;
use laravel::db;
use laravel::model::{create, update};
use laravel::time::{Dates, Timestamp, ToSpan};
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

fn map_subscription(sub: WebhookSubscription) -> laravel::Result<WebhookSubscriptionSummary> {
    let events: Vec<String> = serde_json::from_value(sub.events)?;
    Ok(WebhookSubscriptionSummary {
        id: sub.id.to_string(),
        name: sub.name,
        target_url: sub.target_url,
        events,
        enabled: sub.enabled,
        max_retries: sub.max_retries,
    })
}

fn map_delivery(delivery: WebhookDelivery) -> WebhookDeliverySummary {
    WebhookDeliverySummary {
        id: delivery.id.to_string(),
        subscription_id: delivery.subscription_id.to_string(),
        event_type: delivery.event_type,
        signature: delivery.signature,
        timestamp_unix: delivery.timestamp_unix,
        status: delivery.status,
        attempts: delivery.attempts,
        last_http_status: delivery.last_http_status,
    }
}

pub(crate) async fn list_webhooks(user: &User) -> laravel::Result<Vec<WebhookSubscriptionSummary>> {
    let subs = user
        .webhook_subscriptions()
        .order_by(WebhookSubscription::id.desc())
        .get()
        .await?;
    subs.into_iter().map(map_subscription).collect()
}

pub(crate) async fn create_webhook(
    user: &User,
    name: &str,
    target_url: &str,
    events: Vec<String>,
    max_retries: i16,
) -> laravel::Result<CreatedWebhookSubscription> {
    let valid_name = validate_webhook_name(name)?;
    let valid_url = validate_webhook_url(target_url)?;
    let valid_events = validate_webhook_events(&events)?;
    if !(0..=10).contains(&max_retries) {
        return Err(laravel::abort_with(422, "max_retries must be between 0 and 10."));
    }

    let signing_secret = generate_signing_secret()?;
    let events_json = serde_json::to_value(&valid_events)?;
    let sub = create!(WebhookSubscription {
        user,
        name: valid_name,
        target_url: valid_url,
        events: events_json,
        signing_secret: &signing_secret,
        max_retries,
    })
    .await?;

    Ok(CreatedWebhookSubscription {
        subscription: map_subscription(sub)?,
        signing_secret,
    })
}

pub(crate) async fn delete_webhook(user: &User, id: i64) -> laravel::Result<()> {
    if id <= 0 {
        return Err(laravel::abort_with(422, "Invalid webhook identifier."));
    }
    let Some(sub) = WebhookSubscription::find(id).await? else {
        return Err(laravel::abort_with(404, "Webhook subscription unavailable."));
    };
    if !user.can(WebhookSubscriptionPolicy::delete, &sub).await? {
        return Err(laravel::abort_with(404, "Webhook subscription unavailable."));
    }
    sub.delete().await?;
    Ok(())
}

pub(crate) async fn enqueue_delivery(
    user: &User,
    subscription_id: i64,
    event_type: &str,
    payload: Value,
) -> laravel::Result<WebhookDeliverySummary> {
    if subscription_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid webhook identifier."));
    }
    let validated_event = validate_webhook_events(&[event_type.to_owned()])?;
    let event = validated_event[0].as_str();

    let Some(sub) = WebhookSubscription::find(subscription_id).await? else {
        return Err(laravel::abort_with(404, "Webhook subscription unavailable."));
    };
    if !user.can(WebhookSubscriptionPolicy::update, &sub).await? {
        return Err(laravel::abort_with(404, "Webhook subscription unavailable."));
    }

    if !sub.enabled {
        return Err(laravel::abort_with(422, "Webhook subscription is disabled."));
    }
    let subscribed_events: Vec<String> = serde_json::from_value(sub.events.clone())?;
    if !subscribed_events.iter().any(|e| e == event) {
        return Err(laravel::abort_with(422, "Webhook is not subscribed to this event."));
    }

    let ts = laravel::now().timestamp().as_second();
    let payload_json = serde_json::to_string(&payload)?;
    let signature = hmac_sha256_hex(&sub.signing_secret, &format!("{ts}.{payload_json}"));

    let delivery = create!(WebhookDelivery {
        subscription: &sub,
        user,
        event_type: event,
        payload,
        payload_raw: payload_json,
        signature,
        timestamp_unix: ts,
        status: "queued",
        attempts: 1i16,
    })
    .await?;

    let _ = crate::events::WebhookDeliveryEnqueued {
        delivery_id: delivery.id,
        subscription_id: delivery.subscription_id,
        user_id: user.id,
        event_type: delivery.event_type.clone(),
    }
    .dispatch()
    .await;

    Ok(map_delivery(delivery))
}

pub(crate) async fn list_deliveries(user: &User, subscription_id: i64) -> laravel::Result<Vec<WebhookDeliverySummary>> {
    if subscription_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid webhook identifier."));
    }
    let Some(sub) = WebhookSubscription::find(subscription_id).await? else {
        return Err(laravel::abort_with(404, "Webhook subscription unavailable."));
    };
    if !user.can(WebhookSubscriptionPolicy::view, &sub).await? {
        return Err(laravel::abort_with(404, "Webhook subscription unavailable."));
    }
    let deliveries = sub
        .deliveries()
        .order_by(WebhookDelivery::id.desc())
        .limit(50)
        .get()
        .await?;
    Ok(deliveries.into_iter().map(map_delivery).collect())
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
    let client = laravel::http::client::Client::new()
        .timeout(Duration::from_secs(10))
        .configure_transport(|transport| transport.redirect(laravel::http::client::reqwest::redirect::Policy::none()));

    let mut request = client
        .post(validated_url)
        .body(delivery.payload_json.clone(), "application/json");
    for (name, value) in webhook_request_headers(delivery) {
        request = request.header(name, value);
    }

    match request.await {
        Ok(response) => {
            let status = response.status().as_u16();
            if response.successful() {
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
            update!(WebhookDelivery::query().filter(WebhookDelivery::id.eq(id)) {
                status: "delivered",
                last_http_status: http_status,
                next_retry_at: None::<Timestamp>,
            })
            .await?;
            Ok("delivered")
        }
        Err(status_code) => {
            let http_status = status_code.and_then(|c| i16::try_from(c).ok());
            if attempts <= max_retries {
                let shift = u32::try_from((attempts - 1).clamp(0, 8)).unwrap_or(0);
                let backoff_seconds = (15_i64 << shift).min(3600);
                let next_retry = laravel::now().plus(backoff_seconds.seconds()).timestamp();
                update!(WebhookDelivery::query().filter(WebhookDelivery::id.eq(id)) {
                    status: "retrying",
                    attempts += 1,
                    last_http_status: http_status,
                    next_retry_at: next_retry,
                })
                .await?;
                Ok("retrying")
            } else {
                update!(WebhookDelivery::query().filter(WebhookDelivery::id.eq(id)) {
                    status: "failed",
                    last_http_status: http_status,
                    next_retry_at: None::<Timestamp>,
                })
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

/// Idempotently enqueues a signed webhook delivery for every enabled subscription
/// owned by `user_id` that listens to `event_type`. Callers must supply sanitized
/// scoped payloads only (no secrets, peer IDs, chat titles, or session IDs).
pub(crate) async fn enqueue_for_user_event(
    user_id: i64,
    event_type: &str,
    event_key: &str,
    payload: Value,
) -> laravel::Result<usize> {
    if user_id <= 0 {
        return Ok(0);
    }
    let validated = validate_webhook_events(&[event_type.to_owned()])?;
    let event = validated[0].as_str();
    let uid = u64::try_from(user_id)?;
    let subs = WebhookSubscription::query()
        .filter(WebhookSubscription::user_id.eq(uid) & WebhookSubscription::enabled.eq(true))
        .order_by(WebhookSubscription::id.asc())
        .get()
        .await?;
    let mut enqueued = 0usize;
    let payload_json = serde_json::to_string(&payload)?;
    for sub in subs {
        let subscribed_events: Vec<String> = serde_json::from_value(sub.events.clone())?;
        if !subscribed_events.iter().any(|e| e == event) {
            continue;
        }
        let sub_id = sub.id;
        let already = db::query!(
            "SELECT EXISTS(
                SELECT 1 FROM webhook_deliveries
                WHERE subscription_id = {sub_id}
                  AND event_type = {event}
                  AND payload->>'event_id' = {event_key}
            )"
        )
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
        if already {
            continue;
        }
        let ts = laravel::now().timestamp().as_second();
        let signature = hmac_sha256_hex(&sub.signing_secret, &format!("{ts}.{payload_json}"));
        let delivery = create!(WebhookDelivery {
            subscription: &sub,
            user_id: uid,
            event_type: event,
            payload: payload.clone(),
            payload_raw: payload_json.clone(),
            signature,
            timestamp_unix: ts,
            status: "queued",
            attempts: 1i16,
        })
        .await?;
        let _ = crate::events::WebhookDeliveryEnqueued {
            delivery_id: delivery.id,
            subscription_id: delivery.subscription_id,
            user_id: uid,
            event_type: delivery.event_type.clone(),
        }
        .dispatch()
        .await;
        enqueued += 1;
    }
    Ok(enqueued)
}
