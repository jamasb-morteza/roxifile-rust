use crate::domains::identity;
use crate::domains::identity::dto::webhooks::{
    CreatedWebhookSubscription, WebhookDeliverySummary, WebhookSubscriptionSummary, hmac_sha256_hex,
    validate_webhook_events, validate_webhook_name, validate_webhook_url,
};
use crate::models::User;
use laravel::db;
use serde_json::Value;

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
        "INSERT INTO webhook_deliveries (subscription_id, user_id, event_type, payload, signature, timestamp_unix, status, attempts)
         VALUES ({subscription_id}, {owner}, {event}, CAST({payload_json} AS jsonb), {signature}, {ts}, 'queued', 1)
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
