use app::domains::identity::jobs::webhooks::DispatchDueWebhooks;
use app::events::{
    CacheInvalidationRequested, CacheInvalidationScope, SecurityAuditRecorded, StorageNetworkUpdated,
    TransferLifecycleStage, TransferLifecycleTransitioned, TransferUpdated, WebhookDeliveryEnqueued,
    WorkspaceActivityCreated,
};
use app::models::User;
use app::notifications::{
    DatabaseAlertChannel, SecurityAlertNotification, SharingAlertNotification, TelegramSystemChannel,
    TransferAlertNotification,
};
use app::observability::cache;
use laravel::{Application, broadcast, db, event, feature::HasFeatures, notification, testing::prelude::*};
use serde_json::json;

fn database_queue_app() -> Application {
    app::testing::configure()
        .with_envs([("QUEUE_CONNECTION", "database")])
        .create()
}

#[laravel::test]
async fn event_list_and_route_list_commands_succeed(app: Application) -> laravel::Result<()> {
    app.command("event:list")
        .await
        .assert_successful()
        .assert_output_contains("TransferMaintenanceCompleted")
        .assert_output_contains("SecurityAuditRecorded")
        .assert_output_contains("CacheInvalidationRequested")
        .assert_output_contains("WebhookDeliveryEnqueued")
        .assert_output_contains("TransferLifecycleTransitioned")
        .assert_output_contains("on_security_audit_recorded")
        .assert_output_contains("handle_cache_invalidation")
        .assert_output_contains("on_webhook_delivery_enqueued")
        .assert_output_contains("on_transfer_lifecycle_transitioned");

    app.command("route:list")
        .await
        .assert_successful()
        .assert_output_contains("/files")
        .assert_output_contains("/api/v1/files")
        .assert_output_contains("/admin")
        .assert_output_contains("/broadcasting/auth");

    Ok(())
}

#[laravel::test(app = database_queue_app)]
async fn queue_work_drains_scheduled_maintenance_job_on_database_queue(app: Application) -> laravel::Result<()> {
    DispatchDueWebhooks {}.dispatch().await?;

    let queued_before = db::query!("SELECT count(*)::bigint FROM jobs WHERE queue = 'roxifile-maintenance'")
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
    assert_eq!(queued_before, 1);

    app.command_args(["queue:work", "--queue=roxifile-maintenance", "--stop-when-empty"])
        .await
        .assert_successful();

    let queued_after = db::query!("SELECT count(*)::bigint FROM jobs WHERE queue = 'roxifile-maintenance'")
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
    assert_eq!(queued_after, 0);

    Ok(())
}

#[laravel::test]
async fn domain_events_dispatch_for_audit_cache_webhooks_and_transfers(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let admin_id = i64::try_from(admin.id)?;
    db::query!("INSERT INTO account_administrators (user_id) VALUES ({admin_id})")
        .insert()
        .await?;

    // Live CacheInvalidationRequested event runs handle_cache_invalidation listener.
    let epoch_before = cache::admin_dashboard_epoch();
    cache::request_invalidation(CacheInvalidationScope::AdminDashboard).await;
    assert!(cache::admin_dashboard_epoch() > epoch_before);

    // Create a webhook subscription before enabling event::fake().
    let token_res = app
        .post("/account/api-tokens")
        .acting_as(&admin)
        .json(json!({ "name": "Event Test Token", "scopes": ["webhooks:write"] }))
        .await;
    token_res.assert_created();
    let bearer = format!("Bearer {}", token_res.json()["plain_text_token"].as_str().unwrap());

    let hook = app
        .post("/api/v1/webhooks")
        .header("authorization", &bearer)
        .json(json!({
            "name": "Event Hook",
            "target_url": "https://hooks.example.org/events",
            "events": ["file.created"]
        }))
        .await;
    hook.assert_created();
    let hook_id = hook.json()["subscription"]["id"].as_str().unwrap().to_owned();

    let events = event::fake();

    // Admin plan creation emits both SecurityAuditRecorded and CacheInvalidationRequested.
    let plan = app
        .post("/admin/plans")
        .acting_as(&admin)
        .json(json!({
            "slug": "event-tier",
            "name": "Event Tier",
            "description": "Emits typed events",
            "max_telegram_connections": 5,
            "max_drives_per_connection": 10,
            "max_channel_drives": 5,
            "max_bot_connections": 2,
            "max_concurrent_uploads": 4,
            "password": "password"
        }))
        .await;
    plan.assert_created();

    events.assert_dispatched_where::<SecurityAuditRecorded>(|ev| {
        ev.event_type == "administrator_plan_created" && ev.actor_user_id == Some(admin_id)
    });
    events
        .assert_dispatched_where::<CacheInvalidationRequested>(|ev| ev.scope == CacheInvalidationScope::AdminDashboard);

    // Enqueueing a webhook delivery emits WebhookDeliveryEnqueued.
    app.post(format!("/api/v1/webhooks/{hook_id}/test"))
        .header("authorization", &bearer)
        .json(json!({ "event_type": "file.created", "payload": { "ok": true } }))
        .await
        .assert_status(202);

    events.assert_dispatched_where::<WebhookDeliveryEnqueued>(|ev| {
        ev.user_id == admin.id && ev.event_type == "file.created"
    });

    // TransferLifecycleTransitioned event dispatches cleanly.
    TransferLifecycleTransitioned {
        transfer_id: 77,
        user_id: admin_id,
        stage: TransferLifecycleStage::Completed,
        bytes: Some(1024),
    }
    .dispatch()
    .await?;

    events.assert_dispatched_where::<TransferLifecycleTransitioned>(|ev| {
        ev.transfer_id == 77 && ev.stage == TransferLifecycleStage::Completed && ev.bytes == Some(1024)
    });

    Ok(())
}

#[laravel::test]
async fn broadcast_events_publish_to_authenticated_user_transfer_and_workspace_channels(
    app: Application,
) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let owner_id = i64::try_from(owner.id)?;

    let broadcasts = broadcast::fake();

    // Creating a workspace emits WorkspaceActivityCreated on presence-workspaces.{id} after commit.
    let ws_res = app
        .post("/workspaces")
        .acting_as(&owner)
        .json(json!({ "name": "Broadcast Space", "description": "Realtime check" }))
        .await;
    ws_res.assert_created();
    let ws_id: i64 = ws_res.json()["id"].as_str().unwrap().parse().unwrap();

    broadcasts.assert_broadcasted_where::<WorkspaceActivityCreated>(|b| {
        b.channels == [format!("presence-workspaces.{ws_id}")]
            && b.payload["action"] == "workspace.created"
            && b.payload["workspace_id"] == ws_id
    });

    // Creating and deleting an S3 connection emits StorageNetworkUpdated on private-users.{id}.
    let s3_res = app
        .post("/storage-network/s3")
        .acting_as(&owner)
        .json(json!({
            "label": "Realtime Bucket",
            "endpoint_url": "https://s3.us-east-1.amazonaws.com",
            "region": "us-east-1",
            "bucket": "roxi-realtime-test",
            "key_prefix": "uploads",
            "access_key_id": "AKIAEXAMPLE123",
            "secret_access_key": "secret-example-key",
            "path_style": true
        }))
        .await;
    s3_res.assert_created();
    let s3_id: i64 = s3_res.json()["data"]["id"].as_str().unwrap().parse().unwrap();

    broadcasts.assert_broadcasted_where::<StorageNetworkUpdated>(|b| {
        b.channels == [format!("private-users.{owner_id}")]
            && b.payload["provider"] == "s3"
            && b.payload["action"] == "created"
            && b.payload["resource_id"] == s3_id
    });

    app.delete(format!("/storage-network/s3/{s3_id}"))
        .acting_as(&owner)
        .await
        .assert_ok();

    broadcasts.assert_broadcasted_where::<StorageNetworkUpdated>(|b| {
        b.channels == [format!("private-users.{owner_id}")]
            && b.payload["action"] == "deleted"
            && b.payload["resource_id"] == s3_id
    });

    // TransferUpdated broadcasts to both private-transfers.{id} and private-users.{id} with monotonic revision.
    TransferUpdated {
        transfer_id: 901,
        user_id: owner_id,
        stage: "completed".to_owned(),
        bytes: Some(4096),
        revision: 3,
    }
    .dispatch()
    .await?;

    broadcasts.assert_broadcasted_where::<TransferUpdated>(|b| {
        b.channels == ["private-transfers.901", &format!("private-users.{owner_id}")]
            && b.payload["stage"] == "completed"
            && b.payload["revision"] == 3
    });

    Ok(())
}

#[laravel::test]
async fn notifications_deliver_security_sharing_and_transfer_alerts_across_channels(
    app: Application,
) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let invitee = User::factory().create().await?;
    let owner_id = i64::try_from(owner.id)?;

    let notifications = notification::fake();

    // 1. SecurityAlertNotification via SecurityAuditRecorded listener (Mail + Telegram; skips DB to avoid duplicate audit rows).
    SecurityAuditRecorded {
        actor_user_id: Some(owner_id),
        target_user_id: Some(owner_id),
        event_type: "password.changed".to_owned(),
        summary: "Password rotated from settings".to_owned(),
    }
    .dispatch()
    .await?;

    notifications.assert_sent_to_where::<SecurityAlertNotification>(&owner, |sent| {
        sent.queued()
            && sent
                .mail()
                .is_some_and(|mail| mail.subject().contains("password.changed"))
            && sent
                .message::<TelegramSystemChannel>()
                .is_some_and(|msg| msg.purpose == "security_alert" && msg.body.contains("Password rotated"))
            && sent.message::<DatabaseAlertChannel>().is_none()
    });

    // 2. SharingAlertNotification via workspace invitation to an existing user (Mail + Telegram + Database).
    let ws_res = app
        .post("/workspaces")
        .acting_as(&owner)
        .json(json!({ "name": "Notify Team", "description": "Alerts test" }))
        .await;
    ws_res.assert_created();
    let ws_id: i64 = ws_res.json()["id"].as_str().unwrap().parse().unwrap();

    app.post(format!("/workspaces/{ws_id}/invitations"))
        .acting_as(&owner)
        .json(json!({ "email": invitee.email, "role": "editor" }))
        .await
        .assert_created();

    notifications.assert_sent_to_where::<SharingAlertNotification>(&invitee, |sent| {
        sent.queued()
            && sent.notification().workspace_id == ws_id
            && sent.mail().is_some_and(|mail| mail.subject().contains("Notify Team"))
            && sent
                .message::<TelegramSystemChannel>()
                .is_some_and(|msg| msg.purpose == "sharing_alert" && msg.body.contains("Notify Team"))
            && sent
                .message::<DatabaseAlertChannel>()
                .is_some_and(|msg| msg.category == "sharing" && msg.event_type == "workspace.invited")
    });

    // 3. TransferAlertNotification via TransferLifecycleTransitioned listener (Mail + Telegram + Database).
    TransferLifecycleTransitioned {
        transfer_id: 777,
        user_id: owner_id,
        stage: TransferLifecycleStage::Completed,
        bytes: Some(8192),
    }
    .dispatch()
    .await?;

    notifications.assert_sent_to_where::<TransferAlertNotification>(&owner, |sent| {
        sent.queued()
            && sent.notification().transfer_id == 777
            && sent
                .mail()
                .is_some_and(|mail| mail.subject().contains("#777") && mail.subject().contains("completed"))
            && sent
                .message::<TelegramSystemChannel>()
                .is_some_and(|msg| msg.purpose == "transfer_alert" && msg.body.contains("8192 bytes"))
            && sent
                .message::<DatabaseAlertChannel>()
                .is_some_and(|msg| msg.category == "transfer" && msg.event_type == "transfer.completed")
    });

    Ok(())
}

#[laravel::test]
async fn feature_flags_evaluate_per_user_and_support_fakes(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let _ = app;

    let default_adaptive = user.features().active(app::features::music_aware_adaptive).await?;
    assert!(!default_adaptive);

    let default_managed = user
        .features()
        .active(app::features::managed_telegram_transfers)
        .await?;
    assert!(!default_managed);

    let features = laravel::feature::fake();
    features.activate_for(&user, app::features::music_aware_adaptive, true);
    user.features().assert_active(app::features::music_aware_adaptive).await;

    Ok(())
}
