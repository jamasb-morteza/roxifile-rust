#[path = "support/tus_app.rs"]
mod tus_app;

use app::{config::SpoolStorage, models::User};
use laravel::{db, testing::prelude::*};
use serde_json::json;
use tus_app::isolated_tus_app;

#[laravel::test]
async fn well_known_security_txt_and_public_privacy_page_are_accessible_without_auth(
    app: Application,
) -> laravel::Result<()> {
    let sec = app.get("/.well-known/security.txt").await;
    sec.assert_ok();
    assert_eq!(sec.header("content-type"), Some("text/plain; charset=utf-8"));
    let body = sec.text();
    assert!(body.contains("Contact: mailto:security@roxifile.app"));
    assert!(body.contains("Expires: "));
    assert!(body.contains("Preferred-Languages: en, fa"));
    assert!(body.contains("/.well-known/security.txt"));
    assert!(body.contains("/privacy"));

    app.get("/privacy")
        .await
        .assert_ok()
        .assert_inertia()
        .component("Privacy/Index")
        .equals("security_txt_url", "/.well-known/security.txt");

    Ok(())
}

#[laravel::test]
async fn security_overview_lists_owner_sessions_shares_trusted_recipients_and_audit_logs_isolated(
    app: Application,
) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let recipient = User::factory().create().await?;
    let stranger = User::factory().create().await?;
    let oid = i64::try_from(owner.id).unwrap();
    let rid = i64::try_from(recipient.id).unwrap();

    app.get("/account/security-overview").await.assert_status(401);

    let dir_id: i64 =
        db::query!("INSERT INTO directories (user_id, name) VALUES ({oid}, 'Shared Folder') RETURNING id")
            .scalar::<i64>()
            .await?
            .unwrap();
    let _link_id: i64 = db::query!(
        "INSERT INTO sharing_links (owner_id, target_kind, target_id, audience, token_hash, allow_download)
         VALUES ({oid}, 'directory', {dir_id}, 'public', '0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef', true)
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let spki = format!("SPKI-SECRET-{}", "A".repeat(320));
    let dev_id: i64 = db::query!(
        "INSERT INTO protection_devices (user_id, name, fingerprint, public_key_spki, status, verified_at)
         VALUES ({rid}, 'Recipient Laptop', 'abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789', {spki}, 'active', clock_timestamp())
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    db::query!(
        "INSERT INTO protection_trusted_recipients (user_id, recipient_user_id, recipient_device_id, verified_fingerprint, label)
         VALUES ({oid}, {rid}, {dev_id}, 'abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789', 'Verified Peer')"
    )
    .insert()
    .await?;
    db::query!(
        "INSERT INTO account_security_audit_logs (actor_user_id, target_user_id, event_type, summary, metadata)
         VALUES ({oid}, {oid}, 'account_password_changed', 'Account password updated.', '{{}}'::jsonb)"
    )
    .insert()
    .await?;

    let owner_resp = app.get("/account/security-overview").acting_as(&owner).await;
    owner_resp.assert_ok();
    let text = owner_resp.text();
    assert!(!text.contains("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"));
    assert!(!text.contains("SPKI-SECRET-"));
    assert_eq!(owner_resp.json()["active_shares"].as_array().unwrap().len(), 1);
    assert_eq!(owner_resp.json()["trusted_recipients"].as_array().unwrap().len(), 1);
    assert!(
        owner_resp.json()["audit_events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["event_type"] == "account_password_changed")
    );

    let stranger_resp = app.get("/account/security-overview").acting_as(&stranger).await;
    stranger_resp.assert_ok();
    assert_eq!(stranger_resp.json()["active_shares"].as_array().unwrap().len(), 0);
    assert_eq!(stranger_resp.json()["trusted_recipients"].as_array().unwrap().len(), 0);
    assert_eq!(stranger_resp.json()["audit_events"].as_array().unwrap().len(), 0);

    Ok(())
}

#[laravel::test]
async fn account_data_export_includes_full_inventory_without_leaking_secrets(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let oid = i64::try_from(owner.id).unwrap();

    app.get("/account/data-export").await.assert_status(401);

    db::query!(
        "INSERT INTO telegram_sessions (user_id, kind, label, state, encrypted_snapshot)
         VALUES ({oid}, 'personal', 'My TG', 'pending', 'super-secret-mtproto-snapshot')"
    )
    .insert()
    .await?;
    db::query!(
        "INSERT INTO s3_storage_connections (user_id, label, endpoint_url, region, bucket, key_prefix, access_key_id, secret_access_key, path_style)
         VALUES ({oid}, 'My Bucket', 'https://s3.example.test', 'us-east-1', 'my-bucket', '', 'AKIASECRET1234', 'super-secret-s3-access-key', true)"
    )
    .insert()
    .await?;
    db::query!("INSERT INTO directories (user_id, name) VALUES ({oid}, 'Exports')")
        .insert()
        .await?;

    let resp = app.get("/account/data-export?download=1").acting_as(&owner).await;
    resp.assert_ok();
    assert_eq!(
        resp.header("content-disposition"),
        Some("attachment; filename=\"roxifile-account-export.json\"")
    );
    let text = resp.text();
    assert!(!text.contains("super-secret-mtproto-snapshot"));
    assert!(!text.contains("super-secret-s3-access-key"));
    assert!(!text.contains("password_hash"));
    assert!(!text.contains("token_hash"));
    assert!(!text.contains("$2y$"));

    let data = resp.json();
    assert_eq!(data["format"].as_str(), Some("roxifile-account-export-v1"));
    assert_eq!(data["summary"]["directories"].as_u64(), Some(1));
    assert_eq!(data["summary"]["telegram_connections"].as_u64(), Some(1));
    assert_eq!(data["summary"]["s3_connections"].as_u64(), Some(1));

    Ok(())
}

#[laravel::test]
async fn account_hard_deletion_rejects_bad_confirmation_wrong_password_and_last_admin(
    app: Application,
) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let uid = i64::try_from(user.id).unwrap();

    // Unauthenticated rejected.
    app.delete("/account").await.assert_status(401);

    // Wrong confirmation -> 422.
    app.delete("/account")
        .acting_as(&user)
        .header("accept", "application/json")
        .json(json!({ "password": "password", "confirmation": "NOPE" }))
        .await
        .assert_status(422);

    // Wrong password -> 422.
    app.delete("/account")
        .acting_as(&user)
        .header("accept", "application/json")
        .json(json!({ "password": "wrong-password", "confirmation": "DELETE" }))
        .await
        .assert_status(422);

    // Last administrator blocked -> 409.
    db::query!("INSERT INTO account_administrators (user_id) VALUES ({uid})")
        .insert()
        .await?;
    app.delete("/account")
        .acting_as(&user)
        .header("accept", "application/json")
        .json(json!({ "password": "password", "confirmation": "DELETE" }))
        .await
        .assert_status(409);

    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn account_hard_deletion_blocks_dependencies_then_erases_all_data_and_spools(
    app: Application,
) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let other = User::factory().create().await?;
    let uid = i64::try_from(user.id).unwrap();
    let other_id = i64::try_from(other.id).unwrap();

    // Populate user data across RESTRICT and CASCADE tables + real spool file.
    let parent_dir: i64 = db::query!("INSERT INTO directories (user_id, name) VALUES ({uid}, 'Parent') RETURNING id")
        .scalar::<i64>()
        .await?
        .unwrap();
    let child_dir: i64 = db::query!(
        "INSERT INTO directories (user_id, parent_id, name) VALUES ({uid}, {parent_dir}, 'Child') RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let proxy_id: i64 = db::query!(
        "INSERT INTO telegram_proxies (user_id, name, encrypted_route) VALUES ({uid}, 'P1', 'enc-proxy-route') RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let session_id: i64 = db::query!(
        "INSERT INTO telegram_sessions (user_id, kind, label, state, telegram_account_id, proxy_id, encrypted_snapshot)
         VALUES ({uid}, 'personal', 'TG', 'authorized', 99001, {proxy_id}, 'secret-snap')
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();

    // Reserve a real TUS upload to create a real private spool file.
    let tus_created = app
        .post("/tus")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", "8")
        .await;
    tus_created.assert_created();
    let tus_id = tus_created
        .header("location")
        .unwrap()
        .rsplit('/')
        .next()
        .unwrap()
        .to_owned();
    app.patch(format!("/tus/{tus_id}"))
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("upload-offset", "0")
        .header("content-type", "application/offset+octet-stream")
        .body(b"12345678".to_vec())
        .await
        .assert_no_content();
    let transfer_id: i64 =
        db::query!("SELECT id FROM upload_transfers WHERE user_id = {uid} AND tus_id = CAST({tus_id} AS uuid)")
            .scalar::<i64>()
            .await?
            .unwrap();

    // Active lease blocks deletion -> 409.
    db::query!(
        "UPDATE upload_transfers
         SET fence = 1, lease_owner = 'active-worker', lease_expires_at = clock_timestamp() + interval '5 minutes'
         WHERE id = {transfer_id}"
    )
    .update()
    .await?;
    app.delete("/account")
        .acting_as(&user)
        .header("accept", "application/json")
        .json(json!({ "password": "password", "confirmation": "DELETE" }))
        .await
        .assert_status(409);
    db::query!("UPDATE upload_transfers SET lease_owner = NULL, lease_expires_at = NULL WHERE id = {transfer_id}")
        .update()
        .await?;

    // Bind remaining tables referencing user, directory, session, and object.
    db::query!(
        "INSERT INTO telegram_upload_bindings (transfer_id, user_id, session_id, account_id, dc_id)
         VALUES ({transfer_id}, {uid}, {session_id}, 99001, 2)"
    )
    .insert()
    .await?;
    db::query!("UPDATE upload_transfers SET target_directory_id = {child_dir} WHERE id = {transfer_id}")
        .update()
        .await?;
    db::query!(
        "INSERT INTO saved_file_searches (user_id, name, kind, definition)
         VALUES ({uid}, 'Saved', 'search', '{{\"version\":1,\"q\":\"abc\"}}'::jsonb)"
    )
    .insert()
    .await?;
    db::query!(
        "INSERT INTO s3_storage_connections (user_id, label, endpoint_url, region, bucket, key_prefix, access_key_id, secret_access_key, path_style)
         VALUES ({uid}, 'S3', 'https://s3.example.test', 'us-east-1', 'bkt', '', 'AKIA1', 'SEC1', true)"
    )
    .insert()
    .await?;
    db::query!(
        "INSERT INTO sharing_links (owner_id, target_kind, target_id, audience, token_hash, allow_download)
         VALUES ({uid}, 'directory', {parent_dir}, 'public', 'fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210', true)"
    )
    .insert()
    .await?;
    let spki_del = format!("SPKI-DEL-{}", "B".repeat(320));
    db::query!(
        "INSERT INTO protection_devices (user_id, name, fingerprint, public_key_spki, status)
         VALUES ({uid}, 'Phone', '1111111111111111111111111111111111111111111111111111111111111111', {spki_del}, 'active')"
    )
    .insert()
    .await?;
    // Seed an unrelated user directory that must survive.
    db::query!("INSERT INTO directories (user_id, name) VALUES ({other_id}, 'Other Keep')")
        .insert()
        .await?;

    // Check managed-drive dependency blocker (other user depends on user's managed account).
    let mg_acct_id: i64 = db::query!(
        "INSERT INTO managed_telegram_accounts (session_id, owner_user_id, telegram_account_id, label, state)
         VALUES ({session_id}, {uid}, 99001, 'Shared Svc', 'paused')
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let pairing_id: i64 = db::query!(
        "INSERT INTO managed_telegram_pairings (managed_account_id, service_session_id, user_id, code_digest, state, peer_id, expires_at, confirmed_at)
         VALUES ({mg_acct_id}, {session_id}, {other_id}, 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa', 'paired', 777001, clock_timestamp() + interval '1 hour', clock_timestamp())
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    db::query!(
        "INSERT INTO managed_telegram_drives (managed_account_id, service_session_id, user_id, peer_id, pairing_id, label, quota_bytes, max_file_bytes, state, destination_kind, effective_target_id)
         VALUES ({mg_acct_id}, {session_id}, {other_id}, 777001, {pairing_id}, 'Other Quick Drive', 10485760, 1048576, 'active', 'direct_user', 777001)"
    )
    .insert()
    .await?;
    app.delete("/account")
        .acting_as(&user)
        .header("accept", "application/json")
        .json(json!({ "password": "password", "confirmation": "DELETE" }))
        .await
        .assert_status(409);
    db::query!("DELETE FROM managed_telegram_drives WHERE pairing_id = {pairing_id}")
        .delete()
        .await?;
    db::query!("DELETE FROM managed_telegram_pairings WHERE id = {pairing_id}")
        .delete()
        .await?;
    db::query!("DELETE FROM managed_telegram_accounts WHERE id = {mg_acct_id}")
        .delete()
        .await?;

    // Hard delete succeeds and erases DB rows + physical spool payload.
    let deleted = app
        .delete("/account")
        .acting_as(&user)
        .header("accept", "application/json")
        .json(json!({ "password": "password", "confirmation": "DELETE" }))
        .await;
    deleted.assert_ok();
    assert_eq!(deleted.json()["deleted"].as_bool(), Some(true));

    assert_eq!(
        db::query!("SELECT count(*)::bigint FROM users WHERE id = {uid}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    assert_eq!(
        db::query!("SELECT count(*)::bigint FROM upload_transfers WHERE user_id = {uid}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    assert_eq!(
        db::query!("SELECT count(*)::bigint FROM directories WHERE user_id = {uid}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    assert_eq!(
        db::query!("SELECT count(*)::bigint FROM telegram_sessions WHERE user_id = {uid}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    assert_eq!(
        db::query!("SELECT count(*)::bigint FROM directories WHERE user_id = {other_id}")
            .scalar::<i64>()
            .await?,
        Some(1)
    );
    assert!(
        db::query!(
            "SELECT count(*)::bigint FROM account_security_audit_logs
             WHERE event_type = 'account_hard_deleted' AND actor_user_id IS NULL AND target_user_id IS NULL"
        )
        .scalar::<i64>()
        .await?
        .unwrap_or(0)
            >= 1
    );

    let spool = app.config().get::<SpoolStorage>().expect("spool").open()?;
    let audit = spool.audit_orphans(None).await?;
    assert_eq!(audit.unrecognized, 0);

    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn telegram_disconnect_distinguishes_remote_signed_out_vs_local_only_and_erases_snapshot(
    app: Application,
) -> laravel::Result<()> {
    use app::domains::telegram::{actions::connections, actions::registry};
    use laravel::hash::Password;

    let owner = User::factory().create().await?;
    let recipient = User::factory().create().await?;
    let oid = i64::try_from(owner.id).unwrap();
    let rid = i64::try_from(recipient.id).unwrap();

    let tag1 = format!("secret-phone-tag-1-{}", "a".repeat(24)); // 43 chars
    let tag2 = format!("secret-phone-tag-2-{}", "b".repeat(24)); // 43 chars

    // Case 1: authorized session with confirmed remote sign-out.
    let confirmed_id: i64 = db::query!(
        "INSERT INTO telegram_sessions (user_id, kind, label, state, telegram_account_id, verified_home_dc, encrypted_snapshot, verified_phone_tag, is_default)
         VALUES ({oid}, 'personal', 'Confirmed TG', 'authorized', 810001, 2, 'super-secret-confirmed-snapshot', {tag1}, true)
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();

    let pw = Password::from("password".to_owned());
    let confirmed =
        connections::disconnect_connection_with_remote_logout(&owner, confirmed_id, &pw, |_, _| async { Ok(true) })
            .await?;
    assert!(confirmed.disconnected);
    assert_eq!(confirmed.remote_sign_out_status, "confirmed");
    assert_eq!(confirmed.disconnect_reason_code, "user_disconnected_remote_signed_out");
    assert!(confirmed.local_snapshot_cleared);
    assert_eq!(confirmed.telegram_session_name, "RoxiFile Web");

    let row1 = db::query!(
        "SELECT state, encrypted_snapshot, verified_home_dc, owner_token, disconnect_reason_code
         FROM telegram_sessions WHERE id = {confirmed_id}"
    )
    .select_one()
    .await?
    .unwrap();
    assert_eq!(row1.try_get::<String>("state")?, "invalidated");
    assert!(row1.try_get::<Option<String>>("encrypted_snapshot")?.is_none());
    assert!(row1.try_get::<Option<i32>>("verified_home_dc")?.is_none());
    assert!(row1.try_get::<Option<String>>("owner_token")?.is_none());
    assert_eq!(
        row1.try_get::<Option<String>>("disconnect_reason_code")?.as_deref(),
        Some("user_disconnected_remote_signed_out")
    );
    assert!(registry::acquire(oid, confirmed_id).await.is_err());

    let d1 = app
        .get(format!("/account/telegram-connections/{confirmed_id}/details"))
        .acting_as(&owner)
        .await;
    d1.assert_ok();
    assert_eq!(
        d1.json()["connection"]["disconnect_reason_code"].as_str(),
        Some("user_disconnected_remote_signed_out")
    );
    assert!(!d1.text().contains("super-secret-confirmed-snapshot"));
    assert!(!d1.text().contains("secret-phone-tag-1"));

    // Case 2: authorized session where remote sign-out fails / cannot be confirmed.
    let local_only_id: i64 = db::query!(
        "INSERT INTO telegram_sessions (user_id, kind, label, state, telegram_account_id, verified_home_dc, encrypted_snapshot, verified_phone_tag, shared_enabled)
         VALUES ({oid}, 'personal', 'Local Only TG', 'authorized', 810002, 2, 'super-secret-local-snapshot', {tag2}, true)
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    db::query!(
        "INSERT INTO telegram_connection_grants (session_id, owner_user_id, grantee_user_id, grant_kind)
         VALUES ({local_only_id}, {oid}, {rid}, 'shared')"
    )
    .insert()
    .await?;

    let unconfirmed = connections::disconnect_connection_with_remote_logout(&owner, local_only_id, &pw, |_, _| async {
        Err(laravel::abort_with(
            504,
            "telegram timeout password=My2FA code=12345 socks5://user:pass@127.0.0.1:1080",
        ))
    })
    .await?;
    assert!(unconfirmed.disconnected);
    assert_eq!(unconfirmed.remote_sign_out_status, "unconfirmed");
    assert_eq!(unconfirmed.disconnect_reason_code, "user_disconnected_local_only");
    assert!(unconfirmed.local_snapshot_cleared);
    assert_eq!(unconfirmed.telegram_session_name, "RoxiFile Web");

    let row2 = db::query!(
        "SELECT state, encrypted_snapshot, verified_home_dc, owner_token, disconnect_reason_code
         FROM telegram_sessions WHERE id = {local_only_id}"
    )
    .select_one()
    .await?
    .unwrap();
    assert_eq!(row2.try_get::<String>("state")?, "invalidated");
    assert!(row2.try_get::<Option<String>>("encrypted_snapshot")?.is_none());
    assert!(row2.try_get::<Option<i32>>("verified_home_dc")?.is_none());
    assert!(row2.try_get::<Option<String>>("owner_token")?.is_none());
    assert_eq!(
        row2.try_get::<Option<String>>("disconnect_reason_code")?.as_deref(),
        Some("user_disconnected_local_only")
    );
    assert_eq!(
        db::query!(
            "SELECT count(*)::bigint FROM telegram_connection_grants
             WHERE session_id = {local_only_id} AND revoked_at IS NULL"
        )
        .scalar::<i64>()
        .await?,
        Some(0)
    );
    assert!(registry::acquire(oid, local_only_id).await.is_err());

    let d2 = app
        .get(format!("/account/telegram-connections/{local_only_id}/details"))
        .acting_as(&owner)
        .await;
    d2.assert_ok();
    assert_eq!(
        d2.json()["connection"]["disconnect_reason_code"].as_str(),
        Some("user_disconnected_local_only")
    );
    let d2_text = d2.text();
    assert!(!d2_text.contains("super-secret-local-snapshot"));
    assert!(!d2_text.contains("secret-phone-tag-2"));
    assert!(!d2_text.contains("My2FA"));

    // Case 2b: authorized session disconnected over HTTP without live remote sign-out returns unconfirmed.
    let auth_http_id: i64 = db::query!(
        "INSERT INTO telegram_sessions (user_id, kind, label, state, telegram_account_id, verified_home_dc, encrypted_snapshot)
         VALUES ({oid}, 'personal', 'HTTP Local Only TG', 'authorized', 810003, 2, 'super-secret-http-local-snapshot')
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let http_auth_disc = app
        .post(format!("/account/telegram-connections/{auth_http_id}/disconnect"))
        .acting_as(&owner)
        .json(json!({ "password": "password" }))
        .await;
    http_auth_disc.assert_ok();
    assert_eq!(http_auth_disc.json()["disconnected"], true);
    assert_eq!(http_auth_disc.json()["remote_sign_out_status"], "unconfirmed");
    assert_eq!(
        http_auth_disc.json()["disconnect_reason_code"],
        "user_disconnected_local_only"
    );
    assert_eq!(http_auth_disc.json()["local_snapshot_cleared"], true);
    assert_eq!(http_auth_disc.json()["telegram_session_name"], "RoxiFile Web");
    assert!(
        db::query!("SELECT encrypted_snapshot FROM telegram_sessions WHERE id = {auth_http_id}")
            .scalar::<Option<String>>()
            .await?
            .flatten()
            .is_none()
    );

    // Case 3: pending session disconnected over HTTP returns not_applicable and clears checkpoint.
    let pending_id: i64 = db::query!(
        "INSERT INTO telegram_sessions (user_id, kind, label, state, encrypted_snapshot)
         VALUES ({oid}, 'personal', 'Pending TG', 'pending', 'super-secret-pending-snapshot')
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let http_disc = app
        .post(format!("/account/telegram-connections/{pending_id}/disconnect"))
        .acting_as(&owner)
        .json(json!({ "password": "password" }))
        .await;
    http_disc.assert_ok();
    assert_eq!(http_disc.json()["disconnected"], true);
    assert_eq!(http_disc.json()["remote_sign_out_status"], "not_applicable");
    assert_eq!(http_disc.json()["disconnect_reason_code"], "user_disconnected");
    assert_eq!(http_disc.json()["local_snapshot_cleared"], true);
    assert_eq!(http_disc.json()["telegram_session_name"], "RoxiFile Web");

    assert!(
        db::query!("SELECT encrypted_snapshot FROM telegram_sessions WHERE id = {pending_id}")
            .scalar::<Option<String>>()
            .await?
            .flatten()
            .is_none()
    );

    // Listing exposes recognizable session name and never leaks secrets.
    let list = app.get("/account/telegram-connections").acting_as(&owner).await;
    list.assert_ok();
    assert_eq!(list.json()["telegram_session_name"], "RoxiFile Web");
    let list_text = list.text();
    assert!(!list_text.contains("super-secret-"));
    assert!(!list_text.contains("secret-phone-tag-"));
    assert!(!list_text.contains("owner_token"));

    Ok(())
}

async fn insert_test_catalog_file(
    owner_id: i64,
    dir_id: Option<i64>,
    name: &str,
    mime_type: &str,
    tag: &str,
) -> laravel::Result<i64> {
    let pub_key = format!("trust-{owner_id}-{tag}");
    let transfer_id: i64 = db::query!(
        "INSERT INTO upload_transfers (
             user_id, total_bytes, ingress_bytes, confirmed_bytes, part_size, part_count, window_width,
             state, publication_key, destination_key, source_digest, verified_digest, verified_bytes,
             destination_verified_at, file_identifier
         )
         VALUES (
             {owner_id}, 256, 256, 256, 256, 1, 1,
             'completed', {pub_key}, 'synthetic',
             decode(repeat('33', 32), 'hex'), decode(repeat('33', 32), 'hex'), 256,
             clock_timestamp(), 'synthetic'
         )
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    db::query!(
        "INSERT INTO storage_objects (id, user_id, original_name, size_bytes, sha256, verified_at, mime_type)
         SELECT id, user_id, {name}, total_bytes, verified_digest, destination_verified_at, {mime_type}
         FROM upload_transfers WHERE id = {transfer_id}"
    )
    .insert()
    .await?;
    let file_id: i64 = db::query!(
        "INSERT INTO files (user_id, object_id, directory_id, name)
         VALUES ({owner_id}, {transfer_id}, {dir_id}, {name})
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    Ok(file_id)
}

#[laravel::test]
async fn consent_center_defaults_off_validates_reconsent_and_cascades_revocation(
    app: Application,
) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let oid = i64::try_from(owner.id).unwrap();

    app.get("/account/consent-center").await.assert_status(401);

    // Every optional purpose starts OFF and core features remain ungated.
    let initial = app.get("/account/consent-center").acting_as(&owner).await;
    initial.assert_ok();
    assert_eq!(initial.json()["core_features_gated"], false);
    let purposes = initial.json()["purposes"].as_array().unwrap().clone();
    assert_eq!(purposes.len(), 5);
    assert!(purposes.iter().all(|p| p["granted"] == false));

    // Unknown purpose and outdated/mismatched policy version are rejected.
    app.put("/account/consent-center/purposes/not_a_real_purpose")
        .acting_as(&owner)
        .json(json!({ "granted": true }))
        .await
        .assert_status(422);
    app.put("/account/consent-center/purposes/music_taste_insights")
        .acting_as(&owner)
        .json(json!({ "granted": true, "policy_version": 2 }))
        .await
        .assert_status(409);

    // Granting v1 works and is checked cleanly by policy-version helper.
    let granted = app
        .put("/account/consent-center/purposes/ai_processing")
        .acting_as(&owner)
        .json(json!({ "granted": true, "policy_version": 1, "scope_json": { "mode": "per_task" } }))
        .await;
    granted.assert_ok();
    assert_eq!(granted.json()["granted"], true);
    assert!(app::domains::identity::is_purpose_granted_for_version(oid, "ai_processing", 1).await?);
    assert!(!app::domains::identity::is_purpose_granted_for_version(oid, "ai_processing", 2).await?);
    assert!(!app::domains::identity::is_purpose_granted_for_version(oid, "ai_model_training", 1).await?);

    // Seed AI preference enabled; revoking all must disable it and record audit events.
    db::query!(
        "INSERT INTO ai_user_preferences (user_id, enabled, auto_tag_enabled)
         VALUES ({oid}, true, true)"
    )
    .insert()
    .await?;

    let revoked = app
        .post("/account/consent-center/revoke-all")
        .acting_as(&owner)
        .json(json!({}))
        .await;
    revoked.assert_ok();
    assert!(
        revoked.json()["purposes"]
            .as_array()
            .unwrap()
            .iter()
            .all(|p| p["granted"] == false)
    );
    let ai_enabled = db::query!("SELECT enabled FROM ai_user_preferences WHERE user_id = {oid}")
        .scalar::<bool>()
        .await?
        .unwrap_or(true);
    assert!(!ai_enabled);

    let audit_count = db::query!(
        "SELECT count(*)::bigint FROM account_security_audit_logs
         WHERE target_user_id = {oid} AND event_type IN ('consent_granted', 'consent_all_revoked')"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0);
    assert!(audit_count >= 2);

    Ok(())
}

#[laravel::test]
async fn music_taste_sharing_excludes_protected_tracks_and_preserves_aggregates_on_withdrawal(
    app: Application,
) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let oid = i64::try_from(owner.id).unwrap();

    // Sync before opting in is denied.
    app.post("/account/consent-center/music-taste/sync")
        .acting_as(&owner)
        .json(json!({}))
        .await
        .assert_status(403);

    let std_file = insert_test_catalog_file(oid, None, "ambient.mp3", "audio/mpeg", "std-audio").await?;
    let prot_file = insert_test_catalog_file(
        oid,
        None,
        "private-vault.roxif",
        "application/x-roxifile-encrypted",
        "prot-audio",
    )
    .await?;

    db::query!(
        "INSERT INTO media_tracks (user_id, source_kind, file_id, track_identity, title, artist, genre, mime_type, play_count, completed_count)
         VALUES
             ({oid}, 'storage', {std_file}, 'track-std-1', 'Night Drift', 'Boards of Example', 'Ambient', 'audio/mpeg', 5, 4),
             ({oid}, 'storage', {prot_file}, 'track-prot-1', 'private-vault.roxif', 'Secret Artist', 'SecretGenre', 'application/x-roxifile-encrypted', 99, 99)"
    )
    .insert()
    .await?;

    app.put("/account/consent-center/purposes/music_taste_insights")
        .acting_as(&owner)
        .json(json!({ "granted": true, "policy_version": 1 }))
        .await
        .assert_ok();

    let synced = app
        .post("/account/consent-center/music-taste/sync")
        .acting_as(&owner)
        .json(json!({}))
        .await;
    synced.assert_ok();
    assert_eq!(synced.json()["personal_signal_count"], 1);
    let sig_text = synced.text();
    assert!(sig_text.contains("ambient"));
    assert!(sig_text.contains("boards of example"));
    assert!(!sig_text.contains("secretgenre"));
    assert!(!sig_text.contains("secret artist"));

    // Personal rows must carry a 64-char hex pseudonym hash distinct from raw user id.
    let pseudonym =
        db::query!("SELECT pseudonym_hash FROM music_taste_pseudonymous_signals WHERE user_id = {oid} LIMIT 1")
            .scalar::<String>()
            .await?
            .unwrap();
    assert_eq!(pseudonym.len(), 64);
    assert_ne!(pseudonym, oid.to_string());

    // Re-syncing must not double-count contributor_count in aggregates.
    app.post("/account/consent-center/music-taste/sync")
        .acting_as(&owner)
        .json(json!({}))
        .await
        .assert_ok();
    let agg_contributors = db::query!(
        "SELECT contributor_count FROM music_taste_aggregates
         WHERE genre = 'ambient' AND artist_normalized = 'boards of example'"
    )
    .scalar::<i32>()
    .await?
    .unwrap();
    assert_eq!(agg_contributors, 1);

    // Withdrawal deletes personal signals immediately but keeps non-identifiable aggregates.
    let withdrawn = app
        .delete("/account/consent-center/music-taste")
        .acting_as(&owner)
        .await;
    withdrawn.assert_ok();
    assert_eq!(withdrawn.json()["personal_signal_count"], 0);
    assert!(withdrawn.json()["aggregate_bucket_count"].as_i64().unwrap() >= 1);
    let remaining_personal =
        db::query!("SELECT count(*)::bigint FROM music_taste_pseudonymous_signals WHERE user_id = {oid}")
            .scalar::<i64>()
            .await?
            .unwrap_or(1);
    assert_eq!(remaining_personal, 0);

    Ok(())
}

#[laravel::test]
async fn voluntary_contributions_reject_protected_files_and_keep_core_features_ungated(
    app: Application,
) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let oid = i64::try_from(owner.id).unwrap();

    let std_file = insert_test_catalog_file(oid, None, "notes.txt", "text/plain", "contrib-std").await?;
    let prot_file = insert_test_catalog_file(
        oid,
        None,
        "vault-doc.roxif",
        "application/x-roxifile-encrypted",
        "contrib-prot",
    )
    .await?;

    // Contributing without consent fails 403.
    app.post("/account/consent-center/contributions")
        .acting_as(&owner)
        .json(json!({ "file_id": std_file, "share_metadata_only": true }))
        .await
        .assert_status(403);

    app.put("/account/consent-center/purposes/selected_file_contributions")
        .acting_as(&owner)
        .json(json!({ "granted": true, "policy_version": 1 }))
        .await
        .assert_ok();

    // Protected (ROXIF001) file is hard-rejected even after opting in.
    app.post("/account/consent-center/contributions")
        .acting_as(&owner)
        .json(json!({ "file_id": prot_file, "share_metadata_only": true }))
        .await
        .assert_status(422);

    let created = app
        .post("/account/consent-center/contributions")
        .acting_as(&owner)
        .json(json!({ "file_id": std_file, "share_metadata_only": true }))
        .await;
    created.assert_status(201);
    assert_eq!(created.json()["total_points"], 10);
    assert_eq!(created.json()["active_contributions"], 1);
    assert_eq!(created.json()["core_features_gated"], false);
    assert!(
        created.json()["badges"]
            .as_array()
            .unwrap()
            .iter()
            .any(|b| b == "first_contributor")
    );

    // Revoking removes the contribution immediately without locking any core feature.
    let removed = app
        .delete(format!("/account/consent-center/contributions/{std_file}"))
        .acting_as(&owner)
        .await;
    removed.assert_ok();
    assert_eq!(removed.json()["active_contributions"], 0);
    assert_eq!(removed.json()["total_points"], 0);
    assert_eq!(removed.json()["core_features_gated"], false);

    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn scoped_ai_mcp_tokens_enforce_consent_folder_scope_audit_logs_and_account_delete_cleanup(
    app: Application,
) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let oid = i64::try_from(owner.id).unwrap();

    let dir_a: i64 = db::query!("INSERT INTO directories (user_id, name) VALUES ({oid}, 'Research') RETURNING id")
        .scalar::<i64>()
        .await?
        .unwrap();
    let dir_b: i64 = db::query!("INSERT INTO directories (user_id, name) VALUES ({oid}, 'Private') RETURNING id")
        .scalar::<i64>()
        .await?
        .unwrap();

    let _std_a = insert_test_catalog_file(oid, Some(dir_a), "paper.pdf", "application/pdf", "mcp-std-a").await?;
    let _prot_a = insert_test_catalog_file(
        oid,
        Some(dir_a),
        "secret-a.roxif",
        "application/x-roxifile-encrypted",
        "mcp-prot-a",
    )
    .await?;
    let _std_b = insert_test_catalog_file(oid, Some(dir_b), "diary.txt", "text/plain", "mcp-std-b").await?;

    // Pre-grant preview excludes Protected files, Telegram sessions, and encryption keys.
    let preview = app
        .get(format!(
            "/account/consent-center/ai-mcp/preview?access_mode=mcp_read&directory_ids={dir_a}"
        ))
        .acting_as(&owner)
        .await;
    preview.assert_ok();
    assert_eq!(preview.json()["accessible_standard_files"], 1);
    assert_eq!(preview.json()["excluded_protected_files"], 1);
    assert_eq!(preview.json()["excludes_telegram_sessions"], true);
    assert_eq!(preview.json()["excludes_encryption_keys"], true);
    assert_eq!(preview.json()["model_training_enabled"], false);

    // Creating tokens before consent fails 403.
    app.post("/account/consent-center/ai-mcp/tokens")
        .acting_as(&owner)
        .json(json!({
            "name": "Early MCP",
            "access_mode": "mcp_read",
            "scoped_directory_ids": [dir_a],
            "expires_in_days": 7
        }))
        .await
        .assert_status(403);

    // Enable AI processing only: model training opt-in must still fail 403.
    app.put("/account/consent-center/purposes/ai_processing")
        .acting_as(&owner)
        .json(json!({ "granted": true, "policy_version": 1 }))
        .await
        .assert_ok();
    app.post("/account/consent-center/ai-mcp/tokens")
        .acting_as(&owner)
        .json(json!({
            "name": "Training Attempt",
            "access_mode": "ai_per_task",
            "allow_model_training": true,
            "expires_in_days": 7
        }))
        .await
        .assert_status(403);

    // Per-task AI token defaults to max_uses = 1.
    let task_tok = app
        .post("/account/consent-center/ai-mcp/tokens")
        .acting_as(&owner)
        .json(json!({
            "name": "Single Task AI",
            "access_mode": "ai_per_task",
            "expires_in_days": 7
        }))
        .await;
    task_tok.assert_status(201);
    let task_secret = task_tok.json()["plain_text_token"].as_str().unwrap().to_owned();
    assert_eq!(task_tok.json()["token"]["max_uses"], 1);

    // First call succeeds (excluding Protected file), second call hits max_uses limit.
    let first_ai = app
        .get(format!("/api/v1/mcp/files?directory_id={dir_a}"))
        .header("Authorization", format!("Bearer {task_secret}"))
        .await;
    first_ai.assert_ok();
    assert_eq!(first_ai.json()["files"].as_array().unwrap().len(), 1);
    assert_eq!(first_ai.json()["excluded_protected_count"], 1);
    assert_eq!(first_ai.json()["remaining_uses"], 0);
    app.get(format!("/api/v1/mcp/files?directory_id={dir_a}"))
        .header("Authorization", format!("Bearer {task_secret}"))
        .await
        .assert_status(403);

    // Grant separate model training + MCP external tools consent.
    app.put("/account/consent-center/purposes/ai_model_training")
        .acting_as(&owner)
        .json(json!({ "granted": true, "policy_version": 1 }))
        .await
        .assert_ok();
    let train_tok = app
        .post("/account/consent-center/ai-mcp/tokens")
        .acting_as(&owner)
        .json(json!({
            "name": "Trained AI",
            "access_mode": "ai_per_task",
            "allow_model_training": true,
            "expires_in_days": 7
        }))
        .await;
    train_tok.assert_status(201);
    let train_tok_id: i64 = train_tok.json()["token"]["id"].as_str().unwrap().parse().unwrap();

    // Revoking model training clears allow_model_training immediately on existing token.
    app.put("/account/consent-center/purposes/ai_model_training")
        .acting_as(&owner)
        .json(json!({ "granted": false, "policy_version": 1 }))
        .await
        .assert_ok();
    let training_flag = db::query!("SELECT allow_model_training FROM api_personal_tokens WHERE id = {train_tok_id}")
        .scalar::<bool>()
        .await?
        .unwrap_or(true);
    assert!(!training_flag);

    app.put("/account/consent-center/purposes/mcp_external_tools")
        .acting_as(&owner)
        .json(json!({ "granted": true, "policy_version": 1 }))
        .await
        .assert_ok();

    let mcp_ro = app
        .post("/account/consent-center/ai-mcp/tokens")
        .acting_as(&owner)
        .json(json!({
            "name": "MCP Reader",
            "access_mode": "mcp_read",
            "scoped_directory_ids": [dir_a],
            "expires_in_days": 7
        }))
        .await;
    mcp_ro.assert_status(201);
    let mcp_ro_secret = mcp_ro.json()["plain_text_token"].as_str().unwrap().to_owned();

    // AI/MCP tokens must NOT appear in ordinary REST API token inventory or work on ordinary /api/v1/* routes.
    let std_list = app.get("/account/api-tokens").acting_as(&owner).await;
    std_list.assert_ok();
    assert_eq!(std_list.json()["data"].as_array().unwrap().len(), 0);
    app.get("/api/v1/connections")
        .header("Authorization", format!("Bearer {mcp_ro_secret}"))
        .await
        .assert_status(403);
    app.get("/api/v1/files")
        .header("Authorization", format!("Bearer {mcp_ro_secret}"))
        .await
        .assert_status(403);

    // Out-of-scope read and write with read-only token are denied and recorded in audit log.
    app.get(format!("/api/v1/mcp/files?directory_id={dir_b}"))
        .header("Authorization", format!("Bearer {mcp_ro_secret}"))
        .await
        .assert_status(403);
    app.post("/api/v1/mcp/directories")
        .header("Authorization", format!("Bearer {mcp_ro_secret}"))
        .json(json!({ "parent_id": dir_a, "name": "Nope" }))
        .await
        .assert_status(403);

    // Read/write MCP token can create folder inside dir_a only.
    let mcp_rw = app
        .post("/account/consent-center/ai-mcp/tokens")
        .acting_as(&owner)
        .json(json!({
            "name": "MCP Editor",
            "access_mode": "mcp_read_write",
            "scoped_directory_ids": [dir_a],
            "expires_in_days": 7
        }))
        .await;
    mcp_rw.assert_status(201);
    let mcp_rw_secret = mcp_rw.json()["plain_text_token"].as_str().unwrap().to_owned();
    app.post("/api/v1/mcp/directories")
        .header("Authorization", format!("Bearer {mcp_rw_secret}"))
        .json(json!({ "parent_id": dir_a, "name": "Notes Subfolder" }))
        .await
        .assert_status(201);
    app.post("/api/v1/mcp/directories")
        .header("Authorization", format!("Bearer {mcp_rw_secret}"))
        .json(json!({ "parent_id": dir_b, "name": "Forbidden" }))
        .await
        .assert_status(403);

    let denied_reasons =
        db::query!("SELECT reason FROM ai_mcp_access_audit_logs WHERE user_id = {oid} AND status = 'denied'")
            .select()
            .await?
            .into_iter()
            .filter_map(|r| r.try_get::<Option<String>>("reason").ok().flatten())
            .collect::<Vec<_>>();
    assert!(denied_reasons.contains(&"max_uses_exceeded".to_owned()));
    assert!(denied_reasons.contains(&"directory_out_of_scope".to_owned()));
    assert!(denied_reasons.contains(&"read_only_token".to_owned()));

    // Revoking MCP consent immediately invalidates active MCP tokens.
    app.put("/account/consent-center/purposes/mcp_external_tools")
        .acting_as(&owner)
        .json(json!({ "granted": false, "policy_version": 1 }))
        .await
        .assert_ok();
    app.get(format!("/api/v1/mcp/files?directory_id={dir_a}"))
        .header("Authorization", format!("Bearer {mcp_rw_secret}"))
        .await
        .assert_status(401);

    // Hard account deletion removes all Package C records cleanly.
    app.delete("/account")
        .acting_as(&owner)
        .header("Accept", "application/json")
        .json(json!({ "password": "password", "confirmation": "DELETE" }))
        .await
        .assert_ok();
    assert_eq!(
        db::query!("SELECT count(*)::bigint FROM ai_mcp_access_audit_logs WHERE user_id = {oid}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    assert_eq!(
        db::query!("SELECT count(*)::bigint FROM voluntary_file_contributions WHERE user_id = {oid}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    assert_eq!(
        db::query!("SELECT count(*)::bigint FROM music_taste_pseudonymous_signals WHERE user_id = {oid}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    assert_eq!(
        db::query!("SELECT count(*)::bigint FROM consent_records WHERE user_id = {oid}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    assert_eq!(
        db::query!("SELECT count(*)::bigint FROM api_personal_tokens WHERE user_id = {oid}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );

    Ok(())
}
