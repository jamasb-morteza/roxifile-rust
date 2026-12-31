use std::fs;
use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use grammers_client::session::Session;
use roxifile_mobile_core::ffi::{
    FfiBillingEntitlements, FfiDrive, FfiDriveKind, FfiFolder, FfiItem, FfiItemKind, FfiOfflineAssetKind, FfiPlatform,
    FfiPlaybackSyncAction, FfiPowerState, FfiProtectedMetadata, FfiRemoteSyncChange, FfiShareDeliveryContext,
    FfiShareDeliveryPath, FfiVaultContext, FfiVaultScope, FfiWorkload, MobileCoreHandle, MobileLanReceiverHandle,
    build_channel_reference_uri, calculate_mobile_creator_fee, evaluate_mobile_feature_gate, lan_detect_ip_hint,
    lan_send_file_direct, mobile_device_model, parse_channel_reference_uri, plan_four_path_share,
    resolve_mobile_billing_policy, validate_mobile_curator_handle, validate_proxy_route, vault_change_password,
    vault_create, vault_create_recovery_kit, vault_decrypt_file, vault_decrypt_file_path, vault_decrypt_metadata,
    vault_encrypt_file, vault_encrypt_file_path, vault_encrypt_metadata, vault_read_recovery_kit, vault_verify_unlock,
};
use roxifile_mobile_core::mtproto::{
    LocalHttpConnectBridge, MOBILE_DEVICE_MODEL, MOBILE_SESSION_FORMAT, MemoryKeystore, MobileProxyRoute,
    MobileSession, MobileSessionSnapshot, SealedFileKeystore, SessionKeystore, SessionSealKey, connection_params,
};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

fn sha256_hex(data: &[u8]) -> String {
    Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn sealed_file_keystore_enforces_mode_key_and_integrity() {
    let dir = tempfile::tempdir().expect("tempdir");
    let key = SessionSealKey::from_bytes([0x42u8; 32]);
    assert!(format!("{key:?}").contains("REDACTED"));

    let store = SealedFileKeystore::open(dir.path(), key).expect("open store");
    store
        .save_blob("tg_mobile_1", b"secret-session-bytes")
        .expect("save blob");
    assert_eq!(
        store.load_blob("tg_mobile_1").expect("load blob"),
        Some(b"secret-session-bytes".to_vec())
    );

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let entry = fs::read_dir(dir.path())
            .expect("read dir")
            .next()
            .expect("one file")
            .expect("dir entry");
        let mode = entry.metadata().expect("meta").permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }

    // Wrong wrapping key fails closed.
    let wrong_store =
        SealedFileKeystore::open(dir.path(), SessionSealKey::from_bytes([0x99u8; 32])).expect("wrong store");
    assert!(wrong_store.load_blob("tg_mobile_1").is_err());

    // Tampered file bytes fail closed.
    let entry_path = fs::read_dir(dir.path())
        .expect("read dir")
        .next()
        .expect("one file")
        .expect("dir entry")
        .path();
    let mut sealed = fs::read(&entry_path).expect("read sealed");
    sealed[14] ^= 0x01;
    fs::write(&entry_path, sealed).expect("write tampered");
    assert!(store.load_blob("tg_mobile_1").is_err());

    store.delete_blob("tg_mobile_1").expect("delete blob");
    assert!(!entry_path.exists());
    assert!(store.load_blob("tg_mobile_1").expect("after delete").is_none());
}

#[tokio::test]
async fn mobile_session_persists_and_blocks_foreign_or_web_snapshots() {
    let dir = tempfile::tempdir().expect("tempdir");
    let keystore: Arc<dyn SessionKeystore> = Arc::new(
        SealedFileKeystore::open(dir.path(), SessionSealKey::from_bytes([0x11u8; 32])).expect("open sealed keystore"),
    );

    let session = MobileSession::open("mobile_acct_1", keystore.clone()).expect("open session");
    let initial_dc = session.home_dc_id().expect("home dc");
    assert!(initial_dc > 0);
    session.set_home_dc_id(4).await.expect("set dc");

    // Reopening from the same sealed keystore preserves state.
    let reopened = MobileSession::open("mobile_acct_1", keystore.clone()).expect("reopen");
    assert_eq!(reopened.home_dc_id().expect("reopened dc"), 4);

    // AUTH_KEY_DUPLICATED structural fence: reject "RoxiFile Web" snapshot.
    let mem = Arc::new(MemoryKeystore::new());
    let web_snapshot = MobileSessionSnapshot {
        device_model: "RoxiFile Web".to_owned(),
        ..Default::default()
    };
    mem.save_blob("stolen_web", &serde_json::to_vec(&web_snapshot).expect("serialize web"))
        .expect("save web snapshot");
    let err = MobileSession::open("stolen_web", mem.clone())
        .err()
        .expect("must reject web session");
    assert!(err.to_string().contains("AUTH_KEY_DUPLICATED"));

    // Reject foreign snapshot format.
    let foreign = MobileSessionSnapshot {
        format: "foreign-format-v9".to_owned(),
        ..Default::default()
    };
    mem.save_blob("foreign_fmt", &serde_json::to_vec(&foreign).expect("serialize foreign"))
        .expect("save foreign");
    assert!(MobileSession::open("foreign_fmt", mem).is_err());

    // Local wipe clears persisted snapshot.
    reopened.wipe_local_keystore().expect("wipe");
    assert!(keystore.load_blob("mobile_acct_1").expect("load wiped").is_none());
}

#[test]
fn connection_params_and_proxy_route_parsing_and_redaction() {
    let direct = connection_params(None);
    assert_eq!(direct.device_model, MOBILE_DEVICE_MODEL);
    assert_eq!(direct.app_version, env!("CARGO_PKG_VERSION"));
    assert!(direct.proxy_url.is_none());

    let proxied = connection_params(Some("socks5://127.0.0.1:1080".to_owned()));
    assert_eq!(proxied.device_model, "RoxiFile Mobile");
    assert_eq!(proxied.proxy_url.as_deref(), Some("socks5://127.0.0.1:1080"));

    let socks = MobileProxyRoute::parse("socks5://alice:super-secret@proxy.example:1080").expect("parse socks5");
    assert!(!format!("{socks:?}").contains("super-secret"));
    assert_eq!(
        socks.to_socks5_url().as_deref(),
        Some("socks5://alice:super-secret@proxy.example:1080")
    );

    let socks5h = MobileProxyRoute::parse("socks5h://127.0.0.1:9050").expect("parse socks5h");
    assert_eq!(socks5h.to_socks5_url().as_deref(), Some("socks5://127.0.0.1:9050"));

    let http = MobileProxyRoute::parse("http://bob:top-secret@127.0.0.1:8080").expect("parse http");
    assert!(!format!("{http:?}").contains("top-secret"));
    assert!(http.to_socks5_url().is_none());

    assert!(MobileProxyRoute::parse("direct").is_err());
    assert!(MobileProxyRoute::parse("ftp://127.0.0.1:21").is_err());
    assert!(MobileProxyRoute::parse("socks5://127.0.0.1").is_err());
    assert!(MobileProxyRoute::parse("socks5://127.0.0.1:1080\r\nX").is_err());
}

#[tokio::test]
async fn local_http_connect_bridge_tunnels_authenticated_bidirectional_bytes() {
    // 1. Mock target echo server.
    let target_listener = TcpListener::bind("127.0.0.1:0").await.expect("bind target");
    let target_addr = target_listener.local_addr().expect("target addr");
    let target_task = tokio::spawn(async move {
        let (mut sock, _) = target_listener.accept().await.expect("accept target");
        let mut buf = [0u8; 64];
        let n = sock.read(&mut buf).await.expect("read target");
        sock.write_all(&buf[..n]).await.expect("echo target");
    });

    // 2. Mock HTTP CONNECT proxy requiring Basic auth bob:s3cr3t.
    let expected_auth = format!("Proxy-Authorization: Basic {}", STANDARD.encode(b"bob:s3cr3t"));
    let proxy_listener = TcpListener::bind("127.0.0.1:0").await.expect("bind proxy");
    let proxy_addr = proxy_listener.local_addr().expect("proxy addr");
    let proxy_task = tokio::spawn(async move {
        let (mut client, _) = proxy_listener.accept().await.expect("accept proxy");
        let mut req_buf = Vec::new();
        let mut byte = [0u8; 1];
        while !req_buf.ends_with(b"\r\n\r\n") {
            client.read_exact(&mut byte).await.expect("read header");
            req_buf.push(byte[0]);
        }
        let header = String::from_utf8_lossy(&req_buf);
        assert!(header.starts_with(&format!("CONNECT {target_addr} HTTP/1.1\r\n")));
        assert!(header.contains(&expected_auth));
        let mut target = TcpStream::connect(target_addr).await.expect("dial target");
        client
            .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
            .await
            .expect("send 200");
        let _ = tokio::io::copy_bidirectional(&mut client, &mut target).await;
    });

    // 3. Start LocalHttpConnectBridge & dial through its loopback SOCKS5 endpoint.
    let route = MobileProxyRoute::parse(&format!("http://bob:s3cr3t@{proxy_addr}")).expect("parse http proxy");
    let bridge = LocalHttpConnectBridge::start(&route).await.expect("start bridge");
    let mut socks = TcpStream::connect(bridge.local_addr()).await.expect("dial bridge");
    socks.write_all(&[0x05, 0x01, 0x00]).await.expect("greet");
    let mut greet_resp = [0u8; 2];
    socks.read_exact(&mut greet_resp).await.expect("greet resp");
    assert_eq!(greet_resp, [0x05, 0x00]);

    let ip = match target_addr.ip() {
        std::net::IpAddr::V4(v4) => v4.octets(),
        _ => panic!("expected ipv4 loopback"),
    };
    let port = target_addr.port().to_be_bytes();
    socks
        .write_all(&[0x05, 0x01, 0x00, 0x01, ip[0], ip[1], ip[2], ip[3], port[0], port[1]])
        .await
        .expect("connect req");
    let mut conn_resp = [0u8; 10];
    socks.read_exact(&mut conn_resp).await.expect("connect resp");
    assert_eq!(&conn_resp[..2], &[0x05, 0x00]);

    let payload = b"hello-over-socks5-http-connect";
    socks.write_all(payload).await.expect("write payload");
    let mut echoed = vec![0u8; payload.len()];
    socks.read_exact(&mut echoed).await.expect("read echo");
    assert_eq!(&echoed, payload);

    drop(bridge);
    let _ = tokio::join!(target_task, proxy_task);
}

#[test]
fn uniffi_mobile_core_handle_and_vault_exports_work_end_to_end() {
    assert_eq!(mobile_device_model(), MOBILE_DEVICE_MODEL);
    assert_eq!(MOBILE_SESSION_FORMAT, "roxifile-mobile-session-v1");

    let validated = validate_proxy_route("http://u:p@127.0.0.1:8080".to_owned()).expect("proxy");
    assert_eq!(validated.kind, "http_connect");
    assert!(validated.has_auth);

    let dir = tempfile::tempdir().expect("tempdir");
    let handle = MobileCoreHandle::open(dir.path().to_string_lossy().into_owned(), 1024 * 1024, FfiPlatform::Ios)
        .expect("open handle");

    handle
        .upsert_drive(FfiDrive {
            id: "d1".to_owned(),
            kind: FfiDriveKind::PersonalAccount,
            label: "Phone TG".to_owned(),
            session_label: MOBILE_DEVICE_MODEL.to_owned(),
            keystore_alias: "tg_phone_1".to_owned(),
            telegram_peer_id: Some("999".to_owned()),
            proxy_url: None,
            enabled: true,
            created_at_unix: 100,
            updated_at_unix: 100,
        })
        .expect("upsert drive");
    handle
        .upsert_folder(FfiFolder {
            id: "f1".to_owned(),
            drive_id: "d1".to_owned(),
            parent_id: None,
            name: "Audio".to_owned(),
            created_at_unix: 100,
            updated_at_unix: 100,
        })
        .expect("upsert folder");
    handle
        .upsert_item(FfiItem {
            id: "i1".to_owned(),
            drive_id: "d1".to_owned(),
            folder_id: Some("f1".to_owned()),
            kind: FfiItemKind::Audio,
            name: "Sunrise.mp3".to_owned(),
            mime_type: "audio/mpeg".to_owned(),
            size_bytes: 1234,
            sha256_hex: sha256_hex(b"Sunrise"),
            is_protected: false,
            protected_header_b64: None,
            protected_metadata_json: None,
            remote_locator_json: None,
            favorite: false,
            rating: None,
            play_count: 0,
            duration_secs: Some(180),
            artist: Some("Roxi".to_owned()),
            album: Some("Morning".to_owned()),
            captured_at_unix: None,
            created_at_unix: 100,
            updated_at_unix: 100,
            trashed_at_unix: None,
        })
        .expect("upsert item");
    handle
        .upsert_item(FfiItem {
            id: "i2".to_owned(),
            drive_id: "d1".to_owned(),
            folder_id: None,
            kind: FfiItemKind::File,
            name: "Sunrise-secret.roxif".to_owned(),
            mime_type: "application/x-roxifile-encrypted".to_owned(),
            size_bytes: 100,
            sha256_hex: sha256_hex(b"secret"),
            is_protected: true,
            protected_header_b64: Some("hdr".to_owned()),
            protected_metadata_json: Some("{}".to_owned()),
            remote_locator_json: None,
            favorite: false,
            rating: None,
            play_count: 0,
            duration_secs: None,
            artist: None,
            album: None,
            captured_at_unix: None,
            created_at_unix: 100,
            updated_at_unix: 100,
            trashed_at_unix: None,
        })
        .expect("upsert protected");

    assert_eq!(
        handle
            .search_items("sunrise".to_owned(), None, None)
            .expect("search")
            .len(),
        1
    );
    assert_eq!(
        handle.list_protected_items("d1".to_owned()).expect("protected").len(),
        1
    );

    handle
        .set_item_tags("i1".to_owned(), vec!["morning".to_owned()])
        .expect("tags");
    assert_eq!(
        handle.list_item_tags("i1".to_owned()).expect("list tags"),
        vec!["morning"]
    );
    assert_eq!(handle.record_item_play("i1".to_owned()).expect("play"), 1);

    // Rename, trash/restore, delete item, and delete folder.
    handle
        .rename_item("i1".to_owned(), "  Sunrise Renamed.mp3  ".to_owned())
        .expect("rename");
    assert_eq!(
        handle
            .get_item("i1".to_owned())
            .expect("get renamed")
            .expect("item")
            .name,
        "Sunrise Renamed.mp3"
    );
    assert!(handle.rename_item("i1".to_owned(), "   ".to_owned()).is_err());

    handle.set_item_trashed("i1".to_owned(), true).expect("trash");
    assert!(
        handle
            .list_items("d1".to_owned(), Some("f1".to_owned()), false)
            .expect("list excluding trashed")
            .is_empty()
    );
    assert!(
        handle
            .search_items("sunrise".to_owned(), None, None)
            .expect("search excluding trashed")
            .is_empty()
    );
    assert_eq!(
        handle
            .list_items("d1".to_owned(), Some("f1".to_owned()), true)
            .expect("list including trashed")
            .len(),
        1
    );
    handle.set_item_trashed("i1".to_owned(), false).expect("restore");
    assert_eq!(
        handle
            .list_items("d1".to_owned(), Some("f1".to_owned()), false)
            .expect("list restored")
            .len(),
        1
    );

    assert!(handle.delete_item("i2".to_owned()).expect("delete protected item"));
    assert!(
        handle
            .list_protected_items("d1".to_owned())
            .expect("no protected")
            .is_empty()
    );
    assert!(handle.delete_folder("f1".to_owned()).expect("delete folder"));
    assert!(
        handle
            .list_folders("d1".to_owned(), None)
            .expect("folders empty")
            .is_empty()
    );
    assert!(
        handle
            .get_item("i1".to_owned())
            .expect("get after folder delete")
            .expect("item kept with null folder")
            .folder_id
            .is_none()
    );

    let pl = handle
        .create_playlist("p1".to_owned(), "Morning".to_owned(), "".to_owned())
        .expect("playlist");
    handle
        .set_playlist_items(pl.id.clone(), vec!["i1".to_owned()])
        .expect("pl items");
    assert_eq!(handle.get_playlist_items(pl.id.clone()).expect("get pl items").len(), 1);
    assert!(handle.delete_playlist(pl.id).expect("delete playlist"));
    assert!(handle.list_playlists().expect("playlists empty").is_empty());
    handle
        .save_playback_state(Some("i1".to_owned()), 15_000, vec!["i1".to_owned()])
        .expect("save pb");
    assert_eq!(
        handle.load_playback_state().expect("load pb").expect("pb").position_ms,
        15_000
    );

    handle
        .save_server_link("https://example.org".to_owned(), "7".to_owned(), "tok_1".to_owned())
        .expect("link");
    assert!(handle.disconnect_server_link().expect("disconnect"));
    assert_eq!(handle.list_drives().expect("drives remain").len(), 1);

    let power = FfiPowerState {
        on_wifi: true,
        battery_percent: 100,
        charging: true,
        active_transfers: 0,
    };
    assert!(handle.check_workload(FfiWorkload::MeshBackgroundHost, power).is_err());
    assert_eq!(
        handle
            .recommended_wake_interval_secs(FfiPowerState {
                on_wifi: true,
                battery_percent: 55,
                charging: false,
                active_transfers: 0,
            })
            .expect("wake"),
        180
    );

    // Offline cache store & verify via local source file path.
    let src = dir.path().join("sample.bin");
    let data = vec![0x7au8; 64 * 1024];
    fs::write(&src, &data).expect("write src");
    handle
        .store_offline_file(
            "local".to_owned(),
            "track:1".to_owned(),
            FfiOfflineAssetKind::MusicTrack,
            sha256_hex(&data),
            data.len() as u64,
            true,
            src.to_string_lossy().into_owned(),
        )
        .expect("store offline");
    let verified_path = handle
        .verify_offline_file("local".to_owned(), "track:1".to_owned())
        .expect("verify offline");
    assert_eq!(fs::read(verified_path).expect("read cached"), data);
    assert_eq!(handle.cache_usage().expect("usage").pinned_bytes, data.len() as u64);
    assert_eq!(handle.reconcile_cache().expect("reconcile").removed_stale_rows, 0);

    // Top-level UniFFI Vault round-trip.
    let ctx = FfiVaultContext {
        user_id: 5,
        connection_id: 9,
        scope: FfiVaultScope::ManagedDrive,
    };
    let created = vault_create("strong-ffi-password".to_owned(), ctx).expect("create vault");
    let encrypted = vault_encrypt_file(
        created.envelope.clone(),
        "strong-ffi-password".to_owned(),
        ctx,
        false,
        b"mobile-vault-bytes".to_vec(),
    )
    .expect("encrypt file");
    let decrypted = vault_decrypt_file(
        created.envelope.clone(),
        created.recovery_secret.clone(),
        ctx,
        true,
        encrypted.ciphertext,
    )
    .expect("decrypt file");
    assert_eq!(decrypted, b"mobile-vault-bytes");

    let meta = FfiProtectedMetadata {
        name: "note.txt".to_owned(),
        mime: "text/plain".to_owned(),
        tags: vec!["private".to_owned()],
        description: "FFI note".to_owned(),
    };
    let meta_env = vault_encrypt_metadata(
        created.envelope.clone(),
        "strong-ffi-password".to_owned(),
        ctx,
        false,
        "id_1".to_owned(),
        meta.clone(),
    )
    .expect("encrypt meta");
    let decoded_meta = vault_decrypt_metadata(
        created.envelope.clone(),
        "strong-ffi-password".to_owned(),
        ctx,
        false,
        "id_1".to_owned(),
        meta_env,
    )
    .expect("decrypt meta");
    assert_eq!(decoded_meta.name, meta.name);
    assert_eq!(decoded_meta.tags, meta.tags);

    let rotated = vault_change_password(
        created.envelope,
        "strong-ffi-password".to_owned(),
        "rotated-ffi-password".to_owned(),
        ctx,
        false,
    )
    .expect("rotate");
    let kit = vault_create_recovery_kit(rotated, "rotated-ffi-password".to_owned(), ctx, false).expect("kit");
    let kit_json = serde_json::to_string(&serde_json::json!({
        "format": kit.format,
        "userId": kit.user_id,
        "connectionId": kit.connection_id,
        "scope": "managed_drive",
        "recoverySecret": kit.recovery_secret,
        "envelope": {
            "version": kit.envelope.version,
            "salt": kit.envelope.salt,
            "iterations": kit.envelope.iterations,
            "password": { "iv": kit.envelope.password.iv, "ciphertext": kit.envelope.password.ciphertext },
            "recovery": { "iv": kit.envelope.recovery.iv, "ciphertext": kit.envelope.recovery.ciphertext },
        }
    }))
    .expect("kit json");
    assert_eq!(
        vault_read_recovery_kit(kit_json, ctx).expect("read kit"),
        kit.recovery_secret
    );

    // Streaming file path Vault exports + verify_unlock + tampered cleanup.
    let vault_env = vault_create("stream-strong-pass!".to_owned(), ctx).expect("create stream vault");
    assert!(
        vault_verify_unlock(vault_env.envelope.clone(), "stream-strong-pass!".to_owned(), ctx, false,)
            .expect("unlock with password")
    );
    assert!(
        vault_verify_unlock(vault_env.envelope.clone(), vault_env.recovery_secret.clone(), ctx, true,)
            .expect("unlock with recovery")
    );
    assert!(vault_verify_unlock(vault_env.envelope.clone(), "wrong-pass-attempt!".to_owned(), ctx, false,).is_err());

    let plain_path = dir.path().join("plain-stream.bin");
    let enc_path = dir.path().join("enc-stream.roxif");
    let dec_path = dir.path().join("dec-stream.bin");
    let payload = vec![0x5au8; 1024 * 1024 + 37];
    fs::write(&plain_path, &payload).expect("write plain");
    let streamed = vault_encrypt_file_path(
        vault_env.envelope.clone(),
        "stream-strong-pass!".to_owned(),
        ctx,
        false,
        plain_path.to_string_lossy().into_owned(),
        enc_path.to_string_lossy().into_owned(),
    )
    .expect("encrypt file path");
    assert!(!streamed.header_b64.is_empty());
    assert_eq!(
        streamed.expected_sha256,
        sha256_hex(&fs::read(&enc_path).expect("read enc"))
    );
    assert_eq!(
        streamed.ciphertext_size_bytes,
        fs::metadata(&enc_path).expect("stat enc").len()
    );
    let dec_len = vault_decrypt_file_path(
        vault_env.envelope.clone(),
        vault_env.recovery_secret,
        ctx,
        true,
        enc_path.to_string_lossy().into_owned(),
        dec_path.to_string_lossy().into_owned(),
    )
    .expect("decrypt file path");
    assert_eq!(dec_len, payload.len() as u64);
    assert_eq!(fs::read(&dec_path).expect("read dec"), payload);

    // Tampered ciphertext removes partial output file.
    let mut tampered = fs::read(&enc_path).expect("read enc for tamper");
    if let Some(last) = tampered.last_mut() {
        *last ^= 0x01;
    }
    let bad_enc = dir.path().join("tampered.roxif");
    let bad_dec = dir.path().join("tampered-out.bin");
    fs::write(&bad_enc, tampered).expect("write tampered");
    assert!(
        vault_decrypt_file_path(
            vault_env.envelope,
            "stream-strong-pass!".to_owned(),
            ctx,
            false,
            bad_enc.to_string_lossy().into_owned(),
            bad_dec.to_string_lossy().into_owned(),
        )
        .is_err()
    );
    assert!(!bad_dec.exists());
}

#[test]
fn direct_lan_p2p_encrypted_transfer_roundtrip_and_bad_ticket_rejection() {
    assert!(!lan_detect_ip_hint().is_empty());

    let dir = tempfile::tempdir().expect("tempdir");
    let inbox_dir = dir.path().join("inbox");
    let source_dir = dir.path().join("source");
    fs::create_dir_all(&inbox_dir).expect("inbox");
    fs::create_dir_all(&source_dir).expect("source");

    let payload = vec![0x3du8; 192 * 1024 + 17];
    let expected_sha = sha256_hex(&payload);
    fs::write(source_dir.join("clip.bin"), &payload).expect("write source");

    let receiver =
        MobileLanReceiverHandle::start(inbox_dir.to_string_lossy().into_owned(), 0).expect("start lan receiver");
    let info = receiver.info();
    assert!(info.port > 0);
    assert!(info.transfer_id > 0);
    assert!(info.ticket_secret.len() >= 16);

    let loopback_addr = format!("127.0.0.1:{}", info.port);
    let outcome = lan_send_file_direct(
        loopback_addr.clone(),
        info.transfer_id,
        info.ticket_secret.clone(),
        source_dir.to_string_lossy().into_owned(),
        "clip.bin".to_owned(),
        "received-clip.bin".to_owned(),
        Some(expected_sha.clone()),
    )
    .expect("lan send ok");
    assert_eq!(outcome.bytes_transferred, payload.len() as u64);
    assert_eq!(outcome.sha256_hex, expected_sha);
    assert_eq!(
        fs::read(inbox_dir.join("received-clip.bin")).expect("read inbox"),
        payload
    );

    // Wrong ticket secret must fail closed.
    let bad = lan_send_file_direct(
        loopback_addr.clone(),
        info.transfer_id,
        "wrong_ticket_secret_value_123456".to_owned(),
        source_dir.to_string_lossy().into_owned(),
        "clip.bin".to_owned(),
        "evil.bin".to_owned(),
        Some(expected_sha),
    );
    assert!(bad.is_err());
    assert!(!inbox_dir.join("evil.bin").exists());

    receiver.stop();
    let after_stop = lan_send_file_direct(
        loopback_addr,
        info.transfer_id,
        info.ticket_secret,
        source_dir.to_string_lossy().into_owned(),
        "clip.bin".to_owned(),
        "after-stop.bin".to_owned(),
        None,
    );
    assert!(after_stop.is_err());
}

#[test]
fn four_path_sharing_planner_and_channel_uri_rules() {
    let base = FfiShareDeliveryContext {
        item_kind: FfiItemKind::Audio,
        size_bytes: 8_192,
        is_protected: false,
        has_public_channel_locator: true,
        has_local_cached_blob: true,
        server_connected: true,
        has_sharing_write_scope: true,
        has_cloud_bridge_available: true,
        has_web_session: true,
        recipient_offline_24x7: false,
        recipient_has_roxifile_app: true,
        platform: FfiPlatform::Android,
    };
    let p_channel = plan_four_path_share(base.clone());
    assert_eq!(p_channel.recommended, FfiShareDeliveryPath::ChannelReference);
    assert!(!p_channel.e2ee_preserved);
    assert!(p_channel.honest_scope_note.contains("Android Doze"));

    let mut cloud_ctx = base.clone();
    cloud_ctx.recipient_offline_24x7 = true;
    let p_cloud = plan_four_path_share(cloud_ctx);
    assert_eq!(p_cloud.recommended, FfiShareDeliveryPath::CloudShareBridge);
    assert!(
        p_cloud
            .options
            .iter()
            .find(|o| o.path == FfiShareDeliveryPath::CloudShareBridge)
            .unwrap()
            .requires_explicit_opt_in
    );

    let mut prot_ctx = base.clone();
    prot_ctx.is_protected = true;
    prot_ctx.platform = FfiPlatform::Ios;
    let p_prot = plan_four_path_share(prot_ctx);
    assert_eq!(p_prot.recommended, FfiShareDeliveryPath::DirectMeshP2p);
    assert!(p_prot.e2ee_preserved);
    assert!(p_prot.honest_scope_note.contains("foreground"));
    assert!(
        !p_prot
            .options
            .iter()
            .find(|o| o.path == FfiShareDeliveryPath::ChannelReference)
            .unwrap()
            .available
    );

    let uri =
        build_channel_reference_uri("@roximusic".to_owned(), 42, Some("Night Drive #1".to_owned())).expect("build uri");
    let parsed = parse_channel_reference_uri(uri).expect("parse uri");
    assert_eq!(parsed.peer, "@roximusic");
    assert_eq!(parsed.message_id, 42);
    assert_eq!(parsed.title.as_deref(), Some("Night Drive #1"));

    assert!(build_channel_reference_uri("bad peer!".to_owned(), 1, None).is_err());
    assert!(build_channel_reference_uri("@roxi".to_owned(), 0, None).is_err());
    assert!(parse_channel_reference_uri("https://example.com/nope".to_owned()).is_err());
    assert!(parse_channel_reference_uri("roxifile://channel?peer=@ok&msg=1#frag".to_owned()).is_err());
}

#[test]
fn cross_device_sync_delta_playback_reconcile_and_clean_disconnect() {
    let dir = tempfile::tempdir().expect("tempdir");
    let handle = MobileCoreHandle::open(
        dir.path().to_string_lossy().into_owned(),
        64 * 1024 * 1024,
        FfiPlatform::Android,
    )
    .expect("open core");

    // Seed standalone local drive so we verify disconnect preserves it.
    handle
        .upsert_drive(FfiDrive {
            id: "drv_local".to_owned(),
            kind: FfiDriveKind::LocalFolder,
            label: "Local Docs".to_owned(),
            session_label: "RoxiFile Mobile".to_owned(),
            keystore_alias: "alias_local".to_owned(),
            telegram_peer_id: None,
            proxy_url: None,
            enabled: true,
            created_at_unix: 100,
            updated_at_unix: 100,
        })
        .expect("seed drive");
    handle
        .save_server_link(
            "https://roxi.example.org".to_owned(),
            "u_1".to_owned(),
            "roxi_mode_b_api_token".to_owned(),
        )
        .expect("save link");

    let summary = handle
        .apply_remote_sync_delta(
            1_700_000_010,
            vec![
                FfiRemoteSyncChange {
                    remote_id: "file:10".to_owned(),
                    kind: "file".to_owned(),
                    parent_remote_id: None,
                    name: "report.pdf".to_owned(),
                    size_bytes: Some("4096".to_owned()),
                    sha256_hex: Some("aa".repeat(32)),
                    metadata_revision: Some("3".to_owned()),
                    trashed: false,
                    updated_at_unix: 1_700_000_005,
                },
                FfiRemoteSyncChange {
                    remote_id: "dir:2".to_owned(),
                    kind: "directory".to_owned(),
                    parent_remote_id: None,
                    name: "Archive".to_owned(),
                    size_bytes: None,
                    sha256_hex: None,
                    metadata_revision: None,
                    trashed: true,
                    updated_at_unix: 1_700_000_020,
                },
            ],
            "Pixel 9".to_owned(),
        )
        .expect("apply delta");
    assert_eq!(summary.applied_count, 2);
    assert_eq!(summary.next_cursor_unix, 1_700_000_020);
    assert_eq!(summary.mirror_total_count, 2);
    assert_eq!(
        handle.list_remote_catalog_mirror(false).expect("active mirror").len(),
        1
    );
    assert_eq!(handle.list_remote_catalog_mirror(true).expect("all mirror").len(), 2);

    // Adopt remote playback when remote revision advances and timestamp is newer.
    let adopted = handle
        .reconcile_playback_resume(
            Some("trk:remote:1".to_owned()),
            33_000,
            vec!["trk:remote:1".to_owned(), "trk:remote:2".to_owned()],
            2,
            2_000_000_000,
        )
        .expect("adopt remote");
    assert_eq!(adopted.action, FfiPlaybackSyncAction::AdoptedRemote);
    assert_eq!(adopted.revision, 2);
    let pb = handle.load_playback_state().expect("load pb").expect("some pb");
    assert_eq!(pb.current_item_id.as_deref(), Some("trk:remote:1"));
    assert_eq!(pb.position_ms, 33_000);

    // Local change with no newer remote revision recommends PushLocal.
    handle
        .save_playback_state(Some("trk:local:9".to_owned()), 9_000, vec!["trk:local:9".to_owned()])
        .expect("save local pb");
    let push = handle
        .reconcile_playback_resume(
            Some("trk:remote:1".to_owned()),
            33_000,
            vec!["trk:remote:1".to_owned()],
            2,
            2_000_000_000,
        )
        .expect("push local");
    assert_eq!(push.action, FfiPlaybackSyncAction::PushLocal);
    assert_eq!(push.current_item_id.as_deref(), Some("trk:local:9"));

    // Disconnect wipes server link + sync mirror/cursor while preserving local drives.
    assert!(handle.disconnect_server_link().expect("disconnect"));
    assert!(handle.load_server_link().expect("link after").is_none());
    assert!(
        handle
            .list_remote_catalog_mirror(true)
            .expect("mirror after")
            .is_empty()
    );
    assert_eq!(handle.load_sync_cursor().expect("cursor after").catalog_cursor_unix, 0);
    assert_eq!(handle.list_drives().expect("local drives intact").len(), 1);
}

#[test]
fn three_layer_on_device_mixes_and_pseudonymous_taste_signals_exclude_protected() {
    let dir = tempfile::tempdir().expect("tempdir");
    let handle = MobileCoreHandle::open(
        dir.path().to_string_lossy().into_owned(),
        64 * 1024 * 1024,
        FfiPlatform::Android,
    )
    .expect("open core");

    handle
        .upsert_drive(FfiDrive {
            id: "drv_music".to_owned(),
            kind: FfiDriveKind::LocalFolder,
            label: "Music".to_owned(),
            session_label: "RoxiFile Mobile".to_owned(),
            keystore_alias: "alias_music".to_owned(),
            telegram_peer_id: None,
            proxy_url: None,
            enabled: true,
            created_at_unix: 100,
            updated_at_unix: 100,
        })
        .expect("drive");

    let mk_audio = |id: &str, name: &str, artist: &str, fav: bool, rating: Option<u8>, prot: bool| FfiItem {
        id: id.to_owned(),
        drive_id: "drv_music".to_owned(),
        folder_id: None,
        kind: FfiItemKind::Audio,
        name: name.to_owned(),
        mime_type: if prot {
            "application/x-roxifile-encrypted".to_owned()
        } else {
            "audio/mpeg".to_owned()
        },
        size_bytes: 1_024,
        sha256_hex: "aa".repeat(32),
        is_protected: prot,
        protected_header_b64: None,
        protected_metadata_json: None,
        remote_locator_json: None,
        favorite: fav,
        rating,
        play_count: 0,
        duration_secs: Some(200),
        artist: Some(artist.to_owned()),
        album: None,
        captured_at_unix: None,
        created_at_unix: 100,
        updated_at_unix: 100,
        trashed_at_unix: None,
    };

    handle
        .upsert_item(mk_audio("t_fav", "Amber.mp3", "Tycho", true, Some(5), false))
        .expect("fav");
    handle
        .upsert_item(mk_audio("t_skip", "Noise.mp3", "Random", false, Some(2), false))
        .expect("skip");
    handle
        .upsert_item(mk_audio("t_prot", "secret.roxif", "Hidden", true, Some(5), true))
        .expect("prot");
    handle
        .set_item_tags("t_fav".to_owned(), vec!["Ambient".to_owned()])
        .expect("tag fav");
    handle
        .set_item_tags("t_prot".to_owned(), vec!["SecretTag".to_owned()])
        .expect("tag prot");

    for (id, name, mime, header, meta) in [
        ("hidden_header", "normal.mp3", "audio/mpeg", Some("header"), None),
        ("hidden_meta", "normal.mp3", "audio/mpeg", None, Some("{}")),
        ("hidden_ext", "audio.ROXIF", "audio/mpeg", None, None),
        (
            "hidden_mime",
            "normal.mp3",
            "application/x-roxifile-encrypted",
            None,
            None,
        ),
    ] {
        let mut item = mk_audio(id, name, "Private", true, Some(5), false);
        item.protected_header_b64 = header.map(String::from);
        item.protected_metadata_json = meta.map(String::from);
        item.mime_type = mime.to_owned();
        item.play_count = 10;
        handle.upsert_item(item).expect("register protected variant");
        assert!(handle.record_listening_event(id.into(), 200, Some(200), 12).is_err());
    }
    handle
        .upsert_item(mk_audio("unplayed", "Other.mp3", "Unplayed", false, None, false))
        .unwrap();
    handle
        .set_item_tags("t_fav".into(), vec!["Ambient".into(), "Private label".into()])
        .unwrap();
    assert!(handle.build_pseudonymous_taste_signals(20).unwrap().is_empty());
    let ev_done = handle
        .record_listening_event("t_fav".to_owned(), 170, Some(200), 21)
        .expect("done");
    assert!(ev_done.completed);
    assert!(!ev_done.skipped_early);

    let ev_skip = handle
        .record_listening_event("t_skip".to_owned(), 1, Some(200), 21)
        .expect("skip");
    assert!(!ev_skip.completed);
    assert!(ev_skip.skipped_early);

    let mixes = handle.compute_on_device_mixes(21, 10).expect("mixes");
    assert!(mixes.len() >= 2);
    let roxi_mix = mixes.iter().find(|m| m.kind == "roxi_mix").expect("roxi mix");
    assert_eq!(roxi_mix.tracks[0].item_id, "t_fav");
    assert!(!roxi_mix.tracks.iter().any(|t| t.item_id == "t_prot"));

    let signals = handle.build_pseudonymous_taste_signals(20).expect("signals");
    assert_eq!(signals.len(), 2);
    assert_eq!(ev_skip.total_plays, 0);
    assert_eq!(ev_done.total_plays, 1);
    assert_eq!(roxi_mix.tracks.len(), 3);
    assert_eq!(mixes[1].tracks[0].reason_code, "time_bucket_match");
    for label in ["Ambient", "Tycho"] {
        let key = roxifile_core::music::taste_fingerprint(label);
        let signal = signals.iter().find(|s| s.fingerprint_hex == key).unwrap();
        assert_eq!(signal.completion_ratio_bp, 10_000);
        assert_eq!(signal.play_weight, 1);
    }
    let partial = handle.record_listening_event("t_fav".into(), 3, Some(200), 22).unwrap();
    assert!(!partial.completed && !partial.skipped_early);
    assert_eq!(partial.total_plays, 2);
    assert_eq!(
        handle.build_pseudonymous_taste_signals(1).unwrap()[0].completion_ratio_bp,
        5000
    );
}

#[test]
fn billing_policy_and_entitlement_cache_reset_cleanly_on_disconnect() {
    let dir = tempfile::tempdir().expect("tempdir");
    let handle = MobileCoreHandle::open(
        dir.path().to_string_lossy().into_owned(),
        32 * 1024 * 1024,
        FfiPlatform::Android,
    )
    .expect("open core");

    let play_policy = resolve_mobile_billing_policy("iran".to_owned(), "google_play".to_owned());
    assert!(!play_policy.allows_external_web_checkout);
    assert_eq!(play_policy.allowed_rails, vec!["google_play_billing"]);
    assert!(play_policy.zero_privacy_penalty_guaranteed);

    let apk_ir = resolve_mobile_billing_policy("iran".to_owned(), "android_direct_apk".to_owned());
    assert!(apk_ir.allows_external_web_checkout);
    assert!(apk_ir.allowed_rails.contains(&"zarinpal".to_owned()));
    assert!(apk_ir.allowed_rails.contains(&"cafe_bazaar_iap".to_owned()));

    let initial = handle.load_cached_entitlements().expect("initial free");
    assert_eq!(initial.plan_tier, "free");
    assert!(initial.zero_privacy_penalty_guaranteed);

    handle
        .save_server_link(
            "https://example.test".to_owned(),
            "u1".to_owned(),
            "alias_mode_b".to_owned(),
        )
        .expect("link");
    handle
        .save_cached_entitlements(FfiBillingEntitlements {
            plan_tier: "plus_pro".to_owned(),
            subscription_status: Some("active".to_owned()),
            s3_edge_storage_bytes: 10 * 1024 * 1024 * 1024,
            ai_credits_balance: 500,
            music_pro_features: true,
            always_on_cloud_share_bridge: true,
            cross_device_sync: true,
            managed_wan_mesh_relay: true,
            workspaces_rbac_and_encrypted: false,
            hosted_ai_and_mcp: true,
            gates_enforced: true,
            zero_privacy_penalty_guaranteed: true,
            updated_at_unix: 1234,
        })
        .expect("save cache");

    let cached = handle.load_cached_entitlements().expect("load pro");
    assert_eq!(cached.plan_tier, "plus_pro");
    assert!(cached.music_pro_features);
    assert!(cached.hosted_ai_and_mcp);
    assert!(cached.gates_enforced);
    assert_eq!(cached.ai_credits_balance, 500);

    // Free Launch bypass vs Enforced mode via UniFFI export.
    let free_launch =
        evaluate_mobile_feature_gate(initial.clone(), "music_pro_features".to_owned()).expect("free launch decision");
    assert!(free_launch.allowed);
    assert!(!free_launch.enforced);
    assert_eq!(free_launch.reason_code, "free_launch_mode");

    let mut free_enforced = initial.clone();
    free_enforced.gates_enforced = true;
    let denied_music =
        evaluate_mobile_feature_gate(free_enforced.clone(), "music_pro_features".to_owned()).expect("denied music");
    assert!(!denied_music.allowed);
    assert!(denied_music.enforced);
    assert_eq!(denied_music.required_tier, "plus_pro");

    let mut free_with_credits = free_enforced;
    free_with_credits.ai_credits_balance = 3;
    let allowed_ai = evaluate_mobile_feature_gate(free_with_credits, "hosted_ai_and_mcp".to_owned())
        .expect("allowed ai via credits");
    assert!(allowed_ai.allowed);

    let pro_ai = evaluate_mobile_feature_gate(cached.clone(), "hosted_ai_and_mcp".to_owned()).expect("pro ai");
    assert!(pro_ai.allowed);
    let pro_ws =
        evaluate_mobile_feature_gate(cached, "workspaces_rbac_and_encrypted".to_owned()).expect("pro ws denied");
    assert!(!pro_ws.allowed);
    assert_eq!(pro_ws.required_tier, "workspaces");

    handle.disconnect_server_link().expect("disconnect");
    let after = handle.load_cached_entitlements().expect("after disconnect");
    assert_eq!(after.plan_tier, "free");
    assert!(!after.music_pro_features);
    assert!(!after.hosted_ai_and_mcp);
    assert!(!after.gates_enforced);
    assert!(after.zero_privacy_penalty_guaranteed);
}

#[test]
fn local_listening_wrapped_excludes_protected_and_renders_escaped_svg() {
    let dir = tempfile::tempdir().expect("tempdir");
    let handle = MobileCoreHandle::open(
        dir.path().to_string_lossy().into_owned(),
        32 * 1024 * 1024,
        FfiPlatform::Android,
    )
    .expect("open core");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("unix time")
        .as_secs() as i64;
    handle
        .upsert_drive(FfiDrive {
            id: "drv_wrap".to_owned(),
            kind: FfiDriveKind::LocalFolder,
            label: "Music".to_owned(),
            session_label: "RoxiFile Mobile".to_owned(),
            keystore_alias: "alias_wrap".to_owned(),
            telegram_peer_id: None,
            proxy_url: None,
            enabled: true,
            created_at_unix: now,
            updated_at_unix: now,
        })
        .expect("add drive");

    let pub_item = FfiItem {
        id: "wrap_pub".to_owned(),
        drive_id: "drv_wrap".to_owned(),
        folder_id: None,
        kind: FfiItemKind::Audio,
        name: "Evening <Set>.mp3".to_owned(),
        mime_type: "audio/mpeg".to_owned(),
        size_bytes: 512,
        sha256_hex: "b".repeat(64),
        is_protected: false,
        favorite: true,
        rating: Some(5),
        play_count: 0,
        duration_secs: Some(180),
        artist: Some("A & B <Band>".to_owned()),
        album: Some("Nights".to_owned()),
        captured_at_unix: Some(now),
        created_at_unix: now,
        updated_at_unix: now,
        trashed_at_unix: None,
        protected_header_b64: None,
        protected_metadata_json: None,
        remote_locator_json: None,
    };
    let mut sec_item = pub_item.clone();
    sec_item.id = "wrap_sec".to_owned();
    sec_item.name = "Hidden.roxif".to_owned();
    sec_item.artist = Some("SecretArtist".to_owned());
    sec_item.is_protected = true;

    handle.upsert_item(pub_item).expect("pub");
    handle.upsert_item(sec_item).expect("sec");
    handle
        .record_listening_event("wrap_pub".to_owned(), 170, Some(180), 21)
        .expect("evt pub");
    // Protected items are already refused at listening-event ingestion time (defense in depth).
    assert!(
        handle
            .record_listening_event("wrap_sec".to_owned(), 170, Some(180), 21)
            .is_err()
    );

    // Compute current UTC year/month from `now`.
    let days = now.div_euclid(86_400) + 719_468;
    let era = if days >= 0 { days } else { days - 146_096 } / 146_097;
    let doe = (days - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let cur_year = (if m <= 2 { y + 1 } else { y }) as i32;
    let cur_month = m as u32;

    let wrapped = handle
        .compute_listening_wrapped("monthly".to_owned(), cur_year, Some(cur_month), "en".to_owned())
        .expect("wrapped");
    assert_eq!(wrapped.total_plays, 1);
    assert_eq!(wrapped.unique_tracks, 1);
    assert_eq!(wrapped.excluded_protected_count, 0);
    assert_eq!(wrapped.completion_rate_pct, 100);
    assert_eq!(wrapped.peak_hour_utc, Some(21));
    assert!(!wrapped.card_svg.contains("SecretArtist"));
    assert!(!wrapped.card_svg.contains("Hidden.roxif"));
    assert!(wrapped.card_svg.contains("A &amp; B &lt;Band&gt;"));
    assert!(wrapped.card_svg.contains("Evening &lt;Set&gt;.mp3"));
}

#[test]
fn creator_fee_breakdown_and_curator_handle_validation_work_via_ffi() {
    let pack = calculate_mobile_creator_fee("creator_file_pack".to_owned(), 1_000_000).expect("pack fee");
    assert_eq!(pack.fee_bps, 750);
    assert_eq!(pack.platform_fee_minor, 75_000);
    assert_eq!(pack.creator_net_minor, 925_000);

    let tip = calculate_mobile_creator_fee("tip".to_owned(), 1_000).expect("tip fee");
    assert_eq!(tip.fee_bps, 1200);
    assert_eq!(tip.platform_fee_minor, 120);
    assert_eq!(tip.creator_net_minor, 880);

    assert!(calculate_mobile_creator_fee("unknown".to_owned(), 100).is_err());
    assert_eq!(
        validate_mobile_curator_handle("Nima_Beats".to_owned()).expect("valid handle"),
        "nima_beats"
    );
    assert!(validate_mobile_curator_handle("admin".to_owned()).is_err());
}
