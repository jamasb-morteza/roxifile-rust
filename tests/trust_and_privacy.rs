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
