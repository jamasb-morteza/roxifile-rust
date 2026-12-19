use app::domains::{
    networking::{proxy::ProxyRoute, proxy_registry},
    telegram::{
        actions::{
            managed_channels::{self, ChannelProof},
            managed_inbox, pairings,
        },
        dto::managed_inbox::{IncomingInboxMessage, UpdateCursor},
    },
};
use app::models::User;
use laravel::{db, testing::prelude::*};
use serde_json::json;

async fn setup_service(
    app: &Application,
    admin: &User,
    telegram_account_id: i64,
    allow_channel_drives: bool,
    allow_inbox: bool,
) -> laravel::Result<(i64, i64)> {
    let admin_id = i64::try_from(admin.id)?;
    db::query!("INSERT INTO account_administrators (user_id) VALUES ({admin_id}) ON CONFLICT DO NOTHING")
        .insert()
        .await?;

    let created = app
        .post("/account/telegram-connections")
        .acting_as(admin)
        .json(json!({ "kind": "personal", "label": "Inbox Service" }))
        .await;
    created.assert_created();
    let session_id: i64 = created.json()["id"].as_str().unwrap().parse()?;

    db::query!(
        "UPDATE telegram_sessions
         SET state='authorized', telegram_account_id={telegram_account_id}, verified_home_dc=2,
             encrypted_snapshot='synthetic-fixture', shared_enabled=FALSE
         WHERE id={session_id}"
    )
    .update()
    .await?;

    let proxy = proxy_registry::create(
        admin_id,
        "Inbox test proxy",
        &ProxyRoute::parse("socks5://127.0.0.1:2080")?,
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
            "label": "RoxiFile Inbox",
            "username": "roxi_inbox_svc",
            "quota_mib": 1024,
            "max_file_mib": 10,
            "max_users": 25,
            "state": "pairing",
            "allow_channel_drives": allow_channel_drives,
            "allow_inbox": allow_inbox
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

fn doc_msg(peer_kind: &str, peer_id: i64, message_id: i32, doc_id: i64, name: &str, size: i64) -> IncomingInboxMessage {
    IncomingInboxMessage {
        peer_kind: peer_kind.to_owned(),
        peer_id,
        message_id,
        document_id: Some(doc_id),
        dc_id: 2,
        filename: name.to_owned(),
        mime_type: "application/pdf".to_owned(),
        size_bytes: size,
        media_kind: "document".to_owned(),
        caption: String::new(),
        message_date_unix: Some(1_765_000_000 + i64::from(message_id)),
        outgoing: false,
        sender_is_bot: false,
    }
}

#[laravel::test]
async fn cursor_and_receipts_persist_atomically_deduplicate_and_filter_untrusted(
    app: Application,
) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let alice = User::factory().create().await?;
    let bob = User::factory().create().await?;
    let (managed_id, session_id) = setup_service(&app, &admin, 960_001, false, true).await?;
    let (_, alice_drive) = pair_user(&app, &alice, session_id, 960_001, 710_001).await?;
    let (_, _bob_drive) = pair_user(&app, &bob, session_id, 960_001, 710_002).await?;

    // Enable inbox only for Alice; Bob stays opted out.
    app.patch(format!("/account/telegram-inbox/drives/{alice_drive}"))
        .acting_as(&alice)
        .json(json!({ "inbox_enabled": true }))
        .await
        .assert_ok();

    let cursor = UpdateCursor {
        pts: 105,
        qts: 2,
        date: 1_765_000_100,
        seq: 7,
        resync_required: false,
    };
    let mut outgoing = doc_msg("direct_user", 710_001, 102, 5002, "echo.pdf", 1024);
    outgoing.outgoing = true;
    let mut bot_msg = doc_msg("direct_user", 710_001, 103, 5003, "bot.pdf", 1024);
    bot_msg.sender_is_bot = true;

    let batch = vec![
        doc_msg("direct_user", 710_001, 101, 5001, "report.pdf", 2048),
        doc_msg("direct_user", 710_001, 101, 5001, "report.pdf", 2048),
        outgoing,
        bot_msg,
        doc_msg("direct_user", 710_002, 104, 5004, "bob-opt-out.pdf", 2048),
        doc_msg("direct_user", 999_999, 105, 5005, "unpaired.pdf", 2048),
    ];

    let persisted = managed_inbox::persist_cursor_and_receipts(managed_id, session_id, Some(cursor), &batch).await?;
    assert_eq!(persisted.inserted_receipts, 1);
    assert_eq!(persisted.affected_drives, vec![(alice_drive, 1)]);
    assert_eq!(managed_inbox::load_cursor(managed_id).await?, Some(cursor));

    // Replaying the same batch is strictly idempotent.
    let replay = managed_inbox::persist_cursor_and_receipts(managed_id, session_id, Some(cursor), &batch).await?;
    assert_eq!(replay.inserted_receipts, 0);
    assert!(replay.affected_drives.is_empty());

    let high_water = db::query!("SELECT inbox_cursor_message_id FROM managed_telegram_drives WHERE id={alice_drive}")
        .scalar::<i32>()
        .await?;
    assert_eq!(high_water, Some(101));

    Ok(())
}

#[laravel::test]
async fn inbox_drain_handles_reference_import_exclusions_quota_retry_echo_missing_and_fencing(
    app: Application,
) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let alice = User::factory().create().await?;
    let alice_id = i64::try_from(alice.id)?;
    let (managed_id, session_id) = setup_service(&app, &admin, 960_002, true, true).await?;
    let (pairing_id, alice_drive) = pair_user(&app, &alice, session_id, 960_002, 720_001).await?;

    // Set a tight per-drive quota (4096 bytes) and max file size (3000 bytes).
    db::query!("UPDATE managed_telegram_drives SET quota_bytes=4096, max_file_bytes=3000 WHERE id={alice_drive}")
        .update()
        .await?;

    let folder = db::query!("INSERT INTO directories (user_id, name) VALUES ({alice_id}, 'Inbox') RETURNING id")
        .scalar::<i64>()
        .await?
        .unwrap();

    app.patch(format!("/account/telegram-inbox/drives/{alice_drive}"))
        .acting_as(&alice)
        .json(json!({ "inbox_enabled": true, "inbox_directory_id": folder.to_string() }))
        .await
        .assert_ok();

    // Seed an existing upload_transfer representing a service-published message (echo detection).
    db::query!(
        "INSERT INTO upload_transfers (
            user_id, total_bytes, ingress_bytes, confirmed_bytes, part_size, part_count,
            window_width, generation, fence, state, file_identifier, publication_key,
            destination_key, telegram_message_id, source_digest, verified_digest, verified_bytes,
            destination_verified_at, spool_state, cleanup_requested_at, cleaned_at
         ) VALUES (
            {alice_id}, 512, 512, 512, 524288, 1, 1, 1, 0, 'completed',
            'telegram:direct_user:960002/720001:204:888:2', 'telegram:publication:echo204',
            'telegram:direct_user:960002/720001', 204,
            repeat('a', 32)::bytea, repeat('a', 32)::bytea, 512,
            clock_timestamp(), 'cleaned', clock_timestamp(), clock_timestamp()
         )"
    )
    .insert()
    .await?;

    let mut protected_msg = doc_msg("direct_user", 720_001, 202, 6002, "secret.roxif", 1024);
    protected_msg.mime_type = "application/x-roxifile-encrypted".to_owned();

    let messages = vec![
        doc_msg("direct_user", 720_001, 201, 6001, "invoice.pdf", 2500),
        protected_msg,
        doc_msg("direct_user", 720_001, 203, 6003, "huge.bin", 3500),
        doc_msg("direct_user", 720_001, 204, 6004, "self-echo.pdf", 1000),
        doc_msg("direct_user", 720_001, 205, 6005, "second.pdf", 2000),
    ];
    let persisted = managed_inbox::persist_cursor_and_receipts(managed_id, session_id, None, &messages).await?;
    assert_eq!(persisted.inserted_receipts, 5);

    let drained = managed_inbox::drain_drive(alice_drive, 1, 50).await?;
    assert_eq!(drained.imported, 1);
    assert_eq!(drained.skipped_protected, 1);
    assert_eq!(drained.skipped_oversize, 1);
    assert_eq!(drained.skipped_echo, 1);
    assert_eq!(drained.quota_exceeded, 1);

    // Imported file uses zero-reupload reference origin, mime_source='unknown', and lives in Inbox folder.
    let imported_row = db::query!(
        "SELECT f.id AS file_id, f.directory_id, o.mime_source, u.origin
         FROM managed_telegram_inbox_receipts r
         JOIN files f ON f.id=r.file_id
         JOIN storage_objects o ON o.id=f.object_id
         JOIN managed_telegram_uploads u ON u.transfer_id=f.object_id
         WHERE r.drive_id={alice_drive} AND r.message_id=201"
    )
    .select_one()
    .await?
    .unwrap();
    let file_id: i64 = imported_row.try_get("file_id")?;
    assert_eq!(imported_row.try_get::<Option<i64>>("directory_id")?, Some(folder));
    assert_eq!(imported_row.try_get::<String>("mime_source")?, "unknown");
    assert_eq!(imported_row.try_get::<String>("origin")?, "inbox_reference");

    // Properties & search never expose admin session_id or owner_user_id; protected payload never enters catalog.
    let props = app.get(format!("/files/{file_id}/properties")).acting_as(&alice).await;
    props.assert_ok();
    let props_json = props.json();
    assert_eq!(props_json["connection_id"], json!("managed"));
    assert_eq!(props_json["connection_kind"], json!("managed"));
    assert!(props_json.get("session_id").is_none());
    assert!(props_json.get("owner_user_id").is_none());

    let search_res = app
        .get("/search/results?spec=%7B%22q%22%3A%22secret.roxif%22%7D")
        .acting_as(&alice)
        .await;
    search_res.assert_ok();
    assert_eq!(search_res.json()["data"].as_array().unwrap().len(), 0);

    let invoice_search = app
        .get("/search/results?spec=%7B%22q%22%3A%22invoice.pdf%22%7D")
        .acting_as(&alice)
        .await;
    invoice_search.assert_ok();
    let invoice_hits = invoice_search.json()["data"].as_array().unwrap().clone();
    assert_eq!(invoice_hits.len(), 1);
    assert!(invoice_hits[0]["session_id"].is_null());

    // Expand quota and retry the quota_exceeded receipt.
    let retry_id =
        db::query!("SELECT id FROM managed_telegram_inbox_receipts WHERE drive_id={alice_drive} AND message_id=205")
            .scalar::<i64>()
            .await?
            .unwrap();
    db::query!("UPDATE managed_telegram_drives SET quota_bytes=10000 WHERE id={alice_drive}")
        .update()
        .await?;
    app.post(format!("/account/telegram-inbox/receipts/{retry_id}/retry"))
        .acting_as(&alice)
        .await
        .assert_ok()
        .assert_json_path("state", json!("pending"));
    // Under the default `sync` queue driver the dispatched drain imports the receipt immediately.
    let retried_row = db::query!("SELECT state, file_id FROM managed_telegram_inbox_receipts WHERE id={retry_id}")
        .select_one()
        .await?
        .unwrap();
    assert_eq!(retried_row.try_get::<String>("state")?, "imported");
    assert!(retried_row.try_get::<Option<i64>>("file_id")?.is_some());

    // Mark source missing while preserving catalog metadata.
    assert!(managed_inbox::mark_source_missing(managed_id, "direct_user", 720_001, 201).await?);
    let file_still_present = db::query!("SELECT deleted_at IS NULL FROM files WHERE id={file_id}")
        .scalar::<bool>()
        .await?;
    assert_eq!(file_still_present, Some(true));

    // Revoking pairing fences stale pending drains cleanly.
    let stale_msg = doc_msg("direct_user", 720_001, 206, 6006, "after-revoke.pdf", 512);
    managed_inbox::persist_cursor_and_receipts(managed_id, session_id, None, &[stale_msg]).await?;
    app.delete(format!("/account/telegram-pairings/{pairing_id}"))
        .acting_as(&alice)
        .await
        .assert_status(204);
    let after_revoke = managed_inbox::drain_drive(alice_drive, 1, 50).await?;
    assert_eq!(after_revoke.imported, 0);

    Ok(())
}

#[laravel::test]
async fn inbox_http_routes_enforce_admin_opt_in_owner_isolation_and_channel_rights(
    app: Application,
) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let alice = User::factory().create().await?;
    let bob = User::factory().create().await?;
    let (managed_id, session_id) = setup_service(&app, &admin, 960_003, true, false).await?;
    let (_, alice_drive) = pair_user(&app, &alice, session_id, 960_003, 730_001).await?;

    // Disabled by admin -> 403.
    app.patch(format!("/account/telegram-inbox/drives/{alice_drive}"))
        .acting_as(&alice)
        .json(json!({ "inbox_enabled": true }))
        .await
        .assert_status(403);

    // Enable inbox on admin policy.
    app.patch(format!("/admin/managed-telegram-accounts/{managed_id}"))
        .acting_as(&admin)
        .json(json!({
            "label": "RoxiFile Inbox",
            "username": "roxi_inbox_svc",
            "quota_mib": 1024,
            "max_file_mib": 10,
            "max_users": 25,
            "state": "pairing",
            "allow_channel_drives": true,
            "allow_inbox": true
        }))
        .await
        .assert_ok();
    db::query!("UPDATE managed_telegram_accounts SET username_verified_at=clock_timestamp() WHERE id={managed_id}")
        .update()
        .await?;

    // Precognition passes without mutating state.
    app.patch(format!("/account/telegram-inbox/drives/{alice_drive}"))
        .acting_as(&alice)
        .precognitive()
        .json(json!({ "inbox_enabled": true }))
        .await
        .assert_successful_precognition();
    let overview = app.get("/account/telegram-inbox").acting_as(&alice).await;
    overview.assert_ok();
    let overview_json = overview.json();
    assert_eq!(overview_json["drives"][0]["inbox_enabled"], json!(false));
    assert!(overview_json.get("service_session_id").is_none());
    assert!(overview_json["drives"][0].get("service_session_id").is_none());
    assert!(overview_json["drives"][0].get("session_id").is_none());

    // Cross-user isolation -> 404.
    app.patch(format!("/account/telegram-inbox/drives/{alice_drive}"))
        .acting_as(&bob)
        .json(json!({ "inbox_enabled": true }))
        .await
        .assert_status(404);

    // Channel drive inbox respects channel rights & permission loss.
    let challenge = app
        .post("/account/telegram-channel-drives/challenges")
        .acting_as(&alice)
        .json(json!({ "label": "Channel Inbox" }))
        .await;
    challenge.assert_created();
    let cid: i64 = challenge.json()["id"].as_str().unwrap().parse()?;
    let code = challenge.json()["code"].as_str().unwrap().to_owned();
    assert!(
        managed_channels::observe(
            session_id,
            960_003,
            -1_000_777_888_999,
            "Channel Inbox",
            730_001,
            &code,
            ChannelProof::complete()
        )
        .await?
    );
    let ch_confirm = app
        .post(format!("/account/telegram-channel-drives/challenges/{cid}/confirm"))
        .acting_as(&alice)
        .json(json!({ "channel_chat_id": "-1000777888999" }))
        .await;
    ch_confirm.assert_ok();
    let ch_drive_id: i64 = ch_confirm.json()["id"].as_str().unwrap().parse()?;

    app.patch(format!("/account/telegram-inbox/drives/{ch_drive_id}"))
        .acting_as(&alice)
        .json(json!({ "inbox_enabled": true }))
        .await
        .assert_ok();
    assert_eq!(managed_inbox::due_inbox_channel_drives(managed_id).await?.len(), 1);

    managed_channels::record_permission_loss(ch_drive_id, session_id, "service_missing_post_rights").await?;
    assert!(managed_inbox::due_inbox_channel_drives(managed_id).await?.is_empty());

    Ok(())
}
