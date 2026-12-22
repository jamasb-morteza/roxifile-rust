use app::models::User;
use laravel::{db, testing::prelude::*};
use serde_json::json;

#[laravel::test]
async fn connection_details_are_owner_scoped_and_return_metadata_dependencies_and_events(
    app: Application,
) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let stranger = User::factory().create().await?;
    let owner_id = i64::try_from(owner.id)?;

    let first = app
        .post("/account/telegram-connections")
        .acting_as(&owner)
        .json(json!({ "kind": "personal", "label": "Main 8977" }))
        .await;
    first.assert_created();
    let old_id: i64 = first.json()["id"].as_str().unwrap().parse().unwrap();

    let second = app
        .post("/account/telegram-connections")
        .acting_as(&owner)
        .json(json!({ "kind": "personal", "label": "Active Sibling" }))
        .await;
    second.assert_created();
    let active_id: i64 = second.json()["id"].as_str().unwrap().parse().unwrap();

    db::query!(
        "UPDATE telegram_sessions
         SET state='authorized', telegram_account_id=258696319, verified_home_dc=4,
             encrypted_snapshot='fixture', account_display_name='Morteza',
             account_username='roxifile_test', masked_phone='+98 ••• ••• 8977',
             first_connected_at=clock_timestamp() - interval '2 days',
             last_authorized_at=clock_timestamp() - interval '1 hour'
         WHERE id={active_id} AND user_id={owner_id}"
    )
    .update()
    .await?;

    db::query!(
        "UPDATE telegram_sessions
         SET state='invalidated', telegram_account_id=258696319,
             account_display_name='Morteza', masked_phone='+98 ••• ••• 8977',
             disconnected_at=clock_timestamp() - interval '3 hours',
             disconnect_reason_code='session_invalidated',
             disconnect_reason_detail='Telegram revoked or rejected this session key.'
         WHERE id={old_id} AND user_id={owner_id}"
    )
    .update()
    .await?;

    // Unauthenticated & cross-tenant isolation.
    app.get(format!("/account/telegram-connections/{old_id}/details"))
        .await
        .assert_status(401);
    app.get(format!("/account/telegram-connections/{old_id}/details"))
        .acting_as(&stranger)
        .await
        .assert_not_found();

    let res = app
        .get(format!("/account/telegram-connections/{old_id}/details"))
        .acting_as(&owner)
        .await;
    res.assert_ok();
    let body = res.json();
    assert_eq!(body["connection"]["account_id"], "258696319");
    assert_eq!(body["connection"]["account_display_name"], "Morteza");
    assert_eq!(body["connection"]["masked_phone"], "+98 ••• ••• 8977");
    assert_eq!(body["connection"]["disconnect_reason_code"], "session_invalidated");
    assert_eq!(body["consolidation_targets"].as_array().unwrap().len(), 1);
    assert_eq!(body["consolidation_targets"][0]["id"], active_id.to_string());
    assert!(
        body["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["event_kind"] == "connection_created")
    );
    assert_eq!(body["safe_delete"]["allowed"], true);

    Ok(())
}

#[laravel::test]
async fn safe_delete_blocks_indexed_documents_and_media_chats_until_consolidated(
    app: Application,
) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let stranger = User::factory().create().await?;
    let owner_id = i64::try_from(owner.id)?;

    let old = app
        .post("/account/telegram-connections")
        .acting_as(&owner)
        .json(json!({ "kind": "personal", "label": "Legacy" }))
        .await;
    old.assert_created();
    let old_id: i64 = old.json()["id"].as_str().unwrap().parse().unwrap();

    let active = app
        .post("/account/telegram-connections")
        .acting_as(&owner)
        .json(json!({ "kind": "personal", "label": "Active" }))
        .await;
    active.assert_created();
    let active_id: i64 = active.json()["id"].as_str().unwrap().parse().unwrap();

    // Remove auto-created Saved Messages drive on `old` later via merge check; add a channel drive on `old`.
    db::query!(
        "INSERT INTO telegram_drives (session_id, user_id, label, destination_kind, destination_chat_id, destination_title)
         VALUES ({old_id}, {owner_id}, 'Archive', 'channel', -1001234567890, 'Archive')"
    )
    .insert()
    .await?;

    db::query!(
        "UPDATE telegram_sessions
         SET state='authorized', telegram_account_id=44556677, verified_home_dc=2, encrypted_snapshot='fixture'
         WHERE id={active_id} AND user_id={owner_id}"
    )
    .update()
    .await?;

    db::query!(
        "UPDATE telegram_sessions
         SET state='invalidated', telegram_account_id=44556677
         WHERE id={old_id} AND user_id={owner_id}"
    )
    .update()
    .await?;

    // Indexed documents on both connections (one overlapping message + one unique).
    let src_dup_doc = db::query!(
        "INSERT INTO telegram_chat_documents
         (user_id, session_id, peer_kind, external_chat_id, chat_title, message_id, document_id, filename, size_bytes)
         VALUES ({owner_id}, {old_id}, 'channel', '-1001234567890', 'Archive', 10, 9001, 'dup.mp3', 1024)
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let dst_dup_doc = db::query!(
        "INSERT INTO telegram_chat_documents
         (user_id, session_id, peer_kind, external_chat_id, chat_title, message_id, document_id, filename, size_bytes)
         VALUES ({owner_id}, {active_id}, 'channel', '-1001234567890', 'Archive', 10, 9001, 'dup.mp3', 1024)
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    db::query!(
        "INSERT INTO telegram_chat_documents
         (user_id, session_id, peer_kind, external_chat_id, chat_title, message_id, document_id, filename, size_bytes)
         VALUES ({owner_id}, {old_id}, 'channel', '-1001234567890', 'Archive', 11, 9002, 'unique.mp3', 2048)"
    )
    .insert()
    .await?;

    // Media chat & track referencing the duplicate document on `old`.
    let chat_id = db::query!(
        "INSERT INTO media_chats (user_id, session_id, peer_kind, external_chat_id, title)
         VALUES ({owner_id}, {old_id}, 'channel', '-1001234567890', 'Archive')
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let track_id = db::query!(
        "INSERT INTO media_tracks (user_id, source_kind, media_chat_id, external_message_id, telegram_document_id, track_identity, title)
         VALUES ({owner_id}, 'chat', {chat_id}, 10, {src_dup_doc}, 'chat:10:dup', 'Dup Track')
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();

    // Storage preference & pool membership & vault envelope referencing `old`.
    db::query!(
        "INSERT INTO storage_provider_preferences (user_id, default_telegram_session_id) VALUES ({owner_id}, {old_id})"
    )
    .insert()
    .await?;
    let pool_id = db::query!("INSERT INTO storage_pools (user_id, name) VALUES ({owner_id}, 'Primary') RETURNING id")
        .scalar::<i64>()
        .await?
        .unwrap();
    db::query!(
        "INSERT INTO storage_pool_members (pool_id, user_id, provider_kind, telegram_session_id) VALUES ({pool_id}, {owner_id}, 'telegram', {old_id})"
    )
    .insert()
    .await?;
    db::query!(
        "INSERT INTO protection_vault_envelopes (user_id, connection_id, envelope_json) VALUES ({owner_id}, {old_id}, '{{}}')"
    )
    .insert()
    .await?;

    // Completed upload binding on `old` matching `active`'s DC 2.
    let transfer_id = db::query!(
        "INSERT INTO upload_transfers
         (user_id, total_bytes, ingress_bytes, confirmed_bytes, part_size, part_count, window_width, state,
          publication_key, destination_key, source_digest, verified_digest, verified_bytes, destination_verified_at, file_identifier)
         VALUES ({owner_id}, 512, 512, 512, 512, 1, 1, 'completed',
          'pub-fixture-consolidation-1', 'saved_messages', decode(repeat('ab', 32), 'hex'), decode(repeat('ab', 32), 'hex'), 512, clock_timestamp(), 'tg:1')
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    db::query!(
        "INSERT INTO telegram_upload_bindings (transfer_id, user_id, session_id, account_id, dc_id, destination)
         VALUES ({transfer_id}, {owner_id}, {old_id}, 44556677, 2, 'saved_messages')"
    )
    .insert()
    .await?;

    // Safe delete must refuse while indexed docs / media chats / bindings exist.
    app.delete(format!("/account/telegram-connections/{old_id}"))
        .acting_as(&owner)
        .await
        .assert_status(409);

    // Stranger cannot preview or transfer.
    app.get(format!(
        "/account/telegram-connections/{old_id}/consolidation-preview?target_session_id={active_id}"
    ))
    .acting_as(&stranger)
    .await
    .assert_not_found();

    // Preview returns accurate counts and zero blockers.
    let preview = app
        .get(format!(
            "/account/telegram-connections/{old_id}/consolidation-preview?target_session_id={active_id}"
        ))
        .acting_as(&owner)
        .await;
    preview.assert_ok();
    let p = preview.json();
    assert_eq!(p["eligible"], true);
    assert_eq!(p["shared_account_id"], "44556677");
    assert_eq!(p["will_transfer"]["drives"], 1);
    assert_eq!(p["will_transfer"]["merged_drives"], 1);
    assert_eq!(p["will_transfer"]["upload_bindings"], 1);
    assert_eq!(p["will_transfer"]["indexed_documents"], 1);
    assert_eq!(p["will_transfer"]["deduplicated_documents"], 1);
    assert_eq!(p["will_transfer"]["media_chats"], 1);
    assert_eq!(p["will_transfer"]["storage_preferences"], 1);
    assert_eq!(p["will_transfer"]["pool_memberships"], 1);
    assert_eq!(p["will_transfer"]["vault_envelopes"], 1);

    // Missing confirm=true -> 422.
    app.post(format!("/account/telegram-connections/{old_id}/transfer-dependencies"))
        .acting_as(&owner)
        .json(json!({
            "target_session_id": active_id.to_string(),
            "expected_account_id": "44556677",
            "confirm": false,
        }))
        .await
        .assert_status(422);

    // Execute confirmed transfer.
    let exec = app
        .post(format!("/account/telegram-connections/{old_id}/transfer-dependencies"))
        .acting_as(&owner)
        .json(json!({
            "target_session_id": active_id.to_string(),
            "expected_account_id": "44556677",
            "confirm": true,
        }))
        .await;
    exec.assert_ok();
    assert_eq!(exec.json()["source_safe_delete"]["allowed"], true);
    assert_eq!(exec.json()["transferred"]["drives"], 1);
    assert_eq!(exec.json()["transferred"]["merged_drives"], 1);
    assert_eq!(exec.json()["transferred"]["upload_bindings"], 1);
    assert_eq!(exec.json()["transferred"]["indexed_documents"], 1);
    assert_eq!(exec.json()["transferred"]["deduplicated_documents"], 1);

    // Verify media track now points to the surviving duplicate document on `active`.
    let track_doc = db::query!("SELECT telegram_document_id FROM media_tracks WHERE id={track_id}")
        .scalar::<i64>()
        .await?;
    assert_eq!(track_doc, Some(dst_dup_doc));

    // Verify media chat, binding, preferences, pool member, and vault envelope all moved.
    assert_eq!(
        db::query!("SELECT session_id FROM media_chats WHERE id={chat_id}")
            .scalar::<i64>()
            .await?,
        Some(active_id)
    );
    assert_eq!(
        db::query!("SELECT session_id FROM telegram_upload_bindings WHERE transfer_id={transfer_id}")
            .scalar::<i64>()
            .await?,
        Some(active_id)
    );
    assert_eq!(
        db::query!("SELECT default_telegram_session_id FROM storage_provider_preferences WHERE user_id={owner_id}")
            .scalar::<i64>()
            .await?,
        Some(active_id)
    );
    assert_eq!(
        db::query!("SELECT connection_id FROM protection_vault_envelopes WHERE user_id={owner_id}")
            .scalar::<i64>()
            .await?,
        Some(active_id)
    );

    // Source connection is NOT auto-deleted; now safe delete succeeds cleanly!
    app.delete(format!("/account/telegram-connections/{old_id}"))
        .acting_as(&owner)
        .await
        .assert_ok();

    Ok(())
}

#[laravel::test]
async fn consolidation_rejects_mismatched_account_active_uploads_dc_mismatch_and_sharing(
    app: Application,
) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let owner_id = i64::try_from(owner.id)?;

    let a = app
        .post("/account/telegram-connections")
        .acting_as(&owner)
        .json(json!({ "kind": "personal", "label": "A" }))
        .await;
    let a_id: i64 = a.json()["id"].as_str().unwrap().parse().unwrap();
    let b = app
        .post("/account/telegram-connections")
        .acting_as(&owner)
        .json(json!({ "kind": "personal", "label": "B" }))
        .await;
    let b_id: i64 = b.json()["id"].as_str().unwrap().parse().unwrap();

    db::query!(
        "UPDATE telegram_sessions SET state='invalidated', telegram_account_id=1001 WHERE id={a_id} AND user_id={owner_id}"
    )
    .update()
    .await?;
    db::query!(
        "UPDATE telegram_sessions SET state='authorized', telegram_account_id=1002, verified_home_dc=2, encrypted_snapshot='fixture' WHERE id={b_id} AND user_id={owner_id}"
    )
    .update()
    .await?;

    // Mismatched Telegram account IDs -> blocked & 409.
    let mismatch = app
        .get(format!(
            "/account/telegram-connections/{a_id}/consolidation-preview?target_session_id={b_id}"
        ))
        .acting_as(&owner)
        .await;
    assert_eq!(mismatch.json()["eligible"], false);
    app.post(format!("/account/telegram-connections/{a_id}/transfer-dependencies"))
        .acting_as(&owner)
        .json(json!({ "target_session_id": b_id.to_string(), "expected_account_id": "1001", "confirm": true }))
        .await
        .assert_status(409);

    // Align account IDs, then test active upload and DC mismatch.
    db::query!("UPDATE telegram_sessions SET telegram_account_id=1001 WHERE id={b_id}")
        .update()
        .await?;
    let active_tx = db::query!(
        "INSERT INTO upload_transfers (user_id, total_bytes, ingress_bytes, confirmed_bytes, part_size, part_count, window_width, state)
         VALUES ({owner_id}, 512, 0, 0, 512, 1, 1, 'queued') RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    db::query!(
        "INSERT INTO telegram_upload_bindings (transfer_id, user_id, session_id, account_id, dc_id, destination)
         VALUES ({active_tx}, {owner_id}, {a_id}, 1001, 4, 'saved_messages')"
    )
    .insert()
    .await?;
    let blockers = app
        .get(format!(
            "/account/telegram-connections/{a_id}/consolidation-preview?target_session_id={b_id}"
        ))
        .acting_as(&owner)
        .await
        .json()["blockers"]
        .as_array()
        .unwrap()
        .clone();
    assert!(blockers.iter().any(|v| v == "source_has_active_uploads"));
    assert!(blockers.iter().any(|v| v == "upload_binding_dc_mismatch"));

    // Sharing flag also blocks consolidation.
    db::query!("UPDATE telegram_sessions SET shared_enabled=TRUE WHERE id={a_id}")
        .update()
        .await?;
    let blockers2 = app
        .get(format!(
            "/account/telegram-connections/{a_id}/consolidation-preview?target_session_id={b_id}"
        ))
        .acting_as(&owner)
        .await
        .json()["blockers"]
        .as_array()
        .unwrap()
        .clone();
    assert!(blockers2.iter().any(|v| v == "source_has_active_sharing"));

    Ok(())
}

#[laravel::test]
async fn two_roxi_users_can_connect_same_telegram_account_with_isolated_data(app: Application) -> laravel::Result<()> {
    let user_a = User::factory().create().await?;
    let user_b = User::factory().create().await?;
    let a_id = i64::try_from(user_a.id)?;
    let b_id = i64::try_from(user_b.id)?;

    // User B already has Telegram bot-verification identity linked to 353112509.
    db::query!(
        "INSERT INTO account_telegram_identities (user_id, telegram_user_id, first_name, username)
         VALUES ({b_id}, 353112509, 'Morteza', 'm_jamasb')"
    )
    .insert()
    .await?;

    let conn_a_res = app
        .post("/account/telegram-connections")
        .acting_as(&user_a)
        .json(json!({ "kind": "personal", "label": "User A Telegram" }))
        .await;
    conn_a_res.assert_created();
    let conn_a: i64 = conn_a_res.json()["id"].as_str().unwrap().parse().unwrap();

    let conn_b_res = app
        .post("/account/telegram-connections")
        .acting_as(&user_b)
        .json(json!({ "kind": "personal", "label": "User B Telegram" }))
        .await;
    conn_b_res.assert_created();
    let conn_b: i64 = conn_b_res.json()["id"].as_str().unwrap().parse().unwrap();

    // Both distinct Roxi users authorize against the exact same Telegram account ID.
    db::query!(
        "UPDATE telegram_sessions
         SET state='authorized', telegram_account_id=353112509, verified_home_dc=4, encrypted_snapshot='fixture-a'
         WHERE id={conn_a} AND user_id={a_id}"
    )
    .update()
    .await?;
    db::query!(
        "UPDATE telegram_sessions
         SET state='authorized', telegram_account_id=353112509, verified_home_dc=4, encrypted_snapshot='fixture-b'
         WHERE id={conn_b} AND user_id={b_id}"
    )
    .update()
    .await?;

    // User A still cannot hold a second active connection with the same Telegram account.
    let dup_a_res = app
        .post("/account/telegram-connections")
        .acting_as(&user_a)
        .json(json!({ "kind": "personal", "label": "User A Duplicate" }))
        .await;
    dup_a_res.assert_created();
    let dup_a: i64 = dup_a_res.json()["id"].as_str().unwrap().parse().unwrap();
    let dup_err = db::query!(
        "UPDATE telegram_sessions
         SET state='authorized', telegram_account_id=353112509, verified_home_dc=4, encrypted_snapshot='fixture-dup'
         WHERE id={dup_a} AND user_id={a_id}"
    )
    .update()
    .await
    .expect_err("single user must not authorize duplicate Telegram account");
    assert!(
        dup_err
            .to_string()
            .contains("telegram_sessions_user_authorized_account_idx"),
        "unexpected error: {dup_err}"
    );

    // Seed isolated drives, indexed docs, media chats, tracks, playlists and files for the same channel/message.
    db::query!(
        "INSERT INTO telegram_drives (session_id, user_id, label, destination_kind, destination_chat_id, destination_title)
         VALUES ({conn_a}, {a_id}, 'Drive A', 'channel', -100999888777, 'Shared Channel'),
                ({conn_b}, {b_id}, 'Drive B', 'channel', -100999888777, 'Shared Channel')"
    )
    .insert()
    .await?;

    let doc_a = db::query!(
        "INSERT INTO telegram_chat_documents
         (user_id, session_id, peer_kind, external_chat_id, chat_title, message_id, document_id, filename, size_bytes)
         VALUES ({a_id}, {conn_a}, 'channel', '-100999888777', 'Shared Channel', 42, 7701, 'song.mp3', 1024)
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let doc_b = db::query!(
        "INSERT INTO telegram_chat_documents
         (user_id, session_id, peer_kind, external_chat_id, chat_title, message_id, document_id, filename, size_bytes)
         VALUES ({b_id}, {conn_b}, 'channel', '-100999888777', 'Shared Channel', 42, 7701, 'song.mp3', 1024)
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();

    let chat_a = db::query!(
        "INSERT INTO media_chats (user_id, session_id, peer_kind, external_chat_id, title)
         VALUES ({a_id}, {conn_a}, 'channel', '-100999888777', 'A Music')
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let chat_b = db::query!(
        "INSERT INTO media_chats (user_id, session_id, peer_kind, external_chat_id, title)
         VALUES ({b_id}, {conn_b}, 'channel', '-100999888777', 'B Music')
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    db::query!(
        "INSERT INTO media_tracks (user_id, source_kind, media_chat_id, external_message_id, telegram_document_id, track_identity, title)
         VALUES ({a_id}, 'chat', {chat_a}, 42, {doc_a}, 'chat:42:same', 'Track A'),
                ({b_id}, 'chat', {chat_b}, 42, {doc_b}, 'chat:42:same', 'Track B')"
    )
    .insert()
    .await?;

    let pl_a_res = app
        .post("/media/playlists")
        .acting_as(&user_a)
        .json(json!({ "name": "Playlist A" }))
        .await;
    pl_a_res.assert_created();
    let pl_b_res = app
        .post("/media/playlists")
        .acting_as(&user_b)
        .json(json!({ "name": "Playlist B" }))
        .await;
    pl_b_res.assert_created();
    let pl_b_id = pl_b_res.json()["id"].as_str().unwrap().to_owned();

    let tx_a = db::query!(
        "INSERT INTO upload_transfers
         (user_id, total_bytes, ingress_bytes, confirmed_bytes, part_size, part_count, window_width, state,
          publication_key, destination_key, source_digest, verified_digest, verified_bytes, destination_verified_at, file_identifier)
         VALUES ({a_id}, 10, 10, 10, 10, 1, 1, 'completed',
          'pub-iso-a', 'saved_messages', decode(repeat('aa', 32), 'hex'), decode(repeat('aa', 32), 'hex'), 10, clock_timestamp(), 'tg:iso-a')
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    let tx_b = db::query!(
        "INSERT INTO upload_transfers
         (user_id, total_bytes, ingress_bytes, confirmed_bytes, part_size, part_count, window_width, state,
          publication_key, destination_key, source_digest, verified_digest, verified_bytes, destination_verified_at, file_identifier)
         VALUES ({b_id}, 10, 10, 10, 10, 1, 1, 'completed',
          'pub-iso-b', 'saved_messages', decode(repeat('bb', 32), 'hex'), decode(repeat('bb', 32), 'hex'), 10, clock_timestamp(), 'tg:iso-b')
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    db::query!(
        "INSERT INTO telegram_upload_bindings (transfer_id, user_id, session_id, account_id, dc_id, destination)
         VALUES ({tx_a}, {a_id}, {conn_a}, 353112509, 4, 'saved_messages'),
                ({tx_b}, {b_id}, {conn_b}, 353112509, 4, 'saved_messages')"
    )
    .insert()
    .await?;
    db::query!(
        "INSERT INTO storage_objects (id, user_id, original_name, size_bytes, sha256, verified_at)
         SELECT id, user_id, CASE WHEN user_id = {a_id} THEN 'file-a.bin' ELSE 'file-b.bin' END,
                total_bytes, verified_digest, destination_verified_at
         FROM upload_transfers WHERE id IN ({tx_a}, {tx_b})"
    )
    .insert()
    .await?;
    db::query!(
        "INSERT INTO files (user_id, object_id, name)
         VALUES ({a_id}, {tx_a}, 'file-a.bin'),
                ({b_id}, {tx_b}, 'file-b.bin')"
    )
    .insert()
    .await?;

    // Verify strict isolation across connections, details, drives, playlists, tracks and files.
    let conns_a = app.get("/account/telegram-connections").acting_as(&user_a).await.text();
    assert!(conns_a.contains("User A Telegram") && !conns_a.contains("User B Telegram"));
    app.get(format!("/account/telegram-connections/{conn_b}/details"))
        .acting_as(&user_a)
        .await
        .assert_not_found();

    let drives_a = app.get("/account/telegram-drives").acting_as(&user_a).await.text();
    assert!(drives_a.contains("Drive A") && !drives_a.contains("Drive B"));

    let playlists_a = app.get("/media/playlists").acting_as(&user_a).await.text();
    assert!(playlists_a.contains("Playlist A") && !playlists_a.contains("Playlist B"));
    app.get(format!("/media/playlists/{pl_b_id}"))
        .acting_as(&user_a)
        .await
        .assert_not_found();

    let tracks_a = app.get("/media/tracks").acting_as(&user_a).await.text();
    assert!(tracks_a.contains("Track A") && !tracks_a.contains("Track B"));
    let tracks_b = app.get("/media/tracks").acting_as(&user_b).await.text();
    assert!(tracks_b.contains("Track B") && !tracks_b.contains("Track A"));

    let files_a = app.get("/files/verified").acting_as(&user_a).await.text();
    assert!(files_a.contains("file-a.bin") && !files_a.contains("file-b.bin"));
    let files_b = app.get("/files/verified").acting_as(&user_b).await.text();
    assert!(files_b.contains("file-b.bin") && !files_b.contains("file-a.bin"));

    Ok(())
}

#[laravel::test]
async fn delete_drive_resets_session_destination_and_purge_synced_index_requires_zero_uploads(
    app: Application,
) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let owner_id = i64::try_from(owner.id)?;

    let c1_res = app
        .post("/account/telegram-connections")
        .acting_as(&owner)
        .json(json!({ "kind": "personal", "label": "Stale Channel Conn" }))
        .await;
    c1_res.assert_created();
    let c1: i64 = c1_res.json()["id"].as_str().unwrap().parse().unwrap();

    // Update session destination to a channel and insert a matching drive.
    let ch_drive_id = db::query!(
        "INSERT INTO telegram_drives (session_id, user_id, label, destination_kind, destination_chat_id, destination_title)
         VALUES ({c1}, {owner_id}, 'Temp Channel', 'channel', -100555666777, 'Temp Channel')
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    db::query!(
        "UPDATE telegram_sessions
         SET destination_kind='channel', destination_chat_id=-100555666777, destination_title='Temp Channel', is_default=TRUE
         WHERE id={c1} AND user_id={owner_id}"
    )
    .update()
    .await?;

    // Delete all drives on c1; session destination must reset back to saved_messages.
    let c1_str = c1.to_string();
    let drive_ids = app
        .get("/account/telegram-drives")
        .acting_as(&owner)
        .await
        .json()
        .as_array()
        .unwrap()
        .iter()
        .filter(|d| d["session_id"].as_str() == Some(c1_str.as_str()))
        .map(|d| d["id"].as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    assert!(drive_ids.contains(&ch_drive_id.to_string()));
    for did in drive_ids {
        app.delete(format!("/account/telegram-drives/{did}"))
            .acting_as(&owner)
            .await
            .assert_ok();
    }
    let row = db::query!(
        "SELECT destination_kind, destination_chat_id, destination_title, is_default
         FROM telegram_sessions WHERE id={c1} AND user_id={owner_id}"
    )
    .select_one()
    .await?
    .unwrap();
    assert_eq!(row.try_get::<String>("destination_kind")?, "saved_messages");
    assert_eq!(row.try_get::<Option<i64>>("destination_chat_id")?, None);
    assert_eq!(row.try_get::<Option<String>>("destination_title")?, None);
    assert!(!row.try_get::<bool>("is_default")?);

    // Disconnected connection with ONLY indexed docs + media chat (0 upload bindings).
    db::query!(
        "UPDATE telegram_sessions SET state='invalidated', telegram_account_id=258696319 WHERE id={c1} AND user_id={owner_id}"
    )
    .update()
    .await?;
    db::query!(
        "INSERT INTO telegram_chat_documents
         (user_id, session_id, peer_kind, external_chat_id, chat_title, message_id, document_id, filename, size_bytes)
         VALUES ({owner_id}, {c1}, 'channel', '-100555666777', 'Choices', 1, 8801, 'track.mp3', 512)"
    )
    .insert()
    .await?;
    let chat_id = db::query!(
        "INSERT INTO media_chats (user_id, session_id, peer_kind, external_chat_id, title)
         VALUES ({owner_id}, {c1}, 'channel', '-100555666777', 'Choices')
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();

    let details = app
        .get(format!("/account/telegram-connections/{c1}/details"))
        .acting_as(&owner)
        .await;
    details.assert_ok();
    assert_eq!(details.json()["safe_delete"]["allowed"], false);
    assert_eq!(details.json()["safe_delete"]["purge_synced_index_allowed"], true);

    app.delete(format!("/account/telegram-connections/{c1}"))
        .acting_as(&owner)
        .await
        .assert_status(409);
    app.delete(format!("/account/telegram-connections/{c1}?purge_synced_index=true"))
        .acting_as(&owner)
        .await
        .assert_ok();
    let unlinked_session = db::query!("SELECT session_id FROM media_chats WHERE id={chat_id}")
        .select_one()
        .await?
        .unwrap()
        .try_get::<Option<i64>>("session_id")?;
    assert_eq!(unlinked_session, None);

    // Disconnected connection WITH an upload binding must still reject purge_synced_index=true.
    let c2_res = app
        .post("/account/telegram-connections")
        .acting_as(&owner)
        .json(json!({ "kind": "personal", "label": "Has Upload" }))
        .await;
    let c2: i64 = c2_res.json()["id"].as_str().unwrap().parse().unwrap();
    db::query!(
        "UPDATE telegram_sessions SET state='invalidated', telegram_account_id=258696320 WHERE id={c2} AND user_id={owner_id}"
    )
    .update()
    .await?;
    db::query!(
        "INSERT INTO telegram_chat_documents
         (user_id, session_id, peer_kind, external_chat_id, chat_title, message_id, document_id, filename, size_bytes)
         VALUES ({owner_id}, {c2}, 'channel', '-100555666778', 'Uploads', 2, 8802, 'doc.mp3', 512)"
    )
    .insert()
    .await?;
    let tx_id = db::query!(
        "INSERT INTO upload_transfers
         (user_id, total_bytes, ingress_bytes, confirmed_bytes, part_size, part_count, window_width, state,
          publication_key, destination_key, source_digest, verified_digest, verified_bytes, destination_verified_at, file_identifier)
         VALUES ({owner_id}, 512, 512, 512, 512, 1, 1, 'completed',
          'pub-purge-block-1', 'saved_messages', decode(repeat('cc', 32), 'hex'), decode(repeat('cc', 32), 'hex'), 512, clock_timestamp(), 'tg:purge-1')
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    db::query!(
        "INSERT INTO telegram_upload_bindings (transfer_id, user_id, session_id, account_id, dc_id, destination)
         VALUES ({tx_id}, {owner_id}, {c2}, 258696320, 4, 'saved_messages')"
    )
    .insert()
    .await?;

    let details2 = app
        .get(format!("/account/telegram-connections/{c2}/details"))
        .acting_as(&owner)
        .await;
    details2.assert_ok();
    assert_eq!(details2.json()["safe_delete"]["purge_synced_index_allowed"], false);
    app.delete(format!("/account/telegram-connections/{c2}?purge_synced_index=true"))
        .acting_as(&owner)
        .await
        .assert_status(409);

    Ok(())
}
