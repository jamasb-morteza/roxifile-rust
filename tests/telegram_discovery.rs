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
    create_authorized_session_with_default(user_id, account_id, home_dc, true).await
}

async fn create_authorized_session_with_default(
    user_id: i64,
    account_id: i64,
    home_dc: i32,
    is_default: bool,
) -> laravel::Result<i64> {
    let label = format!("Session {account_id}");
    let session_id = db::query!(
        "INSERT INTO telegram_sessions (user_id, kind, state, label, is_default, destination_kind, telegram_account_id, verified_home_dc, encrypted_snapshot)
         VALUES ({user_id}, 'personal', 'authorized', {label}, {is_default}, 'saved_messages', {account_id}, {home_dc}, 'fixture')
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    Ok(session_id)
}

type PageRequests = Arc<std::sync::Mutex<Vec<(Option<i32>, usize)>>>;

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
    requests: PageRequests,
    fail_before: Option<i32>,
    repeat_page: bool,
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
        self.requests.lock().unwrap().push((offset_id, limit));
        if offset_id.is_some() && self.fail_before == offset_id {
            return Err(DiscoveryError::FloodWait(20));
        }
        let guard = self.messages.lock().unwrap();
        let mut filtered: Vec<_> = guard
            .iter()
            .filter(|m| self.repeat_page || offset_id.is_none_or(|oid| m.message_id < oid))
            .filter(|m| media_filter.is_none_or(|kind| m.document.as_ref().is_some_and(|doc| doc.media_kind == kind)))
            .cloned()
            .collect();
        filtered.sort_by_key(|m| std::cmp::Reverse(m.message_id));
        let has_more = filtered.len() > limit;
        filtered.truncate(limit);
        let next_offset_id = filtered.last().map(|m| m.message_id).filter(|_| has_more);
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
                is_bot: None,
                peer_kind: "saved_messages".into(),
                external_chat_id: "910001".into(),
                title: "Saved Messages".into(),
                username: None,
                unread_count: 0,
            },
            DiscoveredDialog {
                is_bot: None,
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

#[path = "support/tus_app.rs"]
mod tus_app;

#[laravel::test(app = tus_app::isolated_tus_app)]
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

    let sync1 =
        media_library::sync_chat_live_with_backend(&owner, chat_id, None, false, Some(25), None, &backend).await?;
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
    let sync2 =
        media_library::sync_chat_live_with_backend(&owner, chat_id, None, false, Some(25), None, &backend).await?;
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

    for payload in [
        json!({"limit": 0}),
        json!({"limit": -2}),
        json!({"limit": 2147483648_i64}),
        json!({"all_history": true, "limit": 50}),
    ] {
        app.post(format!("/media/chats/{chat_id}/sync-live"))
            .acting_as(&owner)
            .json(payload)
            .await
            .assert_status(422);
    }
    // Foreign actor cannot invoke live sync HTTP endpoint on owner's chat.
    app.post(format!("/media/chats/{chat_id}/sync-live"))
        .acting_as(&stranger)
        .json(json!({ "limit": 10 }))
        .await
        .assert_status(404);

    let stream = app
        .post(format!("/media/chats/{chat_id}/sync-live"))
        .acting_as(&stranger)
        .json(json!({ "all_history": true, "progress": true }))
        .await;
    stream.assert_ok().assert_header("content-type", "application/x-ndjson");
    let frames = stream
        .text()
        .lines()
        .map(serde_json::from_str::<serde_json::Value>)
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(
        frames,
        vec![
            json!({"stage": "preparing"}),
            json!({"stage": "error", "status":404, "message":"Telegram resource unavailable."}),
        ]
    );

    Ok(())
}

fn archive_track(id: i32) -> RawDiscoveredMessage {
    sample_audio_msg(id, "-100999888", 80000 + i64::from(id), &format!("Song {id}"), b"ref")
}

async fn music_archive() -> laravel::Result<(User, i64, MockTelegramBackend)> {
    let owner = User::factory().create().await?;
    let sid = create_authorized_session(i64::try_from(owner.id)?, 910_017, 4).await?;
    let chat = media_library::upsert_chat(
        &owner,
        UpsertMediaChatInput {
            session_id: Some(sid),
            peer_kind: "channel".into(),
            external_chat_id: "-100999888".into(),
            title: "Archive".into(),
            username: None,
        },
    )
    .await?;
    let backend = MockTelegramBackend {
        messages: Arc::new(std::sync::Mutex::new((1..=263).map(archive_track).collect())),
        ..Default::default()
    };
    Ok((owner, chat.id.parse()?, backend))
}

#[laravel::test]
async fn telegram_music_latest_count_then_whole_history_preserves_gaps(_app: Application) -> laravel::Result<()> {
    let (owner, chat, backend) = music_archive().await?;
    // A single bad provider tag must not strand the rest of the archive.
    {
        let mut messages = backend.messages.lock().unwrap();
        let doc = messages[0].document.as_mut().unwrap();
        doc.title = "
"
        .into();
        doc.artist = "Long artist".repeat(40);
        doc.mime_type = String::new();
    }
    let sync = |limit| media_library::sync_chat_live_with_backend(&owner, chat, None, false, limit, None, &backend);
    let first = sync(Some(50)).await?;
    assert_eq!(first.inserted, 50);
    assert!(!first.chat.history_complete);
    let larger = sync(Some(165)).await?;
    assert_eq!(larger.inserted, 115);
    assert_eq!(larger.chat.synced_track_count, 165);
    assert_eq!(
        *backend.requests.lock().unwrap(),
        [(None, 50), (None, 99), (Some(165), 66)]
    );
    let full = sync(None).await?;
    assert_eq!(full.inserted, 98);
    assert_eq!(full.chat.synced_track_count, 263);
    assert!(full.chat.history_complete);
    assert_eq!(sync(None).await?.inserted, 0);

    // A capped refresh must leave the gap between the head and the completed archive open.
    backend.messages.lock().unwrap().extend((264..=420).map(archive_track));
    assert_eq!(sync(Some(50)).await?.inserted, 50);
    let caught_up = sync(None).await?;
    assert_eq!(caught_up.inserted, 107);
    assert_eq!(caught_up.chat.synced_track_count, 420);
    assert_eq!(caught_up.chat.last_synced_message_id, 420);
    Ok(())
}

#[laravel::test]
async fn telegram_music_resume_after_failure_keeps_checkpoint_and_rechecks_head(
    _app: Application,
) -> laravel::Result<()> {
    let (owner, chat, mut backend) = music_archive().await?;
    backend.fail_before = Some(165);
    let error = media_library::sync_chat_live_with_backend(&owner, chat, None, false, None, None, &backend)
        .await
        .unwrap_err();
    assert_eq!(error.status().as_u16(), 429);
    let saved = media_library::list_chats(&owner).await?.remove(0);
    assert_eq!(saved.synced_track_count, 99);
    assert!(saved.history_in_progress);
    backend.fail_before = None;
    backend.repeat_page = true;
    let error = media_library::sync_chat_live_with_backend(&owner, chat, None, false, None, None, &backend)
        .await
        .unwrap_err();
    assert_eq!(error.status().as_u16(), 503);
    backend.repeat_page = false;
    backend.messages.lock().unwrap().push(archive_track(264));
    let latest =
        media_library::sync_chat_live_with_backend(&owner, chat, None, false, Some(10), None, &backend).await?;
    assert!(latest.chat.history_in_progress);
    assert_eq!(latest.inserted, 1);
    backend.messages.lock().unwrap().push(archive_track(265));
    backend.requests.lock().unwrap().clear();
    let resumed = media_library::sync_chat_live_with_backend(&owner, chat, None, false, None, None, &backend).await?;
    assert_eq!(
        *backend.requests.lock().unwrap(),
        [(Some(165), 99), (Some(66), 99), (None, 99)]
    );
    assert_eq!(resumed.inserted, 165);
    assert_eq!(resumed.chat.synced_track_count, 265);
    assert!(resumed.chat.history_complete);
    assert!(!resumed.chat.history_in_progress);
    Ok(())
}

async fn playback_fixture(owner: &User, sid: i64) -> laravel::Result<(MockTelegramBackend, String)> {
    let chat = "-100222333444";
    let backend = MockTelegramBackend {
        messages: Arc::new(std::sync::Mutex::new(vec![sample_audio_msg(
            42,
            chat,
            88001,
            "Midnight Drive",
            b"valid_ref",
        )])),
        payload: Arc::new(vec![7; 1024]),
        ..Default::default()
    };
    let page = list_session_messages_with_backend(
        owner,
        sid,
        ListMessagesQuery {
            peer_kind: "channel".into(),
            external_chat_id: chat.into(),
            limit: Some(10),
            offset_id: None,
            filter: None,
        },
        &backend,
    )
    .await?;
    Ok((backend, page.data[0].indexed_document_id.clone().unwrap()))
}

#[cfg(feature = "grammers-client")]
#[laravel::test(app = tus_app::isolated_tus_app)]
async fn playback_retries_a_fast_busy_reply_once_before_sending_audio(app: Application) -> laravel::Result<()> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::UnixListener;

    let owner = User::factory().create().await?;
    let sid = create_authorized_session(i64::try_from(owner.id)?, 910_027, 4).await?;
    let (_, document) = playback_fixture(&owner, sid).await?;
    let path = format!("/telegram/documents/{document}/stream");
    let spool = laravel::config().section::<app::config::SpoolStorage>().path.clone();
    let listener = UnixListener::bind(std::path::Path::new(&spool).join(".telegram-runtime.sock"))?;
    let supervisor = async {
        let busy = "Telegram connection is currently busy in another process.";
        let restricted = "Telegram session is not authorized.";
        let metadata = serde_json::to_string(&app::domains::telegram::dto::discovery::StreamRangeOutput {
            status_code: 206,
            filename: "track.mp3".into(),
            mime_type: "audio/mpeg".into(),
            total_size: 1024,
            start: 0,
            end_inclusive: 2,
            bytes: vec![],
            refreshed_reference: false,
        })?;
        for (status, message) in [
            (409, busy),
            (200, metadata.as_str()),
            (409, busy),
            (409, busy),
            (409, restricted),
        ] {
            let (mut socket, _) = listener.accept().await?;
            socket.write_all(&[1; 32]).await?;
            let length = socket.read_u32().await? as usize;
            assert!(length <= 64 * 1024);
            socket.read_exact(&mut vec![0; length]).await?;
            socket.write_u16(status).await?;
            socket.write_u32(message.len() as u32).await?;
            socket.write_all(message.as_bytes()).await?;
            if status == 200 {
                socket.write_u32(3).await?;
                socket.write_all(b"abc").await?;
            }
        }
        Ok::<_, laravel::Error>(())
    };
    let requests = async {
        let play = || app.get(&path).acting_as(&owner).header("range", "bytes=0-2");
        play()
            .await
            .assert_status(206)
            .assert_header("content-range", "bytes 0-2/1024");
        play()
            .await
            .assert_status(409)
            .assert_header("x-roxi-telegram-state", "busy");
        let denied = play().await;
        denied.assert_status(409);
        assert!(denied.header("x-roxi-telegram-state").is_none());
    };
    let (served, ()) = tokio::time::timeout(std::time::Duration::from_secs(6), async {
        tokio::join!(supervisor, requests)
    })
    .await?;
    served
}

#[laravel::test(app = tus_app::isolated_tus_app)]
async fn telegram_stream_points_only_the_owner_to_the_pending_connection(app: Application) -> laravel::Result<()> {
    use laravel::http::Method;

    let owner = User::factory().create().await?;
    let stranger = User::factory().create().await?;
    let sid = create_authorized_session(i64::try_from(owner.id)?, 910_006, 4).await?;
    let (backend, document) = playback_fixture(&owner, sid).await?;
    let path = format!("/telegram/documents/{document}/stream");
    let hint = "x-roxi-telegram-sign-in";

    // Reconnect clears the login but retains both the account binding and the indexed document.
    db::query!(
        "UPDATE telegram_sessions SET state='pending', encrypted_snapshot=NULL, verified_home_dc=NULL WHERE id={sid}"
    )
    .update()
    .await?;
    for method in [Method::GET, Method::HEAD] {
        let foreign = app.request(method.clone(), &path).acting_as(&stranger).await;
        foreign.assert_not_found();
        assert!(foreign.header(hint).is_none());
        assert!(foreign.header("x-roxi-telegram-connection").is_none());
        let blocked = app
            .request(method, &path)
            .acting_as(&owner)
            .header("accept", "application/json")
            .header("range", "bytes=0-")
            .await;
        blocked
            .assert_status(409)
            .assert_header(hint, &sid.to_string())
            .assert_header("x-roxi-telegram-connection", &sid.to_string())
            .assert_header("cache-control", "private, no-store");
    }

    // A pending reconnect may have a redirect from an older login attempt.
    // Only explicit sign-in is allowed to consume it, never playback.
    db::query!("UPDATE telegram_sessions SET encrypted_snapshot='fixture', dc_migration_required_at=clock_timestamp(), migration_target_dc=4 WHERE id={sid}")
        .update()
        .await?;
    for method in [Method::GET, Method::HEAD] {
        app.request(method, &path)
            .acting_as(&owner)
            .header("x-roxi-playback-check", "1")
            .await
            .assert_status(409)
            .assert_header("x-roxi-telegram-state", "sign-in")
            .assert_header(hint, &sid.to_string());
    }
    let redirected = db::query!("SELECT migration_target_dc FROM telegram_sessions WHERE id={sid} AND dc_migration_required_at IS NOT NULL AND state='pending'")
        .scalar::<i32>()
        .await?;
    assert_eq!(redirected, Some(4));
    db::query!("UPDATE telegram_sessions SET migration_target_dc=NULL WHERE id={sid}")
        .update()
        .await?;
    let unknown = app.request(Method::HEAD, &path).acting_as(&owner).await;
    unknown
        .assert_status(409)
        .assert_header("x-roxi-telegram-state", "migration");
    assert!(unknown.header(hint).is_none());

    db::query!("UPDATE telegram_sessions SET state='authorized', dc_migration_required_at=NULL, verified_home_dc=4 WHERE id={sid}")
        .update()
        .await?;
    let ready = app.request(Method::HEAD, &path).acting_as(&owner).await;
    ready.assert_ok();
    assert!(ready.header(hint).is_none());
    #[cfg(feature = "grammers-client")]
    {
        use app::domains::telegram::registry;
        let lease = registry::acquire(i64::try_from(owner.id)?, sid).await?;
        app.request(Method::HEAD, &path).acting_as(&owner).await.assert_ok();
        let busy = app
            .request(Method::HEAD, &path)
            .acting_as(&owner)
            .header("x-roxi-playback-check", "1")
            .await;
        busy.assert_status(409)
            .assert_header("x-roxi-telegram-state", "busy")
            .assert_header("x-roxi-telegram-connection", &sid.to_string())
            .assert_header("cache-control", "private, no-store");
        assert!(busy.header(hint).is_none());
        registry::release(&lease).await?;
        app.request(Method::HEAD, &path).acting_as(&owner).await.assert_ok();
    }

    let stream =
        stream_document_range_with_backend(&owner, document.parse()?, Some("bytes=0-511"), false, &backend).await?;
    assert_eq!(stream.status_code, 206);
    assert_eq!(stream.bytes, vec![7; 512]);

    db::query!("UPDATE telegram_sessions SET dc_migration_required_at=clock_timestamp() WHERE id={sid}")
        .update()
        .await?;
    let migration = app.request(Method::HEAD, &path).acting_as(&owner).await;
    migration.assert_status(409);
    assert!(migration.header(hint).is_none());
    migration.assert_header("x-roxi-telegram-state", "migration");
    migration.assert_header("x-roxi-telegram-connection", &sid.to_string());
    db::query!("UPDATE telegram_sessions SET dc_migration_required_at=NULL, authentication_required_at=clock_timestamp() WHERE id={sid}")
        .update()
        .await?;
    let authentication = app.request(Method::HEAD, &path).acting_as(&owner).await;
    authentication.assert_status(409);
    assert!(authentication.header(hint).is_none());
    authentication.assert_header("x-roxi-telegram-state", "authentication");
    authentication.assert_header("x-roxi-telegram-connection", &sid.to_string());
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
            is_bot: None,
            peer_kind: "channel".into(),
            external_chat_id: format!("-10010000{i:03}"),
            title: format!("Channel {i:03}"),
            username: Some(format!("chan_{i:03}")),
            unread_count: 0,
        });
    }
    dialogs.push(DiscoveredDialog {
        is_bot: None,
        peer_kind: "channel".into(),
        external_chat_id: "-100999888777".into(),
        title: "Choices Music Vault".into(),
        username: Some("special_choices".into()),
        unread_count: 2,
    });
    dialogs.push(DiscoveredDialog {
        is_bot: None,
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
        media_library::sync_chat_live_with_backend(&owner, chat_id, Some(sid), false, Some(25), None, &backend).await?;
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

#[laravel::test(app = tus_app::isolated_tus_app)]
async fn telegram_music_sync_to_playlist_authorization_and_multi_channel_idempotency(
    app: Application,
) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let stranger = User::factory().create().await?;
    let viewer = User::factory().create().await?;
    let sid = create_authorized_session(i64::try_from(owner.id)?, 930_001, 4).await?;

    let chat1 = media_library::upsert_chat(
        &owner,
        UpsertMediaChatInput {
            session_id: Some(sid),
            peer_kind: "channel".into(),
            external_chat_id: "-100930001".into(),
            title: "Choices One".into(),
            username: None,
        },
    )
    .await?;
    let chat1_id: i64 = chat1.id.parse()?;

    let chat2 = media_library::upsert_chat(
        &owner,
        UpsertMediaChatInput {
            session_id: Some(sid),
            peer_kind: "channel".into(),
            external_chat_id: "-100930002".into(),
            title: "Choices Two".into(),
            username: None,
        },
    )
    .await?;
    let chat2_id: i64 = chat2.id.parse()?;

    let backend1 = MockTelegramBackend {
        messages: Arc::new(std::sync::Mutex::new(
            (1..=140)
                .map(|id| sample_audio_msg(id, "-100930001", 930_000 + i64::from(id), &format!("C1 {id}"), b"ref"))
                .collect(),
        )),
        ..Default::default()
    };
    let backend2 = MockTelegramBackend {
        messages: Arc::new(std::sync::Mutex::new(
            (1..=15)
                .map(|id| sample_audio_msg(id, "-100930002", 940_000 + i64::from(id), &format!("C2 {id}"), b"ref"))
                .collect(),
        )),
        ..Default::default()
    };

    let manual = app
        .post("/media/playlists")
        .acting_as(&owner)
        .json(json!({ "name": "Choices All", "kind": "manual" }))
        .await;
    manual.assert_created();
    let pl_id: i64 = manual.json()["id"].as_str().unwrap().parse()?;

    let smart = app
        .post("/media/playlists")
        .acting_as(&owner)
        .json(json!({ "name": "Smart Favs", "kind": "smart", "smart_rules": { "favorite": true } }))
        .await;
    smart.assert_created();
    let smart_id: i64 = smart.json()["id"].as_str().unwrap().parse()?;

    let stranger_pl = app
        .post("/media/playlists")
        .acting_as(&stranger)
        .json(json!({ "name": "Stranger Mix", "kind": "manual" }))
        .await;
    stranger_pl.assert_created();
    let stranger_pl_id: i64 = stranger_pl.json()["id"].as_str().unwrap().parse()?;

    let shared_viewer_pl = app
        .post("/media/playlists")
        .acting_as(&owner)
        .json(json!({ "name": "Viewer Only", "kind": "manual", "collaborative": true }))
        .await;
    shared_viewer_pl.assert_created();
    let shared_viewer_pl_id: i64 = shared_viewer_pl.json()["id"].as_str().unwrap().parse()?;
    app.post(format!("/media/playlists/{shared_viewer_pl_id}/members"))
        .acting_as(&owner)
        .json(json!({ "email": viewer.email, "role": "viewer" }))
        .await
        .assert_ok();
    let viewer_sid = create_authorized_session(i64::try_from(viewer.id)?, 930_002, 4).await?;
    let viewer_chat = media_library::upsert_chat(
        &viewer,
        UpsertMediaChatInput {
            session_id: Some(viewer_sid),
            peer_kind: "channel".into(),
            external_chat_id: "-100930099".into(),
            title: "Viewer Chan".into(),
            username: None,
        },
    )
    .await?;
    let viewer_chat_id: i64 = viewer_chat.id.parse()?;

    // HTTP validation & authorization on JSON sync-live, NDJSON progress sync-live, and POST /sync.
    for (actor, cid, pid, expected) in [
        (&owner, chat1_id, 0, 422),
        (&owner, chat1_id, smart_id, 422),
        (&owner, chat1_id, stranger_pl_id, 404),
        (&viewer, viewer_chat_id, shared_viewer_pl_id, 403),
    ] {
        app.post(format!("/media/chats/{cid}/sync-live"))
            .acting_as(actor)
            .json(json!({ "all_history": true, "playlist_id": pid }))
            .await
            .assert_status(expected);
        app.post(format!("/media/chats/{cid}/sync"))
            .acting_as(actor)
            .json(json!({
                "playlist_id": pid,
                "tracks": [{ "external_message_id": 1, "title": "Track 1" }]
            }))
            .await
            .assert_status(expected);
        let ndjson = app
            .post(format!("/media/chats/{cid}/sync-live"))
            .acting_as(actor)
            .json(json!({ "all_history": true, "progress": true, "playlist_id": pid }))
            .await;
        ndjson.assert_ok().assert_header("content-type", "application/x-ndjson");
        let last: serde_json::Value = serde_json::from_str(ndjson.text().lines().last().unwrap())?;
        assert_eq!(last["stage"], "error");
        assert_eq!(last["status"], expected);
    }

    // Seed 50 tracks without playlist first, then sync full history into `pl_id`.
    let initial =
        media_library::sync_chat_live_with_backend(&owner, chat1_id, None, false, Some(50), None, &backend1).await?;
    assert_eq!(initial.inserted, 50);
    assert_eq!(initial.playlist_added, 0);

    let full_to_pl =
        media_library::sync_chat_live_with_backend(&owner, chat1_id, None, false, None, Some(pl_id), &backend1).await?;
    assert_eq!(full_to_pl.inserted, 90);
    assert_eq!(full_to_pl.playlist_added, 140);
    assert!(full_to_pl.chat.history_complete);

    // Re-syncing the same channel into the same playlist is idempotent.
    let resync =
        media_library::sync_chat_live_with_backend(&owner, chat1_id, None, false, None, Some(pl_id), &backend1).await?;
    assert_eq!(resync.inserted, 0);
    assert_eq!(resync.playlist_added, 0);

    // Syncing an already-completed channel with all_history into a fresh playlist attaches ALL 140 tracks.
    let fresh_all = app
        .post("/media/playlists")
        .acting_as(&owner)
        .json(json!({ "name": "Fresh All", "kind": "manual" }))
        .await;
    fresh_all.assert_created();
    let fresh_all_id: i64 = fresh_all.json()["id"].as_str().unwrap().parse()?;
    let attach_all =
        media_library::sync_chat_live_with_backend(&owner, chat1_id, None, false, None, Some(fresh_all_id), &backend1)
            .await?;
    assert_eq!(attach_all.inserted, 0);
    assert_eq!(attach_all.playlist_added, 140);

    // Syncing an already-completed channel with bounded limit attaches ONLY the latest 10 tracks.
    let fresh_ten = app
        .post("/media/playlists")
        .acting_as(&owner)
        .json(json!({ "name": "Fresh Ten", "kind": "manual" }))
        .await;
    fresh_ten.assert_created();
    let fresh_ten_id: i64 = fresh_ten.json()["id"].as_str().unwrap().parse()?;
    let attach_ten = media_library::sync_chat_live_with_backend(
        &owner,
        chat1_id,
        None,
        false,
        Some(10),
        Some(fresh_ten_id),
        &backend1,
    )
    .await?;
    assert_eq!(attach_ten.inserted, 0);
    assert_eq!(attach_ten.playlist_added, 10);

    // Syncing a second channel into `pl_id` appends all 15 tracks with contiguous positions 0..154.
    let second_to_pl =
        media_library::sync_chat_live_with_backend(&owner, chat2_id, None, false, None, Some(pl_id), &backend2).await?;
    assert_eq!(second_to_pl.inserted, 15);
    assert_eq!(second_to_pl.playlist_added, 15);

    let detail = app.get(format!("/media/playlists/{pl_id}")).acting_as(&owner).await;
    detail.assert_ok();
    assert_eq!(detail.json()["tracks"].as_array().unwrap().len(), 155);
    let positions: Vec<i32> =
        db::query!("SELECT position FROM media_playlist_tracks WHERE playlist_id = {pl_id} ORDER BY position ASC")
            .select()
            .await?
            .into_iter()
            .map(|r| r.try_get::<i32>("position"))
            .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(positions, (0..155).collect::<Vec<i32>>());

    let ten_detail = app
        .get(format!("/media/playlists/{fresh_ten_id}"))
        .acting_as(&owner)
        .await;
    ten_detail.assert_ok();
    let ten_body = ten_detail.json();
    let ten_titles: Vec<&str> = ten_body["tracks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["title"].as_str().unwrap())
        .collect();
    assert_eq!(ten_titles.len(), 10);
    assert_eq!(ten_titles[0], "C1 140");
    assert_eq!(ten_titles[9], "C1 131");

    Ok(())
}

#[laravel::test(app = tus_app::isolated_tus_app)]
async fn telegram_music_sync_switches_connection_relinks_tracks_and_preserves_state_on_inaccessible_account(
    app: Application,
) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let stranger = User::factory().create().await?;
    let owner_id = i64::try_from(owner.id)?;
    let sid_a = create_authorized_session_with_default(owner_id, 940_001, 4, true).await?;
    let sid_b = create_authorized_session_with_default(owner_id, 940_002, 4, false).await?;
    let sid_c = create_authorized_session_with_default(owner_id, 940_003, 4, false).await?;
    let stranger_sid = create_authorized_session_with_default(i64::try_from(stranger.id)?, 940_099, 4, true).await?;

    let chat_ext = "-100999777";
    let chat = media_library::upsert_chat(
        &owner,
        UpsertMediaChatInput {
            session_id: Some(sid_a),
            peer_kind: "channel".into(),
            external_chat_id: chat_ext.into(),
            title: "Choices".into(),
            username: None,
        },
    )
    .await?;
    let chat_id: i64 = chat.id.parse()?;

    let backend_a = MockTelegramBackend {
        messages: Arc::new(std::sync::Mutex::new(vec![
            sample_audio_msg(101, chat_ext, 70101, "First Choice", b"ref_a1"),
            sample_audio_msg(102, chat_ext, 70102, "Second Choice", b"ref_a2"),
        ])),
        ..Default::default()
    };

    let sync_a =
        media_library::sync_chat_live_with_backend(&owner, chat_id, Some(sid_a), false, None, None, &backend_a).await?;
    assert_eq!(sync_a.inserted, 2);
    assert_eq!(sync_a.relinked, 0);
    assert!(sync_a.chat.history_complete);

    let tracks_a = app.get("/media/tracks").acting_as(&owner).await;
    tracks_a.assert_ok();
    let track_101 = tracks_a.json()["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["external_message_id"].as_i64() == Some(101))
        .unwrap()
        .clone();
    let track_101_id = track_101["id"].as_str().unwrap().to_owned();
    let old_doc_id = track_101["telegram_document_id"].as_str().unwrap().to_owned();

    app.patch(format!("/media/tracks/{track_101_id}/preferences"))
        .acting_as(&owner)
        .json(json!({ "favorite": true }))
        .await
        .assert_ok();

    let pl_res = app
        .post("/media/playlists")
        .acting_as(&owner)
        .json(json!({ "name": "Choices Picks", "kind": "manual" }))
        .await;
    pl_res.assert_created();
    let pl_id = pl_res.json()["id"].as_str().unwrap().to_owned();
    app.post(format!("/media/playlists/{pl_id}/tracks"))
        .acting_as(&owner)
        .json(json!({ "op": "add", "track_ids": [track_101_id] }))
        .await
        .assert_ok();

    // Syncing with an authorized connection that cannot read the channel fails without mutating media_chats.
    let backend_c = MockTelegramBackend {
        fail_chat_ids: vec![chat_ext.into()],
        ..Default::default()
    };
    let inaccessible =
        media_library::sync_chat_live_with_backend(&owner, chat_id, Some(sid_c), false, None, None, &backend_c)
            .await
            .unwrap_err();
    assert_eq!(inaccessible.status().as_u16(), 404);
    let unchanged_chat = media_library::list_chats(&owner).await?.remove(0);
    assert_eq!(unchanged_chat.session_id.as_deref(), Some(sid_a.to_string().as_str()));
    assert!(unchanged_chat.history_complete);

    // Passing a stranger's authorized session ID as override fails with 404.
    let foreign_override =
        media_library::sync_chat_live_with_backend(&owner, chat_id, Some(stranger_sid), false, None, None, &backend_c)
            .await
            .unwrap_err();
    assert_eq!(foreign_override.status().as_u16(), 404);

    // Disconnecting sid_a makes streaming the old document locator fail with 409.
    db::query!(
        "UPDATE telegram_sessions
         SET state='invalidated', encrypted_snapshot=NULL, verified_home_dc=NULL, is_default=FALSE, owner_token=NULL
         WHERE id={sid_a}"
    )
    .update()
    .await?;
    app.get(format!("/telegram/documents/{old_doc_id}/stream"))
        .acting_as(&owner)
        .header("accept", "application/json")
        .await
        .assert_status(409);

    // Syncing with sid_b switches the chat atomically, relinks existing tracks, and inserts new tracks.
    let payload_b = vec![42_u8; 1024];
    let backend_b = MockTelegramBackend {
        messages: Arc::new(std::sync::Mutex::new(vec![
            sample_audio_msg(101, chat_ext, 70101, "First Choice", b"ref_b1"),
            sample_audio_msg(102, chat_ext, 70102, "Second Choice", b"ref_b2"),
            sample_audio_msg(103, chat_ext, 70103, "Third Choice", b"ref_b3"),
        ])),
        payload: Arc::new(payload_b.clone()),
        ..Default::default()
    };
    let sync_b =
        media_library::sync_chat_live_with_backend(&owner, chat_id, Some(sid_b), false, None, None, &backend_b).await?;
    assert_eq!(sync_b.inserted, 1);
    assert_eq!(sync_b.relinked, 2);
    assert_eq!(sync_b.chat.session_id.as_deref(), Some(sid_b.to_string().as_str()));
    assert_eq!(sync_b.chat.synced_track_count, 3);
    assert!(sync_b.chat.history_complete);

    let tracks_b = app.get("/media/tracks").acting_as(&owner).await;
    tracks_b.assert_ok();
    let list_b = tracks_b.json()["data"].as_array().unwrap().clone();
    assert_eq!(list_b.len(), 3);
    for track in &list_b {
        let doc_id: i64 = track["telegram_document_id"].as_str().unwrap().parse()?;
        let doc_session = db::query!("SELECT session_id FROM telegram_chat_documents WHERE id = {doc_id}")
            .scalar::<i64>()
            .await?;
        assert_eq!(doc_session, Some(sid_b));
    }

    let updated_101 = list_b
        .iter()
        .find(|t| t["id"].as_str() == Some(track_101_id.as_str()))
        .unwrap();
    assert_eq!(updated_101["favorite"].as_bool(), Some(true));
    let new_doc_id: i64 = updated_101["telegram_document_id"].as_str().unwrap().parse()?;
    assert_ne!(new_doc_id.to_string(), old_doc_id);

    let pl_detail = app.get(format!("/media/playlists/{pl_id}")).acting_as(&owner).await;
    pl_detail.assert_ok();
    assert_eq!(pl_detail.json()["tracks"].as_array().unwrap().len(), 1);
    assert_eq!(
        pl_detail.json()["tracks"][0]["id"].as_str(),
        Some(track_101_id.as_str())
    );

    let stream = stream_document_range_with_backend(&owner, new_doc_id, Some("bytes=0-127"), false, &backend_b).await?;
    assert_eq!(stream.status_code, 206);
    assert_eq!(stream.bytes, payload_b[..128].to_vec());

    // Re-syncing on sid_b is idempotent.
    let resync_b =
        media_library::sync_chat_live_with_backend(&owner, chat_id, Some(sid_b), false, None, None, &backend_b).await?;
    assert_eq!(resync_b.inserted, 0);
    assert_eq!(resync_b.relinked, 0);

    Ok(())
}
