#[path = "support/tus_app.rs"]
mod tus_app;

use app::models::User;
use laravel::{db, testing::prelude::*};
use serde_json::json;
use tus_app::isolated_tus_app;

#[laravel::test]
async fn admin_plans_enforce_auth_password_peer_admin_protection_and_audit(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let peer_admin = User::factory().create().await?;
    let user = User::factory().create().await?;
    let admin_id = i64::try_from(admin.id)?;
    let peer_id = i64::try_from(peer_admin.id)?;
    let user_id = i64::try_from(user.id)?;

    db::query!("INSERT INTO account_administrators (user_id) VALUES ({admin_id}), ({peer_id}) ON CONFLICT DO NOTHING")
        .insert()
        .await?;

    // Non-admin gets 403 on all admin plan endpoints.
    app.get("/admin/plans").acting_as(&user).await.assert_status(403);
    app.post("/admin/plans")
        .acting_as(&user)
        .json(json!({
            "slug": "vip",
            "name": "VIP",
            "max_telegram_connections": 2,
            "max_drives_per_connection": 5,
            "max_channel_drives": 2,
            "max_bot_connections": 1,
            "max_concurrent_uploads": 3,
            "password": "password",
        }))
        .await
        .assert_status(403);
    app.patch(format!("/admin/users/{user_id}/limits"))
        .acting_as(&user)
        .json(json!({ "password": "password" }))
        .await
        .assert_status(403);

    // Wrong password -> 403.
    app.post("/admin/plans")
        .acting_as(&admin)
        .json(json!({
            "slug": "vip",
            "name": "VIP",
            "max_telegram_connections": 2,
            "max_drives_per_connection": 5,
            "max_channel_drives": 2,
            "max_bot_connections": 1,
            "max_concurrent_uploads": 3,
            "password": "wrong-password",
        }))
        .await
        .assert_status(403);

    // Create custom plan.
    let created = app
        .post("/admin/plans")
        .acting_as(&admin)
        .json(json!({
            "slug": "vip",
            "name": "VIP",
            "description": "Custom tier",
            "max_telegram_connections": 3,
            "max_drives_per_connection": 8,
            "max_channel_drives": 2,
            "max_bot_connections": 1,
            "max_concurrent_uploads": 4,
            "password": "password",
        }))
        .await;
    created.assert_created();
    let vip_id = created.json()["id"].as_str().unwrap().to_owned();

    // Edit plan.
    app.patch(format!("/admin/plans/{vip_id}"))
        .acting_as(&admin)
        .json(json!({ "name": "VIP Plus", "max_bot_connections": 2, "password": "password" }))
        .await
        .assert_ok()
        .assert_json_path("name", json!("VIP Plus"))
        .assert_json_path("max_bot_connections", json!(2));

    // Set default plan.
    let updated_plans = app
        .post(format!("/admin/plans/{vip_id}/default"))
        .acting_as(&admin)
        .json(json!({ "password": "password" }))
        .await;
    updated_plans.assert_ok();
    assert!(
        updated_plans.json()["plans"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["slug"] == "vip" && p["is_default"] == true)
    );

    // Cannot modify peer administrator's limits (403), CAN modify own and ordinary user.
    app.patch(format!("/admin/users/{peer_id}/limits"))
        .acting_as(&admin)
        .json(json!({ "plan_id": vip_id, "password": "password" }))
        .await
        .assert_status(403);

    app.patch(format!("/admin/users/{user_id}/limits"))
        .acting_as(&admin)
        .json(json!({
            "plan_id": vip_id,
            "max_bot_connections": 0,
            "password": "password",
        }))
        .await
        .assert_ok()
        .assert_json_path("effective_limits.plan_slug", json!("vip"))
        .assert_json_path("effective_limits.max_bot_connections", json!(0))
        .assert_json_path("effective_limits.has_overrides", json!(true));

    app.patch(format!("/admin/users/{admin_id}/limits"))
        .acting_as(&admin)
        .json(json!({ "plan_id": vip_id, "password": "password" }))
        .await
        .assert_ok();

    let audits = db::query!(
        "SELECT count(*) FROM account_security_audit_logs
         WHERE actor_user_id={admin_id} AND (event_type LIKE 'administrator_%plan%' OR event_type = 'administrator_user_limits_updated')"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0);
    assert!(audits >= 4);

    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn plan_limits_enforce_connections_bots_drives_channels_and_concurrent_uploads(
    app: Application,
) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let user = User::factory().create().await?;
    let admin_id = i64::try_from(admin.id)?;
    let user_id = i64::try_from(user.id)?;
    db::query!("INSERT INTO account_administrators (user_id) VALUES ({admin_id}) ON CONFLICT DO NOTHING")
        .insert()
        .await?;

    let free_id = db::query!("SELECT id FROM user_plans WHERE slug='free'")
        .scalar::<i64>()
        .await?
        .unwrap();

    // Assign Free plan (1 conn, 3 drives/conn, 1 channel, 0 bots, 2 concurrent uploads).
    app.patch(format!("/admin/users/{user_id}/limits"))
        .acting_as(&admin)
        .json(json!({ "plan_id": free_id.to_string(), "password": "password" }))
        .await
        .assert_ok();

    // Check /account/limits.
    app.get("/account/limits")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("limits.plan_slug", json!("free"))
        .assert_json_path("limits.max_telegram_connections", json!(1))
        .assert_json_path("limits.max_bot_connections", json!(0))
        .assert_json_path("limits.max_concurrent_uploads", json!(2));

    // Bot connection blocked on Free (max_bot_connections = 0).
    app.post("/account/telegram-connections")
        .acting_as(&user)
        .json(json!({
            "kind": "bot",
            "label": "Bot",
            "destination_kind": "channel",
            "destination_chat_id": "-1001234567000",
        }))
        .await
        .assert_status(409);

    // First personal connection succeeds; second fails (max_telegram_connections = 1).
    let first = app
        .post("/account/telegram-connections")
        .acting_as(&user)
        .json(json!({ "kind": "personal", "label": "Primary" }))
        .await;
    first.assert_created();
    let sid: i64 = first.json()["id"].as_str().unwrap().parse().unwrap();

    app.post("/account/telegram-connections")
        .acting_as(&user)
        .json(json!({ "kind": "personal", "label": "Second" }))
        .await
        .assert_status(409);

    // Override bot limit = 1 and connection limit = 2 -> bot connection succeeds!
    app.patch(format!("/admin/users/{user_id}/limits"))
        .acting_as(&admin)
        .json(json!({
            "plan_id": free_id.to_string(),
            "max_telegram_connections": 2,
            "max_bot_connections": 1,
            "password": "password",
        }))
        .await
        .assert_ok();

    let bot_conn = app
        .post("/account/telegram-connections")
        .acting_as(&user)
        .json(json!({
            "kind": "bot",
            "label": "Bot OK",
            "destination_kind": "group",
            "destination_chat_id": "-1001234567001",
        }))
        .await;
    bot_conn.assert_created();

    // Drives per connection cap = 3 (sid already has Saved Messages = 1).
    app.post(format!("/account/telegram-connections/{sid}/drives"))
        .acting_as(&user)
        .json(json!({
            "label": "Ch 1",
            "destination_kind": "channel",
            "destination_chat_id": "-100111000111",
        }))
        .await
        .assert_created();

    // Second channel drive blocked by max_channel_drives = 1.
    app.post(format!("/account/telegram-connections/{sid}/drives"))
        .acting_as(&user)
        .json(json!({
            "label": "Ch 2",
            "destination_kind": "channel",
            "destination_chat_id": "-100111000222",
        }))
        .await
        .assert_status(409);

    // Third drive as a group succeeds; fourth group drive blocked by max_drives_per_connection = 3.
    app.post(format!("/account/telegram-connections/{sid}/drives"))
        .acting_as(&user)
        .json(json!({
            "label": "Grp 1",
            "destination_kind": "group",
            "destination_chat_id": "-100222000111",
        }))
        .await
        .assert_created();
    app.post(format!("/account/telegram-connections/{sid}/drives"))
        .acting_as(&user)
        .json(json!({
            "label": "Grp 2",
            "destination_kind": "group",
            "destination_chat_id": "-100222000222",
        }))
        .await
        .assert_status(409);

    // Concurrent uploads cap = 2: first two TUS POSTs succeed, third returns 429!
    let u1 = app
        .post("/tus")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", "128")
        .await;
    u1.assert_status(201);
    let loc1 = u1.header("location").unwrap().to_owned();

    let u2 = app
        .post("/tus")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", "128")
        .await;
    u2.assert_status(201);

    app.post("/tus")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", "128")
        .await
        .assert_status(429);

    // Terminating one upload frees a slot immediately.
    app.delete(&loc1)
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .await
        .assert_status(204);

    app.post("/tus")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", "128")
        .await
        .assert_status(201);

    Ok(())
}
