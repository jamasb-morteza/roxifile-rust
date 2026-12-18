#[path = "support/tus_app.rs"]
mod tus_app;
use tus_app::isolated_tus_app;

use app::{
    config::SpoolStorage,
    domains::{
        networking::{proxy::ProxyRoute, proxy_registry},
        telegram::{
            actions::{
                managed_channels::{self, ChannelProof},
                managed_uploads, pairings,
            },
            provider::{self, UploadBinding, UploadDestination},
            publication::{
                self, FileReferenceExpired, MessageLocator, PublicationTransport, PublishRequest, RemoteDocument,
                RemoteReadError,
            },
        },
        transfers::{
            FileSize,
            durable::{
                self, UploadId,
                pipeline::{self, PartTransport, PartUpload, SendError, TickOutcome},
                spool::CacheTick,
            },
        },
    },
    models::User,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use laravel::{db, testing::prelude::*};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    num::NonZeroU32,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

const PART_SIZE: usize = 524_288;

async fn setup_managed_service(
    app: &Application,
    admin: &User,
    telegram_account_id: i64,
    quota_mib: i64,
    max_file_mib: i64,
    max_users: i64,
    allow_channel_drives: bool,
) -> laravel::Result<(i64, i64)> {
    let admin_id = i64::try_from(admin.id)?;
    db::query!("INSERT INTO account_administrators (user_id) VALUES ({admin_id}) ON CONFLICT DO NOTHING")
        .insert()
        .await?;

    let created = app
        .post("/account/telegram-connections")
        .acting_as(admin)
        .json(json!({ "kind": "personal", "label": "Managed Service" }))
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
        "Managed acceptance proxy",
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

    let updated = app
        .patch(format!("/admin/managed-telegram-accounts/{managed_id}"))
        .acting_as(admin)
        .json(json!({
            "label": "RoxiFile Managed",
            "username": "roxifile_service",
            "quota_mib": quota_mib,
            "max_file_mib": max_file_mib,
            "max_users": max_users,
            "state": "pairing",
            "allow_channel_drives": allow_channel_drives
        }))
        .await;
    updated.assert_ok();

    db::query!("UPDATE managed_telegram_accounts SET username_verified_at=clock_timestamp() WHERE id={managed_id}")
        .update()
        .await?;

    Ok((managed_id, session_id))
}

async fn pair_quick_drive(
    app: &Application,
    user: &User,
    service_session_id: i64,
    service_telegram_id: i64,
    peer_id: i64,
) -> laravel::Result<(i64, i64)> {
    let start = app.post("/account/telegram-pairings").acting_as(user).await;
    start.assert_created();
    let start_json = start.json();
    let pairing_id: i64 = start_json["id"].as_str().unwrap().parse()?;
    let code = start_json["code"].as_str().unwrap();
    assert!(pairings::observe(service_session_id, service_telegram_id, peer_id, code).await?);
    let confirmed = app
        .post(format!("/account/telegram-pairings/{pairing_id}/confirm"))
        .acting_as(user)
        .json(json!({ "peer_id": peer_id.to_string() }))
        .await;
    confirmed.assert_ok();
    let drive_id: i64 = confirmed.json()["drive_id"].as_str().unwrap().parse()?;
    Ok((pairing_id, drive_id))
}

struct ChannelTarget<'a> {
    chat_id: i64,
    label: &'a str,
    title: &'a str,
}

async fn connect_channel_drive(
    app: &Application,
    user: &User,
    service_session_id: i64,
    service_telegram_id: i64,
    peer_id: i64,
    target: ChannelTarget<'_>,
) -> laravel::Result<i64> {
    let start = app
        .post("/account/telegram-channel-drives/challenges")
        .acting_as(user)
        .json(json!({ "label": target.label }))
        .await;
    start.assert_created();
    let body = start.json();
    let challenge_id: i64 = body["id"].as_str().unwrap().parse()?;
    let code = body["code"].as_str().unwrap();
    assert!(
        managed_channels::observe(
            service_session_id,
            service_telegram_id,
            target.chat_id,
            target.title,
            peer_id,
            code,
            ChannelProof::complete(),
        )
        .await?
    );
    let confirm = app
        .post(format!(
            "/account/telegram-channel-drives/challenges/{challenge_id}/confirm"
        ))
        .acting_as(user)
        .json(json!({ "channel_chat_id": target.chat_id.to_string() }))
        .await;
    confirm.assert_ok();
    Ok(confirm.json()["id"].as_str().unwrap().parse()?)
}

struct MemoryParts {
    scope: String,
    payload: Vec<u8>,
}

impl PartTransport for MemoryParts {
    fn scope(&self) -> &str {
        &self.scope
    }
    async fn send(&self, part: PartUpload, data: Vec<u8>) -> Result<(), SendError> {
        let start = (u64::from(part.index.get()) * u64::from(part.part_size)) as usize;
        let end = start + data.len();
        assert_eq!(data.as_slice(), &self.payload[start..end]);
        Ok(())
    }
}

struct MemoryPublication {
    binding: UploadBinding,
    scope: String,
    payload: Vec<u8>,
    message_id: i32,
    document_id: i64,
    sends: AtomicUsize,
    inspections: AtomicUsize,
    reads: Mutex<Vec<(usize, i64)>>,
    expire_once_at_nonzero: bool,
    expired_triggered: AtomicBool,
    replace_doc_on_refresh: bool,
    intent: Mutex<Option<(String, String)>>,
}

impl MemoryPublication {
    fn new(binding: UploadBinding, payload: Vec<u8>, message_id: i32, document_id: i64) -> Self {
        Self {
            binding,
            scope: binding.scope(),
            payload,
            message_id,
            document_id,
            sends: AtomicUsize::new(0),
            inspections: AtomicUsize::new(0),
            reads: Mutex::new(Vec::new()),
            expire_once_at_nonzero: false,
            expired_triggered: AtomicBool::new(false),
            replace_doc_on_refresh: false,
            intent: Mutex::new(None),
        }
    }
}

impl PublicationTransport for MemoryPublication {
    type Location = usize;
    fn scope(&self) -> &str {
        &self.scope
    }
    async fn preflight(&self) -> laravel::Result<()> {
        Ok(())
    }
    async fn publish(&self, req: &PublishRequest) -> laravel::Result<i32> {
        self.sends.fetch_add(1, Ordering::SeqCst);
        assert_eq!(req.size.get(), self.payload.len() as u64);
        let expected_md5 = if self.payload.len() > 10 * 1024 * 1024 {
            String::new()
        } else {
            format!("{:x}", md5::compute(&self.payload))
        };
        assert_eq!(req.md5, expected_md5);
        *self.intent.lock().unwrap() = Some((req.filename.clone(), req.caption.clone()));
        Ok(self.message_id)
    }
    async fn inspect(&self, id: i32) -> laravel::Result<RemoteDocument<usize>> {
        let inspection = self.inspections.fetch_add(1, Ordering::SeqCst) + 1;
        let doc_id = if self.replace_doc_on_refresh && inspection > 1 {
            self.document_id + 1
        } else {
            self.document_id
        };
        let (filename, caption) = self.intent.lock().unwrap().clone().unwrap();
        Ok(RemoteDocument {
            locator: MessageLocator {
                destination: self.binding.destination,
                account_id: self.binding.account_id,
                message_id: id,
                document_id: doc_id,
                dc_id: self.binding.dc_id,
            },
            size: FileSize::new(self.payload.len() as u64)?,
            filename,
            caption,
            location: inspection,
        })
    }
    async fn read_chunk(&self, location: &usize, offset: i64) -> laravel::Result<Vec<u8>> {
        self.reads.lock().unwrap().push((*location, offset));
        let should_expire =
            self.expire_once_at_nonzero && offset > 0 && !self.expired_triggered.swap(true, Ordering::SeqCst);
        if should_expire {
            return Err(FileReferenceExpired.into());
        }
        let start = usize::try_from(offset).unwrap();
        if start >= self.payload.len() {
            return Ok(Vec::new());
        }
        let end = (start + PART_SIZE).min(self.payload.len());
        Ok(self.payload[start..end].to_vec())
    }
}

async fn upload_via_tus(
    app: &Application,
    user: &User,
    managed_drive: Option<i64>,
    personal_session: Option<i64>,
    filename: &str,
    payload: &[u8],
) -> laravel::Result<UploadId> {
    let encoded_name = STANDARD.encode(filename.as_bytes());
    let mut post = app
        .post("/tus")
        .acting_as(user)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", payload.len().to_string())
        .header("upload-metadata", format!("filename {encoded_name}"));
    if let Some(drive) = managed_drive {
        post = post.header("roxifile-managed-drive", drive.to_string());
    } else if let Some(sess) = personal_session {
        post = post.header("roxifile-telegram-session", sess.to_string());
    }
    let created = post.await;
    created.assert_created();
    let public_id = created.header("location").unwrap().rsplit('/').next().unwrap();
    let owner = i64::try_from(user.id)?;

    let chunk_max = 1024 * 1024;
    let mut offset = 0usize;
    while offset < payload.len() {
        let end = (offset + chunk_max).min(payload.len());
        let chunk = &payload[offset..end];
        let digest = format!("sha256 {}", STANDARD.encode(Sha256::digest(chunk)));
        let patch = app
            .patch(format!("/tus/{public_id}"))
            .acting_as(user)
            .header("tus-resumable", "1.0.0")
            .header("upload-offset", offset.to_string())
            .header("upload-checksum", digest)
            .header("content-type", "application/offset+octet-stream")
            .body(chunk.to_vec())
            .await;
        patch.assert_status(204);
        offset = end;
    }

    Ok(durable::tus_info(owner, public_id).await?.id)
}

async fn forward_and_publish_ready(
    app: &Application,
    service_owner_id: i64,
    service_session_id: i64,
    payloads: &[(i64, Vec<u8>, i32, i64)],
) -> laravel::Result<()> {
    let spool = app.config().section::<SpoolStorage>().open()?;
    while let Some(binding) = provider::next_ready(service_owner_id, service_session_id, 2).await? {
        let id = binding.transfer.get();
        let (_, payload, _, _) = payloads.iter().find(|(tid, _, _, _)| *tid == id).unwrap();
        let report = pipeline::tick(
            &spool,
            &MemoryParts {
                scope: binding.scope(),
                payload: payload.clone(),
            },
            binding.user_id,
            binding.transfer,
            "managed-acceptance",
            NonZeroU32::new(4).unwrap(),
        )
        .await?;
        assert_eq!(report.outcome, TickOutcome::ReadyToPublish);
    }
    while let Some(binding) = provider::next_publication(service_owner_id, service_session_id, 2).await? {
        let id = binding.transfer.get();
        let (_, payload, msg_id, doc_id) = payloads.iter().find(|(tid, _, _, _)| *tid == id).unwrap();
        let transport = MemoryPublication::new(binding, payload.clone(), *msg_id, *doc_id);
        let locator = publication::publish_and_verify(&spool, &transport, binding).await?;
        assert_eq!(locator.message_id, *msg_id);
    }
    Ok(())
}

fn search_url(spec: Value) -> String {
    let mut query = url::form_urlencoded::Serializer::new(String::new());
    query.append_pair("spec", &spec.to_string());
    format!("/search/results?{}", query.finish())
}

#[laravel::test(app = isolated_tus_app)]
async fn two_users_share_one_managed_service_with_strict_isolation(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let user_a = User::factory().create().await?;
    let user_b = User::factory().create().await?;
    let admin_id = i64::try_from(admin.id)?;
    let a_id = i64::try_from(user_a.id)?;
    let b_id = i64::try_from(user_b.id)?;

    let (_, service_session) = setup_managed_service(&app, &admin, 995_001, 2048, 256, 10, true).await?;

    let (_, q_a) = pair_quick_drive(&app, &user_a, service_session, 995_001, 710_001).await?;
    let (_, q_b) = pair_quick_drive(&app, &user_b, service_session, 995_001, 710_002).await?;
    let ch_a = connect_channel_drive(
        &app,
        &user_a,
        service_session,
        995_001,
        710_001,
        ChannelTarget {
            chat_id: -1_001_112_223_331,
            label: "Alpha Vault",
            title: "Alpha Private Channel",
        },
    )
    .await?;
    let ch_b = connect_channel_drive(
        &app,
        &user_b,
        service_session,
        995_001,
        710_002,
        ChannelTarget {
            chat_id: -1_001_112_223_332,
            label: "Beta Vault",
            title: "Beta Private Channel",
        },
    )
    .await?;

    // Storage Network lists only each user's managed drives without leaking admin session IDs.
    let net_a = app.get("/storage-network/overview").acting_as(&user_a).await;
    net_a.assert_ok();
    let net_a_json = net_a.json();
    let providers_a = net_a_json["providers"].as_array().unwrap();
    assert!(providers_a.iter().any(|p| p["id"] == format!("telegram:managed:{q_a}")));
    assert!(
        providers_a
            .iter()
            .any(|p| p["id"] == format!("telegram:managed:{ch_a}"))
    );
    assert!(!providers_a.iter().any(|p| p["id"] == format!("telegram:managed:{q_b}")));
    assert!(
        !providers_a
            .iter()
            .any(|p| p["id"] == format!("telegram:{service_session}"))
    );
    assert_eq!(
        providers_a
            .iter()
            .filter(|p| p["provider_kind"] == "telegram_managed")
            .count(),
        2
    );

    // Personal login and storage for user_a remain isolated.
    let personal_res = app
        .post("/account/telegram-connections")
        .acting_as(&user_a)
        .json(json!({ "kind": "personal", "label": "User A Personal" }))
        .await;
    personal_res.assert_created();
    let personal_session: i64 = personal_res.json()["id"].as_str().unwrap().parse()?;
    db::query!(
        "UPDATE telegram_sessions
         SET state='authorized', telegram_account_id=881001, verified_home_dc=2, encrypted_snapshot='personal'
         WHERE id={personal_session}"
    )
    .update()
    .await?;
    let p_proxy = proxy_registry::create(
        a_id,
        "User A personal proxy",
        &ProxyRoute::parse("socks5://127.0.0.1:2081")?,
    )
    .await?;
    proxy_registry::assign(a_id, personal_session, Some(p_proxy)).await?;

    let payload_qa = vec![0x11_u8; 2048];
    let payload_ca = vec![0x22_u8; 3072];
    let payload_qb = vec![0x33_u8; 2048];
    let payload_cb = vec![0x44_u8; 3072];
    let payload_pa = vec![0x55_u8; 1024];

    let t_qa = upload_via_tus(&app, &user_a, Some(q_a), None, "alpha-quick.bin", &payload_qa).await?;
    let t_ca = upload_via_tus(&app, &user_a, Some(ch_a), None, "alpha-chan.bin", &payload_ca).await?;
    let t_qb = upload_via_tus(&app, &user_b, Some(q_b), None, "beta-quick.bin", &payload_qb).await?;
    let t_cb = upload_via_tus(&app, &user_b, Some(ch_b), None, "beta-chan.bin", &payload_cb).await?;
    let t_pa = upload_via_tus(&app, &user_a, None, Some(personal_session), "personal.bin", &payload_pa).await?;

    // Distinct scopes across users and drive types on the same service account.
    let b_qa = provider::read(a_id, t_qa).await?.unwrap();
    let b_ca = provider::read(a_id, t_ca).await?.unwrap();
    let b_qb = provider::read(b_id, t_qb).await?.unwrap();
    let b_cb = provider::read(b_id, t_cb).await?.unwrap();
    assert_ne!(b_qa.scope(), b_ca.scope());
    assert_ne!(b_qa.scope(), b_qb.scope());
    assert_ne!(b_ca.scope(), b_cb.scope());
    assert_eq!(b_ca.destination, UploadDestination::Channel(-1_001_112_223_331));
    assert_eq!(b_cb.destination, UploadDestination::Channel(-1_001_112_223_332));

    // User A's personal transfer is never queued on the service account.
    let managed_payloads = vec![
        (t_qa.get(), payload_qa.clone(), 1001, 2001),
        (t_ca.get(), payload_ca.clone(), 1002, 2002),
        (t_qb.get(), payload_qb.clone(), 1003, 2003),
        (t_cb.get(), payload_cb.clone(), 1004, 2004),
    ];
    forward_and_publish_ready(&app, admin_id, service_session, &managed_payloads).await?;
    assert!(provider::next_ready(admin_id, service_session, 2).await?.is_none());
    assert_eq!(
        provider::next_ready(a_id, personal_session, 2).await?.unwrap().transfer,
        t_pa
    );
    forward_and_publish_ready(
        &app,
        a_id,
        personal_session,
        &[(t_pa.get(), payload_pa.clone(), 1005, 2005)],
    )
    .await?;

    let obj_qa = t_qa.get();
    let obj_ca = t_ca.get();
    let obj_qb = t_qb.get();
    let file_qa = db::query!("SELECT id FROM files WHERE user_id={a_id} AND object_id={obj_qa}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let file_ca = db::query!("SELECT id FROM files WHERE user_id={a_id} AND object_id={obj_ca}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let file_qb = db::query!("SELECT id FROM files WHERE user_id={b_id} AND object_id={obj_qb}")
        .scalar::<i64>()
        .await?
        .unwrap();

    // Cross-user and admin access to beneficiary files fail closed.
    app.get(format!("/files/{file_qa}/download"))
        .acting_as(&user_b)
        .await
        .assert_status(404);
    app.get(format!("/files/{file_qa}/download"))
        .acting_as(&admin)
        .await
        .assert_status(404);
    app.get(format!("/files/{file_qb}/download"))
        .acting_as(&user_a)
        .await
        .assert_status(404);
    app.get(format!("/files/{file_ca}/properties"))
        .acting_as(&user_b)
        .await
        .assert_status(404);

    // Beneficiary file properties redact admin session ID.
    let props_ca = app.get(format!("/files/{file_ca}/properties")).acting_as(&user_a).await;
    props_ca.assert_ok();
    props_ca
        .assert_json_path("connection_id", json!("managed"))
        .assert_json_path("connection_kind", json!("managed"))
        .assert_json_path("connection_state", json!("available"));

    // Search indexes beneficiary managed files while refusing to expose or filter by admin session ID.
    app.get(search_url(json!({"q": "alpha-chan"})))
        .acting_as(&user_a)
        .await
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.id", json!(file_ca.to_string()));
    app.get(search_url(json!({"q": "beta"})))
        .acting_as(&user_a)
        .await
        .assert_ok()
        .assert_json_count_at("data", 0);
    app.get(search_url(json!({"connection": service_session})))
        .acting_as(&user_a)
        .await
        .assert_ok()
        .assert_json_count_at("data", 0);

    // Registered service session cannot be deleted while active or after invalidation.
    app.delete(format!("/account/telegram-connections/{service_session}"))
        .acting_as(&admin)
        .await
        .assert_status(409);
    app::domains::telegram::rpc::record_invalid_session(admin_id, service_session).await?;
    app.delete(format!("/account/telegram-connections/{service_session}"))
        .acting_as(&admin)
        .await
        .assert_status(409);

    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn concurrent_pairing_confirmation_capacity_channel_claim_and_quota_races(
    app: Application,
) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let user_1 = User::factory().create().await?;
    let user_2 = User::factory().create().await?;
    let user_3 = User::factory().create().await?;

    let (_, service_session) = setup_managed_service(&app, &admin, 995_002, 1, 1, 2, true).await?;

    // 1. Concurrent confirm race on single observed pairing: 1 wins, 1 gets 409.
    let s1 = app.post("/account/telegram-pairings").acting_as(&user_1).await;
    s1.assert_created();
    let s1_json = s1.json();
    let p1: i64 = s1_json["id"].as_str().unwrap().parse()?;
    let code1 = s1_json["code"].as_str().unwrap();
    assert!(pairings::observe(service_session, 995_002, 720_001, code1).await?);
    assert!(!pairings::observe(service_session, 995_002, 720_001, code1).await?);

    let confirm_req = || {
        app.post(format!("/account/telegram-pairings/{p1}/confirm"))
            .acting_as(&user_1)
            .json(json!({ "peer_id": "720001" }))
    };
    let (c_a, c_b) = tokio::join!(confirm_req(), confirm_req());
    let statuses = [c_a.status().as_u16(), c_b.status().as_u16()];
    assert!(
        statuses == [200, 409] || statuses == [409, 200],
        "expected one 200 and one 409, got {statuses:?}"
    );

    // 2. Concurrent pairing capacity race with max_users=2 (1 slot left): 1 wins 201, 1 gets 503.
    let (start_2, start_3) = tokio::join!(
        app.post("/account/telegram-pairings").acting_as(&user_2),
        app.post("/account/telegram-pairings").acting_as(&user_3)
    );
    let s_codes = [start_2.status().as_u16(), start_3.status().as_u16()];
    assert!(
        s_codes == [201, 503] || s_codes == [503, 201],
        "expected one 201 and one 503, got {s_codes:?}"
    );
    let (winner_user, winner_res) = if start_2.status().as_u16() == 201 {
        (&user_2, start_2.json())
    } else {
        (&user_3, start_3.json())
    };
    let p2: i64 = winner_res["id"].as_str().unwrap().parse()?;
    assert!(pairings::observe(service_session, 995_002, 720_002, winner_res["code"].as_str().unwrap()).await?);
    app.post(format!("/account/telegram-pairings/{p2}/confirm"))
        .acting_as(winner_user)
        .json(json!({ "peer_id": "720002" }))
        .await
        .assert_ok();

    // 3. Channel claim uniqueness: two users racing to observe/confirm the same channel chat ID.
    let ch1 = app
        .post("/account/telegram-channel-drives/challenges")
        .acting_as(&user_1)
        .json(json!({ "label": "U1 channel" }))
        .await;
    ch1.assert_created();
    let ch2 = app
        .post("/account/telegram-channel-drives/challenges")
        .acting_as(winner_user)
        .json(json!({ "label": "U2 channel" }))
        .await;
    ch2.assert_created();
    let ch1_id: i64 = ch1.json()["id"].as_str().unwrap().parse()?;
    let ch2_id: i64 = ch2.json()["id"].as_str().unwrap().parse()?;
    assert!(
        managed_channels::observe(
            service_session,
            995_002,
            -1_002_223_334_445,
            "Contested Channel",
            720_001,
            ch1.json()["code"].as_str().unwrap(),
            ChannelProof::complete(),
        )
        .await?
    );
    assert!(
        managed_channels::observe(
            service_session,
            995_002,
            -1_002_223_334_445,
            "Contested Channel",
            720_002,
            ch2.json()["code"].as_str().unwrap(),
            ChannelProof::complete(),
        )
        .await?
    );
    let (claim_a, claim_b) = tokio::join!(
        app.post(format!("/account/telegram-channel-drives/challenges/{ch1_id}/confirm"))
            .acting_as(&user_1)
            .json(json!({ "channel_chat_id": "-1002223334445" })),
        app.post(format!("/account/telegram-channel-drives/challenges/{ch2_id}/confirm"))
            .acting_as(winner_user)
            .json(json!({ "channel_chat_id": "-1002223334445" }))
    );
    let claim_codes = [claim_a.status().as_u16(), claim_b.status().as_u16()];
    assert!(
        claim_codes == [200, 409] || claim_codes == [409, 200],
        "expected one channel claim 200 and one 409, got {claim_codes:?}"
    );
    let (channel_owner, channel_drive_id) = if claim_a.status().as_u16() == 200 {
        (&user_1, claim_a.json()["id"].as_str().unwrap().parse::<i64>()?)
    } else {
        (winner_user, claim_b.json()["id"].as_str().unwrap().parse::<i64>()?)
    };

    // 4. Concurrent TUS quota reservation race on 1 MiB quota (two 600 KiB requests -> 1 wins 201, 1 gets 507).
    let tus_req = || {
        app.post("/tus")
            .acting_as(channel_owner)
            .header("tus-resumable", "1.0.0")
            .header("upload-length", (600 * 1024).to_string())
            .header("roxifile-managed-drive", channel_drive_id.to_string())
    };
    let (t1, t2) = tokio::join!(tus_req(), tus_req());
    let tus_codes = [t1.status().as_u16(), t2.status().as_u16()];
    assert!(
        tus_codes == [201, 507] || tus_codes == [507, 201],
        "expected one 201 and one 507, got {tus_codes:?}"
    );
    let owner_id = i64::try_from(channel_owner.id)?;
    let charged =
        db::query!("SELECT COALESCE(SUM(total_bytes),0)::bigint FROM storage_quota_charges WHERE user_id={owner_id}")
            .scalar::<i64>()
            .await?
            .unwrap_or_default();
    assert_eq!(charged, 600 * 1024);
    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn private_channel_drive_proof_permission_loss_recovery_and_revocation(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let actor = User::factory().create().await?;
    let unpaired = User::factory().create().await?;
    let admin_id = i64::try_from(admin.id)?;
    let owner = i64::try_from(actor.id)?;

    let (_, session) = setup_managed_service(&app, &admin, 995_003, 1024, 100, 10, true).await?;

    // Unpaired user cannot start channel challenge.
    app.post("/account/telegram-channel-drives/challenges")
        .acting_as(&unpaired)
        .json(json!({ "label": "No Quick Drive" }))
        .await
        .assert_status(409);

    pair_quick_drive(&app, &actor, session, 995_003, 730_001).await?;

    // Precognition validates without creating a challenge.
    let precog = app
        .post("/account/telegram-channel-drives/challenges")
        .acting_as(&actor)
        .header("Precognition", "true")
        .json(json!({ "label": "Precog Check" }))
        .await;
    precog.assert_status(204);
    assert!(
        app.get("/account/telegram-channel-drives")
            .acting_as(&actor)
            .await
            .json()["active_challenge"]
            .is_null()
    );

    let started = app
        .post("/account/telegram-channel-drives/challenges")
        .acting_as(&actor)
        .json(json!({ "label": "Media Archive" }))
        .await;
    started.assert_created();
    let started_json = started.json();
    let challenge_id: i64 = started_json["id"].as_str().unwrap().parse()?;
    let code = started_json["code"].as_str().unwrap();

    // Incomplete/spoofed proofs and public/non-channel chat IDs are rejected.
    assert!(
        !managed_channels::observe(
            session,
            995_003,
            -1_003_334_445_556,
            "Archive",
            730_001,
            code,
            ChannelProof {
                owner_verified: false,
                service_rights_verified: true,
                channel_private_verified: true,
            },
        )
        .await?
    );
    assert!(
        !managed_channels::observe(
            session,
            995_003,
            -1_003_334_445_556,
            "Archive",
            730_001,
            code,
            ChannelProof {
                owner_verified: true,
                service_rights_verified: false,
                channel_private_verified: true,
            },
        )
        .await?
    );
    assert!(
        !managed_channels::observe(
            session,
            995_003,
            -1_003_334_445_556,
            "Archive",
            730_001,
            code,
            ChannelProof {
                owner_verified: true,
                service_rights_verified: true,
                channel_private_verified: false,
            },
        )
        .await?
    );
    assert!(
        !managed_channels::observe(
            session,
            995_003,
            12345,
            "Not a channel",
            730_001,
            code,
            ChannelProof::complete(),
        )
        .await?
    );
    assert!(
        !managed_channels::observe(
            session,
            995_003,
            -1_003_334_445_556,
            "Archive",
            730_999,
            code,
            ChannelProof::complete(),
        )
        .await?
    );

    // Valid proof transitions issued -> observed -> confirmed.
    assert!(
        managed_channels::observe(
            session,
            995_003,
            -1_003_334_445_556,
            "Archive",
            730_001,
            code,
            ChannelProof::complete(),
        )
        .await?
    );
    app.post(format!(
        "/account/telegram-channel-drives/challenges/{challenge_id}/confirm"
    ))
    .acting_as(&actor)
    .json(json!({ "channel_chat_id": "12345" }))
    .await
    .assert_status(422);
    let drive_res = app
        .post(format!(
            "/account/telegram-channel-drives/challenges/{challenge_id}/confirm"
        ))
        .acting_as(&actor)
        .json(json!({ "channel_chat_id": "-1003334445556" }))
        .await;
    drive_res.assert_ok();
    let drive_id: i64 = drive_res.json()["id"].as_str().unwrap().parse()?;

    // Upload and verify file A, and create queued (in-flight) transfer B before outage.
    let payload_a = vec![0x66_u8; 4096];
    let t_a = upload_via_tus(&app, &actor, Some(drive_id), None, "chan-a.bin", &payload_a).await?;
    forward_and_publish_ready(&app, admin_id, session, &[(t_a.get(), payload_a.clone(), 2001, 3001)]).await?;
    let obj_a = t_a.get();
    let file_a = db::query!("SELECT id FROM files WHERE user_id={owner} AND object_id={obj_a}")
        .scalar::<i64>()
        .await?
        .unwrap();

    let created_b = app
        .post("/tus")
        .acting_as(&actor)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", "1024")
        .header("roxifile-managed-drive", drive_id.to_string())
        .await;
    created_b.assert_created();
    let t_b = durable::tus_info(owner, created_b.header("location").unwrap().rsplit('/').next().unwrap())
        .await?
        .id;

    // Permission loss pauses reads/new uploads, increments generation, and preserves catalog metadata.
    assert!(managed_channels::record_permission_loss(drive_id, session, "service_missing_post_rights").await?);
    let status = app.get("/transfers/status").acting_as(&actor).await;
    status.assert_ok();
    let drive_str = drive_id.to_string();
    assert!(
        !status.json()["managed_drives"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["id"].as_str() == Some(drive_str.as_str()))
    );
    app.post("/tus")
        .acting_as(&actor)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", "512")
        .header("roxifile-managed-drive", drive_id.to_string())
        .await
        .assert_status(404);
    assert!(managed_uploads::resolve(&actor, t_b).await.is_err());
    app.get(format!("/files/{file_a}/download"))
        .acting_as(&actor)
        .await
        .assert_status(503);
    app.get(format!("/files/{file_a}/properties"))
        .acting_as(&actor)
        .await
        .assert_ok()
        .assert_json_path("connection_state", json!("unavailable"));
    let file_count = db::query!("SELECT COUNT(*) FROM files WHERE id={file_a} AND user_id={owner}")
        .scalar::<i64>()
        .await?;
    assert_eq!(file_count, Some(1));

    // Request recovery and restore rights.
    let recover = app
        .post(format!("/account/telegram-channel-drives/{drive_id}/recover"))
        .acting_as(&actor)
        .await;
    recover.assert_ok();
    recover.assert_json_path("recovery_requested", json!(true));

    assert!(
        managed_channels::record_rights_restored(drive_id, session, "Restored Archive", ChannelProof::complete(),)
            .await?
    );

    // Verified file A is readable again; stale pre-outage queued transfer B stays fenced; new upload C works.
    let dl = app
        .get(format!("/files/{file_a}/download"))
        .acting_as(&actor)
        .header("range", "bytes=0-127")
        .await;
    dl.assert_status(206);
    assert_eq!(dl.bytes().as_ref(), &payload_a[..128]);
    assert!(managed_uploads::resolve(&actor, t_b).await.is_err());
    let payload_c = vec![0x77_u8; 2048];
    let t_c = upload_via_tus(&app, &actor, Some(drive_id), None, "chan-c.bin", &payload_c).await?;
    forward_and_publish_ready(&app, admin_id, session, &[(t_c.get(), payload_c, 2002, 3002)]).await?;

    // Explicit disconnect revokes permanently; rights restoration refuses revoked drives.
    app.delete(format!("/account/telegram-channel-drives/{drive_id}"))
        .acting_as(&actor)
        .await
        .assert_status(204);
    assert!(
        !managed_channels::record_rights_restored(drive_id, session, "Should stay revoked", ChannelProof::complete(),)
            .await?
    );
    app.get(format!("/files/{file_a}/download"))
        .acting_as(&actor)
        .await
        .assert_status(503);
    let file_still_present = db::query!("SELECT COUNT(*) FROM files WHERE id={file_a} AND user_id={owner}")
        .scalar::<i64>()
        .await?;
    assert_eq!(file_still_present, Some(1));
    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn worker_crash_after_publication_reconciles_without_double_send(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let actor = User::factory().create().await?;
    let owner = i64::try_from(actor.id)?;
    let (_, session) = setup_managed_service(&app, &admin, 995_004, 1024, 100, 10, false).await?;
    let (_, drive) = pair_quick_drive(&app, &actor, session, 995_004, 740_001).await?;

    let payload = vec![0x88_u8; 4096];
    let transfer = upload_via_tus(&app, &actor, Some(drive), None, "crash-reconcile.bin", &payload).await?;
    let binding = provider::read(owner, transfer).await?.unwrap();
    let spool = app.config().section::<SpoolStorage>().open()?;
    let tick = pipeline::tick(
        &spool,
        &MemoryParts {
            scope: binding.scope(),
            payload: payload.clone(),
        },
        owner,
        transfer,
        "worker-crash",
        NonZeroU32::new(4).unwrap(),
    )
    .await?;
    assert_eq!(tick.outcome, TickOutcome::ReadyToPublish);

    // Simulate crash right after publish_and_verify failed verification/timeout after sendMedia returned 951.
    struct FailInspectAfterSend {
        scope: String,
        sends: AtomicUsize,
        intent: Mutex<Option<(String, String)>>,
    }
    impl PublicationTransport for FailInspectAfterSend {
        type Location = usize;
        fn scope(&self) -> &str {
            &self.scope
        }
        async fn preflight(&self) -> laravel::Result<()> {
            Ok(())
        }
        async fn publish(&self, req: &PublishRequest) -> laravel::Result<i32> {
            self.sends.fetch_add(1, Ordering::SeqCst);
            *self.intent.lock().unwrap() = Some((req.filename.clone(), req.caption.clone()));
            Ok(951)
        }
        async fn inspect(&self, _: i32) -> laravel::Result<RemoteDocument<usize>> {
            Err(laravel::abort_with(503, "simulated crash after send"))
        }
        async fn read_chunk(&self, _: &usize, _: i64) -> laravel::Result<Vec<u8>> {
            Ok(Vec::new())
        }
    }

    let crashed = FailInspectAfterSend {
        scope: binding.scope(),
        sends: AtomicUsize::new(0),
        intent: Mutex::new(None),
    };
    assert!(
        publication::publish_and_verify(&spool, &crashed, binding)
            .await
            .is_err()
    );
    assert_eq!(crashed.sends.load(Ordering::SeqCst), 1);

    // Live lease prevents stealing reconciliation before expiry.
    let recovery = MemoryPublication::new(binding, payload.clone(), 951, 3951);
    *recovery.intent.lock().unwrap() = crashed.intent.lock().unwrap().clone();
    assert!(publication::verify_existing(&recovery, binding, 951).await.is_err());

    // Once the crashed worker's lease expires, reconcile uncertain message 951 without re-sending.
    let transfer_id = transfer.get();
    db::query!(
        "UPDATE upload_transfers SET lease_expires_at=clock_timestamp()-interval '1 second' WHERE id={transfer_id}"
    )
    .update()
    .await?;
    let locator = publication::verify_existing(&recovery, binding, 951).await?;
    assert_eq!(locator.message_id, 951);
    assert_eq!(recovery.sends.load(Ordering::SeqCst), 0);

    let transfer_id = transfer.get();
    let file_id = db::query!("SELECT id FROM files WHERE user_id={owner} AND object_id={transfer_id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let dl = app.get(format!("/files/{file_id}/download")).acting_as(&actor).await;
    dl.assert_ok();
    assert_eq!(dl.bytes().as_ref(), payload.as_slice());
    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn flood_wait_on_managed_service_pauses_dispatch_and_reports_beneficiary_status(
    app: Application,
) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let actor = User::factory().create().await?;
    let admin_id = i64::try_from(admin.id)?;
    let owner = i64::try_from(actor.id)?;
    let (_, session) = setup_managed_service(&app, &admin, 995_005, 1024, 100, 10, false).await?;
    let (_, drive) = pair_quick_drive(&app, &actor, session, 995_005, 750_001).await?;

    let payload = vec![0x99_u8; 2048];
    let transfer = upload_via_tus(&app, &actor, Some(drive), None, "flood.bin", &payload).await?;
    let binding = provider::read(owner, transfer).await?.unwrap();
    let spool = app.config().section::<SpoolStorage>().open()?;
    assert_eq!(
        pipeline::tick(
            &spool,
            &MemoryParts {
                scope: binding.scope(),
                payload: payload.clone(),
            },
            owner,
            transfer,
            "flood-test",
            NonZeroU32::new(4).unwrap(),
        )
        .await?
        .outcome,
        TickOutcome::ReadyToPublish
    );

    struct FloodOnPreflight(String);
    impl PublicationTransport for FloodOnPreflight {
        type Location = ();
        fn scope(&self) -> &str {
            &self.0
        }
        async fn preflight(&self) -> laravel::Result<()> {
            Err(RemoteReadError::RateLimited(45).into())
        }
        async fn publish(&self, _: &PublishRequest) -> laravel::Result<i32> {
            unreachable!("must not publish during FloodWait")
        }
        async fn inspect(&self, _: i32) -> laravel::Result<RemoteDocument<()>> {
            unreachable!()
        }
        async fn read_chunk(&self, _: &(), _: i64) -> laravel::Result<Vec<u8>> {
            unreachable!()
        }
    }

    let flood_transport = FloodOnPreflight(binding.scope());
    assert!(
        publication::publish_and_verify(&spool, &flood_transport, binding)
            .await
            .is_err()
    );

    // FloodWait was persisted on the admin's session row, not on the beneficiary.
    let has_flood = db::query!("SELECT flood_until > clock_timestamp() FROM telegram_sessions WHERE id={session}")
        .scalar::<bool>()
        .await?;
    assert_eq!(has_flood, Some(true));
    assert!(provider::next_publication(admin_id, session, 2).await?.is_none());

    // Beneficiary's transfer status surfaces the remaining FloodWait.
    let status = app.get("/transfers/status").acting_as(&actor).await;
    status.assert_ok();
    let flood_ms = status.json()["uploads"][0]["flood_remaining_ms"].as_i64().unwrap();
    assert!(flood_ms > 0);

    // Once FloodWait expires, publication can proceed.
    db::query!("UPDATE telegram_sessions SET flood_until=clock_timestamp()-interval '1 second' WHERE id={session}")
        .update()
        .await?;
    assert_eq!(provider::next_publication(admin_id, session, 2).await?, Some(binding));
    let ok_transport = MemoryPublication::new(binding, payload, 961, 3961);
    publication::publish_and_verify(&spool, &ok_transport, binding).await?;
    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn expired_file_reference_refreshes_on_managed_verification_and_cache_fill(
    app: Application,
) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let actor = User::factory().create().await?;
    let admin_id = i64::try_from(admin.id)?;
    let owner = i64::try_from(actor.id)?;
    let (_, session) = setup_managed_service(&app, &admin, 995_006, 1024, 100, 10, false).await?;
    let (_, drive) = pair_quick_drive(&app, &actor, session, 995_006, 760_001).await?;

    let size = 2 * PART_SIZE + 137;
    let payload: Vec<u8> = (0..size).map(|i| ((i * 31 + 7) % 251) as u8).collect();
    let transfer = upload_via_tus(&app, &actor, Some(drive), None, "ref-refresh.bin", &payload).await?;
    let binding = provider::read(owner, transfer).await?.unwrap();
    let spool = app.config().section::<SpoolStorage>().open()?;
    assert_eq!(
        pipeline::tick(
            &spool,
            &MemoryParts {
                scope: binding.scope(),
                payload: payload.clone(),
            },
            owner,
            transfer,
            "ref-test",
            NonZeroU32::new(4).unwrap(),
        )
        .await?
        .outcome,
        TickOutcome::ReadyToPublish
    );

    // 1. Verification refreshes expired file_reference mid-read without restarting from offset 0.
    let mut pub_transport = MemoryPublication::new(binding, payload.clone(), 971, 3971);
    pub_transport.expire_once_at_nonzero = true;
    publication::publish_and_verify(&spool, &pub_transport, binding).await?;
    assert!(pub_transport.inspections.load(Ordering::SeqCst) >= 2);
    let reads = pub_transport.reads.lock().unwrap().clone();
    assert_eq!(reads[0], (1, 0));
    assert_eq!(reads[1], (1, PART_SIZE as i64));
    assert_eq!(reads[2], (2, PART_SIZE as i64));

    // 2. Retire local spool and fill download cache with another FileReferenceExpired fault.
    spool.request_verified_retirement(owner, transfer).await?;
    assert_eq!(spool.retire_spools().await?.cleaned, 1);
    spool.request_cache(owner, transfer.get()).await?;
    assert_eq!(provider::next_download(admin_id, session, 2).await?, Some(binding));

    let mut good_cache = MemoryPublication::new(binding, payload.clone(), 971, 3971);
    *good_cache.intent.lock().unwrap() = pub_transport.intent.lock().unwrap().clone();
    good_cache.expire_once_at_nonzero = true;
    assert_eq!(
        spool.fill_cache_parallel(&good_cache, binding, 2).await?,
        CacheTick::Progress
    );
    assert!(good_cache.inspections.load(Ordering::SeqCst) >= 2);
    assert_eq!(
        spool.fill_cache_parallel(&good_cache, binding, 2).await?,
        CacheTick::Ready
    );

    // Replaced document_id during cache reference refresh fails closed (CacheTick::Failed).
    let bad_transfer = upload_via_tus(&app, &actor, Some(drive), None, "bad-ref.bin", &payload).await?;
    let bad_binding = provider::read(owner, bad_transfer).await?.unwrap();
    forward_and_publish_ready(
        &app,
        admin_id,
        session,
        &[(bad_transfer.get(), payload.clone(), 972, 3972)],
    )
    .await?;
    spool.request_verified_retirement(owner, bad_transfer).await?;
    assert_eq!(spool.retire_spools().await?.cleaned, 1);
    spool.request_cache(owner, bad_transfer.get()).await?;
    let bad_id = bad_transfer.get();
    let bad_key = db::query!("SELECT publication_key FROM upload_transfers WHERE id={bad_id}")
        .scalar::<String>()
        .await?
        .unwrap();
    let bad_random = bad_key.strip_prefix("telegram:publication:").unwrap();
    let mut bad_refresh = MemoryPublication::new(bad_binding, payload.clone(), 972, 3972);
    *bad_refresh.intent.lock().unwrap() = Some((
        format!("roxifile-{bad_id}.bin"),
        format!("RoxiFile upload {bad_random}"),
    ));
    bad_refresh.expire_once_at_nonzero = true;
    bad_refresh.replace_doc_on_refresh = true;
    assert_eq!(
        spool.fill_cache_parallel(&bad_refresh, bad_binding, 2).await?,
        CacheTick::Failed
    );
    assert_eq!(spool.cache_status(owner, bad_id).await?.state, "failed");

    let transfer_id = transfer.get();
    let file_id = db::query!("SELECT id FROM files WHERE user_id={owner} AND object_id={transfer_id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let cross_part = app
        .get(format!("/files/{file_id}/download"))
        .acting_as(&actor)
        .header("range", format!("bytes={}-{}", PART_SIZE - 32, PART_SIZE + 63))
        .await;
    cross_part.assert_status(206);
    assert_eq!(
        cross_part.bytes().as_ref(),
        &payload[(PART_SIZE - 32)..(PART_SIZE + 64)]
    );
    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn large_multipart_managed_transfer_above_input_file_big_threshold(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let actor = User::factory().create().await?;
    let admin_id = i64::try_from(admin.id)?;
    let owner = i64::try_from(actor.id)?;
    let (_, session) = setup_managed_service(&app, &admin, 995_007, 1024, 100, 10, true).await?;
    pair_quick_drive(&app, &actor, session, 995_007, 770_001).await?;
    let ch_drive = connect_channel_drive(
        &app,
        &actor,
        session,
        995_007,
        770_001,
        ChannelTarget {
            chat_id: -1_007_778_889_990,
            label: "Large Channel",
            title: "Large Archive",
        },
    )
    .await?;

    // 21 * 524_288 + 19 = 11_010_067 bytes (> 10 MiB InputFileBig boundary).
    let size = 21 * PART_SIZE + 19;
    let payload: Vec<u8> = (0..size).map(|i| ((i * 17 + 3) % 253) as u8).collect();
    let transfer = upload_via_tus(&app, &actor, Some(ch_drive), None, "large-10mib.bin", &payload).await?;
    let binding = provider::read(owner, transfer).await?.unwrap();
    let spool = app.config().section::<SpoolStorage>().open()?;
    let parts_transport = MemoryParts {
        scope: binding.scope(),
        payload: payload.clone(),
    };
    let mut outcome = TickOutcome::Progress;
    for _ in 0..16 {
        let report = pipeline::tick(
            &spool,
            &parts_transport,
            owner,
            transfer,
            "large-worker",
            NonZeroU32::new(4).unwrap(),
        )
        .await?;
        outcome = report.outcome;
        if outcome != TickOutcome::Progress {
            break;
        }
    }
    assert_eq!(outcome, TickOutcome::ReadyToPublish);
    assert_eq!(provider::next_publication(admin_id, session, 2).await?, Some(binding));

    let transport = MemoryPublication::new(binding, payload.clone(), 981, 3981);
    publication::publish_and_verify(&spool, &transport, binding).await?;

    spool.request_verified_retirement(owner, transfer).await?;
    assert_eq!(spool.retire_spools().await?.cleaned, 1);
    spool.request_cache(owner, transfer.get()).await?;
    let mut cache_outcome = CacheTick::Progress;
    for _ in 0..16 {
        cache_outcome = spool.fill_cache_parallel(&transport, binding, 2).await?;
        if cache_outcome != CacheTick::Progress {
            break;
        }
    }
    assert_eq!(cache_outcome, CacheTick::Ready);

    let transfer_id = transfer.get();
    let file_id = db::query!("SELECT id FROM files WHERE user_id={owner} AND object_id={transfer_id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let tail = app
        .get(format!("/files/{file_id}/download"))
        .acting_as(&actor)
        .header("range", "bytes=-64")
        .await;
    tail.assert_status(206);
    assert_eq!(tail.bytes().as_ref(), &payload[(size - 64)..]);

    let full = app.get(format!("/files/{file_id}/download")).acting_as(&actor).await;
    full.assert_ok();
    let body_bytes = full.bytes();
    assert_eq!(body_bytes.len(), payload.len());
    assert_eq!(Sha256::digest(body_bytes), Sha256::digest(&payload));
    Ok(())
}
