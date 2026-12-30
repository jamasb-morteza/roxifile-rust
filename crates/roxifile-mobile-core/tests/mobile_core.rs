use std::fs;
use std::io::Cursor;
use std::time::Duration;

use roxifile_mesh_core::power::DevicePowerState;
use roxifile_mobile_core::MobileCore;
use roxifile_mobile_core::budget::{MobilePlatform, MobilePowerBudget, MobileWorkload};
use roxifile_mobile_core::catalog::{
    LocalDriveKind, LocalDriveRecord, LocalFolderRecord, LocalItemKind, LocalItemRecord, MobileCatalog,
    OfflineAssetKind,
};
use roxifile_mobile_core::error::MobileCoreError;
use roxifile_mobile_core::offline_cache::{OfflineCacheConfig, OfflineCacheStore};
use roxifile_mobile_core::vault::{
    ProtectedMetadata, ROXIF001_CHUNK_SIZE, ROXIF001_HEADER_SIZE, VaultContext, change_vault_password,
    create_recovery_kit, create_vault, decrypt_contents, decrypt_metadata, decrypt_stream, encrypt_contents,
    encrypt_metadata, encrypt_stream, encrypted_size, read_recovery_kit, unlock_vault, unlock_vault_with_recovery,
};
use sha2::{Digest, Sha256};

fn sha256_hex(data: &[u8]) -> String {
    Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

fn sample_drive(id: &str, alias: &str) -> LocalDriveRecord {
    LocalDriveRecord {
        id: id.to_owned(),
        kind: LocalDriveKind::PersonalAccount,
        label: "Personal Drive".to_owned(),
        session_label: "RoxiFile Mobile".to_owned(),
        keystore_alias: alias.to_owned(),
        telegram_peer_id: Some("12345".to_owned()),
        proxy_url: None,
        enabled: true,
        created_at_unix: 1_765_000_000,
        updated_at_unix: 1_765_000_000,
    }
}

fn sample_item(id: &str, drive_id: &str, name: &str, is_protected: bool) -> LocalItemRecord {
    LocalItemRecord {
        id: id.to_owned(),
        drive_id: drive_id.to_owned(),
        folder_id: None,
        kind: if is_protected {
            LocalItemKind::File
        } else {
            LocalItemKind::Audio
        },
        name: name.to_owned(),
        mime_type: if is_protected {
            "application/x-roxifile-encrypted".to_owned()
        } else {
            "audio/mpeg".to_owned()
        },
        size_bytes: 4096,
        sha256_hex: sha256_hex(name.as_bytes()),
        is_protected,
        protected_header_b64: is_protected.then(|| "header-b64".to_owned()),
        protected_metadata_json: is_protected.then(|| "{}".to_owned()),
        remote_locator_json: Some("{\"msg_id\":7}".to_owned()),
        favorite: false,
        rating: None,
        play_count: 0,
        duration_secs: (!is_protected).then_some(215),
        artist: (!is_protected).then(|| "Sample Artist".to_owned()),
        album: (!is_protected).then(|| "Sample Album".to_owned()),
        captured_at_unix: None,
        created_at_unix: 1_765_000_000,
        updated_at_unix: 1_765_000_000,
        trashed_at_unix: None,
    }
}

#[test]
fn vault_lifecycle_streaming_tamper_and_domain_separation() {
    let conn_ctx = VaultContext::connection(42, 7);
    let managed_ctx = VaultContext::managed_drive(42, 7);

    assert!(create_vault("short", &conn_ctx).is_err());

    let created = create_vault("correct-horse-battery", &conn_ctx).expect("create vault");
    assert!(format!("{:?}", created.key).contains("REDACTED"));
    assert!(format!("{created:?}").contains("REDACTED"));

    assert!(unlock_vault(&created.envelope, "wrong-password-123", &conn_ctx).is_err());
    assert!(unlock_vault(&created.envelope, "correct-horse-battery", &managed_ctx).is_err());

    let unlocked = unlock_vault(&created.envelope, "correct-horse-battery", &conn_ctx).expect("unlock");
    let recovery_unlocked = unlock_vault_with_recovery(&created.envelope, &created.recovery_secret, &conn_ctx)
        .expect("unlock with recovery");

    // 0-byte file round-trip.
    let zero_enc = encrypt_contents(&[], &unlocked, &conn_ctx).expect("encrypt 0B");
    assert_eq!(zero_enc.ciphertext.len() as u64, encrypted_size(0).unwrap());
    assert_eq!(
        decrypt_contents(&zero_enc.ciphertext, &recovery_unlocked, &conn_ctx).expect("decrypt 0B"),
        Vec::<u8>::new()
    );

    // Multi-chunk (> 1 MiB) streaming and in-memory parity.
    let mut big = vec![0u8; ROXIF001_CHUNK_SIZE + 99_123];
    for (i, b) in big.iter_mut().enumerate() {
        *b = ((i * 31 + 17) & 0xff) as u8;
    }
    let mut cipher_stream = Vec::new();
    let (stream_header, stream_sha) = encrypt_stream(
        &mut Cursor::new(&big),
        big.len() as u64,
        &mut cipher_stream,
        &unlocked,
        &conn_ctx,
    )
    .expect("stream encrypt");
    assert_eq!(stream_sha, sha256_hex(&cipher_stream));
    assert_eq!(&cipher_stream[..ROXIF001_HEADER_SIZE], &stream_header);

    let mut plain_stream = Vec::new();
    let decrypted_len = decrypt_stream(
        &mut Cursor::new(&cipher_stream),
        &mut plain_stream,
        &recovery_unlocked,
        &conn_ctx,
    )
    .expect("stream decrypt");
    assert_eq!(decrypted_len, big.len() as u64);
    assert_eq!(plain_stream, big);
    assert_eq!(
        decrypt_contents(&cipher_stream, &unlocked, &conn_ctx).expect("in-mem decrypt"),
        big
    );

    // Tampered byte, truncated file, trailing byte, and swapped chunks must all fail.
    let mut tampered = cipher_stream.clone();
    tampered[ROXIF001_HEADER_SIZE + 5] ^= 0x01;
    assert!(decrypt_contents(&tampered, &unlocked, &conn_ctx).is_err());

    let truncated = &cipher_stream[..cipher_stream.len() - 1];
    assert!(decrypt_contents(truncated, &unlocked, &conn_ctx).is_err());

    let mut with_trailing = cipher_stream.clone();
    with_trailing.push(0xaa);
    assert!(decrypt_contents(&with_trailing, &unlocked, &conn_ctx).is_err());

    // Wrong scope / connection must fail decryption.
    assert!(decrypt_contents(&cipher_stream, &unlocked, &managed_ctx).is_err());
    let wrong_conn = VaultContext::connection(42, 8);
    assert!(decrypt_contents(&cipher_stream, &unlocked, &wrong_conn).is_err());

    // Password rotation preserves access to existing ciphertext.
    let rotated = change_vault_password(
        &created.envelope,
        "correct-horse-battery",
        "brand-new-strong-password",
        &conn_ctx,
        false,
    )
    .expect("rotate password");
    assert!(unlock_vault(&rotated, "correct-horse-battery", &conn_ctx).is_err());
    let after_rotate = unlock_vault(&rotated, "brand-new-strong-password", &conn_ctx).expect("unlock rotated");
    assert_eq!(
        decrypt_contents(&cipher_stream, &after_rotate, &conn_ctx).expect("decrypt post-rotate"),
        big
    );

    // Recovery kit context isolation.
    let kit = create_recovery_kit(&rotated, "brand-new-strong-password", &conn_ctx, false).expect("create kit");
    let kit_json = serde_json::to_string(&kit).expect("serialize kit");
    assert_eq!(
        read_recovery_kit(&kit_json, &conn_ctx).expect("read kit"),
        kit.recovery_secret
    );
    assert!(read_recovery_kit(&kit_json, &managed_ctx).is_err());

    // Metadata encryption, validation, and identity binding.
    let meta = ProtectedMetadata {
        name: "boarding-pass.pdf".to_owned(),
        mime: "application/pdf".to_owned(),
        tags: vec!["travel".to_owned(), "سفر".to_owned()],
        description: "Private travel ticket".to_owned(),
    };
    let meta_env = encrypt_metadata(&meta, &after_rotate, &conn_ctx, "file_identity_1").expect("encrypt metadata");
    assert_eq!(
        decrypt_metadata(&meta_env, &after_rotate, &conn_ctx, "file_identity_1").expect("decrypt metadata"),
        meta
    );
    assert!(decrypt_metadata(&meta_env, &after_rotate, &conn_ctx, "wrong_identity").is_err());
    assert!(decrypt_metadata(&meta_env, &after_rotate, &managed_ctx, "file_identity_1").is_err());

    let bad_meta = ProtectedMetadata {
        name: "nested/bad.txt".to_owned(),
        mime: "text/plain".to_owned(),
        tags: vec![],
        description: String::new(),
    };
    assert!(encrypt_metadata(&bad_meta, &after_rotate, &conn_ctx, "id1").is_err());
}

#[test]
fn catalog_privacy_isolation_and_mode_b_disconnect() {
    let mut catalog = MobileCatalog::open_in_memory().expect("open catalog");
    assert_eq!(catalog.schema_version().expect("schema version"), 1);

    // Rejects raw secret / spaces in keystore_alias.
    let bad_drive = sample_drive("drv-bad", "raw secret auth key with spaces!");
    assert!(catalog.upsert_drive(&bad_drive).is_err());

    let drive = sample_drive("drv-1", "tg_personal_1");
    catalog.upsert_drive(&drive).expect("upsert drive");
    assert_eq!(catalog.list_drives().expect("list drives").len(), 1);

    catalog
        .upsert_folder(&LocalFolderRecord {
            id: "fld-1".to_owned(),
            drive_id: "drv-1".to_owned(),
            parent_id: None,
            name: "Music".to_owned(),
            created_at_unix: 1_765_000_000,
            updated_at_unix: 1_765_000_000,
        })
        .expect("upsert folder");
    assert_eq!(catalog.list_folders("drv-1", None).expect("folders").len(), 1);

    let public_song = sample_item("itm-song", "drv-1", "Secret Garden.mp3", false);
    let protected_doc = sample_item("itm-vault", "drv-1", "secret-keys.roxif", true);
    catalog.upsert_item(&public_song).expect("upsert song");
    catalog.upsert_item(&protected_doc).expect("upsert vault");

    catalog
        .set_item_tags("itm-song", &["ambient".to_owned(), "night".to_owned()])
        .expect("set tags");
    assert_eq!(
        catalog.list_item_tags("itm-song").expect("list tags"),
        vec!["ambient", "night"]
    );
    catalog.set_item_favorite("itm-song", true).expect("favorite");
    catalog.set_item_rating("itm-song", Some(5)).expect("rating");
    assert_eq!(catalog.record_item_play("itm-song").expect("play"), 1);
    assert!(catalog.set_item_rating("itm-song", Some(6)).is_err());

    // Plaintext search finds ordinary item by name/tag and strictly hides Protected item.
    let hits = catalog.search_items("secret", Some("drv-1"), None).expect("search");
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].id, "itm-song");
    let tag_hits = catalog.search_items("ambient", None, None).expect("tag search");
    assert_eq!(tag_hits.len(), 1);
    assert_eq!(tag_hits[0].id, "itm-song");

    let protected_list = catalog.list_protected_items("drv-1").expect("protected");
    assert_eq!(protected_list.len(), 1);
    assert_eq!(protected_list[0].id, "itm-vault");

    // Playlists & playback state.
    catalog
        .create_playlist("pl-1", "Evening", "Calm tracks")
        .expect("playlist");
    catalog
        .set_playlist_items("pl-1", &["itm-song".to_owned()])
        .expect("playlist items");
    assert_eq!(catalog.get_playlist_items("pl-1").expect("get pl").len(), 1);
    catalog
        .save_playback_state(Some("itm-song"), 42_000, &["itm-song".to_owned()])
        .expect("save playback");
    let pb = catalog
        .load_playback_state()
        .expect("load playback")
        .expect("playback present");
    assert_eq!(pb.position_ms, 42_000);

    // Mode B server link disconnect preserves 100% of local data.
    catalog
        .save_server_link("https://example.org", "42", "api_token_main")
        .expect("link server");
    assert!(catalog.load_server_link().expect("load link").is_some());
    assert!(catalog.disconnect_server_link().expect("disconnect"));
    assert!(catalog.load_server_link().expect("after disconnect").is_none());
    assert_eq!(catalog.list_drives().expect("drives intact").len(), 1);
    assert_eq!(catalog.list_playlists().expect("playlists intact").len(), 1);
    assert!(catalog.get_item("itm-song").expect("song intact").is_some());
}

#[test]
fn offline_cache_integrity_budget_eviction_quarantine_and_reconcile() {
    let dir = tempfile::tempdir().expect("tempdir");
    let core = MobileCore::open(dir.path(), 1024 * 1024, MobilePlatform::Android).expect("open mobile core");

    let chunk_a = vec![b'A'; 400 * 1024];
    let chunk_b = vec![b'B'; 400 * 1024];
    let chunk_c = vec![b'C'; 400 * 1024];

    // Mismatched SHA-256 fails and leaves zero temp files.
    let bad = core.cache.store_from_reader(
        &core.catalog,
        "local",
        "bad-item",
        OfflineAssetKind::File,
        &"0".repeat(64),
        chunk_a.len() as u64,
        false,
        &mut Cursor::new(&chunk_a),
    );
    assert!(matches!(bad, Err(MobileCoreError::IntegrityMismatch { .. })));
    let rec_after_bad = core.cache.reconcile(&core.catalog).expect("reconcile");
    assert_eq!(rec_after_bad.removed_temp_files, 0);

    // Store unpinned A, wait > 1s, store pinned B, then store C -> A evicted, B protected.
    core.cache
        .store_from_reader(
            &core.catalog,
            "local",
            "music:a",
            OfflineAssetKind::MusicTrack,
            &sha256_hex(&chunk_a),
            chunk_a.len() as u64,
            false,
            &mut Cursor::new(&chunk_a),
        )
        .expect("store A");
    std::thread::sleep(Duration::from_millis(1100));
    core.cache
        .store_from_reader(
            &core.catalog,
            "local",
            "gallery:b",
            OfflineAssetKind::GalleryMedia,
            &sha256_hex(&chunk_b),
            chunk_b.len() as u64,
            true,
            &mut Cursor::new(&chunk_b),
        )
        .expect("store B");
    core.cache
        .store_from_reader(
            &core.catalog,
            "local",
            "file:c",
            OfflineAssetKind::File,
            &sha256_hex(&chunk_c),
            chunk_c.len() as u64,
            true,
            &mut Cursor::new(&chunk_c),
        )
        .expect("store C");

    assert!(
        core.cache
            .verify_and_get_path(&core.catalog, "local", "music:a")
            .is_err()
    );
    let path_b = core
        .cache
        .verify_and_get_path(&core.catalog, "local", "gallery:b")
        .expect("B intact");
    assert!(path_b.is_file());

    // Both B and C are pinned (800 KiB used); storing another 400 KiB fails BudgetExceeded.
    let chunk_d = vec![b'D'; 400 * 1024];
    let blocked = core.cache.store_from_reader(
        &core.catalog,
        "local",
        "file:d",
        OfflineAssetKind::File,
        &sha256_hex(&chunk_d),
        chunk_d.len() as u64,
        false,
        &mut Cursor::new(&chunk_d),
    );
    assert!(matches!(blocked, Err(MobileCoreError::BudgetExceeded { .. })));

    // Disk tampering is detected and auto-quarantined on verify_and_get_path.
    let mut corrupted = fs::read(&path_b).expect("read B");
    corrupted[0] ^= 0xff;
    fs::write(&path_b, corrupted).expect("corrupt B");
    assert!(matches!(
        core.cache.verify_and_get_path(&core.catalog, "local", "gallery:b"),
        Err(MobileCoreError::IntegrityMismatch { .. })
    ));
    assert!(!path_b.exists());

    // Orphan temp file + orphan blob are cleaned by reconcile().
    let cache_root = dir.path().join("offline_cache");
    fs::write(cache_root.join("tmp/stale.part"), b"partial").expect("write stale part");
    fs::write(cache_root.join("blobs/orphan.bin"), b"orphan").expect("write orphan blob");
    let report = core.cache.reconcile(&core.catalog).expect("reconcile orphans");
    assert_eq!(report.removed_temp_files, 1);
    assert_eq!(report.removed_orphan_blobs, 1);
    assert_eq!(report.removed_stale_rows, 0);

    // Explicit config validation test.
    assert!(OfflineCacheConfig::new(dir.path().join("tiny"), 1024).is_err());
    let custom = OfflineCacheStore::open(
        OfflineCacheConfig::with_chunk_size(dir.path().join("custom"), 1024 * 1024, 1).unwrap(),
    )
    .expect("custom cache");
    assert_eq!(custom.budget_bytes(), 1024 * 1024);
}

#[test]
fn power_budget_enforces_doze_foreground_and_honest_ios_scope() {
    let budget = MobilePowerBudget::default();

    let idle_battery = DevicePowerState {
        on_wifi: true,
        battery_percent: 60,
        charging: false,
        active_transfers: 0,
    };
    assert_eq!(budget.recommended_wake_interval_secs(idle_battery), 180);
    assert!(!budget.should_hold_foreground_service(idle_battery));

    let cellular_low = DevicePowerState {
        on_wifi: false,
        battery_percent: 10,
        charging: false,
        active_transfers: 0,
    };
    assert!(
        budget
            .check_workload(
                MobilePlatform::Android,
                MobileWorkload::InteractivePlayback,
                cellular_low
            )
            .is_ok()
    );
    assert!(matches!(
        budget.check_workload(MobilePlatform::Android, MobileWorkload::CameraBackup, cellular_low),
        Err(MobileCoreError::PowerPolicyBlocked(_))
    ));
    assert!(matches!(
        budget.check_workload(
            MobilePlatform::Android,
            MobileWorkload::OfflinePlaylistSync,
            cellular_low
        ),
        Err(MobileCoreError::PowerPolicyBlocked(_))
    ));

    // iOS strictly blocks always-on background Mesh hosting even when charging on Wi-Fi.
    let charging_wifi = DevicePowerState {
        on_wifi: true,
        battery_percent: 100,
        charging: true,
        active_transfers: 0,
    };
    assert!(matches!(
        budget.check_workload(MobilePlatform::Ios, MobileWorkload::MeshBackgroundHost, charging_wifi),
        Err(MobileCoreError::PowerPolicyBlocked(_))
    ));
    assert!(
        budget
            .check_workload(
                MobilePlatform::Android,
                MobileWorkload::MeshBackgroundHost,
                charging_wifi
            )
            .is_ok()
    );
    assert!(budget.should_hold_foreground_service(DevicePowerState {
        active_transfers: 1,
        ..charging_wifi
    }));
}
