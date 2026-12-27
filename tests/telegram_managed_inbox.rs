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
        audio_title: None,
        audio_artist: None,
        audio_duration_seconds: 0,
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

#[laravel::test]
async fn inbox_classifies_media_projects_music_and_gallery_and_excludes_svg_and_protected(
    app: Application,
) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let alice = User::factory().create().await?;
    let bob = User::factory().create().await?;
    let (managed_id, session_id) = setup_service(&app, &admin, 960_004, false, true).await?;
    let (_, alice_drive) = pair_user(&app, &alice, session_id, 960_004, 740_001).await?;

    app.patch(format!("/account/telegram-inbox/drives/{alice_drive}"))
        .acting_as(&alice)
        .json(json!({ "inbox_enabled": true }))
        .await
        .assert_ok();

    let mut mp3 = doc_msg("direct_user", 740_001, 301, 7001, "01-intro.mp3", 1024);
    mp3.mime_type = "audio/mpeg".to_owned();
    mp3.media_kind = "audio".to_owned();
    mp3.audio_title = Some("Morning Light".to_owned());
    mp3.audio_artist = Some("Roxi Artist".to_owned());
    mp3.audio_duration_seconds = 214;

    let mut flac = doc_msg("direct_user", 740_001, 302, 7002, "studio-mix.flac", 2048);
    flac.mime_type = "application/octet-stream".to_owned();
    flac.media_kind = "document".to_owned();

    let mut jpg = doc_msg("direct_user", 740_001, 303, 7003, "sunset.jpg", 1024);
    jpg.mime_type = "application/octet-stream".to_owned();
    jpg.media_kind = "document".to_owned();

    let mut png = doc_msg("direct_user", 740_001, 304, 7004, "diagram.png", 1024);
    png.mime_type = "image/png".to_owned();
    png.media_kind = "document".to_owned();

    let mut mp4 = doc_msg("direct_user", 740_001, 305, 7005, "clip.mp4", 4096);
    mp4.mime_type = "video/mp4".to_owned();
    mp4.media_kind = "video".to_owned();

    let mut svg = doc_msg("direct_user", 740_001, 306, 7006, "vector.svg", 512);
    svg.mime_type = "image/svg+xml".to_owned();
    svg.media_kind = "photo".to_owned();

    let mut protected_audio = doc_msg("direct_user", 740_001, 307, 7007, "secret-song.mp3", 1024);
    protected_audio.mime_type = "audio/mpeg".to_owned();
    protected_audio.media_kind = "audio".to_owned();
    protected_audio.caption = "ROXIF001 encrypted backup".to_owned();
    protected_audio.audio_title = Some("Leak".to_owned());
    protected_audio.audio_artist = Some("Leak Artist".to_owned());
    protected_audio.audio_duration_seconds = 99;

    let mut protected_roxif = doc_msg("direct_user", 740_001, 308, 7008, "vault.roxif", 1024);
    protected_roxif.mime_type = "application/x-roxifile-encrypted".to_owned();
    protected_roxif.media_kind = "document".to_owned();

    let messages = vec![mp3, flac, jpg, png, mp4, svg, protected_audio, protected_roxif];
    let persisted = managed_inbox::persist_cursor_and_receipts(managed_id, session_id, None, &messages).await?;
    assert_eq!(persisted.inserted_receipts, 8);

    // Protected receipt stores no extracted audio metadata.
    let prot_row = db::query!(
        "SELECT media_kind, audio_title, audio_artist, audio_duration_seconds
         FROM managed_telegram_inbox_receipts
         WHERE drive_id={alice_drive} AND message_id=307"
    )
    .select_one()
    .await?
    .unwrap();
    assert_eq!(prot_row.try_get::<String>("media_kind")?, "document");
    assert_eq!(prot_row.try_get::<Option<String>>("audio_title")?, None);
    assert_eq!(prot_row.try_get::<Option<String>>("audio_artist")?, None);
    assert_eq!(prot_row.try_get::<i32>("audio_duration_seconds")?, 0);

    let drained = managed_inbox::drain_drive(alice_drive, 1, 50).await?;
    assert_eq!(drained.imported, 6);
    assert_eq!(drained.skipped_protected, 2);
    assert_eq!(drained.music_projected, 2);
    assert_eq!(drained.gallery_projected, 3);

    // Storage objects preserve mime_source='unknown' while holding normalized MIME types.
    let mime_rows = db::query!(
        "SELECT r.message_id, r.media_kind, r.mime_type, r.gallery_projected, r.music_track_id, o.mime_source, o.mime_type AS obj_mime
         FROM managed_telegram_inbox_receipts r
         JOIN files f ON f.id=r.file_id
         JOIN storage_objects o ON o.id=f.object_id
         WHERE r.drive_id={alice_drive}
         ORDER BY r.message_id"
    )
    .select()
    .await?;
    assert_eq!(mime_rows.len(), 6);
    assert_eq!(mime_rows[0].try_get::<String>("obj_mime")?, "audio/mpeg");
    assert_eq!(mime_rows[0].try_get::<String>("mime_source")?, "unknown");
    assert_eq!(mime_rows[1].try_get::<String>("obj_mime")?, "audio/flac");
    assert_eq!(mime_rows[1].try_get::<String>("media_kind")?, "audio");
    assert_eq!(mime_rows[2].try_get::<String>("obj_mime")?, "image/jpeg");
    assert_eq!(mime_rows[2].try_get::<String>("media_kind")?, "photo");
    assert_eq!(mime_rows[3].try_get::<String>("obj_mime")?, "image/png");
    assert_eq!(mime_rows[4].try_get::<String>("obj_mime")?, "video/mp4");
    assert_eq!(mime_rows[5].try_get::<String>("obj_mime")?, "image/svg+xml");
    assert_eq!(mime_rows[5].try_get::<String>("media_kind")?, "document");
    assert!(!mime_rows[5].try_get::<bool>("gallery_projected")?);

    // Music tracks are visible to Alice (never Bob), with no session_id leak.
    let tracks_res = app.get("/media/tracks").acting_as(&alice).await;
    tracks_res.assert_ok();
    let tracks = tracks_res.json()["data"].as_array().unwrap().clone();
    assert_eq!(tracks.len(), 2);
    let intro = tracks.iter().find(|t| t["title"] == "Morning Light").unwrap();
    assert_eq!(intro["artist"], json!("Roxi Artist"));
    assert_eq!(intro["duration_seconds"], json!(214));
    assert_eq!(intro["source_kind"], json!("storage"));
    assert!(intro["file_id"].is_string());
    assert!(intro.get("session_id").is_none());
    let mix = tracks.iter().find(|t| t["title"] == "studio-mix").unwrap();
    assert_eq!(mix["mime_type"], json!("audio/flac"));

    let bob_tracks = app.get("/media/tracks").acting_as(&bob).await;
    bob_tracks.assert_ok();
    assert_eq!(bob_tracks.json()["data"].as_array().unwrap().len(), 0);

    // Gallery shows raster photos + video and excludes SVG + protected payloads.
    let gallery_all = app.get("/media/gallery").acting_as(&alice).await;
    gallery_all.assert_ok();
    assert_eq!(gallery_all.json()["total"], json!(3));

    let gallery_images = app.get("/media/gallery?kind=image").acting_as(&alice).await;
    gallery_images.assert_ok();
    assert_eq!(gallery_images.json()["total"], json!(2));

    let gallery_videos = app.get("/media/gallery?kind=video").acting_as(&alice).await;
    gallery_videos.assert_ok();
    assert_eq!(gallery_videos.json()["total"], json!(1));

    let bob_gallery = app.get("/media/gallery").acting_as(&bob).await;
    bob_gallery.assert_ok();
    assert_eq!(bob_gallery.json()["total"], json!(0));

    Ok(())
}

#[laravel::test]
async fn inbox_rules_projection_opt_outs_and_retry_work_end_to_end(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let alice = User::factory().create().await?;
    let (managed_id, session_id) = setup_service(&app, &admin, 960_005, false, true).await?;
    let (_, alice_drive) = pair_user(&app, &alice, session_id, 960_005, 750_001).await?;

    // Invalid duplicate policy -> 422.
    app.patch(format!("/account/telegram-inbox/drives/{alice_drive}"))
        .acting_as(&alice)
        .json(json!({ "inbox_enabled": true, "inbox_duplicate_policy": "overwrite" }))
        .await
        .assert_status(422);

    // Precognition validates rules without persisting.
    app.patch(format!("/account/telegram-inbox/drives/{alice_drive}"))
        .acting_as(&alice)
        .precognitive()
        .json(json!({
            "inbox_enabled": true,
            "inbox_import_video": false,
            "inbox_project_music": false,
            "inbox_project_gallery": false,
            "inbox_duplicate_policy": "keep_both"
        }))
        .await
        .assert_successful_precognition();
    let before = app.get("/account/telegram-inbox").acting_as(&alice).await;
    before.assert_ok();
    assert_eq!(before.json()["drives"][0]["inbox_import_video"], json!(true));
    assert_eq!(before.json()["drives"][0]["inbox_duplicate_policy"], json!("skip"));

    // Apply rules: block video imports, disable music & gallery projections.
    app.patch(format!("/account/telegram-inbox/drives/{alice_drive}"))
        .acting_as(&alice)
        .json(json!({
            "inbox_enabled": true,
            "inbox_import_video": false,
            "inbox_project_music": false,
            "inbox_project_gallery": false
        }))
        .await
        .assert_ok()
        .assert_json_path("inbox_import_video", json!(false))
        .assert_json_path("inbox_project_music", json!(false))
        .assert_json_path("inbox_project_gallery", json!(false));

    let mut video = doc_msg("direct_user", 750_001, 401, 8001, "blocked.mp4", 4096);
    video.mime_type = "video/mp4".to_owned();
    video.media_kind = "video".to_owned();

    let mut photo = doc_msg("direct_user", 750_001, 402, 8002, "private-pic.jpg", 2048);
    photo.mime_type = "image/jpeg".to_owned();
    photo.media_kind = "photo".to_owned();

    let mut audio = doc_msg("direct_user", 750_001, 403, 8003, "voice-note.mp3", 1024);
    audio.mime_type = "audio/mpeg".to_owned();
    audio.media_kind = "audio".to_owned();

    managed_inbox::persist_cursor_and_receipts(managed_id, session_id, None, &[video, photo, audio]).await?;
    let drained = managed_inbox::drain_drive(alice_drive, 1, 50).await?;
    assert_eq!(drained.imported, 2);
    assert_eq!(drained.skipped_rule, 1);
    assert_eq!(drained.music_projected, 0);
    assert_eq!(drained.gallery_projected, 0);

    let video_receipt = db::query!(
        "SELECT id, state, failure_reason FROM managed_telegram_inbox_receipts
         WHERE drive_id={alice_drive} AND message_id=401"
    )
    .select_one()
    .await?
    .unwrap();
    let video_receipt_id: i64 = video_receipt.try_get("id")?;
    assert_eq!(video_receipt.try_get::<String>("state")?, "skipped_rule");
    assert_eq!(
        video_receipt.try_get::<Option<String>>("failure_reason")?.as_deref(),
        Some("media_kind_excluded:video")
    );

    // Excluded projections do not appear in Music or Gallery even though files exist.
    assert_eq!(
        app.get("/media/gallery").acting_as(&alice).await.json()["total"],
        json!(0)
    );
    assert_eq!(
        app.get("/media/tracks").acting_as(&alice).await.json()["data"]
            .as_array()
            .unwrap()
            .len(),
        0
    );

    // Re-enable video imports and retry the skipped_rule receipt.
    app.patch(format!("/account/telegram-inbox/drives/{alice_drive}"))
        .acting_as(&alice)
        .json(json!({ "inbox_enabled": true, "inbox_import_video": true }))
        .await
        .assert_ok();
    app.post(format!("/account/telegram-inbox/receipts/{video_receipt_id}/retry"))
        .acting_as(&alice)
        .await
        .assert_ok()
        .assert_json_path("state", json!("pending"));
    let retried_state = db::query!("SELECT state FROM managed_telegram_inbox_receipts WHERE id={video_receipt_id}")
        .scalar::<String>()
        .await?;
    assert_eq!(retried_state.as_deref(), Some("imported"));

    Ok(())
}

#[laravel::test]
async fn inbox_duplicate_policy_skip_keep_both_and_deleted_reimport(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let alice = User::factory().create().await?;
    let (managed_id, session_id) = setup_service(&app, &admin, 960_006, false, true).await?;
    let (_, alice_drive) = pair_user(&app, &alice, session_id, 960_006, 760_001).await?;

    app.patch(format!("/account/telegram-inbox/drives/{alice_drive}"))
        .acting_as(&alice)
        .json(json!({ "inbox_enabled": true }))
        .await
        .assert_ok();

    let mut first = doc_msg("direct_user", 760_001, 501, 9001, "theme.mp3", 1024);
    first.mime_type = "audio/mpeg".to_owned();
    first.media_kind = "audio".to_owned();
    let mut second = first.clone();
    second.message_id = 502;

    managed_inbox::persist_cursor_and_receipts(managed_id, session_id, None, &[first, second]).await?;
    let drained = managed_inbox::drain_drive(alice_drive, 1, 50).await?;
    assert_eq!(drained.imported, 1);
    assert_eq!(drained.skipped_duplicate, 1);
    assert_eq!(drained.music_projected, 1);

    let first_file_id = db::query!(
        "SELECT file_id FROM managed_telegram_inbox_receipts WHERE drive_id={alice_drive} AND message_id=501"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let dup_row = db::query!(
        "SELECT id, state, duplicate_of_file_id, file_id, failure_reason
         FROM managed_telegram_inbox_receipts
         WHERE drive_id={alice_drive} AND message_id=502"
    )
    .select_one()
    .await?
    .unwrap();
    let dup_receipt_id: i64 = dup_row.try_get("id")?;
    assert_eq!(dup_row.try_get::<String>("state")?, "skipped_duplicate");
    assert_eq!(
        dup_row.try_get::<Option<i64>>("duplicate_of_file_id")?,
        Some(first_file_id)
    );
    assert_eq!(dup_row.try_get::<Option<i64>>("file_id")?, None);
    assert_eq!(
        dup_row.try_get::<Option<String>>("failure_reason")?.as_deref(),
        Some("duplicate_document_skipped")
    );

    // Switch to keep_both and retry duplicate receipt -> distinct file & track.
    app.patch(format!("/account/telegram-inbox/drives/{alice_drive}"))
        .acting_as(&alice)
        .json(json!({ "inbox_enabled": true, "inbox_duplicate_policy": "keep_both" }))
        .await
        .assert_ok()
        .assert_json_path("inbox_duplicate_policy", json!("keep_both"));

    app.post(format!("/account/telegram-inbox/receipts/{dup_receipt_id}/retry"))
        .acting_as(&alice)
        .await
        .assert_ok()
        .assert_json_path("state", json!("pending"));
    let second_file_row = db::query!(
        "SELECT state, file_id, music_track_id, duplicate_of_file_id
         FROM managed_telegram_inbox_receipts WHERE id={dup_receipt_id}"
    )
    .select_one()
    .await?
    .unwrap();
    assert_eq!(second_file_row.try_get::<String>("state")?, "imported");
    let second_file_id = second_file_row.try_get::<Option<i64>>("file_id")?.unwrap();
    assert_ne!(second_file_id, first_file_id);
    assert!(second_file_row.try_get::<Option<i64>>("music_track_id")?.is_some());
    assert_eq!(
        second_file_row.try_get::<Option<i64>>("duplicate_of_file_id")?,
        Some(first_file_id)
    );
    assert_eq!(
        app.get("/media/tracks").acting_as(&alice).await.json()["data"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    // Switch back to skip, soft-delete both imported files, and verify re-import succeeds.
    app.patch(format!("/account/telegram-inbox/drives/{alice_drive}"))
        .acting_as(&alice)
        .json(json!({ "inbox_enabled": true, "inbox_duplicate_policy": "skip" }))
        .await
        .assert_ok();
    db::query!("UPDATE files SET deleted_at=clock_timestamp() WHERE id IN ({first_file_id}, {second_file_id})")
        .update()
        .await?;

    let mut third = doc_msg("direct_user", 760_001, 503, 9001, "theme.mp3", 1024);
    third.mime_type = "audio/mpeg".to_owned();
    third.media_kind = "audio".to_owned();
    managed_inbox::persist_cursor_and_receipts(managed_id, session_id, None, &[third]).await?;
    let after_delete = managed_inbox::drain_drive(alice_drive, 1, 50).await?;
    assert_eq!(after_delete.imported, 1);
    assert_eq!(after_delete.skipped_duplicate, 0);

    Ok(())
}
