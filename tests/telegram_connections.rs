#[path = "support/tus_app.rs"]
mod tus_app;

use app::models::User;
use laravel::{db, testing::prelude::*};
use serde_json::{Value, json};
use tus_app::isolated_tus_app;

#[laravel::test]
async fn telegram_connection_crud_defaults_destinations_and_admin_sharing_enforced(
    app: Application,
) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let stranger = User::factory().create().await?;
    let unverified = User::factory().unverified().create().await?;
    let admin = User::factory().create().await?;
    let admin_id = i64::try_from(admin.id)?;
    db::query!("INSERT INTO account_administrators (user_id) VALUES ({admin_id}) ON CONFLICT DO NOTHING")
        .insert()
        .await?;

    // Unauthenticated & unverified users fail closed.
    app.get("/account/telegram-connections").await.assert_status(401);
    app.post("/account/telegram-connections")
        .acting_as(&unverified)
        .json(json!({ "kind": "personal", "label": "Blocked" }))
        .await
        .assert_status(403);

    // Bot connections require a channel or group target, never Saved Messages.
    app.post("/account/telegram-connections")
        .acting_as(&owner)
        .json(json!({ "kind": "bot", "label": "Bad bot", "destination_kind": "saved_messages" }))
        .await
        .assert_status(422);

    // Max upload size cannot exceed quota.
    app.post("/account/telegram-connections")
        .acting_as(&owner)
        .json(json!({
            "kind": "personal",
            "label": "Bad limits",
            "quota_bytes": "1024",
            "max_upload_bytes": "2048",
        }))
        .await
        .assert_status(422);

    // Create default personal Saved Messages connection.
    let personal_res = app
        .post("/account/telegram-connections")
        .acting_as(&owner)
        .json(json!({
            "kind": "personal",
            "label": "Primary Drive",
            "destination_kind": "saved_messages",
            "quota_bytes": "10485760",
            "max_upload_bytes": "4194304",
            "is_default": true,
        }))
        .await;
    personal_res.assert_created();
    let p_id = personal_res.json()["id"].as_str().unwrap().to_owned();
    assert_eq!(personal_res.json()["kind"], "personal");
    assert_eq!(personal_res.json()["destination_kind"], "saved_messages");
    assert_eq!(personal_res.json()["is_default"], true);
    assert_eq!(personal_res.json()["quota_bytes"], "10485760");

    // Create second bot connection targeting a private channel and promote it to default.
    let bot_res = app
        .post("/account/telegram-connections")
        .acting_as(&owner)
        .json(json!({
            "kind": "bot",
            "label": "Bot Archive",
            "destination_kind": "channel",
            "destination_chat_id": "-1001999888777",
            "destination_title": "Vault Channel",
            "is_default": true,
        }))
        .await;
    bot_res.assert_created();
    let b_id = bot_res.json()["id"].as_str().unwrap().to_owned();
    assert_eq!(bot_res.json()["kind"], "bot");
    assert_eq!(bot_res.json()["destination_kind"], "channel");
    assert_eq!(bot_res.json()["destination_chat_id"], "-1001999888777");
    assert_eq!(bot_res.json()["is_default"], true);

    // Verify single-default exclusivity across owner connections.
    let list_res = app.get("/account/telegram-connections").acting_as(&owner).await;
    list_res.assert_ok();
    let conns = list_res.json()["connections"].as_array().unwrap().clone();
    assert_eq!(conns.len(), 2);
    let defaults: Vec<&Value> = conns.iter().filter(|c| c["is_default"] == true).collect();
    assert_eq!(defaults.len(), 1);
    assert_eq!(defaults[0]["id"], b_id);

    // Cross-account mutations return 404.
    app.patch(format!("/account/telegram-connections/{p_id}"))
        .acting_as(&stranger)
        .json(json!({ "label": "Hijacked" }))
        .await
        .assert_not_found();

    // Ordinary user cannot enable shared_enabled (403); admin can.
    app.patch(format!("/account/telegram-connections/{p_id}"))
        .acting_as(&owner)
        .json(json!({ "shared_enabled": true }))
        .await
        .assert_status(403);

    // Update destination and clear quota on personal connection.
    let patch_res = app
        .patch(format!("/account/telegram-connections/{p_id}"))
        .acting_as(&owner)
        .json(json!({
            "label": "Channel Mirror",
            "destination_kind": "group",
            "destination_chat_id": -100555444333i64,
            "destination_title": "Family Storage",
            "quota_bytes": null,
            "max_upload_bytes": null,
        }))
        .await;
    patch_res.assert_ok();
    assert_eq!(patch_res.json()["destination_kind"], "group");
    assert_eq!(patch_res.json()["destination_chat_id"], "-100555444333");
    assert!(patch_res.json()["quota_bytes"].is_null());

    // Admin creates a shared connection.
    let admin_conn = app
        .post("/account/telegram-connections")
        .acting_as(&admin)
        .json(json!({ "kind": "personal", "label": "Roxi Shared" }))
        .await;
    admin_conn.assert_created();
    let admin_conn_id = admin_conn.json()["id"].as_str().unwrap().to_owned();
    app.patch(format!("/account/telegram-connections/{admin_conn_id}"))
        .acting_as(&admin)
        .json(json!({ "shared_enabled": true }))
        .await
        .assert_ok()
        .assert_json_path("shared_enabled", json!(true));

    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn telegram_provider_enforces_connection_max_upload_and_quota_bytes(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let owner_id = i64::try_from(owner.id)?;

    let created = app
        .post("/account/telegram-connections")
        .acting_as(&owner)
        .json(json!({
            "kind": "personal",
            "label": "Capped Personal",
            "quota_bytes": "3072",
            "max_upload_bytes": "2048",
        }))
        .await;
    created.assert_created();
    let sid: i64 = created.json()["id"].as_str().unwrap().parse().unwrap();

    // Synthetic authorized session fixture (no live MTProto call).
    db::query!(
        "UPDATE telegram_sessions
         SET state='authorized', telegram_account_id=777001, verified_home_dc=2, encrypted_snapshot='fixture'
         WHERE id={sid} AND user_id={owner_id}"
    )
    .update()
    .await?;

    // Upload > max_upload_bytes (2048) is rejected -> ProviderError::Unsupported (400).
    app.post("/tus")
        .acting_as(&owner)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", "2560")
        .header("roxifile-telegram-session", sid.to_string())
        .await
        .assert_status(400);

    // Upload <= max_upload_bytes (2048) and <= quota_bytes (3072) succeeds.
    app.post("/tus")
        .acting_as(&owner)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", "2048")
        .header("roxifile-telegram-session", sid.to_string())
        .await
        .assert_created();

    // A paused upload still owns its full reservation.
    db::query!(
        "UPDATE upload_transfers SET state='paused'
        WHERE user_id={owner_id} AND id IN (SELECT transfer_id FROM telegram_upload_bindings WHERE session_id={sid})"
    )
    .update()
    .await?;
    let overview = app.get("/account/telegram-connections").acting_as(&owner).await;
    overview.assert_ok();
    assert_eq!(overview.json()["connections"][0]["used_bytes"], "2048");

    // Second upload of 2048 bytes pushes total (4096) past quota_bytes (3072) -> ProviderError::Unavailable (404).
    app.post("/tus")
        .acting_as(&owner)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", "2048")
        .header("roxifile-telegram-session", sid.to_string())
        .await
        .assert_status(404);

    // Smaller upload of 1024 bytes fits exactly inside remaining quota (2048 + 1024 = 3072).
    app.post("/tus")
        .acting_as(&owner)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", "1024")
        .header("roxifile-telegram-session", sid.to_string())
        .await
        .assert_created();

    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn telegram_invites_shared_grants_auth_guards_and_disconnect_work(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let admin_id = i64::try_from(admin.id)?;
    let recipient = User::factory().create().await?;
    let wrong_user = User::factory().create().await?;
    db::query!("INSERT INTO account_administrators (user_id) VALUES ({admin_id}) ON CONFLICT DO NOTHING")
        .insert()
        .await?;

    let personal = app
        .post("/account/telegram-connections")
        .acting_as(&admin)
        .json(json!({ "kind": "personal", "label": "Shared Node", "is_default": true }))
        .await;
    personal.assert_created();
    let p_id_str = personal.json()["id"].as_str().unwrap().to_owned();
    let p_id: i64 = p_id_str.parse().unwrap();

    let bot = app
        .post("/account/telegram-connections")
        .acting_as(&admin)
        .json(json!({
            "kind": "bot",
            "label": "Pending Bot",
            "destination_kind": "channel",
            "destination_chat_id": "-100222333444",
        }))
        .await;
    bot.assert_created();
    let b_id = bot.json()["id"].as_str().unwrap().to_owned();

    // Browser auth endpoint validation & guards.
    app.post(format!("/account/telegram-connections/{p_id_str}/auth/bot"))
        .acting_as(&admin)
        .json(json!({ "bot_token": "12345:valid" }))
        .await
        .assert_status(422);
    app.post(format!("/account/telegram-connections/{b_id}/auth/phone"))
        .acting_as(&admin)
        .json(json!({ "phone": "+989121234567" }))
        .await
        .assert_status(422);
    app.post(format!("/account/telegram-connections/{b_id}/auth/qr"))
        .acting_as(&admin)
        .await
        .assert_status(422);
    app.post(format!("/account/telegram-connections/{p_id_str}/auth/qr"))
        .await
        .assert_status(401);
    app.post(format!("/account/telegram-connections/{p_id_str}/auth/qr"))
        .acting_as(&recipient)
        .await
        .assert_not_found();
    #[cfg(feature = "grammers-client")]
    app.post(format!("/account/telegram-connections/{p_id_str}/auth/qr/poll"))
        .acting_as(&admin)
        .json(json!({ "challenge_id": "missing-challenge" }))
        .await
        .assert_status(410);
    app.post(format!("/account/telegram-connections/{p_id_str}/auth/phone"))
        .acting_as(&admin)
        .json(json!({ "phone": "not-e164" }))
        .await
        .assert_status(422);

    #[cfg(not(feature = "grammers-client"))]
    {
        app.post(format!("/account/telegram-connections/{p_id_str}/auth/phone"))
            .acting_as(&admin)
            .json(json!({ "phone": "+989121234567" }))
            .await
            .assert_status(503);
        app.post(format!("/account/telegram-connections/{p_id_str}/auth/qr"))
            .acting_as(&admin)
            .await
            .assert_status(503);
        app.post(format!("/account/telegram-connections/{p_id_str}/auth/qr/poll"))
            .acting_as(&admin)
            .json(json!({ "challenge_id": "missing-challenge" }))
            .await
            .assert_status(503);
        app.post(format!("/account/telegram-connections/{b_id}/auth/bot"))
            .acting_as(&admin)
            .json(json!({ "bot_token": "123456:abcdef" }))
            .await
            .assert_status(503);
    }

    // Pending session cannot issue invites -> 409.
    app.post(format!("/account/telegram-connections/{p_id_str}/invites"))
        .acting_as(&admin)
        .json(json!({ "invited_email": recipient.email }))
        .await
        .assert_status(409);

    // Mark session authorized and enable shared mode.
    db::query!(
        "UPDATE telegram_sessions
         SET state='authorized', telegram_account_id=888001, verified_home_dc=2, encrypted_snapshot='fixture', shared_enabled=TRUE
         WHERE id={p_id}"
    )
    .update()
    .await?;

    // Authorized session rejects new interactive browser auth -> 409.
    app.post(format!("/account/telegram-connections/{p_id_str}/auth/phone"))
        .acting_as(&admin)
        .json(json!({ "phone": "+989121234567" }))
        .await
        .assert_status(409);
    app.post(format!("/account/telegram-connections/{p_id_str}/auth/qr"))
        .acting_as(&admin)
        .await
        .assert_status(409);

    // Issue invite for recipient and verify token is never stored in DB or audit logs.
    let inv_res = app
        .post(format!("/account/telegram-connections/{p_id_str}/invites"))
        .acting_as(&admin)
        .json(json!({ "invited_email": recipient.email, "quota_bytes": "5242880" }))
        .await;
    inv_res.assert_created();
    let invite_token = inv_res.json()["invite_token"].as_str().unwrap().to_owned();
    assert!(invite_token.starts_with("rxtg_"));
    let db_tokens = db::query!("SELECT count(*) FROM telegram_connection_invites WHERE token_hash={invite_token}")
        .scalar::<i64>()
        .await?;
    assert_eq!(db_tokens, Some(0));

    // Wrong account cannot accept recipient's invite -> 403.
    app.post("/account/telegram-connections/invites/accept")
        .acting_as(&wrong_user)
        .json(json!({ "invite_token": invite_token }))
        .await
        .assert_status(403);

    // Matching recipient accepts invite and sees connection under shared_with_me.
    let accept_res = app
        .post("/account/telegram-connections/invites/accept")
        .acting_as(&recipient)
        .json(json!({ "invite_token": invite_token }))
        .await;
    accept_res.assert_ok();
    assert_eq!(accept_res.json()["session_id"], p_id_str);
    assert_eq!(accept_res.json()["grant_kind"], "invite");

    // Single-use invite cannot be replayed -> 409.
    app.post("/account/telegram-connections/invites/accept")
        .acting_as(&recipient)
        .json(json!({ "invite_token": invite_token }))
        .await
        .assert_status(409);

    app.get("/account/telegram-connections")
        .acting_as(&recipient)
        .await
        .assert_ok()
        .assert_json_path("shared_with_me.0.session_id", json!(p_id_str));

    // Admin shared grant for wrong_user.
    let grant_res = app
        .post(format!("/account/telegram-connections/{p_id_str}/grants"))
        .acting_as(&admin)
        .json(json!({ "grantee_email": wrong_user.email, "quota_bytes": "2097152" }))
        .await;
    grant_res.assert_created();
    let grant_id = grant_res.json()["id"].as_str().unwrap().to_owned();
    app.delete(format!("/account/telegram-connections/grants/{grant_id}"))
        .acting_as(&admin)
        .await
        .assert_ok();

    // Disconnect requires current password and non-in-use session.
    app.post(format!("/account/telegram-connections/{p_id_str}/disconnect"))
        .acting_as(&admin)
        .json(json!({ "password": "wrong-password" }))
        .await
        .assert_status(403);

    db::query!(
        "UPDATE telegram_sessions SET owner_token=gen_random_uuid(), fence=fence+1, acquired_at=clock_timestamp() WHERE id={p_id}"
    )
    .update()
    .await?;
    app.post(format!("/account/telegram-connections/{p_id_str}/disconnect"))
        .acting_as(&admin)
        .json(json!({ "password": "password" }))
        .await
        .assert_status(409);

    db::query!("UPDATE telegram_sessions SET owner_token=NULL, acquired_at=NULL WHERE id={p_id}")
        .update()
        .await?;
    app.post(format!("/account/telegram-connections/{p_id_str}/disconnect"))
        .acting_as(&admin)
        .json(json!({ "password": "password" }))
        .await
        .assert_ok();

    let after = app.get("/account/telegram-connections").acting_as(&admin).await;
    after.assert_ok();
    let row = after.json()["connections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == p_id_str)
        .unwrap()
        .clone();
    assert_eq!(row["state"], "invalidated");
    assert_eq!(row["is_default"], false);
    assert_eq!(row["shared_enabled"], false);

    // Active grants revoked automatically on disconnect -> recipient loses access.
    app.get("/account/telegram-connections")
        .acting_as(&recipient)
        .await
        .assert_ok()
        .assert_json_path("shared_with_me", json!([]));

    let audit = db::query!(
        "SELECT count(*) FROM account_security_audit_logs
         WHERE target_user_id={admin_id} AND event_type='telegram_connection_disconnected'"
    )
    .scalar::<i64>()
    .await?;
    assert_eq!(audit, Some(1));

    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn telegram_disconnected_connections_can_be_reconnected_or_deleted(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let stranger = User::factory().create().await?;
    let owner_id = i64::try_from(owner.id)?;

    let created = app
        .post("/account/telegram-connections")
        .acting_as(&owner)
        .json(json!({ "kind": "personal", "label": "Primary Drive" }))
        .await;
    created.assert_created();
    let sid_str = created.json()["id"].as_str().unwrap().to_owned();
    let sid: i64 = sid_str.parse().unwrap();

    // Pending connection cannot be reconnected or deleted before disconnect.
    app.post(format!("/account/telegram-connections/{sid_str}/reconnect"))
        .acting_as(&owner)
        .await
        .assert_status(409);
    app.delete(format!("/account/telegram-connections/{sid_str}"))
        .acting_as(&owner)
        .await
        .assert_status(409);

    // Disconnect the pending connection.
    app.post(format!("/account/telegram-connections/{sid_str}/disconnect"))
        .acting_as(&owner)
        .json(json!({ "password": "password" }))
        .await
        .assert_ok();

    // Cross-user reconnect & delete return 404.
    app.post(format!("/account/telegram-connections/{sid_str}/reconnect"))
        .acting_as(&stranger)
        .await
        .assert_not_found();
    app.delete(format!("/account/telegram-connections/{sid_str}"))
        .acting_as(&stranger)
        .await
        .assert_not_found();

    // Reconnect resets state back to pending while keeping label.
    let reconnected = app
        .post(format!("/account/telegram-connections/{sid_str}/reconnect"))
        .acting_as(&owner)
        .await;
    reconnected.assert_ok();
    assert_eq!(reconnected.json()["state"], "pending");
    assert_eq!(reconnected.json()["label"], "Primary Drive");

    // Re-authorize synthetically, upload a file to bind an upload record, then disconnect again.
    db::query!(
        "UPDATE telegram_sessions
         SET state='authorized', telegram_account_id=555001, verified_home_dc=2, encrypted_snapshot='fixture'
         WHERE id={sid} AND user_id={owner_id}"
    )
    .update()
    .await?;
    app.post("/tus")
        .acting_as(&owner)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", "512")
        .header("roxifile-telegram-session", sid_str.clone())
        .await
        .assert_created();
    app.post(format!("/account/telegram-connections/{sid_str}/disconnect"))
        .acting_as(&owner)
        .json(json!({ "password": "password" }))
        .await
        .assert_ok();

    // Connection with existing upload bindings cannot be deleted (409), but can be reconnected.
    app.delete(format!("/account/telegram-connections/{sid_str}"))
        .acting_as(&owner)
        .await
        .assert_status(409);
    let reconnected_bound = app
        .post(format!("/account/telegram-connections/{sid_str}/reconnect"))
        .acting_as(&owner)
        .await;
    reconnected_bound.assert_ok();
    assert_eq!(reconnected_bound.json()["state"], "pending");
    assert_eq!(reconnected_bound.json()["account_id"], "555001");
    app.post(format!("/account/telegram-connections/{sid_str}/auth/change-account"))
        .acting_as(&owner)
        .json(json!({ "current_account_id": "555001" }))
        .await
        .assert_status(409);

    // A second disconnected connection without upload bindings can be deleted cleanly.
    let second = app
        .post("/account/telegram-connections")
        .acting_as(&owner)
        .json(json!({ "kind": "personal", "label": "Disposable Drive" }))
        .await;
    second.assert_created();
    let second_id = second.json()["id"].as_str().unwrap().to_owned();
    app.post(format!("/account/telegram-connections/{second_id}/disconnect"))
        .acting_as(&owner)
        .json(json!({ "password": "password" }))
        .await
        .assert_ok();
    app.delete(format!("/account/telegram-connections/{second_id}"))
        .acting_as(&owner)
        .await
        .assert_ok();

    let listed = app.get("/account/telegram-connections").acting_as(&owner).await;
    listed.assert_ok();
    let ids: Vec<String> = listed.json()["connections"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|c| c["id"].as_str().map(str::to_owned))
        .collect();
    assert!(ids.contains(&sid_str));
    assert!(!ids.contains(&second_id));

    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn telegram_auto_create_destination_enforces_ownership_kind_state_and_validation(
    app: Application,
) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let stranger = User::factory().create().await?;
    let unverified = User::factory().unverified().create().await?;
    let owner_id = i64::try_from(owner.id)?;

    // Unauthenticated & unverified users fail closed.
    app.post("/account/telegram-connections/1/destinations/create")
        .json(json!({ "destination_kind": "channel", "title": "Archive" }))
        .await
        .assert_status(401);
    app.post("/account/telegram-connections/1/destinations/create")
        .acting_as(&unverified)
        .json(json!({ "destination_kind": "channel", "title": "Archive" }))
        .await
        .assert_status(403);

    let personal = app
        .post("/account/telegram-connections")
        .acting_as(&owner)
        .json(json!({ "kind": "personal", "label": "Personal Storage" }))
        .await;
    personal.assert_created();
    let personal_id = personal.json()["id"].as_str().unwrap().to_owned();
    let personal_id_num: i64 = personal_id.parse().unwrap();

    let bot = app
        .post("/account/telegram-connections")
        .acting_as(&owner)
        .json(json!({
            "kind": "bot",
            "label": "Bot Storage",
            "destination_kind": "channel",
            "destination_chat_id": "-1001234567890",
            "destination_title": "Vault"
        }))
        .await;
    bot.assert_created();
    let bot_id = bot.json()["id"].as_str().unwrap().to_owned();
    let bot_id_num: i64 = bot_id.parse().unwrap();

    // Cross-account returns 404.
    app.post(format!(
        "/account/telegram-connections/{personal_id}/destinations/create"
    ))
    .acting_as(&stranger)
    .json(json!({ "destination_kind": "channel", "title": "Hijack" }))
    .await
    .assert_not_found();

    // Invalid destination kind or blank title -> 422 (checked on stranger so owner stays under 5/min throttle).
    app.post(format!(
        "/account/telegram-connections/{personal_id}/destinations/create"
    ))
    .acting_as(&stranger)
    .json(json!({ "destination_kind": "saved_messages", "title": "Archive" }))
    .await
    .assert_status(422);
    app.post(format!(
        "/account/telegram-connections/{personal_id}/destinations/create"
    ))
    .acting_as(&stranger)
    .json(json!({ "destination_kind": "group", "title": "   " }))
    .await
    .assert_status(422);

    // Pending connection -> 409.
    app.post(format!(
        "/account/telegram-connections/{personal_id}/destinations/create"
    ))
    .acting_as(&owner)
    .json(json!({ "destination_kind": "group", "title": "Roxi Group" }))
    .await
    .assert_status(409);

    // Mark both connections authorized synthetically with distinct Telegram account IDs.
    db::query!(
        "UPDATE telegram_sessions
         SET state='authorized', telegram_account_id=777001, verified_home_dc=2, encrypted_snapshot='fixture'
         WHERE id={personal_id_num} AND user_id={owner_id}"
    )
    .update()
    .await?;
    db::query!(
        "UPDATE telegram_sessions
         SET state='authorized', telegram_account_id=777002, verified_home_dc=2, encrypted_snapshot='fixture'
         WHERE id={bot_id_num} AND user_id={owner_id}"
    )
    .update()
    .await?;

    // Bot connection cannot auto-create channel/group -> 422.
    app.post(format!("/account/telegram-connections/{bot_id}/destinations/create"))
        .acting_as(&owner)
        .json(json!({ "destination_kind": "channel", "title": "Bot Channel" }))
        .await
        .assert_status(422);

    // In-use connection -> 409.
    db::query!(
        "UPDATE telegram_sessions SET owner_token=gen_random_uuid(), fence=fence+1, acquired_at=clock_timestamp() WHERE id={personal_id_num}"
    )
    .update()
    .await?;
    app.post(format!(
        "/account/telegram-connections/{personal_id}/destinations/create"
    ))
    .acting_as(&owner)
    .json(json!({ "destination_kind": "channel", "title": "Busy Channel" }))
    .await
    .assert_status(409);
    db::query!("UPDATE telegram_sessions SET owner_token=NULL, acquired_at=NULL WHERE id={personal_id_num}")
        .update()
        .await?;

    // Without grammers-client, returns 503; with grammers-client and corrupt/no live session, fails safely without 500 panic.
    let res = app
        .post(format!(
            "/account/telegram-connections/{personal_id}/destinations/create"
        ))
        .acting_as(&owner)
        .json(json!({ "destination_kind": "channel", "title": "My Cloud Channel" }))
        .await;
    if cfg!(not(feature = "grammers-client")) {
        res.assert_status(503);
    } else {
        let status = res.status().as_u16();
        assert!(
            status == 409 || status == 502 || status == 503 || status == 504,
            "unexpected status {status}"
        );
    }

    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn stale_session_lock_is_reclaimed_while_active_lock_still_rejects(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let owner_id = i64::try_from(owner.id)?;

    let created = app
        .post("/account/telegram-connections")
        .acting_as(&owner)
        .json(json!({ "kind": "personal", "label": "Stale Lock Node", "is_default": true }))
        .await;
    created.assert_created();
    let sid_str = created.json()["id"].as_str().unwrap().to_owned();
    let sid: i64 = sid_str.parse().unwrap();

    // Mark the pending session with a stale lock (>2 minutes since last heartbeat).
    db::query!(
        "UPDATE telegram_sessions
         SET owner_token=gen_random_uuid(),
             acquired_at=clock_timestamp() - interval '10 minutes',
             last_heartbeat_at=clock_timestamp() - interval '5 minutes',
             fence=fence+1
         WHERE id={sid} AND user_id={owner_id}"
    )
    .update()
    .await?;

    // Disconnecting reclaims the stale lock instead of returning 409.
    let disconnected = app
        .post(format!("/account/telegram-connections/{sid_str}/disconnect"))
        .acting_as(&owner)
        .json(json!({ "password": "password" }))
        .await;
    disconnected.assert_ok();

    let reconnected = app
        .post(format!("/account/telegram-connections/{sid_str}/reconnect"))
        .acting_as(&owner)
        .await;
    reconnected.assert_ok();
    assert_eq!(reconnected.json()["state"], "pending");
    assert_eq!(reconnected.json()["in_use"], false);

    // An actively heartbeated lock (updated within 2 minutes) still blocks conflicting mutations with 409.
    db::query!(
        "UPDATE telegram_sessions
         SET owner_token=gen_random_uuid(),
             acquired_at=clock_timestamp() - interval '10 minutes',
             last_heartbeat_at=clock_timestamp(),
             fence=fence+1
         WHERE id={sid} AND user_id={owner_id}"
    )
    .update()
    .await?;
    app.post(format!("/account/telegram-connections/{sid_str}/disconnect"))
        .acting_as(&owner)
        .json(json!({ "password": "password" }))
        .await
        .assert_status(409);

    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn release_session_lock_clears_active_lock_and_audits(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let other = User::factory().create().await?;
    let owner_id = i64::try_from(owner.id)?;

    let created = app
        .post("/account/telegram-connections")
        .acting_as(&owner)
        .json(json!({ "kind": "personal", "label": "Manual Release Node", "is_default": true }))
        .await;
    created.assert_created();
    let sid_str = created.json()["id"].as_str().unwrap().to_owned();
    let sid: i64 = sid_str.parse().unwrap();

    db::query!(
        "UPDATE telegram_sessions
         SET owner_token=gen_random_uuid(),
             owner_guard_identity=repeat('a', 64),
             acquired_at=clock_timestamp(),
             last_heartbeat_at=clock_timestamp(),
             fence=fence+1
         WHERE id={sid} AND user_id={owner_id}"
    )
    .update()
    .await?;

    let initial_fence: i64 = db::query!("SELECT fence FROM telegram_sessions WHERE id={sid} AND user_id={owner_id}")
        .scalar::<i64>()
        .await?
        .unwrap();

    // Unrelated user cannot release another user's lock -> 404.
    app.post(format!("/account/telegram-connections/{sid_str}/release-lock"))
        .acting_as(&other)
        .await
        .assert_status(404);

    // Owner explicitly releases the active lock -> 200 OK, lock cleared, fence incremented, audited.
    let released = app
        .post(format!("/account/telegram-connections/{sid_str}/release-lock"))
        .acting_as(&owner)
        .await;
    released.assert_ok();
    assert_eq!(released.json()["in_use"], false);

    let row = db::query!(
        "SELECT owner_token IS NOT NULL AS locked, fence
         FROM telegram_sessions WHERE id={sid} AND user_id={owner_id}"
    )
    .select_one()
    .await?
    .unwrap();
    let locked: bool = row.try_get("locked")?;
    let next_fence: i64 = row.try_get("fence")?;
    assert!(!locked);
    assert_eq!(next_fence, initial_fence + 1);

    let audit_count = db::query!(
        "SELECT count(*) FROM account_security_audit_logs
         WHERE target_user_id={owner_id} AND event_type='telegram_session_lock_released'"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0);
    assert_eq!(audit_count, 1);

    Ok(())
}

#[laravel::test]
async fn telegram_multi_drive_crud_default_switching_and_storage_network(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let stranger = User::factory().create().await?;
    let owner_id = i64::try_from(owner.id)?;

    // Create 1 personal account (defaults to Saved Messages initial drive).
    let created = app
        .post("/account/telegram-connections")
        .acting_as(&owner)
        .json(json!({ "kind": "personal", "label": "Main TG Account", "is_default": true }))
        .await;
    created.assert_created();
    let sid_str = created.json()["id"].as_str().unwrap().to_owned();
    let sid: i64 = sid_str.parse().unwrap();

    db::query!(
        "UPDATE telegram_sessions
         SET state='authorized', telegram_account_id=888111, verified_home_dc=2, encrypted_snapshot='fixture'
         WHERE id={sid} AND user_id={owner_id}"
    )
    .update()
    .await?;

    // Add a private channel Drive and a private group Drive on the SAME personal account.
    let ch_drive = app
        .post(format!("/account/telegram-connections/{sid_str}/drives"))
        .acting_as(&owner)
        .json(json!({
            "label": "Movies Vault",
            "destination_kind": "channel",
            "destination_chat_id": "-100222333444",
            "destination_title": "Movies Archive",
            "quota_bytes": "10485760",
            "max_upload_bytes": "5242880",
            "is_default": false,
        }))
        .await;
    ch_drive.assert_created();
    let ch_drive_id = ch_drive.json()["id"].as_str().unwrap().to_owned();
    assert_eq!(ch_drive.json()["destination_kind"], "channel");
    assert_eq!(ch_drive.json()["destination_chat_id"], "-100222333444");
    assert_eq!(ch_drive.json()["is_default"], false);

    // Duplicate destination on the same account is rejected with 409.
    app.post(format!("/account/telegram-connections/{sid_str}/drives"))
        .acting_as(&owner)
        .json(json!({
            "label": "Duplicate",
            "destination_kind": "channel",
            "destination_chat_id": "-100222333444",
        }))
        .await
        .assert_status(409);

    let grp_drive = app
        .post(format!("/account/telegram-connections/{sid_str}/drives"))
        .acting_as(&owner)
        .json(json!({
            "label": "Photos Group",
            "destination_kind": "group",
            "destination_chat_id": "-100555666777",
            "destination_title": "Family Photos",
            "is_default": true,
        }))
        .await;
    grp_drive.assert_created();
    let grp_drive_id = grp_drive.json()["id"].as_str().unwrap().to_owned();
    assert_eq!(grp_drive.json()["is_default"], true);

    // Cross-user mutations/deletes fail closed with 404.
    app.post(format!("/account/telegram-connections/{sid_str}/drives"))
        .acting_as(&stranger)
        .json(json!({ "label": "Hijack", "destination_kind": "saved_messages" }))
        .await
        .assert_not_found();
    app.patch(format!("/account/telegram-drives/{ch_drive_id}"))
        .acting_as(&stranger)
        .json(json!({ "is_default": true }))
        .await
        .assert_not_found();
    app.delete(format!("/account/telegram-drives/{ch_drive_id}"))
        .acting_as(&stranger)
        .await
        .assert_not_found();

    // Switch default to Movies Vault.
    let updated = app
        .patch(format!("/account/telegram-drives/{ch_drive_id}"))
        .acting_as(&owner)
        .json(json!({ "label": "Movies 4K Vault", "is_default": true }))
        .await;
    updated.assert_ok();
    assert_eq!(updated.json()["label"], "Movies 4K Vault");
    assert_eq!(updated.json()["is_default"], true);

    // GET /account/telegram-drives & GET /account/telegram-connections both list all 3 drives.
    let list_res = app.get("/account/telegram-drives").acting_as(&owner).await;
    list_res.assert_ok();
    let drives_arr = list_res.json().as_array().unwrap().clone();
    assert_eq!(drives_arr.len(), 3);
    assert_eq!(
        drives_arr.iter().filter(|d| d["is_default"] == true).count(),
        1,
        "exactly one user drive should be default"
    );

    let conn_payload = app.get("/account/telegram-connections").acting_as(&owner).await;
    conn_payload.assert_ok();
    assert_eq!(conn_payload.json()["drives"].as_array().unwrap().len(), 3);

    // Storage Network surfaces every Telegram Drive individually as telegram:drive:{id}.
    let overview = app.get("/storage-network/overview").acting_as(&owner).await;
    overview.assert_ok();
    let providers = overview.json()["providers"].as_array().unwrap().clone();
    assert!(
        providers
            .iter()
            .any(|p| p["id"] == format!("telegram:drive:{ch_drive_id}") && p["online"] == true),
        "expected channel drive provider in storage-network overview"
    );
    assert!(
        providers
            .iter()
            .any(|p| p["id"] == format!("telegram:drive:{grp_drive_id}")),
        "expected group drive provider in storage-network overview"
    );

    // Delete the group drive.
    app.delete(format!("/account/telegram-drives/{grp_drive_id}"))
        .acting_as(&owner)
        .await
        .assert_ok();
    let after_delete = app.get("/account/telegram-drives").acting_as(&owner).await;
    after_delete.assert_ok();
    assert_eq!(after_delete.json().as_array().unwrap().len(), 2);

    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn tus_upload_with_telegram_drive_binds_drive_destination_and_limits(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let owner_id = i64::try_from(owner.id)?;

    let created = app
        .post("/account/telegram-connections")
        .acting_as(&owner)
        .json(json!({ "kind": "personal", "label": "Primary TG", "is_default": true }))
        .await;
    created.assert_created();
    let sid_str = created.json()["id"].as_str().unwrap().to_owned();
    let sid: i64 = sid_str.parse().unwrap();

    db::query!(
        "UPDATE telegram_sessions
         SET state='authorized', telegram_account_id=888222, verified_home_dc=2, encrypted_snapshot='fixture'
         WHERE id={sid} AND user_id={owner_id}"
    )
    .update()
    .await?;

    // Add a dedicated channel drive with a 2048-byte max upload limit.
    let drive_res = app
        .post(format!("/account/telegram-connections/{sid_str}/drives"))
        .acting_as(&owner)
        .json(json!({
            "label": "Small Docs Channel",
            "destination_kind": "channel",
            "destination_chat_id": "-100999888777",
            "destination_title": "Docs Channel",
            "max_upload_bytes": "2048",
            "is_default": false,
        }))
        .await;
    drive_res.assert_created();
    let drive_id_str = drive_res.json()["id"].as_str().unwrap().to_owned();
    let drive_id: i64 = drive_id_str.parse().unwrap();

    // Transfer status exposes friendly drives list.
    let status = app.get("/transfers/status").acting_as(&owner).await;
    status.assert_ok();
    let drives = status.json()["drives"].as_array().unwrap().clone();
    assert_eq!(drives.len(), 2);
    assert!(
        drives
            .iter()
            .any(|d| d["id"] == drive_id_str && d["label"] == "Small Docs Channel")
    );

    // Oversized upload against that specific drive is rejected (400).
    app.post("/tus")
        .acting_as(&owner)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", "4096")
        .header("roxifile-telegram-session", sid_str.clone())
        .header("roxifile-telegram-drive", drive_id_str.clone())
        .await
        .assert_status(400);

    // Valid upload binds specifically to that drive's chat ID and records drive_id.
    app.post("/tus")
        .acting_as(&owner)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", "1024")
        .header("roxifile-telegram-session", sid_str.clone())
        .header("roxifile-telegram-drive", drive_id_str.clone())
        .await
        .assert_created();

    let binding = db::query!(
        "SELECT destination, destination_chat_id, drive_id
         FROM telegram_upload_bindings
         WHERE user_id={owner_id} AND session_id={sid}
         ORDER BY transfer_id DESC LIMIT 1"
    )
    .select_one()
    .await?
    .unwrap();
    assert_eq!(binding.try_get::<String>("destination")?, "channel");
    assert_eq!(
        binding.try_get::<Option<i64>>("destination_chat_id")?,
        Some(-100999888777)
    );
    assert_eq!(binding.try_get::<Option<i64>>("drive_id")?, Some(drive_id));

    Ok(())
}

#[laravel::test]
async fn card_routes_hide_inactive_stale_and_other_owners_proxies(app: Application) -> laravel::Result<()> {
    use app::domains::{
        networking::{proxy::ProxyRoute, proxy_registry},
        telegram::registry::{self, ConnectionKind},
    };
    const PATH: &str = "/account/telegram-connections/routes";
    app.get(PATH).await.assert_status(401);
    let user = User::factory().create().await?;
    let stranger = User::factory().create().await?;
    let owner = i64::try_from(user.id)?;
    let id = registry::create(owner, ConnectionKind::Personal).await?;
    let route = ProxyRoute::parse("socks5://user:secret@127.0.0.1:2080")?;
    let primary = proxy_registry::create(owner, "First", &route).await?;
    let fallback = proxy_registry::create(owner, "Backup", &route).await?;
    let foreign = proxy_registry::create(i64::try_from(stranger.id)?, "Foreign", &route).await?;
    proxy_registry::assign_many(owner, id, &[primary, fallback], 3).await?;
    let res = app.get(PATH).acting_as(&user).await;
    res.assert_ok().assert_header("cache-control", "private, no-store");
    assert_eq!(
        res.json(),
        json!({"data":[{"id":id.to_string(),"in_use":false,"mode":"idle","active_proxies":[]}]})
    );
    let lease = registry::acquire(owner, id).await?;
    assert_eq!(app.get(PATH).acting_as(&user).await.json()["data"][0]["mode"], "idle");
    db::query!("UPDATE telegram_sessions SET route_mode='proxy', active_proxy_ids=ARRAY[{fallback}::bigint,{foreign}::bigint] WHERE id={id}").update().await?;
    let res = app.get(PATH).acting_as(&user).await;
    assert_eq!(
        res.json(),
        json!({"data":[{"id":id.to_string(),"in_use":true,"mode":"proxy",
        "active_proxies":[{"id":fallback.to_string(),"name":"Backup"}]}]})
    );
    assert_eq!(app.get(PATH).acting_as(&stranger).await.json(), json!({"data":[]}));
    db::query!("UPDATE telegram_sessions SET last_heartbeat_at=clock_timestamp()-interval '31 seconds' WHERE id={id}")
        .update()
        .await?;
    let res = app.get(PATH).acting_as(&user).await;
    assert_eq!(res.json()["data"][0]["mode"], "unknown");
    assert_eq!(res.json()["data"][0]["active_proxies"], json!([]));
    registry::release(&lease).await?;
    assert_eq!(app.get(PATH).acting_as(&user).await.json()["data"][0]["mode"], "idle");
    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn authorized_session_needing_reauth_can_be_reconnected_while_healthy_cannot(
    app: Application,
) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let owner_id = i64::try_from(owner.id)?;

    let created = app
        .post("/account/telegram-connections")
        .acting_as(&owner)
        .json(json!({ "kind": "personal", "label": "Music Drive" }))
        .await;
    created.assert_created();
    let sid_str = created.json()["id"].as_str().unwrap().to_owned();
    let sid: i64 = sid_str.parse().unwrap();

    // Mark session as authorized and healthy; reconnect must reject with 409.
    db::query!(
        "UPDATE telegram_sessions
         SET state='authorized', telegram_account_id=666001, verified_home_dc=2, encrypted_snapshot='fixture'
         WHERE id={sid} AND user_id={owner_id}"
    )
    .update()
    .await?;
    app.post(format!("/account/telegram-connections/{sid_str}/reconnect"))
        .acting_as(&owner)
        .await
        .assert_status(409);

    // Flag authentication_required_at; reconnect must succeed and clear the flag.
    db::query!(
        "UPDATE telegram_sessions
         SET authentication_required_at=clock_timestamp()
         WHERE id={sid} AND user_id={owner_id}"
    )
    .update()
    .await?;
    let reconnected = app
        .post(format!("/account/telegram-connections/{sid_str}/reconnect"))
        .acting_as(&owner)
        .await;
    reconnected.assert_ok();
    assert_eq!(reconnected.json()["state"], "pending");
    assert_eq!(reconnected.json()["authentication_required"], false);

    // Pending session again rejects reconnect with 409.
    app.post(format!("/account/telegram-connections/{sid_str}/reconnect"))
        .acting_as(&owner)
        .await
        .assert_status(409);

    // Mark session as authorized with invalid_session_at and a stale owner lease; GET reports invalid_session and reconnect succeeds.
    db::query!(
        "UPDATE telegram_sessions
         SET state='authorized', telegram_account_id=666001, verified_home_dc=2, encrypted_snapshot='fixture',
             owner_token=gen_random_uuid(), acquired_at=clock_timestamp() - interval '3 minutes',
             last_heartbeat_at=clock_timestamp() - interval '3 minutes', owner_guard_identity=NULL,
             fence=GREATEST(fence, 1),
             invalid_session_at=clock_timestamp(), authentication_required_at=NULL
         WHERE id={sid} AND user_id={owner_id}"
    )
    .update()
    .await?;
    let listing = app.get("/account/telegram-connections").acting_as(&owner).await;
    listing.assert_ok();
    let listed = listing.json()["connections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == sid_str)
        .cloned()
        .unwrap();
    assert_eq!(listed["state"], "invalid_session");

    let reconnected_invalid = app
        .post(format!("/account/telegram-connections/{sid_str}/reconnect"))
        .acting_as(&owner)
        .await;
    reconnected_invalid.assert_ok();
    assert_eq!(reconnected_invalid.json()["state"], "pending");
    assert_eq!(reconnected_invalid.json()["authentication_required"], false);
    Ok(())
}

#[laravel::test]
async fn pinned_connection_without_verified_phone_stops_before_requesting_a_code(
    app: Application,
) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let created = app
        .post("/account/telegram-connections")
        .acting_as(&owner)
        .json(json!({ "kind": "personal", "label": "Existing connection" }))
        .await;
    created.assert_created();
    let sid: i64 = created.json()["id"].as_str().unwrap().parse()?;
    db::query!("UPDATE telegram_sessions SET telegram_account_id=600001 WHERE id={sid}")
        .update()
        .await?;
    app.post(format!("/account/telegram-connections/{sid}/auth/phone"))
        .acting_as(&owner)
        .json(json!({ "phone": "+12025550199" }))
        .await
        .assert_status(409);
    let path = format!("/account/telegram-connections/{sid}/auth/phone");
    app.post(&path)
        .acting_as(&owner)
        .json(json!({ "phone": "+12025550199", "confirmed_account_id": "600002" }))
        .await
        .assert_status(409);
    #[cfg(not(feature = "grammers-client"))]
    app.post(&path)
        .acting_as(&owner)
        .json(json!({ "phone": "+12025550199", "confirmed_account_id": "600001" }))
        .await
        .assert_status(503);
    Ok(())
}

#[laravel::test]
async fn changing_accounts_is_owner_scoped_and_cannot_retarget_a_channel(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let other = User::factory().create().await?;
    let created = app
        .post("/account/telegram-connections")
        .acting_as(&owner)
        .json(json!({
            "label": "Existing channel",
            "kind": "personal",
            "destination_kind": "channel",
            "destination_chat_id": "-1001234567890"
        }))
        .await;
    created.assert_created();
    let sid: i64 = created.json()["id"].as_str().unwrap().parse()?;
    db::query!("UPDATE telegram_sessions SET telegram_account_id=600002 WHERE id={sid}")
        .update()
        .await?;
    let path = format!("/account/telegram-connections/{sid}/auth/change-account");
    let params = json!({"current_account_id":"600002"});
    app.post(&path).json(params.clone()).await.assert_status(401);
    app.post(&path)
        .acting_as(&other)
        .json(params.clone())
        .await
        .assert_not_found();
    app.post(&path)
        .acting_as(&owner)
        .json(json!({}))
        .await
        .assert_status(422);
    app.post(&path)
        .acting_as(&owner)
        .json(params)
        .await
        .assert_status(409)
        .assert_header("x-roxi-telegram-login", "separate-connection");
    app.post(&path)
        .acting_as(&owner)
        .json(json!({ "current_account_id": "600002", "phone": "+12025550197" }))
        .await
        .assert_status(409)
        .assert_header("x-roxi-telegram-login", "separate-connection");
    let list = app.get("/account/telegram-connections").acting_as(&owner).await;
    list.assert_ok();
    assert_eq!(list.json()["connections"][0]["account_id"], "600002");
    assert_eq!(list.json()["connections"][0]["has_verified_phone"], false);
    assert!(list.json()["connections"][0].get("verified_phone_tag").is_none());
    Ok(())
}
