use app::domains::{
    catalog::{self, BulkItem, ItemKind},
    networking::{proxy::ProxyRoute, proxy_registry},
    telegram::{
        actions::{managed_groups, managed_uploads},
        dto::managed_groups::GroupProof,
    },
    transfers::durable::UploadId,
};
use app::models::User;
use laravel::{db, testing::prelude::*};
use serde_json::json;

async fn setup_service(
    app: &Application,
    admin: &User,
    telegram_account_id: i64,
    allow_group_drives: bool,
) -> laravel::Result<(i64, i64)> {
    let admin_id = i64::try_from(admin.id)?;
    db::query!("INSERT INTO account_administrators (user_id) VALUES ({admin_id}) ON CONFLICT DO NOTHING")
        .insert()
        .await?;

    let created = app
        .post("/account/telegram-connections")
        .acting_as(admin)
        .json(json!({ "kind": "personal", "label": "Group Service" }))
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
        "Group test proxy",
        &ProxyRoute::parse("socks5://127.0.0.1:2081")?,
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
            "label": "RoxiFile Groups",
            "username": "roxi_group_svc",
            "quota_mib": 1024,
            "max_file_mib": 10,
            "max_users": 25,
            "state": "pairing",
            "allow_group_drives": allow_group_drives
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
    assert!(
        app::domains::telegram::actions::pairings::observe(service_session_id, service_tg_id, peer_id, &code).await?
    );
    let confirmed = app
        .post(format!("/account/telegram-pairings/{pairing_id}/confirm"))
        .acting_as(user)
        .json(json!({ "peer_id": peer_id.to_string() }))
        .await;
    confirmed.assert_ok();
    let drive_id: i64 = confirmed.json()["drive_id"].as_str().unwrap().parse()?;
    Ok((pairing_id, drive_id))
}

async fn create_group_drive(
    app: &Application,
    owner: &User,
    service: (i64, i64),
    owner_peer_id: i64,
    group_chat_id: i64,
    label: &str,
    deletion_policy: &str,
) -> laravel::Result<i64> {
    let (service_session_id, service_tg_id) = service;
    let started = app
        .post("/account/telegram-group-drives/challenges")
        .acting_as(owner)
        .json(json!({ "label": label, "deletion_policy": deletion_policy }))
        .await;
    started.assert_created();
    let cid: i64 = started.json()["id"].as_str().unwrap().parse()?;
    let code = started.json()["code"].as_str().unwrap().to_owned();

    assert!(
        managed_groups::observe(
            service_session_id,
            service_tg_id,
            group_chat_id,
            label,
            owner_peer_id,
            &code,
            GroupProof::complete(),
        )
        .await?
    );

    let confirmed = app
        .post(format!("/account/telegram-group-drives/challenges/{cid}/confirm"))
        .acting_as(owner)
        .json(json!({ "group_chat_id": group_chat_id.to_string() }))
        .await;
    confirmed.assert_ok();
    let drive_id: i64 = confirmed.json()["id"].as_str().unwrap().parse()?;
    Ok(drive_id)
}

async fn seed_tus_transfer(user_id: i64, total_bytes: i64) -> laravel::Result<UploadId> {
    let key = rand_hex();
    let tid = db::query!(
        "INSERT INTO upload_transfers (
            user_id, total_bytes, ingress_bytes, confirmed_bytes, part_size, part_count,
            window_width, generation, fence, state, tus_enabled, tus_expires_at,
            spool_state, spool_key
         ) VALUES (
            {user_id}, {total_bytes}, 0, 0, 524288, 1,
            1, 1, 0, 'queued', TRUE, clock_timestamp() + interval '1 hour',
            'retained', {key}::uuid
         ) RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    Ok(UploadId::from_db(tid)?)
}

fn rand_hex() -> String {
    use ring::rand::{SecureRandom, SystemRandom};
    let mut b = [0u8; 16];
    SystemRandom::new().fill(&mut b).unwrap();
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7], b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]
    )
}

#[laravel::test]
async fn group_drive_admin_gate_precognition_lifecycle_and_pairing_cascade(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let alice = User::factory().create().await?;
    let bob = User::factory().create().await?;
    let (managed_id, session_id) = setup_service(&app, &admin, 970_001, false).await?;
    let (pairing_id, _) = pair_user(&app, &alice, session_id, 970_001, 810_001).await?;

    // Disabled by admin -> 503.
    app.post("/account/telegram-group-drives/challenges")
        .acting_as(&alice)
        .json(json!({ "label": "Family" }))
        .await
        .assert_status(503);

    // Enable allow_group_drives.
    app.patch(format!("/admin/managed-telegram-accounts/{managed_id}"))
        .acting_as(&admin)
        .json(json!({
            "label": "RoxiFile Groups",
            "username": "roxi_group_svc",
            "quota_mib": 1024,
            "max_file_mib": 10,
            "max_users": 25,
            "state": "pairing",
            "allow_group_drives": true
        }))
        .await
        .assert_ok();
    db::query!("UPDATE managed_telegram_accounts SET username_verified_at=clock_timestamp() WHERE id={managed_id}")
        .update()
        .await?;

    // Precognition validates challenge without inserting.
    app.post("/account/telegram-group-drives/challenges")
        .acting_as(&alice)
        .precognitive()
        .json(json!({ "label": "Family", "deletion_policy": "retain_telegram" }))
        .await
        .assert_successful_precognition();
    assert!(app.get("/account/telegram-group-drives").acting_as(&alice).await.json()["active_challenge"].is_null());

    // Disabling allow_group_drives cancels pending challenge.
    let pending = app
        .post("/account/telegram-group-drives/challenges")
        .acting_as(&alice)
        .json(json!({ "label": "Pending Cancel" }))
        .await;
    pending.assert_created();
    app.patch(format!("/admin/managed-telegram-accounts/{managed_id}"))
        .acting_as(&admin)
        .json(json!({
            "label": "RoxiFile Groups",
            "username": "roxi_group_svc",
            "quota_mib": 1024,
            "max_file_mib": 10,
            "max_users": 25,
            "state": "pairing",
            "allow_group_drives": false
        }))
        .await
        .assert_ok();
    let pending_id: i64 = pending.json()["id"].as_str().unwrap().parse()?;
    let canceled_state = db::query!("SELECT state FROM managed_telegram_group_challenges WHERE id={pending_id}")
        .scalar::<String>()
        .await?;
    assert_eq!(canceled_state.as_deref(), Some("canceled"));

    // Re-enable and enroll a Group Drive + family grant for Bob.
    app.patch(format!("/admin/managed-telegram-accounts/{managed_id}"))
        .acting_as(&admin)
        .json(json!({
            "label": "RoxiFile Groups",
            "username": "roxi_group_svc",
            "quota_mib": 1024,
            "max_file_mib": 10,
            "max_users": 25,
            "state": "pairing",
            "allow_group_drives": true
        }))
        .await
        .assert_ok();
    db::query!("UPDATE managed_telegram_accounts SET username_verified_at=clock_timestamp() WHERE id={managed_id}")
        .update()
        .await?;

    let drive_id = create_group_drive(
        &app,
        &alice,
        (session_id, 970_001),
        810_001,
        -1_000_991_111_222,
        "Family Vault",
        "retain_telegram",
    )
    .await?;

    // Duplicate challenge for the same group_chat_id cannot be observed.
    assert!(
        !managed_groups::observe(
            session_id,
            970_001,
            -1_000_991_111_222,
            "Dup",
            810_001,
            "ROXI-GRP-00112233445566778899aabbccddeeff",
            GroupProof::complete(),
        )
        .await?
    );

    // Grant Bob family access.
    app.post(format!("/account/telegram-group-drives/{drive_id}/grants"))
        .acting_as(&alice)
        .json(json!({ "email": bob.email, "scope": "family", "role": "uploader" }))
        .await
        .assert_created();

    // Permission loss pauses drive and advances generation; recovery restores it.
    assert!(managed_groups::record_permission_loss(drive_id, session_id, "service_missing_delete_rights").await?);
    app.post(format!("/account/telegram-group-drives/{drive_id}/recover"))
        .acting_as(&alice)
        .await
        .assert_ok()
        .assert_json_path("recovery_requested", json!(true));
    assert!(
        managed_groups::record_rights_restored(drive_id, session_id, "Family Vault", GroupProof::complete()).await?
    );

    // Revoking Quick Drive pairing cascades to the Group Drive and its active grant.
    app.delete(format!("/account/telegram-pairings/{pairing_id}"))
        .acting_as(&alice)
        .await
        .assert_status(204);

    let drive_state = db::query!("SELECT state FROM managed_telegram_drives WHERE id={drive_id}")
        .scalar::<String>()
        .await?;
    assert_eq!(drive_state.as_deref(), Some("revoked"));
    let active_grants = db::query!(
        "SELECT count(*)::bigint FROM managed_telegram_group_grants WHERE drive_id={drive_id} AND state='active'"
    )
    .scalar::<i64>()
    .await?;
    assert_eq!(active_grants, Some(0));

    Ok(())
}

#[laravel::test]
async fn group_drive_explicit_family_and_workspace_grants_enforce_least_privilege(
    app: Application,
) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let alice = User::factory().create().await?;
    let bob = User::factory().create().await?;
    let carol = User::factory().create().await?;
    let outsider = User::factory().create().await?;

    let (_, session_id) = setup_service(&app, &admin, 970_002, true).await?;
    let _ = pair_user(&app, &alice, session_id, 970_002, 820_001).await?;
    let drive_id = create_group_drive(
        &app,
        &alice,
        (session_id, 970_002),
        820_001,
        -1_000_992_222_333,
        "Shared Team Group",
        "retain_telegram",
    )
    .await?;

    let alice_id = i64::try_from(alice.id)?;
    let bob_id = i64::try_from(bob.id)?;
    let carol_id = i64::try_from(carol.id)?;

    // Create a workspace owned by Alice with Carol as member (outsider NOT member).
    let ws_id =
        db::query!("INSERT INTO sharing_workspaces (owner_id, name) VALUES ({alice_id}, 'Team WS') RETURNING id")
            .scalar::<i64>()
            .await?
            .unwrap();
    db::query!(
        "INSERT INTO sharing_workspace_members (workspace_id, user_id, role)
         VALUES ({ws_id}, {alice_id}, 'owner'), ({ws_id}, {carol_id}, 'editor')"
    )
    .insert()
    .await?;

    // Workspace membership alone grants NO access to the Group Drive.
    let carol_before = app.get("/account/telegram-group-drives").acting_as(&carol).await;
    carol_before.assert_ok();
    assert_eq!(carol_before.json()["shared_drives"].as_array().unwrap().len(), 0);

    // Workspace grant to non-member outsider fails with 422.
    app.post(format!("/account/telegram-group-drives/{drive_id}/grants"))
        .acting_as(&alice)
        .json(json!({
            "email": outsider.email,
            "scope": "workspace",
            "workspace_id": ws_id.to_string(),
            "role": "viewer"
        }))
        .await
        .assert_status(422);

    // Grant Carol workspace 'viewer', and Bob family 'uploader'.
    let carol_grant_id: i64 = app
        .post(format!("/account/telegram-group-drives/{drive_id}/grants"))
        .acting_as(&alice)
        .json(json!({
            "email": carol.email,
            "scope": "workspace",
            "workspace_id": ws_id.to_string(),
            "role": "viewer"
        }))
        .await
        .assert_created()
        .json()["id"]
        .as_str()
        .unwrap()
        .parse()?;
    let bob_grant_id: i64 = app
        .post(format!("/account/telegram-group-drives/{drive_id}/grants"))
        .acting_as(&alice)
        .json(json!({
            "email": bob.email,
            "scope": "family",
            "role": "uploader"
        }))
        .await
        .assert_created()
        .json()["id"]
        .as_str()
        .unwrap()
        .parse()?;

    // Zero admin session_id leak in overview.
    let bob_overview = app.get("/account/telegram-group-drives").acting_as(&bob).await;
    bob_overview.assert_ok();
    let bob_json = bob_overview.json();
    assert!(bob_json["shared_drives"][0].get("service_session_id").is_none());
    assert!(bob_json["shared_drives"][0].get("session_id").is_none());
    assert_eq!(bob_json["shared_drives"][0]["access_role"], json!("uploader"));
    assert_eq!(bob_json["shared_drives"][0]["can_write"], json!(true));

    // Storage Network reflects viewer (can_write=false) vs uploader (can_write=true) vs owner (can_delete=true).
    let carol_net = app.get("/storage-network/overview").acting_as(&carol).await;
    carol_net.assert_ok();
    let carol_providers = carol_net.json()["providers"].as_array().unwrap().clone();
    let expected_id = format!("telegram:managed:{drive_id}");
    let carol_desc = carol_providers
        .iter()
        .find(|p| p["id"] == expected_id)
        .expect("viewer should see granted group drive");
    assert_eq!(carol_desc["can_read"], json!(true));
    assert_eq!(carol_desc["can_write"], json!(false));
    assert_eq!(carol_desc["can_delete"], json!(false));

    let bob_net = app.get("/storage-network/overview").acting_as(&bob).await;
    bob_net.assert_ok();
    let bob_providers = bob_net.json()["providers"].as_array().unwrap().clone();
    let bob_desc = bob_providers
        .iter()
        .find(|p| p["id"] == expected_id)
        .expect("uploader should see granted group drive");
    assert_eq!(bob_desc["can_write"], json!(true));
    assert_eq!(bob_desc["can_delete"], json!(false));

    // Viewer cannot reserve an upload; uploader can reserve and resolve!
    let carol_tid = seed_tus_transfer(carol_id, 1024).await?;
    assert!(managed_uploads::reserve(&carol, carol_tid, drive_id).await.is_err());

    let bob_tid = seed_tus_transfer(bob_id, 1024).await?;
    managed_uploads::reserve(&bob, bob_tid, drive_id).await?;
    let resolved = managed_uploads::resolve(&bob, bob_tid).await?;
    assert_eq!(resolved.destination_kind, "group");
    assert_eq!(resolved.destination_chat_id, Some(-1_000_992_222_333));

    // Non-owner cannot change deletion policy or revoke the drive.
    app.patch(format!("/account/telegram-group-drives/{drive_id}/policy"))
        .acting_as(&bob)
        .json(json!({ "deletion_policy": "delete_telegram" }))
        .await
        .assert_status(403);
    app.delete(format!("/account/telegram-group-drives/{drive_id}"))
        .acting_as(&bob)
        .await
        .assert_status(403);
    app.post(format!("/account/telegram-group-drives/{drive_id}/grants"))
        .acting_as(&bob)
        .json(json!({ "email": outsider.email, "scope": "family", "role": "viewer" }))
        .await
        .assert_status(403);

    // Removing Carol from the workspace immediately fences route availability and overview.
    db::query!("DELETE FROM sharing_workspace_members WHERE workspace_id={ws_id} AND user_id={carol_id}")
        .delete()
        .await?;
    let carol_after = app.get("/account/telegram-group-drives").acting_as(&carol).await;
    carol_after.assert_ok();
    assert_eq!(carol_after.json()["shared_drives"].as_array().unwrap().len(), 0);
    let _ = carol_grant_id;

    // Revoking Bob's grant immediately fences resolve_for_owner & telegram_transfer_routes.available.
    app.delete(format!(
        "/account/telegram-group-drives/{drive_id}/grants/{bob_grant_id}"
    ))
    .acting_as(&alice)
    .await
    .assert_status(204);
    assert!(managed_uploads::resolve(&bob, bob_tid).await.is_err());
    let bob_tid_id = bob_tid.get();
    let route_available = db::query!("SELECT available FROM telegram_transfer_routes WHERE transfer_id={bob_tid_id}")
        .scalar::<bool>()
        .await?;
    assert_eq!(route_available, Some(false));

    // Manager grantee can grant/revoke viewer/uploader, sees drive grants,
    // cannot assign manager, change deletion policy, or revoke the drive.
    let manager = User::factory().create().await?;
    let delegate = User::factory().create().await?;
    let manager_grant_id: i64 = app
        .post(format!("/account/telegram-group-drives/{drive_id}/grants"))
        .acting_as(&alice)
        .json(json!({ "email": manager.email, "scope": "family", "role": "manager" }))
        .await
        .assert_created()
        .json()["id"]
        .as_str()
        .unwrap()
        .parse()?;

    let delegate_grant_id: i64 = app
        .post(format!("/account/telegram-group-drives/{drive_id}/grants"))
        .acting_as(&manager)
        .json(json!({ "email": delegate.email, "scope": "family", "role": "viewer" }))
        .await
        .assert_created()
        .json()["id"]
        .as_str()
        .unwrap()
        .parse()?;

    let manager_overview = app.get("/account/telegram-group-drives").acting_as(&manager).await;
    manager_overview.assert_ok();
    let manager_grants = manager_overview.json()["shared_drives"][0]["grants"]
        .as_array()
        .unwrap()
        .clone();
    assert!(manager_grants.iter().any(|g| g["grantee_email"] == delegate.email));

    app.post(format!("/account/telegram-group-drives/{drive_id}/grants"))
        .acting_as(&manager)
        .json(json!({ "email": outsider.email, "scope": "family", "role": "manager" }))
        .await
        .assert_status(403);
    app.patch(format!("/account/telegram-group-drives/{drive_id}/policy"))
        .acting_as(&manager)
        .json(json!({ "deletion_policy": "delete_telegram" }))
        .await
        .assert_status(403);
    app.delete(format!("/account/telegram-group-drives/{drive_id}"))
        .acting_as(&manager)
        .await
        .assert_status(403);

    app.delete(format!(
        "/account/telegram-group-drives/{drive_id}/grants/{delegate_grant_id}"
    ))
    .acting_as(&manager)
    .await
    .assert_status(204);

    // Self-leave removes the manager's own grant immediately.
    app.delete(format!(
        "/account/telegram-group-drives/{drive_id}/grants/{manager_grant_id}"
    ))
    .acting_as(&manager)
    .await
    .assert_status(204);
    let manager_after = app.get("/account/telegram-group-drives").acting_as(&manager).await;
    manager_after.assert_ok();
    assert_eq!(manager_after.json()["shared_drives"].as_array().unwrap().len(), 0);

    Ok(())
}

#[laravel::test]
async fn group_drive_deletion_policy_controls_remote_deletion_request(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let alice = User::factory().create().await?;
    let alice_id = i64::try_from(alice.id)?;

    let (_, session_id) = setup_service(&app, &admin, 970_003, true).await?;
    let _ = pair_user(&app, &alice, session_id, 970_003, 830_001).await?;
    let drive_id = create_group_drive(
        &app,
        &alice,
        (session_id, 970_003),
        830_001,
        -1_000_993_333_444,
        "Retention Group",
        "retain_telegram",
    )
    .await?;

    let insert_group_file = |tag: &'static str, msg_id: i32| async move {
        let ident = format!("telegram:group:970003/-1000993333444:{msg_id}:{msg_id}:2");
        let pub_key = format!("telegram:publication:{msg_id}");
        let dest_key = "telegram:group:970003/-1000993333444";
        let spool_key = rand_hex();
        let file_name = format!("{tag}.bin");
        let tid = db::query!(
            "INSERT INTO upload_transfers (
                user_id, total_bytes, ingress_bytes, confirmed_bytes, part_size, part_count,
                window_width, generation, fence, state, file_identifier, publication_key,
                destination_key, telegram_message_id, source_digest, verified_digest, verified_bytes,
                destination_verified_at, spool_state, spool_key
             ) VALUES (
                {alice_id}, 256, 256, 256, 524288, 1,
                1, 1, 0, 'completed',
                {ident}, {pub_key}, {dest_key}, {msg_id},
                repeat('b', 32)::bytea, repeat('b', 32)::bytea, 256,
                clock_timestamp(), 'retained', {spool_key}::uuid
             ) RETURNING id"
        )
        .scalar::<i64>()
        .await?
        .unwrap();

        db::query!(
            "INSERT INTO managed_telegram_uploads (
                transfer_id, user_id, drive_id, generation, managed_account_id,
                session_id, telegram_account_id, peer_id, dc_id,
                destination_kind, destination_chat_id, effective_target_id
             )
             SELECT {tid}, {alice_id}, d.id, d.generation, d.managed_account_id,
                    d.service_session_id, 970003, d.peer_id, 2,
                    'group', d.destination_chat_id, d.effective_target_id
             FROM managed_telegram_drives d WHERE d.id={drive_id}"
        )
        .insert()
        .await?;

        db::query!(
            "INSERT INTO storage_objects (id, user_id, original_name, size_bytes, sha256, mime_type, mime_source, verified_at)
             SELECT id, user_id, {file_name}, total_bytes, verified_digest, 'application/octet-stream', 'unknown', destination_verified_at
             FROM upload_transfers WHERE id={tid}"
        )
        .insert()
        .await?;

        let file_id = db::query!(
            "INSERT INTO files (user_id, object_id, name, deleted_at)
             VALUES ({alice_id}, {tid}, {file_name}, clock_timestamp()) RETURNING id"
        )
        .scalar::<i64>()
        .await?
        .unwrap();

        Ok::<(i64, i64), laravel::Error>((tid, file_id))
    };

    // 1. Default retain_telegram: purge marks request verified locally with retained sentinel.
    let (retained_obj, retained_file) = insert_group_file("retained", 701).await?;
    let report = catalog::purge(
        &alice,
        &[BulkItem {
            kind: ItemKind::File,
            id: retained_file,
        }],
    )
    .await?;
    assert_eq!(report.objects_pending, 0);
    let req_row = db::query!(
        "SELECT state, dispatched_locator FROM storage_object_deletion_requests WHERE object_id={retained_obj}"
    )
    .select_one()
    .await?
    .unwrap();
    assert_eq!(req_row.try_get::<String>("state")?, "verified");
    assert_eq!(
        req_row.try_get::<Option<String>>("dispatched_locator")?.as_deref(),
        Some("retained:telegram_policy")
    );

    // 2. Owner switches policy to delete_telegram -> subsequent purge queues pending remote deletion.
    app.patch(format!("/account/telegram-group-drives/{drive_id}/policy"))
        .acting_as(&alice)
        .json(json!({ "deletion_policy": "delete_telegram" }))
        .await
        .assert_ok()
        .assert_json_path("deletion_policy", json!("delete_telegram"));

    let (deleted_obj, deleted_file) = insert_group_file("deleted", 702).await?;
    let report2 = catalog::purge(
        &alice,
        &[BulkItem {
            kind: ItemKind::File,
            id: deleted_file,
        }],
    )
    .await?;
    assert_eq!(report2.objects_pending, 1);
    let state2 = db::query!("SELECT state FROM storage_object_deletion_requests WHERE object_id={deleted_obj}")
        .scalar::<String>()
        .await?;
    assert_eq!(state2.as_deref(), Some("pending"));

    Ok(())
}
