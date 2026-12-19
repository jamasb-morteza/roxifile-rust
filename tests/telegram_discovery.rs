use app::domains::media::{actions::library as media_library, dto::library::UpsertMediaChatInput};
use app::domains::telegram::{
    actions::discovery::{
        DocumentRange, list_session_dialogs_with_backend, list_session_messages_with_backend,
        refresh_document_reference_with_backend, stream_document_range_with_backend,
    },
    dto::discovery::{
        DialogListPage, DiscoveredDialog, DiscoveredDocument, ListDialogsQuery, ListMessagesQuery,
        RawDiscoveredMessage, RawDocumentLocator,
    },
    services::discovery::{DiscoveryError, RefreshedDocumentRef, ScannedMessagesPage, TelegramDiscoveryBackend},
};
use app::models::User;
use laravel::{db, testing::prelude::*};
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

async fn create_authorized_session(user_id: i64, account_id: i64, home_dc: i32) -> laravel::Result<i64> {
    let label = format!("Session {account_id}");
    let session_id = db::query!(
        "INSERT INTO telegram_sessions (user_id, kind, state, label, is_default, destination_kind, telegram_account_id, verified_home_dc, encrypted_snapshot)
         VALUES ({user_id}, 'personal', 'authorized', {label}, true, 'saved_messages', {account_id}, {home_dc}, 'fixture')
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    Ok(session_id)
}

#[derive(Clone, Default)]
struct MockTelegramBackend {
    dialogs: Vec<DiscoveredDialog>,
    messages: Arc<std::sync::Mutex<Vec<RawDiscoveredMessage>>>,
    payload: Arc<Vec<u8>>,
    stale_ref: Vec<u8>,
    fresh_ref: Vec<u8>,
    override_refresh_doc_id: Option<i64>,
    always_expire: bool,
    fail_chat_ids: Vec<String>,
    refresh_calls: Arc<AtomicUsize>,
    read_calls: Arc<AtomicUsize>,
}

impl TelegramDiscoveryBackend for MockTelegramBackend {
    async fn list_dialogs(
        &self,
        limit: usize,
        offset: usize,
        kind_filter: Option<&str>,
        query: Option<&str>,
        exact: bool,
    ) -> Result<DialogListPage, DiscoveryError> {
        let needle = query.map(str::trim).filter(|v| !v.is_empty()).map(str::to_lowercase);
        let needle_no_at = needle
            .as_deref()
            .map(|n| n.trim_start_matches('@'))
            .filter(|n| !n.is_empty());
        let filtered: Vec<_> = self
            .dialogs
            .iter()
            .filter(|d| kind_filter.is_none_or(|k| d.peer_kind == k))
            .filter(|d| {
                if exact {
                    return needle_no_at
                        .is_some_and(|n| d.username.as_deref().is_some_and(|u| u.eq_ignore_ascii_case(n)));
                }
                let Some(raw_needle) = needle.as_deref() else {
                    return true;
                };
                let title = d.title.to_lowercase();
                title.contains(raw_needle)
                    || needle_no_at.is_some_and(|n| title.contains(n))
                    || needle_no_at.is_some_and(|n| d.username.as_deref().is_some_and(|u| u.to_lowercase().contains(n)))
                    || d.external_chat_id.contains(raw_needle)
            })
            .cloned()
            .collect();
        let total = filtered.len();
        let data: Vec<_> = filtered.into_iter().skip(offset).take(limit).collect();
        let has_more = offset.saturating_add(data.len()) < total;
        Ok(DialogListPage {
            data,
            total,
            offset,
            limit,
            has_more,
        })
    }

    async fn list_messages(
        &self,
        _peer_kind: &str,
        external_chat_id: &str,
        limit: usize,
        offset_id: Option<i32>,
        media_filter: Option<&str>,
    ) -> Result<ScannedMessagesPage, DiscoveryError> {
        if self.fail_chat_ids.iter().any(|blocked| blocked == external_chat_id) {
            return Err(DiscoveryError::NotFound);
        }
        let guard = self.messages.lock().unwrap();
        let filtered: Vec<_> = guard
            .iter()
            .filter(|m| offset_id.is_none_or(|oid| m.message_id < oid))
            .filter(|m| media_filter.is_none_or(|kind| m.document.as_ref().is_some_and(|doc| doc.media_kind == kind)))
            .take(limit)
            .cloned()
            .collect();
        let next_offset_id = filtered.last().map(|m| m.message_id);
        let has_more = guard.len() > filtered.len();
        Ok(ScannedMessagesPage {
            chat_title: format!("Chat {external_chat_id}"),
            messages: filtered,
            next_offset_id,
            has_more,
        })
    }

    async fn refresh_document_reference(
        &self,
        _peer_kind: &str,
        _external_chat_id: &str,
        _message_id: i32,
        expected_document_id: i64,
    ) -> Result<RefreshedDocumentRef, DiscoveryError> {
        self.refresh_calls.fetch_add(1, Ordering::Relaxed);
        Ok(RefreshedDocumentRef {
            document_id: self.override_refresh_doc_id.unwrap_or(expected_document_id),
            access_hash: 999888777,
            dc_id: 4,
            file_reference: self.fresh_ref.clone(),
        })
    }

    async fn read_document_chunk(
        &self,
        locator: &RawDocumentLocator,
        offset: i64,
        limit: i32,
    ) -> Result<Vec<u8>, DiscoveryError> {
        self.read_calls.fetch_add(1, Ordering::Relaxed);
        if self.always_expire || locator.file_reference == self.stale_ref {
            return Err(DiscoveryError::FileReferenceExpired);
        }
        let start = usize::try_from(offset).unwrap_or(self.payload.len());
        let len = usize::try_from(limit).unwrap_or(0);
        if start >= self.payload.len() {
            return Ok(Vec::new());
        }
        let end = start.saturating_add(len).min(self.payload.len());
        Ok(self.payload[start..end].to_vec())
    }
}

fn sample_audio_msg(msg_id: i32, chat_id: &str, doc_id: i64, title: &str, file_ref: &[u8]) -> RawDiscoveredMessage {
    RawDiscoveredMessage {
        message_id: msg_id,
        chat_title: "Synthwave Archive".to_string(),
        message_date_unix: Some(1_765_000_000 + i64::from(msg_id)),
        caption: format!("Caption for {title}"),
        document: Some(DiscoveredDocument {
            message_id: msg_id,
            document_id: doc_id.to_string(),
            dc_id: 4,
            filename: format!("{title}.mp3"),
            mime_type: "audio/mpeg".to_string(),
            size_bytes: 1_048_576,
            media_kind: "audio".to_string(),
            title: title.to_string(),
            artist: "Roxi Synth".to_string(),
            album: "Horizon".to_string(),
            duration_seconds: 185,
            width: None,
            height: None,
            has_file_reference: !file_ref.is_empty(),
        }),
        raw_locator: Some(RawDocumentLocator {
            peer_kind: "channel".to_string(),
            external_chat_id: chat_id.to_string(),
            message_id: msg_id,
            document_id: doc_id,
            access_hash: 777666555,
            dc_id: 4,
            file_reference: file_ref.to_vec(),
        }),
    }
}

#[laravel::test]
async fn telegram_discovery_dialogs_messages_indexing_and_secret_redaction(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let stranger = User::factory().create().await?;
    let owner_id = i64::try_from(owner.id)?;
    let sid = create_authorized_session(owner_id, 910_001, 4).await?;

    let backend = MockTelegramBackend {
        dialogs: vec![
            DiscoveredDialog {
                peer_kind: "saved_messages".into(),
                external_chat_id: "910001".into(),
                title: "Saved Messages".into(),
                username: None,
                unread_count: 0,
            },
            DiscoveredDialog {
                peer_kind: "channel".into(),
                external_chat_id: "-100222333444".into(),
                title: "Synthwave Archive".into(),
                username: Some("synthwave_arch".into()),
                unread_count: 3,
            },
        ],
        messages: Arc::new(std::sync::Mutex::new(vec![sample_audio_msg(
            42,
            "-100222333444",
            88001,
            "Midnight Drive",
            b"secret_ref_bytes_123",
        )])),
        ..Default::default()
    };

    // Unowned or non-authorized connection checks fail closed.
    app.get(format!("/account/telegram-connections/{sid}/dialogs"))
        .acting_as(&stranger)
        .await
        .assert_status(404);

    let dialogs = list_session_dialogs_with_backend(
        &owner,
        sid,
        ListDialogsQuery {
            exact: false,
            limit: Some(10),
            offset: Some(0),
            kind: Some("channel".into()),
            q: None,
        },
        &backend,
    )
    .await?;
    assert_eq!(dialogs.data.len(), 1);
    assert_eq!(dialogs.data[0].external_chat_id, "-100222333444");

    let page = list_session_messages_with_backend(
        &owner,
        sid,
        ListMessagesQuery {
            peer_kind: "channel".into(),
            external_chat_id: "-100222333444".into(),
            limit: Some(10),
            offset_id: None,
            filter: Some("audio".into()),
        },
        &backend,
    )
    .await?;
    assert_eq!(page.data.len(), 1);
    assert!(page.data[0].indexed_document_id.is_some());

    // HTTP listing must never expose raw access_hash or file_reference bytes.
    let docs_res = app.get("/telegram/documents").acting_as(&owner).await;
    docs_res.assert_ok();
    let docs_json = docs_res.json();
    let serialized = serde_json::to_string(&docs_json)?;
    assert!(!serialized.contains("777666555"));
    assert!(!serialized.contains("secret_ref_bytes"));
    assert_eq!(docs_json["data"][0]["has_file_reference"], true);
    assert_eq!(docs_json["data"][0]["filename"], "Midnight Drive.mp3");

    // Stranger cannot see owner's indexed Telegram documents.
    let stranger_docs = app.get("/telegram/documents").acting_as(&stranger).await;
    stranger_docs.assert_ok();
    assert_eq!(stranger_docs.json()["data"].as_array().unwrap().len(), 0);

    Ok(())
}

#[laravel::test]
async fn telegram_zero_reupload_catalog_import_and_idempotency(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let stranger = User::factory().create().await?;
    let owner_id = i64::try_from(owner.id)?;
    let sid = create_authorized_session(owner_id, 910_002, 2).await?;

    let index_res = app
        .post("/telegram/documents/index")
        .acting_as(&owner)
        .json(json!({
            "session_id": sid,
            "documents": [{
                "peer_kind": "channel",
                "external_chat_id": "-100555666",
                "chat_title": "Audio Releases",
                "message_id": 77,
                "document_id": 990077,
                "dc_id": 2,
                "filename": "Solar Flare.mp3",
                "mime_type": "audio/mpeg",
                "size_bytes": 1572864,
                "media_kind": "audio",
                "title": "Solar Flare",
                "artist": "Aurora",
                "duration_seconds": 210
            }]
        }))
        .await;
    index_res.assert_created();
    let doc_id = index_res.json()["data"][0]["id"].as_str().unwrap().to_owned();

    // Foreign user cannot import owner's Telegram document.
    app.post(format!("/telegram/documents/{doc_id}/import"))
        .acting_as(&stranger)
        .json(json!({ "register_music_track": true }))
        .await
        .assert_status(404);

    // Import into Files + register in Music library without re-uploading.
    let import_res = app
        .post(format!("/telegram/documents/{doc_id}/import"))
        .acting_as(&owner)
        .json(json!({ "register_music_track": true }))
        .await;
    import_res.assert_created();
    let imported: Value = import_res.json();
    let file_id = imported["file_id"].as_str().unwrap().to_owned();
    assert_eq!(imported["already_imported"], false);
    assert!(imported["track_id"].as_str().is_some());

    // Verify imported file appears immediately in GET /files/verified.
    let files_res = app.get("/files/verified").acting_as(&owner).await;
    files_res.assert_ok();
    let file_items = files_res.json()["data"].as_array().unwrap().clone();
    assert!(
        file_items
            .iter()
            .any(|f| f["id"] == file_id && f["name"] == "Solar Flare.mp3")
    );

    // Idempotent second import returns 200 and same file_id.
    let second_res = app
        .post(format!("/telegram/documents/{doc_id}/import"))
        .acting_as(&owner)
        .json(json!({ "register_music_track": true }))
        .await;
    second_res.assert_ok();
    assert_eq!(second_res.json()["already_imported"], true);
    assert_eq!(second_res.json()["file_id"], file_id);

    Ok(())
}

#[laravel::test]
async fn telegram_live_music_sync_incremental_cursor_and_document_link(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let stranger = User::factory().create().await?;
    let owner_id = i64::try_from(owner.id)?;
    let sid = create_authorized_session(owner_id, 910_003, 4).await?;

    let chat = media_library::upsert_chat(
        &owner,
        UpsertMediaChatInput {
            session_id: Some(sid),
            peer_kind: "channel".into(),
            external_chat_id: "-100999888".into(),
            title: "Lo-Fi Channel".into(),
            username: Some("lofi_chan".into()),
        },
    )
    .await?;
    let chat_id: i64 = chat.id.parse()?;

    let messages = Arc::new(std::sync::Mutex::new(vec![
        sample_audio_msg(101, "-100999888", 50101, "Night Rain", b"ref1"),
        sample_audio_msg(102, "-100999888", 50102, "Coffee Shop", b"ref2"),
    ]));
    let backend = MockTelegramBackend {
        messages: messages.clone(),
        ..Default::default()
    };

    let sync1 = media_library::sync_chat_live_with_backend(&owner, chat_id, None, false, Some(25), &backend).await?;
    assert_eq!(sync1.inserted, 2);
    assert_eq!(sync1.chat.last_synced_message_id, 102);

    // Tracks endpoint exposes linked telegram_document_id for direct streaming.
    let tracks_res = app.get("/media/tracks").acting_as(&owner).await;
    tracks_res.assert_ok();
    let tracks = tracks_res.json()["data"].as_array().unwrap().clone();
    assert_eq!(tracks.len(), 2);
    assert!(tracks.iter().all(|t| t["telegram_document_id"].is_string()));

    let original =
        db::query!("SELECT updated_at::text FROM telegram_chat_documents WHERE session_id={sid} AND message_id=101")
            .scalar::<String>()
            .await?;
    // Add message #103 and resync incrementally; #101 & #102 must be skipped by cursor.
    messages
        .lock()
        .unwrap()
        .push(sample_audio_msg(103, "-100999888", 50103, "Dawn Mist", b"ref3"));
    let sync2 = media_library::sync_chat_live_with_backend(&owner, chat_id, None, false, Some(25), &backend).await?;
    assert_eq!(sync2.inserted, 1);
    assert_eq!(sync2.skipped_before_cursor, 2);
    assert_eq!(sync2.chat.last_synced_message_id, 103);
    let after =
        db::query!("SELECT updated_at::text FROM telegram_chat_documents WHERE session_id={sid} AND message_id=101")
            .scalar::<String>()
            .await?;
    assert_eq!(
        original, after,
        "incremental sync must not re-index tracks behind its cursor"
    );

    // Foreign actor cannot invoke live sync HTTP endpoint on owner's chat.
    app.post(format!("/media/chats/{chat_id}/sync-live"))
        .acting_as(&stranger)
        .json(json!({ "limit": 10 }))
        .await
        .assert_status(404);

    Ok(())
}

#[laravel::test]
async fn telegram_streaming_file_reference_recovery_and_range_slice(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let owner_id = i64::try_from(owner.id)?;
    let sid = create_authorized_session(owner_id, 910_004, 4).await?;

    // 600 KiB deterministic payload spanning two 512 KiB aligned Telegram chunks.
    let total_len = 600 * 1024;
    let payload: Vec<u8> = (0..total_len).map(|i| (i % 251) as u8).collect();
    let backend = MockTelegramBackend {
        messages: Arc::new(std::sync::Mutex::new(vec![RawDiscoveredMessage {
            message_id: 55,
            chat_title: "Stream Vault".into(),
            message_date_unix: Some(1_765_000_555),
            caption: String::new(),
            document: Some(DiscoveredDocument {
                message_id: 55,
                document_id: "700055".into(),
                dc_id: 4,
                filename: "mix.mp3".into(),
                mime_type: "audio/mpeg".into(),
                size_bytes: total_len as i64,
                media_kind: "audio".into(),
                title: "Mix".into(),
                artist: "DJ".into(),
                album: String::new(),
                duration_seconds: 300,
                width: None,
                height: None,
                has_file_reference: true,
            }),
            raw_locator: Some(RawDocumentLocator {
                peer_kind: "saved_messages".into(),
                external_chat_id: "910004".into(),
                message_id: 55,
                document_id: 700055,
                access_hash: 444333222,
                dc_id: 4,
                file_reference: b"stale_ref".to_vec(),
            }),
        }])),
        payload: Arc::new(payload.clone()),
        stale_ref: b"stale_ref".to_vec(),
        fresh_ref: b"fresh_ref_v2".to_vec(),
        ..Default::default()
    };

    let page = list_session_messages_with_backend(
        &owner,
        sid,
        ListMessagesQuery {
            peer_kind: "saved_messages".into(),
            external_chat_id: "910004".into(),
            limit: Some(10),
            offset_id: None,
            filter: None,
        },
        &backend,
    )
    .await?;
    let doc_row_id: i64 = page.data[0].indexed_document_id.as_ref().unwrap().parse()?;

    let path = format!("/telegram/documents/{doc_row_id}/stream");
    let lease = app::domains::telegram::registry::acquire(i64::try_from(owner.id)?, sid).await?;
    let stranger = User::factory().create().await?;
    app.request(laravel::http::Method::HEAD, &path)
        .acting_as(&stranger)
        .await
        .assert_not_found();
    app.request(laravel::http::Method::HEAD, &path)
        .acting_as(&owner)
        .header("range", "bytes=0-511")
        .await
        .assert_status(206)
        .assert_header("content-range", "bytes 0-511/614400");
    app.get(&path)
        .acting_as(&owner)
        .header("range", "bytes=9999999-")
        .await
        .assert_status(416)
        .assert_header("content-range", "bytes */614400");
    app::domains::telegram::registry::release(&lease).await?;

    // Read across the 512 KiB boundary; initial stale_ref triggers automatic FILE_REFERENCE_EXPIRED recovery!
    let start = 524_000u64;
    let end = 525_023u64;
    let stream = stream_document_range_with_backend(
        &owner,
        doc_row_id,
        Some(&format!("bytes={start}-{end}")),
        false,
        &backend,
    )
    .await?;
    assert_eq!(stream.status_code, 206);
    assert_eq!(stream.start, start);
    assert_eq!(stream.end_inclusive, end);
    assert_eq!(stream.bytes, payload[start as usize..=end as usize]);
    assert!(stream.refreshed_reference);
    assert_eq!(backend.refresh_calls.load(Ordering::Relaxed), 1);

    // Persisted file_reference in PostgreSQL is now fresh_ref_v2.
    let saved_ref = db::query!("SELECT file_reference FROM telegram_chat_documents WHERE id = {doc_row_id}")
        .scalar::<Vec<u8>>()
        .await?
        .unwrap();
    assert_eq!(saved_ref, b"fresh_ref_v2");

    // Subsequent range read succeeds immediately with ZERO extra refreshes!
    let stream2 = stream_document_range_with_backend(&owner, doc_row_id, Some("bytes=0-511"), false, &backend).await?;
    assert_eq!(stream2.status_code, 206);
    assert!(!stream2.refreshed_reference);
    assert_eq!(stream2.bytes, payload[0..512]);

    let mut reader = DocumentRange::prepare(&owner, doc_row_id, Some("bytes=0-"), false).await?;
    let reads = backend.read_calls.load(Ordering::Relaxed);
    let boundary = 512 * 1024;
    assert_eq!(reader.read_next(&backend).await?, payload[..boundary]);
    assert_eq!(backend.read_calls.load(Ordering::Relaxed), reads + 1);
    assert!(reader.has_bytes());
    assert_eq!(reader.read_next(&backend).await?, payload[boundary..]);
    assert!(!reader.has_bytes());
    let truncated = MockTelegramBackend {
        payload: Arc::new(payload[..boundary].to_vec()),
        ..backend.clone()
    };
    let mut reader = DocumentRange::prepare(&owner, doc_row_id, Some("bytes=524288-"), false).await?;
    assert!(reader.read_next(&truncated).await.is_err());
    assert_eq!(backend.refresh_calls.load(Ordering::Relaxed), 1);

    // Out-of-range returns 416; HEAD returns 206 with empty body.
    let bad_range =
        stream_document_range_with_backend(&owner, doc_row_id, Some("bytes=9999999-"), false, &backend).await?;
    assert_eq!(bad_range.status_code, 416);
    let head = stream_document_range_with_backend(&owner, doc_row_id, Some("bytes=0-511"), true, &backend).await?;
    assert_eq!(head.status_code, 206);
    assert!(head.bytes.is_empty());

    // Fail-closed if refreshed message returned a DIFFERENT document_id.
    let mismatched_backend = MockTelegramBackend {
        stale_ref: b"fresh_ref_v2".to_vec(),
        override_refresh_doc_id: Some(999_999),
        always_expire: true,
        ..backend.clone()
    };
    assert!(
        refresh_document_reference_with_backend(&owner, doc_row_id, &mismatched_backend)
            .await
            .is_err()
    );

    Ok(())
}

#[laravel::test]
async fn telegram_discovery_dialog_search_and_pagination(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let owner_id = i64::try_from(owner.id)?;
    let sid = create_authorized_session(owner_id, 910_005, 4).await?;

    let mut dialogs = Vec::new();
    for i in 1..=235 {
        dialogs.push(DiscoveredDialog {
            peer_kind: "channel".into(),
            external_chat_id: format!("-10010000{i:03}"),
            title: format!("Channel {i:03}"),
            username: Some(format!("chan_{i:03}")),
            unread_count: 0,
        });
    }
    dialogs.push(DiscoveredDialog {
        peer_kind: "channel".into(),
        external_chat_id: "-100999888777".into(),
        title: "Choices Music Vault".into(),
        username: Some("special_choices".into()),
        unread_count: 2,
    });
    dialogs.push(DiscoveredDialog {
        peer_kind: "chat".into(),
        external_chat_id: "-555666777".into(),
        title: "Choices Listeners Group".into(),
        username: None,
        unread_count: 0,
    });

    let backend = MockTelegramBackend {
        dialogs,
        messages: Arc::new(std::sync::Mutex::new(vec![sample_audio_msg(
            101,
            "-100999888777",
            990101,
            "Special Choice Track",
            b"ref_bytes_ok",
        )])),
        fail_chat_ids: vec!["-100999888777".into()],
        ..Default::default()
    };

    // Pagination beyond 100 items up to 200 per page.
    let first_page = list_session_dialogs_with_backend(
        &owner,
        sid,
        ListDialogsQuery {
            exact: false,
            limit: Some(200),
            offset: Some(0),
            kind: None,
            q: None,
        },
        &backend,
    )
    .await?;
    assert_eq!(first_page.data.len(), 200);
    assert!(first_page.has_more);

    let second_page = list_session_dialogs_with_backend(
        &owner,
        sid,
        ListDialogsQuery {
            exact: false,
            limit: Some(200),
            offset: Some(200),
            kind: None,
            q: None,
        },
        &backend,
    )
    .await?;
    assert_eq!(second_page.data.len(), 37);
    assert!(!second_page.has_more);

    // Search query by @username and kind filter finds items past the initial 200 dialogs.
    let by_handle = list_session_dialogs_with_backend(
        &owner,
        sid,
        ListDialogsQuery {
            exact: false,
            limit: Some(200),
            offset: Some(0),
            kind: Some("channel".into()),
            q: Some("  @special_choices  ".into()),
        },
        &backend,
    )
    .await?;
    assert_eq!(by_handle.data.len(), 1);
    assert_eq!(by_handle.data[0].external_chat_id, "-100999888777");
    assert_eq!(by_handle.data[0].title, "Choices Music Vault");

    let exact_miss = list_session_dialogs_with_backend(
        &owner,
        sid,
        ListDialogsQuery {
            q: Some("@special".into()),
            exact: true,
            limit: Some(1),
            ..Default::default()
        },
        &backend,
    )
    .await?;
    assert!(exact_miss.data.is_empty() && !exact_miss.has_more);
    let normal_page = list_session_dialogs_with_backend(
        &owner,
        sid,
        ListDialogsQuery {
            limit: Some(1),
            ..Default::default()
        },
        &backend,
    )
    .await?;
    assert!(normal_page.has_more);

    // sync_chat_live_with_backend falls back to @username when numeric ID returns 404 NotFound.
    let chat = media_library::upsert_chat(
        &owner,
        UpsertMediaChatInput {
            session_id: Some(sid),
            peer_kind: "channel".into(),
            external_chat_id: "-100999888777".into(),
            title: "Choices Music Vault".into(),
            username: Some("special_choices".into()),
        },
    )
    .await?;
    let chat_id = chat.id.parse::<i64>().unwrap();
    let sync_fallback =
        media_library::sync_chat_live_with_backend(&owner, chat_id, Some(sid), false, Some(25), &backend).await?;
    assert_eq!(sync_fallback.inserted, 1);

    // Unsupported peer kind returns validation error cleanly even when `q` is provided.
    let invalid_kind = list_session_dialogs_with_backend(
        &owner,
        sid,
        ListDialogsQuery {
            exact: false,
            limit: Some(50),
            offset: Some(0),
            kind: Some("invalid".into()),
            q: Some("choices".into()),
        },
        &backend,
    )
    .await;
    assert!(invalid_kind.is_err());

    // HTTP query parameters (`q`, `kind`, `limit`, `offset`) deserialize cleanly for authorized owner.
    let http_res = app
        .get(format!(
            "/account/telegram-connections/{sid}/dialogs?q=choices&kind=channel&limit=50&offset=0"
        ))
        .acting_as(&owner)
        .await;
    if cfg!(not(feature = "grammers-client")) {
        http_res.assert_status(503);
    }

    Ok(())
}

#[laravel::test]
async fn music_discovery_connections_exclude_other_users_unavailable_and_service_sessions(
    app: Application,
) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let stranger = User::factory().create().await?;
    let user_id = i64::try_from(owner.id)?;
    let sid = create_authorized_session(user_id, 920_001, 2).await?;
    create_authorized_session(i64::try_from(stranger.id)?, 920_002, 2).await?;
    let path = "/media/telegram-connections";
    app.get(path)
        .header("accept", "application/json")
        .await
        .assert_status(401);
    let visible = app.get(path).acting_as(&owner).await;
    visible.assert_ok();
    assert_eq!(
        visible.json()["data"],
        json!([{"id":sid.to_string(),"label":"Session 920001","account_id":"920001","is_default":true}])
    );
    db::query!("UPDATE telegram_sessions SET authentication_required_at=clock_timestamp() WHERE id={sid}")
        .update()
        .await?;
    assert_eq!(app.get(path).acting_as(&owner).await.json()["data"], json!([]));
    db::query!("UPDATE telegram_sessions SET authentication_required_at=NULL WHERE id={sid}")
        .update()
        .await?;
    db::query!("INSERT INTO managed_telegram_accounts (session_id,owner_user_id,telegram_account_id,state,username,quota_mib,max_file_mib,max_users)
        VALUES ({sid},{user_id},920001,'pairing','fixture_music',1024,100,10)").insert().await?;
    assert_eq!(app.get(path).acting_as(&owner).await.json()["data"], json!([]));
    Ok(())
}
