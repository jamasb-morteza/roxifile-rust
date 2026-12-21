#[allow(dead_code)]
#[path = "support/telegram_simulator.rs"]
mod simulator;
#[path = "support/tus_app.rs"]
mod tus_app;
use app::{
    config::SpoolStorage,
    domains::{
        storage::actions::cross_provider::process_pending_cross_transfers,
        telegram::{provider, publication},
        transfers::durable::{
            self,
            pipeline::{self, TickOutcome},
        },
    },
};
use app::{
    domains::telegram::registry::{self, ConnectionKind},
    models::User,
};
use laravel::{db, testing::prelude::*};
use serde_json::json;
use simulator::{Fault, Simulator};
use std::{num::NonZeroU32, time::Duration};
use tus_app::isolated_tus_app;

struct TransferFixture {
    owner: User,
    device_id: String,
    root_id: i64,
    auth_token: String,
    stranger_token: String,
    session_id: i64,
    transfer_id: String,
    request_id: String,
    root_identity: String,
}

async fn paired_device(app: &Application, owner: &User, label: &str) -> laravel::Result<(String, String)> {
    let pairing = app
        .post("/storage-network/pairings")
        .acting_as(owner)
        .json(json!({"label":label,"platform":"linux"}))
        .await;
    pairing.assert_created();
    let code = pairing.json()["pairing_code"].as_str().unwrap().to_owned();
    let paired = app
        .post("/api/v1/mesh/pair")
        .json(json!({"pairing_code":code,"device_name":label,"agent_version":"test","iroh_node_id":format!("peer-{label}")}))
        .await;
    paired.assert_created();
    Ok((
        paired.json()["device"]["id"].as_str().unwrap().to_owned(),
        paired.json()["auth_token"].as_str().unwrap().to_owned(),
    ))
}

async fn transfer_fixture(app: &Application) -> laravel::Result<TransferFixture> {
    let owner = User::factory().create().await?;
    let stranger = User::factory().create().await?;
    let (device_id, auth_token) = paired_device(app, &owner, "source-device").await?;
    let (_, stranger_token) = paired_device(app, &stranger, "stranger-device").await?;
    let root_identity = "linux-test-device-42-inode-7".to_owned();
    let root_response = app
        .post(format!("/storage-network/devices/{device_id}/roots"))
        .acting_as(&owner)
        .json(json!({
            "label":"Test source",
            "root_kind":"directory",
            "relative_label_path":"shared",
            "mount_identity":root_identity,
            "allow_read":true,
            "allow_write":true,
            "allow_delete":false
        }))
        .await;
    root_response.assert_created();
    let root_id: i64 = root_response.json()["data"]["id"].as_str().unwrap().parse().unwrap();
    let session_id = registry::create(i64::try_from(owner.id)?, ConnectionKind::Personal).await?;
    db::query!("UPDATE telegram_sessions SET state='authorized',telegram_account_id=765432109+id,verified_home_dc=2,encrypted_snapshot='simulated-test-only' WHERE id={session_id}").update().await?;

    let request_id = "6f869321-b3b0-4a45-8a3c-94c7d16c0211".to_owned();
    let staged = app
        .post("/storage-network/cross-transfers")
        .acting_as(&owner)
        .json(json!({
            "request_id":request_id,
            "operation":"copy",
            "source_kind":"mesh",
            "source_device_id":device_id.parse::<i64>()?,
            "source_root_id":root_id,
            "source_object_key":"safe/file.bin",
            "destination_kind":"telegram",
            "destination_connection_id":session_id
        }))
        .await;
    staged.assert_status(202);
    let transfer_id = staged.json()["id"].as_str().unwrap().to_owned();

    Ok(TransferFixture {
        owner,
        device_id,
        root_id,
        auth_token,
        stranger_token,
        session_id,
        transfer_id,
        request_id,
        root_identity,
    })
}

fn write_body(f: &TransferFixture, action: &str, root_identity: &str) -> serde_json::Value {
    json!({
        "request_id":f.request_id,
        "root_identity":root_identity,
        "action":action,
        "size_bytes":3,
        "sha256":"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        "data":"YWJj",
        "offset":0
    })
}

#[laravel::test]
async fn mesh_to_telegram_agent_requires_owner_device_root_and_safe_copy(app: Application) -> laravel::Result<()> {
    let f = transfer_fixture(&app).await?;
    let url = format!("/api/v1/mesh/telegram-transfers/{}", f.transfer_id);
    let body = write_body(&f, "write", &f.root_identity);

    app.post(&url).json(body.clone()).await.assert_status(401);
    app.post(&url)
        .header("authorization", "Bearer rxm_invalid")
        .json(body.clone())
        .await
        .assert_status(401);
    app.post(&url)
        .header("authorization", format!("Bearer {}", f.stranger_token))
        .json(body.clone())
        .await
        .assert_not_found();
    app.post(&url)
        .header("authorization", format!("Bearer {}", f.auth_token))
        .json(write_body(&f, "write", "different-device-inode"))
        .await
        .assert_not_found();

    db::query!("UPDATE mesh_shared_roots SET allow_read=false WHERE id={f.root_id}")
        .update()
        .await?;
    app.post(&url)
        .header("authorization", format!("Bearer {}", f.auth_token))
        .json(body.clone())
        .await
        .assert_not_found();
    db::query!("UPDATE mesh_shared_roots SET allow_read=true WHERE id={f.root_id}")
        .update()
        .await?;

    db::query!("UPDATE mesh_shared_roots SET available=true WHERE id={f.root_id}")
        .update()
        .await?;
    db::query!("UPDATE mesh_qos_policy SET fleet_mib=32 WHERE id=1")
        .update()
        .await?;
    let auth = format!("Bearer {}", f.auth_token);
    let jobs = app
        .get("/api/v1/mesh/telegram-transfers")
        .header("authorization", &auth)
        .await;
    jobs.assert_ok();
    assert_eq!(jobs.json()["data"], json!([]));
    app.post(&url)
        .header("authorization", &auth)
        .json(body.clone())
        .await
        .assert_status(429);
    db::query!("UPDATE mesh_qos_policy SET fleet_mib=0 WHERE id=1")
        .update()
        .await?;
    for (path, op) in [
        ("../escape", "copy"),
        ("/absolute", "copy"),
        ("C:\\private", "copy"),
        ("safe/./file.bin", "copy"),
        ("safe/.roxifile-transfer-a.part", "copy"),
        ("a.roxifile.part", "copy"),
        ("safe/file.bin", "move"),
    ] {
        app.post("/storage-network/cross-transfers")
            .acting_as(&f.owner)
            .json(json!({
              "request_id":"8f869321-b3b0-4a45-8a3c-94c7d16c0211","operation":op,
              "source_kind":"mesh","source_device_id":f.device_id.parse::<i64>()?,
              "source_root_id":f.root_id,"source_object_key":path,
              "destination_kind":"telegram","destination_connection_id":f.session_id
            }))
            .await
            .assert_status(422);
    }
    app.post(&url)
        .header("authorization", format!("Bearer {}", f.auth_token))
        .json(write_body(&f, "move", &f.root_identity))
        .await
        .assert_status(422);

    app.post(format!("/storage-network/cross-transfers/{}/cancel", f.transfer_id))
        .acting_as(&f.owner)
        .await
        .assert_ok();
    app.post(&url)
        .header("authorization", format!("Bearer {}", f.auth_token))
        .json(body)
        .await
        .assert_not_found();
    Ok(())
}

async fn staged_upload(app: &Application, wrong_digest: bool) -> laravel::Result<(TransferFixture, i64, i64)> {
    let f = transfer_fixture(app).await?;
    let parent: i64 = f.transfer_id.parse()?;
    db::query!("UPDATE mesh_shared_roots SET available=true WHERE id={f.root_id}")
        .update()
        .await?;
    let mut body = write_body(&f, "write", &f.root_identity);
    if wrong_digest {
        body["sha256"] = json!("0".repeat(64));
    }
    let url = format!("/api/v1/mesh/telegram-transfers/{parent}");
    app.post(&url)
        .header("authorization", format!("Bearer {}", f.auth_token))
        .json(body)
        .await
        .assert_ok();
    let child = db::query!("SELECT telegram_upload_id FROM storage_provider_transfers WHERE id={parent}")
        .scalar::<i64>()
        .await?
        .unwrap();
    Ok((f, parent, child))
}

#[laravel::test(app = isolated_tus_app)]
async fn cancelling_mesh_copy_fences_the_telegram_child(app: Application) -> laravel::Result<()> {
    let (f, parent, child) = Box::pin(staged_upload(&app, false)).await?;
    app.post(format!("/storage-network/cross-transfers/{parent}/cancel"))
        .acting_as(&f.owner)
        .await
        .assert_ok();
    let state = db::query!("SELECT state FROM upload_transfers WHERE id={child} AND publication_key IS NULL")
        .scalar::<String>()
        .await?
        .unwrap();
    assert_eq!(state, "cancellation_requested");
    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn mesh_publication_rejects_changed_content_and_reconciles_lost_ack(app: Application) -> laravel::Result<()> {
    for wrong_digest in [true, false] {
        let (f, parent, child) = Box::pin(staged_upload(&app, wrong_digest)).await?;
        let owner = i64::try_from(f.owner.id)?;
        let binding = provider::read(owner, durable::UploadId::from_db(child)?)
            .await?
            .unwrap();
        let sim = Simulator::start(binding, Duration::from_millis(1), Fault::LostPublicationAck).await?;
        let config = app.config().section::<SpoolStorage>();
        let spool = config.open()?;
        for _ in 0..8 {
            if pipeline::tick(
                &spool,
                &sim,
                owner,
                binding.transfer,
                "mesh-review",
                NonZeroU32::new(2).unwrap(),
            )
            .await?
            .outcome
                == TickOutcome::ReadyToPublish
            {
                break;
            }
        }
        assert!(publication::publish_and_verify(&spool, &sim, binding).await.is_err());
        process_pending_cross_transfers(config, 10).await?;
        let listing = app.get("/storage-network/cross-transfers").acting_as(&f.owner).await;
        listing.assert_ok();
        let item = &listing.json()["data"][0];
        if wrong_digest {
            assert_eq!(sim.publishes(), 0);
            assert_eq!(item["status"], "failed");
            assert_eq!(
                durable::read_finalization(owner, binding.transfer).await?.state,
                "cancellation_requested"
            );
        } else {
            assert_eq!(sim.publishes(), 1);
            assert_eq!(item["status"], "in_progress");
            assert!(item["error_message"].as_str().unwrap().contains("review"));
            app.post(format!("/storage-network/cross-transfers/{parent}/cancel"))
                .acting_as(&f.owner)
                .await
                .assert_status(409);
            db::query!(
                "UPDATE upload_transfers SET lease_expires_at=clock_timestamp()-interval '1 second' WHERE id={child}"
            )
            .update()
            .await?;
            publication::verify_existing(&sim, binding, sim.message_id()).await?;
            assert_eq!(sim.publishes(), 1);
            assert_eq!(
                db::query!("SELECT status FROM storage_provider_transfers WHERE id={parent} AND verified")
                    .scalar::<String>()
                    .await?
                    .as_deref(),
                Some("completed")
            );
        }
    }
    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn manual_retry_resumes_verified_mesh_prefix_without_resending_acks(app: Application) -> laravel::Result<()> {
    use app::domains::networking::{proxy::ProxyRoute, proxy_registry};
    use base64::{Engine, engine::general_purpose::STANDARD};
    use sha2::{Digest, Sha256};
    use simulator::PART;

    let f = transfer_fixture(&app).await?;
    let owner = i64::try_from(f.owner.id)?;
    let proxy = proxy_registry::create(owner, "Retry fixture", &ProxyRoute::parse("socks5://127.0.0.1:2080")?).await?;
    proxy_registry::assign(owner, f.session_id, Some(proxy)).await?;
    let parent: i64 = f.transfer_id.parse()?;
    let auth = format!("Bearer {}", f.auth_token);
    let endpoint = format!("/api/v1/mesh/telegram-transfers/{parent}");
    db::query!("UPDATE mesh_shared_roots SET available=true WHERE id={f.root_id}")
        .update()
        .await?;
    let bytes: Vec<u8> = (0..2 * PART + 37).map(|i| (i % 251) as u8).collect();
    let sha = Sha256::digest(&bytes)
        .iter()
        .map(|n| format!("{n:02x}"))
        .collect::<String>();
    let part = |offset: usize| {
        json!({"action":"write","root_identity":f.root_identity,"request_id":f.request_id,
        "offset":offset,"size_bytes":bytes.len(),"sha256":sha,
        "data":STANDARD.encode(&bytes[offset..bytes.len().min(offset+PART)])})
    };
    for offset in [0, PART] {
        app.post(&endpoint)
            .header("authorization", &auth)
            .json(part(offset))
            .await
            .assert_ok();
    }
    let row=db::query!("SELECT t.id,t.spool_key::text AS key FROM upload_transfers t JOIN storage_provider_transfers c ON c.telegram_upload_id=t.id WHERE c.id={parent}").select_one().await?.unwrap();
    let child: i64 = row.try_get("id")?;
    let transfer = durable::UploadId::from_db(child)?;
    let binding = provider::read(owner, transfer).await?.unwrap();
    let config = app.config().section::<SpoolStorage>();
    let spool = config.open()?;
    let healthy = Simulator::start(binding, Duration::ZERO, Fault::None).await?;
    let offline = Simulator::start(binding, Duration::ZERO, Fault::TemporaryAlways).await?;
    let width = NonZeroU32::new(1).unwrap();
    let saved = pipeline::tick(&spool, &healthy, owner, transfer, "before-outage", width).await?;
    assert_eq!(saved.progress.confirmed.get(), PART as u64);
    for attempt in 0..=durable::UPLOAD_RETRY_LIMIT {
        let result = pipeline::tick(&spool, &offline, owner, transfer, "offline", width).await?;
        if attempt < durable::UPLOAD_RETRY_LIMIT {
            assert_eq!(result.outcome, TickOutcome::RetryScheduled);
            db::query!("UPDATE upload_transfers SET retry_at=clock_timestamp()-interval '1 second' WHERE id={child}")
                .update()
                .await?;
        } else {
            assert_eq!(result.outcome, TickOutcome::ReviewRequired);
        }
    }
    let jobs = "/api/v1/mesh/telegram-transfers";
    assert_eq!(
        app.get(jobs).header("authorization", &auth).await.json()["data"],
        json!([])
    );
    app.post(&endpoint)
        .header("authorization", &auth)
        .json(part(2 * PART))
        .await
        .assert_status(409);
    let status = app.get("/transfers/status").acting_as(&f.owner).await;
    status.assert_ok();
    let upload = &status.json()["uploads"][0];
    assert_eq!(upload["state"], "paused");
    let token = upload["manual_retry_token"]
        .as_str()
        .expect("a safe retry of an incomplete Mesh copy must be possible");
    let retry = format!("/transfers/{}/retry", upload["id"].as_str().unwrap());
    let body = json!({"fence":token});
    db::query!("UPDATE storage_provider_transfers SET bytes_transferred=bytes_transferred-1 WHERE id={parent}")
        .update()
        .await?;
    let stale = app.get("/transfers/status").acting_as(&f.owner).await;
    stale.assert_ok();
    assert!(stale.json()["uploads"][0]["manual_retry_token"].is_null());
    app.post(&retry)
        .acting_as(&f.owner)
        .json(&body)
        .await
        .assert_status(409);
    db::query!("UPDATE storage_provider_transfers SET bytes_transferred=bytes_transferred+1 WHERE id={parent}")
        .update()
        .await?;
    let file = std::path::Path::new(&config.path).join(format!("{}.data", row.try_get::<String>("key")?));
    db::query!("UPDATE upload_transfers SET tus_expires_at=clock_timestamp()-interval '1 second' WHERE id={child}")
        .update()
        .await?;
    let expired = app.get("/transfers/status").acting_as(&f.owner).await;
    expired.assert_ok();
    assert!(expired.json()["uploads"][0]["manual_retry_token"].is_null());
    app.post(&retry)
        .acting_as(&f.owner)
        .json(&body)
        .await
        .assert_status(409);
    db::query!("UPDATE upload_transfers SET tus_expires_at=clock_timestamp()+interval '1 day' WHERE id={child}")
        .update()
        .await?;
    use std::os::unix::fs::FileExt;
    let data = std::fs::OpenOptions::new().write(true).open(&file)?;
    data.write_all_at(&[bytes[PART] ^ 0xff], PART as u64)?;
    app.post(&retry)
        .acting_as(&f.owner)
        .json(&body)
        .await
        .assert_status(409);
    data.write_all_at(&[bytes[PART]], PART as u64)?;
    data.sync_all()?;
    app.post(&retry)
        .acting_as(&f.owner)
        .json(&body)
        .await
        .assert_no_content();
    app.post(&retry)
        .acting_as(&f.owner)
        .json(&body)
        .await
        .assert_status(409);
    let pending = app.get(jobs).header("authorization", &auth).await;
    assert_eq!(pending.json()["data"][0]["offset"], 2 * PART);
    let lock = std::fs::File::open(file.with_extension("lock"))?;
    lock.try_lock()?;
    app.post(&endpoint)
        .header("authorization", &auth)
        .json(part(2 * PART))
        .await
        .assert_status(429);
    drop(lock);
    let pending = app.get(jobs).header("authorization", &auth).await;
    assert_eq!(pending.json()["data"][0]["offset"], 2 * PART);
    app.post(&endpoint)
        .header("authorization", &auth)
        .json(part(2 * PART))
        .await
        .assert_ok();
    for _ in 0..4 {
        if pipeline::tick(&spool, &healthy, owner, transfer, "after-outage", width)
            .await?
            .outcome
            == TickOutcome::ReadyToPublish
        {
            break;
        }
    }
    publication::publish_and_verify(&spool, &healthy, binding).await?;
    assert_eq!(healthy.sends(), 3);
    assert_eq!(healthy.publishes(), 1);
    assert_eq!(db::query!("SELECT destination_sha256 FROM storage_provider_transfers WHERE id={parent} AND telegram_upload_id={child} AND verified AND status='completed'").scalar::<String>().await?,Some(sha));
    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn mesh_chunk_auth_failures_are_limited_before_parsing_and_do_not_block_polling(
    app: Application,
) -> laravel::Result<()> {
    let f = transfer_fixture(&app).await?;
    let url = format!("/api/v1/mesh/telegram-transfers/{}", f.transfer_id);
    for _ in 0..60 {
        app.post(&url).json(json!({})).await.assert_status(401);
    }
    app.post(&url).json(json!({})).await.assert_status(429);
    app.get("/api/v1/mesh/telegram-transfers")
        .header("authorization", format!("Bearer {}", f.auth_token))
        .await
        .assert_ok();
    Ok(())
}
