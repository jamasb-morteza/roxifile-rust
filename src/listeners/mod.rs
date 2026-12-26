use laravel::event::{Event, listener};
use laravel::notification;

use crate::events::{
    CacheInvalidationRequested, SecurityAuditRecorded, TransferLifecycleTransitioned, TransferMaintenanceCompleted,
    WebhookDeliveryEnqueued,
};
use crate::models::User;
use crate::notifications::{SecurityAlertNotification, TransferAlertNotification};
use std::sync::Mutex;

// Process-local observability, never a source of durable transfer state.
static MAINTENANCE: Mutex<[u64; 4]> = Mutex::new([0; 4]);

#[listener]
pub async fn record_transfer_maintenance(event: Event<TransferMaintenanceCompleted>) {
    if laravel::foundation::host().is_some_and(|host| host.is_worker()) {
        let mut totals = MAINTENANCE.lock().unwrap_or_else(|error| error.into_inner());
        for (total, increment) in totals.iter_mut().zip([1, event.expired, event.pruned, event.retired]) {
            *total = total.saturating_add(increment);
        }
    } else {
        tracing::info!(
            expired = event.expired,
            pruned = event.pruned,
            retired = event.retired,
            "Transfer maintenance completed"
        );
    }
}

#[listener]
pub async fn on_security_audit_recorded(event: Event<SecurityAuditRecorded>) {
    tracing::info!(
        actor_user_id = event.actor_user_id,
        target_user_id = event.target_user_id,
        event_type = %event.event_type,
        summary = %event.summary,
        "Security audit event recorded"
    );
    if event.event_type.starts_with("notify.") {
        return;
    }
    if let Some(target_id) = event.target_user_id.and_then(|id| u64::try_from(id).ok())
        && let Ok(Some(target)) = User::find(target_id).await
        && let Err(error) = notification::to(&target)
            .queue(SecurityAlertNotification {
                event_type: event.event_type.clone(),
                summary: event.summary.clone(),
                actor_user_id: event.actor_user_id,
                persist_database: false,
            })
            .await
    {
        tracing::warn!(
            target_user_id = target_id,
            event_type = %event.event_type,
            error = %error,
            "Failed to queue security alert notification"
        );
    }
}

#[listener]
pub async fn handle_cache_invalidation(event: Event<CacheInvalidationRequested>) {
    crate::observability::cache::apply_invalidation(event.scope).await;
}

#[listener]
pub async fn on_webhook_delivery_enqueued(event: Event<WebhookDeliveryEnqueued>) {
    tracing::info!(
        delivery_id = event.delivery_id,
        subscription_id = event.subscription_id,
        user_id = event.user_id,
        event_type = %event.event_type,
        "Webhook delivery enqueued"
    );
}

#[listener]
pub async fn on_transfer_lifecycle_transitioned(event: Event<TransferLifecycleTransitioned>) {
    tracing::info!(
        transfer_id = event.transfer_id,
        user_id = event.user_id,
        stage = event.stage.as_str(),
        bytes = event.bytes,
        "Transfer lifecycle transitioned"
    );
    if let Ok(user_id) = u64::try_from(event.user_id)
        && let Ok(Some(owner)) = User::find(user_id).await
        && let Err(error) = notification::to(&owner)
            .queue(TransferAlertNotification {
                transfer_id: event.transfer_id,
                stage: event.stage.as_str().to_owned(),
                bytes: event.bytes,
            })
            .await
    {
        tracing::warn!(
            transfer_id = event.transfer_id,
            user_id,
            error = %error,
            "Failed to queue transfer alert notification"
        );
    }
}

pub async fn flush_transfer_maintenance_metrics() {
    let [passes, expired, pruned, retired] = {
        let mut totals = MAINTENANCE.lock().unwrap_or_else(|error| error.into_inner());
        std::mem::take(&mut *totals)
    };
    if passes > 0 {
        tracing::info!(passes, expired, pruned, retired, "Transfer maintenance worker metrics");
    }
}
