#[path = "support/tus_app.rs"]
mod tus_app;
use tus_app::isolated_tus_app;

use app::{
    config::SpoolStorage,
    domains::{
        catalog::{self, BulkAction, BulkItem, ItemKind},
        storage::reconciliation,
        telegram::{
            deletion::{self, DeletionTransport, Mode},
            orchestration::{self, SessionCandidate},
            provider::{self, UploadBinding, UploadDestination},
            publication::{self, MessageLocator, PublicationTransport, PublishRequest, RemoteDocument},
            registry::{self, ConnectionKind},
            remote_audit::{self, Outcome as AuditOutcome},
        },
        transfers::{
            ByteCount, FileSize,
            durable::{
                self, UploadId,
                pipeline::{self, PartTransport, PartUpload, SendError, TickOutcome},
                spool::{CacheTick, Spool},
            },
        },
    },
    models::User,
};
use laravel::{db, testing::prelude::*};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    num::NonZeroU32,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering},
    },
};

const PART: usize = 524_288;

async fn authorized_session_with_destination(
    owner: i64,
    kind: ConnectionKind,
    account: i64,
    destination_kind: &str,
    destination_chat_id: Option<i64>,
    with_proxy: bool,
) -> laravel::Result<i64> {
    let id = registry::create(owner, kind).await?;
    let proxy_id = if with_proxy {
        let proxy_name = format!("proxy-{id}");
        let row = db::query!(
            "INSERT INTO telegram_proxies (user_id, name, encrypted_route, enabled)
             VALUES ({owner}, {proxy_name}, 'synthetic-proxy-route', true)
             RETURNING id"
        )
        .insert_returning()
        .await?
        .expect("proxy row");
        Some(row.try_get::<i64>("id")?)
    } else {
        None
    };
    db::query!(
        "UPDATE telegram_sessions
         SET state = 'authorized',
             telegram_account_id = {account},
             verified_home_dc = 2,
             encrypted_snapshot = 'synthetic-fixture',
             destination_kind = {destination_kind},
             destination_chat_id = {destination_chat_id},
             proxy_id = {proxy_id}
         WHERE id = {id}"
    )
    .update()
    .await?;
    Ok(id)
}

async fn create_and_upload_bound(
    app: &Application,
    user: &User,
    spool: &Spool,
    session: i64,
    size: usize,
    payload: Vec<u8>,
) -> laravel::Result<(UploadId, UploadBinding)> {
    let res = app
        .post("/tus")
        .acting_as(user)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", size.to_string())
        .header("roxifile-telegram-session", session.to_string())
        .await;
    res.assert_created();
    let owner = i64::try_from(user.id)?;
    let public_id = res.header("location").unwrap().rsplit('/').next().unwrap();
    let id = durable::tus_info(owner, public_id).await?.id;
    let binding = provider::read(owner, id).await?.expect("upload binding");

    let ingress = durable::acquire_ingress(owner, id, 60).await?;
    spool.append_ingress(&ingress, ByteCount::ZERO, payload).await?;
    durable::release_ingress(&ingress).await?;
    assert_eq!(durable::tus_info(owner, public_id).await?.offset.get(), size as u64);
    Ok((id, binding))
}

struct MockDestinationTransport {
    binding: UploadBinding,
    scope: String,
    data: Vec<u8>,
    message_id: i32,
    document_id: i64,
    spoof_locator_destination: Option<UploadDestination>,
    deleted: AtomicBool,
    deletes: AtomicUsize,
    random_id: AtomicI64,
    intent: Mutex<Option<(String, String)>>,
}

impl MockDestinationTransport {
    fn new(binding: UploadBinding, data: Vec<u8>, message_id: i32, document_id: i64) -> Self {
        Self {
            binding,
            scope: binding.scope(),
            data,
            message_id,
            document_id,
            spoof_locator_destination: None,
            deleted: AtomicBool::new(false),
            deletes: AtomicUsize::new(0),
            random_id: AtomicI64::new(0),
            intent: Mutex::new(None),
        }
    }

    fn with_spoofed_destination(mut self, destination: UploadDestination) -> Self {
        self.spoof_locator_destination = Some(destination);
        self
    }
}

impl PartTransport for MockDestinationTransport {
    fn scope(&self) -> &str {
        &self.scope
    }
    async fn send(&self, part: PartUpload, data: Vec<u8>) -> Result<(), SendError> {
        let start = part.index.get() as usize * PART;
        let end = (start + PART).min(self.data.len());
        assert_eq!(data, self.data[start..end]);
        Ok(())
    }
}

impl PublicationTransport for MockDestinationTransport {
    type Location = i32;
    fn scope(&self) -> &str {
        &self.scope
    }
    async fn preflight(&self) -> laravel::Result<()> {
        Ok(())
    }
    async fn publish(&self, r: &PublishRequest) -> laravel::Result<i32> {
        self.random_id.store(r.random_id, Ordering::SeqCst);
        *self.intent.lock().unwrap() = Some((r.filename.clone(), r.caption.clone()));
        Ok(self.message_id)
    }
    async fn inspect(&self, id: i32) -> laravel::Result<RemoteDocument<i32>> {
        assert_eq!(id, self.message_id);
        let (filename, caption) = self.intent.lock().unwrap().clone().unwrap_or_else(|| {
            let transfer = self.binding.transfer.get();
            let rid = self.random_id.load(Ordering::SeqCst);
            (format!("roxifile-{transfer}.bin"), format!("RoxiFile upload {rid}"))
        });
        Ok(RemoteDocument {
            locator: MessageLocator {
                destination: self.spoof_locator_destination.unwrap_or(self.binding.destination),
                account_id: self.binding.account_id,
                message_id: id,
                document_id: self.document_id,
                dc_id: self.binding.dc_id,
            },
            size: FileSize::new(self.data.len() as u64)?,
            filename,
            caption,
            location: id,
        })
    }
    async fn read_chunk(&self, location: &i32, offset: i64) -> laravel::Result<Vec<u8>> {
        assert_eq!(*location, self.message_id);
        let start = usize::try_from(offset).map_err(|_| laravel::abort(500))?;
        let end = (start + PART).min(self.data.len());
        Ok(self.data[start..end].to_vec())
    }
}

impl DeletionTransport for MockDestinationTransport {
    async fn delete_message(&self, id: i32) -> laravel::Result<()> {
        assert_eq!(id, self.message_id);
        self.deleted.store(true, Ordering::SeqCst);
        self.deletes.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
    async fn absent(&self, id: i32) -> laravel::Result<bool> {
        assert_eq!(id, self.message_id);
        Ok(self.deleted.load(Ordering::SeqCst))
    }
}

async fn forward_all(spool: &Spool, transport: &MockDestinationTransport, b: UploadBinding) -> laravel::Result<()> {
    let width = NonZeroU32::new(4).unwrap();
    loop {
        let report = pipeline::tick(spool, transport, b.user_id, b.transfer, "test-worker", width).await?;
        if report.outcome == TickOutcome::ReadyToPublish {
            return Ok(());
        }
        assert!(
            matches!(report.outcome, TickOutcome::Progress),
            "unexpected tick outcome: {:?}",
            report.outcome
        );
    }
}

#[laravel::test(app = isolated_tus_app)]
async fn personal_private_channel_and_group_publication_verify_audit_and_delete(
    app: Application,
) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id)?;
    let spool = app.config().section::<SpoolStorage>().open()?;

    // 1. Personal connection targeting a private channel.
    let chan_id = -1001999888777_i64;
    let channel_session =
        authorized_session_with_destination(owner, ConnectionKind::Personal, 81001, "channel", Some(chan_id), true)
            .await?;
    let size = PART + 25;
    let data = vec![0x5a; size];
    let (id, binding) = create_and_upload_bound(&app, &user, &spool, channel_session, size, data.clone()).await?;
    assert_eq!(binding.destination, UploadDestination::Channel(chan_id));
    assert_eq!(binding.destination_key(), format!("telegram:channel:81001/{chan_id}"));

    let transport = MockDestinationTransport::new(binding, data.clone(), 401, 900401);
    forward_all(&spool, &transport, binding).await?;
    let locator = publication::publish_and_verify(&spool, &transport, binding).await?;
    assert_eq!(locator.destination, UploadDestination::Channel(chan_id));
    assert_eq!(locator.key(), format!("telegram:channel:81001/{chan_id}:401:900401:2"));

    let tid = id.get();
    let verified = app.get("/files/verified").acting_as(&user).await;
    verified.assert_ok();
    let files = verified.json()["data"].as_array().cloned().unwrap_or_default();
    assert_eq!(files.len(), 1);

    let audit = reconciliation::audit_one(owner, tid).await?;
    assert!(audit.connection_available);
    assert!(audit.findings.is_empty(), "findings: {:?}", audit.findings);
    assert_eq!(
        remote_audit::audit(&transport, binding, true).await?,
        AuditOutcome::ContentMatches
    );

    // Changing the session destination afterwards must not mutate existing upload binding.
    db::query!("UPDATE telegram_sessions SET destination_chat_id = -1007776665554 WHERE id = {channel_session}")
        .update()
        .await?;
    assert!(reconciliation::audit_one(owner, tid).await?.findings.is_empty());
    assert_eq!(
        remote_audit::audit(&transport, binding, false).await?,
        AuditOutcome::MetadataMatches
    );

    // Trash & purge, then settle remote deletion against the original channel binding.
    let file_id = db::query!("SELECT id FROM files WHERE object_id = {tid} AND user_id = {owner}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let item = BulkItem {
        kind: ItemKind::File,
        id: file_id,
    };
    catalog::bulk_edit(&user, &[item], BulkAction::Trash).await?;
    catalog::purge(&user, &[item]).await?;
    deletion::settle(&spool, &transport, binding, Mode::Dispatch).await?;
    assert_eq!(transport.deletes.load(Ordering::SeqCst), 1);
    assert_eq!(
        db::query!("SELECT state FROM storage_object_deletion_requests WHERE object_id = {tid}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("verified")
    );

    // 2. Personal connection targeting a private group.
    let group_id = -555444333_i64;
    let group_session =
        authorized_session_with_destination(owner, ConnectionKind::Personal, 81002, "group", Some(group_id), true)
            .await?;
    let group_data = vec![0x3c; size];
    let (gid, g_binding) =
        create_and_upload_bound(&app, &user, &spool, group_session, size, group_data.clone()).await?;
    assert_eq!(g_binding.destination, UploadDestination::Group(group_id));
    assert_eq!(g_binding.destination_key(), format!("telegram:group:81002/{group_id}"));

    let g_transport = MockDestinationTransport::new(g_binding, group_data, 502, 900502);
    forward_all(&spool, &g_transport, g_binding).await?;
    let g_locator = publication::publish_and_verify(&spool, &g_transport, g_binding).await?;
    assert_eq!(g_locator.destination, UploadDestination::Group(group_id));
    assert_eq!(g_locator.key(), format!("telegram:group:81002/{group_id}:502:900502:2"));
    assert!(reconciliation::audit_one(owner, gid.get()).await?.findings.is_empty());
    assert_eq!(
        remote_audit::audit(&g_transport, g_binding, true).await?,
        AuditOutcome::ContentMatches
    );
    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn authorized_bot_channel_and_group_publication_and_fail_closed_checks(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id)?;
    let spool = app.config().section::<SpoolStorage>().open()?;

    // 1. Authorized Bot with default Saved Messages target MUST still be rejected.
    let bad_bot =
        authorized_session_with_destination(owner, ConnectionKind::Bot, 82001, "saved_messages", None, true).await?;
    app.post("/tus")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", "524292")
        .header("roxifile-telegram-session", bad_bot.to_string())
        .await
        .assert_status(404);

    // 2. Authorized Bot targeting a private channel MUST appear in transfer status and run end-to-end.
    let chan_id = -1001888777666_i64;
    let bot_chan =
        authorized_session_with_destination(owner, ConnectionKind::Bot, 82002, "channel", Some(chan_id), true).await?;
    let status = app.get("/transfers/status").acting_as(&user).await;
    status.assert_ok();
    let eligible_conns: Vec<String> = status.json()["connections"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect();
    assert!(!eligible_conns.contains(&bad_bot.to_string()));
    assert!(eligible_conns.contains(&bot_chan.to_string()));

    let size = PART + 17;
    let data = vec![0x7e; size];
    let (id, binding) = create_and_upload_bound(&app, &user, &spool, bot_chan, size, data.clone()).await?;
    assert_eq!(binding.destination, UploadDestination::Channel(chan_id));

    // Durable work discovery and orchestration must include this authorized bot session.
    assert_eq!(provider::next_ready(owner, bot_chan, 2).await?, Some(binding));
    let cands = orchestration::candidates(0).await?;
    assert!(cands.contains(&SessionCandidate {
        user_id: owner,
        session_id: bot_chan,
        dc_id: 2,
    }));
    assert!(
        orchestration::is_ready(
            SessionCandidate {
                user_id: owner,
                session_id: bot_chan,
                dc_id: 2,
            },
            false
        )
        .await?
    );

    let transport = MockDestinationTransport::new(binding, data.clone(), 603, 900603);
    forward_all(&spool, &transport, binding).await?;
    assert_eq!(provider::next_publication(owner, bot_chan, 2).await?, Some(binding));

    let locator = publication::publish_and_verify(&spool, &transport, binding).await?;
    assert_eq!(locator.key(), format!("telegram:channel:82002/{chan_id}:603:900603:2"));
    let tid = id.get();
    let db_digest = db::query!("SELECT verified_digest FROM upload_transfers WHERE id = {tid}")
        .scalar::<Vec<u8>>()
        .await?
        .unwrap();
    assert_eq!(db_digest, Sha256::digest(&data).as_slice());

    let audit = reconciliation::audit_one(owner, tid).await?;
    assert!(audit.connection_available);
    assert!(audit.findings.is_empty(), "findings: {:?}", audit.findings);
    assert_eq!(
        remote_audit::audit(&transport, binding, true).await?,
        AuditOutcome::ContentMatches
    );

    // Retire spool -> test durable download cache rehydration from bot channel target.
    spool.request_verified_retirement(owner, id).await?;
    assert_eq!(spool.retire_spools().await?.cleaned, 1);
    spool.request_cache(owner, tid).await?;
    assert_eq!(provider::next_download(owner, bot_chan, 2).await?, Some(binding));
    assert_eq!(
        spool.fill_cache_parallel(&transport, binding, 2).await?,
        CacheTick::Ready
    );

    // Trash, purge, and settle remote deletion via the bot transport.
    let file_id = db::query!("SELECT id FROM files WHERE object_id = {tid} AND user_id = {owner}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let item = BulkItem {
        kind: ItemKind::File,
        id: file_id,
    };
    catalog::bulk_edit(&user, &[item], BulkAction::Trash).await?;
    catalog::purge(&user, &[item]).await?;
    deletion::settle(&spool, &transport, binding, Mode::Dispatch).await?;
    assert_eq!(transport.deletes.load(Ordering::SeqCst), 1);

    // 3. Cross-destination spoofing must fail closed into needs_review with zero catalog rows.
    let bot_group =
        authorized_session_with_destination(owner, ConnectionKind::Bot, 82003, "group", Some(-444333222), true).await?;
    let (spoof_id, spoof_binding) = create_and_upload_bound(&app, &user, &spool, bot_group, size, data.clone()).await?;
    let spoof_transport = MockDestinationTransport::new(spoof_binding, data, 704, 900704)
        .with_spoofed_destination(UploadDestination::Channel(-1009999999999));
    forward_all(&spool, &spoof_transport, spoof_binding).await?;
    assert!(
        publication::publish_and_verify(&spool, &spoof_transport, spoof_binding)
            .await
            .is_err()
    );

    let sid = spoof_id.get();
    let finalization = durable::read_finalization(owner, spoof_id).await?;
    assert_eq!(finalization.state, "needs_review");
    let catalog_count = db::query!("SELECT count(*) FROM files WHERE object_id = {sid}")
        .scalar::<i64>()
        .await?;
    assert_eq!(catalog_count, Some(0));

    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn saved_messages_backward_compatibility_preserved(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id)?;
    let spool = app.config().section::<SpoolStorage>().open()?;
    let session =
        authorized_session_with_destination(owner, ConnectionKind::Personal, 83001, "saved_messages", None, true)
            .await?;

    let size = PART + 9;
    let data = vec![0x2b; size];
    let (id, binding) = create_and_upload_bound(&app, &user, &spool, session, size, data.clone()).await?;
    assert_eq!(binding.destination, UploadDestination::SavedMessages);
    assert_eq!(binding.destination_key(), "telegram:saved_messages:83001");

    let transport = MockDestinationTransport::new(binding, data, 805, 900805);
    forward_all(&spool, &transport, binding).await?;
    let locator = publication::publish_and_verify(&spool, &transport, binding).await?;
    assert_eq!(locator.key(), "telegram:saved_messages:83001:805:900805:2");

    let tid = id.get();
    let files_res = app.get("/files/verified").acting_as(&user).await;
    files_res.assert_ok();
    let list: Vec<Value> = files_res.json()["data"].as_array().cloned().unwrap_or_default();
    assert_eq!(list.len(), 1);
    assert!(reconciliation::audit_one(owner, tid).await?.findings.is_empty());
    assert_eq!(
        remote_audit::audit(&transport, binding, true).await?,
        AuditOutcome::ContentMatches
    );
    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn manual_recipient_requires_a_matching_drive_session_and_peer_before_publication(
    app: Application,
) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id)?;
    let spool = app.config().section::<SpoolStorage>().open()?;
    let session =
        authorized_session_with_destination(owner, ConnectionKind::Personal, 91001, "saved_messages", None, true)
            .await?;
    for (kind, peer, expected) in [
        ("private_chat", 91002_i64, UploadDestination::PrivateChat(91002)),
        ("bot_chat", 91003_i64, UploadDestination::BotChat(91003)),
    ] {
        let drive = db::query!(
            "INSERT INTO telegram_drives
            (session_id,user_id,label,destination_kind,destination_chat_id,destination_title,confirmed_sender_id)
            VALUES ({session},{owner},'Recipient',{kind},{peer},'Recipient',91001) RETURNING id"
        )
        .scalar::<i64>()
        .await?
        .unwrap();
        let status = app.get("/transfers/status").acting_as(&user).await;
        status.assert_ok();
        let drive_id = drive.to_string();
        let recipient_id = peer.to_string();
        assert!(
            status.json()["drives"]
                .as_array()
                .unwrap()
                .iter()
                .any(|d| d["id"] == drive_id && d["recipient_id"] == recipient_id && d["is_default"] == false)
        );
        let request = || {
            app.post("/tus")
                .acting_as(&user)
                .header("tus-resumable", "1.0.0")
                .header("upload-length", "1024")
                .header("roxifile-telegram-session", session.to_string())
        };
        request()
            .header("roxifile-telegram-recipient", peer.to_string())
            .await
            .assert_status(400);
        let manual = || request().header("roxifile-telegram-drive", drive.to_string());
        manual().await.assert_status(409);
        manual()
            .header("roxifile-telegram-recipient", "99999")
            .await
            .assert_status(409);
        manual()
            .header("roxifile-telegram-recipient", "-1")
            .await
            .assert_status(400);
        db::query!("UPDATE telegram_drives SET confirmed_sender_id=91999 WHERE id={drive}")
            .update()
            .await?;
        manual()
            .header("roxifile-telegram-recipient", peer.to_string())
            .await
            .assert_status(409);
        db::query!("UPDATE telegram_drives SET confirmed_sender_id=91001 WHERE id={drive}")
            .update()
            .await?;
        let response = manual().header("roxifile-telegram-recipient", peer.to_string()).await;
        response.assert_created();
        let public_id = response.header("location").unwrap().rsplit('/').next().unwrap();
        let id = durable::tus_info(owner, public_id).await?.id;
        let binding = provider::read(owner, id).await?.unwrap();
        assert_eq!(binding.destination, expected);
        assert_eq!(binding.managed_generation, None);
        let data = vec![0x45; 1024];
        let ingress = durable::acquire_ingress(owner, id, 60).await?;
        spool.append_ingress(&ingress, ByteCount::ZERO, data.clone()).await?;
        durable::release_ingress(&ingress).await?;
        let transport = MockDestinationTransport::new(binding, data, peer as i32, peer + 1000);
        forward_all(&spool, &transport, binding).await?;
        assert_eq!(provider::next_publication(owner, session, 2).await?, Some(binding));
        let other = UploadBinding {
            destination: UploadDestination::PrivateChat(91999),
            ..binding
        };
        let wrong_transport = MockDestinationTransport::new(other, vec![0x45; 1024], 12, 13);
        assert!(
            publication::publish_and_verify(&spool, &wrong_transport, binding)
                .await
                .is_err()
        );
        assert_eq!(wrong_transport.random_id.load(Ordering::SeqCst), 0);
        let locator = publication::publish_and_verify(&spool, &transport, binding).await?;
        assert_eq!(locator.destination, expected);
        assert_eq!(
            remote_audit::audit(&transport, binding, true).await?,
            AuditOutcome::ContentMatches
        );
    }
    let (_, fallback) = create_and_upload_bound(&app, &user, &spool, session, 1024, vec![0x42; 1024]).await?;
    assert_eq!(fallback.destination, UploadDestination::SavedMessages);
    Ok(())
}
