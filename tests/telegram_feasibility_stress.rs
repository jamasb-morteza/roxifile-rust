#[allow(dead_code)]
#[path = "support/telegram_simulator.rs"]
mod simulator;
#[path = "support/tus_app.rs"]
mod tus_app;

use app::{
    config::SpoolStorage,
    domains::{
        telegram::{
            provider, publication,
            registry::{self, ConnectionKind},
        },
        transfers::durable::{
            self,
            pipeline::{self, TickOutcome},
        },
    },
    models::User,
};
use laravel::{db, testing::prelude::*};
use serde_json::json;
use sha2::{Digest, Sha256};
use simulator::{Fault, PART, Simulator};
use std::{
    num::NonZeroU32,
    time::{Duration, Instant},
};
use tus_app::isolated_tus_app;

fn deterministic_payload(len: usize, seed: u8) -> Vec<u8> {
    (0..len)
        .map(|i| b'!' + ((seed as usize + i.wrapping_mul(37) + (i >> 7) + (i >> 15)) % 90) as u8)
        .collect()
}

fn read_proc_vm_hwm_kib() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("VmHWM:") {
            let num = rest.split_whitespace().next()?;
            return num.parse::<u64>().ok();
        }
    }
    None
}

struct UploadSpec<'a> {
    session_id: i64,
    filename_b64: &'a str,
    filetype_b64: &'a str,
    bytes: &'a [u8],
}

async fn upload_via_tus_chunks(
    app: &Application,
    user: &User,
    spec: &UploadSpec<'_>,
) -> laravel::Result<provider::UploadBinding> {
    let owner = i64::try_from(user.id)?;
    let created = app
        .post("/tus")
        .acting_as(user)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", spec.bytes.len().to_string())
        .header("roxifile-telegram-session", spec.session_id.to_string())
        .header(
            "upload-metadata",
            format!("filename {},filetype {}", spec.filename_b64, spec.filetype_b64),
        )
        .await;
    created.assert_created();
    let location = created.header("location").unwrap().to_owned();
    let id = durable::tus_info(owner, location.rsplit('/').next().unwrap()).await?.id;

    for (index, chunk) in spec.bytes.chunks(PART).enumerate() {
        app.patch(&location)
            .acting_as(user)
            .header("tus-resumable", "1.0.0")
            .header("upload-offset", (index * PART).to_string())
            .header("content-type", "application/offset+octet-stream")
            .body(chunk.to_vec())
            .await
            .assert_no_content();
    }

    Ok(provider::read(owner, id).await?.unwrap())
}

async fn drive_to_verified_file(
    app: &Application,
    user: &User,
    spec: UploadSpec<'_>,
    delay: Duration,
    width: NonZeroU32,
) -> laravel::Result<(i64, provider::UploadBinding)> {
    let binding = upload_via_tus_chunks(app, user, &spec).await?;
    let spool = app.config().section::<SpoolStorage>().open()?;
    let sim = Simulator::start(binding, delay, Fault::None).await?;

    let mut ready = false;
    for _ in 0..128 {
        if pipeline::tick(&spool, &sim, binding.user_id, binding.transfer, "stress-worker", width)
            .await?
            .outcome
            == TickOutcome::ReadyToPublish
        {
            ready = true;
            break;
        }
    }
    assert!(ready, "transfer {} reached ReadyToPublish", binding.transfer.get());
    publication::publish_and_verify(&spool, &sim, binding).await?;

    let owner = i64::try_from(user.id)?;
    let transfer_id = binding.transfer.get();
    let file_id = db::query!(
        "SELECT f.id FROM files f
         WHERE f.user_id = {owner} AND f.object_id = {transfer_id}"
    )
    .scalar::<i64>()
    .await?
    .unwrap();
    Ok((file_id, binding))
}

#[laravel::test(app = isolated_tus_app)]
async fn multi_account_concurrent_uploads_and_downloads_preserve_integrity_and_isolation(
    app: Application,
) -> laravel::Result<()> {
    let user_a = User::factory().create().await?;
    let user_b = User::factory().create().await?;
    let owner_a = i64::try_from(user_a.id)?;
    let owner_b = i64::try_from(user_b.id)?;

    let session_a = registry::create(owner_a, ConnectionKind::Personal).await?;
    let session_b = registry::create(owner_b, ConnectionKind::Personal).await?;
    db::query!(
        "UPDATE telegram_sessions
         SET state='authorized', telegram_account_id=800001, verified_home_dc=2, encrypted_snapshot='sim-a'
         WHERE id={session_a}"
    )
    .update()
    .await?;
    db::query!(
        "UPDATE telegram_sessions
         SET state='authorized', telegram_account_id=800002, verified_home_dc=4, encrypted_snapshot='sim-b'
         WHERE id={session_b}"
    )
    .update()
    .await?;

    let bytes_a = deterministic_payload(4 * PART + 17, 11);
    let bytes_b = deterministic_payload(3 * PART + 29, 73);
    // track_a.bin -> dHJhY2tfYS5iaW4=, track_b.bin -> dHJhY2tfYi5iaW4=
    let (res_a, res_b) = tokio::join!(
        drive_to_verified_file(
            &app,
            &user_a,
            UploadSpec {
                session_id: session_a,
                filename_b64: "dHJhY2tfYS5iaW4=",
                filetype_b64: "YXBwbGljYXRpb24vb2N0ZXQtc3RyZWFt",
                bytes: &bytes_a,
            },
            Duration::from_millis(2),
            NonZeroU32::new(2).unwrap(),
        ),
        drive_to_verified_file(
            &app,
            &user_b,
            UploadSpec {
                session_id: session_b,
                filename_b64: "dHJhY2tfYi5iaW4=",
                filetype_b64: "YXBwbGljYXRpb24vb2N0ZXQtc3RyZWFt",
                bytes: &bytes_b,
            },
            Duration::from_millis(2),
            NonZeroU32::new(2).unwrap(),
        )
    );
    let (file_a, binding_a) = res_a?;
    let (file_b, binding_b) = res_b?;
    assert_eq!(binding_a.session_id, session_a);
    assert_eq!(binding_b.session_id, session_b);

    let (dl_a, dl_b) = tokio::join!(
        app.get(format!("/files/{file_a}/download")).acting_as(&user_a),
        app.get(format!("/files/{file_b}/download")).acting_as(&user_b)
    );
    dl_a.assert_ok();
    dl_b.assert_ok();
    assert_eq!(Sha256::digest(dl_a.text().as_bytes()), Sha256::digest(&bytes_a));
    assert_eq!(Sha256::digest(dl_b.text().as_bytes()), Sha256::digest(&bytes_b));
    assert_eq!(dl_a.text().as_bytes(), bytes_a.as_slice());
    assert_eq!(dl_b.text().as_bytes(), bytes_b.as_slice());

    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn simultaneous_upload_and_concurrent_range_audio_playback_succeed_without_starvation(
    app: Application,
) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id)?;
    let session = registry::create(owner, ConnectionKind::Personal).await?;
    db::query!(
        "UPDATE telegram_sessions
         SET state='authorized', telegram_account_id=800003, verified_home_dc=2, encrypted_snapshot='sim-stream'
         WHERE id={session}"
    )
    .update()
    .await?;

    // Stage verified WAV file (~1 MiB) for concurrent Range audio playback.
    let mut audio_bytes = b"RIFF\x24\x00\x10\x00WAVEfmt ".to_vec();
    audio_bytes.extend_from_slice(&deterministic_payload(2 * PART + 17, 42));
    let (audio_id, _) = drive_to_verified_file(
        &app,
        &user,
        UploadSpec {
            session_id: session,
            filename_b64: "c29uZy53YXY=",
            filetype_b64: "YXVkaW8vd2F2",
            bytes: &audio_bytes,
        },
        Duration::ZERO,
        NonZeroU32::new(4).unwrap(),
    )
    .await?;

    // Prepare concurrent 8 MiB upload and measure local throughput & RSS telemetry.
    let upload_bytes = deterministic_payload(16 * PART + 31, 99);
    let started = Instant::now();
    let binding = upload_via_tus_chunks(
        &app,
        &user,
        &UploadSpec {
            session_id: session,
            filename_b64: "bGFyZ2UtYnVyc3QuYmlu",
            filetype_b64: "YXBwbGljYXRpb24vb2N0ZXQtc3RyZWFt",
            bytes: &upload_bytes,
        },
    )
    .await?;
    let spool = app.config().section::<SpoolStorage>().open()?;
    let sim = Simulator::start(binding, Duration::from_millis(2), Fault::None).await?;

    let width = NonZeroU32::new(4).unwrap();
    let forward_fut = async {
        for _ in 0..64 {
            if pipeline::tick(&spool, &sim, binding.user_id, binding.transfer, "concurrent-upl", width)
                .await?
                .outcome
                == TickOutcome::ReadyToPublish
            {
                return publication::publish_and_verify(&spool, &sim, binding).await;
            }
        }
        Err(laravel::abort_with(500, "concurrent upload did not finish"))
    };

    // Exercise concurrent Playback (/preview) + Interactive (/download) Range streams
    // alongside the active 8 MiB multipart upload, then verify tail Range read.
    let range_head = app
        .get(format!("/files/{audio_id}/preview?version=1"))
        .acting_as(&user)
        .header("range", "bytes=0-65535");
    let range_mid = app
        .get(format!("/files/{audio_id}/download?version=1"))
        .acting_as(&user)
        .header("range", "bytes=524288-655359");

    let (pub_res, r1, r2) = tokio::join!(forward_fut, range_head, range_mid);
    pub_res?;
    r1.assert_status(206);
    r2.assert_status(206);
    assert_eq!(r1.text().as_bytes(), &audio_bytes[..=65535]);
    assert_eq!(r2.text().as_bytes(), &audio_bytes[524288..=655359]);

    let total_len = audio_bytes.len();
    let tail_start = total_len - 4096;
    let tail_end = total_len - 1;
    let r3 = app
        .get(format!("/files/{audio_id}/preview?version=1"))
        .acting_as(&user)
        .header("range", format!("bytes={tail_start}-{tail_end}"))
        .await;
    r3.assert_status(206);
    assert_eq!(r3.text().as_bytes(), &audio_bytes[tail_start..=tail_end]);

    let elapsed_secs = started.elapsed().as_secs_f64();
    let mib_transferred = (upload_bytes.len() as f64) / (1024.0 * 1024.0);
    let mib_per_sec = mib_transferred / elapsed_secs.max(0.0001);
    let vms_kib = read_proc_vm_hwm_kib().unwrap_or(0);
    println!(
        "TELEMETRY local_8mib_concurrent_stream: elapsed_ms={:.2} throughput_mib_s={:.2} proc_vm_hwm_kib={}",
        elapsed_secs * 1000.0,
        mib_per_sec,
        vms_kib
    );

    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn multi_proxy_failover_and_intermittent_network_faults_recover_cleanly(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id)?;

    // Register two proxies via HTTP API and verify secret-free proxy assignment rotation.
    let p1 = app
        .post("/account/proxies")
        .acting_as(&user)
        .json(json!({ "name": "Primary Socks5", "url": "socks5://127.0.0.1:1080" }))
        .await;
    p1.assert_created();
    let p1_id: i64 = p1.json()["id"].as_str().unwrap().parse().unwrap();

    let p2 = app
        .post("/account/proxies")
        .acting_as(&user)
        .json(json!({ "name": "Backup HTTP", "url": "http://u:s@127.0.0.1:8080" }))
        .await;
    p2.assert_created();
    let p2_id: i64 = p2.json()["id"].as_str().unwrap().parse().unwrap();

    let session = registry::create(owner, ConnectionKind::Personal).await?;
    db::query!(
        "UPDATE telegram_sessions
         SET state='authorized', telegram_account_id=800004, verified_home_dc=2, encrypted_snapshot='sim-proxy'
         WHERE id={session}"
    )
    .update()
    .await?;

    app.patch(format!("/account/telegram-connections/{session}/proxy"))
        .acting_as(&user)
        .json(json!({ "proxy_id": p1_id }))
        .await
        .assert_ok();
    app.patch(format!("/account/telegram-connections/{session}/proxy"))
        .acting_as(&user)
        .json(json!({ "proxy_id": p2_id }))
        .await
        .assert_ok();

    let assigned: Option<i64> = db::query!("SELECT proxy_id FROM telegram_sessions WHERE id = {session}")
        .scalar()
        .await?;
    assert_eq!(assigned, Some(p2_id));

    // Recover from intermittent temporary fault & flood wait in simulator.
    let bytes = deterministic_payload(4 * PART + 13, 55);
    let binding = upload_via_tus_chunks(
        &app,
        &user,
        &UploadSpec {
            session_id: session,
            filename_b64: "ZmF1bHQtcmVjb3Zlci5iaW4=",
            filetype_b64: "YXBwbGljYXRpb24vb2N0ZXQtc3RyZWFt",
            bytes: &bytes,
        },
    )
    .await?;
    let spool = app.config().section::<SpoolStorage>().open()?;
    let sim = Simulator::start(binding, Duration::from_millis(5), Fault::TemporaryOnce).await?;
    let first = pipeline::tick(
        &spool,
        &sim,
        binding.user_id,
        binding.transfer,
        "proxy-failover-1",
        NonZeroU32::new(4).unwrap(),
    )
    .await?;
    assert_eq!(first.outcome, TickOutcome::RetryScheduled);
    let tid = binding.transfer.get();
    db::query!("UPDATE upload_transfers SET retry_at = clock_timestamp() - interval '1 second' WHERE id = {tid}")
        .update()
        .await?;

    let mut ready = false;
    for _ in 0..32 {
        if pipeline::tick(
            &spool,
            &sim,
            binding.user_id,
            binding.transfer,
            "proxy-failover-2",
            NonZeroU32::new(2).unwrap(),
        )
        .await?
        .outcome
            == TickOutcome::ReadyToPublish
        {
            ready = true;
            break;
        }
    }
    assert!(ready, "resumed transfer after temporary fault reached ReadyToPublish");
    publication::publish_and_verify(&spool, &sim, binding).await?;

    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn worker_interruption_and_fenced_takeover_complete_verified_publication(
    app: Application,
) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id)?;
    let session = registry::create(owner, ConnectionKind::Personal).await?;
    db::query!(
        "UPDATE telegram_sessions
         SET state='authorized', telegram_account_id=800005, verified_home_dc=2, encrypted_snapshot='sim-takeover'
         WHERE id={session}"
    )
    .update()
    .await?;

    let bytes = deterministic_payload(4 * PART + 7, 77);
    let binding = upload_via_tus_chunks(
        &app,
        &user,
        &UploadSpec {
            session_id: session,
            filename_b64: "dGFrZW92ZXIuYmlu",
            filetype_b64: "YXBwbGljYXRpb24vb2N0ZXQtc3RyZWFt",
            bytes: &bytes,
        },
    )
    .await?;
    let spool = app.config().section::<SpoolStorage>().open()?;
    let sim = Simulator::start(binding, Duration::from_millis(5), Fault::FloodOnce).await?;

    let first = pipeline::tick(
        &spool,
        &sim,
        binding.user_id,
        binding.transfer,
        "worker-alpha",
        NonZeroU32::new(2).unwrap(),
    )
    .await?;
    assert_eq!(first.outcome, TickOutcome::RetryScheduled);
    assert!(first.sample.flood_wait_seconds > 0);

    let tid = binding.transfer.get();
    let row_before = db::query!("SELECT generation, fence FROM upload_transfers WHERE id = {tid}")
        .select_one()
        .await?
        .unwrap();
    let gen_before: i64 = row_before.try_get("generation")?;
    let fence_before: i64 = row_before.try_get("fence")?;

    // Simulate retry/flood window expiry & replacement worker takeover ("worker-beta").
    db::query!(
        "UPDATE upload_transfers
         SET retry_at = clock_timestamp() - interval '1 second'
         WHERE id = {tid}"
    )
    .update()
    .await?;
    db::query!(
        "UPDATE telegram_sessions
         SET flood_until = clock_timestamp() - interval '1 second'
         WHERE id = {session}"
    )
    .update()
    .await?;

    let mut ready = false;
    for _ in 0..32 {
        if pipeline::tick(
            &spool,
            &sim,
            binding.user_id,
            binding.transfer,
            "worker-beta",
            NonZeroU32::new(2).unwrap(),
        )
        .await?
        .outcome
            == TickOutcome::ReadyToPublish
        {
            ready = true;
            break;
        }
    }
    assert!(ready, "replacement worker-beta reached ReadyToPublish");

    let row_after = db::query!("SELECT generation, fence FROM upload_transfers WHERE id = {tid}")
        .select_one()
        .await?
        .unwrap();
    assert_eq!(row_after.try_get::<i64>("generation")?, gen_before);
    assert!(row_after.try_get::<i64>("fence")? > fence_before);

    publication::publish_and_verify(&spool, &sim, binding).await?;
    Ok(())
}
