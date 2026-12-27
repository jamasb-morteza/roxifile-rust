use app::domains::{
    networking::{proxy::ProxyRoute, proxy_registry},
    telegram::{
        actions::{managed_groups, managed_inbox, managed_ops, pairings},
        dto::{managed_groups::GroupProof, managed_inbox::IncomingInboxMessage},
    },
    transfers::{
        FileSize, Sha256Digest,
        durable::{self, UploadId},
    },
};
use app::models::User;
use app::notifications::ManagedOpsAlertNotification;
use laravel::{db, notification, testing::prelude::*};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

fn test_hmac_sha256_hex(secret: &str, message: &str) -> String {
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

async fn setup_service(
    app: &Application,
    admin: &User,
    service_tg_id: i64,
    quota_mib: i64,
    max_users: i64,
) -> laravel::Result<(i64, i64)> {
    let admin_id = i64::try_from(admin.id)?;
    db::query!("INSERT INTO account_administrators (user_id) VALUES ({admin_id}) ON CONFLICT DO NOTHING")
        .insert()
        .await?;

    let created = app
        .post("/account/telegram-connections")
        .acting_as(admin)
        .json(json!({ "kind": "personal", "label": "Ops Service" }))
        .await;
    created.assert_created();
    let session_id: i64 = created.json()["id"].as_str().unwrap().parse()?;

    db::query!(
        "UPDATE telegram_sessions
         SET state='authorized', telegram_account_id={service_tg_id}, verified_home_dc=2,
             encrypted_snapshot='synthetic-fixture', shared_enabled=FALSE
         WHERE id={session_id}"
    )
    .update()
    .await?;

    let proxy = proxy_registry::create(
        admin_id,
        "Ops test proxy",
        &ProxyRoute::parse("socks5://127.0.0.1:2083")?,
    )
    .await?;
    proxy_registry::assign(admin_id, session_id, Some(proxy)).await?;

    let registered = app
        .put(format!("/admin/managed-telegram-accounts/{session_id}"))
        .acting_as(admin)
        .await;
    registered.assert_created();
    let managed_id: i64 = registered.json()["id"].as_str().unwrap().parse()?;

    app.patch(format!("/admin/managed-telegram-accounts/{managed_id}"))
        .acting_as(admin)
        .json(json!({
            "label": "RoxiFile Ops Service",
            "username": "roxi_ops_svc",
            "quota_mib": quota_mib,
            "max_file_mib": quota_mib.min(10),
            "max_users": max_users,
            "state": "pairing",
            "allow_channel_drives": true,
            "allow_group_drives": true,
            "allow_inbox": true
        }))
        .await
        .assert_ok();
    db::query!("UPDATE managed_telegram_accounts SET username_verified_at=clock_timestamp() WHERE id={managed_id}")
        .update()
        .await?;

    Ok((managed_id, session_id))
}

async fn pair_user(
    app: &Application,
    user: &User,
    service_session_id: i64,
    service_tg_id: i64,
    peer_id: i64,
) -> laravel::Result<(i64, i64)> {
    let start = app.post("/account/telegram-pairings").acting_as(user).await;
    start.assert_created();
    let pairing_id: i64 = start.json()["id"].as_str().unwrap().parse()?;
    let code = start.json()["code"].as_str().unwrap().to_owned();
    assert!(pairings::observe(service_session_id, service_tg_id, peer_id, &code).await?);
    let confirmed = app
        .post(format!("/account/telegram-pairings/{pairing_id}/confirm"))
        .acting_as(user)
        .json(json!({ "peer_id": peer_id.to_string() }))
        .await;
    confirmed.assert_ok();
    let drive_id: i64 = confirmed.json()["drive_id"].as_str().unwrap().parse()?;
    Ok((pairing_id, drive_id))
}

fn rand_uuid() -> String {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).unwrap();
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7], b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]
    )
}

#[laravel::test]
async fn managed_outbox_hooks_deduplicate_sanitize_fan_out_signed_webhooks_and_retry_independently(
    app: Application,
) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let alice = User::factory().create().await?;
    let alice_id = i64::try_from(alice.id)?;
    let service_tg_id = 980_000_001_i64;
    let (managed_id, service_session_id) = setup_service(&app, &admin, service_tg_id, 64, 10).await?;

    // Subscribe Alice to all 5 managed webhook events.
    let token_res = app
        .post("/account/api-tokens")
        .acting_as(&alice)
        .json(json!({ "name": "Managed Hooks Token", "scopes": ["webhooks:write"] }))
        .await;
    token_res.assert_created();
    let bearer = format!("Bearer {}", token_res.json()["plain_text_token"].as_str().unwrap());

    let hook_res = app
        .post("/api/v1/webhooks")
        .header("authorization", &bearer)
        .json(json!({
            "name": "Managed Ops Hook",
            "target_url": "https://hooks.example.com/managed",
            "events": [
                "managed.pairing.observed",
                "managed.drive.activated",
                "managed.access.revoked",
                "managed.inbox.imported",
                "managed.transfer.verified"
            ],
            "max_retries": 3
        }))
        .await;
    hook_res.assert_created();
    let signing_secret = hook_res.json()["signing_secret"].as_str().unwrap().to_owned();
    let sub_id: i64 = hook_res.json()["subscription"]["id"].as_str().unwrap().parse()?;

    // 1. PairingObserved + 2. DriveActivated.
    let alice_peer = 880_000_011_i64;
    let (pairing_id, drive_id) = pair_user(&app, &alice, service_session_id, service_tg_id, alice_peer).await?;

    // 3. InboxImported.
    app.patch(format!("/account/telegram-inbox/drives/{drive_id}"))
        .acting_as(&alice)
        .json(json!({ "inbox_enabled": true }))
        .await
        .assert_ok();
    let inbox_msg = IncomingInboxMessage {
        peer_kind: "direct_user".to_owned(),
        peer_id: alice_peer,
        message_id: 401,
        document_id: Some(910_001),
        dc_id: 2,
        filename: "private-report-title.pdf".to_owned(),
        mime_type: "application/pdf".to_owned(),
        size_bytes: 2048,
        media_kind: "document".to_owned(),
        caption: "do-not-leak-caption".to_owned(),
        message_date_unix: Some(1_765_110_000),
        outgoing: false,
        sender_is_bot: false,
        audio_title: None,
        audio_artist: None,
        audio_duration_seconds: 0,
    };
    let queued = managed_inbox::persist_cursor_and_receipts(managed_id, service_session_id, None, &[inbox_msg]).await?;
    assert_eq!(queued.inserted_receipts, 1);
    let drain = managed_inbox::drain_drive(drive_id, 1, 10).await?;
    assert_eq!(drain.imported, 1);

    // 4. TransferVerified via durable finalization commit_verification_with_content.
    let spool_key = rand_uuid();
    let dest_key = format!("telegram:direct_user:{service_tg_id}/{alice_peer}");
    let digest = Sha256Digest::from_bytes([0x5a; 32]);
    let digest_vec = digest.as_bytes().to_vec();
    let tid = db::query!(
        "INSERT INTO upload_transfers (
            user_id, total_bytes, ingress_bytes, confirmed_bytes, part_size, part_count,
            window_width, generation, fence, state, file_identifier, publication_key,
            destination_key, telegram_message_id, source_digest, tus_metadata,
            spool_state, spool_key
         ) VALUES (
            {alice_id}, 1024, 1024, 1024, 524288, 1,
            1, 1, 0, 'verifying', 'tg:1:2:505:1', 'pub:managed:ops:1',
            {dest_key}, 505, {digest_vec}, '',
            'retained', {spool_key}::uuid
         ) RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    db::query!(
        "INSERT INTO managed_telegram_uploads (
            transfer_id, user_id, drive_id, generation, managed_account_id,
            session_id, telegram_account_id, peer_id, dc_id,
            destination_kind, effective_target_id
         ) VALUES (
            {tid}, {alice_id}, {drive_id}, 1, {managed_id},
            {service_session_id}, {service_tg_id}, {alice_peer}, 2,
            'direct_user', {alice_peer}
         )"
    )
    .insert()
    .await?;
    let lease = durable::acquire_finalization(alice_id, UploadId::from_db(tid)?, "ops-test", 60).await?;
    durable::observe_publication(&lease, "pub:managed:ops:1", &dest_key, "tg:1:2:505:1").await?;
    durable::commit_verification(
        &lease,
        durable::DestinationEvidence {
            publication_key: "pub:managed:ops:1",
            destination: &dest_key,
            file_identifier: "tg:1:2:505:1",
            size: FileSize::new(1024)?,
            digest,
        },
    )
    .await?;

    // 5. AccessRevoked via pairing cancel.
    app.delete(format!("/account/telegram-pairings/{pairing_id}"))
        .acting_as(&alice)
        .await
        .assert_status(204);

    // Duplicate outbox insert with the same event_key is ignored.
    managed_ops::record_outbox_event(
        &format!("pairing_observed:{pairing_id}"),
        app::domains::telegram::dto::managed_ops::ManagedHookKind::PairingObserved,
        alice_id,
        Some(managed_id),
        None,
        pairing_id,
        json!({ "peer_id": alice_peer, "session_id": service_session_id }),
    )
    .await?;

    let outbox_rows = db::query!(
        "SELECT event_type, payload_json FROM managed_telegram_outbox_events WHERE user_id={alice_id} ORDER BY id"
    )
    .select()
    .await?;
    assert_eq!(outbox_rows.len(), 5);
    for row in &outbox_rows {
        let payload_json: String = row.try_get("payload_json")?;
        for forbidden in [
            "session_id",
            "peer_id",
            "destination_chat_id",
            "managed_account_id",
            "private-report-title",
            "do-not-leak-caption",
            &alice_peer.to_string(),
            &service_tg_id.to_string(),
        ] {
            assert!(
                !payload_json.contains(forbidden),
                "outbox payload leaked {forbidden}: {payload_json}"
            );
        }
    }

    // Dispatch all 5 outbox rows and verify signed webhook deliveries + audit logs.
    let report = managed_ops::process_due_outbox(50).await?;
    assert_eq!(report.claimed, 5);
    assert_eq!(report.processed, 5);
    assert_eq!(report.failed, 0);

    let deliveries = db::query!(
        "SELECT event_type, payload_raw, signature, timestamp_unix
         FROM webhook_deliveries WHERE subscription_id={sub_id} ORDER BY id"
    )
    .select()
    .await?;
    assert_eq!(deliveries.len(), 5);
    for row in &deliveries {
        let payload_raw: String = row.try_get("payload_raw")?;
        let signature: String = row.try_get("signature")?;
        let ts: i64 = row.try_get("timestamp_unix")?;
        assert_eq!(
            signature,
            test_hmac_sha256_hex(&signing_secret, &format!("{ts}.{payload_raw}"))
        );
        assert!(!payload_raw.contains(&alice_peer.to_string()));
        assert!(!payload_raw.contains("private-report-title"));
    }

    // Simulate partial listener failure (webhooks_done=FALSE while audit/cache/broadcast already done).
    db::query!(
        "UPDATE managed_telegram_outbox_events
         SET state='pending', available_at=clock_timestamp(),
             audit_done=TRUE, cache_done=TRUE, broadcast_done=TRUE, webhooks_done=FALSE
         WHERE user_id={alice_id} AND event_type='pairing_observed'"
    )
    .update()
    .await?;
    let audit_before = db::query!(
        "SELECT COUNT(*)::bigint FROM account_security_audit_logs
         WHERE target_user_id={alice_id} AND event_type LIKE 'managed.%'"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0);
    assert_eq!(audit_before, 5);

    let retry_report = managed_ops::process_due_outbox(50).await?;
    assert_eq!(retry_report.claimed, 1);
    assert_eq!(retry_report.processed, 1);

    let audit_after = db::query!(
        "SELECT COUNT(*)::bigint FROM account_security_audit_logs
         WHERE target_user_id={alice_id} AND event_type LIKE 'managed.%'"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0);
    assert_eq!(audit_after, 5, "already-completed audit listener must not duplicate");
    let webhook_count_after =
        db::query!("SELECT COUNT(*)::bigint FROM webhook_deliveries WHERE subscription_id={sub_id}")
            .scalar::<i64>()
            .await?
            .unwrap_or(0);
    assert_eq!(webhook_count_after, 5, "webhook delivery must deduplicate on event_id");

    Ok(())
}

#[laravel::test]
async fn managed_reconciliation_revokes_stale_workspace_grants_raises_capacity_alerts_and_auto_resolves(
    app: Application,
) -> laravel::Result<()> {
    let mail = notification::fake();
    let admin = User::factory().create().await?;
    let owner = User::factory().create().await?;
    let member = User::factory().create().await?;
    let member_id = i64::try_from(member.id)?;
    let service_tg_id = 980_000_002_i64;
    let (managed_id, service_session_id) = setup_service(&app, &admin, service_tg_id, 64, 1).await?;

    // Non-admins receive 403 on ops/reconcile endpoints.
    app.get("/admin/managed-telegram-accounts/ops")
        .acting_as(&owner)
        .await
        .assert_status(403);
    app.post("/admin/managed-telegram-accounts/reconcile")
        .acting_as(&owner)
        .await
        .assert_status(403);

    // Pair owner (1/1 max_users -> triggers capacity_crit alert!).
    let owner_peer = 880_000_022_i64;
    let (_pairing_id, _quick_drive_id) = pair_user(&app, &owner, service_session_id, service_tg_id, owner_peer).await?;

    // Create a workspace with member, create a Group Drive bound to it, then grant member.
    let ws = app
        .post("/workspaces")
        .acting_as(&owner)
        .json(json!({ "name": "Ops Workspace", "encrypted": false }))
        .await;
    ws.assert_created();
    let ws_id: i64 = ws.json()["id"].as_str().unwrap().parse()?;
    db::query!(
        "INSERT INTO sharing_workspace_members (workspace_id, user_id, role) VALUES ({ws_id}, {member_id}, 'editor')"
    )
    .insert()
    .await?;

    let started = app
        .post("/account/telegram-group-drives/challenges")
        .acting_as(&owner)
        .json(json!({
            "label": "Workspace Ops Group",
            "deletion_policy": "retain_telegram",
            "workspace_id": ws_id.to_string()
        }))
        .await;
    started.assert_created();
    let cid: i64 = started.json()["id"].as_str().unwrap().parse()?;
    let code = started.json()["code"].as_str().unwrap().to_owned();
    let group_chat_id = -1_009_880_000_001_i64;
    assert!(
        managed_groups::observe(
            service_session_id,
            service_tg_id,
            group_chat_id,
            "Workspace Ops Group",
            owner_peer,
            &code,
            GroupProof::complete(),
        )
        .await?
    );
    let grp_res = app
        .post(format!("/account/telegram-group-drives/challenges/{cid}/confirm"))
        .acting_as(&owner)
        .json(json!({ "group_chat_id": group_chat_id.to_string() }))
        .await;
    grp_res.assert_ok();
    let group_drive_id: i64 = grp_res.json()["id"].as_str().unwrap().parse()?;

    app.post(format!("/account/telegram-group-drives/{group_drive_id}/grants"))
        .acting_as(&owner)
        .json(json!({ "email": member.email, "scope": "workspace", "workspace_id": ws_id.to_string(), "role": "uploader" }))
        .await
        .assert_created();

    // Remove workspace membership directly to create a stale workspace grant.
    db::query!("DELETE FROM sharing_workspace_members WHERE workspace_id={ws_id} AND user_id={member_id}")
        .delete()
        .await?;

    // Mark the Group Drive permission_lost and backdate a pending pairing challenge to expired.
    assert!(managed_groups::record_permission_loss(group_drive_id, service_session_id, "missing_admin_rights").await?);
    let stranger = User::factory().create().await?;
    let stranger_id = i64::try_from(stranger.id)?;
    let stale_code = "deadbeef".repeat(8);
    db::query!(
        "INSERT INTO managed_telegram_pairings (managed_account_id, service_session_id, user_id, code_digest, state, expires_at)
         VALUES ({managed_id}, {service_session_id}, {stranger_id}, {stale_code}, 'issued', clock_timestamp() - interval '1 hour')"
    )
    .insert()
    .await?;

    // Run reconciliation via admin endpoint.
    let run1 = app
        .post("/admin/managed-telegram-accounts/reconcile")
        .acting_as(&admin)
        .await;
    run1.assert_ok();
    assert_eq!(run1.json()["stale_workspace_grants_revoked"], 1);
    assert_eq!(run1.json()["expired_challenges_swept"], 1);
    assert_eq!(run1.json()["permission_lost_drives"], 1);
    assert_eq!(run1.json()["alerts_raised"], 2);

    // Parent drive generation incremented & AccessRevoked outbox event recorded.
    let grant_state = db::query!(
        "SELECT state FROM managed_telegram_group_grants WHERE drive_id={group_drive_id} AND grantee_user_id={member_id}"
    )
    .scalar::<String>()
    .await?;
    assert_eq!(grant_state.as_deref(), Some("revoked"));
    let outbox_revoked = db::query!(
        "SELECT COUNT(*)::bigint FROM managed_telegram_outbox_events
         WHERE user_id={member_id} AND event_type='access_revoked'"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0);
    assert_eq!(outbox_revoked, 1);

    mail.assert_sent_times::<ManagedOpsAlertNotification>(2);

    // Re-running while alerts remain open does NOT re-notify.
    let run2 = app
        .post("/admin/managed-telegram-accounts/reconcile")
        .acting_as(&admin)
        .await;
    run2.assert_ok();
    assert_eq!(run2.json()["alerts_raised"], 0);
    mail.assert_sent_times::<ManagedOpsAlertNotification>(2);

    // Admin overview lists alerts and acknowledges one cleanly.
    let overview = app.get("/admin/managed-telegram-accounts/ops").acting_as(&admin).await;
    overview.assert_ok();
    let alerts: Vec<Value> = serde_json::from_value(overview.json()["alerts"].clone())?;
    let perm_alert = alerts
        .iter()
        .find(|a| a["category"] == "permissions")
        .expect("permission_lost alert present");
    let perm_alert_id = perm_alert["id"].as_str().unwrap();
    app.post(format!(
        "/admin/managed-telegram-accounts/alerts/{perm_alert_id}/acknowledge"
    ))
    .acting_as(&owner)
    .await
    .assert_status(403);
    let acked = app
        .post(format!(
            "/admin/managed-telegram-accounts/alerts/{perm_alert_id}/acknowledge"
        ))
        .acting_as(&admin)
        .await;
    acked.assert_ok();
    assert_eq!(acked.json()["state"], "acknowledged");

    // Clearing conditions auto-resolves both alerts on next reconciliation.
    assert!(
        managed_groups::record_rights_restored(
            group_drive_id,
            service_session_id,
            "Workspace Ops Group",
            GroupProof::complete(),
        )
        .await?
    );
    app.patch(format!("/admin/managed-telegram-accounts/{managed_id}"))
        .acting_as(&admin)
        .json(json!({
            "label": "RoxiFile Ops Service",
            "username": "roxi_ops_svc",
            "quota_mib": 64,
            "max_file_mib": 10,
            "max_users": 10,
            "state": "pairing",
            "allow_channel_drives": true,
            "allow_group_drives": true,
            "allow_inbox": true
        }))
        .await
        .assert_ok();
    db::query!("UPDATE managed_telegram_accounts SET username_verified_at=clock_timestamp() WHERE id={managed_id}")
        .update()
        .await?;

    managed_ops::reconcile_all(Some(i64::try_from(admin.id)?)).await?;
    let unresolved = db::query!(
        "SELECT COUNT(*)::bigint FROM managed_telegram_operational_alerts
         WHERE managed_account_id={managed_id} AND state IN ('open','acknowledged')"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0);
    assert_eq!(unresolved, 0);

    Ok(())
}

#[laravel::test]
async fn beneficiary_backup_export_is_owner_scoped_verified_and_redacts_internal_ids(
    app: Application,
) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let alice = User::factory().create().await?;
    let bob = User::factory().create().await?;
    let alice_id = i64::try_from(alice.id)?;
    let service_tg_id = 980_000_003_i64;
    let (_managed_id, service_session_id) = setup_service(&app, &admin, service_tg_id, 64, 10).await?;

    let alice_peer = 880_000_031_i64;
    let bob_peer = 880_000_032_i64;
    let (_ap, alice_drive_id) = pair_user(&app, &alice, service_session_id, service_tg_id, alice_peer).await?;
    let (_bp, bob_drive_id) = pair_user(&app, &bob, service_session_id, service_tg_id, bob_peer).await?;

    // Enable Inbox on Alice's drive and import a verified file.
    app.patch(format!("/account/telegram-inbox/drives/{alice_drive_id}"))
        .acting_as(&alice)
        .json(json!({ "inbox_enabled": true }))
        .await
        .assert_ok();
    let managed_id = _managed_id;
    let msg = IncomingInboxMessage {
        peer_kind: "direct_user".to_owned(),
        peer_id: alice_peer,
        message_id: 777,
        document_id: Some(920_001),
        dc_id: 2,
        filename: "backup-target.bin".to_owned(),
        mime_type: "application/octet-stream".to_owned(),
        size_bytes: 4096,
        media_kind: "document".to_owned(),
        caption: String::new(),
        message_date_unix: Some(1_765_120_000),
        outgoing: false,
        sender_is_bot: false,
        audio_title: None,
        audio_artist: None,
        audio_duration_seconds: 0,
    };
    assert_eq!(
        managed_inbox::persist_cursor_and_receipts(managed_id, service_session_id, None, &[msg])
            .await?
            .inserted_receipts,
        1
    );
    assert_eq!(managed_inbox::drain_drive(alice_drive_id, 1, 10).await?.imported, 1);

    // Give Alice a Private Vault envelope on her drive so has_private_vault is true.
    db::query!(
        "INSERT INTO managed_protection_vault_envelopes (user_id, drive_id, envelope_json)
         VALUES ({alice_id}, {alice_drive_id}, '{{}}')"
    )
    .insert()
    .await?;

    let alice_export = app
        .get("/account/telegram-managed-export?download=1")
        .acting_as(&alice)
        .await;
    alice_export.assert_ok();
    alice_export.assert_header(
        "Content-Disposition",
        "attachment; filename=\"roxifile-managed-export.json\"",
    );
    let raw = alice_export.text();
    for forbidden in [
        "service_session_id",
        "managed_account_id",
        "peer_id",
        "destination_chat_id",
        &alice_peer.to_string(),
        &service_tg_id.to_string(),
        "backup-target.bin-secret",
    ] {
        assert!(!raw.contains(forbidden), "export leaked {forbidden}: {raw}");
    }
    let body = alice_export.json();
    assert_eq!(body["format"], "roxifile-managed-export-v1");
    assert_eq!(body["summary"]["drive_count"], 1);
    assert_eq!(body["summary"]["file_count"], 1);
    assert_eq!(body["summary"]["total_bytes"], "4096");
    assert_eq!(body["summary"]["vault_count"], 1);
    assert_eq!(body["drives"][0]["drive_id"], alice_drive_id.to_string());
    assert_eq!(body["drives"][0]["has_private_vault"], true);
    let file = &body["files"][0];
    assert_eq!(file["name"], "backup-target.bin");
    assert_eq!(file["size_bytes"], "4096");
    assert_eq!(file["origin"], "inbox_reference");
    assert!(file["sha256_hex"].as_str().is_some_and(|h| h.len() == 64));
    assert!(
        file["download_path"]
            .as_str()
            .is_some_and(|p| p.starts_with("/files/") && p.ends_with("/download"))
    );

    // Bob sees only his own empty drive and none of Alice's data.
    let bob_export = app.get("/account/telegram-managed-export").acting_as(&bob).await;
    bob_export.assert_ok();
    assert_eq!(bob_export.json()["summary"]["drive_count"], 1);
    assert_eq!(bob_export.json()["summary"]["file_count"], 0);
    assert_eq!(bob_export.json()["drives"][0]["drive_id"], bob_drive_id.to_string());
    assert!(!bob_export.text().contains("backup-target.bin"));

    Ok(())
}
