#[cfg(not(feature = "grammers-client"))]
#[path = "support/file_manager_e2e.rs"]
mod file_manager_e2e;
#[path = "support/proxy_crash.rs"]
mod proxy_crash;
#[path = "support/telegram_simulator.rs"]
mod simulator;
#[cfg(target_os = "linux")]
#[path = "support/telegram_mesh_restart.rs"]
mod telegram_mesh_restart;

use app::{
    domains::{
        telegram::{
            provider, publication,
            registry::{self, ConnectionKind},
        },
        transfers::{
            ByteCount, FileSize,
            durable::{
                self,
                pipeline::{self, TickOutcome},
                spool::{Spool, TusReservationOptions},
            },
        },
    },
    models::User,
};
use laravel::{db, testing::prelude::*};
use simulator::{Fault, LinkProfile, PART, Simulator};
use std::{
    num::NonZeroU32,
    os::unix::fs::PermissionsExt,
    time::{Duration, Instant},
};

fn nz(n: u32) -> NonZeroU32 {
    NonZeroU32::new(n).unwrap()
}
async fn unbound_fixture(
    size: usize,
    width: u32,
) -> laravel::Result<(tempfile::TempDir, Spool, i64, i64, durable::UploadId)> {
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id).unwrap();
    let session = registry::create(owner, ConnectionKind::Personal).await?;
    db::query!("UPDATE telegram_sessions SET state='authorized',telegram_account_id=123456789,verified_home_dc=2,encrypted_snapshot='simulated-test-only' WHERE id={session}").update().await?;
    let root = tempfile::tempdir()?;
    std::fs::set_permissions(root.path(), std::fs::Permissions::from_mode(0o700))?;
    let limit = ByteCount::new(64 * 1024 * 1024)?;
    let spool = Spool::open(root.path(), limit, limit, ByteCount::ZERO)?;
    let (public_id, _) = spool
        .reserve_tus(
            owner,
            FileSize::new(size as u64)?,
            nz(PART as u32),
            nz(4000),
            nz(width),
            TusReservationOptions {
                metadata: String::new(),
                ttl_seconds: 3600,
            },
        )
        .await?;
    let id = durable::tus_info(owner, &public_id).await?.id;
    Ok((root, spool, owner, session, id))
}

async fn empty_fixture(
    size: usize,
    width: u32,
) -> laravel::Result<(tempfile::TempDir, Spool, provider::UploadBinding)> {
    let (root, spool, owner, session, id) = unbound_fixture(size, width).await?;
    let binding = provider::bind(owner, id, session).await?;
    Ok((root, spool, binding))
}

fn payload(offset: usize, end: usize) -> Vec<u8> {
    (offset..end)
        .map(|i| ((i.wrapping_mul(31) ^ (i >> 9) ^ (i >> 19)) % 251) as u8)
        .collect()
}

async fn append(spool: &Spool, b: provider::UploadBinding, offset: usize, end: usize) -> laravel::Result<()> {
    let lease = durable::acquire_ingress(b.user_id, b.transfer, 60).await?;
    let result = spool
        .append_ingress(&lease, ByteCount::new(offset as u64)?, payload(offset, end))
        .await;
    durable::release_ingress(&lease).await?;
    result?;
    Ok(())
}

#[laravel::test]
async fn corrupted_verified_tus_source_is_quarantined_before_provider_rpc(_app: Application) -> laravel::Result<()> {
    use std::io::{Seek, SeekFrom, Write};

    let (_root, spool, b) = empty_fixture(PART, 1).await?;
    append(&spool, b, 0, PART).await?;
    let id = b.transfer.get();
    let key = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id}")
        .scalar::<String>()
        .await?
        .expect("reserved source has a spool key");
    let path = _root.path().join(format!("{key}.data"));
    let mut source = std::fs::OpenOptions::new().read(true).write(true).open(path)?;
    source.seek(SeekFrom::Start(17))?;
    source.write_all(&[payload(0, PART)[17].wrapping_add(1)])?;
    source.sync_all()?;

    let sim = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    let report = pipeline::tick(&spool, &sim, b.user_id, b.transfer, "corrupt-source", nz(1)).await?;
    assert_eq!(report.outcome, TickOutcome::ReviewRequired);
    assert_eq!(sim.sends(), 0);
    assert_eq!(
        db::query!("SELECT state FROM upload_transfers WHERE id={id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("paused")
    );
    assert!(provider::next_ready(b.user_id, b.session_id, b.dc_id).await?.is_none());
    Ok(())
}

#[laravel::test]
async fn checksum_claim_rejects_wrong_or_missing_ingress_evidence_across_generations(
    _app: Application,
) -> laravel::Result<()> {
    use app::domains::transfers::{PartIndex, Sha256Digest};
    let (_root, spool, b) = fixture(2 * PART + 17, 3).await?;
    let id = b.transfer.get();
    let lease = durable::acquire(b.user_id, b.transfer, "checksum-claim", 60).await?;
    durable::bind_provider_upload(&lease, &format!("{}:12345", b.scope())).await?;
    let wrong = Sha256Digest::from_bytes([0; 32]);
    let first = PartIndex::new(0);
    let tail = PartIndex::new(2);
    let (_, actual) = spool.read_part(&lease, first).await?;
    assert_ne!(wrong, actual);
    assert!(durable::claim(&lease, first, wrong).await.is_err());
    assert_eq!(
        db::query!("SELECT count(*) FROM upload_transfer_parts WHERE transfer_id={id}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    let admitted = durable::claim(&lease, first, actual).await?;
    durable::acknowledge(&lease, admitted).await?;
    assert!(
        durable::restart_generation(&lease, &format!("{}:12346", b.scope()))
            .await
            .is_err()
    );
    expire_worker(b).await?;
    assert_eq!(
        spool.recover_expired_transfers().await?,
        vec![(b.transfer, durable::recovery::RecoveryOutcome::Resumable)]
    );
    let sim = Simulator::start(b, Duration::ZERO, Fault::MissingUploadPart).await?;
    let rotated = pipeline::tick(&spool, &sim, b.user_id, b.transfer, "checksum-expiry", nz(1)).await?;
    assert_eq!(rotated.progress.generation.get(), 2);
    assert!(durable::acknowledge(&lease, admitted).await.is_err());
    let lease = durable::acquire(b.user_id, b.transfer, "checksum-next-generation", 60).await?;
    assert!(durable::claim(&lease, first, wrong).await.is_err());
    assert!(durable::claim(&lease, tail, wrong).await.is_err());
    let (_, actual_tail) = spool.read_part(&lease, tail).await?;
    // Remove only synthetic fixture evidence, not an actual user's data.
    db::query!("DELETE FROM upload_source_part_digests WHERE transfer_id={id} AND part_index=2")
        .update()
        .await?;
    assert!(durable::claim(&lease, tail, actual_tail).await.is_err());
    assert_eq!(
        db::query!("SELECT count(*) FROM upload_transfer_parts WHERE transfer_id={id} AND generation=2")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    let next = durable::claim(&lease, first, actual).await?;
    assert_eq!(next.generation().get(), 2);
    assert_eq!(durable::acknowledge(&lease, next).await?.confirmed.get(), PART as u64);
    Ok(())
}

#[laravel::test]
async fn checksum_corrupted_later_part_blocks_entire_parallel_batch(_app: Application) -> laravel::Result<()> {
    use std::os::unix::fs::FileExt;
    let (root, spool, b) = fixture(3 * PART + 17, 4).await?;
    let id = b.transfer.get();
    let key = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id}")
        .scalar::<String>()
        .await?
        .unwrap();
    let path = root.path().join(format!("{key}.data"));
    let file = std::fs::OpenOptions::new().write(true).open(path)?;
    file.write_all_at(&[payload(2 * PART, 2 * PART + 1)[0].wrapping_add(1)], (2 * PART) as u64)?;
    file.sync_all()?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    let report = pipeline::tick(&spool, &sim, b.user_id, b.transfer, "corrupt-later-part", nz(4)).await?;
    assert_eq!(report.outcome, TickOutcome::ReviewRequired);
    assert_eq!(report.sample.dispatched, 0);
    assert_eq!(sim.sends(), 0);
    assert_eq!(
        db::query!("SELECT count(*) FROM upload_transfer_parts WHERE transfer_id={id}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    assert_eq!(durable::read_finalization(b.user_id, b.transfer).await?.state, "paused");
    Ok(())
}

#[laravel::test]
async fn checksum_publication_rejects_matching_corrupted_spool_and_ack_digest(
    _app: Application,
) -> laravel::Result<()> {
    use sha2::{Digest, Sha256};
    use std::os::unix::fs::FileExt;
    let (root, spool, b) = fixture(PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    let id = b.transfer.get();
    let key = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id}")
        .scalar::<String>()
        .await?
        .unwrap();
    let file = std::fs::OpenOptions::new()
        .write(true)
        .open(root.path().join(format!("{key}.data")))?;
    let mut tail = payload(PART, PART + 17);
    tail[0] = tail[0].wrapping_add(1);
    file.write_all_at(&tail, PART as u64)?;
    file.sync_all()?;
    let altered = Sha256::digest(&tail).to_vec();
    // Simulate conflicting checkpoint evidence: ACK digest agrees with
    // altered disk bytes but must not override original ingress SHA-256.
    db::query!(
        "UPDATE upload_transfer_parts SET digest={altered} WHERE transfer_id={id} AND generation=1 AND part_index=1"
    )
    .update()
    .await?;
    let error = publication::publish_and_verify(&spool, &sim, b).await.unwrap_err();
    assert!(matches!(
        error.downcast_ref::<durable::spool::SpoolError>(),
        Some(durable::spool::SpoolError::Corrupt)
    ));
    assert_eq!(sim.publishes(), 0);
    let state = durable::read_finalization(b.user_id, b.transfer).await?;
    assert!(state.publication_key.is_none());
    assert_eq!(state.state, "paused");
    assert!(
        provider::next_publication(b.user_id, b.session_id, b.dc_id)
            .await?
            .is_none()
    );
    assert_eq!(state.spool_state, "retained");
    assert_eq!(
        db::query!("SELECT count(*) FROM storage_objects WHERE id={id}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    Ok(())
}

#[laravel::test]
async fn legacy_inflight_tus_without_source_digest_ledger_can_resume(_app: Application) -> laravel::Result<()> {
    let (_root, spool, b) = empty_fixture(PART, 1).await?;
    let id = b.transfer.get();
    db::query!("UPDATE upload_transfers SET ingress_integrity='legacy' WHERE id={id}")
        .update()
        .await?;
    append(&spool, b, 0, PART).await?;
    assert_eq!(
        db::query!("SELECT count(*) FROM upload_source_part_digests WHERE transfer_id={id}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );

    let sim = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    let report = pipeline::tick(&spool, &sim, b.user_id, b.transfer, "legacy-source", nz(1)).await?;
    assert_eq!(report.sample.acknowledged, 1);
    assert_eq!(sim.sends(), 1);
    assert_eq!(report.progress.confirmed.get(), PART as u64);
    Ok(())
}

async fn fixture(size: usize, width: u32) -> laravel::Result<(tempfile::TempDir, Spool, provider::UploadBinding)> {
    let (root, spool, b) = empty_fixture(size, width).await?;
    for offset in (0..size).step_by(PART) {
        append(&spool, b, offset, (offset + PART).min(size)).await?;
    }
    Ok((root, spool, b))
}

async fn forward(
    spool: &Spool,
    sim: &Simulator,
    b: provider::UploadBinding,
    width: u32,
) -> laravel::Result<TickOutcome> {
    for _ in 0..128 {
        let report = pipeline::tick(spool, sim, b.user_id, b.transfer, "simulator", nz(width)).await?;
        if report.outcome != TickOutcome::Progress {
            return Ok(report.outcome);
        }
    }
    Err(std::io::Error::other("simulation tick budget exceeded").into())
}
async fn assert_numbering(
    b: provider::UploadBinding,
    sim: &Simulator,
    size: usize,
    generation: i64,
    retried: &[u32],
) -> laravel::Result<()> {
    let count = size.div_ceil(PART);
    let id = b.transfer.get();
    let file_id = sim.file_id().expect("simulator has received a part");
    let mut actual = sim.save_observations();
    actual.sort_by_key(|entry| entry.1);
    let mut expected = (0..count)
        .map(|i| {
            (
                file_id,
                i as u32,
                count as u32,
                (size - i * PART).min(PART),
                size > 10 * 1024 * 1024,
            )
        })
        .collect::<Vec<_>>();
    for &i in retried {
        expected.push(expected[i as usize]);
    }
    expected.sort_by_key(|entry| entry.1);
    assert_eq!(actual, expected);
    let rows = db::query!("SELECT part_index,start_byte,end_byte,attempt,acknowledged_at IS NOT NULL AS acked FROM upload_transfer_parts WHERE transfer_id={id} AND generation={generation} ORDER BY part_index").select().await?;
    assert_eq!(rows.len(), count);
    for (i, row) in rows.iter().enumerate() {
        assert_eq!(row.try_get::<i64>("part_index")?, i as i64);
        assert_eq!(row.try_get::<i64>("start_byte")?, (i * PART) as i64);
        assert_eq!(row.try_get::<i64>("end_byte")?, ((i + 1) * PART).min(size) as i64);
        assert_eq!(
            row.try_get::<i64>("attempt")?,
            1 + retried.iter().filter(|&&n| n == i as u32).count() as i64
        );
        assert!(row.try_get::<bool>("acked")?);
    }
    Ok(())
}

async fn success(size: usize, width: u32) -> laravel::Result<()> {
    let (_root, spool, b) = fixture(size, width).await?;
    let sim = Simulator::start(b, Duration::from_millis(25), Fault::None).await?;
    let started = Instant::now();
    assert_eq!(forward(&spool, &sim, b, width).await?, TickOutcome::ReadyToPublish);
    let elapsed = started.elapsed();
    assert_eq!(sim.sends(), size.div_ceil(PART));
    assert_numbering(b, &sim, size, 1, &[]).await?;
    assert_eq!(sim.peak(), (width as usize).min(size.div_ceil(PART)));
    if width > 1 {
        assert_ne!(sim.acknowledged_order()[0], 0);
    }
    let locator = publication::publish_and_verify(&spool, &sim, b).await?;
    assert_eq!(locator.message_id, sim.message_id());
    assert_eq!(sim.publishes(), 1);
    let state = durable::read_finalization(b.user_id, b.transfer).await?;
    assert_eq!(state.state, "completed");
    assert_eq!(state.spool_state, "retained");
    println!(
        "SIM_RESULT width={width} bytes={size} upload_ms={} peak={} parts={} verified=true",
        elapsed.as_millis(),
        sim.peak(),
        sim.sends()
    );
    Ok(())
}

#[laravel::test]
async fn local_width_1(_app: Application) -> laravel::Result<()> {
    success(4 * 1024 * 1024, 1).await
}
#[laravel::test]
async fn local_width_2(_app: Application) -> laravel::Result<()> {
    success(4 * 1024 * 1024, 2).await
}
#[laravel::test]
async fn local_width_4(_app: Application) -> laravel::Result<()> {
    success(4 * 1024 * 1024, 4).await
}
#[laravel::test]
async fn local_width_8(_app: Application) -> laravel::Result<()> {
    success(4 * 1024 * 1024, 8).await
}
#[laravel::test]
async fn local_big_file_and_short_tail(_app: Application) -> laravel::Result<()> {
    success(11 * 1024 * 1024 + 17, 4).await
}

#[laravel::test]
async fn local_flood_wait_resumes_without_replaying_acked_parts(_app: Application) -> laravel::Result<()> {
    let (_root, spool, b) = fixture(4 * PART, 4).await?;
    let sim = Simulator::start(b, Duration::from_millis(10), Fault::FloodOnce).await?;
    assert_eq!(forward(&spool, &sim, b, 4).await?, TickOutcome::RetryScheduled);
    assert_eq!(sim.sends(), 4);
    assert_eq!(
        durable::read_progress(b.user_id, b.transfer).await?.confirmed,
        ByteCount::ZERO
    );
    let id = b.transfer.get();
    let session = b.session_id;
    db::query!("UPDATE telegram_sessions SET flood_until=clock_timestamp()-interval '1 second' WHERE id={session}")
        .update()
        .await?;
    db::query!("UPDATE upload_transfers SET retry_at=clock_timestamp()-interval '1 second' WHERE id={id}")
        .update()
        .await?;
    assert_eq!(forward(&spool, &sim, b, 1).await?, TickOutcome::ReadyToPublish);
    assert_eq!(sim.sends(), 5);
    assert_numbering(b, &sim, 4 * PART, 1, &[0]).await?;
    publication::publish_and_verify(&spool, &sim, b).await?;
    assert_eq!(sim.publishes(), 1);
    Ok(())
}
#[laravel::test]
async fn ledger_retry_evidence_is_exact_and_consumed_by_new_attempt(_app: Application) -> laravel::Result<()> {
    use app::domains::transfers::PartIndex;
    let (_root, spool, b) = fixture(4 * PART, 4).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::FloodOnce).await?;
    let report = pipeline::tick(&spool, &sim, b.user_id, b.transfer, "ledger-flood", nz(4)).await?;
    assert_eq!(report.outcome, TickOutcome::RetryScheduled);
    assert_eq!(report.progress.confirmed, ByteCount::ZERO);
    let id = b.transfer.get();
    assert_eq!(db::query!("SELECT count(*) FROM upload_transfer_parts WHERE transfer_id={id} AND retry_evidence='rate_limited' AND part_index=0 AND attempt=1 AND acknowledged_at IS NULL").scalar::<i64>().await?,Some(1));
    assert_eq!(db::query!("SELECT count(*) FROM upload_transfer_parts WHERE transfer_id={id} AND retry_evidence IS NULL AND acknowledged_at IS NOT NULL").scalar::<i64>().await?,Some(3));
    let session = b.session_id;
    db::query!("UPDATE telegram_sessions SET flood_until=clock_timestamp()-interval '1 second' WHERE id={session}")
        .update()
        .await?;
    db::query!("UPDATE upload_transfers SET retry_at=clock_timestamp()-interval '1 second' WHERE id={id}")
        .update()
        .await?;
    let lease = durable::acquire(b.user_id, b.transfer, "ledger-retry", 60).await?;
    let (_, digest) = spool.read_part(&lease, PartIndex::new(0)).await?;
    let attempt = durable::claim(&lease, PartIndex::new(0), digest).await?;
    assert_eq!(attempt.attempt().get(), 2);
    assert_eq!(db::query!("SELECT count(*) FROM upload_transfer_parts WHERE transfer_id={id} AND part_index=0 AND attempt=2 AND retry_evidence IS NULL").scalar::<i64>().await?,Some(1));
    assert!(durable::claim(&lease, PartIndex::new(0), digest).await.is_err());
    assert!(
        durable::schedule_retry(&lease, durable::RetryClass::Network, 5)
            .await
            .is_err()
    );
    expire_worker(b).await?;
    assert_eq!(
        spool.recover_expired_transfers().await?,
        vec![(b.transfer, durable::recovery::RecoveryOutcome::PartReview)]
    );
    assert_eq!(sim.sends(), 4);
    assert_eq!(sim.publishes(), 0);
    Ok(())
}

#[laravel::test]
async fn ledger_missing_committed_ack_quarantines_even_clean_expired_worker(_app: Application) -> laravel::Result<()> {
    let (_root, spool, b) = fixture(3 * PART, 1).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    let before = pipeline::tick(&spool, &sim, b.user_id, b.transfer, "first-ack", nz(1))
        .await?
        .progress;
    let lease = durable::acquire(b.user_id, b.transfer, "abandoned-ledger", 60).await?;
    let id = b.transfer.get();
    db::query!("DELETE FROM upload_transfer_parts WHERE transfer_id={id} AND part_index=0")
        .update()
        .await?;
    expire_worker(b).await?;
    assert_eq!(
        spool.recover_expired_transfers().await?,
        vec![(b.transfer, durable::recovery::RecoveryOutcome::PartReview)]
    );
    assert_eq!(durable::read_progress(b.user_id, b.transfer).await?, before);
    assert!(durable::renew(&lease, 60).await.is_err());
    assert!(provider::next_ready(b.user_id, b.session_id, b.dc_id).await?.is_none());
    // Simulate incorrect external requeue: dispatch still fails closed.
    db::query!("UPDATE upload_transfers SET state='queued' WHERE id={id}")
        .update()
        .await?;
    assert!(
        pipeline::tick(&spool, &sim, b.user_id, b.transfer, "bad-requeue", nz(1))
            .await
            .is_err()
    );
    assert_eq!(durable::read_finalization(b.user_id, b.transfer).await?.state, "paused");
    assert_eq!(sim.sends(), 1);
    assert_eq!(sim.publishes(), 0);
    Ok(())
}

#[laravel::test]
async fn ledger_retry_evidence_write_failure_never_authorizes_replay(_app: Application) -> laravel::Result<()> {
    let (_root, spool, b) = fixture(2 * PART, 2).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::TemporaryOnce).await?;
    let id = b.transfer.get();
    db::query!("ALTER TABLE upload_transfer_parts ADD CONSTRAINT test_reject_retry_evidence CHECK (retry_evidence IS NULL) NOT VALID").statement().await?;
    assert!(
        pipeline::tick(&spool, &sim, b.user_id, b.transfer, "evidence-write-fail", nz(2))
            .await
            .is_err()
    );
    assert_eq!(db::query!("SELECT count(*) FROM upload_transfer_parts WHERE transfer_id={id} AND acknowledged_at IS NULL AND retry_evidence IS NULL").scalar::<i64>().await?,Some(1));
    assert_eq!(
        db::query!("SELECT retry_count FROM upload_transfers WHERE id={id}")
            .scalar::<i32>()
            .await?,
        Some(0)
    );
    db::query!("ALTER TABLE upload_transfer_parts DROP CONSTRAINT test_reject_retry_evidence")
        .statement()
        .await?;
    expire_worker(b).await?;
    assert_eq!(
        spool.recover_expired_transfers().await?,
        vec![(b.transfer, durable::recovery::RecoveryOutcome::PartReview)]
    );
    assert_eq!(sim.sends(), 2);
    assert_eq!(sim.publishes(), 0);
    Ok(())
}

#[laravel::test]
async fn local_lost_part_ack_pauses_and_preserves_source(_app: Application) -> laravel::Result<()> {
    let (_root, spool, b) = fixture(2 * PART, 2).await?;
    let sim = Simulator::start(b, Duration::from_millis(10), Fault::LostPartAck).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReviewRequired);
    assert_eq!(durable::read_finalization(b.user_id, b.transfer).await?.state, "paused");
    let id = b.transfer.get();
    assert_eq!(
        db::query!("SELECT retry_class FROM upload_transfers WHERE id={id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("network")
    );
    assert!(provider::next_ready(b.user_id, b.session_id, b.dc_id).await?.is_none());
    assert!(
        pipeline::tick(&spool, &sim, b.user_id, b.transfer, "new-worker", nz(1))
            .await
            .is_err()
    );
    assert_eq!(sim.sends(), 2);
    assert_eq!(sim.publishes(), 0);
    assert!(durable::request_spool_cleanup(b.user_id, b.transfer).await.is_err());
    Ok(())
}

#[laravel::test]
async fn destination_preflight_tcp_refusal_preserves_ready_checkpoint(_app: Application) -> laravel::Result<()> {
    destination_preflight_tcp_refusal(Fault::DestinationNotReady).await
}
#[laravel::test]
async fn destination_preflight_tcp_flood_preserves_ready_checkpoint(_app: Application) -> laravel::Result<()> {
    destination_preflight_tcp_refusal(Fault::DestinationFloodWait).await
}
async fn destination_preflight_tcp_refusal(fault: Fault) -> laravel::Result<()> {
    let (_root, spool, b) = fixture(2 * PART + 17, 2).await?;
    // Use the same fault-enabled peer for staging and publication; no
    // new handle is allocated when the preflight is refused.
    let sim = Simulator::start(b, Duration::ZERO, fault).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    let before = durable::read_progress(b.user_id, b.transfer).await?;
    assert!(publication::publish_and_verify(&spool, &sim, b).await.is_err());
    assert_eq!(sim.preflights(), 1);
    assert_eq!((sim.sends(), sim.publishes()), (3, 0));
    assert_eq!(durable::read_progress(b.user_id, b.transfer).await?, before);
    let state = durable::read_finalization(b.user_id, b.transfer).await?;
    assert_eq!(state.state, "ready_to_publish");
    assert_eq!(state.spool_state, "retained");
    assert!(state.publication_key.is_none());
    let id = b.transfer.get();
    assert_eq!(
        db::query!("SELECT lease_owner IS NULL FROM upload_transfers WHERE id={id}")
            .scalar::<bool>()
            .await?,
        Some(true)
    );
    assert_eq!(
        db::query!("SELECT count(*) FROM files WHERE object_id={id}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    Ok(())
}

#[laravel::test]
async fn interrupted_telegram_truncated_part_ack_never_authorizes_replay(_app: Application) -> laravel::Result<()> {
    let (root, spool, b) = fixture(3 * PART + 17, 4).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::TruncatedPartAck).await?;
    let report = pipeline::tick(&spool, &sim, b.user_id, b.transfer, "truncated-ack", nz(4)).await?;
    assert_eq!(report.outcome, TickOutcome::ReviewRequired);
    assert_eq!(report.sample.acknowledged, 3);
    assert_eq!(report.sample.acknowledged_bytes, (2 * PART + 17) as u64);
    assert_eq!(report.sample.retryable_failures, 0);
    assert_eq!(report.progress.confirmed, ByteCount::ZERO);
    let id = b.transfer.get();
    assert_eq!(sim.sends(), 4);
    let mut accepted = sim.acknowledged_order();
    accepted.sort_unstable();
    assert_eq!(accepted, vec![0, 1, 2, 3]);
    assert_eq!(db::query!("SELECT count(*) FROM upload_transfer_parts WHERE transfer_id={id} AND acknowledged_at IS NOT NULL AND attempt=1").scalar::<i64>().await?,Some(3));
    assert_eq!(db::query!("SELECT count(*) FROM upload_transfer_parts WHERE transfer_id={id} AND part_index=0 AND acknowledged_at IS NULL AND retry_evidence IS NULL AND attempt=1").scalar::<i64>().await?,Some(1));
    let before = durable::read_finalization(b.user_id, b.transfer).await?;
    assert_eq!(before.state, "paused");
    assert_eq!(before.spool_state, "retained");
    let key = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id}")
        .scalar::<String>()
        .await?
        .unwrap();
    let path = root.path().join(format!("{key}.data"));
    drop(spool);
    let limit = ByteCount::new(64 * 1024 * 1024)?;
    let spool = Spool::open(root.path(), limit, limit, ByteCount::ZERO)?;
    assert_eq!(std::fs::read(path)?, payload(0, 3 * PART + 17));
    assert!(provider::next_ready(b.user_id, b.session_id, b.dc_id).await?.is_none());
    assert!(
        pipeline::tick(&spool, &sim, b.user_id, b.transfer, "fresh-sender", nz(1))
            .await
            .is_err()
    );
    assert!(publication::publish_and_verify(&spool, &sim, b).await.is_err());
    assert!(durable::request_spool_cleanup(b.user_id, b.transfer).await.is_err());
    assert_eq!(durable::read_progress(b.user_id, b.transfer).await?, report.progress);
    assert_eq!((sim.sends(), sim.publishes()), (4, 0));
    Ok(())
}

#[laravel::test]
async fn interrupted_telegram_truncated_publication_ack_reconciles_exactly_once(
    _app: Application,
) -> laravel::Result<()> {
    use durable::recovery::RecoveryOutcome;
    use sha2::{Digest, Sha256};
    let (root, spool, b) = fixture(2 * PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::TruncatedPublicationAck).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    assert!(publication::publish_and_verify(&spool, &sim, b).await.is_err());
    let before = durable::read_finalization(b.user_id, b.transfer).await?;
    assert_eq!(before.state, "needs_review");
    assert!(before.telegram_message_id.is_none());
    assert!(before.file_identifier.is_none());
    assert!(before.publication_key.is_some());
    let id = b.transfer.get();
    assert_eq!(
        db::query!("SELECT count(*) FROM files WHERE object_id={id}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    assert_eq!(sim.publishes(), 1);
    expire_worker(b).await?;
    drop(spool);
    let limit = ByteCount::new(64 * 1024 * 1024)?;
    let spool = Spool::open(root.path(), limit, limit, ByteCount::ZERO)?;
    assert_eq!(
        spool.recover_expired_transfers().await?,
        vec![(b.transfer, RecoveryOutcome::PublicationReview)]
    );
    assert!(
        provider::next_publication(b.user_id, b.session_id, b.dc_id)
            .await?
            .is_none()
    );
    assert!(publication::publish_and_verify(&spool, &sim, b).await.is_err());
    assert!(durable::request_spool_cleanup(b.user_id, b.transfer).await.is_err());
    assert_eq!(
        durable::read_finalization(b.user_id, b.transfer).await?.publication_key,
        before.publication_key
    );
    publication::verify_existing(&sim, b, sim.message_id()).await?;
    assert_eq!(
        db::query!("SELECT count(*) FROM files WHERE object_id={id}")
            .scalar::<i64>()
            .await?,
        Some(1)
    );
    assert_eq!(
        db::query!("SELECT verified_digest FROM upload_transfers WHERE id={id}")
            .scalar::<Vec<u8>>()
            .await?
            .unwrap(),
        Sha256::digest(payload(0, 2 * PART + 17)).as_slice()
    );
    assert_eq!((sim.sends(), sim.publishes()), (3, 1));
    Ok(())
}

#[laravel::test]
async fn interrupted_telegram_truncated_download_reply_preserves_only_verified_prefix(
    _app: Application,
) -> laravel::Result<()> {
    use app::domains::transfers::durable::spool::CacheTick;
    let (root, spool, b) = fixture(3 * PART + 17, 4).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 4).await?, TickOutcome::ReadyToPublish);
    // Verification read breaks in the middle of the second response body.
    // Unknown transport errors cannot result in a completed destination.
    sim.arm_truncated_read(PART as i64);
    assert!(publication::publish_and_verify(&spool, &sim, b).await.is_err());
    let id = b.transfer.get();
    let before = durable::read_finalization(b.user_id, b.transfer).await?;
    assert_eq!(before.state, "needs_review");
    assert_eq!(before.telegram_message_id, Some(sim.message_id()));
    assert_eq!(sim.read_offsets(), vec![0, PART as i64]);
    assert!(durable::request_spool_cleanup(b.user_id, b.transfer).await.is_err());
    assert_eq!(
        db::query!("SELECT count(*) FROM files WHERE object_id={id}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    expire_worker(b).await?;
    publication::verify_existing(&sim, b, sim.message_id()).await?;
    assert_eq!(sim.publishes(), 1);
    durable::request_spool_cleanup(b.user_id, b.transfer).await?;
    let cleanup = durable::acquire_cleanup(b.user_id, b.transfer, "truncated-read-cleanup", 60).await?;
    spool.cleanup(&cleanup).await?;
    spool.request_cache(b.user_id, id).await?;
    assert_eq!(spool.fill_cache(&sim, b).await?, CacheTick::Progress);
    let key = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id}")
        .scalar::<String>()
        .await?
        .unwrap();
    let path = root.path().join(format!("{key}.cache"));
    sim.arm_truncated_read(PART as i64);
    let before = sim.read_offsets().len();
    // A later peer may succeed; neither partial bytes nor a noncontiguous
    // peer reply may advance the durable cursor.
    assert_eq!(spool.fill_cache_parallel(&sim, b, 3).await?, CacheTick::RetryWaiting);
    let mut offsets = sim.read_offsets()[before..].to_vec();
    offsets.sort_unstable();
    assert_eq!(offsets, vec![PART as i64, (2 * PART) as i64, (3 * PART) as i64]);
    assert_eq!(
        spool.cache_status(b.user_id, id).await?.confirmed_bytes,
        PART.to_string()
    );
    assert_eq!(std::fs::read(&path)?, payload(0, PART));
    assert!(spool.verified_source(b.user_id, id).await.is_err());
    assert_eq!(spool.fill_cache(&sim, b).await?, CacheTick::Idle);
    assert_eq!(
        db::query!("SELECT failures FROM download_cache WHERE object_id={id}")
            .scalar::<i32>()
            .await?,
        Some(1)
    );
    db::query!("UPDATE download_cache SET retry_at=clock_timestamp()-interval '1 second' WHERE object_id={id}")
        .update()
        .await?;
    drop(spool);
    let limit = ByteCount::new(64 * 1024 * 1024)?;
    let spool = Spool::open(root.path(), limit, limit, ByteCount::ZERO)?;
    let before = sim.read_offsets().len();
    assert_eq!(spool.fill_cache_parallel(&sim, b, 3).await?, CacheTick::Ready);
    let mut offsets = sim.read_offsets()[before..].to_vec();
    offsets.sort_unstable();
    assert_eq!(offsets, vec![PART as i64, (2 * PART) as i64, (3 * PART) as i64]);
    assert_eq!(std::fs::read(&path)?, payload(0, 3 * PART + 17));
    assert_eq!(
        db::query!("SELECT failures FROM download_cache WHERE object_id={id}")
            .scalar::<i32>()
            .await?,
        Some(1)
    );
    assert_eq!(spool.verified_source(b.user_id, id).await?.size, (3 * PART + 17) as u64);
    assert_eq!(sim.publishes(), 1);
    Ok(())
}

#[derive(Clone, Copy)]
enum CancelOnReply {
    Terminate,
    Expire,
    ElapseDeadline,
}

struct CancelOnPartReply<'a> {
    sim: &'a Simulator,
    binding: provider::UploadBinding,
    spool: &'a Spool,
    cancelled: tokio::sync::Notify,
    action: CancelOnReply,
}

impl pipeline::PartTransport for CancelOnPartReply<'_> {
    fn scope(&self) -> &str {
        pipeline::PartTransport::scope(self.sim)
    }

    async fn send(&self, part: pipeline::PartUpload, bytes: Vec<u8>) -> Result<(), pipeline::SendError> {
        let reply = self.sim.send(part, bytes).await;
        if part.index.get() == 0 {
            let b = self.binding;
            if matches!(self.action, CancelOnReply::Expire | CancelOnReply::ElapseDeadline) {
                let id = b.transfer.get();
                db::query!(
                    "UPDATE upload_transfers SET tus_expires_at=clock_timestamp()-interval '1 second' WHERE id={id}"
                )
                .update()
                .await
                .unwrap();
                if matches!(self.action, CancelOnReply::Expire) {
                    assert_eq!(durable::expire_incomplete_tus().await.unwrap(), 1);
                }
            } else {
                durable::terminate_tus(b.user_id, b.transfer).await.unwrap();
            }
            assert!(
                durable::acquire_finalization(b.user_id, b.transfer, "premature-settlement", 60)
                    .await
                    .is_err()
            );
            let pending = self.spool.retire_spools().await.unwrap();
            assert_eq!((pending.settled, pending.cleaned), (0, 0));
            self.cancelled.notify_one();
        } else {
            self.cancelled.notified().await;
        }
        reply
    }
}

#[laravel::test]
async fn cancellation_during_upload_records_admitted_acks_before_retirement(_app: Application) -> laravel::Result<()> {
    let (_root, spool, b) = fixture(3 * PART, 2).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    let transport = CancelOnPartReply {
        sim: &sim,
        binding: b,
        spool: &spool,
        cancelled: tokio::sync::Notify::new(),
        action: CancelOnReply::Terminate,
    };
    let result = pipeline::tick(&spool, &transport, b.user_id, b.transfer, "cancel-during-ack", nz(2)).await;
    let progress = durable::read_progress(b.user_id, b.transfer).await?;
    assert_eq!(progress.confirmed.get(), (2 * PART) as u64);
    let report = result?;
    assert_eq!(report.outcome, TickOutcome::CancellationObserved);
    assert_eq!((report.sample.dispatched, report.sample.acknowledged), (2, 2));
    assert!(provider::next_ready(b.user_id, b.session_id, b.dc_id).await?.is_none());
    assert!(publication::publish_and_verify(&spool, &sim, b).await.is_err());
    assert_eq!((sim.sends(), sim.publishes()), (2, 0));
    let retired = spool.retire_spools().await?;
    assert_eq!((retired.settled, retired.cleaned), (1, 1));
    assert_eq!(spool.retire_spools().await?.cleaned, 0);
    Ok(())
}

#[laravel::test]
async fn cancellation_with_lost_part_reply_retains_source_and_confirmed_peer(_app: Application) -> laravel::Result<()> {
    let (_root, spool, b) = fixture(2 * PART, 2).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::LostPartAck).await?;
    let transport = CancelOnPartReply {
        sim: &sim,
        binding: b,
        spool: &spool,
        cancelled: tokio::sync::Notify::new(),
        action: CancelOnReply::Terminate,
    };
    let result = pipeline::tick(&spool, &transport, b.user_id, b.transfer, "cancel-lost-ack", nz(2)).await?;
    assert_eq!(result.outcome, TickOutcome::CancellationObserved);
    let id = b.transfer.get();
    assert_eq!(
        db::query!("SELECT count(*) FROM upload_transfer_parts WHERE transfer_id={id} AND acknowledged_at IS NOT NULL")
            .scalar::<i64>()
            .await?,
        Some(1)
    );
    let retired = spool.retire_spools().await?;
    assert_eq!((retired.settled, retired.cleaned), (0, 0));
    let state = durable::read_finalization(b.user_id, b.transfer).await?;
    assert_eq!(state.state, "cancellation_requested");
    assert_eq!(state.spool_state, "retained");
    assert_eq!((sim.sends(), sim.publishes()), (2, 0));
    Ok(())
}

#[laravel::test]
async fn cancellation_by_tus_expiry_drains_committed_prefix(_app: Application) -> laravel::Result<()> {
    let (_root, spool, b) = empty_fixture(2 * PART, 1).await?;
    append(&spool, b, 0, PART).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    let transport = CancelOnPartReply {
        sim: &sim,
        binding: b,
        spool: &spool,
        cancelled: tokio::sync::Notify::new(),
        action: CancelOnReply::Expire,
    };
    let report = pipeline::tick(&spool, &transport, b.user_id, b.transfer, "expire-during-ack", nz(1)).await?;
    assert_eq!(report.outcome, TickOutcome::CancellationObserved);
    assert_eq!(report.progress.confirmed.get(), PART as u64);
    assert!(durable::acquire_ingress(b.user_id, b.transfer, 60).await.is_err());
    assert_eq!(spool.retire_spools().await?.cleaned, 1);
    assert_eq!((sim.sends(), sim.publishes()), (1, 0));
    Ok(())
}

#[laravel::test]
async fn cancellation_deadline_keeps_in_flight_ack_before_expiry_task(_app: Application) -> laravel::Result<()> {
    let (_root, spool, b) = empty_fixture(2 * PART, 1).await?;
    append(&spool, b, 0, PART).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    let transport = CancelOnPartReply {
        sim: &sim,
        binding: b,
        spool: &spool,
        cancelled: tokio::sync::Notify::new(),
        action: CancelOnReply::ElapseDeadline,
    };
    let result = pipeline::tick(
        &spool,
        &transport,
        b.user_id,
        b.transfer,
        "expire-before-scheduler",
        nz(1),
    )
    .await;
    assert_eq!(
        durable::read_progress(b.user_id, b.transfer).await?.confirmed.get(),
        PART as u64
    );
    result?;
    assert!(provider::next_ready(b.user_id, b.session_id, b.dc_id).await?.is_none());
    assert_eq!(durable::expire_incomplete_tus().await?, 1);
    assert_eq!(spool.retire_spools().await?.cleaned, 1);
    assert_eq!((sim.sends(), sim.publishes()), (1, 0));
    Ok(())
}

#[laravel::test]
async fn cancellation_before_batch_admission_prevents_claims_and_publication(_app: Application) -> laravel::Result<()> {
    let (_root, spool, b) = fixture(PART, 1).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    durable::request_cancellation(b.user_id, b.transfer).await?;
    let report = pipeline::tick(&spool, &sim, b.user_id, b.transfer, "cancel-before-claim", nz(1)).await?;
    assert_eq!(report.outcome, TickOutcome::CancellationObserved);
    let id = b.transfer.get();
    assert_eq!(
        db::query!("SELECT count(*) FROM upload_transfer_parts WHERE transfer_id={id}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    assert!(publication::publish_and_verify(&spool, &sim, b).await.is_err());
    assert_eq!((sim.sends(), sim.publishes()), (0, 0));
    assert_eq!(spool.retire_spools().await?.cleaned, 1);
    Ok(())
}

#[laravel::test]
async fn local_lost_publication_ack_reconciles_without_resend(_app: Application) -> laravel::Result<()> {
    let (_root, spool, b) = fixture(2 * PART, 2).await?;
    let sim = Simulator::start(b, Duration::from_millis(10), Fault::LostPublicationAck).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    assert!(publication::publish_and_verify(&spool, &sim, b).await.is_err());
    assert_eq!(sim.publishes(), 1);
    assert_eq!(
        durable::read_finalization(b.user_id, b.transfer).await?.state,
        "needs_review"
    );
    assert!(durable::terminate_tus(b.user_id, b.transfer).await.is_err());
    assert!(durable::request_cancellation(b.user_id, b.transfer).await.is_err());
    assert!(
        provider::next_publication(b.user_id, b.session_id, b.dc_id)
            .await?
            .is_none()
    );
    assert!(publication::publish_and_verify(&spool, &sim, b).await.is_err());
    let id = b.transfer.get();
    db::query!("UPDATE upload_transfers SET lease_expires_at=clock_timestamp()-interval '1 second' WHERE id={id}")
        .update()
        .await?;
    publication::verify_existing(&sim, b, sim.message_id()).await?;
    assert_eq!(sim.publishes(), 1);
    assert_eq!(
        durable::read_finalization(b.user_id, b.transfer).await?.state,
        "completed"
    );
    Ok(())
}
async fn refused(fault: Fault) -> laravel::Result<()> {
    let (_root, spool, b) = fixture(2 * PART, 2).await?;
    let sim = Simulator::start(b, Duration::from_millis(10), fault).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    assert!(publication::publish_and_verify(&spool, &sim, b).await.is_err());
    assert_eq!(
        durable::read_finalization(b.user_id, b.transfer).await?.state,
        "needs_review"
    );
    assert!(durable::request_spool_cleanup(b.user_id, b.transfer).await.is_err());
    Ok(())
}
#[laravel::test]
async fn local_corrupt_download_refuses_completion(_app: Application) -> laravel::Result<()> {
    refused(Fault::CorruptDownload).await
}
#[laravel::test]
async fn local_expired_parts_refuses_completion(_app: Application) -> laravel::Result<()> {
    use app::domains::telegram::rpc::MissingMultipartPart;
    let (_root, spool, b) = fixture(2 * PART, 2).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::ExpiredParts).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    let id = b.transfer.get();
    let before = durable::read_progress(b.user_id, b.transfer).await?;
    let error = publication::publish_and_verify(&spool, &sim, b).await.unwrap_err();
    assert_eq!(
        error.downcast_ref::<MissingMultipartPart>(),
        Some(&MissingMultipartPart { index: 0 })
    );
    let saved = durable::read_finalization(b.user_id, b.transfer).await?;
    assert_eq!(saved.state, "needs_review");
    assert_eq!(saved.spool_state, "retained");
    assert!(saved.publication_key.is_some() && saved.telegram_message_id.is_none());
    assert_eq!(durable::read_progress(b.user_id, b.transfer).await?, before);
    assert_eq!(db::query!("SELECT count(*) FROM upload_transfer_parts WHERE transfer_id={id} AND generation=1 AND acknowledged_at IS NOT NULL").scalar::<i64>().await?,Some(2));
    assert_eq!(
        db::query!(
            "SELECT missing_part_index FROM upload_provider_generations WHERE transfer_id={id} AND generation=1"
        )
        .scalar::<i64>()
        .await?,
        Some(0)
    );
    assert_eq!(
        db::query!("SELECT retry_class FROM upload_transfers WHERE id={id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("expired_multipart")
    );
    assert_eq!(sim.publishes(), 1);
    assert!(publication::publish_and_verify(&spool, &sim, b).await.is_err());
    assert!(durable::request_spool_cleanup(b.user_id, b.transfer).await.is_err());
    assert!(
        provider::next_publication(b.user_id, b.session_id, b.dc_id)
            .await?
            .is_none()
    );
    db::query!("UPDATE upload_transfers SET lease_expires_at=clock_timestamp()-interval '1 second' WHERE id={id}")
        .update()
        .await?;
    let lease = durable::acquire_finalization(b.user_id, b.transfer, "multipart-review", 60).await?;
    assert!(
        durable::restart_generation(&lease, &format!("{}:999", b.scope()))
            .await
            .is_err()
    );
    assert!(
        durable::reconcile_absent(&lease, saved.publication_key.as_ref().unwrap(), &b.destination_key())
            .await
            .is_err()
    );
    assert_eq!(sim.publishes(), 1);
    assert_eq!(
        durable::read_finalization(b.user_id, b.transfer).await?.publication_key,
        saved.publication_key
    );
    Ok(())
}

#[laravel::test]
async fn local_adaptive_inputs_use_committed_backlog_owner_and_current_proxy_evidence(
    _app: Application,
) -> laravel::Result<()> {
    use app::domains::{
        networking::{proxy::ProxyRoute, proxy_registry},
        transfers::durable::pipeline::adaptive::{AdaptiveWindow, read_inputs},
    };
    let (_root, spool, b) = empty_fixture(3 * PART + 17, 4).await?;
    let owner = b.user_id;
    let session = b.session_id;
    let id = b.transfer.get();
    let proxy = proxy_registry::create(
        owner,
        "adaptive fixture",
        &ProxyRoute::parse("socks5://127.0.0.1:2080")?,
    )
    .await?;
    proxy_registry::assign(owner, session, Some(proxy)).await?;
    assert_eq!(read_inputs(b, true).await?.ready_parts, 0);
    append(&spool, b, 0, PART - 1).await?;
    assert_eq!(read_inputs(b, true).await?.ready_parts, 0);
    append(&spool, b, PART - 1, PART + 17).await?;
    assert_eq!(read_inputs(b, true).await?.ready_parts, 1);
    append(&spool, b, PART + 17, 2 * PART).await?;
    append(&spool, b, 2 * PART, 3 * PART).await?;
    append(&spool, b, 3 * PART, 3 * PART + 17).await?;
    let input = read_inputs(b, true).await?;
    assert_eq!(input.ready_parts, 4);
    assert!(!input.competing_upload);
    assert!(!input.proxy_degraded);
    let mut foreign = b;
    foreign.user_id += 1;
    assert!(read_inputs(foreign, true).await.is_err());
    let (public, _) = spool
        .reserve_tus(
            owner,
            FileSize::new(PART as u64)?,
            nz(PART as u32),
            nz(4000),
            nz(4),
            TusReservationOptions {
                metadata: String::new(),
                ttl_seconds: 3600,
            },
        )
        .await?;
    let peer = provider::bind(owner, durable::tus_info(owner, &public).await?.id, session).await?;
    assert!(!read_inputs(b, true).await?.competing_upload);
    append(&spool, peer, 0, PART).await?;
    assert!(read_inputs(b, true).await?.competing_upload);
    let peer_id = peer.transfer.get();
    db::query!("UPDATE upload_transfers SET state='paused' WHERE id={peer_id}")
        .update()
        .await?;
    assert!(!read_inputs(b, true).await?.competing_upload);
    // Only the assigned route's current revision and recent relevant layers
    // are advisory. Old or unassigned observations must not throttle.
    db::query!("INSERT INTO telegram_proxy_probes(proxy_id,user_id,revision,probe_token,layer,outcome,duration_ms,started_at,finished_at)
        VALUES({proxy},{owner},1,gen_random_uuid(),'socks5','timeout',1,clock_timestamp()-interval '6 minutes',clock_timestamp()-interval '6 minutes')").insert().await?;
    assert!(!read_inputs(b, true).await?.proxy_degraded);
    db::query!(
        "INSERT INTO telegram_proxy_probes(proxy_id,user_id,revision,probe_token,layer,outcome,duration_ms,started_at)
        VALUES({proxy},{owner},1,gen_random_uuid(),'mtproto','failed',1,clock_timestamp())"
    )
    .insert()
    .await?;
    assert!(read_inputs(b, true).await?.proxy_degraded);
    assert!(!read_inputs(b, false).await?.proxy_degraded);
    let mut controller = AdaptiveWindow::new(nz(8));
    let input = read_inputs(b, true).await?;
    assert_eq!(controller.prepare(input).get(), 1);
    db::query!(
        "INSERT INTO telegram_proxy_probes(proxy_id,user_id,revision,probe_token,layer,outcome,duration_ms,started_at)
        VALUES({proxy},{owner},1,gen_random_uuid(),'mtproto','ok',1,clock_timestamp())"
    )
    .insert()
    .await?;
    assert!(!read_inputs(b, true).await?.proxy_degraded);
    db::query!(
        "INSERT INTO telegram_proxy_probes(proxy_id,user_id,revision,probe_token,layer,outcome,duration_ms,started_at)
        VALUES({proxy},{owner},1,gen_random_uuid(),'socks5','failed',1,clock_timestamp())"
    )
    .insert()
    .await?;
    assert!(read_inputs(b, true).await?.proxy_degraded);
    proxy_registry::update(
        owner,
        proxy,
        "adaptive fixture",
        &ProxyRoute::parse("socks5://127.0.0.1:2081")?,
    )
    .await?;
    assert!(!read_inputs(b, true).await?.proxy_degraded);
    assert_eq!(
        db::query!("SELECT count(*) FROM upload_transfer_parts WHERE transfer_id={id}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    let sim = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    let mut total = 0;
    for _ in 0..8 {
        let w = controller.prepare(read_inputs(b, true).await?);
        let report = pipeline::tick(&spool, &sim, owner, b.transfer, "adaptive-tail", w).await?;
        total += report.sample.acknowledged_bytes;
        if report.outcome == TickOutcome::ReadyToPublish {
            break;
        }
        controller.observe(report.outcome, report.sample);
    }
    assert_eq!(total, (3 * PART + 17) as u64);
    assert_eq!(sim.sends(), 4);
    publication::publish_and_verify(&spool, &sim, b).await?;
    assert_eq!(sim.publishes(), 1);
    Ok(())
}

#[laravel::test]
async fn local_adaptive_flood_sample_counts_acked_bytes_not_contiguous_cursor(
    _app: Application,
) -> laravel::Result<()> {
    use app::domains::transfers::durable::pipeline::adaptive::{AdaptiveWindow, read_inputs};
    let (_root, spool, b) = fixture(4 * PART, 4).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::FloodOnce).await?;
    let report = pipeline::tick(&spool, &sim, b.user_id, b.transfer, "adaptive-flood", nz(4)).await?;
    assert_eq!(report.outcome, TickOutcome::RetryScheduled);
    assert_eq!(report.progress.confirmed, ByteCount::ZERO);
    assert_eq!(report.sample.acknowledged, 3);
    assert_eq!(report.sample.acknowledged_bytes, (3 * PART) as u64);
    assert_eq!(report.sample.retryable_failures, 1);
    assert!(report.sample.flood_wait_seconds > 0);
    assert!(report.sample.elapsed >= report.sample.max_latency);
    let mut fresh = AdaptiveWindow::new(nz(8));
    let input = read_inputs(b, false).await?;
    assert!(input.retry_history);
    assert_eq!(fresh.prepare(input).get(), 1);
    assert!(
        pipeline::tick(&spool, &sim, b.user_id, b.transfer, "adaptive-early", fresh.width())
            .await
            .is_err()
    );
    assert_eq!(sim.sends(), 4);
    let id = b.transfer.get();
    let session = b.session_id;
    db::query!("UPDATE upload_transfers SET retry_at=clock_timestamp()-interval '1 second' WHERE id={id}")
        .update()
        .await?;
    db::query!("UPDATE telegram_sessions SET flood_until=clock_timestamp()-interval '1 second' WHERE id={session}")
        .update()
        .await?;
    let resumed = pipeline::tick(&spool, &sim, b.user_id, b.transfer, "adaptive-resume", fresh.width()).await?;
    assert_eq!(resumed.outcome, TickOutcome::ReadyToPublish);
    assert_eq!(resumed.progress.confirmed.get(), (4 * PART) as u64);
    assert_eq!(resumed.sample.acknowledged_bytes, PART as u64);
    assert_eq!(resumed.sample.retryable_failures, 0);
    assert_eq!(sim.sends(), 5);
    publication::publish_and_verify(&spool, &sim, b).await?;
    assert_eq!(sim.publishes(), 1);
    Ok(())
}

fn monitoring_off_app() -> Application {
    app::testing::configure()
        .with_envs([("ROXIFILE_TRANSFER_CONCURRENCY_MONITORING", "false")])
        .create()
}

fn monitoring_on_app() -> Application {
    app::testing::configure()
        .with_envs([("ROXIFILE_TRANSFER_CONCURRENCY_MONITORING", "true")])
        .create()
}

async fn benchmark_monitoring(enabled: bool) -> laravel::Result<()> {
    assert_eq!(
        laravel::config()
            .section::<app::config::TusProtocol>()
            .concurrency_monitoring,
        enabled
    );
    let (_root, spool, b) = fixture(8 * 1024 * 1024, 4).await?;
    let sim = Simulator::start(b, Duration::from_millis(25), Fault::None).await?;
    let started = Instant::now();
    let mut dispatched = 0;
    let mut acknowledged = 0;
    let mut batches = 0;
    loop {
        let report = pipeline::tick(&spool, &sim, b.user_id, b.transfer, "monitoring-bench", nz(4)).await?;
        batches += 1;
        dispatched += report.sample.dispatched;
        acknowledged += report.sample.acknowledged_bytes;
        if report.outcome == TickOutcome::ReadyToPublish {
            break;
        }
        assert_eq!(report.outcome, TickOutcome::Progress);
        assert!(batches < 10);
    }
    let elapsed = started.elapsed().as_secs_f64();
    let id = b.transfer.get();
    assert_eq!(
        db::query!("SELECT concurrency_observation IS NOT NULL FROM upload_transfers WHERE id={id}")
            .scalar::<bool>()
            .await?,
        Some(enabled)
    );
    assert_eq!(dispatched, 16);
    assert_eq!(acknowledged, 8 * 1024 * 1024);
    publication::publish_and_verify(&spool, &sim, b).await?;
    println!(
        "MONITOR_BENCH enabled={enabled} bytes={acknowledged} batches={batches} elapsed_ms={:.3} mib_s={:.5}",
        elapsed * 1000.0,
        8.0 / elapsed
    );
    // Compare the same observation switch in the read-only cache engine,
    // with an identical published fixture and a fresh cache in each trial.
    use app::domains::transfers::durable::spool::CacheTick;
    let owner = b.user_id;
    durable::request_spool_cleanup(owner, b.transfer).await?;
    let cleanup = durable::acquire_cleanup(owner, b.transfer, "monitoring-bench-cleanup", 60).await?;
    spool.cleanup(&cleanup).await?;
    assert_eq!(spool.request_cache(owner, id).await?.state, "queued");
    let cache_started = Instant::now();
    let mut read_batches = 0;
    loop {
        let outcome = spool.fill_cache_parallel(&sim, b, 4).await?;
        read_batches += 1;
        if outcome == CacheTick::Ready {
            break;
        }
        assert_eq!(outcome, CacheTick::Progress);
        assert!(read_batches < 10);
    }
    let download_elapsed = cache_started.elapsed().as_secs_f64();
    let row=db::query!("SELECT confirmed_bytes,concurrency_observation::text FROM download_cache WHERE object_id={id} AND user_id={owner} AND state='ready'").select_one().await?.expect("ready cache");
    assert_eq!(row.try_get::<i64>("confirmed_bytes")?, 8 * 1024 * 1024);
    let observation = row.try_get::<Option<String>>("concurrency_observation")?;
    assert_eq!(observation.is_some(), enabled);
    if let Some(value) = observation {
        let parsed: app::domains::transfers::durable::spool::download_monitoring::DownloadObservation =
            serde_json::from_str(&value)?;
        assert_eq!(parsed.effective, 4);
        assert_eq!(parsed.phase, "drained");
        assert_eq!(parsed.committed_bytes, Some(2 * 1024 * 1024));
    }
    assert_eq!(read_batches, 4);
    assert_eq!(spool.verified_source(owner, id).await?.size, 8 * 1024 * 1024);
    println!(
        "DOWNLOAD_MONITOR_BENCH enabled={enabled} bytes=8388608 batches={read_batches} elapsed_ms={:.3} mib_s={:.5}",
        download_elapsed * 1000.0,
        8.0 / download_elapsed
    );
    Ok(())
}

#[laravel::test(app = monitoring_on_app)]
async fn concurrency_monitoring_benchmark_on(_app: Application) -> laravel::Result<()> {
    benchmark_monitoring(true).await
}

#[laravel::test(app = monitoring_off_app)]
async fn concurrency_monitoring_benchmark_off(_app: Application) -> laravel::Result<()> {
    benchmark_monitoring(false).await
}

#[laravel::test(app = redis_app::playback_app)]
#[ignore = "isolated Redis and loopback transport benchmark"]
async fn music_concurrency_benchmark_controlled(_app: Application) -> laravel::Result<()> {
    use app::domains::transfers::{
        durable::pipeline::adaptive::{AdaptiveWindow, read_inputs},
        playback::{self, Pressure},
    };
    let (_root, spool, b) = fixture(16 * 1024 * 1024, 3).await?;
    let sim = Simulator::start(b, Duration::from_millis(50), Fault::None).await?;
    let mut controller = AdaptiveWindow::new(nz(3));
    let mut cursor = 0;
    // Learn from actual ACKs, not synthesized controller samples.
    while cursor < 8 * 1024 * 1024 {
        let mut input = read_inputs(b, false).await?;
        input.ready_parts = input
            .ready_parts
            .min(((8 * 1024 * 1024 - cursor) / (PART as u64)) as u32);
        let decision = controller.prepare_with_decision(input);
        let report =
            pipeline::tick_with_decision(&spool, &sim, b.user_id, b.transfer, "music-bench-warmup", decision).await?;
        assert_eq!(report.outcome, TickOutcome::Progress);
        controller.observe(report.outcome, report.sample);
        cursor = report.progress.confirmed.get();
    }
    for (label, pressure) in [
        ("idle", Pressure::Idle),
        ("active", Pressure::Active),
        ("at_risk", Pressure::AtRisk),
    ] {
        playback::record(b.user_id, pressure).await?;
        assert_eq!(playback::read(b.user_id).await, pressure);
        let end = cursor + 2 * 1024 * 1024;
        let started = Instant::now();
        let mut bytes = 0;
        let mut peak = 0;
        let mut batches = 0;
        while cursor < end {
            let mut input = read_inputs(b, false).await?;
            input.ready_parts = input.ready_parts.min(((end - cursor) / (PART as u64)) as u32);
            let decision = controller.prepare_with_decision(input);
            let report =
                pipeline::tick_with_decision(&spool, &sim, b.user_id, b.transfer, "music-bench", decision).await?;
            assert_eq!(report.outcome, TickOutcome::Progress);
            peak = peak.max(report.sample.dispatched);
            bytes += report.sample.acknowledged_bytes;
            batches += 1;
            cursor = report.progress.confirmed.get();
            controller.observe(report.outcome, report.sample);
        }
        let elapsed = started.elapsed().as_secs_f64();
        assert_eq!(bytes, 2 * 1024 * 1024);
        if pressure == Pressure::Active {
            assert!(peak <= 2);
        }
        if pressure == Pressure::AtRisk {
            assert_eq!(peak, 1);
        }
        println!(
            "MUSIC_BENCH pressure={label} bytes={bytes} peak={peak} batches={batches} elapsed_ms={:.3} mib_s={:.5}",
            elapsed * 1000.0,
            2.0 / elapsed
        );
    }
    assert_eq!(forward(&spool, &sim, b, 3).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, b).await?;
    Ok(())
}

#[laravel::test]
async fn effective_concurrency_reports_real_admission_and_expires(app: Application) -> laravel::Result<()> {
    use app::domains::transfers::durable::pipeline::adaptive::{AdaptiveWindow, read_inputs};
    let (_root, spool, b) = fixture(5 * PART, 2).await?;
    let user = User::query()
        .filter(User::id.eq(b.user_id as u64))
        .first_or_fail()
        .await?;
    let other = User::factory().create().await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    let id = b.transfer.get();
    let mut adaptive = AdaptiveWindow::new(nz(8));
    let decision = adaptive.prepare_with_decision(read_inputs(b, false).await?);
    let first =
        pipeline::tick_with_decision(&spool, &sim, b.user_id, b.transfer, "observed-adaptive", decision).await?;
    assert_eq!(first.sample.dispatched, 2);
    app.get("/transfers/status")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("uploads.0.configured_concurrency", 2)
        .assert_json_path("uploads.0.active_part_claims", 0)
        .assert_json_path("uploads.0.concurrency.effective", 2)
        .assert_json_path("uploads.0.concurrency.adaptive_target", 2)
        .assert_json_path("uploads.0.concurrency.worker_cap", 8)
        .assert_json_path(
            "uploads.0.concurrency.measured_batch.acknowledged_bytes",
            (2 * PART) as u64,
        )
        .assert_json_path("uploads.0.concurrency.global.granted", 2)
        .assert_json_path("uploads.0.concurrency.account.granted", 2)
        .assert_json_path("uploads.0.concurrency.connection.granted", 2)
        .assert_json_path("uploads.0.concurrency.dc.granted", 2);
    app.get("/transfers/status")
        .acting_as(&other)
        .await
        .assert_ok()
        .assert_json_count_at("uploads", 0);
    // A real fixed-width request is restricted by the durable transfer window.
    let second = pipeline::tick(&spool, &sim, b.user_id, b.transfer, "observed-fixed", nz(4)).await?;
    assert_eq!(second.sample.dispatched, 2);
    app.get("/transfers/status")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("uploads.0.concurrency.requested", 4)
        .assert_json_path("uploads.0.concurrency.effective", 2)
        .assert_json_path("uploads.0.concurrency.adaptive_target", serde_json::Value::Null)
        .assert_json_path("uploads.0.concurrency.reasons.0", "ready_parts_or_window");
    db::query!(
        "UPDATE upload_transfers SET concurrency_observed_at=clock_timestamp()-interval '61 seconds' WHERE id={id}"
    )
    .update()
    .await?;
    app.get("/transfers/status")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("uploads.0.concurrency", serde_json::Value::Null);
    db::query!("UPDATE upload_transfers SET concurrency_observed_at=clock_timestamp(),concurrency_generation=generation-1 WHERE id={id}").update().await?;
    app.get("/transfers/status")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("uploads.0.concurrency", serde_json::Value::Null);
    Ok(())
}

#[laravel::test]
async fn local_adaptive_pipeline_obeys_durable_window(_app: Application) -> laravel::Result<()> {
    use app::domains::transfers::durable::pipeline::adaptive::{AdaptiveWindow, read_inputs};
    let (_root, spool, b) = fixture(8 * 1024 * 1024, 4).await?;
    let sim = Simulator::start(b, Duration::from_millis(20), Fault::None).await?;
    let mut controller = AdaptiveWindow::new(nz(8));
    let mut ready = false;
    let mut acknowledged_bytes = 0;
    for _ in 0..32 {
        let input = read_inputs(b, false).await?;
        assert_eq!(input.durable_width, 4);
        let width = controller.prepare(input);
        let report = pipeline::tick(&spool, &sim, b.user_id, b.transfer, "adaptive-sim", width).await?;
        assert!(report.sample.dispatched <= width.get());
        assert_eq!(
            report.sample.acknowledged_bytes,
            u64::from(report.sample.acknowledged) * PART as u64
        );
        assert!(report.sample.elapsed >= report.sample.max_latency);
        acknowledged_bytes += report.sample.acknowledged_bytes;
        assert!(report.sample.dispatched <= 4);
        assert!(report.sample.dispatched <= controller.width().get());
        assert_eq!(report.sample.dispatched, report.sample.acknowledged);
        controller.observe(report.outcome, report.sample);
        if report.outcome == TickOutcome::ReadyToPublish {
            ready = true;
            break;
        }
        assert_eq!(report.outcome, TickOutcome::Progress);
    }
    assert!(ready);
    assert!(sim.peak() <= 4);
    assert_eq!(sim.sends(), 16);
    assert_eq!(acknowledged_bytes, 8 * 1024 * 1024);
    publication::publish_and_verify(&spool, &sim, b).await?;
    assert_eq!(
        durable::read_finalization(b.user_id, b.transfer).await?.state,
        "completed"
    );
    Ok(())
}

#[laravel::test]
async fn local_shared_bandwidth_budget(_app: Application) -> laravel::Result<()> {
    let size = 4 * PART;
    let (_root, spool, b) = fixture(size, 4).await?;
    let rate = 8 * 1024 * 1024;
    let sim = Simulator::start_profile(b, LinkProfile::limited(Duration::from_millis(5), rate)?, Fault::None).await?;
    let started = Instant::now();
    assert_eq!(forward(&spool, &sim, b, 4).await?, TickOutcome::ReadyToPublish);
    let elapsed = started.elapsed();
    assert_eq!(sim.transmitted_bytes(), size as u64);
    assert!(elapsed >= Duration::from_secs_f64(size as f64 / rate as f64));
    let before = Instant::now();
    publication::publish_and_verify(&spool, &sim, b).await?;
    assert_eq!(sim.transmitted_bytes(), 2 * size as u64);
    assert!(before.elapsed() >= Duration::from_secs_f64(size as f64 / rate as f64));
    assert_eq!(
        durable::read_finalization(b.user_id, b.transfer).await?.state,
        "completed"
    );
    println!(
        "SIM_LINK bytes={size} cap_bytes_per_second={rate} upload_ms={} payload_bytes_both_directions={}",
        elapsed.as_millis(),
        sim.transmitted_bytes()
    );
    Ok(())
}

#[laravel::test]
async fn local_temporary_failure_and_retry_deadline(_app: Application) -> laravel::Result<()> {
    let (_root, spool, b) = fixture(4 * PART, 4).await?;
    let sim = Simulator::start(b, Duration::from_millis(10), Fault::TemporaryOnce).await?;
    let report = pipeline::tick(&spool, &sim, b.user_id, b.transfer, "temporary-sample", nz(4)).await?;
    assert_eq!(report.outcome, TickOutcome::RetryScheduled);
    assert_eq!(report.sample.retryable_failures, 1);
    assert_eq!(report.sample.flood_wait_seconds, 0);
    assert_eq!(report.sample.proxy_failures, 0);
    assert_eq!(report.sample.acknowledged_bytes, (3 * PART) as u64);
    let id = b.transfer.get();
    let row = db::query!(
        "SELECT retry_class,retry_count,retry_at>clock_timestamp() AS waiting,generation,fence,provider_upload_id,lease_owner IS NULL AS released FROM upload_transfers WHERE id={id}"
    )
    .select_one()
    .await?
    .unwrap();
    assert_eq!(row.try_get::<String>("retry_class")?, "temporary_provider");
    assert_eq!(row.try_get::<i32>("retry_count")?, 1);
    assert!(row.try_get::<bool>("waiting")?);
    assert!(
        pipeline::tick(&spool, &sim, b.user_id, b.transfer, "early-retry", nz(1))
            .await
            .is_err()
    );
    assert_eq!(sim.sends(), 4);
    assert!(row.try_get::<bool>("released")?);
    let mut acked = sim.acknowledged_order();
    acked.sort_unstable();
    assert_eq!(acked, vec![1, 2, 3]);
    assert_eq!(
        db::query!("SELECT count(*) FROM upload_transfer_parts WHERE transfer_id={id} AND acknowledged_at IS NOT NULL")
            .scalar::<i64>()
            .await?,
        Some(3)
    );
    let generation = row.try_get::<i64>("generation")?;
    let provider_id = row.try_get::<String>("provider_upload_id")?;
    let fence = row.try_get::<i64>("fence")?;
    assert!(provider::next_ready(b.user_id, b.session_id, b.dc_id).await?.is_none());
    db::query!("UPDATE upload_transfers SET retry_at=clock_timestamp()-interval '1 second' WHERE id={id}")
        .update()
        .await?;
    assert_eq!(forward(&spool, &sim, b, 1).await?, TickOutcome::ReadyToPublish);
    assert_eq!(sim.sends(), 5);
    let after = db::query!("SELECT generation,provider_upload_id,fence FROM upload_transfers WHERE id={id}")
        .select_one()
        .await?
        .unwrap();
    assert_eq!(after.try_get::<i64>("generation")?, generation);
    assert_eq!(after.try_get::<String>("provider_upload_id")?, provider_id);
    assert!(after.try_get::<i64>("fence")? > fence);
    publication::publish_and_verify(&spool, &sim, b).await?;
    assert_eq!(sim.publishes(), 1);
    Ok(())
}

#[laravel::test]
async fn stable_telegram_file_id_rejects_collisions_and_inconsistent_generation_receipts(
    _app: Application,
) -> laravel::Result<()> {
    let (_root, spool, b) = fixture(3 * PART, 1).await?;
    let id = b.transfer.get();
    let scope = b.scope();
    let sim = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    let first = pipeline::tick(&spool, &sim, b.user_id, b.transfer, "first-id", nz(1)).await?;
    assert_eq!(first.progress.confirmed.get(), PART as u64);
    let wire_id = sim.file_id().expect("first part received");
    let handle = format!("{scope}:{wire_id}");
    assert_ne!(wire_id, 0);
    assert_eq!(
        db::query!(
            "SELECT provider_upload_id FROM upload_provider_generations WHERE transfer_id={id} AND generation=1"
        )
        .scalar::<String>()
        .await?,
        Some(handle.clone())
    );
    let lease = durable::acquire(b.user_id, b.transfer, "validate-id", 60).await?;
    durable::bind_provider_upload(&lease, &handle).await?;
    for bad in [
        format!("{scope}:0"),
        format!("{scope}:+123"),
        format!("{scope}:000123"),
        format!("{scope}:9223372036854775808"),
        format!("telegram:1:1:99:{wire_id}"),
    ] {
        assert!(durable::bind_provider_upload(&lease, &bad).await.is_err());
        assert!(durable::restart_generation(&lease, &bad).await.is_err());
    }
    assert!(durable::restart_generation(&lease, &handle).await.is_err());

    let (other_public, _) = spool
        .reserve_tus(
            b.user_id,
            FileSize::new(PART as u64)?,
            nz(PART as u32),
            nz(4000),
            nz(1),
            TusReservationOptions {
                metadata: String::new(),
                ttl_seconds: 3600,
            },
        )
        .await?;
    let other = durable::tus_info(b.user_id, &other_public).await?.id;
    provider::bind(b.user_id, other, b.session_id).await?;
    let other_lease = durable::acquire(b.user_id, other, "collision", 60).await?;
    assert!(durable::bind_provider_upload(&other_lease, &handle).await.is_err());
    let other_id = other.get();
    assert_eq!(
        db::query!("SELECT count(*) FROM upload_provider_generations WHERE transfer_id={other_id}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    // A corrupted current pointer must never select a different remote file.
    let wrong = format!("{scope}:{}", if wire_id == 123 { 124 } else { 123 });
    db::query!("UPDATE upload_transfers SET provider_upload_id={wrong},lease_expires_at=clock_timestamp()-interval '1 second' WHERE id={id}").update().await?;
    assert_eq!(
        spool.recover_expired_transfers().await?,
        vec![(b.transfer, durable::recovery::RecoveryOutcome::PartReview)]
    );
    assert_eq!(durable::read_finalization(b.user_id, b.transfer).await?.state, "paused");
    db::query!("UPDATE upload_transfers SET state='queued' WHERE id={id}")
        .update()
        .await?;
    let error = pipeline::tick(&spool, &sim, b.user_id, b.transfer, "bad-checkpoint", nz(1))
        .await
        .unwrap_err();
    assert!(matches!(
        error.downcast_ref::<durable::DurableError>(),
        Some(durable::DurableError::CorruptCheckpoint)
    ));
    assert_eq!(sim.sends(), 1);
    assert_eq!(durable::read_progress(b.user_id, b.transfer).await?, first.progress);
    db::query!("UPDATE upload_transfers SET provider_upload_id={handle},state='queued' WHERE id={id}")
        .update()
        .await?;
    assert_eq!(forward(&spool, &sim, b, 1).await?, TickOutcome::ReadyToPublish);
    assert_eq!(sim.file_id(), Some(wire_id));
    assert_eq!(sim.sends(), 3);
    publication::publish_and_verify(&spool, &sim, b).await?;
    assert_eq!(sim.publishes(), 1);
    Ok(())
}

#[laravel::test]
async fn local_prepublication_generation_recovery(_app: Application) -> laravel::Result<()> {
    let (_root, spool, b) = fixture(4 * PART, 2).await?;
    let old_sim = Simulator::start(b, Duration::from_millis(5), Fault::MissingUploadPart).await?;
    let report = pipeline::tick(&spool, &old_sim, b.user_id, b.transfer, "old-generation", nz(1)).await?;
    assert_eq!(report.outcome, TickOutcome::Progress);
    assert_eq!(report.progress.confirmed.get(), PART as u64);
    assert_eq!(old_sim.publishes(), 0);
    let lease = durable::acquire(b.user_id, b.transfer, "unproven-reset", 60).await?;
    let replacement = format!("{}:987654321", b.scope());
    let before = durable::read_progress(b.user_id, b.transfer).await?;
    assert!(durable::restart_generation(&lease, &replacement).await.is_err());
    assert_eq!(durable::read_progress(b.user_id, b.transfer).await?, before);
    expire_worker(b).await?;
    assert_eq!(
        spool.recover_expired_transfers().await?,
        vec![(b.transfer, durable::recovery::RecoveryOutcome::Resumable)]
    );
    let rotated = pipeline::tick(&spool, &old_sim, b.user_id, b.transfer, "explicit-expiry", nz(1)).await?;
    assert_eq!(rotated.progress.generation.get(), 2);
    assert_eq!(rotated.progress.ingress.get(), 4 * PART as u64);
    assert_eq!(rotated.progress.confirmed, ByteCount::ZERO);
    assert!(durable::renew(&lease, 60).await.is_err());
    assert_eq!(old_sim.sends(), 2);
    assert_eq!(old_sim.publishes(), 0);
    let next = durable::acquire(b.user_id, b.transfer, "third-generation-forbidden", 60).await?;
    assert!(
        durable::restart_generation(&next, &format!("{}:987654322", b.scope()))
            .await
            .is_err()
    );
    expire_worker(b).await?;
    assert_eq!(
        spool.recover_expired_transfers().await?,
        vec![(b.transfer, durable::recovery::RecoveryOutcome::Resumable)]
    );
    let fresh = Simulator::start(b, Duration::from_millis(5), Fault::None).await?;
    assert_eq!(forward(&spool, &fresh, b, 2).await?, TickOutcome::ReadyToPublish);
    assert_eq!(fresh.sends(), 4);
    let id = b.transfer.get();
    let count=db::query!("SELECT count(*) FROM upload_transfer_parts old JOIN upload_transfer_parts new ON new.transfer_id=old.transfer_id AND new.part_index=old.part_index WHERE old.transfer_id={id} AND old.generation=1 AND new.generation=2 AND old.digest=new.digest").scalar::<i64>().await?;
    assert_eq!(count, Some(2));
    publication::publish_and_verify(&spool, &fresh, b).await?;
    assert_eq!(
        durable::read_finalization(b.user_id, b.transfer).await?.state,
        "completed"
    );
    Ok(())
}

#[laravel::test]
async fn local_slow_ingress_commits_only_complete_parts(_app: Application) -> laravel::Result<()> {
    let size = 2 * PART + 17;
    let (_root, spool, b) = empty_fixture(size, 4).await?;
    let sim = Simulator::start(b, Duration::from_millis(10), Fault::None).await?;
    append(&spool, b, 0, PART / 2).await?;
    assert_eq!(forward(&spool, &sim, b, 4).await?, TickOutcome::WaitingForIngress);
    assert_eq!(sim.sends(), 0);
    append(&spool, b, PART / 2, PART).await?;
    let report = pipeline::tick(&spool, &sim, b.user_id, b.transfer, "slow-ingress", nz(4)).await?;
    assert_eq!(report.progress.confirmed.get(), PART as u64);
    append(&spool, b, PART, 2 * PART).await?;
    let report = pipeline::tick(&spool, &sim, b.user_id, b.transfer, "slow-ingress", nz(4)).await?;
    assert_eq!(report.progress.confirmed.get(), 2 * PART as u64);
    append(&spool, b, 2 * PART, size).await?;
    assert_eq!(forward(&spool, &sim, b, 4).await?, TickOutcome::ReadyToPublish);
    assert_eq!(sim.sends(), 3);
    publication::publish_and_verify(&spool, &sim, b).await?;
    Ok(())
}

#[laravel::test]
async fn local_large_50_mib(_app: Application) -> laravel::Result<()> {
    staged_memory_fixture(50 * 1024 * 1024 + 17).await
}

#[laravel::test]
async fn local_memory_4_mib(_app: Application) -> laravel::Result<()> {
    staged_memory_fixture(4 * 1024 * 1024 + 17).await
}

async fn staged_memory_fixture(size: usize) -> laravel::Result<()> {
    // Each measured invocation runs in its own test process. VmHWM covers
    // the whole process including the framework and loopback simulator.
    fn peak_rss_kib() -> std::io::Result<u64> {
        std::fs::read_to_string("/proc/self/status")?
            .lines()
            .find_map(|line| line.strip_prefix("VmHWM:"))
            .and_then(|line| line.split_whitespace().next())
            .and_then(|value| value.parse().ok())
            .ok_or_else(|| std::io::Error::other("VmHWM unavailable"))
    }
    let initial_hwm = peak_rss_kib()?;
    // This existing provider-only benchmark intentionally stages a local
    // unbound source first; live bound TUS now throttles at creation.
    let (_root, spool, owner, session, id) = unbound_fixture(size, 8).await?;
    for offset in (0..size).step_by(PART) {
        let lease = durable::acquire_ingress(owner, id, 60).await?;
        spool
            .append_ingress(
                &lease,
                ByteCount::new(offset as u64)?,
                payload(offset, (offset + PART).min(size)),
            )
            .await?;
        durable::release_ingress(&lease).await?;
    }
    let b = provider::bind(owner, id, session).await?;
    let sim = Simulator::start(b, Duration::from_millis(2), Fault::None).await?;
    let started = Instant::now();
    assert_eq!(forward(&spool, &sim, b, 8).await?, TickOutcome::ReadyToPublish);
    let upload = started.elapsed();
    assert_eq!(sim.sends(), size.div_ceil(PART));
    assert_numbering(b, &sim, size, 1, &[]).await?;
    assert!(sim.peak() <= 8);
    publication::publish_and_verify(&spool, &sim, b).await?;
    assert_eq!(sim.transmitted_bytes(), 2 * size as u64);
    assert_eq!(
        durable::read_finalization(b.user_id, b.transfer).await?.state,
        "completed"
    );
    println!(
        "SIM_LARGE bytes={size} parts={} upload_ms={} total_ms={} peak={} verified=true",
        sim.sends(),
        upload.as_millis(),
        started.elapsed().as_millis(),
        sim.peak()
    );
    println!(
        "SIM_MEMORY bytes={size} width=8 initial_hwm_kib={initial_hwm} peak_rss_kib={}",
        peak_rss_kib()?
    );
    Ok(())
}

async fn expire_worker(b: provider::UploadBinding) -> laravel::Result<()> {
    let id = b.transfer.get();
    db::query!("UPDATE upload_transfers SET lease_expires_at=clock_timestamp()-interval '1 second' WHERE id={id} AND lease_owner IS NOT NULL").update().await?;
    Ok(())
}

#[laravel::test]
async fn expired_clean_checkpoint_is_rediscovered_without_resending_acks(_app: Application) -> laravel::Result<()> {
    use durable::recovery::RecoveryOutcome;
    let (_root, spool, b) = fixture(4 * PART, 2).await?;
    let sim = Simulator::start(b, Duration::from_millis(5), Fault::None).await?;
    let first = pipeline::tick(&spool, &sim, b.user_id, b.transfer, "first-worker", nz(2)).await?;
    assert_eq!(first.progress.confirmed.get(), 2 * PART as u64);
    let abandoned = durable::acquire(b.user_id, b.transfer, "abandoned", 60).await?;
    assert!(
        provider::recover_expired_work(b.user_id, b.session_id, b.dc_id)
            .await?
            .is_empty()
    );
    expire_worker(b).await?;
    assert!(provider::next_ready(b.user_id, b.session_id, b.dc_id).await?.is_none());
    assert!(
        provider::recover_expired_work(b.user_id, b.session_id, 4)
            .await?
            .is_empty()
    );
    assert!(
        provider::recover_expired_work(b.user_id + 1, b.session_id, b.dc_id)
            .await?
            .is_empty()
    );
    assert_eq!(
        provider::recover_expired_work(b.user_id, b.session_id, b.dc_id).await?,
        vec![(b.transfer, RecoveryOutcome::Resumable)]
    );
    assert!(
        provider::recover_expired_work(b.user_id, b.session_id, b.dc_id)
            .await?
            .is_empty()
    );
    assert!(durable::renew(&abandoned, 60).await.is_err());
    assert!(
        durable::claim(
            &abandoned,
            app::domains::transfers::PartIndex::new(2),
            app::domains::transfers::Sha256Digest::from_bytes([0; 32])
        )
        .await
        .is_err()
    );
    assert_eq!(provider::next_ready(b.user_id, b.session_id, b.dc_id).await?, Some(b));
    // No queue wake-up or notification is dispatched.
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    assert_eq!(sim.sends(), 4);
    publication::publish_and_verify(&spool, &sim, b).await?;
    Ok(())
}

#[laravel::test]
async fn expired_claim_is_quarantined_and_never_automatically_replayed(_app: Application) -> laravel::Result<()> {
    use app::domains::transfers::PartIndex;
    use durable::recovery::RecoveryOutcome;
    let (_root, spool, b) = fixture(2 * PART, 2).await?;
    let lease = durable::acquire(b.user_id, b.transfer, "crashed-worker", 60).await?;
    durable::bind_provider_upload(&lease, &format!("{}:12345", b.scope())).await?;
    let (_, digest) = spool.read_part(&lease, PartIndex::new(0)).await?;
    let claim = durable::claim(&lease, PartIndex::new(0), digest).await?;
    expire_worker(b).await?;
    assert_eq!(
        provider::recover_expired_work(b.user_id, b.session_id, b.dc_id).await?,
        vec![(b.transfer, RecoveryOutcome::PartReview)]
    );
    assert_eq!(durable::read_finalization(b.user_id, b.transfer).await?.state, "paused");
    assert!(durable::acknowledge(&lease, claim).await.is_err());
    assert!(provider::next_ready(b.user_id, b.session_id, b.dc_id).await?.is_none());
    assert!(durable::request_spool_cleanup(b.user_id, b.transfer).await.is_err());
    let sim = Simulator::start(b, Duration::from_millis(5), Fault::None).await?;
    assert!(
        pipeline::tick(&spool, &sim, b.user_id, b.transfer, "successor", nz(2))
            .await
            .is_err()
    );
    assert_eq!(sim.sends(), 0);
    Ok(())
}

#[laravel::test]
async fn expired_publication_intent_keeps_locator_and_never_resends(_app: Application) -> laravel::Result<()> {
    use durable::recovery::RecoveryOutcome;
    let (_root, spool, b) = fixture(2 * PART, 2).await?;
    let sim = Simulator::start(b, Duration::from_millis(5), Fault::LostPublicationAck).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    assert!(publication::publish_and_verify(&spool, &sim, b).await.is_err());
    let before = durable::read_finalization(b.user_id, b.transfer).await?;
    expire_worker(b).await?;
    assert_eq!(
        provider::recover_expired_work(b.user_id, b.session_id, b.dc_id).await?,
        vec![(b.transfer, RecoveryOutcome::PublicationReview)]
    );
    let after = durable::read_finalization(b.user_id, b.transfer).await?;
    assert_eq!(after.state, "needs_review");
    assert_eq!(after.publication_key, before.publication_key);
    assert_eq!(after.source_digest, before.source_digest);
    assert_eq!(after.file_identifier, before.file_identifier);
    assert!(
        provider::next_publication(b.user_id, b.session_id, b.dc_id)
            .await?
            .is_none()
    );
    assert!(publication::publish_and_verify(&spool, &sim, b).await.is_err());
    publication::verify_existing(&sim, b, sim.message_id()).await?;
    assert_eq!(sim.publishes(), 1);
    assert_eq!(
        durable::read_finalization(b.user_id, b.transfer).await?.state,
        "completed"
    );
    Ok(())
}

// Pause a single read after it has obtained real simulator bytes. This
// gives the test a deterministic late reply without a sleep-based race.
struct HeldRead<'a, T> {
    inner: &'a T,
    offset: i64,
    arrived: tokio::sync::Notify,
    release: tokio::sync::Notify,
}
impl<'a, T> HeldRead<'a, T> {
    fn new(inner: &'a T, offset: i64) -> Self {
        Self {
            inner,
            offset,
            arrived: tokio::sync::Notify::new(),
            release: tokio::sync::Notify::new(),
        }
    }
}
impl<T: publication::PublicationTransport<Location = i32> + Sync> publication::PublicationTransport
    for HeldRead<'_, T>
{
    type Location = i32;
    fn scope(&self) -> &str {
        publication::PublicationTransport::scope(self.inner)
    }
    async fn preflight(&self) -> laravel::Result<()> {
        publication::PublicationTransport::preflight(self.inner).await
    }
    async fn publish(&self, r: &publication::PublishRequest) -> laravel::Result<i32> {
        publication::PublicationTransport::publish(self.inner, r).await
    }
    async fn inspect(&self, id: i32) -> laravel::Result<publication::RemoteDocument<i32>> {
        publication::PublicationTransport::inspect(self.inner, id).await
    }
    async fn read_chunk(&self, id: &i32, offset: i64) -> laravel::Result<Vec<u8>> {
        let data = publication::PublicationTransport::read_chunk(self.inner, id, offset).await?;
        if offset == self.offset {
            self.arrived.notify_one();
            self.release.notified().await;
        }
        Ok(data)
    }
}

#[laravel::test]
async fn expired_verification_late_read_cannot_overwrite_successor_completion(
    _app: Application,
) -> laravel::Result<()> {
    use durable::recovery::RecoveryOutcome;
    let (_root, spool, b) = fixture(2 * PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    let held = HeldRead::new(&sim, 0);
    let id = b.transfer.get();
    let (old, recovered) = tokio::join!(publication::publish_and_verify(&spool, &held, b), async {
        let result = tokio::time::timeout(Duration::from_secs(10), async {
            held.arrived.notified().await;
            let before = durable::read_finalization(b.user_id, b.transfer).await?;
            assert_eq!(before.state, "verifying");
            assert_eq!(before.telegram_message_id, Some(sim.message_id()));
            let fence = db::query!("SELECT fence FROM upload_transfers WHERE id={id}")
                .scalar::<i64>()
                .await?
                .unwrap();
            assert!(
                durable::acquire_finalization(b.user_id, b.transfer, "premature", 60)
                    .await
                    .is_err()
            );
            expire_worker(b).await?;
            assert_eq!(
                spool.recover_expired_transfers().await?,
                vec![(b.transfer, RecoveryOutcome::PublicationReview)]
            );
            assert!(spool.recover_expired_transfers().await?.is_empty());
            assert_eq!(
                durable::read_finalization(b.user_id, b.transfer).await?.publication_key,
                before.publication_key
            );
            assert!(
                provider::next_publication(b.user_id, b.session_id, b.dc_id)
                    .await?
                    .is_none()
            );
            publication::verify_existing(&sim, b, sim.message_id()).await?;
            let final_fence = db::query!("SELECT fence FROM upload_transfers WHERE id={id}")
                .scalar::<i64>()
                .await?
                .unwrap();
            assert!(final_fence > fence);
            Ok::<_, laravel::Error>(final_fence)
        })
        .await;
        held.release.notify_one();
        result?
    });
    let fence = recovered?;
    assert!(old.is_err(), "late verification must not complete");
    assert_eq!(
        db::query!("SELECT fence FROM upload_transfers WHERE id={id}")
            .scalar::<i64>()
            .await?,
        Some(fence)
    );
    assert_eq!(
        durable::read_finalization(b.user_id, b.transfer).await?.state,
        "completed"
    );
    assert_eq!(
        db::query!("SELECT count(*) FROM files WHERE object_id={id}")
            .scalar::<i64>()
            .await?,
        Some(1)
    );
    assert_eq!(sim.publishes(), 1);
    assert_eq!(sim.sends(), 3);
    Ok(())
}

#[laravel::test]
async fn cache_abandoned_read_releases_guard_and_resumes_only_committed_prefix(
    _app: Application,
) -> laravel::Result<()> {
    use app::domains::transfers::durable::spool::{CacheAction, CacheTick};
    let (root, spool, b) = fixture(2 * PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, b).await?;
    let user = b.user_id;
    let id = b.transfer.get();
    durable::request_spool_cleanup(user, b.transfer).await?;
    let cleanup = durable::acquire_cleanup(user, b.transfer, "cache-lease-test", 60).await?;
    spool.cleanup(&cleanup).await?;
    spool.request_cache(user, id).await?;
    assert_eq!(spool.fill_cache(&sim, b).await?, CacheTick::Progress);
    let key = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id}")
        .scalar::<String>()
        .await?
        .unwrap();
    let path = root.path().join(format!("{key}.cache"));
    let held = HeldRead::new(&sim, PART as i64);
    let fence;
    {
        let pending = spool.fill_cache(&held, b);
        tokio::pin!(pending);
        tokio::select! {
            result=&mut pending=>panic!("read completed before gate: {result:?}"),
            result=tokio::time::timeout(Duration::from_secs(5),held.arrived.notified())=>{result?;}
        }
        fence = db::query!("SELECT fence FROM download_cache WHERE object_id={id}")
            .scalar::<i64>()
            .await?
            .unwrap();
        let sent = sim.transmitted_bytes();
        assert_eq!(spool.fill_cache(&sim, b).await?, CacheTick::Idle);
        assert!(spool.control_cache(user, id, CacheAction::Pause).await.is_err());
        assert_eq!(sim.transmitted_bytes(), sent);
        assert_eq!(spool.cache_status(user, id).await?.confirmed_bytes, PART.to_string());
        assert_eq!(std::fs::read(&path)?, payload(0, PART));
        // Drop the abandoned read future while it owns the object guard.
        // No cache cursor can be committed after the future is dropped.
    }
    assert_eq!(spool.control_cache(user, id, CacheAction::Pause).await?.state, "paused");
    assert_eq!(
        spool.control_cache(user, id, CacheAction::Resume).await?.state,
        "queued"
    );
    let limit = ByteCount::new(64 * 1024 * 1024)?;
    drop(spool);
    let spool = Spool::open(root.path(), limit, limit, ByteCount::ZERO)?;
    let sent = sim.transmitted_bytes();
    assert_eq!(spool.fill_cache_parallel(&sim, b, 2).await?, CacheTick::Ready);
    assert_eq!(sim.transmitted_bytes() - sent, (PART + 17) as u64);
    assert!(
        db::query!("SELECT fence FROM download_cache WHERE object_id={id}")
            .scalar::<i64>()
            .await?
            .unwrap()
            > fence
    );
    assert_eq!(std::fs::read(&path)?, payload(0, 2 * PART + 17));
    assert_eq!(spool.cache_status(user, id).await?.state, "ready");
    assert_eq!(sim.publishes(), 1);
    Ok(())
}

#[laravel::test]
async fn expired_pre_intent_finalization_reopens_only_safe_checkpoint(_app: Application) -> laravel::Result<()> {
    use durable::recovery::RecoveryOutcome;
    let (_root, spool, b) = fixture(2 * PART, 2).await?;
    let sim = Simulator::start(b, Duration::from_millis(5), Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    let abandoned = durable::acquire_finalization(b.user_id, b.transfer, "pre-intent", 60).await?;
    expire_worker(b).await?;
    assert_eq!(
        provider::recover_expired_work(b.user_id, b.session_id, b.dc_id).await?,
        vec![(b.transfer, RecoveryOutcome::Resumable)]
    );
    assert!(durable::renew(&abandoned, 60).await.is_err());
    assert_eq!(
        provider::next_publication(b.user_id, b.session_id, b.dc_id).await?,
        Some(b)
    );
    publication::publish_and_verify(&spool, &sim, b).await?;
    assert_eq!(sim.publishes(), 1);
    Ok(())
}

#[test]
#[ignore = "subprocess fixture; invoked only by local_sigkill_ingress_tail_recovery"]
fn crash_writer_child() {
    use std::{fs::OpenOptions, io::Write, os::unix::fs::OpenOptionsExt, path::PathBuf};
    let root = PathBuf::from(std::env::var_os("ROXI_TEST_CRASH_ROOT").expect("test temp directory"));
    let key = std::env::var("ROXI_TEST_CRASH_KEY").expect("test spool key");
    assert_eq!(key.len(), 36);
    assert!(key.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-'));
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32)
        .open(root.join(format!("{key}.lock")))
        .unwrap();
    rustix::fs::flock(&lock, rustix::fs::FlockOperation::LockExclusive).unwrap();
    let mut file = OpenOptions::new()
        .append(true)
        .custom_flags(rustix::fs::OFlags::NOFOLLOW.bits() as i32)
        .open(root.join(format!("{key}.data")))
        .unwrap();
    file.write_all(&[0xAA; 128]).unwrap();
    file.sync_all().unwrap();
    std::fs::File::open(&root).unwrap().sync_all().unwrap();
    std::fs::write(root.join("crash-writer-ready"), b"synced").unwrap();
    // Parent kills this exact test child while it still holds the lock.
    std::thread::sleep(Duration::from_secs(30));
    panic!("crash writer was not killed");
}

#[laravel::test]
async fn local_sigkill_ingress_tail_recovery(_app: Application) -> laravel::Result<()> {
    use std::os::unix::process::ExitStatusExt;
    let (root, spool, b) = empty_fixture(2 * PART + 17, 2).await?;
    append(&spool, b, 0, PART).await?;
    let stale = durable::acquire_ingress(b.user_id, b.transfer, 60).await?;
    let id = b.transfer.get();
    let key = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id}")
        .scalar::<String>()
        .await?
        .unwrap();
    let dir = root.path().to_owned();
    let child_dir = dir.clone();
    let child_key = key.clone();
    let status = tokio::task::spawn_blocking(move || -> std::io::Result<_> {
        let mut child = std::process::Command::new(std::env::current_exe()?)
            .args(["--exact", "crash_writer_child", "--ignored", "--nocapture"])
            .env("ROXI_TEST_CRASH_ROOT", &child_dir)
            .env("ROXI_TEST_CRASH_KEY", &child_key)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()?;
        let started = Instant::now();
        let marker = child_dir.join("crash-writer-ready");
        while !marker.exists() && started.elapsed() < Duration::from_secs(5) {
            if let Some(status) = child.try_wait()? {
                return Err(std::io::Error::other(format!("crash fixture exited early: {status}")));
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let ready = marker.exists();
        child.kill()?;
        let status = child.wait()?;
        if !ready {
            return Err(std::io::Error::other("crash fixture did not reach fsync checkpoint"));
        }
        Ok(status)
    })
    .await??;
    assert_eq!(status.signal(), Some(9));
    assert_eq!(
        std::fs::metadata(dir.join(format!("{key}.data")))?.len(),
        PART as u64 + 128
    );
    assert_eq!(
        durable::read_progress(b.user_id, b.transfer).await?.ingress.get(),
        PART as u64
    );
    // Advance only the test lease deadline; never restart the shared DB or kill a real app process.
    db::query!(
        "UPDATE upload_transfers SET ingress_lease_expires_at=clock_timestamp()-interval '1 second' WHERE id={id}"
    )
    .update()
    .await?;
    drop(spool);
    let limit = ByteCount::new(64 * 1024 * 1024)?;
    let spool = Spool::open(&dir, limit, limit, ByteCount::ZERO)?;
    assert_eq!(spool.recover_expired_ingress().await?, 1);
    assert_eq!(spool.recover_expired_ingress().await?, 0);
    assert_eq!(
        std::fs::metadata(dir.join(format!("{key}.data")))?.len(),
        PART as u64 + 128
    );
    assert_eq!(
        durable::read_progress(b.user_id, b.transfer).await?.ingress.get(),
        PART as u64
    );
    let successor = durable::acquire_ingress(b.user_id, b.transfer, 60).await?;
    assert!(
        spool
            .append_ingress(&stale, ByteCount::new(PART as u64)?, vec![1])
            .await
            .is_err()
    );
    // Stale release must not clear the successor's fence.
    durable::release_ingress(&stale).await?;
    spool
        .append_ingress(&successor, ByteCount::new(PART as u64)?, payload(PART, 2 * PART))
        .await?;
    durable::release_ingress(&successor).await?;
    assert_eq!(
        std::fs::metadata(dir.join(format!("{key}.data")))?.len(),
        2 * PART as u64
    );
    append(&spool, b, 2 * PART, 2 * PART + 17).await?;
    let sim = Simulator::start(b, Duration::from_millis(5), Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, b).await?;
    assert_eq!(
        durable::read_finalization(b.user_id, b.transfer).await?.state,
        "completed"
    );
    Ok(())
}

struct HttpResponse {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl HttpResponse {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find_map(|(key, value)| key.eq_ignore_ascii_case(name).then_some(value.as_str()))
    }
}

async fn http_request(
    address: std::net::SocketAddr,
    method: &str,
    path: &str,
    headers: &[(&str, String)],
    body: &[u8],
) -> std::io::Result<HttpResponse> {
    let client = reqwest::Client::builder()
        .no_proxy()
        .pool_max_idle_per_host(0)
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|error| std::io::Error::other(error.to_string()))?;
    let method =
        reqwest::Method::from_bytes(method.as_bytes()).map_err(|error| std::io::Error::other(error.to_string()))?;
    let mut request = client
        .request(method, format!("http://{address}{path}"))
        .header(reqwest::header::CONNECTION, "close");
    for (name, value) in headers {
        let name = reqwest::header::HeaderName::from_bytes(name.as_bytes())
            .map_err(|error| std::io::Error::other(error.to_string()))?;
        let value =
            reqwest::header::HeaderValue::from_str(value).map_err(|error| std::io::Error::other(error.to_string()))?;
        request = request.header(name, value);
    }
    let response = request
        .body(body.to_vec())
        .send()
        .await
        .map_err(|error| std::io::Error::other(error.to_string()))?;
    let status = response.status().as_u16();
    let headers = response
        .headers()
        .iter()
        .filter_map(|(name, value)| Some((name.as_str().to_owned(), value.to_str().ok()?.to_owned())))
        .collect();
    let body = response
        .bytes()
        .await
        .map_err(|error| std::io::Error::other(error.to_string()))?
        .to_vec();
    Ok(HttpResponse { status, headers, body })
}

fn update_cookies(response: &HttpResponse, cookies: &mut std::collections::BTreeMap<String, String>) {
    for (name, value) in &response.headers {
        if !name.eq_ignore_ascii_case("set-cookie") {
            continue;
        }
        if let Some((cookie, _)) = value.split_once(';')
            && let Some((key, value)) = cookie.split_once('=')
        {
            cookies.insert(key.to_owned(), value.to_owned());
        }
    }
}

fn cookie_header(cookies: &std::collections::BTreeMap<String, String>) -> String {
    cookies
        .iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect::<Vec<_>>()
        .join("; ")
}

fn csrf_token(body: &[u8]) -> std::io::Result<String> {
    let html = std::str::from_utf8(body).map_err(|error| std::io::Error::other(error.to_string()))?;
    let marker = "<meta name=\"csrf-token\" content=\"";
    let start = html
        .find(marker)
        .map(|index| index + marker.len())
        .ok_or_else(|| std::io::Error::other("HTML page has no CSRF token"))?;
    html[start..]
        .split_once('"')
        .map(|(token, _)| token.to_owned())
        .ok_or_else(|| std::io::Error::other("HTML page has malformed CSRF token"))
}

struct HttpServerChild(std::process::Child);

impl HttpServerChild {
    fn stop(&mut self) -> std::io::Result<std::process::ExitStatus> {
        self.0.kill()?;
        self.0.wait()
    }
}

impl Drop for HttpServerChild {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn crash_cluster_root() -> std::path::PathBuf {
    let path =
        std::path::PathBuf::from(std::env::var_os("ROXI_CRASH_CLUSTER_ROOT").expect("run scripts/qa-crash-local.sh"));
    let target = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target");
    assert!(path.parent() == Some(target.as_path()) || path.parent() == Some(std::path::Path::new("/tmp")));
    assert_eq!(std::fs::canonicalize(&path).unwrap(), path);
    assert!(
        path.file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("roxifile-crash-")
    );
    assert!(path.join("db/PG_VERSION").is_file() && path.join("socket/.s.PGSQL.5432").exists());
    path
}
fn crash_app(root: &std::path::Path) -> Application {
    let url = format!(
        "postgresql://roxifile_rust_test@localhost/roxi_storage_test?host={}/socket&port=5432",
        root.display()
    );
    app::configure()
        .for_testing(root)
        .with_env("DATABASE_URL", url)
        .with_env("APP_KEY", "base64:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=")
        .with_env(
            "ROXIFILE_SPOOL_PATH",
            root.join("guarded-spool").to_string_lossy().into_owned(),
        )
        .with_env("ROXIFILE_SPOOL_GLOBAL_LIMIT_BYTES", "67108864")
        .with_env("ROXIFILE_SPOOL_USER_LIMIT_BYTES", "67108864")
        .with_env("ROXIFILE_SPOOL_MIN_FREE_BYTES", "0")
        .with_env(
            "ROXIFILE_UPLOAD_GLOBAL_PARALLEL_PARTS",
            std::env::var("ROXI_CRASH_GLOBAL_PARTS").unwrap_or_else(|_| "16".into()),
        )
        .with_env(
            "ROXIFILE_UPLOAD_ACCOUNT_PARALLEL_PARTS",
            std::env::var("ROXI_CRASH_ACCOUNT_PARTS").unwrap_or_else(|_| "8".into()),
        )
        .with_env(
            "ROXIFILE_UPLOAD_CONNECTION_PARALLEL_PARTS",
            std::env::var("ROXI_CRASH_CONNECTION_PARTS").unwrap_or_else(|_| "8".into()),
        )
        .with_env(
            "ROXIFILE_UPLOAD_DC_PARALLEL_PARTS",
            std::env::var("ROXI_CRASH_DC_PARTS").unwrap_or_else(|_| "8".into()),
        )
        .with_envs([
            ("APP_ENV", "testing"),
            ("DB_CONNECTION", "postgres"),
            ("DB_MAX_CONNECTIONS", "4"),
            ("DB_TIME_PRECISION", "6"),
            ("DB_READ_HOSTS", ""),
            ("DB_WRITE_URL", ""),
            ("CACHE_STORE", "memory"),
            ("QUEUE_CONNECTION", "sync"),
            ("SESSION_DRIVER", "memory"),
            ("LOG_CHANNEL", "stderr"),
            ("OTEL_SDK_DISABLED", "true"),
        ])
        .create()
}

fn start_http_server(
    root: &std::path::Path,
    spool: &std::path::Path,
) -> std::io::Result<(HttpServerChild, std::net::SocketAddr)> {
    start_http_server_with_protected(root, spool, false)
}

fn start_http_server_with_protected(
    root: &std::path::Path,
    spool: &std::path::Path,
    protected: bool,
) -> std::io::Result<(HttpServerChild, std::net::SocketAddr)> {
    let reserved = std::net::TcpListener::bind(("127.0.0.1", 0))?;
    let address = reserved.local_addr()?;
    drop(reserved);
    let database = format!(
        "postgresql://roxifile_rust_test@localhost/roxi_storage_test?host={}/socket&port=5432",
        root.display()
    );
    let child = std::process::Command::new(env!("CARGO_BIN_EXE_roxifile-rust"))
        .args(["serve", "--host", "127.0.0.1", "--port", &address.port().to_string()])
        .env("APP_ENV", "testing")
        .env("APP_KEY", "base64:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=")
        .env("APP_URL", format!("http://{address}"))
        .env("DATABASE_URL", database)
        .env("DB_CONNECTION", "postgres")
        .env("DB_MAX_CONNECTIONS", "4")
        .env("DB_TIME_PRECISION", "6")
        .env("DB_READ_HOSTS", "")
        .env("DB_WRITE_URL", "")
        .env("CACHE_STORE", "memory")
        .env("QUEUE_CONNECTION", "sync")
        .env("SESSION_DRIVER", "memory")
        .env("MAIL_MAILER", "log")
        .env("LOG_CHANNEL", "stderr")
        .env("OTEL_SDK_DISABLED", "true")
        .env(
            "ROXIFILE_TUS_PROTECTED_REGISTRATION",
            if protected { "true" } else { "false" },
        )
        .env(
            "ROXIFILE_TUS_PROTECTED_HEADER_INGRESS",
            if protected { "true" } else { "false" },
        )
        .env("ROXIFILE_SPOOL_PATH", spool)
        .env("ROXIFILE_SPOOL_GLOBAL_LIMIT_BYTES", "67108864")
        .env("ROXIFILE_SPOOL_USER_LIMIT_BYTES", "67108864")
        .env("ROXIFILE_SPOOL_MIN_FREE_BYTES", "0")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::inherit())
        .spawn()?;
    Ok((HttpServerChild(child), address))
}

async fn wait_http_server(server: &mut HttpServerChild, address: std::net::SocketAddr) -> std::io::Result<()> {
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut last_error = String::from("no response yet");
    while Instant::now() < deadline {
        if let Some(status) = server.0.try_wait()? {
            return Err(std::io::Error::other(format!(
                "HTTP server exited before readiness: {status}"
            )));
        }
        match http_request(address, "GET", "/up", &[], &[]).await {
            Ok(response) if response.status == 200 => return Ok(()),
            Ok(response) => last_error = format!("/up returned {}", response.status),
            Err(error) => last_error = error.to_string(),
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    Err(std::io::Error::other(format!(
        "HTTP server readiness timed out: {last_error}"
    )))
}

async fn auth_via_http(
    address: std::net::SocketAddr,
    email: &str,
    password: &str,
) -> std::io::Result<(std::collections::BTreeMap<String, String>, String)> {
    let mut cookies = std::collections::BTreeMap::new();
    let page = "/login";
    let path = "/login";
    let page_response = http_request(address, "GET", page, &[("Accept", "text/html".into())], &[]).await?;
    if page_response.status != 200 {
        return Err(std::io::Error::other(format!(
            "GET {page} returned {}",
            page_response.status
        )));
    }
    let token = csrf_token(&page_response.body)?;
    update_cookies(&page_response, &mut cookies);
    let form = format!("email={}&password={}", email.replace('@', "%40"), password);
    let body_headers = [
        ("Accept", "text/html".to_owned()),
        ("Content-Type", "application/x-www-form-urlencoded".to_owned()),
        ("X-CSRF-TOKEN", token),
        ("Cookie", cookie_header(&cookies)),
    ];
    let response = http_request(address, "POST", path, &body_headers, form.as_bytes()).await?;
    if !matches!(response.status, 302 | 303) {
        return Err(std::io::Error::other(format!(
            "POST {path} returned {}: {}",
            response.status,
            String::from_utf8_lossy(&response.body)
        )));
    }
    update_cookies(&response, &mut cookies);
    let files = http_request(
        address,
        "GET",
        "/files",
        &[("Cookie", cookie_header(&cookies)), ("Accept", "text/html".into())],
        &[],
    )
    .await?;
    if files.status != 200 {
        return Err(std::io::Error::other(format!("GET /files returned {}", files.status)));
    }
    let token = csrf_token(&files.body)?;
    update_cookies(&files, &mut cookies);
    Ok((cookies, token))
}

#[test]
#[ignore = "requires disposable PostgreSQL cluster; use scripts/qa-crash-local.sh"]
fn local_http_patch_server_crash_recovers_upload_offset() {
    let root = crash_cluster_root();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let app = crash_app(&root);
        app.scope(async || verify_crash_cluster(&root).await).await.unwrap();
        app.command("migrate --force").await.assert_successful();

        let spool_dir = tempfile::tempdir().expect("private HTTP crash spool");
        let spool = spool_dir.path().join("spool");
        std::fs::create_dir(&spool).unwrap();
        #[cfg(unix)]
        std::fs::set_permissions(
            &spool,
            std::os::unix::fs::PermissionsExt::from_mode(0o700),
        )
        .unwrap();
        let email = app
            .scope(async || -> laravel::Result<String> {
                Ok(User::factory().create().await?.email)
            })
            .await
            .unwrap();
        let password = "password";
        let (mut server, address) = start_http_server(&root, &spool).unwrap();
        wait_http_server(&mut server, address).await.unwrap();
        let root_page = http_request(address, "GET", "/", &[("Accept", "text/html".into())], &[])
            .await
            .unwrap();
        assert_eq!(root_page.status, 200, "root page response");
        let (cookies, csrf) = auth_via_http(address, &email, password).await.unwrap();
        let cookie = cookie_header(&cookies);
        let create = http_request(
            address,
            "POST",
            "/tus",
            &[
                ("Tus-Resumable", "1.0.0".into()),
                ("Upload-Length", "1048576".into()),
                ("Upload-Metadata", "filename Y3Jhc2gudHh0".into()),
                ("X-CSRF-TOKEN", csrf.clone()),
                ("Cookie", cookie.clone()),
            ],
            &[],
        )
        .await
        .unwrap();
        assert_eq!(create.status, 201, "TUS creation: {}", String::from_utf8_lossy(&create.body));
        let location = create.header("location").expect("TUS Location").to_owned();
        let public_id = location.rsplit('/').next().unwrap().to_owned();

        let full_body = vec![0x5a; 1024 * 1024];
        let mut stream = tokio::net::TcpStream::connect(address).await.unwrap();
        use tokio::io::AsyncWriteExt;
        let headers = format!(
            "PATCH {location} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\nContent-Length: {}\r\nTus-Resumable: 1.0.0\r\nUpload-Offset: 0\r\nContent-Type: application/offset+octet-stream\r\nX-CSRF-TOKEN: {csrf}\r\nCookie: {cookie}\r\n\r\n",
            full_body.len()
        );
        stream.write_all(headers.as_bytes()).await.unwrap();
        stream.write_all(&full_body[..16 * 1024]).await.unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;
        let status = server.stop().unwrap();
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(status.signal(), Some(9), "server must be killed by SIGKILL");
        drop(stream);

        // The interrupted request has not committed an offset. A fresh server
        // and authenticated session can resume from the durable HEAD offset.
        let (mut server, address) = start_http_server(&root, &spool).unwrap();
        wait_http_server(&mut server, address).await.unwrap();
        let (cookies, csrf) = auth_via_http(address, &email, password).await.unwrap();
        let cookie = cookie_header(&cookies);
        let head = http_request(
            address,
            "HEAD",
            &location,
            &[("Tus-Resumable", "1.0.0".into()), ("Cookie", cookie.clone())],
            &[],
        )
        .await
        .unwrap();
        assert_eq!(head.status, 200);
        assert_eq!(head.header("upload-offset"), Some("0"));

        let patched = http_request(
            address,
            "PATCH",
            &location,
            &[
                ("Tus-Resumable", "1.0.0".into()),
                ("Upload-Offset", "0".into()),
                ("Content-Type", "application/offset+octet-stream".into()),
                ("X-CSRF-TOKEN", csrf),
                ("Cookie", cookie),
            ],
            &full_body,
        )
        .await
        .unwrap();
        assert_eq!(patched.status, 204, "complete PATCH: {}", String::from_utf8_lossy(&patched.body));
        assert_eq!(patched.header("upload-offset"), Some("1048576"));

        app.scope(async || -> laravel::Result<()> {
            let owner = db::query!("SELECT id FROM users WHERE email={email}")
                .scalar::<i64>()
                .await?
                .expect("registered harness user");
            let info = durable::tus_info(owner, &public_id).await?;
            assert_eq!(info.offset.get(), full_body.len() as u64);
            let id = info.id.get();
            let key = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id}")
                .scalar::<String>()
                .await?
                .expect("private spool key");
            assert_eq!(
                std::fs::metadata(spool.join(format!("{key}.data")))?.len(),
                full_body.len() as u64
            );
            Ok(())
        })
        .await
        .unwrap();
        println!("HTTP_PATCH_CRASH_RESULT server_signal=9 restart=true recovered_offset=0 completed_offset=1048576");
    });
}

#[test]
#[ignore = "requires disposable PostgreSQL cluster; use scripts/qa-crash-local.sh --disconnect"]
fn local_http_tus_client_disconnect_preserves_committed_prefix() {
    use sha2::{Digest, Sha256};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let root = crash_cluster_root();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let app = crash_app(&root);
        app.scope(async || verify_crash_cluster(&root).await).await.unwrap();
        app.command("migrate --force").await.assert_successful();
        app.scope(async || -> laravel::Result<()> {
            let user = User::factory().create().await?;
            let owner = i64::try_from(user.id)?;
            let dir = tempfile::tempdir()?;
            std::fs::set_permissions(dir.path(), std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
            let (mut server, address) = start_http_server(&root, dir.path())?;
            wait_http_server(&mut server, address).await?;
            let (cookies, csrf) = auth_via_http(address, &user.email, "password").await?;
            let cookie = cookie_header(&cookies);
            const PART: usize = 524_288;
            let bytes = payload(0, 2 * PART + 17);
            let created = http_request(address, "POST", "/tus", &[
                ("Tus-Resumable", "1.0.0".into()), ("Upload-Length", bytes.len().to_string()),
                ("X-CSRF-TOKEN", csrf.clone()), ("Cookie", cookie.clone()),
            ], &[]).await?;
            assert_eq!(created.status, 201);
            let location = created.header("location").unwrap().to_owned();
            let public_id = location.rsplit('/').next().unwrap();
            let id = durable::tus_info(owner, public_id).await?.id.get();
            let patch = |offset: usize, data: &[u8]| {
                let headers = vec![
                    ("Tus-Resumable", "1.0.0".into()), ("Upload-Offset", offset.to_string()),
                    ("Content-Type", "application/offset+octet-stream".into()),
                    ("X-CSRF-TOKEN", csrf.clone()), ("Cookie", cookie.clone()),
                ];
                let location = location.clone();
                let data = data.to_vec();
                async move { http_request(address, "PATCH", &location, &headers, &data).await }
            };
            let first = patch(0, &bytes[..PART]).await?;
            assert_eq!(first.status, 204);
            assert_eq!(first.header("upload-offset"), Some("524288"));
            let row = db::query!("SELECT spool_key::text AS spool_key, ingress_fence FROM upload_transfers WHERE id={id}").select_one().await?.unwrap();
            let key = row.try_get::<String>("spool_key")?;
            let fence = row.try_get::<i64>("ingress_fence")?;
            let data_path = dir.path().join(format!("{key}.data"));

            // A real incomplete HTTP message, not a shorter valid PATCH.
            // Test both HTTP/1.1 framing modes without restarting the server.
            for framing in [format!("Content-Length: {}\r\n", bytes.len() - PART), "Transfer-Encoding: chunked\r\n".into()] {
                let mut stream = tokio::net::TcpStream::connect(address).await?;
                let headers = format!("PATCH {location} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n{framing}Tus-Resumable: 1.0.0\r\nUpload-Offset: {PART}\r\nContent-Type: application/offset+octet-stream\r\nX-CSRF-TOKEN: {csrf}\r\nCookie: {cookie}\r\n\r\n");
                stream.write_all(headers.as_bytes()).await?;
                if framing.starts_with("Transfer-Encoding") {
                    stream.write_all(b"4000\r\n").await?;
                }
                stream.write_all(&bytes[PART..PART + 8192]).await?;
                stream.shutdown().await?;
                let mut response = Vec::new();
                // Wait for the server to observe EOF, rather than racing a HEAD
                // against an unfinished request.
                let _ = tokio::time::timeout(Duration::from_secs(5), stream.read_to_end(&mut response))
                    .await.expect("server must close incomplete request");
                assert!(!response.starts_with(b"HTTP/1.1 204"), "truncated PATCH must not succeed");
                assert!(server.0.try_wait()?.is_none(), "server must remain alive");
                let head = http_request(address, "HEAD", &location, &[
                    ("Tus-Resumable", "1.0.0".into()), ("Cookie", cookie.clone()),
                ], &[]).await?;
                assert_eq!(head.status, 200);
                assert_eq!(head.header("upload-offset"), Some("524288"));
                assert_eq!(durable::tus_info(owner, public_id).await?.offset.get(), PART as u64);
                assert_eq!(std::fs::read(&data_path)?, bytes[..PART]);
                assert_eq!(db::query!("SELECT ingress_fence FROM upload_transfers WHERE id={id}").scalar::<i64>().await?, Some(fence));
                let rows = db::query!("SELECT digest FROM upload_source_part_digests WHERE transfer_id={id} ORDER BY part_index").select().await?;
                assert_eq!(rows.len(), 1);
                assert_eq!(rows[0].try_get::<Vec<u8>>("digest")?, Sha256::digest(&bytes[..PART]).as_slice());
            }
            let done = patch(PART, &bytes[PART..]).await?;
            assert_eq!(done.status, 204);
            assert_eq!(done.header("upload-offset"), Some(bytes.len().to_string().as_str()));
            assert_eq!(std::fs::read(&data_path)?, bytes);
            let rows = db::query!("SELECT digest FROM upload_source_part_digests WHERE transfer_id={id} ORDER BY part_index").select().await?;
            assert_eq!(rows.len(), 3);
            for (row, part) in rows.iter().zip(bytes.chunks(PART)) {
                assert_eq!(row.try_get::<Vec<u8>>("digest")?, Sha256::digest(part).as_slice());
            }
            assert_eq!(durable::tus_info(owner, public_id).await?.offset.get(), bytes.len() as u64);
            println!("HTTP_DISCONNECT_RESULT framing=content-length,chunked unchanged_offset=524288 unchanged_fence=true unchanged_digest=true exact_resume=true");
            Ok(())
        }).await.unwrap();
    });
}

#[test]
#[ignore = "requires disposable PostgreSQL cluster; use scripts/qa-crash-local.sh --application-restart"]
fn local_http_application_restart_preserves_ingress_and_provider_ack() {
    use sha2::{Digest, Sha256};
    use std::os::unix::process::ExitStatusExt;
    use tokio::io::AsyncWriteExt;
    let root = crash_cluster_root();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let app = crash_app(&root);
        app.scope(async || verify_crash_cluster(&root).await).await.unwrap();
        app.command("migrate --force").await.assert_successful();
        app.scope(async || -> laravel::Result<()> {
            let user = User::factory().create().await?;
            let owner = i64::try_from(user.id)?;
            let session = registry::create(owner, ConnectionKind::Personal).await?;
            #[cfg(feature="grammers-client")]
            let local_proxy_listener=tokio::net::TcpListener::bind("127.0.0.1:0").await?;
            #[cfg(feature="grammers-client")]
            let original_snapshot={
                use app::domains::{telegram::{session::PostgresSession}, networking::{proxy::ProxyRoute, proxy_registry}};
                use grammers_client::session::Session;
                let initial=PostgresSession::open(owner,session).await?;
                initial.set_home_dc_id(2).await?;
                initial.close().await?;
                db::query!("UPDATE telegram_sessions SET state='authorized',telegram_account_id=123456789,verified_home_dc=2 WHERE id={session}").update().await?;
                let proxy=proxy_registry::create(owner,"restart fixture",&ProxyRoute::parse(&format!("socks5://{}",local_proxy_listener.local_addr()?))?).await?;
                proxy_registry::assign(owner,session,Some(proxy)).await?;
                db::query!("SELECT encrypted_snapshot FROM telegram_sessions WHERE id={session}").scalar::<String>().await?.unwrap()
            };
            #[cfg(not(feature="grammers-client"))]
            db::query!("UPDATE telegram_sessions SET state='authorized',telegram_account_id=123456789,verified_home_dc=2,encrypted_snapshot='simulated-test-only' WHERE id={session}").update().await?;
            let path=root.join("guarded-spool");
            std::fs::create_dir(&path)?;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700))?;
            let limit = ByteCount::new(64 * 1024 * 1024)?;
            let spool = Spool::open(&path, limit, limit, ByteCount::ZERO)?;
            let total = 2 * PART + 17;
            let source = payload(0, total);
            let (mut server, address) = start_http_server(&root, &path)?;
            wait_http_server(&mut server, address).await?;
            let (cookies, csrf) = auth_via_http(address, &user.email, "password").await?;
            let cookie = cookie_header(&cookies);
            let created = http_request(address, "POST", "/tus", &[
                ("Tus-Resumable", "1.0.0".into()), ("Upload-Length", total.to_string()),
                ("Roxifile-Telegram-Session", session.to_string()),
                ("X-CSRF-TOKEN", csrf.clone()), ("Cookie", cookie.clone()),
            ], &[]).await?;
            assert_eq!(created.status, 201);
            let location = created.header("location").unwrap().to_owned();
            let public_id = location.rsplit('/').next().unwrap();
            let id = durable::tus_info(owner, public_id).await?.id;
            let key = id.get();
            let b = provider::read(owner, id).await?.unwrap();
            let first = http_request(address, "PATCH", &location, &[
                ("Tus-Resumable", "1.0.0".into()), ("Upload-Offset", "0".into()),
                ("Content-Type", "application/offset+octet-stream".into()),
                ("X-CSRF-TOKEN", csrf.clone()), ("Cookie", cookie.clone()),
            ], &source[..PART]).await?;
            assert_eq!(first.status, 204);
            assert_eq!(first.header("upload-offset"), Some(PART.to_string().as_str()));
            let sim = Simulator::start(b, Duration::ZERO, Fault::None).await?;
            #[cfg(feature="grammers-client")]
            let first_worker_pid=run_restart_fixture("restart_discovery_worker_child",sim.address(),true).await?;
            #[cfg(not(feature="grammers-client"))]
            {
                let report = pipeline::tick(&spool, &sim, owner, id, "before-http-restart", nz(1)).await?;
                assert_eq!(report.progress.confirmed.get(), PART as u64);
            }
            #[cfg(feature="grammers-client")]
            let first_maintenance_pid={
                assert!(!registry::info(owner,session).await?.owned);
                run_restart_fixture("restart_maintenance_child",sim.address(),true).await?
            };
            assert_eq!(durable::read_progress(owner,id).await?.confirmed.get(),PART as u64);
            assert_eq!(sim.sends(), 1);
            let before = durable::read_progress(owner, id).await?;
            let provider_id = db::query!("SELECT provider_upload_id FROM upload_transfers WHERE id={key}").scalar::<String>().await?.unwrap();
            let spool_key = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={key}").scalar::<String>().await?.unwrap();
            let data_path = path.join(format!("{spool_key}.data"));
            assert_eq!(std::fs::read(&data_path)?, source[..PART]);

            // Interrupt an incomplete next HTTP message after a nonzero durable ACK.
            let mut stream = tokio::net::TcpStream::connect(address).await?;
            let headers = format!("PATCH {location} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\nContent-Length: {}\r\nTus-Resumable: 1.0.0\r\nUpload-Offset: {PART}\r\nContent-Type: application/offset+octet-stream\r\nX-CSRF-TOKEN: {csrf}\r\nCookie: {cookie}\r\n\r\n",total-PART);
            stream.write_all(headers.as_bytes()).await?;
            stream.write_all(&source[PART..PART+8192]).await?;
            tokio::time::sleep(Duration::from_millis(100)).await;
            let old_pid = server.0.id();
            assert_eq!(server.stop()?.signal(), Some(9));
            drop(stream);
            drop(spool);
            #[cfg(feature="grammers-client")]
            {
                // Model a separate interrupted lease using an expired test
                // deadline. The actual first worker exited cleanly.
                let _abandoned=durable::acquire(owner,id,"restart-maintenance-fixture",60).await?;
                expire_worker(b).await?;
                let second_maintenance_pid=run_restart_fixture("restart_maintenance_child",sim.address(),false).await?;
                assert_ne!(first_maintenance_pid,second_maintenance_pid);
                assert_eq!(db::query!("SELECT lease_owner IS NULL FROM upload_transfers WHERE id={key}").scalar::<bool>().await?,Some(true));
                assert_eq!(durable::read_progress(owner,id).await?,before);
                assert_eq!(db::query!("SELECT encrypted_snapshot FROM telegram_sessions WHERE id={session}").scalar::<String>().await?,Some(original_snapshot));
            }

            let (mut server, address) = start_http_server(&root, &path)?;
            assert_ne!(server.0.id(), old_pid);
            wait_http_server(&mut server, address).await?;
            let (cookies, csrf) = auth_via_http(address, &user.email, "password").await?;
            let cookie = cookie_header(&cookies);
            let head = http_request(address, "HEAD", &location, &[
                ("Tus-Resumable", "1.0.0".into()), ("Cookie", cookie.clone()),
            ], &[]).await?;
            assert_eq!(head.status, 200);
            assert_eq!(head.header("upload-offset"), Some(PART.to_string().as_str()));
            assert_eq!(durable::read_progress(owner, id).await?, before);
            assert_eq!(std::fs::read(&data_path)?, source[..PART]);
            let status = http_request(address, "GET", "/transfers/status", &[("Cookie", cookie.clone()), ("Accept", "application/json".into())], &[]).await?;
            assert_eq!(status.status, 200);
            let snapshot: serde_json::Value = serde_json::from_slice(&status.body)?;
            assert_eq!(snapshot["uploads"][0]["id"], public_id);
            assert_eq!(snapshot["uploads"][0]["ingress_bytes"], PART.to_string());
            assert_eq!(snapshot["uploads"][0]["confirmed_bytes"], PART.to_string());
            let patch = |offset: usize, body: Vec<u8>| {
                let headers = vec![
                    ("Tus-Resumable", "1.0.0".into()), ("Upload-Offset", offset.to_string()),
                    ("Content-Type", "application/offset+octet-stream".into()),
                    ("X-CSRF-TOKEN", csrf.clone()), ("Cookie", cookie.clone()),
                ];
                let location = location.clone();
                async move { http_request(address, "PATCH", &location, &headers, &body).await }
            };
            assert_eq!(patch(0, source[..PART].to_vec()).await?.status, 409);
            let done = patch(PART, source[PART..].to_vec()).await?;
            assert_eq!(done.status, 204);
            assert_eq!(done.header("upload-offset"), Some(total.to_string().as_str()));
            assert_eq!(std::fs::read(&data_path)?, source);
            assert_eq!(provider::read(owner, id).await?, Some(b));
            #[cfg(feature="grammers-client")]
            {
                let second_worker_pid=run_restart_fixture("restart_discovery_worker_child",sim.address(),false).await?;
                assert_ne!(first_worker_pid,second_worker_pid);
                assert!(!registry::info(owner,session).await?.owned);
            }
            #[cfg(not(feature="grammers-client"))]
            {
                let spool = Spool::open(&path, limit, limit, ByteCount::ZERO)?;
                assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
                publication::publish_and_verify(&spool, &sim, b).await?;
            }
            assert_eq!(sim.sends(), 3, "the prior acknowledged part must not be sent again");
            let after = durable::read_progress(owner, id).await?;
            assert_eq!(after.generation, before.generation);
            assert_eq!(after.confirmed.get(), total as u64);
            assert_eq!(db::query!("SELECT provider_upload_id FROM upload_transfers WHERE id={key}").scalar::<String>().await?, Some(provider_id));

            let row = db::query!("SELECT state,verified_digest FROM upload_transfers WHERE id={key}").select_one().await?.unwrap();
            assert_eq!(row.try_get::<String>("state")?, "completed");
            assert_eq!(row.try_get::<Vec<u8>>("verified_digest")?, Sha256::digest(&source).as_slice());
            assert_eq!(sim.publishes(), 1);
            assert_numbering(b,&sim,total,1,&[]).await?;
            let final_status=http_request(address,"GET","/transfers/status",&[("Cookie",cookie.clone()),("Accept","application/json".into())],&[]).await?;
            assert_eq!(final_status.status,200);
            let final_snapshot:serde_json::Value=serde_json::from_slice(&final_status.body)?;
            assert_eq!(final_snapshot["uploads"][0]["id"],public_id);
            assert_eq!(final_snapshot["uploads"][0]["state"],"completed");
            assert_eq!(final_snapshot["uploads"][0]["verified"],true);
            assert_eq!(final_snapshot["uploads"][0]["confirmed_bytes"],total.to_string());
            assert_eq!(db::query!("SELECT count(*) FROM files WHERE object_id={key}").scalar::<i64>().await?,Some(1));
            #[cfg(feature="grammers-client")]
            println!("FULL_RESTART_RESULT fresh_guarded_workers=true fresh_maintenance=true expired_fixture_lease_recovered=true rediscovered_without_transfer_id=true transfer_manager_verified=true");
            assert_eq!(db::query!("SELECT count(*) FROM storage_objects WHERE id={key}").scalar::<i64>().await?, Some(1));
            server.stop()?;
            println!("APPLICATION_RESTART_RESULT server_signal=9 recovered_offset={PART} durable_ack_before={PART} total_sends=3 publications=1 sha256_verified=true");
            Ok(())
        }).await.unwrap();
    });
}

#[test]
#[ignore = "requires disposable PostgreSQL cluster; use scripts/qa-crash-local.sh --database-outage"]
fn local_http_database_outage_recovers_without_server_restart() {
    use sha2::{Digest, Sha256};
    let root = crash_cluster_root();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let app = crash_app(&root);
        app.scope(async || verify_crash_cluster(&root).await).await.unwrap();
        app.command("migrate --force").await.assert_successful();
        app.scope(async || -> laravel::Result<()> {
            let user = User::factory().create().await?;
            let owner = i64::try_from(user.id)?;
            let session = registry::create(owner, ConnectionKind::Personal).await?;
            db::query!("UPDATE telegram_sessions SET state='authorized',telegram_account_id=123456789,verified_home_dc=2,encrypted_snapshot='simulated-test-only' WHERE id={session}").update().await?;
            let dir = tempfile::tempdir()?;
            std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700))?;
            let limit = ByteCount::new(64 * 1024 * 1024)?;
            let spool = Spool::open(dir.path(), limit, limit, ByteCount::ZERO)?;
            let total = 2 * PART + 17;
            let source = payload(0, total);
            let (mut server, address) = start_http_server(&root, dir.path())?;
            wait_http_server(&mut server, address).await?;
            let (cookies, csrf) = auth_via_http(address, &user.email, "password").await?;
            let cookie = cookie_header(&cookies);
            let created = http_request(address, "POST", "/tus", &[
                ("Tus-Resumable", "1.0.0".into()), ("Upload-Length", total.to_string()),
                ("Roxifile-Telegram-Session", session.to_string()),
                ("X-CSRF-TOKEN", csrf.clone()), ("Cookie", cookie.clone()),
            ], &[]).await?;
            assert_eq!(created.status, 201);
            let location = created.header("location").unwrap().to_owned();
            let public_id = location.rsplit('/').next().unwrap();
            let id = durable::tus_info(owner, public_id).await?.id;
            let key = id.get();
            let b = provider::read(owner, id).await?.unwrap();
            let first = http_request(address, "PATCH", &location, &[
                ("Tus-Resumable", "1.0.0".into()), ("Upload-Offset", "0".into()),
                ("Content-Type", "application/offset+octet-stream".into()),
                ("X-CSRF-TOKEN", csrf.clone()), ("Cookie", cookie.clone()),
            ], &source[..PART]).await?;
            assert_eq!(first.status, 204);
            assert_eq!(first.header("upload-offset"), Some(PART.to_string().as_str()));
            let sim = Simulator::start(b, Duration::ZERO, Fault::None).await?;
            let report = pipeline::tick(&spool, &sim, owner, id, "before-db-outage", nz(1)).await?;
            assert_eq!(report.progress.confirmed.get(), PART as u64);
            assert_eq!(sim.sends(), 1);
            let before = durable::read_progress(owner, id).await?;
            let provider_id = db::query!("SELECT provider_upload_id FROM upload_transfers WHERE id={key}").scalar::<String>().await?.unwrap();
            let spool_key = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={key}").scalar::<String>().await?.unwrap();
            let data_path = dir.path().join(format!("{spool_key}.data"));
            assert_eq!(std::fs::read(&data_path)?, source[..PART]);

            let pid = server.0.id();
            let started = db::query!("SELECT pg_postmaster_start_time()::text").scalar::<String>().await?.unwrap();
            let digest_before = db::query!("SELECT digest FROM upload_source_part_digests WHERE transfer_id={key} AND part_index=0").scalar::<Vec<u8>>().await?.unwrap();
            // The cluster is explicitly verified above; never stop a shared database.
            let stop = tokio::process::Command::new("pg_ctl").arg("-D").arg(root.join("db")).args(["-m","immediate","-w","stop"]).output().await?;
            assert!(stop.status.success(), "private cluster stop failed: {}", String::from_utf8_lossy(&stop.stderr));
            let head_headers = [("Tus-Resumable","1.0.0".into()),("Cookie",cookie.clone()),("Accept","application/json".into())];
            let patch_headers = [
                ("Tus-Resumable","1.0.0".into()),("Upload-Offset",PART.to_string()),
                ("Content-Type","application/offset+octet-stream".into()),("X-CSRF-TOKEN",csrf.clone()),
                ("Cookie",cookie.clone()),("Accept","application/json".into()),
            ];
            let (head_down, patch_down) = tokio::join!(
                tokio::time::timeout(Duration::from_secs(40), http_request(address,"HEAD",&location,&head_headers,&[])),
                tokio::time::timeout(Duration::from_secs(40), http_request(address,"PATCH",&location,&patch_headers,&source[PART..])),
            );
            let head_down = head_down??;
            let patch_down = patch_down??;
            println!("DATABASE_OUTAGE_HTTP head={} patch={}",head_down.status,patch_down.status);
            assert!([500,502,503,504].contains(&head_down.status));
            assert!([500,502,503,504].contains(&patch_down.status));
            assert!(head_down.header("upload-offset").is_none());
            assert!(patch_down.header("upload-offset").is_none());
            assert_eq!(std::fs::read(&data_path)?,source[..PART]);
            assert_eq!(sim.sends(),1);
            assert!(server.0.try_wait()?.is_none());
            let start = tokio::process::Command::new("pg_ctl").arg("-D").arg(root.join("db")).arg("-l").arg(root.join("pg.log")).arg("-o").arg(format!("-h '' -k {} -p 5432",root.join("socket").display())).args(["-w","start"]).output().await?;
            assert!(start.status.success(),"private cluster start failed: {}\n{}",String::from_utf8_lossy(&start.stderr),std::fs::read_to_string(root.join("pg.log")).unwrap_or_default());
            let deadline = Instant::now()+Duration::from_secs(20);
            loop {
                match tokio::time::timeout(Duration::from_secs(3),durable::read_progress(owner,id)).await {
                    Ok(Ok(value)) => {assert_eq!(value,before); break;}
                    _ if Instant::now()<deadline => tokio::time::sleep(Duration::from_millis(100)).await,
                    _ => return Err(std::io::Error::other("database recovery deadline exceeded").into()),
                }
            }
            assert_ne!(db::query!("SELECT pg_postmaster_start_time()::text").scalar::<String>().await?.unwrap(),started);
            assert_eq!(db::query!("SELECT digest FROM upload_source_part_digests WHERE transfer_id={key} AND part_index=0").scalar::<Vec<u8>>().await?,Some(digest_before));
            assert_eq!(server.0.id(),pid);
            assert!(server.0.try_wait()?.is_none());
            let head = http_request(address, "HEAD", &location, &[
                ("Tus-Resumable", "1.0.0".into()), ("Cookie", cookie.clone()),
            ], &[]).await?;
            assert_eq!(head.status, 200);
            assert_eq!(head.header("upload-offset"), Some(PART.to_string().as_str()));
            assert_eq!(durable::read_progress(owner, id).await?, before);
            assert_eq!(std::fs::read(&data_path)?, source[..PART]);
            let status = http_request(address, "GET", "/transfers/status", &[("Cookie", cookie.clone()), ("Accept", "application/json".into())], &[]).await?;
            assert_eq!(status.status, 200);
            let snapshot: serde_json::Value = serde_json::from_slice(&status.body)?;
            assert_eq!(snapshot["uploads"][0]["id"], public_id);
            assert_eq!(snapshot["uploads"][0]["ingress_bytes"], PART.to_string());
            assert_eq!(snapshot["uploads"][0]["confirmed_bytes"], PART.to_string());
            let patch = |offset: usize, body: Vec<u8>| {
                let headers = vec![
                    ("Tus-Resumable", "1.0.0".into()), ("Upload-Offset", offset.to_string()),
                    ("Content-Type", "application/offset+octet-stream".into()),
                    ("X-CSRF-TOKEN", csrf.clone()), ("Cookie", cookie.clone()),
                ];
                let location = location.clone();
                async move { http_request(address, "PATCH", &location, &headers, &body).await }
            };
            assert_eq!(patch(0, source[..PART].to_vec()).await?.status, 409);
            let done = patch(PART, source[PART..].to_vec()).await?;
            assert_eq!(done.status, 204);
            assert_eq!(done.header("upload-offset"), Some(total.to_string().as_str()));
            assert_eq!(std::fs::read(&data_path)?, source);
            assert_eq!(provider::read(owner, id).await?, Some(b));
            assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
            assert_eq!(sim.sends(), 3, "the prior acknowledged part must not be sent again");
            let after = durable::read_progress(owner, id).await?;
            assert_eq!(after.generation, before.generation);
            assert_eq!(after.confirmed.get(), total as u64);
            assert_eq!(db::query!("SELECT provider_upload_id FROM upload_transfers WHERE id={key}").scalar::<String>().await?, Some(provider_id));
            publication::publish_and_verify(&spool, &sim, b).await?;
            let row = db::query!("SELECT state,verified_digest FROM upload_transfers WHERE id={key}").select_one().await?.unwrap();
            assert_eq!(row.try_get::<String>("state")?, "completed");
            assert_eq!(row.try_get::<Vec<u8>>("verified_digest")?, Sha256::digest(&source).as_slice());
            assert_eq!(sim.publishes(), 1);
            assert_eq!(db::query!("SELECT count(*) FROM storage_objects WHERE id={key}").scalar::<i64>().await?, Some(1));
            server.stop()?;
            println!("DATABASE_OUTAGE_RESULT same_http_pid=true recovered_offset={PART} durable_ack_before={PART} total_sends=3 publications=1 sha256_verified=true");
            Ok(())
        }).await.unwrap();
    });
}

#[test]
#[ignore = "requires disposable PostgreSQL cluster; use scripts/qa-crash-local.sh --cancelled-upload"]
fn local_http_cancel_active_upload_fences_both_sides_and_releases_capacity() {
    use sha2::{Digest, Sha256};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let root = crash_cluster_root();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let app = crash_app(&root);
        app.scope(async || verify_crash_cluster(&root).await).await.unwrap();
        app.command("migrate --force").await.assert_successful();
        app.scope(async || -> laravel::Result<()> {
            let user = User::factory().create().await?;
            let owner = i64::try_from(user.id)?;
            let session = registry::create(owner, ConnectionKind::Personal).await?;
            db::query!("UPDATE telegram_sessions SET state='authorized',telegram_account_id=123456789,verified_home_dc=2,encrypted_snapshot='simulated-test-only' WHERE id={session}").update().await?;
            let dir = tempfile::tempdir()?;
            std::fs::set_permissions(dir.path(),std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
            let limit = ByteCount::new(64*1024*1024)?;
            let spool = Spool::open(dir.path(),limit,limit,ByteCount::ZERO)?;
            let total = 3*PART;
            let source = payload(0,total);
            let (mut server,address)=start_http_server(&root,dir.path())?;
            wait_http_server(&mut server,address).await?;
            let (cookies,csrf)=auth_via_http(address,&user.email,"password").await?;
            let cookie=cookie_header(&cookies);
            let created=http_request(address,"POST","/tus",&[
                ("Tus-Resumable","1.0.0".into()),("Upload-Length",total.to_string()),
                ("Roxifile-Telegram-Session",session.to_string()),
                ("X-CSRF-TOKEN",csrf.clone()),("Cookie",cookie.clone()),
            ],&[]).await?;
            assert_eq!(created.status,201);
            let location=created.header("location").unwrap().to_owned();
            let public_id=location.rsplit('/').next().unwrap();
            let id=durable::tus_info(owner,public_id).await?.id;
            let key=id.get();
            let b=provider::read(owner,id).await?.unwrap();
            let patch=|offset:usize,body:Vec<u8>| {
                let headers=vec![
                    ("Tus-Resumable","1.0.0".into()),("Upload-Offset",offset.to_string()),
                    ("Content-Type","application/offset+octet-stream".into()),
                    ("X-CSRF-TOKEN",csrf.clone()),("Cookie",cookie.clone()),
                ];
                let location=location.clone();
                async move {http_request(address,"PATCH",&location,&headers,&body).await}
            };
            let first=patch(0,source[..PART].to_vec()).await?;
            assert_eq!(first.status,204);
            assert_eq!(first.header("upload-offset"),Some(PART.to_string().as_str()));
            let spool_key=db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={key}").scalar::<String>().await?.unwrap();
            let path=dir.path().join(format!("{spool_key}.data"));
            let ingress=durable::acquire_ingress(owner,id,60).await?;
            let sim=Simulator::start(b,Duration::ZERO,Fault::None).await?;
            let gate=sim.hold_next_save();
            let cancel_headers=[("Tus-Resumable","1.0.0".into()),("X-CSRF-TOKEN",csrf.clone()),("Cookie",cookie.clone())];
            let head_headers=[("Tus-Resumable","1.0.0".into()),("Cookie",cookie.clone())];
            let (report,cancelled)=tokio::join!(
                pipeline::tick(&spool,&sim,owner,id,"cancel-http-in-flight",nz(1)),
                async {
                    let result=tokio::time::timeout(Duration::from_secs(8),async {
                        gate.arrived.notified().await;
                        // Keep a second real HTTP PATCH in flight with an incomplete body.
                        let mut stream=tokio::net::TcpStream::connect(address).await?;
                        let headers=format!("PATCH {location} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\nContent-Length: {PART}\r\nTus-Resumable: 1.0.0\r\nUpload-Offset: {PART}\r\nContent-Type: application/offset+octet-stream\r\nX-CSRF-TOKEN: {csrf}\r\nCookie: {cookie}\r\n\r\n");
                        stream.write_all(headers.as_bytes()).await?;
                        stream.write_all(&source[PART..PART+8192]).await?;
                        let before=db::query!("SELECT fence,ingress_fence FROM upload_transfers WHERE id={key}").select_one().await?.unwrap();
                        let deleted=http_request(address,"DELETE",&location,&cancel_headers,&[]).await?;
                        assert_eq!(deleted.status,204);
                        let row=db::query!("SELECT state,fence,ingress_fence,lease_owner IS NULL AS worker_released,ingress_lease_owner IS NULL AS ingress_released FROM upload_transfers WHERE id={key}").select_one().await?.unwrap();
                        assert_eq!(row.try_get::<String>("state")?,"cancellation_requested");
                        assert!(row.try_get::<i64>("fence")?>before.try_get::<i64>("fence")?);
                        assert!(row.try_get::<i64>("ingress_fence")?>before.try_get::<i64>("ingress_fence")?);
                        assert!(row.try_get::<bool>("worker_released")? && row.try_get::<bool>("ingress_released")?);
                        // Finish the already-open HTTP request after cancellation.
                        stream.write_all(&source[PART+8192..2*PART]).await?;
                        let mut response=Vec::new();
                        stream.read_to_end(&mut response).await?;
                        assert!(response.starts_with(b"HTTP/1.1 410"),"{}",String::from_utf8_lossy(&response));
                        assert_eq!(http_request(address,"HEAD",&location,&head_headers,&[]).await?.status,410);
                        assert_eq!(patch(PART,source[PART..2*PART].to_vec()).await?.status,410);
                        assert_eq!(http_request(address,"DELETE",&location,&cancel_headers,&[]).await?.status,204);
                        assert!(spool.append_ingress(&ingress,ByteCount::new(PART as u64)?,source[PART..2*PART].to_vec()).await.is_err());
                        assert!(durable::acquire_ingress(owner,id,60).await.is_err());
                        assert!(provider::next_ready(owner,session,2).await?.is_none());
                        let retirement=spool.retire_spools().await?;
                        assert_eq!((retirement.settled,retirement.cleaned),(0,0));
                        assert_eq!(std::fs::read(&path)?,source[..PART]);
                        assert!(spool.reserve(owner,FileSize::new(limit.get())?,nz(PART as u32),nz(4000),nz(1)).await.is_err());
                        Ok::<_,laravel::Error>(())
                    }).await;
                    gate.release.notify_one();
                    result?
                }
            );
            cancelled?;
            let report=report?;
            assert_eq!(report.outcome,TickOutcome::CancellationObserved);
            assert_eq!(report.progress.ingress.get(),PART as u64);
            assert_eq!(report.progress.confirmed.get(),PART as u64);
            assert_eq!(sim.sends(),1);
            assert_eq!(sim.publishes(),0);
            assert!(publication::publish_and_verify(&spool,&sim,b).await.is_err());
            assert_eq!(db::query!("SELECT count(*) FROM upload_source_part_digests WHERE transfer_id={key}").scalar::<i64>().await?,Some(1));
            assert_eq!(db::query!("SELECT digest FROM upload_source_part_digests WHERE transfer_id={key} AND part_index=0").scalar::<Vec<u8>>().await?,Some(Sha256::digest(&source[..PART]).to_vec()));
            assert_eq!(db::query!("SELECT count(*) FROM upload_transfer_parts WHERE transfer_id={key} AND acknowledged_at IS NOT NULL").scalar::<i64>().await?,Some(1));
            // Simulate local I/O still holding the stable file lock after remote drain.
            let lock=std::fs::OpenOptions::new().read(true).write(true).open(path.with_extension("lock"))?;
            rustix::fs::flock(&lock,rustix::fs::FlockOperation::NonBlockingLockExclusive)?;
            let deferred=spool.retire_spools().await?;
            assert_eq!((deferred.settled,deferred.cleaned),(0,0));
            assert_eq!(deferred.deferred,1);
            assert!(path.exists());
            assert!(spool.reserve(owner,FileSize::new(limit.get())?,nz(PART as u32),nz(4000),nz(1)).await.is_err());
            drop(lock);
            let retired=spool.retire_spools().await?;
            assert_eq!((retired.settled,retired.cleaned),(1,1));
            assert!(!path.exists());
            let finalization=durable::read_finalization(owner,id).await?;
            assert_eq!(finalization.state,"cancelled");
            assert_eq!(finalization.spool_state,"cleaned");
            assert_eq!(spool.retire_spools().await?.cleaned,0);
            assert!(spool.recover_expired_transfers().await?.is_empty());
            assert_eq!(spool.recover_expired_ingress().await?,0);
            assert!(provider::next_ready(owner,session,2).await?.is_none());
            assert_eq!(http_request(address,"HEAD",&location,&head_headers,&[]).await?.status,410);
            assert_eq!(patch(PART,source[PART..2*PART].to_vec()).await?.status,410);
            assert_eq!(http_request(address,"DELETE",&location,&cancel_headers,&[]).await?.status,204);
            assert_eq!(db::query!("SELECT count(*) FROM storage_objects WHERE id={key}").scalar::<i64>().await?,Some(0));
            let _reservation=spool.reserve(owner,FileSize::new(limit.get())?,nz(PART as u32),nz(4000),nz(1)).await?;
            server.stop()?;
            println!("CANCELLED_UPLOAD_RESULT http_delete=204 in_flight_patch=410 admitted_acks=1 new_sends=0 publications=0 quota_released_after_cleanup=true terminal_resume_rejected=true");
            Ok(())
        }).await.unwrap()
    });
}

#[test]
#[ignore = "requires disposable PostgreSQL cluster; use scripts/qa-crash-local.sh --ack-outage"]
fn local_provider_ack_during_database_outage_never_replays_unknown_part() {
    let root = crash_cluster_root();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let app = crash_app(&root);
        app.scope(async || verify_crash_cluster(&root).await).await.unwrap();
        app.command("migrate --force").await.assert_successful();
        app.scope(async || -> laravel::Result<()> {
            let (dir,spool,b)=fixture(3*PART,1).await?;
            let id=b.transfer.get();
            let sim=Simulator::start(b,Duration::ZERO,Fault::None).await?;
            let before=pipeline::tick(&spool,&sim,b.user_id,b.transfer,"before-ack-outage",nz(1)).await?.progress;
            assert_eq!(before.confirmed.get(),PART as u64);
            let handle=db::query!("SELECT provider_upload_id FROM upload_transfers WHERE id={id}").scalar::<String>().await?;
            let gate=sim.hold_next_save();
            let (result,stopped)=tokio::join!(
                tokio::time::timeout(Duration::from_secs(90),pipeline::tick(&spool,&sim,b.user_id,b.transfer,"ack-during-outage",nz(1))),
                async {
                    let result=async {
                        tokio::time::timeout(Duration::from_secs(8),gate.arrived.notified()).await?;
                        assert_eq!(db::query!("SELECT count(*) FROM upload_transfer_parts WHERE transfer_id={id} AND part_index=1 AND acknowledged_at IS NULL").scalar::<i64>().await?,Some(1));
                        // Stop only the verified disposable cluster BEFORE the
                        // provider returns the ACK for an already admitted part.
                        let output=tokio::process::Command::new("pg_ctl").arg("-D").arg(root.join("db")).args(["-m","immediate","-w","stop"]).output().await?;
                        assert!(output.status.success(),"private cluster stop failed: {}",String::from_utf8_lossy(&output.stderr));
                        Ok::<_,laravel::Error>(())
                    }.await;
                    gate.release.notify_one();
                    result
                }
            );
            stopped?;
            let error=result?.unwrap_err();
            assert!(error.downcast_ref::<durable::DatabaseCheckpoint>().is_some(),"{error:?}");
            assert_eq!(sim.sends(),2);
            assert_eq!(sim.acknowledged_order(),vec![0,1]);
            assert_eq!(sim.publishes(),0);
            let output=tokio::process::Command::new("pg_ctl").arg("-D").arg(root.join("db")).arg("-l").arg(root.join("pg.log")).arg("-o").arg(format!("-h '' -k {} -p 5432",root.join("socket").display())).args(["-w","start"]).output().await?;
            assert!(output.status.success(),"private cluster start failed: {}",String::from_utf8_lossy(&output.stderr));
            let started=Instant::now();
            let restored=loop {
                match tokio::time::timeout(Duration::from_secs(3),durable::read_progress(b.user_id,b.transfer)).await {
                    Ok(Ok(value))=>break value,
                    _ if started.elapsed()<Duration::from_secs(20)=>tokio::time::sleep(Duration::from_millis(100)).await,
                    _=>return Err(std::io::Error::other("database reconnect deadline exceeded").into()),
                }
            };
            assert_eq!(restored,before);
            assert_eq!(db::query!("SELECT provider_upload_id FROM upload_transfers WHERE id={id}").scalar::<String>().await?,handle);
            assert_eq!(db::query!("SELECT count(*) FROM upload_transfer_parts WHERE transfer_id={id} AND acknowledged_at IS NOT NULL AND attempt=1").scalar::<i64>().await?,Some(1));
            assert_eq!(db::query!("SELECT count(*) FROM upload_transfer_parts WHERE transfer_id={id} AND part_index=1 AND acknowledged_at IS NULL AND attempt=1").scalar::<i64>().await?,Some(1));
            expire_worker(b).await?;
            assert_eq!(spool.recover_expired_transfers().await?,vec![(b.transfer,durable::recovery::RecoveryOutcome::PartReview)]);
            assert_eq!(durable::read_finalization(b.user_id,b.transfer).await?.state,"paused");
            assert!(provider::next_ready(b.user_id,b.session_id,b.dc_id).await?.is_none());
            assert!(pipeline::tick(&spool,&sim,b.user_id,b.transfer,"forbidden-replay",nz(1)).await.is_err());
            assert_eq!(sim.sends(),2);
            assert_eq!(sim.publishes(),0);
            assert_eq!(spool.retire_spools().await?.cleaned,0);
            let key=db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id}").scalar::<String>().await?.unwrap();
            assert_eq!(std::fs::read(dir.path().join(format!("{key}.data")))?,payload(0,3*PART));
            println!("ACK_OUTAGE_RESULT remote_acks=2 durable_acks=1 confirmed_bytes=524288 unknown_claim_retained=true replay=0 publication=0");
            Ok(())
        }).await.unwrap()
    });
}

async fn extra_capacity_fixture(spool: &Spool, account: i64) -> laravel::Result<provider::UploadBinding> {
    extra_dc_capacity_fixture(spool, account, 2).await
}

async fn extra_dc_capacity_fixture(spool: &Spool, account: i64, dc: i32) -> laravel::Result<provider::UploadBinding> {
    let owner = i64::try_from(User::factory().create().await?.id)?;
    let session = registry::create(owner, ConnectionKind::Personal).await?;
    db::query!("UPDATE telegram_sessions SET state='authorized',telegram_account_id={account},verified_home_dc={dc},encrypted_snapshot='simulated-test-only' WHERE id={session}").update().await?;
    let (public, _) = spool
        .reserve_tus(
            owner,
            FileSize::new((3 * PART) as u64)?,
            nz(PART as u32),
            nz(4000),
            nz(4),
            TusReservationOptions {
                metadata: String::new(),
                ttl_seconds: 3600,
            },
        )
        .await?;
    let id = durable::tus_info(owner, &public).await?.id;
    let binding = provider::bind(owner, id, session).await?;
    for offset in (0..3 * PART).step_by(PART) {
        append(spool, binding, offset, offset + PART).await?;
    }
    Ok(binding)
}

#[test]
#[ignore = "only run through scripts/qa-crash-local.sh --global-concurrency"]
fn global_capacity_child() {
    let root = crash_cluster_root();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            crash_app(&root)
                .scope(async || -> laravel::Result<()> {
                    verify_crash_cluster(&root).await?;
                    let user = std::env::var("ROXI_CRASH_USER").unwrap().parse::<i64>()?;
                    let id = durable::UploadId::from_db(std::env::var("ROXI_CRASH_TRANSFER").unwrap().parse()?)?;
                    let b = provider::read(user, id).await?.unwrap();
                    let limit = ByteCount::new(64 * 1024 * 1024)?;
                    let dir = std::path::PathBuf::from(std::env::var_os("ROXI_CRASH_SPOOL").unwrap());
                    let spool = Spool::open(&dir, limit, limit, ByteCount::ZERO)?;
                    let transport =
                        simulator::SimulatorClient::new(std::env::var("ROXI_CRASH_ENDPOINT").unwrap().parse()?, b)?;
                    pipeline::tick(&spool, &transport, user, id, "capacity-child", nz(1)).await?;
                    panic!("test child was not killed while holding a slot");
                })
                .await
                .unwrap()
        });
}

#[test]
#[ignore = "requires disposable PostgreSQL cluster; use scripts/qa-crash-local.sh --global-concurrency"]
fn local_global_concurrency_bounds_distinct_workers_and_recovers_after_sigkill() {
    use std::os::unix::process::ExitStatusExt;
    let root = crash_cluster_root();
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
        let app=crash_app(&root);
        app.scope(async || verify_crash_cluster(&root).await).await.unwrap();
        app.command("migrate --force").await.assert_successful();
        app.scope(async || -> laravel::Result<()> {
            assert_eq!(laravel::config().section::<app::config::TusProtocol>().global_parallel_parts,2);
            let (dir,spool,a)=fixture(3*PART,4).await?;
            let b=extra_capacity_fixture(&spool,123456790).await?;
            let c=extra_capacity_fixture(&spool,123456791).await?;
            let first=Simulator::start(a,Duration::ZERO,Fault::None).await?;
            let second=Simulator::start(b,Duration::ZERO,Fault::None).await?;
            let third=Simulator::start(c,Duration::ZERO,Fault::None).await?;
            let first_gate=first.hold_next_save();
            let mut child=HttpServerChild(std::process::Command::new(std::env::current_exe()?)
                .args(["--exact","global_capacity_child","--ignored","--nocapture"])
                .env("ROXI_CRASH_USER",a.user_id.to_string())
                .env("ROXI_CRASH_TRANSFER",a.transfer.get().to_string())
                .env("ROXI_CRASH_SPOOL",dir.path())
                .env("ROXI_CRASH_ENDPOINT",first.address().to_string())
                .stdin(std::process::Stdio::null()).spawn()?);
            tokio::time::timeout(Duration::from_secs(8),first_gate.arrived.notified()).await?;
            // One of the two shared permits is held by a different OS process.
            let second_gate=second.hold_next_save();
            let (result,saturated)=tokio::join!(
                pipeline::tick(&spool,&second,b.user_id,b.transfer,"second-worker",nz(4)),
                async {
                    let result=async {
                        tokio::time::timeout(Duration::from_secs(8),second_gate.arrived.notified()).await?;
                        let before=durable::read_progress(c.user_id,c.transfer).await?;
                        let waiting=pipeline::tick(&spool,&third,c.user_id,c.transfer,"third-worker",nz(4)).await?;
                        assert_eq!(waiting.outcome,TickOutcome::WaitingForCapacity);
                        assert_eq!(waiting.sample.dispatched,0);
                        assert_eq!(waiting.progress,before);
                        let id=c.transfer.get();
                        let observation=db::query!("SELECT concurrency_observation::text FROM upload_transfers WHERE id={id}").scalar::<String>().await?.unwrap();
                        let observation:serde_json::Value=serde_json::from_str(&observation)?;
                        assert_eq!(observation["effective"],0);
                        assert_eq!(observation["global"]["granted"],0);
                        assert_eq!(observation["reasons"][0],"global_capacity");
                        assert_eq!(db::query!("SELECT count(*) FROM upload_transfer_parts WHERE transfer_id={id}").scalar::<i64>().await?,Some(0));
                        assert_eq!(db::query!("SELECT lease_owner IS NULL AND provider_upload_id IS NULL AND retry_count=0 FROM upload_transfers WHERE id={id}").scalar::<bool>().await?,Some(true));
                        assert_eq!(third.sends(),0);
                        Ok::<_,laravel::Error>(())
                    }.await;
                    second_gate.release.notify_one();
                    result
                }
            );
            saturated?;
            let report=result?;
            assert!(report.sample.capacity_limited);
            assert_eq!(report.sample.dispatched,1);
            assert_eq!(report.sample.acknowledged,1);
            assert_eq!(second.sends(),1);
            assert_eq!(first.peak(),1);
            assert_eq!(first.sends(),0); // simulator counts saves after the gate
            // Crash the worker while its response is still withheld. Kernel
            // releases the local buffer/dispatch permit, NOT the durable claim.
            let status=child.stop()?;
            assert_eq!(status.signal(),Some(9));
            first_gate.release.notify_one();
            tokio::time::timeout(Duration::from_secs(3),async {
                while first.sends()==0 {tokio::time::sleep(Duration::from_millis(10)).await;}
            }).await?;
            let next=pipeline::tick(&spool,&third,c.user_id,c.transfer,"capacity-reused",nz(4)).await?;
            assert_eq!(next.sample.dispatched,2);
            assert!(next.sample.capacity_limited);
            assert_eq!(next.sample.acknowledged,2);
            assert_eq!(third.sends(),2);
            expire_worker(a).await?;
            assert_eq!(spool.recover_expired_transfers().await?,vec![(a.transfer,durable::recovery::RecoveryOutcome::PartReview)]);
            assert_eq!(first.sends(),1);
            assert_eq!(first.publishes(),0);
            assert_eq!(forward(&spool,&second,b,4).await?,TickOutcome::ReadyToPublish);
            assert_eq!(forward(&spool,&third,c,4).await?,TickOutcome::ReadyToPublish);
            publication::publish_and_verify(&spool,&second,b).await?;
            publication::publish_and_verify(&spool,&third,c).await?;
            assert_eq!((second.sends(),third.sends()),(3,3));
            assert_eq!((second.publishes(),third.publishes()),(1,1));
            println!("GLOBAL_CONCURRENCY_RESULT cap=2 cross_process=true saturated_no_claim=true partial_admission=1 post_sigkill_admission=2 unknown_claim_retained=true");
            Ok(())
        }).await.unwrap()
    });
}

#[test]
#[ignore = "requires disposable PostgreSQL cluster; use scripts/qa-crash-local.sh --account-concurrency"]
fn local_account_concurrency_isolates_accounts_and_recovers_after_sigkill() {
    scoped_capacity_crash(false);
}

#[test]
#[ignore = "requires disposable PostgreSQL cluster; use scripts/qa-crash-local.sh --connection-concurrency"]
fn local_connection_concurrency_isolates_connections_and_recovers_after_sigkill() {
    scoped_capacity_crash(true);
}

fn scoped_capacity_crash(connection: bool) {
    use std::os::unix::process::ExitStatusExt;
    let root = crash_cluster_root();
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
        let app=crash_app(&root);
        app.scope(async || verify_crash_cluster(&root).await).await.unwrap();
        app.command("migrate --force").await.assert_successful();
        app.scope(async || -> laravel::Result<()> {
            let config=laravel::config().section::<app::config::TusProtocol>().clone();
            assert_eq!((config.global_parallel_parts,config.account_parallel_parts,config.connection_parallel_parts),if connection {(2,8,1)} else {(2,1,8)});
            let (dir,spool,a)=fixture(3*PART,4).await?;
            let (public,_)=spool.reserve_tus(a.user_id,FileSize::new((3*PART) as u64)?,nz(PART as u32),nz(4000),nz(4),TusReservationOptions{metadata:String::new(),ttl_seconds:3600}).await?;
            let b=provider::bind(a.user_id,durable::tus_info(a.user_id,&public).await?.id,a.session_id).await?;
            for offset in (0..3*PART).step_by(PART) {append(&spool,b,offset,offset+PART).await?;}
            let c=extra_capacity_fixture(&spool,123456790).await?;
            let first=Simulator::start(a,Duration::ZERO,Fault::None).await?;
            let same=Simulator::start(b,Duration::ZERO,Fault::None).await?;
            let other=Simulator::start(c,Duration::ZERO,Fault::None).await?;
            let gate=first.hold_next_save();
            let mut child=HttpServerChild(std::process::Command::new(std::env::current_exe()?)
                .args(["--exact","global_capacity_child","--ignored","--nocapture"])
                .env("ROXI_CRASH_USER",a.user_id.to_string())
                .env("ROXI_CRASH_TRANSFER",a.transfer.get().to_string())
                .env("ROXI_CRASH_SPOOL",dir.path())
                .env("ROXI_CRASH_ENDPOINT",first.address().to_string())
                .stdin(std::process::Stdio::null()).spawn()?);
            tokio::time::timeout(Duration::from_secs(8),gate.arrived.notified()).await?;
            let before=durable::read_progress(b.user_id,b.transfer).await?;
            let waiting=pipeline::tick(&spool,&same,b.user_id,b.transfer,"same-account",nz(8)).await?;
            assert_eq!(waiting.outcome,TickOutcome::WaitingForCapacity);
            assert_eq!(waiting.progress,before);
            assert_eq!(waiting.sample.dispatched,0);
            let id=b.transfer.get();
            let observation=db::query!("SELECT concurrency_observation::text FROM upload_transfers WHERE id={id}").scalar::<String>().await?.unwrap();
            let observation:serde_json::Value=serde_json::from_str(&observation)?;
            let scope=if connection {"connection"} else {"account"};
            assert_eq!(observation["effective"],0);
            assert_eq!(observation[scope]["granted"],0);
            assert!(observation["reasons"].as_array().unwrap().iter().any(|r| r == &format!("{scope}_capacity")));
            assert_eq!(db::query!("SELECT count(*) FROM upload_transfer_parts WHERE transfer_id={id}").scalar::<i64>().await?,Some(0));
            assert_eq!(db::query!("SELECT lease_owner IS NULL AND provider_upload_id IS NULL AND retry_count=0 FROM upload_transfers WHERE id={id}").scalar::<bool>().await?,Some(true));
            let other_report=pipeline::tick(&spool,&other,c.user_id,c.transfer,"other-account",nz(8)).await?;
            assert_eq!(other_report.sample.dispatched,1);
            assert_eq!(other_report.sample.acknowledged,1);
            assert_eq!(first.peak(),1);
            assert_eq!(same.sends(),0);
            assert_eq!(other.sends(),1);
            let status=child.stop()?;
            assert_eq!(status.signal(),Some(9));
            gate.release.notify_one();
            tokio::time::timeout(Duration::from_secs(3),async {while first.sends()==0 {tokio::time::sleep(Duration::from_millis(10)).await;}}).await?;
            // Provider-imposed wait still takes precedence over available permits.
            app::domains::telegram::flood::record(b.user_id,b.session_id,60).await?;
            assert!(pipeline::tick(&spool,&same,b.user_id,b.transfer,"flood-block",nz(8)).await.is_err());
            assert_eq!(same.sends(),0);
            let other_report=pipeline::tick(&spool,&other,c.user_id,c.transfer,"other-during-flood",nz(8)).await?;
            assert_eq!(other_report.sample.dispatched,1);
            assert_eq!(other_report.sample.acknowledged,1);
            let session=b.session_id;
            db::query!("UPDATE telegram_sessions SET flood_until=clock_timestamp()-interval '1 second' WHERE id={session}").update().await?;
            expire_worker(a).await?;
            assert_eq!(spool.recover_expired_transfers().await?,vec![(a.transfer,durable::recovery::RecoveryOutcome::PartReview)]);
            // The permit is free, but normal scheduling still blocks the
            // entire uncertain account until its claim is reviewed.
            let slot_name=if connection {format!(".upload-connection-{}-slot-0.lock",a.session_id)} else {format!(".upload-account-{}-slot-0.lock",a.account_id)};
            let slot=std::fs::OpenOptions::new().read(true).write(true).open(dir.path().join(slot_name))?;
            rustix::fs::flock(&slot,rustix::fs::FlockOperation::NonBlockingLockExclusive)?;
            drop(slot);
            assert!(provider::next_ready(b.user_id,b.session_id,b.dc_id).await?.is_none());
            assert_eq!(durable::read_progress(b.user_id,b.transfer).await?,before);
            assert_eq!(forward(&spool,&other,c,8).await?,TickOutcome::ReadyToPublish);
            publication::publish_and_verify(&spool,&other,c).await?;
            assert_eq!((same.sends(),other.sends()),(0,3));
            assert_eq!((same.publishes(),other.publishes()),(0,1));
            assert_eq!(first.sends(),1);
            assert_eq!(first.publishes(),0);
            println!("SCOPED_CONCURRENCY_RESULT scope={} global=2 account={} connection={} cross_process=true same_scope_wait=true other_scope_progress=true flood_isolation=true post_sigkill_permit_released=true uncertain_account_blocked=true",if connection {"connection"} else {"account"},config.account_parallel_parts,config.connection_parallel_parts);
            Ok(())
        }).await.unwrap()
    });
}

#[test]
#[ignore = "requires disposable PostgreSQL cluster; use scripts/qa-crash-local.sh --dc-concurrency"]
fn local_dc_concurrency_isolates_centers_and_recovers_after_sigkill() {
    use std::os::unix::process::ExitStatusExt;
    let root = crash_cluster_root();
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
        let app=crash_app(&root);
        app.scope(async || verify_crash_cluster(&root).await).await.unwrap();
        app.command("migrate --force").await.assert_successful();
        app.scope(async || -> laravel::Result<()> {
            let config=laravel::config().section::<app::config::TusProtocol>().clone();
            assert_eq!((config.global_parallel_parts,config.account_parallel_parts,config.connection_parallel_parts,config.dc_parallel_parts),(2,8,8,1));
            let (dir,spool,a)=fixture(3*PART,4).await?;
            let b=extra_dc_capacity_fixture(&spool,123456790,2).await?;
            let c=extra_dc_capacity_fixture(&spool,123456791,4).await?;
            assert_eq!((a.dc_id,b.dc_id,c.dc_id),(2,2,4));
            assert_ne!(a.account_id,b.account_id);
            assert_ne!(a.session_id,b.session_id);
            let first=Simulator::start(a,Duration::ZERO,Fault::None).await?;
            let same=Simulator::start(b,Duration::ZERO,Fault::None).await?;
            let other=Simulator::start(c,Duration::ZERO,Fault::None).await?;
            let gate=first.hold_next_save();
            let mut child=HttpServerChild(std::process::Command::new(std::env::current_exe()?)
                .args(["--exact","global_capacity_child","--ignored","--nocapture"])
                .env("ROXI_CRASH_USER",a.user_id.to_string())
                .env("ROXI_CRASH_TRANSFER",a.transfer.get().to_string())
                .env("ROXI_CRASH_SPOOL",dir.path())
                .env("ROXI_CRASH_ENDPOINT",first.address().to_string())
                .stdin(std::process::Stdio::null()).spawn()?);
            tokio::time::timeout(Duration::from_secs(8),gate.arrived.notified()).await?;
            let before=durable::read_progress(b.user_id,b.transfer).await?;
            let waiting=pipeline::tick(&spool,&same,b.user_id,b.transfer,"same-dc",nz(8)).await?;
            assert_eq!(waiting.outcome,TickOutcome::WaitingForCapacity);
            assert_eq!(waiting.progress,before);
            assert_eq!(waiting.sample.dispatched,0);
            let id=b.transfer.get();
            let observation=db::query!("SELECT concurrency_observation::text FROM upload_transfers WHERE id={id}").scalar::<String>().await?.unwrap();
            let observation:serde_json::Value=serde_json::from_str(&observation)?;
            let scope="dc";
            assert_eq!(observation["effective"],0);
            assert_eq!(observation[scope]["granted"],0);
            assert!(observation["reasons"].as_array().unwrap().iter().any(|r| r == &format!("{scope}_capacity")));
            assert_eq!(db::query!("SELECT count(*) FROM upload_transfer_parts WHERE transfer_id={id}").scalar::<i64>().await?,Some(0));
            assert_eq!(db::query!("SELECT lease_owner IS NULL AND provider_upload_id IS NULL AND retry_count=0 FROM upload_transfers WHERE id={id}").scalar::<bool>().await?,Some(true));
            let other_report=pipeline::tick(&spool,&other,c.user_id,c.transfer,"other-dc",nz(8)).await?;
            assert_eq!(other_report.sample.dispatched,1);
            assert_eq!(other_report.sample.acknowledged,1);
            assert_eq!(first.peak(),1);
            assert_eq!(same.sends(),0);
            assert_eq!(other.sends(),1);
            let status=child.stop()?;
            assert_eq!(status.signal(),Some(9));
            gate.release.notify_one();
            tokio::time::timeout(Duration::from_secs(3),async {while first.sends()==0 {tokio::time::sleep(Duration::from_millis(10)).await;}}).await?;
            expire_worker(a).await?;
            assert_eq!(spool.recover_expired_transfers().await?,vec![(a.transfer,durable::recovery::RecoveryOutcome::PartReview)]);
            assert!(provider::next_ready(a.user_id,a.session_id,a.dc_id).await?.is_none());
            let slot=std::fs::OpenOptions::new().read(true).write(true).open(dir.path().join(".upload-dc-2-slot-0.lock"))?;
            rustix::fs::flock(&slot,rustix::fs::FlockOperation::NonBlockingLockExclusive)?;
            drop(slot);
            let resumed=pipeline::tick(&spool,&same,b.user_id,b.transfer,"dc-permit-reused",nz(8)).await?;
            assert_eq!(resumed.sample.dispatched,1);
            assert_eq!(resumed.sample.acknowledged,1);
            assert_eq!(forward(&spool,&same,b,8).await?,TickOutcome::ReadyToPublish);
            assert_eq!(forward(&spool,&other,c,8).await?,TickOutcome::ReadyToPublish);
            publication::publish_and_verify(&spool,&same,b).await?;
            publication::publish_and_verify(&spool,&other,c).await?;
            assert_eq!((same.sends(),other.sends()),(3,3));
            assert_eq!((same.publishes(),other.publishes()),(1,1));
            assert_eq!(first.sends(),1);
            assert_eq!(first.publishes(),0);
            println!("DC_CONCURRENCY_RESULT global=2 dc_cap=1 cross_process=true dc2_other_account_wait=true dc4_progress=true post_sigkill_dc2_reused=true unknown_claim_retained=true");
            Ok(())
        }).await.unwrap()
    });
}

#[test]
#[ignore = "requires disposable PostgreSQL cluster; use scripts/qa-crash-local.sh --playback-capacity"]
fn local_http_playback_capacity_survives_bulk_saturation_and_client_disconnect() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let root = crash_cluster_root();
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
        let app=crash_app(&root);
        app.scope(async || verify_crash_cluster(&root).await).await.unwrap();
        app.command("migrate --force").await.assert_successful();
        app.scope(async || -> laravel::Result<()> {
            let dir=tempfile::tempdir()?;
            std::fs::set_permissions(dir.path(),PermissionsExt::from_mode(0o700))?;
            let limit=ByteCount::new(64*1024*1024)?;
            let spool=Spool::open(dir.path(),limit,limit,ByteCount::ZERO)?;
            // A large PCM source exceeds both the socket send buffer and the
            // framework's sixteen-chunk channel. It makes held responses real
            // backpressure rather than timing-only test assumptions.
            async fn fixture(spool:&Spool,account:i64,parts:usize)->laravel::Result<(User,String)> {
                let user=User::factory().create().await?;
                let owner=i64::try_from(user.id)?;
                let session=registry::create(owner,ConnectionKind::Personal).await?;
                db::query!("UPDATE telegram_sessions SET state='authorized',telegram_account_id={account},verified_home_dc=2,encrypted_snapshot='simulated-test-only' WHERE id={session}").update().await?;
                let size=parts*PART;
                let (public,_)=spool.reserve_tus(owner,FileSize::new(size as u64)?,nz(PART as u32),nz(4000),nz(4),TusReservationOptions{metadata:String::new(),ttl_seconds:3600}).await?;
                let binding=provider::bind(owner,durable::tus_info(owner,&public).await?.id,session).await?;
                for offset in (0..size).step_by(PART) {
                    let mut data=vec![128;PART];
                    if offset==0 {
                        data[..4].copy_from_slice(b"RIFF");
                        data[4..8].copy_from_slice(&((size-8) as u32).to_le_bytes());
                        data[8..16].copy_from_slice(b"WAVEfmt ");
                        data[16..20].copy_from_slice(&16u32.to_le_bytes());
                        data[20..22].copy_from_slice(&1u16.to_le_bytes());
                        data[22..24].copy_from_slice(&1u16.to_le_bytes());
                        data[24..28].copy_from_slice(&8000u32.to_le_bytes());
                        data[28..32].copy_from_slice(&8000u32.to_le_bytes());
                        data[32..34].copy_from_slice(&1u16.to_le_bytes());
                        data[34..36].copy_from_slice(&8u16.to_le_bytes());
                        data[36..40].copy_from_slice(b"data");
                        data[40..44].copy_from_slice(&((size-44) as u32).to_le_bytes());
                    }
                    let lease=durable::acquire_ingress(owner,binding.transfer,60).await?;
                    spool.append_ingress(&lease,ByteCount::new(offset as u64)?,data).await?;
                    durable::release_ingress(&lease).await?;
                }
                let sim=Simulator::start(binding,Duration::ZERO,Fault::None).await?;
                assert_eq!(forward(spool,&sim,binding,4).await?,TickOutcome::ReadyToPublish);
                publication::publish_and_verify(spool,&sim,binding).await?;
                let file=db::query!("SELECT id FROM files WHERE user_id={owner}").scalar::<i64>().await?.unwrap();
                Ok((user,file.to_string()))
            }
            let (a,af)=fixture(&spool,123456789,32).await?;
            let (b,bf)=fixture(&spool,123456790,32).await?;
            let (c,cf)=fixture(&spool,123456791,1).await?;
            // Independent pending upload for the playback owner. The first
            // provider ACK is deliberately withheld while HTTP ranges arrive.
            let owner=i64::try_from(c.id)?;
            let session=db::query!("SELECT id FROM telegram_sessions WHERE user_id={owner}").scalar::<i64>().await?.unwrap();
            let (public,_)=spool.reserve_tus(owner,FileSize::new((4*PART) as u64)?,nz(PART as u32),nz(4000),nz(4),TusReservationOptions{metadata:String::new(),ttl_seconds:3600}).await?;
            let upload=provider::bind(owner,durable::tus_info(owner,&public).await?.id,session).await?;
            for offset in (0..4*PART).step_by(PART) {append(&spool,upload,offset,offset+PART).await?;}
            let upload_sim=Simulator::start(upload,Duration::ZERO,Fault::None).await?;
            let (mut server,address)=start_http_server(&root,dir.path())?;
            wait_http_server(&mut server,address).await?;
            let (ac,_)=auth_via_http(address,&a.email,"password").await?;
            let (bc,_)=auth_via_http(address,&b.email,"password").await?;
            let (cc,_)=auth_via_http(address,&c.email,"password").await?;
            let ac=cookie_header(&ac);
            let bc=cookie_header(&bc);
            let cc=cookie_header(&cc);
            async fn hold(address:std::net::SocketAddr,path:&str,cookie:&str,range:bool)->std::io::Result<tokio::net::TcpStream> {
                let socket=tokio::net::TcpSocket::new_v4()?;
                socket.set_recv_buffer_size(4096)?;
                let mut stream=socket.connect(address).await?;
                let range=if range {"Range: bytes=0-\r\n"} else {""};
                stream.write_all(format!("GET {path} HTTP/1.1\r\nHost: {address}\r\nCookie: {cookie}\r\nConnection: close\r\n{range}\r\n").as_bytes()).await?;
                let header=tokio::time::timeout(Duration::from_secs(10),async {
                    let mut header=Vec::new();
                    while !header.ends_with(b"\r\n\r\n") {
                        if header.len()>16384 {return Err(std::io::Error::other("headers too large"));}
                        header.push(stream.read_u8().await?);
                    }
                    Ok::<_,std::io::Error>(header)
                }).await.map_err(std::io::Error::other)??;
                let header=String::from_utf8_lossy(&header);
                assert!(header.starts_with(if range.is_empty() {"HTTP/1.1 200"} else {"HTTP/1.1 206"}),"{header}");
                Ok(stream)
            }
            let bulk_a=hold(address,&format!("/files/{af}/download"),&ac,false).await?;
            let bulk_b=hold(address,&format!("/files/{bf}/download"),&bc,false).await?;
            let cdownload=format!("/files/{cf}/download");
            let cpreview=format!("/files/{cf}/preview");
            let response=http_request(address,"GET",&cdownload,&[("Cookie",cc.clone())],&[]).await?;
            assert_eq!(response.status,503);
            let play_a=hold(address,&format!("/files/{af}/preview"),&ac,true).await?;
            let play_b=hold(address,&format!("/files/{bf}/preview"),&bc,true).await?;
            let response=http_request(address,"GET",&cpreview,&[("Cookie",cc.clone()),("Range","bytes=0-7".into())],&[]).await?;
            assert_eq!(response.status,503);
            // Real disconnected client releases only its own playback slot.
            drop(play_a);
            let resumed=tokio::time::timeout(Duration::from_secs(10),async {
                loop {
                    let response=http_request(address,"GET",&cpreview,&[("Cookie",cc.clone()),("Range","bytes=0-7".into())],&[]).await?;
                    if response.status==206 {return Ok::<_,std::io::Error>(response);}
                    assert_eq!(response.status,503);
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            }).await??;
            assert_eq!(resumed.header("content-type"),Some("audio/wav"));
            assert_eq!(&resumed.body[..4],b"RIFF");
            assert_eq!(resumed.body.len(),8);
            assert_eq!(http_request(address,"GET",&cdownload,&[("Cookie",cc.clone())],&[]).await?.status,503);
            async fn media_ranges(address:std::net::SocketAddr,path:&str,cookie:&str)->laravel::Result<Vec<u128>> {
                let mut times=Vec::new();
                // Deliver real 8 KiB PCM intervals (~1s of this fixture's audio).
                for start in [44usize,8236,16428,24620,32812] {
                    let started=Instant::now();
                    let header=format!("bytes={start}-{}",start+8191);
                    let response=http_request(address,"GET",path,&[("Cookie",cookie.to_owned()),("Range",header)],&[]).await?;
                    assert_eq!(response.status,206);
                    assert_eq!(response.body,vec![128;8192]);
                    times.push(started.elapsed().as_millis());
                }
                Ok(times)
            }
            // Same verified media, same held bulk/playback connections, before
            // and during an admitted upload. No absolute host speed assumption.
            let baseline=media_ranges(address,&cpreview,&cc).await?;
            let gate=upload_sim.hold_next_save();
            let (report,loaded)=tokio::join!(
                pipeline::tick(&spool,&upload_sim,owner,upload.transfer,"concurrent-playback",nz(1)),
                async {
                    let result=tokio::time::timeout(Duration::from_secs(10),async {
                        gate.arrived.notified().await;
                        let times=media_ranges(address,&cpreview,&cc).await?;
                        let id=upload.transfer.get();
                        assert_eq!(db::query!("SELECT count(*) FROM upload_transfer_parts WHERE transfer_id={id} AND acknowledged_at IS NULL").scalar::<i64>().await?,Some(1));
                        assert_eq!(durable::read_progress(owner,upload.transfer).await?.confirmed,ByteCount::ZERO);
                        Ok::<_,laravel::Error>(times)
                    }).await;
                    gate.release.notify_one();
                    result?
                }
            );
            let loaded=loaded?;
            let report=report?;
            assert_eq!(report.sample.dispatched,1);
            assert_eq!(report.progress.confirmed.get(),PART as u64);
            assert_eq!(forward(&spool,&upload_sim,upload,4).await?,TickOutcome::ReadyToPublish);
            publication::publish_and_verify(&spool,&upload_sim,upload).await?;
            assert_eq!(upload_sim.sends(),4);
            assert_eq!(upload_sim.publishes(),1);
            println!("PLAYBACK_RANGE_AB baseline_ms={baseline:?} during_admitted_upload_ms={loaded:?} exact_pcm_bytes=40960_each upload_verified=true");
            drop((bulk_a,bulk_b,play_b));
            tokio::time::timeout(Duration::from_secs(10),async {
                loop {
                    let response=http_request(address,"HEAD",&cdownload,&[("Cookie",cc.clone())],&[]).await?;
                    if response.status==200 {return Ok::<_,std::io::Error>(());}
                    assert_eq!(response.status,503);
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            }).await??;
            assert!(server.0.try_wait()?.is_none());
            println!("PLAYBACK_CAPACITY_RESULT bulk=2 playback=2 third_blocked=true same_object_read=true disconnected_slot_reused=true verified_range_bytes=true server_alive=true");
            Ok(())
        }).await.unwrap()
    });
}

async fn verify_crash_cluster(root: &std::path::Path) -> laravel::Result<()> {
    let row=db::query!("SELECT current_database() AS database,current_user AS role,current_setting('unix_socket_directories') AS socket,current_setting('listen_addresses') AS listen").select_one().await?.unwrap();
    assert_eq!(row.try_get::<String>("database")?, "roxi_storage_test");
    assert_eq!(row.try_get::<String>("role")?, "roxifile_rust_test");
    assert_eq!(row.try_get::<String>("socket")?, root.join("socket").to_string_lossy());
    assert_eq!(row.try_get::<String>("listen")?, "");
    Ok(())
}

#[test]
#[ignore = "only run through scripts/qa-crash-local.sh"]
fn committed_worker_child() {
    let root = crash_cluster_root();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let app = crash_app(&root);
        app.scope(async || -> laravel::Result<()> {
            verify_crash_cluster(&root).await?;
            let user_id = std::env::var("ROXI_CRASH_USER").unwrap().parse::<i64>()?;
            let transfer_id =
                durable::UploadId::from_db(std::env::var("ROXI_CRASH_TRANSFER").unwrap().parse::<i64>()?)?;
            let binding = provider::read(user_id, transfer_id).await?.unwrap();
            let dir = std::path::PathBuf::from(std::env::var_os("ROXI_CRASH_SPOOL").unwrap());
            let limit = ByteCount::new(64 * 1024 * 1024)?;
            let spool = Spool::open(&dir, limit, limit, ByteCount::ZERO)?;
            let client =
                simulator::SimulatorClient::new(std::env::var("ROXI_CRASH_ENDPOINT").unwrap().parse()?, binding)?;
            let report = pipeline::tick(&spool, &client, user_id, transfer_id, "crash-child", nz(2)).await?;
            assert_eq!(report.outcome, TickOutcome::Progress);
            assert_eq!(report.progress.confirmed.get(), 2 * PART as u64);
            // Real committed rows and ACKs; no enclosing test rollback transaction.
            let _lease = durable::acquire(user_id, transfer_id, "crash-child-next", 60).await?;
            std::fs::write(root.join("committed-worker-ready"), b"checkpoint committed")?;
            tokio::time::sleep(Duration::from_secs(30)).await;
            panic!("test child was not killed");
        })
        .await
        .unwrap()
    });
}

#[test]
#[ignore = "requires disposable PostgreSQL cluster; use scripts/qa-crash-local.sh"]
fn local_committed_worker_and_database_crash() {
    use std::os::unix::process::ExitStatusExt;
    let root = crash_cluster_root();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let app=crash_app(&root);
        app.scope(async || verify_crash_cluster(&root).await).await.unwrap();
        app.command("migrate --force").await.assert_successful();
        app.scope(async || -> laravel::Result<()> {
            let (dir,spool,b)=fixture(4*PART,2).await?;
            let sim=Simulator::start(b,Duration::from_millis(5),Fault::None).await?;
            let old_started=db::query!("SELECT pg_postmaster_start_time()::text").scalar::<String>().await?.unwrap();
            let mut child=std::process::Command::new(std::env::current_exe()?)
                .args(["--exact","committed_worker_child","--ignored","--nocapture"])
                .env("ROXI_CRASH_USER",b.user_id.to_string())
                .env("ROXI_CRASH_TRANSFER",b.transfer.get().to_string())
                .env("ROXI_CRASH_SPOOL",dir.path())
                .env("ROXI_CRASH_ENDPOINT",sim.address().to_string())
                .stdin(std::process::Stdio::null()).spawn()?;
            let marker=root.join("committed-worker-ready");
            let started=Instant::now();
            while !marker.exists() && started.elapsed()<Duration::from_secs(10) {
                if let Some(status)=child.try_wait()? {return Err(std::io::Error::other(format!("worker child failed: {status}")).into());}
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            let ready=marker.exists();
            child.kill()?;
            let status=child.wait()?;
            assert!(ready,"child must commit the checkpoint before SIGKILL");
            assert_eq!(status.signal(),Some(9));
            assert_eq!(sim.sends(),2);
            let before=durable::read_progress(b.user_id,b.transfer).await?;
            assert_eq!(before.confirmed.get(),2*PART as u64);
            assert_eq!(before.ingress.get(),4*PART as u64);

            // Crash ONLY the disposable, Unix-socket-only cluster. The live
            // application's PostgreSQL and Redis are never restarted.
            let cluster=root.join("db");
            let log=root.join("pg.log");
            let output=tokio::task::spawn_blocking(move||std::process::Command::new("pg_ctl").arg("-D").arg(cluster).arg("-l").arg(log).args(["-m","immediate","-w","restart"]).output()).await??;
            assert!(output.status.success(),"disposable PostgreSQL restart failed: {}",String::from_utf8_lossy(&output.stderr));
            let started=Instant::now();
            let restored=loop {
                match tokio::time::timeout(Duration::from_secs(2),durable::read_progress(b.user_id,b.transfer)).await {
                    Ok(Ok(value))=>break value,
                    _ if started.elapsed()<Duration::from_secs(10)=>tokio::time::sleep(Duration::from_millis(100)).await,
                    _=>return Err(std::io::Error::other("database reconnect deadline exceeded").into()),
                }
            };
            assert_eq!(restored,before);
            let new_started=db::query!("SELECT pg_postmaster_start_time()::text").scalar::<String>().await?.unwrap();
            assert_ne!(new_started,old_started);
            let id=b.transfer.get();
            let sid=b.session_id;
            db::query!("UPDATE upload_transfers SET retry_count=3 WHERE id={id}").update().await?;
            app::domains::telegram::flood::record(b.user_id,sid,180).await?;
            let deadline=db::query!("SELECT flood_until::text FROM telegram_sessions WHERE id={sid}").scalar::<String>().await?;
            expire_worker(b).await?;
            assert_eq!(spool.recover_expired_transfers().await?,vec![(b.transfer,durable::recovery::RecoveryOutcome::Resumable)]);
            assert_eq!(db::query!("SELECT retry_count FROM upload_transfers WHERE id={id}").scalar::<i32>().await?,Some(3));
            assert_eq!(db::query!("SELECT flood_until::text FROM telegram_sessions WHERE id={sid}").scalar::<String>().await?,deadline);
            assert!(provider::next_ready(b.user_id,b.session_id,b.dc_id).await?.is_none());
            db::query!("UPDATE telegram_sessions SET flood_until=clock_timestamp()-interval '1 second' WHERE id={sid}").update().await?;
            assert_eq!(provider::next_ready(b.user_id,b.session_id,b.dc_id).await?,Some(b));
            drop(spool);
            let limit=ByteCount::new(64*1024*1024)?;
            let spool=Spool::open(dir.path(),limit,limit,ByteCount::ZERO)?;
            assert_eq!(forward(&spool,&sim,b,2).await?,TickOutcome::ReadyToPublish);
            assert_eq!(sim.sends(),4,"already committed ACKs must not be replayed");
            publication::publish_and_verify(&spool,&sim,b).await?;
            assert_eq!(durable::read_finalization(b.user_id,b.transfer).await?.state,"completed");
            println!("CRASH_RESULT worker_signal=9 database_immediate_restart=true durable_acks_before=2 total_sends=4 sha256_verified=true");
            Ok(())
        }).await.unwrap();
    });
}

// Actual Grammers Runtime ownership/heartbeat and stable lock; provider
// operations use the existing TCP simulator, never an authenticated MTProto RPC.
#[cfg(feature = "grammers-client")]
#[test]
#[ignore = "only run through scripts/qa-crash-local.sh --worker-ownership"]
fn guarded_worker_child() {
    use app::domains::telegram::runtime::Runtime;
    let root = crash_cluster_root();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            crash_app(&root)
                .scope(async || -> laravel::Result<()> {
                    verify_crash_cluster(&root).await?;
                    let owner = std::env::var("ROXI_CRASH_USER").unwrap().parse::<i64>()?;
                    let id = durable::UploadId::from_db(std::env::var("ROXI_CRASH_TRANSFER").unwrap().parse()?)?;
                    let b = provider::read(owner, id).await?.unwrap();
                    let spool = laravel::config().section::<app::config::SpoolStorage>().open()?;
                    let proxy = std::env::var("ROXI_CRASH_LOCAL_PROXY").unwrap();
                    assert!(proxy.starts_with("socks5://127.0.0.1:"));
                    let mut runtime = Runtime::start(owner, b.session_id, 1, Some(proxy), false).await?;
                    runtime.check_ownership().await?;
                    let client =
                        simulator::SimulatorClient::new(std::env::var("ROXI_CRASH_ENDPOINT").unwrap().parse()?, b)?;
                    if std::env::var("ROXI_CRASH_UNKNOWN").as_deref() == Ok("1") {
                        pipeline::tick(&spool, &client, owner, id, "guarded-unknown", nz(1)).await?;
                        panic!("worker must be killed with an outstanding RPC");
                    }
                    let report = pipeline::tick(&spool, &client, owner, id, "guarded-clean", nz(2)).await?;
                    assert_eq!(report.outcome, TickOutcome::Progress);
                    assert_eq!(report.progress.confirmed.get(), 2 * PART as u64);
                    runtime.check_ownership().await?;
                    let _lease = durable::acquire(owner, id, "guarded-next", 60).await?;
                    std::fs::write(root.join("guarded-worker-ready"), b"committed")?;
                    tokio::time::sleep(Duration::from_secs(30)).await;
                    panic!("guarded worker must be killed");
                })
                .await
                .unwrap()
        });
}

#[cfg(feature = "grammers-client")]
#[test]
#[ignore = "requires disposable PostgreSQL cluster; use scripts/qa-crash-local.sh --worker-ownership"]
fn local_worker_sigkill_recovers_session_and_fences_unknown_parts() {
    guarded_worker_recovery(false);
}

#[cfg(feature = "grammers-client")]
#[test]
#[ignore = "requires disposable PostgreSQL cluster; use scripts/qa-crash-local.sh --host-recovery-local"]
fn local_host_recovery_preserves_original_storage_and_fails_closed_on_replacement() {
    guarded_worker_recovery(true);
}

#[cfg(feature = "grammers-client")]
async fn restart_private_database(root: &std::path::Path) -> laravel::Result<()> {
    verify_crash_cluster(root).await?;
    let old = db::query!("SELECT pg_postmaster_start_time()::text")
        .scalar::<String>()
        .await?
        .unwrap();
    let result = tokio::process::Command::new("pg_ctl")
        .arg("-D")
        .arg(root.join("db"))
        .arg("-l")
        .arg(root.join("pg.log"))
        .args(["-m", "immediate", "-w", "restart"])
        .output()
        .await?;
    assert!(
        result.status.success(),
        "private PostgreSQL restart failed: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    tokio::time::timeout(Duration::from_secs(12), async {
        loop {
            if let Ok(Ok(Some(start))) = tokio::time::timeout(Duration::from_secs(2), async {
                db::query!("SELECT pg_postmaster_start_time()::text")
                    .scalar::<String>()
                    .await
            })
            .await
                && start != old
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await?;
    verify_crash_cluster(root).await?;
    Ok(())
}

#[cfg(feature = "grammers-client")]
fn guarded_worker_recovery(restart_database: bool) {
    use app::domains::telegram::{runtime::Runtime, session::PostgresSession};
    use grammers_client::session::Session;
    use std::os::unix::process::ExitStatusExt;
    let root = crash_cluster_root();
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
        let app=crash_app(&root);
        app.scope(async || verify_crash_cluster(&root).await).await.unwrap();
        app.command("migrate --force").await.assert_successful();
        app.scope(async || -> laravel::Result<()> {
            std::fs::create_dir(root.join("guarded-spool"))?;
            std::fs::set_permissions(root.join("guarded-spool"),PermissionsExt::from_mode(0o700))?;
            let spool=laravel::config().section::<app::config::SpoolStorage>().open()?;
            let owner=i64::try_from(User::factory().create().await?.id)?;
            let session=registry::create(owner,ConnectionKind::Personal).await?;
            // Create a valid encrypted synthetic snapshot via the actual adapter.
            // No Telegram credentials/auth keys, and no restore or external RPC.
            let initial=PostgresSession::open(owner,session).await?;
            initial.set_home_dc_id(2).await?;
            initial.close().await?;
            db::query!("UPDATE telegram_sessions SET state='authorized',telegram_account_id=123456789,verified_home_dc=2 WHERE id={session}").update().await?;
            let snapshot=db::query!("SELECT encrypted_snapshot FROM telegram_sessions WHERE id={session}").scalar::<String>().await?.unwrap();
            let listener=tokio::net::TcpListener::bind("127.0.0.1:0").await?;
            let proxy=format!("socks5://{}",listener.local_addr()?);
            async fn transfer(spool:&Spool,owner:i64,session:i64)->laravel::Result<provider::UploadBinding>{
                let (public,_)=spool.reserve_tus(owner,FileSize::new((4*PART) as u64)?,nz(PART as u32),nz(4000),nz(2),TusReservationOptions{metadata:String::new(),ttl_seconds:3600}).await?;
                let b=provider::bind(owner,durable::tus_info(owner,&public).await?.id,session).await?;
                for offset in (0..4*PART).step_by(PART){append(spool,b,offset,offset+PART).await?;}
                Ok(b)
            }
            let launch=|b:provider::UploadBinding,sim:&Simulator,unknown:bool| -> std::io::Result<HttpServerChild> {
                Ok(HttpServerChild(std::process::Command::new(std::env::current_exe()?)
                    .args(["--exact","guarded_worker_child","--ignored","--nocapture"])
                    .env("ROXI_CRASH_USER",owner.to_string())
                    .env("ROXI_CRASH_TRANSFER",b.transfer.get().to_string())
                    .env("ROXI_CRASH_LOCAL_PROXY",&proxy)
                    .env("ROXI_CRASH_ENDPOINT",sim.address().to_string())
                    .env("ROXI_CRASH_UNKNOWN",if unknown {"1"} else {"0"})
                    .stdin(std::process::Stdio::null()).spawn()?))
            };
            let b=transfer(&spool,owner,session).await?;
            let sim=Simulator::start(b,Duration::ZERO,Fault::None).await?;
            let mut child=launch(b,&sim,false)?;
            let marker=root.join("guarded-worker-ready");
            tokio::time::timeout(Duration::from_secs(10),async {
                while !marker.exists(){
                    if child.0.try_wait()?.is_some(){return Err(std::io::Error::other("guarded child exited before checkpoint"));}
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
                Ok::<_,std::io::Error>(())
            }).await??;
            let info=registry::info(owner,session).await?;
            assert!(info.owned);
            let fence=info.fence;
            let identity=db::query!("SELECT owner_guard_identity FROM telegram_sessions WHERE id={session}").scalar::<String>().await?.unwrap();
            let before=durable::read_progress(owner,b.transfer).await?;
            assert_eq!(before.confirmed.get(),2*PART as u64);
            let file_id=sim.file_id();
            let session_lock=root.join("guarded-spool").join(format!(".telegram-session-{owner}-{session}.lock"));
            let lock_bytes=std::fs::read(&session_lock)?;
            let original_budget=spool.audit_budget(owner).await?.owner_reserved_bytes;
            let source_key=b.transfer.get();
            let source_name=db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={source_key}").scalar::<String>().await?.unwrap();
            let source_path=root.join("guarded-spool").join(format!("{source_name}.data"));
            assert_eq!(std::fs::read(&source_path)?,payload(0,4*PART));
            // Even expired heartbeat cannot steal the live original inode.
            db::query!("UPDATE telegram_sessions SET last_heartbeat_at=clock_timestamp()-interval '91 seconds' WHERE id={session}").update().await?;
            assert!(registry::recover_stale_local(&spool,owner,session,fence).await.is_err());
            assert!(Runtime::start(owner,session,1,Some(proxy.clone()),false).await.is_err());
            assert_eq!(child.stop()?.signal(),Some(9));
            // No app worker survives; PostgreSQL and the original persistent
            // spool are the only local recovery evidence. This is a service
            // crash/restart on one kernel, not an actual host reboot.
            drop(spool);
            if restart_database {restart_private_database(&root).await?;}
            let spool=laravel::config().section::<app::config::SpoolStorage>().open()?;
            assert_eq!(spool.audit_budget(owner).await?.owner_reserved_bytes,original_budget);
            assert_eq!(std::fs::read(&source_path)?,payload(0,4*PART));
            assert_eq!(std::fs::read(&session_lock)?,lock_bytes);
            assert_eq!(durable::read_progress(owner,b.transfer).await?,before);
            if restart_database {
                // A restored copy of the lock or a different spool root
                // is not proof of the original host's sender termination.
                let wrong=tempfile::tempdir()?;
                std::fs::set_permissions(wrong.path(),PermissionsExt::from_mode(0o700))?;
                let limit=ByteCount::new(64*1024*1024)?;
                let wrong_spool=Spool::open(wrong.path(),limit,limit,ByteCount::ZERO)?;
                assert!(registry::recover_stale_local(&wrong_spool,owner,session,fence).await.is_err());
                assert!(wrong_spool.audit_budget(owner).await.is_err());
                let original=session_lock.with_extension("original");
                std::fs::rename(&session_lock,&original)?;
                std::fs::copy(&original,&session_lock)?;
                assert!(registry::recover_stale_local(&spool,owner,session,fence).await.is_err());
                std::fs::remove_file(&session_lock)?;
                std::fs::rename(&original,&session_lock)?;
                assert_eq!(registry::info(owner,session).await?.fence,fence);
                assert_eq!(db::query!("SELECT count(*) FROM telegram_session_recovery_receipts WHERE session_id={session}").scalar::<i64>().await?,Some(0));
            }
            assert!(registry::info(owner,session).await?.owned);
            assert!(Runtime::start(owner,session,1,Some(proxy.clone()),false).await.is_err());
            assert!(registry::recover_stale_local(&spool,owner,session,fence+1).await.is_err());
            registry::recover_stale_local(&spool,owner,session,fence).await?;
            assert_eq!(registry::info(owner,session).await?.fence,fence+1);
            assert!(!registry::info(owner,session).await?.owned);
            assert_eq!(durable::read_progress(owner,b.transfer).await?,before);
            expire_worker(b).await?;
            assert_eq!(spool.recover_expired_transfers().await?,vec![(b.transfer,durable::recovery::RecoveryOutcome::Resumable)]);
            let mut successor=Runtime::start(owner,session,1,Some(proxy.clone()),false).await?;
            successor.check_ownership().await?;
            assert_eq!(db::query!("SELECT owner_guard_identity FROM telegram_sessions WHERE id={session}").scalar::<String>().await?,Some(identity.clone()));
            assert_eq!(db::query!("SELECT encrypted_snapshot FROM telegram_sessions WHERE id={session}").scalar::<String>().await?,Some(snapshot.clone()));
            assert_eq!(provider::next_ready(owner,session,b.dc_id).await?,Some(b));
            assert_eq!(forward(&spool,&sim,b,2).await?,TickOutcome::ReadyToPublish);
            assert_eq!(sim.file_id(),file_id);
            assert_numbering(b,&sim,4*PART,1,&[]).await?;
            publication::publish_and_verify(&spool,&sim,b).await?;
            assert_eq!((sim.sends(),sim.publishes()),(4,1));
            successor.shutdown().await?;
            // Second worker dies after claim admission but before ACK delivery.
            let pending=transfer(&spool,owner,session).await?;
            let remote=Simulator::start(pending,Duration::ZERO,Fault::None).await?;
            let gate=remote.hold_next_save();
            let mut child=launch(pending,&remote,true)?;
            tokio::time::timeout(Duration::from_secs(8),gate.arrived.notified()).await?;
            let fence=registry::info(owner,session).await?.fence;
            let id=pending.transfer.get();
            assert_eq!(db::query!("SELECT count(*) FROM upload_transfer_parts WHERE transfer_id={id} AND acknowledged_at IS NULL AND retry_evidence IS NULL").scalar::<i64>().await?,Some(1));
            db::query!("UPDATE telegram_sessions SET last_heartbeat_at=clock_timestamp()-interval '91 seconds' WHERE id={session}").update().await?;
            assert!(registry::recover_stale_local(&spool,owner,session,fence).await.is_err());
            assert_eq!(child.stop()?.signal(),Some(9));
            gate.release.notify_one();
            tokio::time::timeout(Duration::from_secs(3),async {while remote.sends()==0 {tokio::time::sleep(Duration::from_millis(10)).await;}}).await?;
            let budget=spool.audit_budget(owner).await?.owner_reserved_bytes;
            drop(spool);
            if restart_database {restart_private_database(&root).await?;}
            let spool=laravel::config().section::<app::config::SpoolStorage>().open()?;
            assert_eq!(spool.audit_budget(owner).await?.owner_reserved_bytes,budget);
            assert_eq!(db::query!("SELECT count(*) FROM upload_transfer_parts WHERE transfer_id={id} AND acknowledged_at IS NULL AND retry_evidence IS NULL").scalar::<i64>().await?,Some(1));
            registry::recover_stale_local(&spool,owner,session,fence).await?;
            expire_worker(pending).await?;
            assert_eq!(spool.recover_expired_transfers().await?,vec![(pending.transfer,durable::recovery::RecoveryOutcome::PartReview)]);
            let mut successor=Runtime::start(owner,session,1,Some(proxy),false).await?;
            successor.check_ownership().await?;
            assert!(provider::next_ready(owner,session,pending.dc_id).await?.is_none());
            assert_eq!(durable::read_finalization(owner,pending.transfer).await?.spool_state,"retained");
            assert!(durable::request_spool_cleanup(owner,pending.transfer).await.is_err());
            assert_eq!(db::query!("SELECT count(*) FROM telegram_session_recovery_receipts WHERE session_id={session}").scalar::<i64>().await?,Some(2));
            assert_eq!(durable::read_progress(owner,pending.transfer).await?.confirmed,ByteCount::ZERO);
            assert_eq!((remote.sends(),remote.publishes()),(1,0));
            successor.shutdown().await?;
            println!("WORKER_OWNERSHIP_RESULT actual_runtime=true sigkill=2 held_lock_rejected=true stale_fence_rejected=true snapshot_preserved=true clean_sends=4 publications=1 unknown_replay=0 retained=true recovery_receipts=2");
            if restart_database {
                println!("HOST_RECOVERY_LOCAL_RESULT database_restarts=2 worker_crashes=2 original_spool_reopened=true quota_preserved=true copied_lock_rejected=true wrong_root_rejected=true unknown_replay=0 actual_host_reboot=false");
            }
            Ok(())
        }).await.unwrap()
    });
}

#[cfg(feature = "grammers-client")]
async fn run_restart_fixture(name: &str, address: std::net::SocketAddr, checkpoint: bool) -> laravel::Result<u32> {
    assert!(matches!(
        name,
        "restart_maintenance_child" | "restart_discovery_worker_child"
    ));
    assert!(address.ip().is_loopback());
    let mut process = tokio::process::Command::new(std::env::current_exe()?)
        .args(["--exact", name, "--ignored", "--nocapture"])
        .env("ROXI_CRASH_ENDPOINT", address.to_string())
        .env("ROXI_RESTART_CHECKPOINT", if checkpoint { "1" } else { "0" })
        .env_remove("ROXI_CRASH_TRANSFER")
        .env_remove("ROXI_CRASH_USER")
        .kill_on_drop(true)
        .spawn()?;
    let pid = process.id().unwrap();
    let status = tokio::time::timeout(Duration::from_secs(15), process.wait()).await??;
    assert!(status.success(), "{name}: {status}");
    Ok(pid)
}

#[cfg(feature = "grammers-client")]
#[test]
#[ignore = "subprocess fixture for full application restart"]
fn restart_maintenance_child() {
    let root = crash_cluster_root();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            crash_app(&root)
                .scope(async || -> laravel::Result<()> {
                    verify_crash_cluster(&root).await?;
                    let config = laravel::config().section::<app::config::SpoolStorage>().clone();
                    app::jobs::dispatch_maintenance(&config, false).await?;
                    Ok(())
                })
                .await
                .unwrap()
        });
}

#[cfg(feature = "grammers-client")]
#[test]
#[ignore = "subprocess fixture for full application restart"]
fn restart_discovery_worker_child() {
    use app::domains::{
        transfers::qos::{DispatchOrder, WorkClass},
        {
            networking::proxy_registry,
            telegram::{orchestration, runtime::Runtime},
        },
    };
    let root = crash_cluster_root();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            crash_app(&root)
                .scope(async || -> laravel::Result<()> {
                    verify_crash_cluster(&root).await?;
                    let spool = laravel::config().section::<app::config::SpoolStorage>().open()?;
                    // Discover the account and transfer solely through production
                    // discovery predicates; only transport is a test substitute.
                    let candidates = orchestration::candidates(0).await?;
                    assert_eq!(candidates.len(), 1);
                    let candidate = candidates[0];
                    assert!(orchestration::is_ready(candidate, false).await?);
                    let owner = candidate.user_id;
                    let session = candidate.session_id;
                    let dc = candidate.dc_id;
                    let proxy = proxy_registry::assigned(owner, session)
                        .await?
                        .route
                        .as_str()
                        .to_owned();
                    assert!(proxy.starts_with("socks5://127.0.0.1:"));
                    let mut runtime = Runtime::start(owner, session, 1, Some(proxy), false).await?;
                    let address = std::env::var("ROXI_CRASH_ENDPOINT").unwrap().parse()?;
                    let mut order = DispatchOrder::default();
                    let mut published = 0;
                    let checkpoint_only = std::env::var("ROXI_RESTART_CHECKPOINT").as_deref() == Ok("1");
                    for _ in 0..16 {
                        runtime.check_ownership().await?;
                        provider::recover_expired_work(owner, session, dc).await?;
                        let Some((slot, class, binding)) =
                            provider::next_scheduled(owner, session, dc, &order, false, true, true).await?
                        else {
                            break;
                        };
                        let client = simulator::SimulatorClient::new(address, binding)?;
                        match class {
                            WorkClass::Upload => {
                                let report = pipeline::tick(
                                    &spool,
                                    &client,
                                    owner,
                                    binding.transfer,
                                    "restart-discovered",
                                    nz(2),
                                )
                                .await?;
                                assert!(matches!(
                                    report.outcome,
                                    TickOutcome::Progress | TickOutcome::ReadyToPublish
                                ));
                            }
                            WorkClass::Publish => {
                                publication::publish_and_verify(&spool, &client, binding).await?;
                                published += 1;
                            }
                            WorkClass::Download => panic!("download lane disabled"),
                        }
                        order.dispatched(slot);
                        if checkpoint_only {
                            break;
                        }
                    }
                    assert_eq!(published, if checkpoint_only { 0 } else { 1 });
                    assert!(
                        provider::next_scheduled(owner, session, dc, &order, false, true, true)
                            .await?
                            .is_none()
                    );
                    runtime.shutdown().await?;
                    Ok(())
                })
                .await
                .unwrap()
        });
}

#[laravel::test]
async fn expired_verification_preserves_observed_message(_app: Application) -> laravel::Result<()> {
    use durable::recovery::RecoveryOutcome;
    let (_root, spool, b) = fixture(2 * PART, 2).await?;
    let sim = Simulator::start(b, Duration::from_millis(5), Fault::CorruptDownload).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    assert!(publication::publish_and_verify(&spool, &sim, b).await.is_err());
    let before = durable::read_finalization(b.user_id, b.transfer).await?;
    assert!(before.file_identifier.is_some());
    expire_worker(b).await?;
    assert_eq!(
        provider::recover_expired_work(b.user_id, b.session_id, b.dc_id).await?,
        vec![(b.transfer, RecoveryOutcome::PublicationReview)]
    );
    let after = durable::read_finalization(b.user_id, b.transfer).await?;
    assert_eq!(after.file_identifier, before.file_identifier);
    assert_eq!(after.publication_key, before.publication_key);
    assert_eq!(after.source_digest, before.source_digest);
    assert_eq!(after.state, "needs_review");
    assert!(publication::verify_existing(&sim, b, sim.message_id()).await.is_err());
    assert_eq!(sim.publishes(), 1);
    assert!(durable::request_spool_cleanup(b.user_id, b.transfer).await.is_err());
    Ok(())
}

#[path = "support/tus_app.rs"]
mod tus_app;
use tus_app::isolated_tus_app;

/// Actual Laravel HTTP handlers + durable ledger + local TCP provider.
/// No real browser or external HTTP socket; authenticated request harness.
#[laravel::test(app = isolated_tus_app)]
async fn local_http_tus_to_verified_destination(app: Application) -> laravel::Result<()> {
    use app::config::SpoolStorage;
    use laravel::http::Method;
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id).unwrap();
    let session = registry::create(owner, ConnectionKind::Personal).await?;
    db::query!("UPDATE telegram_sessions SET state='authorized',telegram_account_id=123456789,verified_home_dc=2,encrypted_snapshot='simulated-test-only' WHERE id={session}").update().await?;
    let size = 2 * PART + 17;
    let created = app
        .post("/tus")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", size.to_string())
        .header("upload-metadata", "filename cmVwb3J0LmJpbg==")
        .header("roxifile-telegram-session", session.to_string())
        .await;
    created.assert_created();
    let before = app.get("/files/verified").acting_as(&user).await;
    before.assert_ok().assert_json_count_at("data", 0);

    let location = created.header("location").unwrap().to_owned();
    let id = durable::tus_info(owner, location.rsplit('/').next().unwrap()).await?.id;
    let b = provider::read(owner, id).await?.unwrap();
    let spool = app.config().section::<SpoolStorage>().open()?;
    let sim = Simulator::start(b, Duration::from_millis(5), Fault::None).await?;
    let first = app
        .patch(&location)
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("upload-offset", "0")
        .header("content-type", "application/offset+octet-stream")
        .body(payload(0, PART))
        .await;
    first.assert_no_content();
    assert_eq!(first.header("upload-offset"), Some("524288"));
    let report = pipeline::tick(&spool, &sim, owner, id, "http-to-sim", nz(4)).await?;
    assert_eq!(report.progress.ingress.get(), PART as u64);
    assert_eq!(report.progress.confirmed.get(), PART as u64);
    assert_eq!(sim.sends(), 1);
    // Client resends after a lost response: offset conflict prevents duplicate writes.
    let duplicate = app
        .patch(&location)
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("upload-offset", "0")
        .header("content-type", "application/offset+octet-stream")
        .body(payload(0, PART))
        .await;
    assert_eq!(duplicate.status().as_u16(), 409);
    let head = app
        .request(Method::HEAD, &location)
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .await;
    assert_eq!(head.header("upload-offset"), Some("524288"));
    let final_patch = app
        .patch(&location)
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("upload-offset", PART.to_string())
        .header("content-type", "application/offset+octet-stream")
        .body(payload(PART, size))
        .await;
    final_patch.assert_no_content();
    let key = id.get();
    // Complete browser ingress must remain publishable after URL TTL.
    db::query!("UPDATE upload_transfers SET tus_expires_at=clock_timestamp()-interval '1 second' WHERE id={key}")
        .update()
        .await?;
    assert_eq!(durable::expire_incomplete_tus().await?, 0);
    assert_eq!(provider::next_ready(owner, session, 2).await?, Some(b));
    assert_eq!(forward(&spool, &sim, b, 4).await?, TickOutcome::ReadyToPublish);
    assert_eq!(sim.sends(), 3);
    assert_eq!(provider::next_publication(owner, session, 2).await?, Some(b));
    publication::publish_and_verify(&spool, &sim, b).await?;
    assert_eq!(sim.publishes(), 1);
    assert_eq!(durable::read_finalization(owner, id).await?.state, "completed");
    let after = app
        .request(Method::HEAD, &location)
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .await;
    after.assert_ok();
    assert_eq!(after.header("upload-offset"), Some("1048593"));
    let listing = app.get("/files/verified").acting_as(&user).await;
    listing
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.size_bytes", "1048593")
        .assert_json_path("data.0.name", "report.bin")
        .assert_json_path("data.0.provider", "telegram")
        .assert_json_missing_path("data.0.file_identifier")
        .assert_json_missing_path("data.0.session_id");
    let file_id = listing.json()["data"][0]["id"].as_str().unwrap().to_owned();
    assert_eq!(listing.header("cache-control"), Some("private, no-store"));
    let other = User::factory().create().await?;
    app.get("/files/verified")
        .acting_as(&other)
        .await
        .assert_ok()
        .assert_json_count_at("data", 0);
    assert_eq!(app.get("/files/verified").await.status().as_u16(), 401);
    app.get(format!("/files/verified?before={file_id}"))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_count_at("data", 0);
    assert_eq!(
        app.get("/files/verified?before=-1")
            .acting_as(&user)
            .await
            .status()
            .as_u16(),
        400
    );

    // Catalog is independent of transport identity. Rename/move/trash/restore
    // must not change the transfer ledger or publish another remote message.
    use serde_json::json;
    let folder = app
        .post("/directories")
        .acting_as(&user)
        .json(json!({"name":"Reports"}))
        .await;
    folder.assert_created();
    let folder_id = folder.json()["id"].as_str().unwrap().to_owned();
    let path = format!("/files/{file_id}");
    let partial = app
        .get(format!("{path}/download"))
        .acting_as(&user)
        .header("range", format!("bytes={}-{}", PART - 5, PART + 4))
        .await;
    partial.assert_status(206);
    assert_eq!(partial.text(), String::from_utf8_lossy(&payload(PART - 5, PART + 5)));

    app.patch(&path)
        .acting_as(&other)
        .json(json!({"action":"trash"}))
        .await
        .assert_not_found();
    app.patch(&path)
        .acting_as(&user)
        .json(json!({"action":"rename","name":"new.bin"}))
        .await
        .assert_no_content();
    app.patch(&path)
        .acting_as(&user)
        .json(json!({"action":"move","parent_id":folder_id}))
        .await
        .assert_no_content();
    app.get("/files/verified")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_count_at("data", 0);
    let list = format!("/files/verified?directory={folder_id}");
    app.get(&list)
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("data.0.name", "new.bin");
    app.patch(&path)
        .acting_as(&user)
        .json(json!({"action":"trash"}))
        .await
        .assert_no_content();
    app.get(&list)
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_count_at("data", 0);
    app.get(format!("{list}&trash=1"))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("data.0.trashed", true);
    app.patch(&path)
        .acting_as(&user)
        .json(json!({"action":"restore"}))
        .await
        .assert_no_content();
    app.patch(format!("/directories/{folder_id}"))
        .acting_as(&user)
        .json(json!({"action":"trash"}))
        .await
        .assert_no_content();
    app.get(&list).acting_as(&user).await.assert_not_found();
    app.patch(format!("/directories/{folder_id}"))
        .acting_as(&user)
        .json(json!({"action":"restore"}))
        .await
        .assert_no_content();
    app.get(&list)
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("data.0.name", "new.bin");
    assert_eq!(sim.publishes(), 1);
    assert_eq!(durable::read_finalization(owner, id).await?.state, "completed");
    app.assert_database_count("files", 1).await;
    println!(
        "HTTP_SIM_RESULT early_ack=true duplicate_offset_rejected=true expired_complete_ingress_publishable=true parts=3 sha256_verified=true"
    );
    Ok(())
}

#[laravel::test]
async fn finalization_catalog_file_insert_failure_rolls_back_object_and_completion(
    _app: Application,
) -> laravel::Result<()> {
    let (_root, spool, b) = fixture(PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    let id = b.transfer.get();
    // Reject the second catalog INSERT, after storage_objects is inserted.
    db::query!("ALTER TABLE files ADD CONSTRAINT test_reject_file_materialization CHECK (object_id<0) NOT VALID")
        .statement()
        .await?;
    assert!(publication::publish_and_verify(&spool, &sim, b).await.is_err());
    let saved = durable::read_finalization(b.user_id, b.transfer).await?;
    assert_eq!(saved.state, "needs_review");
    assert!(saved.publication_key.is_some());
    assert_eq!(saved.telegram_message_id, Some(sim.message_id()));
    assert_eq!(saved.spool_state, "retained");
    assert_eq!(
        db::query!("SELECT count(*) FROM storage_objects WHERE id={id}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    assert_eq!(
        db::query!("SELECT count(*) FROM files WHERE object_id={id}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    assert!(durable::request_spool_cleanup(b.user_id, b.transfer).await.is_err());
    assert!(publication::publish_and_verify(&spool, &sim, b).await.is_err());
    db::query!("ALTER TABLE files DROP CONSTRAINT test_reject_file_materialization")
        .statement()
        .await?;
    expire_worker(b).await?;
    publication::verify_existing(&sim, b, sim.message_id()).await?;
    let completed = durable::read_finalization(b.user_id, b.transfer).await?;
    assert_eq!(completed.state, "completed");
    assert_eq!(completed.publication_key, saved.publication_key);
    assert_eq!(completed.source_digest, saved.source_digest);
    assert_eq!(sim.publishes(), 1);
    assert_eq!(
        db::query!("SELECT count(*) FROM storage_objects WHERE id={id}")
            .scalar::<i64>()
            .await?,
        Some(1)
    );
    assert_eq!(
        db::query!("SELECT count(*) FROM files WHERE object_id={id}")
            .scalar::<i64>()
            .await?,
        Some(1)
    );
    assert!(publication::verify_existing(&sim, b, sim.message_id()).await.is_err());
    Ok(())
}

#[laravel::test]
async fn catalog_insert_failure_rolls_back_completion(_app: Application) -> laravel::Result<()> {
    let (_root, spool, b) = fixture(2 * PART, 2).await?;
    let sim = Simulator::start(b, Duration::from_millis(5), Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    let id = b.transfer.get();
    let owner = b.user_id;
    // Test-only inconsistent row forces an INSERT conflict inside the
    // completion transaction. A production API cannot create such a row.
    db::query!("INSERT INTO storage_objects(id,user_id,original_name,size_bytes,sha256,verified_at) VALUES ({id},{owner},'test-conflict',0,decode(repeat('00',32),'hex'),clock_timestamp())").insert().await?;
    assert!(publication::publish_and_verify(&spool, &sim, b).await.is_err());
    let after = durable::read_finalization(owner, b.transfer).await?;
    assert_eq!(after.state, "needs_review");
    assert!(after.file_identifier.is_some());
    assert_eq!(sim.publishes(), 1);
    assert!(durable::request_spool_cleanup(owner, b.transfer).await.is_err());
    db::query!("DELETE FROM storage_objects WHERE id={id} AND user_id={owner} AND original_name='test-conflict'")
        .delete()
        .await?;
    expire_worker(b).await?;
    publication::verify_existing(&sim, b, sim.message_id()).await?;
    assert_eq!(sim.publishes(), 1);
    assert_eq!(durable::read_finalization(owner, b.transfer).await?.state, "completed");
    assert_eq!(
        db::query!("SELECT count(*) FROM files WHERE object_id={id} AND user_id={owner}")
            .scalar::<i64>()
            .await?,
        Some(1)
    );
    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn folder_upload_copy_metadata_and_range_download(app: Application) -> laravel::Result<()> {
    use app::config::SpoolStorage;
    use laravel::http::Method;
    use serde_json::json;
    let user = User::factory().create().await?;
    let other = User::factory().create().await?;
    let owner = i64::try_from(user.id).unwrap();
    let session = registry::create(owner, ConnectionKind::Personal).await?;
    db::query!("UPDATE telegram_sessions SET state='authorized',telegram_account_id=123456789,verified_home_dc=2,encrypted_snapshot='simulated-test-only' WHERE id={session}").update().await?;
    let directory = app
        .post("/directories")
        .acting_as(&user)
        .json(json!({"name":"Pictures"}))
        .await;
    directory.assert_created();
    let folder = directory.json()["id"].as_str().unwrap().to_owned();
    let foreign = app
        .post("/directories")
        .acting_as(&other)
        .json(json!({"name":"Private"}))
        .await;
    let foreign = foreign.json()["id"].as_str().unwrap().to_owned();
    let bytes = b"%PDF-1.7\nSynthetic verified bytes only\n".to_vec();
    let size = bytes.len();
    let denied = app
        .post("/tus")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", size.to_string())
        .header("roxifile-telegram-session", session.to_string())
        .header("roxifile-directory", &foreign)
        .await;
    denied.assert_not_found();
    app.assert_database_count("upload_transfers", 0).await;
    let created = app
        .post("/tus")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", size.to_string())
        .header("roxifile-telegram-session", session.to_string())
        .header("roxifile-directory", &folder)
        .header("upload-metadata", "filename ZG9jLnBkZg==,filetype aW1hZ2UvcG5n")
        .await;
    created.assert_created();
    let location = created.header("location").unwrap().to_owned();
    let id = durable::tus_info(owner, location.rsplit('/').next().unwrap()).await?.id;
    let binding = provider::read(owner, id).await?.unwrap();
    let spool = app.config().section::<SpoolStorage>().open()?;
    let sim = Simulator::start(binding, Duration::from_millis(5), Fault::None).await?;
    app.patch(&location)
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("upload-offset", "0")
        .header("content-type", "application/offset+octet-stream")
        .body(bytes.clone())
        .await
        .assert_no_content();
    // Trashing the intended parent while forwarding preserves placement intent.
    app.patch(format!("/directories/{folder}"))
        .acting_as(&user)
        .json(json!({"action":"trash"}))
        .await
        .assert_no_content();
    assert_eq!(forward(&spool, &sim, binding, 4).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, binding).await?;
    app.get("/files/verified")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_count_at("data", 0);
    let list = format!("/files/verified?directory={folder}");
    app.get(&list).acting_as(&user).await.assert_not_found();
    app.patch(format!("/directories/{folder}"))
        .acting_as(&user)
        .json(json!({"action":"restore"}))
        .await
        .assert_no_content();
    let listing = app.get(&list).acting_as(&user).await;
    listing
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.original_name", "doc.pdf")
        .assert_json_path("data.0.extension", "pdf")
        .assert_json_path("data.0.mime_type", "application/pdf")
        .assert_json_path("data.0.mime_source", "signature");
    let file = listing.json()["data"][0]["id"].as_str().unwrap().to_owned();
    let copy = app
        .post(format!("/files/{file}/copy"))
        .acting_as(&user)
        .json(json!({"name":"copy.txt","parent_id":null}))
        .await;
    copy.assert_created();
    let copy_id = copy.json()["id"].as_str().unwrap().to_owned();
    assert_ne!(file, copy_id);
    app.assert_database_count("storage_objects", 1).await;
    app.assert_database_count("files", 2).await;
    assert_eq!(sim.publishes(), 1);
    app.get("/files/verified")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("data.0.name", "copy.txt")
        .assert_json_path("data.0.original_name", "doc.pdf")
        .assert_json_path("data.0.mime_type", "application/pdf")
        .assert_json_path("data.0.extension", "txt");
    app.post(format!("/files/{file}/copy"))
        .acting_as(&other)
        .json(json!({}))
        .await
        .assert_not_found();
    app.post(format!("/files/{file}/copy"))
        .acting_as(&user)
        .json(json!({"parent_id":foreign}))
        .await
        .assert_not_found();
    let preview = format!("/files/{copy_id}/preview");
    let r = app.get(&preview).acting_as(&user).header("range", "bytes=0-7").await;
    r.assert_status(206)
        .assert_header("content-type", "application/pdf")
        .assert_header("content-disposition", "inline")
        .assert_header("content-range", &format!("bytes 0-7/{size}"))
        .assert_header("x-content-type-options", "nosniff")
        .assert_header("cross-origin-resource-policy", "same-origin")
        .assert_header("cache-control", "private, no-store")
        .assert_header(
            "content-security-policy",
            "sandbox; default-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'self'",
        );
    assert_eq!(r.text().as_bytes(), &bytes[..8]);
    app.request(Method::HEAD, &preview)
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_header("content-length", &size.to_string());
    app.get(&preview).acting_as(&other).await.assert_not_found();
    app.get(&preview).await.assert_status(401);
    app.get(&preview)
        .acting_as(&user)
        .header("range", "bytes=9999-")
        .await
        .assert_status(416);
    let path = format!("/files/{copy_id}/download");
    let full = app.get(&path).acting_as(&user).await;
    full.assert_ok()
        .assert_header("content-type", "application/octet-stream")
        .assert_header("content-length", &size.to_string())
        .assert_header("x-content-type-options", "nosniff");
    assert_eq!(full.text().as_bytes(), bytes);
    let partial = app.get(&path).acting_as(&user).header("range", "bytes=0-7").await;
    partial
        .assert_status(206)
        .assert_header("content-range", &format!("bytes 0-7/{size}"));
    assert_eq!(partial.text().as_bytes(), &bytes[..8]);
    let suffix = app.get(&path).acting_as(&user).header("range", "bytes=-5").await;
    suffix.assert_status(206);
    assert_eq!(suffix.text().as_bytes(), &bytes[size - 5..]);
    app.get(&path)
        .acting_as(&user)
        .header("range", "bytes=9999-")
        .await
        .assert_status(416);
    let head = app.request(Method::HEAD, &path).acting_as(&user).await;
    head.assert_ok().assert_header("content-length", &size.to_string());
    assert!(head.text().is_empty());
    app.get(&path).acting_as(&other).await.assert_not_found();
    app.get(&path).await.assert_status(401);
    app.patch(format!("/files/{file}"))
        .acting_as(&user)
        .json(json!({"action":"trash"}))
        .await
        .assert_no_content();
    app.get(format!("/files/{file}/download"))
        .acting_as(&user)
        .await
        .assert_not_found();
    app.get(&path).acting_as(&user).await.assert_ok();
    // Corruption of retained source bytes must abort the stream before the
    // invalid part is exposed. Only this test's private spool is changed.
    let key = id.get();
    let spool_key = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={key}")
        .scalar::<String>()
        .await?
        .unwrap();
    let source_path =
        std::path::Path::new(&app.config().section::<SpoolStorage>().path).join(format!("{spool_key}.data"));
    {
        use std::os::unix::fs::FileExt;
        let f = std::fs::OpenOptions::new().write(true).open(source_path)?;
        f.write_all_at(b"X", 0)?;
        f.sync_all()?;
    }
    app.get(&path).acting_as(&user).await.assert_body_failed();
    // After source retirement no local download is advertised as successful.
    durable::request_spool_cleanup(owner, id).await?;
    let cleanup = durable::acquire_cleanup(owner, id, "catalog-cleanup", 60).await?;
    spool.cleanup(&cleanup).await?;
    app.get(&preview).acting_as(&user).await.assert_status(503);
    app.assert_database_count("download_cache", 0).await;
    app.get(&path).acting_as(&user).await.assert_status(503);
    use app::domains::transfers::durable::spool::CacheTick;
    let status_path = format!("/files/{copy_id}/download-status");
    app.get(&status_path)
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("state", "missing");
    app.post(&status_path).acting_as(&other).await.assert_not_found();
    app.post(&status_path).await.assert_status(401);
    app.post(&status_path)
        .acting_as(&user)
        .await
        .assert_status(202)
        .assert_json_path("state", "queued");
    app.post(&status_path).acting_as(&user).await.assert_status(202);
    app.patch(format!("/files/{file}"))
        .acting_as(&user)
        .json(json!({"action":"restore"}))
        .await
        .assert_no_content();
    app.post(format!("/files/{file}/download-status"))
        .acting_as(&user)
        .await
        .assert_status(202);
    app.assert_database_count("download_cache", 1).await;
    app.patch(&status_path)
        .acting_as(&other)
        .json(json!({"action":"pause"}))
        .await
        .assert_not_found();
    app.patch(&status_path)
        .acting_as(&user)
        .json(json!({"action":"invalid"}))
        .await
        .assert_status(422);
    app.patch(&status_path)
        .acting_as(&user)
        .json(json!({"action":"pause"}))
        .await
        .assert_ok()
        .assert_json_path("state", "paused");
    assert_eq!(spool.fill_cache(&sim, binding).await?, CacheTick::Idle);
    app.patch(&status_path)
        .acting_as(&user)
        .json(json!({"action":"resume"}))
        .await
        .assert_ok()
        .assert_json_path("state", "queued");

    assert_eq!(provider::next_download(owner, session, 2).await?, Some(binding));
    assert_eq!(spool.fill_cache(&sim, binding).await?, CacheTick::Ready);
    let cached = app.get(&preview).acting_as(&user).header("range", "bytes=0-7").await;
    cached
        .assert_status(206)
        .assert_header("content-type", "application/pdf");
    assert_eq!(cached.text().as_bytes(), &bytes[..8]);
    assert_eq!(spool.fill_cache(&sim, binding).await?, CacheTick::Idle);
    app.get(&status_path)
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("state", "ready");
    let restored = app.get(&path).acting_as(&user).await;
    restored.assert_ok();
    assert_eq!(restored.text().as_bytes(), bytes);
    app.get(&path)
        .acting_as(&user)
        .header("range", "bytes=0-7")
        .await
        .assert_status(206);
    assert_eq!(sim.publishes(), 1);

    app.patch(&status_path)
        .acting_as(&user)
        .json(json!({"action":"evict"}))
        .await
        .assert_ok()
        .assert_json_path("state", "removing");
    app.get(&path).acting_as(&user).await.assert_status(503);
    app.post(&status_path)
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("state", "removing");
    assert_eq!(spool.reconcile_download_cache_removals().await?, 1);
    app.post(&status_path).acting_as(&user).await.assert_status(202);
    app.patch(&status_path)
        .acting_as(&user)
        .json(json!({"action":"cancel"}))
        .await
        .assert_ok()
        .assert_json_path("state", "removing");
    assert_eq!(spool.reconcile_download_cache_removals().await?, 1);
    app.assert_database_count("download_cache", 0).await;
    app.assert_database_count("files", 2).await;
    Ok(())
}

/// Fail one read after an already committed cache chunk; the wire transport is
/// still the real local TCP simulator for all other requests.
struct InterruptRead<'a> {
    inner: &'a Simulator,
    fault: std::sync::atomic::AtomicBool,
    corrupt: bool,
}
impl publication::PublicationTransport for InterruptRead<'_> {
    type Location = i32;
    fn scope(&self) -> &str {
        publication::PublicationTransport::scope(self.inner)
    }
    async fn preflight(&self) -> laravel::Result<()> {
        panic!("read-only test transport cannot preflight publication")
    }
    async fn publish(&self, _: &publication::PublishRequest) -> laravel::Result<i32> {
        panic!("remote cache must not publish")
    }
    async fn inspect(&self, id: i32) -> laravel::Result<publication::RemoteDocument<i32>> {
        publication::PublicationTransport::inspect(self.inner, id).await
    }
    async fn read_chunk(&self, id: &i32, offset: i64) -> laravel::Result<Vec<u8>> {
        if offset == PART as i64 && self.fault.swap(false, std::sync::atomic::Ordering::SeqCst) {
            if self.corrupt {
                let mut bytes = publication::PublicationTransport::read_chunk(self.inner, id, offset).await?;
                bytes[0] ^= 1;
                return Ok(bytes);
            }
            return Err(std::io::Error::other("test transient read interruption").into());
        }
        publication::PublicationTransport::read_chunk(self.inner, id, offset).await
    }
}

#[laravel::test]
async fn remote_cache_resume_and_uncommitted_tail(_app: Application) -> laravel::Result<()> {
    use app::domains::transfers::durable::spool::CacheTick;
    let (root, spool, b) = fixture(2 * PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::from_millis(5), Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, b).await?;
    let id = b.transfer.get();
    durable::request_spool_cleanup(b.user_id, b.transfer).await?;
    let cleanup = durable::acquire_cleanup(b.user_id, b.transfer, "remote-cache-cleanup", 60).await?;
    spool.cleanup(&cleanup).await?;
    assert_eq!(spool.request_cache(b.user_id, id).await?.state, "queued");
    assert!(spool.request_cache(b.user_id + 1, id).await.is_err());
    let transport = InterruptRead {
        inner: &sim,
        fault: std::sync::atomic::AtomicBool::new(true),
        corrupt: false,
    };
    let sent_before = sim.transmitted_bytes();
    let key = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id}")
        .scalar::<String>()
        .await?
        .unwrap();
    {
        let lock = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(root.path().join(format!("{key}.lock")))?;
        rustix::fs::flock(&lock, rustix::fs::FlockOperation::LockExclusive)?;
        assert_eq!(spool.fill_cache(&transport, b).await?, CacheTick::Idle);
        assert_eq!(sim.transmitted_bytes(), sent_before);
        assert_eq!(spool.cache_status(b.user_id, id).await?.confirmed_bytes, "0");
    }

    assert_eq!(spool.fill_cache(&transport, b).await?, CacheTick::Progress);
    assert_eq!(
        spool.cache_status(b.user_id, id).await?.confirmed_bytes,
        PART.to_string()
    );
    assert!(spool.verified_source(b.user_id, id).await.is_err());
    assert_eq!(spool.fill_cache(&transport, b).await?, CacheTick::RetryWaiting);
    assert_eq!(spool.fill_cache(&transport, b).await?, CacheTick::Idle);
    assert!(
        provider::next_download(b.user_id, b.session_id, b.dc_id)
            .await?
            .is_none()
    );
    // Simulate file sync before cursor commit. A restart must truncate the tail.

    let path = root.path().join(format!("{key}.cache"));
    {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new().append(true).open(&path)?;
        f.write_all(b"uncommitted")?;
        f.sync_all()?;
    }
    db::query!("UPDATE download_cache SET retry_at=clock_timestamp()-interval '1 second' WHERE object_id={id}")
        .update()
        .await?;
    drop(spool);
    let limit = ByteCount::new(64 * 1024 * 1024)?;
    let spool = Spool::open(root.path(), limit, limit, ByteCount::ZERO)?;
    assert_eq!(spool.fill_cache(&transport, b).await?, CacheTick::Progress);
    assert_eq!(spool.fill_cache(&transport, b).await?, CacheTick::Ready);
    assert_eq!(sim.transmitted_bytes() - sent_before, (2 * PART + 17) as u64);
    assert_eq!(std::fs::metadata(path)?.len(), (2 * PART + 17) as u64);
    let source = spool.verified_source(b.user_id, id).await?;
    let mut offset = 0;
    while offset < source.size {
        let bytes = source.read_next(offset, source.size).await?;
        assert_eq!(bytes, payload(offset as usize, offset as usize + bytes.len()));
        offset += bytes.len() as u64;
    }
    assert_eq!(sim.publishes(), 1);
    Ok(())
}

#[laravel::test]
async fn remote_cache_corrupt_part_never_becomes_ready(_app: Application) -> laravel::Result<()> {
    use app::domains::transfers::durable::spool::CacheTick;
    let (_root, spool, b) = fixture(2 * PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::from_millis(5), Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, b).await?;
    let id = b.transfer.get();
    durable::request_spool_cleanup(b.user_id, b.transfer).await?;
    let cleanup = durable::acquire_cleanup(b.user_id, b.transfer, "remote-cache-cleanup", 60).await?;
    spool.cleanup(&cleanup).await?;
    spool.request_cache(b.user_id, id).await?;
    let transport = InterruptRead {
        inner: &sim,
        fault: std::sync::atomic::AtomicBool::new(true),
        corrupt: true,
    };
    assert_eq!(spool.fill_cache(&transport, b).await?, CacheTick::Progress);
    assert_eq!(spool.fill_cache(&transport, b).await?, CacheTick::Failed);
    assert_eq!(
        spool.cache_status(b.user_id, id).await?.confirmed_bytes,
        PART.to_string()
    );
    assert!(spool.verified_source(b.user_id, id).await.is_err());
    assert_eq!(spool.fill_cache(&sim, b).await?, CacheTick::Idle);
    assert_eq!(sim.publishes(), 1);
    Ok(())
}

#[laravel::test]
async fn cache_and_upload_share_the_same_reserved_budget(_app: Application) -> laravel::Result<()> {
    let (_root, spool, b) = fixture(PART, 2).await?;
    let sim = Simulator::start(b, Duration::from_millis(5), Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, b).await?;
    let id = b.transfer.get();
    durable::request_spool_cleanup(b.user_id, b.transfer).await?;
    let lease = durable::acquire_cleanup(b.user_id, b.transfer, "budget-test", 60).await?;
    spool.cleanup(&lease).await?;
    // Reserve all remaining logical capacity, without allocating a large file.
    let reserve = spool
        .reserve(
            b.user_id,
            FileSize::new((64 * 1024 * 1024) as u64)?,
            nz(PART as u32),
            nz(4000),
            nz(2),
        )
        .await?;
    assert!(spool.request_cache(b.user_id, id).await.is_err());
    assert_eq!(spool.cache_status(b.user_id, id).await?.state, "missing");
    durable::request_cancellation(b.user_id, reserve).await?;
    let settle = durable::acquire_finalization(b.user_id, reserve, "budget-settle", 60).await?;
    durable::settle_cancellation(&settle).await?;
    durable::request_spool_cleanup(b.user_id, reserve).await?;
    let cleanup = durable::acquire_cleanup(b.user_id, reserve, "budget-clean", 60).await?;
    spool.cleanup(&cleanup).await?;
    spool.request_cache(b.user_id, id).await?;
    assert!(
        spool
            .reserve(
                b.user_id,
                FileSize::new((64 * 1024 * 1024) as u64)?,
                nz(PART as u32),
                nz(4000),
                nz(2)
            )
            .await
            .is_err()
    );
    Ok(())
}

#[laravel::test]
async fn cache_pause_resume_parallel_and_lru(app: Application) -> laravel::Result<()> {
    use app::domains::transfers::durable::spool::{CacheAction, CacheTick};
    let (root, spool, b) = fixture(4 * PART + 17, 4).await?;
    let sim = Simulator::start(b, Duration::from_millis(5), Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 4).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, b).await?;
    let owner = b.user_id;
    let id = b.transfer.get();
    durable::request_spool_cleanup(owner, b.transfer).await?;
    let cleanup = durable::acquire_cleanup(owner, b.transfer, "cache-lifecycle", 60).await?;
    spool.cleanup(&cleanup).await?;
    spool.request_cache(owner, id).await?;
    assert_eq!(spool.fill_cache(&sim, b).await?, CacheTick::Progress);
    let user = User::query().filter(User::id.eq(owner as u64)).first_or_fail().await?;
    let other = User::factory().create().await?;
    app.get("/transfers/status")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("downloads.0.concurrency.configured", 1)
        .assert_json_path("downloads.0.concurrency.effective", 1)
        .assert_json_path("downloads.0.concurrency.phase", "drained")
        .assert_json_path("downloads.0.concurrency.committed_bytes", PART as u64);
    app.get("/transfers/status")
        .acting_as(&other)
        .await
        .assert_ok()
        .assert_json_count_at("downloads", 0);
    assert_eq!(
        spool.control_cache(owner, id, CacheAction::Pause).await?.state,
        "paused"
    );
    assert_eq!(spool.fill_cache_parallel(&sim, b, 4).await?, CacheTick::Idle);
    assert!(provider::next_download(owner, b.session_id, b.dc_id).await?.is_none());
    assert_eq!(
        spool
            .control_cache(owner, id, CacheAction::Resume)
            .await?
            .confirmed_bytes,
        PART.to_string()
    );
    let transport = ReadConcurrency {
        inner: &sim,
        active: std::sync::atomic::AtomicUsize::new(0),
        peak: std::sync::atomic::AtomicUsize::new(0),
    };
    assert!(spool.fill_cache_parallel(&transport, b, 5).await.is_err());
    let before = sim.transmitted_bytes();
    assert_eq!(spool.fill_cache_parallel(&transport, b, 4).await?, CacheTick::Ready);
    assert_eq!(transport.peak.load(std::sync::atomic::Ordering::SeqCst), 4);
    assert_eq!(sim.transmitted_bytes() - before, (3 * PART + 17) as u64);
    app.get("/transfers/status")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("downloads.0.concurrency.configured", 4)
        .assert_json_path("downloads.0.concurrency.effective", 4)
        .assert_json_path("downloads.0.concurrency.committed_bytes", (3 * PART + 17) as u64);
    db::query!(
        "UPDATE download_cache SET concurrency_observed_at=clock_timestamp()-interval '61 seconds' WHERE object_id={id}"
    )
    .update()
    .await?;
    app.get("/transfers/status")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("downloads.0.concurrency", serde_json::Value::Null);
    let source = spool.verified_source(owner, id).await?;
    assert!(spool.control_cache(owner, id, CacheAction::Evict).await.is_err());
    db::query!("UPDATE download_cache SET last_access_at=clock_timestamp()-interval '25 hours' WHERE object_id={id}")
        .update()
        .await?;
    assert_eq!(spool.prune_download_cache().await?, 0);
    drop(source);
    // A successful open refreshes the LRU timestamp.
    drop(spool.verified_source(owner, id).await?);
    assert_eq!(spool.prune_download_cache().await?, 0);
    db::query!("UPDATE download_cache SET last_access_at=clock_timestamp()-interval '25 hours' WHERE object_id={id}")
        .update()
        .await?;
    assert_eq!(spool.prune_download_cache().await?, 1);
    assert_eq!(spool.cache_status(owner, id).await?.state, "missing");
    assert!(spool.verified_source(owner, id).await.is_err());
    let key = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id}")
        .scalar::<String>()
        .await?
        .unwrap();
    assert!(!root.path().join(format!("{key}.cache")).exists());
    assert!(root.path().join(format!("{key}.lock")).exists());
    // Rehydrate again, then cancel a partial paused cache.
    spool.request_cache(owner, id).await?;
    assert_eq!(spool.fill_cache(&sim, b).await?, CacheTick::Progress);
    spool.control_cache(owner, id, CacheAction::Pause).await?;
    assert!(spool.control_cache(owner + 1, id, CacheAction::Cancel).await.is_err());
    assert_eq!(
        spool.control_cache(owner, id, CacheAction::Cancel).await?.state,
        "removing"
    );
    assert_eq!(spool.reconcile_download_cache_removals().await?, 1);
    assert!(!root.path().join(format!("{key}.cache")).exists());
    assert_eq!(sim.publishes(), 1);
    assert_eq!(durable::read_finalization(owner, b.transfer).await?.state, "completed");
    Ok(())
}

struct ReadConcurrency<'a> {
    inner: &'a Simulator,
    active: std::sync::atomic::AtomicUsize,
    peak: std::sync::atomic::AtomicUsize,
}
impl publication::PublicationTransport for ReadConcurrency<'_> {
    type Location = i32;
    fn scope(&self) -> &str {
        publication::PublicationTransport::scope(self.inner)
    }
    async fn preflight(&self) -> laravel::Result<()> {
        panic!("read-only test transport cannot preflight publication")
    }
    async fn publish(&self, _: &publication::PublishRequest) -> laravel::Result<i32> {
        panic!("cache cannot publish")
    }
    async fn inspect(&self, id: i32) -> laravel::Result<publication::RemoteDocument<i32>> {
        publication::PublicationTransport::inspect(self.inner, id).await
    }
    async fn read_chunk(&self, id: &i32, offset: i64) -> laravel::Result<Vec<u8>> {
        use std::sync::atomic::Ordering::SeqCst;
        let active = self.active.fetch_add(1, SeqCst) + 1;
        self.peak.fetch_max(active, SeqCst);
        // Deliberately reverse completion order for the first four offsets.
        tokio::time::sleep(Duration::from_millis(5 * (5 - (offset as u64 / PART as u64).min(4)))).await;
        let result = publication::PublicationTransport::read_chunk(self.inner, id, offset).await;
        self.active.fetch_sub(1, SeqCst);
        result
    }
}

#[laravel::test]
async fn parallel_cache_retry_commits_only_contiguous_prefix(_app: Application) -> laravel::Result<()> {
    use app::domains::transfers::durable::spool::{CacheAction, CacheTick};
    let (_root, spool, b) = fixture(3 * PART + 17, 4).await?;
    let sim = Simulator::start(b, Duration::from_millis(5), Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 4).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, b).await?;
    let id = b.transfer.get();
    let owner = b.user_id;
    durable::request_spool_cleanup(owner, b.transfer).await?;
    let cleanup = durable::acquire_cleanup(owner, b.transfer, "cache-parallel-retry", 60).await?;
    spool.cleanup(&cleanup).await?;
    spool.request_cache(owner, id).await?;
    let transport = InterruptRead {
        inner: &sim,
        fault: std::sync::atomic::AtomicBool::new(true),
        corrupt: false,
    };
    assert_eq!(
        spool.fill_cache_parallel(&transport, b, 4).await?,
        CacheTick::RetryWaiting
    );
    assert_eq!(spool.cache_status(owner, id).await?.confirmed_bytes, PART.to_string());
    assert!(spool.control_cache(owner, id, CacheAction::Pause).await.is_err());
    assert!(spool.control_cache(owner, id, CacheAction::Cancel).await.is_err());
    db::query!("UPDATE download_cache SET retry_at=clock_timestamp()-interval '1 second' WHERE object_id={id}")
        .update()
        .await?;
    assert_eq!(
        spool.control_cache(owner, id, CacheAction::Pause).await?.state,
        "paused"
    );
    spool.control_cache(owner, id, CacheAction::Resume).await?;
    assert_eq!(spool.fill_cache_parallel(&sim, b, 4).await?, CacheTick::Ready);
    let source = spool.verified_source(owner, id).await?;
    let mut offset = 0;
    while offset < source.size {
        let bytes = source.read_next(offset, source.size).await?;
        assert_eq!(bytes, payload(offset as usize, offset as usize + bytes.len()));
        offset += bytes.len() as u64;
    }
    Ok(())
}

/// Requests cancellation inside the read future while the fill owns the
/// stable file lock. The RPC still settles; no new batch may start.
struct CancelDuringRead<'a> {
    inner: &'a Simulator,
    spool: &'a Spool,
    binding: provider::UploadBinding,
    fail: bool,
}
impl publication::PublicationTransport for CancelDuringRead<'_> {
    type Location = i32;
    fn scope(&self) -> &str {
        publication::PublicationTransport::scope(self.inner)
    }
    async fn preflight(&self) -> laravel::Result<()> {
        panic!("read-only test transport cannot preflight publication")
    }
    async fn publish(&self, _: &publication::PublishRequest) -> laravel::Result<i32> {
        panic!("cache cannot publish")
    }
    async fn inspect(&self, id: i32) -> laravel::Result<publication::RemoteDocument<i32>> {
        publication::PublicationTransport::inspect(self.inner, id).await
    }
    async fn read_chunk(&self, id: &i32, offset: i64) -> laravel::Result<Vec<u8>> {
        use app::domains::transfers::durable::spool::CacheAction;
        let b = self.binding;
        if offset == PART as i64 {
            assert_eq!(
                self.spool
                    .control_cache(b.user_id, b.transfer.get(), CacheAction::Cancel)
                    .await?
                    .state,
                "removing"
            );
            assert_eq!(self.spool.reconcile_download_cache_removals().await?, 0);
            if self.fail {
                return Err(app::domains::telegram::provider::ProviderError::Unavailable.into());
            }
        }
        publication::PublicationTransport::read_chunk(self.inner, id, offset).await
    }
}

#[laravel::test]
async fn active_cache_cancel_and_removal_recovery(_app: Application) -> laravel::Result<()> {
    use app::domains::transfers::durable::spool::{CacheAction, CacheTick};
    let (root, spool, b) = fixture(3 * PART + 17, 4).await?;
    let sim = Simulator::start(b, Duration::from_millis(5), Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 4).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, b).await?;
    let id = b.transfer.get();
    let user = b.user_id;
    durable::request_spool_cleanup(user, b.transfer).await?;
    let lease = durable::acquire_cleanup(user, b.transfer, "cache-active-cancel", 60).await?;
    spool.cleanup(&lease).await?;
    let key = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id}")
        .scalar::<String>()
        .await?
        .unwrap();
    let path = root.path().join(format!("{key}.cache"));
    spool.request_cache(user, id).await?;
    assert_eq!(spool.fill_cache(&sim, b).await?, CacheTick::Progress);
    let cancel = CancelDuringRead {
        inner: &sim,
        spool: &spool,
        binding: b,
        fail: false,
    };
    assert_eq!(spool.fill_cache_parallel(&cancel, b, 3).await?, CacheTick::Idle);
    let status = spool.cache_status(user, id).await?;
    assert_eq!(status.state, "removing");
    assert_eq!(status.confirmed_bytes, PART.to_string());
    assert!(provider::next_download(user, b.session_id, b.dc_id).await?.is_none());
    assert!(spool.verified_source(user, id).await.is_err());
    assert!(spool.control_cache(user, id, CacheAction::Resume).await.is_err());
    assert_eq!(spool.request_cache(user, id).await?.state, "removing");
    // Simulate process death after unlink but before releasing the DB reservation.
    std::fs::remove_file(&path)?;
    assert_eq!(spool.reconcile_download_cache_removals().await?, 1);
    assert_eq!(spool.reconcile_download_cache_removals().await?, 0);
    assert_eq!(spool.cache_status(user, id).await?.state, "missing");
    assert!(root.path().join(format!("{key}.lock")).exists());
    // A failed in-flight RPC must retain its account pacing deadline.
    spool.request_cache(user, id).await?;
    assert_eq!(spool.fill_cache(&sim, b).await?, CacheTick::Progress);
    let cancel = CancelDuringRead {
        inner: &sim,
        spool: &spool,
        binding: b,
        fail: true,
    };
    assert_eq!(spool.fill_cache_parallel(&cancel, b, 3).await?, CacheTick::RetryWaiting);
    assert_eq!(spool.cache_status(user, id).await?.state, "removing");
    assert_eq!(spool.reconcile_download_cache_removals().await?, 0);
    db::query!("UPDATE download_cache SET retry_at=clock_timestamp()-interval '1 second' WHERE object_id={id}")
        .update()
        .await?;
    assert_eq!(spool.reconcile_download_cache_removals().await?, 1);
    assert_eq!(spool.cache_status(user, id).await?.state, "missing");
    assert!(!path.exists());

    // A ready-cache eviction is also an intent, not an unlink inside HTTP's
    // transaction. A missing physical file can be reconciled idempotently.
    spool.request_cache(user, id).await?;
    assert_eq!(spool.fill_cache_parallel(&sim, b, 4).await?, CacheTick::Ready);
    assert_eq!(
        spool.control_cache(user, id, CacheAction::Evict).await?.state,
        "removing"
    );
    assert!(path.exists());
    assert!(spool.verified_source(user, id).await.is_err());
    std::fs::remove_file(&path)?;
    assert_eq!(spool.reconcile_download_cache_removals().await?, 1);
    assert_eq!(spool.cache_status(user, id).await?.state, "missing");
    assert_eq!(sim.publishes(), 1);
    Ok(())
}

struct RateLimitedRead<'a> {
    inner: &'a Simulator,
}
impl publication::PublicationTransport for RateLimitedRead<'_> {
    type Location = i32;
    fn scope(&self) -> &str {
        publication::PublicationTransport::scope(self.inner)
    }
    async fn preflight(&self) -> laravel::Result<()> {
        panic!("read-only test transport cannot preflight publication")
    }
    async fn publish(&self, _: &publication::PublishRequest) -> laravel::Result<i32> {
        panic!("read-only")
    }
    async fn inspect(&self, id: i32) -> laravel::Result<publication::RemoteDocument<i32>> {
        publication::PublicationTransport::inspect(self.inner, id).await
    }
    async fn read_chunk(&self, id: &i32, offset: i64) -> laravel::Result<Vec<u8>> {
        match offset as usize {
            PART => Err(publication::RemoteReadError::RateLimited(120).into()),
            x if x == 2 * PART => Err(publication::RemoteReadError::RateLimited(180).into()),
            _ => publication::PublicationTransport::read_chunk(self.inner, id, offset).await,
        }
    }
}

#[laravel::test]
async fn cache_flood_wait_preserves_longest_deadline_and_retry_budget(_app: Application) -> laravel::Result<()> {
    use app::domains::transfers::durable::spool::{CacheAction, CacheTick};
    let (_root, spool, b) = fixture(3 * PART + 17, 4).await?;
    let sim = Simulator::start(b, Duration::from_millis(5), Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 4).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, b).await?;
    let id = b.transfer.get();
    let user = b.user_id;
    durable::request_spool_cleanup(user, b.transfer).await?;
    let lease = durable::acquire_cleanup(user, b.transfer, "cache-flood-wait", 60).await?;
    spool.cleanup(&lease).await?;
    spool.request_cache(user, id).await?;
    let limited = RateLimitedRead { inner: &sim };
    db::query!("UPDATE download_cache SET failures=4 WHERE object_id={id}")
        .update()
        .await?;
    assert_eq!(
        spool.fill_cache_parallel(&limited, b, 4).await?,
        CacheTick::RetryWaiting
    );
    let status = spool.cache_status(user, id).await?;
    assert_eq!(status.state, "retry_waiting");
    assert_eq!(status.confirmed_bytes, "0");
    let row=db::query!("SELECT failures,retry_at>=clock_timestamp()+interval '175 seconds' AS full_wait FROM download_cache WHERE object_id={id}").select_one().await?.unwrap();
    assert_eq!(row.try_get::<i32>("failures")?, 5);
    assert!(row.try_get::<bool>("full_wait")?);
    assert!(provider::next_download(user, b.session_id, b.dc_id).await?.is_none());
    assert!(spool.control_cache(user, id, CacheAction::Cancel).await.is_err());
    assert_eq!(spool.fill_cache_parallel(&sim, b, 4).await?, CacheTick::Idle);
    let session = b.session_id;
    assert_eq!(
        db::query!(
            "SELECT flood_until>=clock_timestamp()+interval '175 seconds' FROM telegram_sessions WHERE id={session}"
        )
        .scalar::<bool>()
        .await?,
        Some(true)
    );
    db::query!("UPDATE telegram_sessions SET flood_until=clock_timestamp()-interval '1 second' WHERE id={session}")
        .update()
        .await?;
    db::query!("UPDATE download_cache SET retry_at=clock_timestamp()-interval '1 second' WHERE object_id={id}")
        .update()
        .await?;
    let before = sim.transmitted_bytes();
    assert_eq!(spool.fill_cache_parallel(&sim, b, 4).await?, CacheTick::Failed);
    assert_eq!(sim.transmitted_bytes(), before);
    assert_eq!(spool.cache_status(user, id).await?.state, "failed");
    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn qos_fair_account_dispatch_and_reserved_http_range(app: Application) -> laravel::Result<()> {
    use app::{
        config::SpoolStorage,
        domains::transfers::qos::{DispatchOrder, WorkClass},
    };
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id).unwrap();
    let session = registry::create(owner, ConnectionKind::Personal).await?;
    db::query!("UPDATE telegram_sessions SET state='authorized',telegram_account_id=123456789,verified_home_dc=2,encrypted_snapshot='simulated-test-only' WHERE id={session}").update().await?;
    let spool = app.config().section::<SpoolStorage>().open()?;
    async fn queued(spool: &Spool, owner: i64, session: i64) -> laravel::Result<provider::UploadBinding> {
        let size = PART + 17;
        let (public_id, _) = spool
            .reserve_tus(
                owner,
                FileSize::new(size as u64)?,
                nz(PART as u32),
                nz(4000),
                nz(2),
                TusReservationOptions {
                    metadata: String::new(),
                    ttl_seconds: 3600,
                },
            )
            .await?;
        let id = durable::tus_info(owner, &public_id).await?.id;
        let b = provider::bind(owner, id, session).await?;
        append(spool, b, 0, PART).await?;
        append(spool, b, PART, size).await?;
        Ok(b)
    }
    let a = queued(&spool, owner, session).await?;
    let sim_a = Simulator::start(a, Duration::from_millis(5), Fault::None).await?;
    assert_eq!(forward(&spool, &sim_a, a, 2).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim_a, a).await?;
    durable::request_spool_cleanup(owner, a.transfer).await?;
    let lease = durable::acquire_cleanup(owner, a.transfer, "qos", 60).await?;
    spool.cleanup(&lease).await?;
    spool.request_cache(owner, a.transfer.get()).await?;

    let b = queued(&spool, owner, session).await?;
    let sim_b = Simulator::start(b, Duration::from_millis(5), Fault::None).await?;
    let c = queued(&spool, owner, session).await?;
    let sim_c = Simulator::start(c, Duration::from_millis(5), Fault::None).await?;
    assert_eq!(forward(&spool, &sim_c, c, 2).await?, TickOutcome::ReadyToPublish);

    let mut order = DispatchOrder::default();
    let mut seen = Vec::new();
    for _ in 0..6 {
        let (slot, class, binding) = provider::next_scheduled(owner, session, 2, &order, true, true, true)
            .await?
            .unwrap();
        assert_eq!(
            binding,
            match class {
                WorkClass::Download => a,
                WorkClass::Upload => b,
                WorkClass::Publish => c,
            }
        );
        seen.push(class);
        order.dispatched(slot);
    }
    assert_eq!(
        seen,
        vec![
            WorkClass::Download,
            WorkClass::Upload,
            WorkClass::Download,
            WorkClass::Publish,
            WorkClass::Download,
            WorkClass::Upload
        ]
    );
    let (_, class, binding) = provider::next_scheduled(owner, session, 2, &order, true, true, false)
        .await?
        .unwrap();
    assert_eq!((class, binding), (WorkClass::Publish, c));
    assert!(
        provider::next_scheduled(owner, session, 2, &order, true, false, false)
            .await?
            .is_none()
    );

    let (slot, class, binding) = provider::next_scheduled(owner, session, 2, &order, true, true, true)
        .await?
        .unwrap();
    assert_eq!((class, binding), (WorkClass::Download, a));
    assert_eq!(
        spool.fill_cache(&sim_a, a).await?,
        app::domains::transfers::durable::spool::CacheTick::Progress
    );
    order.dispatched(slot);
    let (slot, class, binding) = provider::next_scheduled(owner, session, 2, &order, true, true, true)
        .await?
        .unwrap();
    assert_eq!((class, binding), (WorkClass::Upload, b));
    assert_eq!(
        pipeline::tick(&spool, &sim_b, owner, b.transfer, "qos-upload", nz(1))
            .await?
            .outcome,
        TickOutcome::Progress
    );
    order.dispatched(slot);
    let (slot, class, binding) = provider::next_scheduled(owner, session, 2, &order, true, true, true)
        .await?
        .unwrap();
    assert_eq!((class, binding), (WorkClass::Download, a));
    assert_eq!(
        spool.fill_cache(&sim_a, a).await?,
        app::domains::transfers::durable::spool::CacheTick::Ready
    );
    order.dispatched(slot);
    let (slot, class, binding) = provider::next_scheduled(owner, session, 2, &order, true, true, true)
        .await?
        .unwrap();
    assert_eq!((class, binding), (WorkClass::Publish, c));
    publication::publish_and_verify(&spool, &sim_c, c).await?;
    order.dispatched(slot);
    assert_eq!(forward(&spool, &sim_b, b, 1).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim_b, b).await?;

    // A held bulk stream must not consume this owner's reserved short-range lane.
    let held = spool.verified_source(owner, a.transfer.get()).await?;
    let object = b.transfer.get();
    let file = db::query!("SELECT id FROM files WHERE object_id={object} AND user_id={owner}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let path = format!("/files/{file}/download");
    app.get(&path).acting_as(&user).await.assert_status(503);
    // The framework test response exposes lossy UTF-8 text, so choose a
    // valid ASCII slice for the HTTP assertion; full binary hashes are
    // independently checked during destination verification.
    let response = app.get(&path).acting_as(&user).header("range", "bytes=0-4").await;
    response
        .assert_status(206)
        .assert_header("content-range", &format!("bytes 0-4/{}", PART + 17));
    assert_eq!(response.text().as_bytes(), payload(0, 5));
    // Open-ended ranges and large ranges cannot borrow the reserved lane.
    app.get(&path)
        .acting_as(&user)
        .header("range", "bytes=0-")
        .await
        .assert_status(503);
    drop(held);
    app.get(&path).acting_as(&user).await.assert_ok();
    assert_eq!(sim_a.publishes(), 1);
    assert_eq!(sim_b.publishes(), 1);
    assert_eq!(sim_c.publishes(), 1);
    Ok(())
}

/// Test-only transport relay: the local simulator speaks its own framed RPC
/// protocol, not MTProto. Holding a gate lets us replace the route during a
/// real in-flight part batch without relying on network timing.
struct ProxyTestRelay {
    address: std::net::SocketAddr,
    accepted: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    gate: std::sync::Arc<tokio::sync::Semaphore>,
    task: tokio::task::JoinHandle<()>,
}
impl ProxyTestRelay {
    async fn start(destination: std::net::SocketAddr, held: bool) -> std::io::Result<Self> {
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
        let address = listener.local_addr()?;
        let accepted = Arc::new(AtomicUsize::new(0));
        let gate = Arc::new(tokio::sync::Semaphore::new(if held { 0 } else { 8 }));
        let count = accepted.clone();
        let permits = gate.clone();
        let task = tokio::spawn(async move {
            let mut clients = tokio::task::JoinSet::new();
            loop {
                tokio::select! {
                    conn=listener.accept()=>{
                        let Ok((mut incoming,_))=conn else {break;};
                        count.fetch_add(1,Ordering::SeqCst);
                        let permits=permits.clone();
                        clients.spawn(async move {
                            let _permit=permits.acquire().await.map_err(std::io::Error::other)?;
                            let mut outgoing=tokio::net::TcpStream::connect(destination).await?;
                            tokio::io::copy_bidirectional(&mut incoming,&mut outgoing).await
                        });
                    }
                    _=clients.join_next(),if !clients.is_empty()=>{}
                }
            }
        });
        Ok(Self {
            address,
            accepted,
            gate,
            task,
        })
    }
    fn count(&self) -> usize {
        self.accepted.load(std::sync::atomic::Ordering::SeqCst)
    }
    async fn wait_for_connections(&self, n: usize) {
        tokio::time::timeout(Duration::from_secs(5), async {
            while self.count() < n {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("relay accepted current batch");
    }
}
impl Drop for ProxyTestRelay {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn replace_proxy_fixture(path: &std::path::Path, address: std::net::SocketAddr) -> std::io::Result<()> {
    use std::io::Write;
    let parent = path.parent().unwrap();
    let mut next = tempfile::NamedTempFile::new_in(parent)?;
    next.as_file().set_permissions(std::fs::Permissions::from_mode(0o600))?;
    writeln!(next, "socks5://{address}")?;
    next.as_file().sync_all()?;
    next.persist(path)?;
    Ok(())
}

async fn switch_proxy_fixture(fault: Fault) -> laravel::Result<()> {
    use app::domains::networking::proxy::ProxyFile;
    use simulator::SimulatorClient;
    let (_root, spool, b) = fixture(4 * PART, 2).await?;
    let sim = Simulator::start(b, Duration::from_millis(5), fault).await?;
    let old = ProxyTestRelay::start(sim.address(), true).await?;
    let new = ProxyTestRelay::start(sim.address(), false).await?;
    let private = tempfile::tempdir()?;
    std::fs::set_permissions(private.path(), std::fs::Permissions::from_mode(0o700))?;
    let path = private.path().join("proxy");
    replace_proxy_fixture(&path, old.address)?;
    let control = ProxyFile::open(&path)?;
    let first = control.read()?;
    let client = |r: &app::domains::networking::proxy::ProxyRoute| {
        SimulatorClient::new(r.as_str().strip_prefix("socks5://").unwrap().parse().unwrap(), b)
    };
    let first_client = client(&first)?;
    let (report, change) = tokio::join!(
        pipeline::tick(&spool, &first_client, b.user_id, b.transfer, "proxy-old", nz(2)),
        async {
            old.wait_for_connections(2).await;
            assert_eq!(sim.sends(), 0);
            replace_proxy_fixture(&path, new.address)?;
            assert!(control.read().unwrap() != first);
            assert_eq!(new.count(), 0);
            old.gate.add_permits(2);
            Ok::<(), std::io::Error>(())
        }
    );
    change?;
    let report = report?;
    assert_eq!(old.count(), 2);
    assert_eq!(new.count(), 0);
    if fault == Fault::LostPartAck {
        assert_eq!(report.outcome, TickOutcome::ReviewRequired);
        assert_eq!(durable::read_finalization(b.user_id, b.transfer).await?.state, "paused");
        assert!(provider::next_ready(b.user_id, b.session_id, b.dc_id).await?.is_none());
        assert_eq!(sim.sends(), 2);
        assert_eq!(sim.publishes(), 0);
        return Ok(());
    }
    assert_eq!(report.outcome, TickOutcome::Progress);
    assert_eq!(report.progress.confirmed.get(), (2 * PART) as u64);
    let id = b.transfer.get();
    let provider_id = db::query!("SELECT provider_upload_id FROM upload_transfers WHERE id={id}")
        .scalar::<String>()
        .await?
        .unwrap();
    assert_eq!(provider::next_ready(b.user_id, b.session_id, b.dc_id).await?, Some(b));
    let second = client(&control.read()?)?;
    let resumed = pipeline::tick(&spool, &second, b.user_id, b.transfer, "proxy-new", nz(2)).await?;
    assert_eq!(resumed.outcome, TickOutcome::ReadyToPublish);
    assert_eq!(resumed.progress.generation, report.progress.generation);
    assert_eq!(old.count(), 2);
    assert_eq!(new.count(), 2);
    assert_eq!(sim.sends(), 4);
    assert_eq!(
        db::query!("SELECT provider_upload_id FROM upload_transfers WHERE id={id}")
            .scalar::<String>()
            .await?,
        Some(provider_id)
    );
    let mut parts = sim.acknowledged_order();
    parts.sort_unstable();
    assert_eq!(parts, vec![0, 1, 2, 3]);
    publication::publish_and_verify(&spool, &sim, b).await?;
    assert_eq!(sim.publishes(), 1);
    assert_eq!(
        durable::read_finalization(b.user_id, b.transfer).await?.state,
        "completed"
    );
    Ok(())
}

#[laravel::test]
async fn proxy_switch_mid_batch_preserves_generation_and_acknowledgements(_app: Application) -> laravel::Result<()> {
    switch_proxy_fixture(Fault::None).await
}
#[laravel::test]
async fn proxy_switch_with_uncertain_ack_does_not_replay(_app: Application) -> laravel::Result<()> {
    switch_proxy_fixture(Fault::LostPartAck).await
}

#[laravel::test]
async fn retirement_requires_verified_success_and_waits_for_active_reader(_app: Application) -> laravel::Result<()> {
    let (root, spool, b) = fixture(PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::from_millis(5), Fault::None).await?;
    assert!(spool.request_verified_retirement(b.user_id, b.transfer).await.is_err());
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    assert!(spool.request_verified_retirement(b.user_id, b.transfer).await.is_err());
    publication::publish_and_verify(&spool, &sim, b).await?;
    assert_eq!(spool.retire_spools().await?.cleaned, 0);
    let id = b.transfer.get();
    let key = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id}")
        .scalar::<String>()
        .await?
        .unwrap();
    let path = root.path().join(format!("{key}.data"));
    let held = spool.verified_source(b.user_id, id).await?;
    assert!(
        spool
            .request_verified_retirement(b.user_id + 1, b.transfer)
            .await
            .is_err()
    );
    spool.request_verified_retirement(b.user_id, b.transfer).await?;
    assert_eq!(spool.retire_spools().await?.deferred, 1);
    assert!(path.exists());
    assert_eq!(held.read_next(0, 5).await?, payload(0, 5));
    drop(held);
    db::query!("UPDATE upload_transfers SET lease_expires_at=clock_timestamp()-interval '1 second' WHERE id={id}")
        .update()
        .await?;
    assert_eq!(spool.retire_spools().await?.cleaned, 1);
    assert!(!path.exists());
    assert_eq!(spool.cache_status(b.user_id, id).await?.state, "missing");
    assert_eq!(spool.request_cache(b.user_id, id).await?.state, "queued");
    assert_eq!(
        spool.fill_cache(&sim, b).await?,
        app::domains::transfers::durable::spool::CacheTick::Progress
    );
    assert_eq!(
        spool.fill_cache(&sim, b).await?,
        app::domains::transfers::durable::spool::CacheTick::Ready
    );
    assert_eq!(
        spool.verified_source(b.user_id, id).await?.read_next(0, 5).await?,
        payload(0, 5)
    );
    assert_eq!(sim.publishes(), 1);
    Ok(())
}

#[laravel::test]
async fn bulk_mixed_catalog_operations_copy_verified_objects_without_republishing(
    app: Application,
) -> laravel::Result<()> {
    use app::domains::catalog::{Edit, copy_file, create_directory, edit_file};
    use serde_json::json;
    let (_root, spool, b) = fixture(PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::from_millis(5), Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, b).await?;
    let owner = b.user_id;
    let user = User::query().filter(User::id.eq(owner as u64)).first_or_fail().await?;
    let original = db::query!("SELECT id FROM files WHERE user_id={owner}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let folder = create_directory(&user, None, "Source").await?;
    let nested = create_directory(&user, Some(folder), "Nested").await?;
    let dest = create_directory(&user, None, "Target").await?;
    let root_file = copy_file(&user, original, None, Some("root.txt")).await?;
    edit_file(&user, original, Edit::Move(Some(nested))).await?;
    let trashed = copy_file(&user, original, Some(nested), Some("hidden.txt")).await?;
    edit_file(&user, trashed, Edit::Trash).await?;
    let mixed = json!([{"kind":"file","id":root_file.to_string()},{"kind":"directory","id":folder.to_string()}]);
    let response = app
        .post("/files/bulk")
        .acting_as(&user)
        .json(json!({"action":"copy","items":mixed,"parent_id":dest.to_string()}))
        .await;
    response.assert_created().assert_json_count_at("data", 2);
    let new_file = response.json()["data"][0]["id"]
        .as_str()
        .unwrap()
        .parse::<i64>()
        .unwrap();
    let new_folder = response.json()["data"][1]["id"]
        .as_str()
        .unwrap()
        .parse::<i64>()
        .unwrap();
    assert_ne!(new_file, root_file);
    assert_ne!(new_folder, folder);
    app.assert_database_count("storage_objects", 1).await;
    app.assert_database_count("files", 5).await;
    let new_nested = db::query!("SELECT id FROM directories WHERE parent_id={new_folder} AND user_id={owner}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let copy = db::query!("SELECT id FROM files WHERE directory_id={new_nested} AND user_id={owner}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let object = b.transfer.get();
    assert_eq!(
        db::query!("SELECT count(*) FROM files WHERE user_id={owner} AND object_id={object}")
            .scalar::<i64>()
            .await?,
        Some(5)
    );
    assert_ne!(copy, original);
    // Duplicate/overlapping source is rejected even when entry IDs are of different kinds.
    app.post("/files/bulk").acting_as(&user).json(json!({"action":"trash","items":[{"kind":"directory","id":folder.to_string()},{"kind":"file","id":original.to_string()}]})).await.assert_status(409);
    let copies = json!([{"kind":"file","id":new_file.to_string()},{"kind":"directory","id":new_folder.to_string()}]);
    app.post("/files/bulk")
        .acting_as(&user)
        .json(json!({"action":"trash","items":copies}))
        .await
        .assert_ok();
    assert_eq!(
        db::query!("SELECT deleted_at IS NOT NULL FROM files WHERE id={new_file}")
            .scalar::<bool>()
            .await?,
        Some(true)
    );
    app.post("/files/bulk")
        .acting_as(&user)
        .json(json!({"action":"restore","items":copies}))
        .await
        .assert_ok();
    app.post("/files/bulk")
        .acting_as(&user)
        .json(json!({"action":"move","items":copies,"parent_id":null}))
        .await
        .assert_status(409); // original Source at root
    assert_eq!(
        db::query!("SELECT directory_id FROM files WHERE id={new_file}")
            .scalar::<i64>()
            .await?,
        Some(dest)
    );
    assert_eq!(sim.publishes(), 1);
    assert_eq!(durable::read_finalization(owner, b.transfer).await?.state, "completed");
    Ok(())
}

#[laravel::test]
async fn permanent_catalog_purge_preserves_shared_object_and_fences_last_reference(
    app: Application,
) -> laravel::Result<()> {
    use app::domains::catalog::{Edit, copy_file, create_directory, edit_directory, edit_file};
    use serde_json::json;
    let (_root, spool, b) = fixture(PART + 17, 2).await?;
    let owner = b.user_id;
    let object = b.transfer.get();
    let user = User::query().filter(User::id.eq(owner as u64)).first_or_fail().await?;
    let other = User::factory().create().await?;
    let folder = create_directory(&user, None, "Upload target").await?;
    // This is an isolated synthetic upload, not a real user's transfer.
    db::query!("UPDATE upload_transfers SET target_directory_id={folder} WHERE id={object} AND user_id={owner}")
        .update()
        .await?;
    edit_directory(&user, folder, Edit::Trash).await?;
    let folder_body =
        json!({"confirmation":"PERMANENTLY_DELETE","items":[{"kind":"directory","id":folder.to_string()}]});
    app.post("/files/purge")
        .acting_as(&user)
        .json(&folder_body)
        .await
        .assert_status(409);
    edit_directory(&user, folder, Edit::Restore).await?;
    let sim = Simulator::start(b, Duration::from_millis(5), Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, b).await?;
    let original = db::query!("SELECT id FROM files WHERE user_id={owner}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let copy = copy_file(&user, original, None, Some("copy.txt")).await?;
    // A reference in Trash still counts.
    edit_file(&user, copy, Edit::Trash).await?;
    let blocked =
        db::query!("INSERT INTO storage_object_deletion_requests(object_id,user_id) VALUES({object},{owner})")
            .insert()
            .await;
    assert!(blocked.is_err());
    edit_directory(&user, folder, Edit::Trash).await?;
    app.post("/files/purge")
        .acting_as(&user)
        .json(&folder_body)
        .await
        .assert_ok()
        .assert_json_path("deleted_files", 1)
        .assert_json_path("deleted_directories", 1)
        .assert_json_path("objects_pending_provider_deletion", 0);
    app.assert_database_count("files", 1).await;
    app.assert_database_count("storage_objects", 1).await;
    app.assert_database_count("storage_object_deletion_requests", 0).await;
    assert_eq!(
        db::query!("SELECT target_directory_id IS NULL FROM upload_transfers WHERE id={object}")
            .scalar::<bool>()
            .await?,
        Some(true)
    );
    edit_file(&user, copy, Edit::Restore).await?;
    let source = spool.verified_source(owner, object).await?;
    edit_file(&user, copy, Edit::Trash).await?;
    let body = json!({"confirmation":"PERMANENTLY_DELETE","items":[{"kind":"file","id":copy.to_string()}]});
    app.post("/files/purge")
        .acting_as(&user)
        .json(&body)
        .await
        .assert_ok()
        .assert_json_path("deleted_files", 1)
        .assert_json_path("objects_pending_provider_deletion", 1)
        .assert_json_path("provider_deletion_confirmed", false);
    app.assert_database_count("files", 0).await;
    app.assert_database_count("storage_objects", 1).await;
    app.assert_database_count("storage_object_deletion_requests", 1).await;
    // The existing reader drains, no new references or reads can start.
    assert_eq!(source.read_next(0, 17).await?, payload(0, 17));
    drop(source);
    assert!(spool.verified_source(owner, object).await.is_err());
    assert!(spool.request_cache(owner, object).await.is_err());
    assert!(spool.request_verified_retirement(owner, b.transfer).await.is_err());
    assert!(
        db::query!("INSERT INTO files(user_id,object_id,name) VALUES({owner},{object},'forbidden')")
            .insert()
            .await
            .is_err()
    );
    app.get("/files/deletion-requests")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("data.0.object_id", object.to_string())
        .assert_json_path("data.0.state", "pending_provider_deletion");
    app.get("/files/deletion-requests")
        .acting_as(&other)
        .await
        .assert_ok()
        .assert_json_count_at("data", 0);
    app.get(format!("/files/{copy}/download"))
        .acting_as(&user)
        .await
        .assert_not_found();
    assert_eq!(sim.publishes(), 1);
    let state = durable::read_finalization(owner, b.transfer).await?;
    assert_eq!(state.state, "completed");
    assert_eq!(state.spool_state, "retained");
    Ok(())
}

async fn prepare_deletion(spool: &Spool, sim: &Simulator, b: provider::UploadBinding) -> laravel::Result<()> {
    use app::domains::catalog::{self, BulkItem, Edit, ItemKind};
    assert_eq!(forward(spool, sim, b, 2).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(spool, sim, b).await?;
    let owner = b.user_id;
    let user = User::query().filter(User::id.eq(owner as u64)).first_or_fail().await?;
    let id = db::query!("SELECT id FROM files WHERE user_id={owner}")
        .scalar::<i64>()
        .await?
        .unwrap();
    catalog::edit_file(&user, id, Edit::Trash).await?;
    assert_eq!(
        catalog::purge(
            &user,
            &[BulkItem {
                kind: ItemKind::File,
                id
            }]
        )
        .await?
        .objects_pending,
        1
    );
    Ok(())
}

#[laravel::test]
async fn provider_deletion_verified_then_reclaims_retained_spool(app: Application) -> laravel::Result<()> {
    use app::domains::telegram::deletion::{self, Mode};
    let (_root, spool, b) = fixture(PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::from_millis(5), Fault::None).await?;
    prepare_deletion(&spool, &sim, b).await?;
    let object = b.transfer.get();
    // Read-only reconciliation is not allowed before a durable dispatch.
    assert!(deletion::settle(&spool, &sim, b, Mode::Reconcile).await.is_err());
    assert_eq!(sim.deletes(), 0);
    let session = b.session_id;
    app::domains::telegram::flood::record(b.user_id, session, 120).await?;
    let inspections = sim.inspect_calls();
    let error = deletion::settle(&spool, &sim, b, Mode::Dispatch).await.unwrap_err();
    assert!(matches!(
        error.downcast_ref::<publication::RemoteReadError>(),
        Some(publication::RemoteReadError::RateLimited(_))
    ));
    assert_eq!(sim.inspect_calls(), inspections);
    assert_eq!(sim.deletes(), 0);
    assert_eq!(
        db::query!("SELECT state FROM storage_object_deletion_requests WHERE object_id={object}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("pending")
    );
    db::query!("UPDATE telegram_sessions SET flood_until=clock_timestamp()-interval '1 second' WHERE id={session}")
        .update()
        .await?;
    deletion::settle(&spool, &sim, b, Mode::Dispatch).await?;
    assert_eq!(sim.deletes(), 1);
    assert_eq!(app::domains::storage::actions::deletion::record_reclaimed().await?, 0);
    assert_eq!(
        db::query!("SELECT state FROM storage_object_deletion_requests WHERE object_id={object}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("verified")
    );
    assert_eq!(
        durable::read_finalization(b.user_id, b.transfer).await?.spool_state,
        "cleanup_pending"
    );
    assert_eq!(spool.retire_spools().await?.cleaned, 1);
    assert_eq!(app::domains::storage::actions::deletion::record_reclaimed().await?, 1);
    assert_eq!(app::domains::storage::actions::deletion::record_reclaimed().await?, 0);
    assert_eq!(
        durable::read_finalization(b.user_id, b.transfer).await?.spool_state,
        "cleaned"
    );
    assert!(deletion::settle(&spool, &sim, b, Mode::Dispatch).await.is_err());
    assert_eq!(sim.deletes(), 1);
    app.assert_database_count("storage_objects", 1).await;
    app.assert_database_count("storage_object_deletion_requests", 1).await;
    Ok(())
}

#[laravel::test]
async fn provider_deletion_lost_ack_never_replays_and_reconciles_absence(_app: Application) -> laravel::Result<()> {
    use app::domains::telegram::deletion::{self, Mode};
    let (_root, spool, b) = fixture(PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::from_millis(5), Fault::LostDeleteAck).await?;
    prepare_deletion(&spool, &sim, b).await?;
    let object = b.transfer.get();
    assert!(deletion::settle(&spool, &sim, b, Mode::Dispatch).await.is_err());
    assert_eq!(sim.deletes(), 1);
    assert_eq!(
        db::query!("SELECT state FROM storage_object_deletion_requests WHERE object_id={object}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("needs_review")
    );
    assert_eq!(db::query!("SELECT acknowledged_at IS NULL AND dispatched_at IS NOT NULL AND verified_at IS NULL FROM storage_object_deletion_requests WHERE object_id={object}").scalar::<bool>().await?,Some(true));
    assert_eq!(
        durable::read_finalization(b.user_id, b.transfer).await?.spool_state,
        "retained"
    );
    assert_eq!(spool.retire_spools().await?.cleaned, 0);
    assert!(deletion::settle(&spool, &sim, b, Mode::Dispatch).await.is_err());
    // Simulate process loss after dispatch intent, with an unexpired claim.
    db::query!("UPDATE storage_object_deletion_requests SET lease_token=gen_random_uuid(),lease_expires_at=clock_timestamp()+interval '60 seconds' WHERE object_id={object}").update().await?;
    assert!(deletion::settle(&spool, &sim, b, Mode::Reconcile).await.is_err());
    db::query!("UPDATE storage_object_deletion_requests SET lease_expires_at=clock_timestamp()-interval '1 second' WHERE object_id={object}").update().await?;
    deletion::settle(&spool, &sim, b, Mode::Reconcile).await?;
    assert_eq!(sim.deletes(), 1);
    assert_eq!(
        db::query!("SELECT state FROM storage_object_deletion_requests WHERE object_id={object}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("verified")
    );
    Ok(())
}

async fn failed_absence(fault: Fault) -> laravel::Result<()> {
    use app::domains::telegram::deletion::{self, Mode};
    let (_root, spool, b) = fixture(PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::from_millis(5), fault).await?;
    prepare_deletion(&spool, &sim, b).await?;
    let object = b.transfer.get();
    assert!(deletion::settle(&spool, &sim, b, Mode::Dispatch).await.is_err());
    assert!(deletion::settle(&spool, &sim, b, Mode::Reconcile).await.is_err());
    assert!(deletion::settle(&spool, &sim, b, Mode::Dispatch).await.is_err());
    assert_eq!(sim.deletes(), 1);
    assert_eq!(
        db::query!("SELECT state FROM storage_object_deletion_requests WHERE object_id={object}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("needs_review")
    );
    assert_eq!(db::query!("SELECT acknowledged_at IS NOT NULL AND verified_at IS NULL FROM storage_object_deletion_requests WHERE object_id={object}").scalar::<bool>().await?,Some(true));
    assert_eq!(
        durable::read_finalization(b.user_id, b.transfer).await?.spool_state,
        "retained"
    );
    assert_eq!(app::domains::storage::actions::deletion::record_reclaimed().await?, 0);
    Ok(())
}

#[laravel::test]
async fn provider_deletion_ack_without_absence_keeps_source(_app: Application) -> laravel::Result<()> {
    failed_absence(Fault::DeleteStillPresent).await
}
#[laravel::test]
async fn provider_deletion_absence_rpc_error_keeps_source(_app: Application) -> laravel::Result<()> {
    failed_absence(Fault::AbsenceError).await
}

#[laravel::test]
async fn provider_deletion_waits_for_reader_and_reclaims_verified_cache(_app: Application) -> laravel::Result<()> {
    use app::domains::{
        catalog::{self, BulkItem, Edit, ItemKind},
        telegram::deletion::{self, Mode},
        transfers::durable::spool::CacheTick,
    };
    let (_root, spool, b) = fixture(PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::from_millis(5), Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, b).await?;
    let object = b.transfer.get();
    let owner = b.user_id;
    spool.request_verified_retirement(owner, b.transfer).await?;
    assert_eq!(spool.retire_spools().await?.cleaned, 1);
    spool.request_cache(owner, object).await?;
    for _ in 0..4 {
        if spool.fill_cache_parallel(&sim, b, 2).await? == CacheTick::Ready {
            break;
        }
    }
    let source = spool.verified_source(owner, object).await?;
    let user = User::query().filter(User::id.eq(owner as u64)).first_or_fail().await?;
    let id = db::query!("SELECT id FROM files WHERE user_id={owner}")
        .scalar::<i64>()
        .await?
        .unwrap();
    catalog::edit_file(&user, id, Edit::Trash).await?;
    catalog::purge(
        &user,
        &[BulkItem {
            kind: ItemKind::File,
            id,
        }],
    )
    .await?;
    assert!(deletion::settle(&spool, &sim, b, Mode::Dispatch).await.is_err());
    assert_eq!(sim.deletes(), 0);
    assert_eq!(source.read_next(0, 17).await?, payload(0, 17));
    drop(source);
    deletion::settle(&spool, &sim, b, Mode::Dispatch).await?;
    assert_eq!(sim.deletes(), 1);
    assert_eq!(app::domains::storage::actions::deletion::record_reclaimed().await?, 0);
    assert_eq!(spool.reconcile_download_cache_removals().await?, 1);
    assert_eq!(app::domains::storage::actions::deletion::record_reclaimed().await?, 1);
    assert_eq!(
        db::query!("SELECT count(*) FROM download_cache WHERE object_id={object}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    Ok(())
}

#[laravel::test]
async fn provider_deletion_refuses_changed_document_and_wrong_account_binding(
    _app: Application,
) -> laravel::Result<()> {
    use app::domains::telegram::deletion::{self, Mode};
    let (_root, spool, b) = fixture(PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::from_millis(5), Fault::None).await?;
    prepare_deletion(&spool, &sim, b).await?;
    let object = b.transfer.get();
    let mut wrong = b;
    wrong.account_id += 1;
    assert!(deletion::settle(&spool, &sim, wrong, Mode::Dispatch).await.is_err());
    let original = sim.change_fixture_caption("changed independently".into());
    assert!(deletion::settle(&spool, &sim, b, Mode::Dispatch).await.is_err());
    assert_eq!(sim.deletes(), 0);
    assert_eq!(db::query!("SELECT state='pending' AND dispatched_at IS NULL AND lease_token IS NULL FROM storage_object_deletion_requests WHERE object_id={object}").scalar::<bool>().await?,Some(true));
    sim.change_fixture_caption(original);
    deletion::settle(&spool, &sim, b, Mode::Dispatch).await?;
    assert_eq!(sim.deletes(), 1);
    Ok(())
}

#[laravel::test]
async fn file_properties_metadata_owner_revision_copy_and_visibility(app: Application) -> laravel::Result<()> {
    use app::domains::catalog::{self, Edit};
    use serde_json::json;
    let (_root, spool, b) = fixture(PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::from_millis(5), Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, b).await?;
    let owner = b.user_id;
    let user = User::query().filter(User::id.eq(owner as u64)).first_or_fail().await?;
    let other = User::factory().create().await?;
    let id = db::query!("SELECT id FROM files WHERE user_id={owner}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let path = format!("/files/{id}/properties");
    let edit = format!("/files/{id}/metadata");
    let initial = app.get(&path).acting_as(&user).await;
    initial
        .assert_ok()
        .assert_json_path("connection_id", b.session_id.to_string())
        .assert_json_path("encryption_status", "not_managed")
        .assert_json_path("metadata_revision", "0")
        .assert_json_path("size_bytes", (PART + 17).to_string());
    let body = initial.json();
    for field in [
        "telegram_account_id",
        "account_id",
        "encrypted_snapshot",
        "file_identifier",
        "spool_key",
        "owner_token",
    ] {
        assert!(body.get(field).is_none());
    }
    app.get(&path).await.assert_status(401);
    app.get(&path).acting_as(&other).await.assert_not_found();
    let update =
        json!({"revision":"0","entries":[{"key":"project","value":"RoxiFile"},{"key":"note","value":"فارسی"}]});
    app.patch(&edit)
        .acting_as(&other)
        .json(&update)
        .await
        .assert_not_found();
    app.patch(&edit)
        .acting_as(&user)
        .json(&update)
        .await
        .assert_ok()
        .assert_json_path("metadata_revision", "1")
        .assert_json_path("custom_metadata.note", "فارسی");
    app.patch(&edit).acting_as(&user).json(&update).await.assert_status(409);
    for entries in [
        json!([{"key":"project","value":"a"},{"key":"project","value":"b"}]),
        json!([{"key":"invalid key","value":"x"}]),
        json!([{"key":"note","value":"\n"}]),
        json!([{"key":"note","value":"آ".repeat(129)}]),
        json!(vec![json!({"key":"a","value":"b"}); 17]),
    ] {
        app.patch(&edit)
            .acting_as(&user)
            .json(json!({"revision":"1","entries":entries}))
            .await
            .assert_status(422);
    }
    let copy = catalog::copy_file(&user, id, None, Some("copy.txt")).await?;
    let cp = format!("/files/{copy}/properties");
    app.get(&cp)
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("custom_metadata.project", "RoxiFile")
        .assert_json_path("metadata_revision", "0");
    app.patch(&edit)
        .acting_as(&user)
        .json(json!({"revision":"1","entries":[]}))
        .await
        .assert_ok()
        .assert_json_path("metadata_revision", "2");
    app.get(&cp)
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("custom_metadata.project", "RoxiFile");
    let folder = catalog::create_directory(&user, None, "Hidden").await?;
    catalog::edit_file(&user, id, Edit::Move(Some(folder))).await?;
    catalog::edit_file(&user, id, Edit::Trash).await?;
    app.get(&path)
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("trashed", true);
    app.patch(&edit)
        .acting_as(&user)
        .json(json!({"revision":"2","entries":[]}))
        .await
        .assert_not_found();
    catalog::edit_directory(&user, folder, Edit::Trash).await?;
    app.get(&path).acting_as(&user).await.assert_not_found();
    assert_eq!(sim.publishes(), 1);
    app.assert_database_count("storage_objects", 1).await;
    Ok(())
}

async fn preview_fixture(app: &Application, bytes: &[u8]) -> laravel::Result<(User, String)> {
    preview_fixture_account(app, bytes, 123456789).await
}
async fn preview_fixture_account(app: &Application, bytes: &[u8], account: i64) -> laravel::Result<(User, String)> {
    use app::config::SpoolStorage;
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id).unwrap();
    let session = registry::create(owner, ConnectionKind::Personal).await?;
    db::query!("UPDATE telegram_sessions SET state='authorized',telegram_account_id={account},verified_home_dc=2,encrypted_snapshot='simulated-test-only' WHERE id={session}").update().await?;
    let created = app
        .post("/tus")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", bytes.len().to_string())
        .header("roxifile-telegram-session", session.to_string())
        .header("upload-metadata", "filename ZmlsZS5wbmc=,filetype aW1hZ2UvcG5n")
        .await;
    created.assert_created();
    let location = created.header("location").unwrap().to_owned();
    let id = durable::tus_info(owner, location.rsplit('/').next().unwrap()).await?.id;
    let b = provider::read(owner, id).await?.unwrap();
    let spool = app.config().section::<SpoolStorage>().open()?;
    let sim = Simulator::start(b, Duration::from_millis(5), Fault::None).await?;
    for (index, chunk) in bytes.chunks(512 * 1024).enumerate() {
        app.patch(&location)
            .acting_as(&user)
            .header("tus-resumable", "1.0.0")
            .header("upload-offset", (index * 512 * 1024).to_string())
            .header("content-type", "application/offset+octet-stream")
            .body(chunk.to_vec())
            .await
            .assert_no_content();
    }
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, b).await?;
    let file = db::query!("SELECT id FROM files WHERE user_id={owner}")
        .scalar::<i64>()
        .await?
        .unwrap();
    Ok((user, file.to_string()))
}

#[laravel::test(app = isolated_tus_app)]
async fn qos_playback_reserved_lane_accepts_native_ranges_under_bulk_and_interactive_saturation(
    app: Application,
) -> laravel::Result<()> {
    use app::config::SpoolStorage;
    use app::domains::transfers::qos::ReadClass;
    use laravel::http::Method;
    let wav = b"RIFF\x24\x00\x00\x00WAVEfmt fixture audio";
    let (a, af) = preview_fixture_account(&app, wav, 123456789).await?;
    let (b, bf) = preview_fixture_account(&app, b"\x00\x00\x00\x18ftypisomfixture video", 123456790).await?;
    let (c, cf) = preview_fixture_account(&app, wav, 123456791).await?;
    let (d, df) = preview_fixture_account(&app, b"GIF89afixture", 123456792).await?;
    let spool = app.config().section::<SpoolStorage>().open()?;
    async fn object(file: &str) -> laravel::Result<i64> {
        let id = file.parse::<i64>()?;
        Ok(db::query!("SELECT object_id FROM files WHERE id={id}")
            .scalar::<i64>()
            .await?
            .unwrap())
    }
    let ao = object(&af).await?;
    let bo = object(&bf).await?;
    let co = object(&cf).await?;
    let au = i64::try_from(a.id)?;
    let bu = i64::try_from(b.id)?;
    let cu = i64::try_from(c.id)?;
    let mut held = Vec::new();
    for class in [ReadClass::Bulk, ReadClass::Interactive] {
        held.push(spool.verified_source_for(au, ao, class).await?);
        held.push(spool.verified_source_for(bu, bo, class).await?);
        assert!(spool.verified_source_for(cu, co, class).await.is_err());
    }
    let path = format!("/files/{cf}/preview?version=1");
    let download = format!("/files/{cf}/download?version=1");
    app.get(&download).acting_as(&c).await.assert_status(503);
    app.get(&download)
        .acting_as(&c)
        .header("range", "bytes=0-4")
        .await
        .assert_status(503);
    app.get(format!("/files/{df}/preview"))
        .acting_as(&d)
        .await
        .assert_status(503);
    app.get(&path).await.assert_status(401);
    app.get(&path).acting_as(&d).await.assert_not_found();
    app.get(format!("/files/{cf}/preview?version=2"))
        .acting_as(&c)
        .await
        .assert_status(409);
    // Native open-ended range uses its own lane, not the small-range lane.
    let response = app.get(&path).acting_as(&c).header("range", "bytes=0-").await;
    response
        .assert_status(206)
        .assert_header("content-type", "audio/wav")
        .assert_header("content-range", &format!("bytes 0-{}/{}", wav.len() - 1, wav.len()))
        .assert_header("cache-control", "private, no-store");
    assert_eq!(response.text().as_bytes(), wav);
    app.request(Method::HEAD, &path)
        .acting_as(&c)
        .await
        .assert_ok()
        .assert_header("content-length", &wav.len().to_string());
    app.get(&path)
        .acting_as(&c)
        .header("range", "bytes=-5")
        .await
        .assert_status(206);
    app.get(&path).acting_as(&c).await.assert_ok();
    // Attachment saturation must not block playback of the same immutable object.
    app.get(format!("/files/{af}/preview"))
        .acting_as(&a)
        .header("range", "bytes=0-")
        .await
        .assert_status(206);
    app.get(format!("/files/{bf}/preview"))
        .acting_as(&b)
        .header("range", "bytes=0-")
        .await
        .assert_status(206)
        .assert_header("content-type", "video/mp4");
    let first = spool.verified_source_for(au, ao, ReadClass::Playback).await?;
    let second = spool.verified_source_for(bu, bo, ReadClass::Playback).await?;
    assert_eq!(first.read_next(0, wav.len() as u64).await?, wav);
    app.get(&path)
        .acting_as(&c)
        .header("range", "bytes=0-")
        .await
        .assert_status(503);
    drop(first);
    app.get(&path)
        .acting_as(&c)
        .header("range", "bytes=0-")
        .await
        .assert_status(206);
    assert!(spool.verified_source_for(bu, bo, ReadClass::Playback).await.is_err());
    // Existing verified readers keep the stable object inode locked against
    // exclusive cleanup until the last reader drops.
    let transfer = durable::UploadId::from_db(bo)?;
    spool.request_verified_retirement(bu, transfer).await?;
    assert_eq!(spool.retire_spools().await?.deferred, 1);
    drop(second);
    // A failed cleanup intentionally keeps its short lease until expiry.
    db::query!("UPDATE upload_transfers SET lease_expires_at=clock_timestamp()-interval '1 second' WHERE id={bo}")
        .update()
        .await?;
    assert_eq!(spool.retire_spools().await?.deferred, 1);
    drop(held);
    db::query!("UPDATE upload_transfers SET lease_expires_at=clock_timestamp()-interval '1 second' WHERE id={bo}")
        .update()
        .await?;
    assert_eq!(spool.retire_spools().await?.cleaned, 1);
    app.get(format!("/files/{bf}/preview"))
        .acting_as(&b)
        .await
        .assert_status(503);
    app.get(&path)
        .acting_as(&c)
        .header("range", "bytes=0-1,4-5")
        .await
        .assert_status(416);
    app.get(&path)
        .acting_as(&c)
        .header("range", "bytes=9999-")
        .await
        .assert_status(416);
    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn preview_text_is_inert_json_and_rejects_spoofed_mime(app: Application) -> laravel::Result<()> {
    use serde_json::json;
    let bytes = b"<html><script>window.previewExecuted=true;</script>\nHello";
    let (user, id) = preview_fixture(&app, bytes).await?;
    let other = User::factory().create().await?;
    let inline = format!("/files/{id}/preview");
    let text = format!("/files/{id}/preview-text");
    app.get(&inline).acting_as(&user).await.assert_status(415);
    let response = app.get(&text).acting_as(&user).await;
    response
        .assert_ok()
        .assert_header("content-type", "application/json; charset=utf-8")
        .assert_header("x-content-type-options", "nosniff")
        .assert_json_path("text", std::str::from_utf8(bytes).unwrap());
    app.get(&text).acting_as(&other).await.assert_not_found();
    app.get(&text).await.assert_status(401);
    app.patch(format!("/files/{id}"))
        .acting_as(&user)
        .json(json!({"action":"trash"}))
        .await
        .assert_no_content();
    app.get(&text).acting_as(&user).await.assert_not_found();
    app.get(&inline).acting_as(&user).await.assert_not_found();
    Ok(())
}
#[laravel::test(app = isolated_tus_app)]
async fn preview_binary_is_not_text_and_verified_image_is_inline(app: Application) -> laravel::Result<()> {
    use laravel::http::Method;
    let bytes = b"\x89PNG\r\n\x1a\n\x00fixture";
    let (user, id) = preview_fixture(&app, bytes).await?;
    let inline = format!("/files/{id}/preview");
    app.request(Method::HEAD, &inline)
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_header("content-type", "image/png")
        .assert_header("content-disposition", "inline");
    app.get(format!("/files/{id}/preview-text"))
        .acting_as(&user)
        .await
        .assert_status(415);
    app.get(format!("/files/{id}/download"))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_header("content-type", "application/octet-stream");
    Ok(())
}
#[laravel::test(app = isolated_tus_app)]
async fn preview_text_size_limit_is_enforced_before_read(app: Application) -> laravel::Result<()> {
    let bytes = vec![b'a'; 1024 * 1024 + 1];
    let (user, id) = preview_fixture(&app, &bytes).await?;
    app.get(format!("/files/{id}/preview-text"))
        .acting_as(&user)
        .await
        .assert_status(415);
    app.assert_database_count("download_cache", 0).await;
    Ok(())
}

#[laravel::test]
async fn stream_a_catalog_identity_favorites_and_quota_integrity(app: Application) -> laravel::Result<()> {
    use app::domains::catalog::{self, Edit};
    use serde_json::json;
    let (_root, spool, b) = fixture(PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::from_millis(5), Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, b).await?;
    let owner = b.user_id;
    let object = b.transfer.get();
    let user = User::query().filter(User::id.eq(owner as u64)).first_or_fail().await?;
    let other = User::factory().create().await?;
    let id = db::query!("SELECT id FROM files WHERE user_id={owner}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let folder = catalog::create_directory(&user, None, "Favorite folder").await?;
    catalog::edit_file(&user, id, Edit::Move(Some(folder))).await?;
    let path = format!("/files/{id}/favorite");
    app.patch(&path).json(json!({"favorite":true})).await.assert_status(401);
    app.patch(&path)
        .acting_as(&other)
        .json(json!({"favorite":true}))
        .await
        .assert_not_found();
    app.patch(&path)
        .acting_as(&user)
        .json(json!({"favorite":true}))
        .await
        .assert_ok()
        .assert_json_path("favorite", true);
    app.get("/files/verified?collection=favorites")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.id", id.to_string());
    app.get("/files/verified?collection=favorites")
        .acting_as(&other)
        .await
        .assert_ok()
        .assert_json_count_at("data", 0);
    app.get("/files/verified?collection=favorites&trash=1")
        .acting_as(&user)
        .await
        .assert_status(400);
    let reserved = db::query!("SELECT COALESCE(sum(total_bytes),0)::bigint FROM upload_transfers WHERE user_id={owner} AND spool_key IS NOT NULL AND spool_state<>'cleaned'").scalar::<i64>().await?.unwrap();
    let copy = catalog::copy_file(&user, id, None, Some("Independent copy")).await?;
    app.get(format!("/files/{copy}/properties"))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("favorite", false);
    app.get("/files/verified?collection=recent")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_count_at("data", 2)
        .assert_json_path("data.0.id", copy.to_string());
    assert_eq!(db::query!("SELECT COALESCE(sum(total_bytes),0)::bigint FROM upload_transfers WHERE user_id={owner} AND spool_key IS NOT NULL AND spool_state<>'cleaned'").scalar::<i64>().await?, Some(reserved));
    assert_eq!(sim.publishes(), 1);
    app.assert_database_count("storage_objects", 1).await;

    app.get("/files/verified?collection=duplicates")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_count_at("data", 2);
    app.get("/files/verified?collection=duplicates")
        .acting_as(&other)
        .await
        .assert_ok()
        .assert_json_count_at("data", 0);
    let targets = json!([{"id":id.to_string(),"revision":"0"},{"id":copy.to_string(),"revision":"0"}]);
    app.patch("/files/bulk-metadata")
        .acting_as(&other)
        .json(json!({"items":targets,"key":"tags","action":"set","value":"private"}))
        .await
        .assert_not_found();
    app.patch("/files/bulk-metadata")
        .acting_as(&user)
        .json(json!({"items":targets,"key":"tags","action":"set","value":"notes, فارسی"}))
        .await
        .assert_ok()
        .assert_json_path("updated", 2);
    for entry in [id, copy] {
        let p = catalog::properties(&user, entry).await?;
        assert_eq!(p.metadata_revision, "1");
        assert_eq!(p.custom_metadata.get("tags").map(String::as_str), Some("notes, فارسی"));
        assert_eq!(p.tags, vec!["notes", "فارسی"]);
    }
    app.get(format!("/files/{id}/properties"))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("tags.0", "notes")
        .assert_json_path("tags.1", "فارسی")
        .assert_json_path("custom_metadata.tags", "notes, فارسی");
    app.get("/files/verified")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("data.0.id", copy.to_string())
        .assert_json_path("data.0.tags.0", "notes")
        .assert_json_path("data.0.tags.1", "فارسی");
    let stale = json!([{"id":id.to_string(),"revision":"1"},{"id":copy.to_string(),"revision":"0"}]);
    app.patch("/files/bulk-metadata")
        .acting_as(&user)
        .json(json!({"items":stale,"key":"description","action":"set","value":"must roll back"}))
        .await
        .assert_status(409);
    assert!(
        !catalog::properties(&user, id)
            .await?
            .custom_metadata
            .contains_key("description")
    );
    assert_eq!(catalog::properties(&user, id).await?.metadata_revision, "1");
    let revisions = json!([{"id":id.to_string(),"revision":"1"},{"id":copy.to_string(),"revision":"1"}]);
    app.patch("/files/bulk-metadata")
        .acting_as(&user)
        .json(json!({"items":revisions,"key":"tags","action":"remove"}))
        .await
        .assert_ok()
        .assert_json_path("updated", 2);
    assert!(
        !catalog::properties(&user, copy)
            .await?
            .custom_metadata
            .contains_key("tags")
    );

    // Constraints reject direct corruption, independently of HTTP ownership checks.
    let bad = db::query!("UPDATE storage_objects SET size_bytes=size_bytes+1 WHERE id={object}")
        .update()
        .await;
    assert!(db::is_check_violation(&bad.unwrap_err()));
    let bad = db::query!("UPDATE files SET user_id=user_id+1000000 WHERE id={id}")
        .update()
        .await;
    assert!(db::is_check_violation(&bad.unwrap_err()));
    let bad = db::query!("UPDATE directories SET user_id=user_id+1000000 WHERE id={folder}")
        .update()
        .await;
    assert!(db::is_check_violation(&bad.unwrap_err()));

    catalog::edit_directory(&user, folder, Edit::Trash).await?;
    app.get("/files/verified?collection=duplicates")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_count_at("data", 0);

    app.get("/files/verified?collection=favorites")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_count_at("data", 0);
    app.patch(&path)
        .acting_as(&user)
        .json(json!({"favorite":false}))
        .await
        .assert_not_found();
    catalog::edit_directory(&user, folder, Edit::Restore).await?;
    app.get("/files/verified?collection=favorites")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_count_at("data", 1);
    catalog::edit_file(&user, id, Edit::Trash).await?;
    app.patch(&path)
        .acting_as(&user)
        .json(json!({"favorite":false}))
        .await
        .assert_not_found();
    app.post("/files/purge")
        .acting_as(&user)
        .json(json!({"confirmation":"PERMANENTLY_DELETE","items":[{"kind":"file","id":id.to_string()}]}))
        .await
        .assert_ok()
        .assert_json_path("objects_pending_provider_deletion", 0);
    app.assert_database_count("storage_objects", 1).await;
    app.assert_database_count("storage_object_deletion_requests", 0).await;
    assert_eq!(db::query!("SELECT COALESCE(sum(total_bytes),0)::bigint FROM upload_transfers WHERE user_id={owner} AND spool_key IS NOT NULL AND spool_state<>'cleaned'").scalar::<i64>().await?, Some(reserved));
    assert_eq!(sim.deletes(), 0);
    Ok(())
}

#[test]
#[ignore = "requires disposable private PostgreSQL cluster; run scripts/qa-catalog-concurrency-local.sh under repository lock"]
fn local_catalog_concurrent_metadata_and_hierarchy() {
    use app::domains::catalog::{self, Edit};
    let root = crash_cluster_root();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let app = crash_app(&root);
        app.scope(async || verify_crash_cluster(&root).await).await.unwrap();
        app.command("migrate --force").await.assert_successful();
        let other_app = crash_app(&root);
        app.scope(async || -> laravel::Result<()> {
            let (_dir, spool, b) = fixture(PART + 17, 2).await?;
            let sim = Simulator::start(b, Duration::from_millis(5), Fault::None).await?;
            assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
            publication::publish_and_verify(&spool, &sim, b).await?;
            let owner = b.user_id;
            let user = User::query().filter(User::id.eq(owner as u64)).first_or_fail().await?;
            let id = db::query!("SELECT id FROM files WHERE user_id={owner}").scalar::<i64>().await?.unwrap();
            let a = catalog::create_directory(&user, None, "Concurrent A").await?;
            let b_dir = catalog::create_directory(&user, None, "Concurrent B").await?;
            // Use independently configured application pools on the committed
            // private database. The test framework's usual one-connection
            // rollback transaction would not exercise real lock contention.
            let (left, right) = tokio::time::timeout(Duration::from_secs(10), async {
                tokio::join!(
                    app.scope(async || -> laravel::Result<(i64, bool)> {
                        let pid = db::query!("SELECT pg_backend_pid()::bigint").scalar::<i64>().await?.unwrap();
                        let u = User::query().filter(User::id.eq(owner as u64)).first_or_fail().await?;
                        Ok((pid, catalog::bulk_metadata(&u, &[(id, 0)], "description", Some("left")).await.is_ok()))
                    }),
                    other_app.scope(async || -> laravel::Result<(i64, bool)> {
                        let pid = db::query!("SELECT pg_backend_pid()::bigint").scalar::<i64>().await?.unwrap();
                        let u = User::query().filter(User::id.eq(owner as u64)).first_or_fail().await?;
                        Ok((pid, catalog::bulk_metadata(&u, &[(id, 0)], "description", Some("right")).await.is_ok()))
                    })
                )
            }).await.expect("metadata contention deadline");
            let (left_pid, left) = left?;
            let (right_pid, right) = right?;
            assert_ne!(left_pid, right_pid);
            assert_ne!(left, right, "one revision-0 write must win");
            let p = catalog::properties(&user,id).await?;
            assert_eq!(p.metadata_revision,"1");
            assert_eq!(p.custom_metadata.get("description").map(String::as_str), Some(if left {"left"} else {"right"}));
            let (left, right) = tokio::time::timeout(Duration::from_secs(10), async {
                tokio::join!(
                    app.scope(async || catalog::edit_directory(&user, a, Edit::Move(Some(b_dir))).await),
                    other_app.scope(async || catalog::edit_directory(&user, b_dir, Edit::Move(Some(a))).await)
                )
            }).await.expect("hierarchy contention deadline");
            assert_ne!(left.is_ok(), right.is_ok(), "opposing moves cannot both succeed");
            catalog::require_visible(owner, Some(a)).await?;
            catalog::require_visible(owner, Some(b_dir)).await?;
            assert_eq!(sim.publishes(),1);
            assert_eq!(sim.deletes(),0);
            println!("CATALOG_CONCURRENCY_RESULT independent_connections=true metadata_winners=1 opposing_move_winners=1 both_folders_visible=true");
            Ok(())
        }).await.unwrap();
    });
}

#[laravel::test]
async fn catalog_storage_audit_tracks_references_and_verified_retirement(_app: Application) -> laravel::Result<()> {
    use app::domains::{
        telegram::deletion::{self, Mode},
        {
            catalog::{self, BulkItem, Edit, ItemKind},
            storage::reconciliation::audit,
        },
    };
    let (_root, spool, b) = fixture(PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::from_millis(5), Fault::None).await?;
    let initial = audit(b.user_id, 0).await?;
    assert_eq!(initial.entries.len(), 1);
    assert!(!initial.entries[0].object_present);
    assert!(initial.entries[0].findings.is_empty());
    assert_eq!(initial.entries[0].spool_reserved_bytes, (PART + 17) as i64);
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, b).await?;
    let owner = b.user_id;
    let id = db::query!("SELECT id FROM files WHERE user_id={owner}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let user = User::query().filter(User::id.eq(owner as u64)).first_or_fail().await?;
    let healthy = audit(owner, 0).await?;
    assert!(healthy.entries[0].referenced);
    assert!(
        healthy.entries[0].findings.is_empty(),
        "{:?}",
        healthy.entries[0].findings
    );
    catalog::edit_file(&user, id, Edit::Trash).await?;
    assert!(audit(owner, 0).await?.entries[0].referenced);
    catalog::purge(
        &user,
        &[BulkItem {
            kind: ItemKind::File,
            id,
        }],
    )
    .await?;
    let pending = audit(owner, 0).await?;
    assert!(!pending.entries[0].referenced);
    assert_eq!(pending.entries[0].deletion_state.as_deref(), Some("pending"));
    assert!(pending.entries[0].findings.is_empty());
    assert_eq!(sim.deletes(), 0);
    deletion::settle(&spool, &sim, b, Mode::Dispatch).await?;
    assert!(audit(owner, 0).await?.entries[0].findings.is_empty());
    assert_eq!(spool.retire_spools().await?.cleaned, 1);
    assert_eq!(app::domains::storage::actions::deletion::record_reclaimed().await?, 1);
    let reclaimed = audit(owner, 0).await?;
    assert_eq!(reclaimed.entries[0].deletion_state.as_deref(), Some("reclaimed"));
    assert_eq!(reclaimed.entries[0].spool_reserved_bytes, 0);
    assert!(reclaimed.entries[0].findings.is_empty());
    assert_eq!(sim.deletes(), 1);
    Ok(())
}

#[laravel::test]
async fn catalog_storage_audit_reports_orphan_and_mismatch_without_repair(_app: Application) -> laravel::Result<()> {
    use app::domains::storage::reconciliation::audit;
    let (_root, spool, b) = fixture(PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::from_millis(5), Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, b).await?;
    let owner = b.user_id;
    let id = b.transfer.get();
    // Deliberate inconsistent fixture: direct catalog deletion bypasses purge.
    db::query!("DELETE FROM files WHERE user_id={owner}").delete().await?;
    db::query!("UPDATE upload_transfers SET file_identifier='synthetic-inconsistent-locator' WHERE id={id}")
        .update()
        .await?;
    let report = audit(owner, 0).await?;
    assert_eq!(
        report.entries[0].findings,
        vec!["provider_receipt_mismatch", "unreferenced_without_deletion_intent"]
    );
    assert_eq!(report.entries[0].deletion_state, None);
    assert_eq!(report.entries[0].spool_reserved_bytes, (PART + 17) as i64);
    assert_eq!(sim.publishes(), 1);
    assert_eq!(sim.deletes(), 0);
    assert_eq!(audit(owner, 0).await?.entries, report.entries);
    let other = User::factory().create().await?;
    assert!(audit(other.id as i64, 0).await?.entries.is_empty());
    assert!(audit(owner, id).await?.entries.is_empty());
    assert!(audit(owner, -1).await.is_err());
    Ok(())
}

#[laravel::test]
async fn catalog_storage_audit_pages_are_bounded_and_owner_scoped(_app: Application) -> laravel::Result<()> {
    use app::domains::storage::reconciliation::audit;
    let user = User::factory().create().await?;
    let owner = user.id as i64;
    let other = User::factory().create().await?.id as i64;
    db::query!(
        "INSERT INTO upload_transfers(user_id,total_bytes,part_size,part_count,window_width)
        SELECT {owner},1024,1024,1,1 FROM generate_series(1,101)"
    )
    .insert()
    .await?;
    db::query!(
        "INSERT INTO upload_transfers(user_id,total_bytes,part_size,part_count,window_width)
        VALUES({other},1024,1024,1,1)"
    )
    .insert()
    .await?;
    let first = audit(owner, 0).await?;
    assert_eq!(first.entries.len(), 100);
    assert!(first.entries.iter().all(|e| e.findings.is_empty() && !e.object_present));
    let after = first.next_after.unwrap();
    assert_eq!(first.entries.last().unwrap().transfer_id, after);
    let next = audit(owner, after).await?;
    assert_eq!(next.entries.len(), 1);
    assert!(next.entries[0].transfer_id > after);
    assert_eq!(next.next_after, None);
    assert_eq!(audit(other, 0).await?.entries.len(), 1);
    Ok(())
}

#[laravel::test]
async fn remote_storage_audit_checks_metadata_hash_and_explicit_absence(_app: Application) -> laravel::Result<()> {
    use app::domains::telegram::remote_audit::{Outcome, audit};
    let (_root, spool, b) = fixture(PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::from_millis(5), Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, b).await?;
    let object = b.transfer.get();
    let owner = b.user_id;
    let receipt = db::query!("SELECT row_to_json(t)::text AS snapshot FROM upload_transfers t WHERE id={object}")
        .scalar::<String>()
        .await?;
    let session = b.session_id;
    app::domains::telegram::flood::record(owner, session, 120).await?;
    let inspections = sim.inspect_calls();
    let reads = sim.read_offsets();
    assert!(matches!(audit(&sim,b,true).await?,Outcome::RateLimited(seconds) if seconds>0 && seconds<=120));
    assert_eq!(sim.inspect_calls(), inspections);
    assert_eq!(sim.read_offsets(), reads);
    db::query!("UPDATE telegram_sessions SET flood_until=clock_timestamp()-interval '1 second' WHERE id={session}")
        .update()
        .await?;
    assert_eq!(audit(&sim, b, false).await?, Outcome::MetadataMatches);
    assert_eq!(audit(&sim, b, true).await?, Outcome::ContentMatches);
    let original = sim.change_fixture_caption("changed".into());
    assert_eq!(audit(&sim, b, false).await?, Outcome::MetadataMismatch);
    sim.change_fixture_caption(original);
    sim.corrupt_fixture_content()?;
    assert_eq!(audit(&sim, b, true).await?, Outcome::ContentMismatch);
    sim.remove_fixture_message();
    assert_eq!(audit(&sim, b, false).await?, Outcome::ExplicitlyAbsent);
    let mut wrong = b;
    wrong.account_id += 1;
    assert!(audit(&sim, wrong, false).await.is_err());
    assert_eq!(sim.publishes(), 1);
    assert_eq!(sim.deletes(), 0);
    assert_eq!(
        db::query!("SELECT row_to_json(t)::text AS snapshot FROM upload_transfers t WHERE id={object}")
            .scalar::<String>()
            .await?,
        receipt
    );
    assert_eq!(
        db::query!("SELECT count(*) FROM storage_object_deletion_requests WHERE user_id={owner}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    Ok(())
}

#[laravel::test]
async fn remote_storage_audit_never_infers_absence_or_reads_purged_objects(_app: Application) -> laravel::Result<()> {
    use app::domains::{
        catalog::{self, BulkItem, Edit, ItemKind},
        telegram::remote_audit::{Outcome, audit},
    };
    let (_root, spool, b) = fixture(PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::from_millis(5), Fault::AbsenceError).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, b).await?;
    assert_eq!(audit(&sim, b, true).await?, Outcome::Unavailable);
    let owner = b.user_id;
    let user = User::query().filter(User::id.eq(owner as u64)).first_or_fail().await?;
    let id = db::query!("SELECT id FROM files WHERE user_id={owner}")
        .scalar::<i64>()
        .await?
        .unwrap();
    catalog::edit_file(&user, id, Edit::Trash).await?;
    assert_eq!(audit(&sim, b, false).await?, Outcome::Unavailable);
    catalog::purge(
        &user,
        &[BulkItem {
            kind: ItemKind::File,
            id,
        }],
    )
    .await?;
    assert!(audit(&sim, b, false).await.is_err());
    assert_eq!(sim.deletes(), 0);
    Ok(())
}

#[laravel::test]
async fn local_storage_integrity_partial_tail_missing_and_busy(_app: Application) -> laravel::Result<()> {
    use app::domains::transfers::durable::spool::{Finding, LocalAudit};
    let (root, spool, b) = empty_fixture(2 * PART + 17, 2).await?;
    let id = b.transfer.get();
    let owner = b.user_id;
    let key = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id}")
        .scalar::<String>()
        .await?
        .unwrap();
    let data = root.path().join(format!("{key}.data"));
    let lock = root.path().join(format!("{key}.lock"));
    assert_eq!(spool.audit_local(owner, id, false).await?, LocalAudit::MissingLock);
    assert!(!lock.exists());
    append(&spool, b, 0, PART).await?;
    let LocalAudit::Inspected { spool: report, cache } = spool.audit_local(owner, id, true).await? else {
        panic!("expected inspection")
    };
    assert_eq!(report.finding, Finding::NoVerifiedDigest);
    assert_eq!(report.observed_bytes, Some(PART as u64));
    assert_eq!(report.reserved_bytes, (2 * PART + 17) as u64);
    assert_eq!(cache.finding, Finding::NotExpected);
    let lockfile = std::fs::File::open(&lock)?;
    rustix::fs::flock(&lockfile, rustix::fs::FlockOperation::LockExclusive)?;
    assert_eq!(spool.audit_local(owner, id, false).await?, LocalAudit::Busy);
    drop(lockfile);
    let file = std::fs::OpenOptions::new().write(true).open(&data)?;
    file.set_len(PART as u64 + 1)?;
    let LocalAudit::Inspected { spool: report, .. } = spool.audit_local(owner, id, false).await? else {
        panic!("expected inspection")
    };
    assert_eq!(report.finding, Finding::UncommittedTail);
    assert_eq!(file.metadata()?.len(), PART as u64 + 1);
    file.set_len(PART as u64 - 1)?;
    let LocalAudit::Inspected { spool: report, .. } = spool.audit_local(owner, id, false).await? else {
        panic!("expected inspection")
    };
    assert_eq!(report.finding, Finding::Short);
    drop(file);
    std::fs::rename(&data, root.path().join("fixture-moved"))?;
    let LocalAudit::Inspected { spool: report, .. } = spool.audit_local(owner, id, false).await? else {
        panic!("expected inspection")
    };
    assert_eq!(report.finding, Finding::Missing);
    assert!(spool.audit_local(owner + 1, id, false).await.is_err());
    assert_eq!(
        spool.audit_budget(owner).await?.owner_reserved_bytes,
        (2 * PART + 17).to_string()
    );
    Ok(())
}

#[laravel::test]
async fn local_storage_integrity_checks_verified_spool_and_cache_without_mutation(
    _app: Application,
) -> laravel::Result<()> {
    use app::domains::transfers::durable::spool::{CacheTick, Finding, LocalAudit};
    use std::os::unix::fs::FileExt;
    let (root, spool, b) = fixture(PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::from_millis(5), Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, b).await?;
    let id = b.transfer.get();
    let owner = b.user_id;
    let key = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id}")
        .scalar::<String>()
        .await?
        .unwrap();
    let data = root.path().join(format!("{key}.data"));
    let LocalAudit::Inspected { spool: report, .. } = spool.audit_local(owner, id, true).await? else {
        panic!("expected inspection")
    };
    assert_eq!(report.finding, Finding::ContentMatches);
    let f = std::fs::OpenOptions::new().write(true).open(&data)?;
    f.write_all_at(&[255], 0)?;
    let LocalAudit::Inspected { spool: report, .. } = spool.audit_local(owner, id, true).await? else {
        panic!("expected inspection")
    };
    assert_eq!(report.finding, Finding::ContentMismatch);
    f.write_all_at(&payload(0, 1), 0)?;
    drop(f);
    spool.request_verified_retirement(owner, b.transfer).await?;
    assert_eq!(spool.retire_spools().await?.cleaned, 1);
    assert_eq!(spool.audit_budget(owner).await?.owner_reserved_bytes, "0");
    spool.request_cache(owner, id).await?;
    let LocalAudit::Inspected { spool: report, cache } = spool.audit_local(owner, id, true).await? else {
        panic!("expected inspection")
    };
    assert_eq!(report.finding, Finding::NotExpected);
    assert_eq!(cache.finding, Finding::NotStarted);
    assert_eq!(spool.fill_cache_parallel(&sim, b, 2).await?, CacheTick::Ready);
    let before = db::query!("SELECT row_to_json(c)::text FROM download_cache c WHERE object_id={id}")
        .scalar::<String>()
        .await?;
    let LocalAudit::Inspected { cache, .. } = spool.audit_local(owner, id, true).await? else {
        panic!("expected inspection")
    };
    assert_eq!(cache.finding, Finding::ContentMatches);
    let path = root.path().join(format!("{key}.cache"));
    let f = std::fs::OpenOptions::new().write(true).open(&path)?;
    f.write_all_at(&[255], 0)?;
    drop(f);
    let LocalAudit::Inspected { cache, .. } = spool.audit_local(owner, id, true).await? else {
        panic!("expected inspection")
    };
    assert_eq!(cache.finding, Finding::ContentMismatch);
    assert_eq!(
        db::query!("SELECT row_to_json(c)::text FROM download_cache c WHERE object_id={id}")
            .scalar::<String>()
            .await?,
        before
    );
    assert_eq!(
        spool.audit_budget(owner).await?.owner_reserved_bytes,
        (PART + 17).to_string()
    );
    assert_eq!(sim.publishes(), 1);
    assert_eq!(sim.deletes(), 0);
    Ok(())
}

#[laravel::test]
async fn local_storage_integrity_rejects_unsafe_paths_and_reports_budget_excess(
    _app: Application,
) -> laravel::Result<()> {
    use app::domains::transfers::durable::spool::{Finding, LocalAudit};
    let (root, spool, b) = fixture(PART + 17, 2).await?;
    let id = b.transfer.get();
    let owner = b.user_id;
    let key = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id}")
        .scalar::<String>()
        .await?
        .unwrap();
    let path = root.path().join(format!("{key}.data"));
    let fixture = root.path().join("fixture-data");
    std::fs::rename(&path, &fixture)?;
    std::os::unix::fs::symlink(&fixture, &path)?;
    let LocalAudit::Inspected { spool: report, .. } = spool.audit_local(owner, id, false).await? else {
        panic!("expected inspection")
    };
    assert_eq!(report.finding, Finding::UnsafeFile);
    assert!(std::fs::symlink_metadata(&path)?.file_type().is_symlink());
    assert_eq!(std::fs::read(&fixture)?, payload(0, PART + 17));
    let budget = spool.audit_budget(owner).await?;
    assert!(budget.global_within_limit && budget.owner_within_limit);
    // Isolated fixture deliberately bypasses admission; no bytes allocated.
    db::query!(
        "INSERT INTO upload_transfers(user_id,total_bytes,part_size,part_count,window_width,spool_key)
        VALUES({owner},67108864,524288,128,1,gen_random_uuid())"
    )
    .insert()
    .await?;
    let budget = spool.audit_budget(owner).await?;
    assert!(!budget.global_within_limit && !budget.owner_within_limit);
    assert_eq!(budget.owner_reserved_bytes, (64 * 1024 * 1024 + PART + 17).to_string());
    Ok(())
}

#[laravel::test]
async fn audit_history_deduplicates_and_requires_current_acknowledgement(_app: Application) -> laravel::Result<()> {
    use app::domains::storage::audit_history as history;
    let (_root, spool, b) = fixture(PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::from_millis(5), Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, b).await?;
    let owner = b.user_id;
    let id = b.transfer.get();
    let locator = db::query!("SELECT file_identifier FROM upload_transfers WHERE id={id}")
        .scalar::<String>()
        .await?
        .unwrap();
    db::query!("UPDATE upload_transfers SET file_identifier='synthetic-inconsistent-locator' WHERE id={id}")
        .update()
        .await?;
    history::record_catalog(owner, id).await?;
    let first = history::incidents(owner, id, 0).await?.pop().unwrap();
    assert_eq!(first.code, "provider_receipt_mismatch");
    assert_eq!(first.state, "open");
    history::record_catalog(owner, id).await?;
    let repeated = history::incidents(owner, id, 0).await?.pop().unwrap();
    assert_eq!(first.id, repeated.id);
    assert_eq!(repeated.occurrences, 2);
    assert!(
        history::acknowledge(owner, id, first.id, first.last_run_id)
            .await
            .is_err()
    );
    history::acknowledge(owner, id, repeated.id, repeated.last_run_id).await?;
    history::record_catalog(owner, id).await?;
    assert_eq!(history::incidents(owner, id, 0).await?[0].state, "acknowledged");
    db::query!("UPDATE upload_transfers SET file_identifier={locator} WHERE id={id}")
        .update()
        .await?;
    history::record_catalog(owner, id).await?;
    let resolved = history::incidents(owner, id, 0).await?.pop().unwrap();
    assert_eq!(resolved.state, "resolved");
    assert!(resolved.resolved_run_id.is_some());
    db::query!("UPDATE upload_transfers SET file_identifier='synthetic-inconsistent-locator' WHERE id={id}")
        .update()
        .await?;
    history::record_catalog(owner, id).await?;
    let reopened = history::incidents(owner, id, 0).await?.pop().unwrap();
    assert_eq!(reopened.state, "open");
    assert_eq!(reopened.occurrences, 4);
    assert_eq!(reopened.id, first.id);
    assert_eq!(reopened.resolved_run_id, None);
    let runs = history::history(owner, id, None).await?;
    assert_eq!(runs.len(), 5);
    assert!(runs.iter().all(|r| r.state == "completed"));
    assert!(runs.iter().all(|r| !r.evidence.as_ref().unwrap().contains(&locator)));
    let other = User::factory().create().await?.id as i64;
    assert!(history::history(other, id, None).await?.is_empty());
    assert!(history::incidents(other, id, 0).await?.is_empty());
    assert!(history::record_catalog(other, id).await.is_err());
    assert!(
        history::acknowledge(other, id, reopened.id, reopened.last_run_id)
            .await
            .is_err()
    );
    assert_eq!(sim.deletes(), 0);
    assert_eq!(sim.publishes(), 1);
    Ok(())
}

#[laravel::test]
async fn audit_history_never_clears_hash_incident_on_length_only_or_busy(_app: Application) -> laravel::Result<()> {
    use app::domains::storage::audit_history as history;
    use std::os::unix::fs::FileExt;
    let (root, spool, b) = fixture(PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::from_millis(5), Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, b).await?;
    let owner = b.user_id;
    let id = b.transfer.get();
    let key = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id}")
        .scalar::<String>()
        .await?
        .unwrap();
    let file = std::fs::OpenOptions::new()
        .write(true)
        .open(root.path().join(format!("{key}.data")))?;
    file.write_all_at(&[255], 0)?;
    history::record_local(&spool, owner, id, true).await?;
    let incident = history::incidents(owner, id, 0).await?.pop().unwrap();
    assert_eq!(incident.check_kind, "spool_hash");
    assert_eq!(incident.code, "content_mismatch");
    history::record_local(&spool, owner, id, false).await?;
    let lock = std::fs::File::open(root.path().join(format!("{key}.lock")))?;
    rustix::fs::flock(&lock, rustix::fs::FlockOperation::LockExclusive)?;
    history::record_local(&spool, owner, id, true).await?;
    drop(lock);
    assert_eq!(history::incidents(owner, id, 0).await?[0].state, "open");
    file.write_all_at(&payload(0, 1), 0)?;
    history::record_local(&spool, owner, id, true).await?;
    assert_eq!(history::incidents(owner, id, 0).await?[0].state, "resolved");
    assert_eq!(history::history(owner, id, None).await?.len(), 4);
    Ok(())
}

#[laravel::test]
async fn audit_history_remote_results_and_superseded_completion_are_conservative(
    _app: Application,
) -> laravel::Result<()> {
    use app::domains::{
        storage::audit_history as history,
        telegram::remote_audit::{self, Outcome},
    };
    let (_root, spool, b) = fixture(PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::from_millis(5), Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, b).await?;
    let owner = b.user_id;
    let id = b.transfer.get();
    sim.corrupt_fixture_content()?;
    assert_eq!(
        history::record_remote(owner, id, true, remote_audit::audit(&sim, b, true)).await?,
        Outcome::ContentMismatch
    );
    assert_eq!(
        history::record_remote(owner, id, false, remote_audit::audit(&sim, b, false)).await?,
        Outcome::MetadataMatches
    );
    assert_eq!(history::incidents(owner, id, 0).await?[0].state, "open");
    // Deterministic completion reordering: a newer run finishes while
    // the older observation is outstanding.
    history::record_remote(owner, id, true, async {
        history::record_remote(owner, id, true, async { Ok(Outcome::Unavailable) }).await?;
        Ok(Outcome::ContentMatches)
    })
    .await?;
    assert_eq!(history::incidents(owner, id, 0).await?[0].state, "open");
    let runs = history::history(owner, id, None).await?;
    assert_eq!(runs[1].state, "superseded");
    assert_eq!(runs[0].state, "completed");
    sim.corrupt_fixture_content()?;
    assert_eq!(
        history::record_remote(owner, id, true, remote_audit::audit(&sim, b, true)).await?,
        Outcome::ContentMatches
    );
    assert_eq!(history::incidents(owner, id, 0).await?[0].state, "resolved");
    assert_eq!(sim.publishes(), 1);
    assert_eq!(sim.deletes(), 0);
    Ok(())
}

#[laravel::test]
async fn audit_history_recovers_interrupted_runs_and_bounds_history_pages(_app: Application) -> laravel::Result<()> {
    use app::domains::storage::audit_history as history;
    let (_root, _spool, b) = empty_fixture(PART + 17, 2).await?;
    let owner = b.user_id;
    let id = b.transfer.get();
    db::query!("INSERT INTO storage_audit_runs(user_id,transfer_id,source,started_at) VALUES({owner},{id},'catalog',clock_timestamp()-interval '11 minutes')").insert().await?;
    for _ in 0..50 {
        history::record_catalog(owner, id).await?;
    }
    let first = history::history(owner, id, None).await?;
    assert_eq!(first.len(), 50);
    let second = history::history(owner, id, Some(first.last().unwrap().id)).await?;
    assert_eq!(second.len(), 1);
    assert_eq!(second[0].state, "interrupted");
    assert_eq!(second[0].evidence.as_deref(), Some("[]"));
    assert!(history::incidents(owner, id, 0).await?.is_empty());
    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn file_version_history_preserves_objects_purge_fences_and_stale_streams(
    _app: Application,
) -> laravel::Result<()> {
    use app::domains::catalog::{self, BulkItem, Edit, ItemKind, versions};
    use serde_json::json;
    let (_root, spool, b) = fixture(PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::from_millis(5), Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, b).await?;
    let owner = b.user_id;
    let old = b.transfer.get();
    let user = User::query().filter(User::id.eq(owner as u64)).first_or_fail().await?;
    let other = User::factory().create().await?;
    let target = db::query!("SELECT id FROM files WHERE user_id={owner} AND object_id={old}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let (public_id, _) = spool
        .reserve_tus(
            owner,
            FileSize::new((PART + 31) as u64)?,
            nz(PART as u32),
            nz(4000),
            nz(2),
            TusReservationOptions {
                metadata: String::new(),
                ttl_seconds: 3600,
            },
        )
        .await?;
    let new_id = durable::tus_info(owner, &public_id).await?.id;
    let new = provider::bind(owner, new_id, b.session_id).await?;
    append(&spool, new, 0, PART).await?;
    append(&spool, new, PART, PART + 31).await?;
    let sim2 = Simulator::start(new, Duration::from_millis(5), Fault::None).await?;
    assert_eq!(forward(&spool, &sim2, new, 2).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim2, new).await?;
    let replacement = new_id.get();
    let source = db::query!("SELECT id FROM files WHERE user_id={owner} AND object_id={replacement}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let path = format!("/files/{target}/versions");
    let reserved_before = spool.audit_budget(owner).await?.owner_reserved_bytes;
    _app.get(&path)
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("current_version", 1)
        .assert_json_count_at("versions", 1);
    _app.get(&path).acting_as(&other).await.assert_not_found();
    _app.post(&path)
        .acting_as(&other)
        .json(json!({"expected_version":1,"source_file_id":source.to_string(),"source_version":1}))
        .await
        .assert_not_found();
    _app.post(&path)
        .acting_as(&user)
        .json(json!({"expected_version":1,"source_file_id":source.to_string(),"source_version":2}))
        .await
        .assert_status(409);
    _app.post(&path)
        .acting_as(&user)
        .json(json!({"expected_version":1,"source_file_id":source.to_string(),"source_version":1}))
        .await
        .assert_ok()
        .assert_json_path("current_version", 2)
        .assert_json_path("versions.0.size_bytes", (PART + 31).to_string())
        .assert_json_path("versions.1.size_bytes", (PART + 17).to_string());
    _app.post(&path)
        .acting_as(&user)
        .json(json!({"expected_version":1,"restore_version":1}))
        .await
        .assert_status(409);
    _app.get(format!("/files/{target}/download?version=1"))
        .acting_as(&user)
        .await
        .assert_status(409);
    _app.post(format!("/files/{target}/download-status?version=1"))
        .acting_as(&user)
        .await
        .assert_status(409);
    _app.get(format!("/files/{target}/download"))
        .acting_as(&user)
        .await
        .assert_status(409);
    _app.get(format!("/files/{target}/download-status?version=2"))
        .acting_as(&user)
        .await
        .assert_ok();
    assert!(
        db::query!("UPDATE files SET object_id={old} WHERE id={target}")
            .update()
            .await
            .is_err()
    );
    assert!(
        db::query!("DELETE FROM file_versions WHERE file_id={target} AND version_number=1")
            .delete()
            .await
            .is_err()
    );
    assert!(
        db::query!("INSERT INTO storage_object_deletion_requests(object_id,user_id) VALUES({old},{owner})")
            .insert()
            .await
            .is_err()
    );
    assert_eq!(spool.audit_budget(owner).await?.owner_reserved_bytes, reserved_before);
    let local = app::domains::storage::reconciliation::audit_one(owner, old).await?;
    assert!(local.referenced && local.findings.is_empty());
    assert_eq!(
        app::domains::telegram::remote_audit::audit(&sim, b, false).await?,
        app::domains::telegram::remote_audit::Outcome::MetadataMatches
    );
    let copy = catalog::copy_file(&user, target, None, None).await?;
    let copied = versions::history(&user, copy).await?;
    assert_eq!(copied.current_version, 1);
    assert_eq!(copied.versions[0].size_bytes, (PART + 31).to_string());
    // Deleting the source entry must retain the replacement while history
    // and another logical copy reference it.
    catalog::edit_file(&user, source, Edit::Trash).await?;
    let removed = catalog::purge(
        &user,
        &[BulkItem {
            kind: ItemKind::File,
            id: source,
        }],
    )
    .await?;
    assert_eq!(removed.objects_pending, 0);
    _app.post(&path)
        .acting_as(&user)
        .json(json!({"expected_version":2,"restore_version":1}))
        .await
        .assert_ok()
        .assert_json_path("current_version", 3);
    let history = versions::history(&user, target).await?;
    assert_eq!(history.versions.len(), 3);
    assert_eq!(history.versions[0].size_bytes, (PART + 17).to_string());
    catalog::edit_file(&user, target, Edit::Trash).await?;
    _app.post(&path)
        .acting_as(&user)
        .json(json!({"expected_version":3,"restore_version":2}))
        .await
        .assert_not_found();
    let purged = catalog::purge(
        &user,
        &[BulkItem {
            kind: ItemKind::File,
            id: target,
        }],
    )
    .await?;
    assert_eq!(purged.objects_pending, 1);
    assert_eq!(
        db::query!("SELECT count(*) FROM file_versions WHERE file_id={target}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    catalog::edit_file(&user, copy, Edit::Trash).await?;
    assert_eq!(
        catalog::purge(
            &user,
            &[BulkItem {
                kind: ItemKind::File,
                id: copy
            }]
        )
        .await?
        .objects_pending,
        1
    );
    assert_eq!(sim.publishes(), 1);
    assert_eq!(sim2.publishes(), 1);
    assert_eq!(sim.deletes(), 0);
    assert_eq!(sim2.deletes(), 0);
    Ok(())
}

#[laravel::test]
async fn file_recovery_reconstructs_missing_spool_and_ready_cache_without_new_reservations(
    _app: Application,
) -> laravel::Result<()> {
    use app::domains::transfers::durable::spool::{CacheTick, Finding, LocalAudit, RecoveryTarget};
    let (root, spool, b) = fixture(PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::from_millis(5), Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, b).await?;
    let owner = b.user_id;
    let id = b.transfer.get();
    let key = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id}")
        .scalar::<String>()
        .await?
        .unwrap();
    let data = root.path().join(format!("{key}.data"));
    let before = spool.audit_budget(owner).await?.owner_reserved_bytes;
    let receipt = db::query!("SELECT row_to_json(t)::text FROM upload_transfers t WHERE id={id}")
        .scalar::<String>()
        .await?;
    std::fs::remove_file(&data)?;
    let session = b.session_id;
    app::domains::telegram::flood::record(owner, session, 120).await?;
    let inspections = sim.inspect_calls();
    let reads = sim.read_offsets();
    let error = spool
        .recover_missing_source(&sim, b, RecoveryTarget::Spool)
        .await
        .unwrap_err();
    assert!(matches!(
        error.downcast_ref::<publication::RemoteReadError>(),
        Some(publication::RemoteReadError::RateLimited(_))
    ));
    assert_eq!(sim.inspect_calls(), inspections);
    assert_eq!(sim.read_offsets(), reads);
    assert!(!data.exists());
    db::query!("UPDATE telegram_sessions SET flood_until=clock_timestamp()-interval '1 second' WHERE id={session}")
        .update()
        .await?;
    spool.recover_missing_source(&sim, b, RecoveryTarget::Spool).await?;
    assert_eq!(std::fs::read(&data)?, payload(0, PART + 17));
    let LocalAudit::Inspected { spool: local, .. } = spool.audit_local(owner, id, true).await? else {
        panic!("expected audit")
    };
    assert_eq!(local.finding, Finding::ContentMatches);
    assert_eq!(spool.audit_budget(owner).await?.owner_reserved_bytes, before);
    assert_eq!(
        db::query!("SELECT row_to_json(t)::text FROM upload_transfers t WHERE id={id}")
            .scalar::<String>()
            .await?,
        receipt
    );
    assert!(
        spool
            .recover_missing_source(&sim, b, RecoveryTarget::Spool)
            .await
            .is_err()
    );
    spool.request_verified_retirement(owner, b.transfer).await?;
    assert_eq!(spool.retire_spools().await?.cleaned, 1);
    spool.request_cache(owner, id).await?;
    assert_eq!(spool.fill_cache_parallel(&sim, b, 2).await?, CacheTick::Ready);
    let path = root.path().join(format!("{key}.cache"));
    let cache_row = db::query!("SELECT row_to_json(c)::text FROM download_cache c WHERE object_id={id}")
        .scalar::<String>()
        .await?;
    std::fs::remove_file(&path)?;
    spool.recover_missing_source(&sim, b, RecoveryTarget::Cache).await?;
    assert_eq!(std::fs::read(&path)?, payload(0, PART + 17));
    assert_eq!(
        db::query!("SELECT row_to_json(c)::text FROM download_cache c WHERE object_id={id}")
            .scalar::<String>()
            .await?,
        cache_row
    );
    assert_eq!(spool.audit_budget(owner).await?.owner_reserved_bytes, before);
    assert_eq!(sim.publishes(), 1);
    assert_eq!(sim.deletes(), 0);
    Ok(())
}

#[laravel::test]
async fn file_recovery_refuses_corrupt_remote_existing_file_busy_and_purged_object(
    _app: Application,
) -> laravel::Result<()> {
    use app::domains::{
        catalog::{self, BulkItem, Edit, ItemKind},
        transfers::durable::spool::RecoveryTarget,
    };
    let (root, spool, b) = fixture(PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::from_millis(5), Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, b).await?;
    let owner = b.user_id;
    let id = b.transfer.get();
    let key = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id}")
        .scalar::<String>()
        .await?
        .unwrap();
    let path = root.path().join(format!("{key}.data"));
    let before = spool.audit_budget(owner).await?.owner_reserved_bytes;
    let before_entries = std::fs::read_dir(root.path())?
        .map(|entry| entry.map(|e| e.file_name()))
        .collect::<std::io::Result<std::collections::BTreeSet<_>>>()?;
    let mut expected_entries = before_entries;
    assert!(expected_entries.remove(path.file_name().unwrap()));

    std::fs::write(&path, b"preserve synthetic damage")?;
    assert!(
        spool
            .recover_missing_source(&sim, b, RecoveryTarget::Spool)
            .await
            .is_err()
    );
    assert_eq!(std::fs::read(&path)?, b"preserve synthetic damage");
    std::fs::remove_file(&path)?;
    let guard = std::fs::File::open(root.path().join(format!("{key}.lock")))?;
    rustix::fs::flock(&guard, rustix::fs::FlockOperation::LockExclusive)?;
    assert!(
        spool
            .recover_missing_source(&sim, b, RecoveryTarget::Spool)
            .await
            .is_err()
    );
    drop(guard);
    sim.corrupt_fixture_content()?;
    assert!(
        spool
            .recover_missing_source(&sim, b, RecoveryTarget::Spool)
            .await
            .is_err()
    );
    assert!(!path.exists());
    // Stable capacity lock files remain; failed recovery must not leave
    // any new temporary file or remove the original lock inode.
    let actual_entries = std::fs::read_dir(root.path())?
        .map(|entry| entry.map(|e| e.file_name()))
        .collect::<std::io::Result<std::collections::BTreeSet<_>>>()?;
    assert_eq!(actual_entries, expected_entries);
    sim.corrupt_fixture_content()?;
    let mut wrong = b;
    wrong.account_id += 1;
    assert!(
        spool
            .recover_missing_source(&sim, wrong, RecoveryTarget::Spool)
            .await
            .is_err()
    );
    let user = User::query().filter(User::id.eq(owner as u64)).first_or_fail().await?;
    let file = db::query!("SELECT id FROM files WHERE user_id={owner}")
        .scalar::<i64>()
        .await?
        .unwrap();
    catalog::edit_file(&user, file, Edit::Trash).await?;
    catalog::purge(
        &user,
        &[BulkItem {
            kind: ItemKind::File,
            id: file,
        }],
    )
    .await?;
    assert!(
        spool
            .recover_missing_source(&sim, b, RecoveryTarget::Spool)
            .await
            .is_err()
    );
    assert!(!path.exists());
    assert_eq!(spool.audit_budget(owner).await?.owner_reserved_bytes, before);
    assert_eq!(sim.publishes(), 1);
    assert_eq!(sim.deletes(), 0);
    Ok(())
}

#[laravel::test]
async fn corrupted_source_repair_preserves_quarantine_and_reconciles_exchange_layouts(
    _app: Application,
) -> laravel::Result<()> {
    use app::domains::transfers::durable::spool::{CacheTick, RecoveryTarget};
    let (root, spool, b) = fixture(PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::from_millis(5), Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, b).await?;
    let owner = b.user_id;
    let id = b.transfer.get();
    let key = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id}")
        .scalar::<String>()
        .await?
        .unwrap();
    let data = root.path().join(format!("{key}.data"));
    let q = root.path().join(format!("{key}.quarantine-data"));
    let damaged = b"synthetic damaged spool";
    std::fs::write(&data, damaged)?;
    let receipt = db::query!("SELECT row_to_json(t)::text FROM upload_transfers t WHERE id={id}")
        .scalar::<String>()
        .await?;
    spool.recover_corrupted_source(&sim, b, RecoveryTarget::Spool).await?;
    assert_eq!(std::fs::read(&data)?, payload(0, PART + 17));
    assert_eq!(std::fs::read(&q)?, damaged);
    assert_eq!(
        spool.audit_budget(owner).await?.owner_reserved_bytes,
        (2 * (PART + 17)).to_string()
    );
    assert_eq!(
        db::query!("SELECT state FROM source_repairs WHERE object_id={id} AND target='data'")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("completed")
    );
    assert_eq!(
        db::query!("SELECT row_to_json(t)::text FROM upload_transfers t WHERE id={id}")
            .scalar::<String>()
            .await?,
        receipt
    );
    // Simulate crash after exchange before the database receipt commits.
    db::query!("UPDATE source_repairs SET state='pending',completed_at=NULL WHERE object_id={id}")
        .update()
        .await?;
    spool.recover_corrupted_source(&sim, b, RecoveryTarget::Spool).await?;
    assert_eq!(std::fs::read(&q)?, damaged);
    // Simulate crash after linking the healthy stage, before exchange.
    rustix::fs::renameat_with(
        rustix::fs::CWD,
        &data,
        rustix::fs::CWD,
        &q,
        rustix::fs::RenameFlags::EXCHANGE,
    )?;
    db::query!("UPDATE source_repairs SET state='pending',completed_at=NULL WHERE object_id={id}")
        .update()
        .await?;
    spool.recover_corrupted_source(&sim, b, RecoveryTarget::Spool).await?;
    assert_eq!(std::fs::read(&data)?, payload(0, PART + 17));
    assert_eq!(std::fs::read(&q)?, damaged);
    assert_eq!(
        db::query!("SELECT state FROM source_repairs WHERE object_id={id} AND target='data'")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("completed")
    );
    spool.request_verified_retirement(owner, b.transfer).await?;
    assert_eq!(spool.retire_spools().await?.cleaned, 1);
    spool.request_cache(owner, id).await?;
    assert_eq!(spool.fill_cache_parallel(&sim, b, 2).await?, CacheTick::Ready);
    let cache = root.path().join(format!("{key}.cache"));
    std::fs::write(&cache, b"damaged cache")?;
    spool.recover_corrupted_source(&sim, b, RecoveryTarget::Cache).await?;
    assert_eq!(std::fs::read(&cache)?, payload(0, PART + 17));
    assert_eq!(
        std::fs::read(root.path().join(format!("{key}.quarantine-cache")))?,
        b"damaged cache"
    );
    assert_eq!(
        spool.audit_budget(owner).await?.owner_reserved_bytes,
        (3 * (PART + 17)).to_string()
    );
    assert_eq!(spool.audit_orphans(None).await?.unrecognized, 0);
    assert!(spool.audit_orphans(None).await?.candidates.is_empty());
    assert_eq!(sim.publishes(), 1);
    assert_eq!(sim.deletes(), 0);
    Ok(())
}

#[laravel::test]
async fn corrupted_source_repair_retains_failed_attempt_and_enforces_quota(_app: Application) -> laravel::Result<()> {
    use app::domains::transfers::durable::spool::RecoveryTarget;
    let (root, spool, b) = fixture(PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::from_millis(5), Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, b).await?;
    let owner = b.user_id;
    let id = b.transfer.get();
    let key = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id}")
        .scalar::<String>()
        .await?
        .unwrap();
    let data = root.path().join(format!("{key}.data"));
    let q = root.path().join(format!("{key}.quarantine-data"));
    let damaged = b"damaged fixture";
    std::fs::write(&data, damaged)?;
    // Reserve all remaining budget for a synthetic unrelated transfer.
    let remaining = 64 * 1024 * 1024 - (PART + 17) as i64;
    let extra = db::query!(
        "INSERT INTO upload_transfers(user_id,total_bytes,part_size,part_count,window_width,spool_key)
        VALUES({owner},{remaining},524288,127,1,gen_random_uuid()) RETURNING id"
    )
    .insert_returning()
    .await?
    .unwrap()
    .try_get::<i64>("id")?;
    assert!(
        spool
            .recover_corrupted_source(&sim, b, RecoveryTarget::Spool)
            .await
            .is_err()
    );
    assert_eq!(
        db::query!("SELECT count(*) FROM source_repairs WHERE object_id={id}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    db::query!("DELETE FROM upload_transfers WHERE id={extra}")
        .delete()
        .await?;
    sim.corrupt_fixture_content()?;
    assert!(
        spool
            .recover_corrupted_source(&sim, b, RecoveryTarget::Spool)
            .await
            .is_err()
    );
    assert_eq!(std::fs::read(&data)?, damaged);
    assert!(!q.exists());
    assert_eq!(
        db::query!("SELECT state FROM source_repairs WHERE object_id={id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("pending")
    );
    assert_eq!(
        spool.audit_budget(owner).await?.owner_reserved_bytes,
        (2 * (PART + 17)).to_string()
    );
    sim.corrupt_fixture_content()?;
    spool.recover_corrupted_source(&sim, b, RecoveryTarget::Spool).await?;
    assert_eq!(std::fs::read(&data)?, payload(0, PART + 17));
    assert_eq!(std::fs::read(&q)?, damaged);
    Ok(())
}

#[laravel::test]
async fn quarantine_release_enforces_retention_evidence_and_reservation(_app: Application) -> laravel::Result<()> {
    use app::domains::transfers::durable::spool::{CacheTick, RecoveryTarget};
    let (root, spool, b) = fixture(PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::from_millis(5), Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, b).await?;
    let owner = b.user_id;
    let id = b.transfer.get();
    let key = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id}")
        .scalar::<String>()
        .await?
        .unwrap();
    let data = root.path().join(format!("{key}.data"));
    let q = root.path().join(format!("{key}.quarantine-data"));
    let damaged = b"synthetic damaged bytes";
    std::fs::write(&data, damaged)?;
    spool.recover_corrupted_source(&sim, b, RecoveryTarget::Spool).await?;
    let before = spool.audit_budget(owner).await?.owner_reserved_bytes;
    assert_eq!(before, (2 * (PART + 17)).to_string());
    assert!(
        spool
            .release_quarantine(owner, id, RecoveryTarget::Spool, 1)
            .await
            .is_err()
    );
    // Advance only the isolated fixture's retention timestamps.
    db::query!("UPDATE source_repairs SET started_at=clock_timestamp()-interval '26 hours',completed_at=clock_timestamp()-interval '25 hours' WHERE object_id={id}").update().await?;
    assert!(
        spool
            .release_quarantine(owner + 1, id, RecoveryTarget::Spool, 1)
            .await
            .is_err()
    );
    std::fs::write(&q, b"unexpected contents")?;
    assert!(
        spool
            .release_quarantine(owner, id, RecoveryTarget::Spool, 1)
            .await
            .is_err()
    );
    assert_eq!(std::fs::read(&q)?, b"unexpected contents");
    std::fs::write(&q, damaged)?;
    std::fs::write(&data, b"not healthy")?;
    assert!(
        spool
            .release_quarantine(owner, id, RecoveryTarget::Spool, 1)
            .await
            .is_err()
    );
    assert_eq!(std::fs::read(&q)?, damaged);
    std::fs::write(&data, payload(0, PART + 17))?;
    let lock = std::fs::File::open(root.path().join(format!("{key}.lock")))?;
    rustix::fs::flock(&lock, rustix::fs::FlockOperation::LockExclusive)?;
    assert!(
        spool
            .release_quarantine(owner, id, RecoveryTarget::Spool, 1)
            .await
            .is_err()
    );
    drop(lock);
    spool.release_quarantine(owner, id, RecoveryTarget::Spool, 1).await?;
    assert!(!q.exists());
    assert_eq!(std::fs::read(&data)?, payload(0, PART + 17));
    assert_eq!(
        spool.audit_budget(owner).await?.owner_reserved_bytes,
        (PART + 17).to_string()
    );
    assert_eq!(db::query!("SELECT count(*) FROM source_repairs WHERE object_id={id} AND released_at IS NOT NULL AND release_requested_at IS NOT NULL").scalar::<i64>().await?,Some(1));
    spool.release_quarantine(owner, id, RecoveryTarget::Spool, 1).await?;
    // Released receipt stays durable but no longer blocks missing-source repair.
    std::fs::remove_file(&data)?;
    spool.recover_missing_source(&sim, b, RecoveryTarget::Spool).await?;
    spool.request_verified_retirement(owner, b.transfer).await?;
    assert_eq!(spool.retire_spools().await?.cleaned, 1);
    spool.request_cache(owner, id).await?;
    assert_eq!(spool.fill_cache_parallel(&sim, b, 2).await?, CacheTick::Ready);
    let cache = root.path().join(format!("{key}.cache"));
    let qc = root.path().join(format!("{key}.quarantine-cache"));
    std::fs::write(&cache, b"synthetic damaged cache")?;
    spool.recover_corrupted_source(&sim, b, RecoveryTarget::Cache).await?;
    db::query!("UPDATE source_repairs SET started_at=clock_timestamp()-interval '26 hours',completed_at=clock_timestamp()-interval '25 hours' WHERE object_id={id} AND target='cache'").update().await?;
    // A missing file without recorded authorization cannot release quota.
    let renamed = root.path().join("fixture-preserved-quarantine");
    std::fs::rename(&qc, &renamed)?;
    assert!(
        spool
            .release_quarantine(owner, id, RecoveryTarget::Cache, 1)
            .await
            .is_err()
    );
    assert_eq!(spool.audit_budget(owner).await?.owner_reserved_bytes, before);
    std::fs::rename(&renamed, &qc)?;
    // Synthetic durable intent + post-unlink crash boundary. The separate
    // subprocess unit test kills a child inside the actual filesystem path.
    db::query!(
        "UPDATE source_repairs SET release_requested_at=clock_timestamp() WHERE object_id={id} AND target='cache'"
    )
    .update()
    .await?;
    std::fs::remove_file(&qc)?;
    std::fs::File::open(root.path())?.sync_all()?;
    assert_eq!(spool.audit_budget(owner).await?.owner_reserved_bytes, before);
    spool.release_quarantine(owner, id, RecoveryTarget::Cache, 1).await?;
    assert_eq!(
        spool.audit_budget(owner).await?.owner_reserved_bytes,
        (PART + 17).to_string()
    );
    assert_eq!(std::fs::read(&cache)?, payload(0, PART + 17));
    assert_eq!(sim.publishes(), 1);
    assert_eq!(sim.deletes(), 0);
    Ok(())
}

#[laravel::test]
async fn abandoned_repair_settlement_preserves_source_and_frees_only_unused_reservation(
    _app: Application,
) -> laravel::Result<()> {
    use app::domains::transfers::durable::spool::{RecoveryTarget, RepairSettlement};
    let (root, spool, b) = fixture(PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::from_millis(5), Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, b).await?;
    let id = b.transfer.get();
    let owner = b.user_id;
    let key = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id}")
        .scalar::<String>()
        .await?
        .unwrap();
    let data = root.path().join(format!("{key}.data"));
    let q = root.path().join(format!("{key}.quarantine-data"));
    let damaged = b"synthetic damaged source";
    std::fs::write(&data, damaged)?;
    sim.corrupt_fixture_content()?;
    assert!(
        spool
            .recover_corrupted_source(&sim, b, RecoveryTarget::Spool)
            .await
            .is_err()
    );
    assert_eq!(
        spool.audit_budget(owner).await?.owner_reserved_bytes,
        (2 * (PART + 17)).to_string()
    );
    assert_eq!(
        spool.settle_repair(owner, id, RecoveryTarget::Spool, 1, false).await?,
        RepairSettlement::NeedsRemoteRetry
    );
    assert!(
        spool
            .settle_repair(owner + 1, id, RecoveryTarget::Spool, 1, true)
            .await
            .is_err()
    );
    let lock = std::fs::File::open(root.path().join(format!("{key}.lock")))?;
    rustix::fs::flock(&lock, rustix::fs::FlockOperation::LockExclusive)?;
    assert!(
        spool
            .settle_repair(owner, id, RecoveryTarget::Spool, 1, true)
            .await
            .is_err()
    );
    drop(lock);
    std::fs::write(&data, b"changed after repair began")?;
    assert!(
        spool
            .settle_repair(owner, id, RecoveryTarget::Spool, 1, true)
            .await
            .is_err()
    );
    std::fs::write(&data, damaged)?;
    assert_eq!(
        spool.settle_repair(owner, id, RecoveryTarget::Spool, 1, true).await?,
        RepairSettlement::Abandoned
    );
    assert_eq!(std::fs::read(&data)?, damaged);
    assert!(!q.exists());
    assert_eq!(
        spool.audit_budget(owner).await?.owner_reserved_bytes,
        (PART + 17).to_string()
    );
    assert_eq!(
        spool.settle_repair(owner, id, RecoveryTarget::Spool, 1, true).await?,
        RepairSettlement::AlreadyTerminal
    );
    assert_eq!(
        db::query!("SELECT count(*) FROM source_repairs WHERE object_id={id} AND abandoned_at IS NOT NULL")
            .scalar::<i64>()
            .await?,
        Some(1)
    );
    assert_eq!(sim.publishes(), 1);
    assert_eq!(sim.deletes(), 0);
    Ok(())
}

#[laravel::test]
async fn abandoned_repair_settlement_finishes_verified_stage_without_provider(
    _app: Application,
) -> laravel::Result<()> {
    use app::domains::transfers::durable::spool::{RecoveryTarget, RepairSettlement};
    let (root, spool, b) = fixture(PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::from_millis(5), Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, b).await?;
    let owner = b.user_id;
    let id = b.transfer.get();
    let key = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id}")
        .scalar::<String>()
        .await?
        .unwrap();
    let data = root.path().join(format!("{key}.data"));
    let q = root.path().join(format!("{key}.quarantine-data"));
    let damaged = b"synthetic damaged source";
    std::fs::write(&data, damaged)?;
    sim.corrupt_fixture_content()?;
    assert!(
        spool
            .recover_corrupted_source(&sim, b, RecoveryTarget::Spool)
            .await
            .is_err()
    );
    // Isolated fixture reproduces the durable pre-exchange layout.
    std::fs::write(&q, b"unexpected stage")?;
    std::fs::set_permissions(&q, std::fs::Permissions::from_mode(0o600))?;
    assert!(
        spool
            .settle_repair(owner, id, RecoveryTarget::Spool, 1, false)
            .await
            .is_err()
    );
    std::fs::write(&q, payload(0, PART + 17))?;
    std::fs::File::open(&q)?.sync_all()?;
    std::fs::File::open(root.path())?.sync_all()?;
    assert!(
        spool
            .settle_repair(owner, id, RecoveryTarget::Spool, 1, true)
            .await
            .is_err()
    );
    assert_eq!(
        spool.settle_repair(owner, id, RecoveryTarget::Spool, 1, false).await?,
        RepairSettlement::Completed
    );
    assert_eq!(std::fs::read(&data)?, payload(0, PART + 17));
    assert_eq!(std::fs::read(&q)?, damaged);
    assert_eq!(
        spool.audit_budget(owner).await?.owner_reserved_bytes,
        (2 * (PART + 17)).to_string()
    );
    // A post-exchange / pre-receipt crash is independently replayable.
    db::query!("UPDATE source_repairs SET state='pending',completed_at=NULL WHERE object_id={id}")
        .update()
        .await?;
    assert_eq!(
        spool.settle_repair(owner, id, RecoveryTarget::Spool, 1, false).await?,
        RepairSettlement::Completed
    );
    assert_eq!(
        spool.settle_repair(owner, id, RecoveryTarget::Spool, 1, false).await?,
        RepairSettlement::AlreadyTerminal
    );
    assert_eq!(sim.publishes(), 1);
    assert_eq!(sim.deletes(), 0);
    Ok(())
}

#[laravel::test]
async fn repair_generations_release_then_repair_preserves_history_and_fences_old_commands(
    app: Application,
) -> laravel::Result<()> {
    use app::domains::transfers::durable::spool::{RecoveryTarget, RepairSettlement};
    let (root, spool, b) = fixture(PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::from_millis(5), Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, b).await?;
    let owner = b.user_id;
    let id = b.transfer.get();
    let key = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id}")
        .scalar::<String>()
        .await?
        .unwrap();
    let data = root.path().join(format!("{key}.data"));
    let first = root.path().join(format!("{key}.quarantine-data"));
    let second = root.path().join(format!("{key}.quarantine-data-g2"));
    std::fs::write(&data, b"first synthetic damage")?;
    spool.recover_corrupted_source(&sim, b, RecoveryTarget::Spool).await?;
    assert_eq!(std::fs::read(&first)?, b"first synthetic damage");
    assert_eq!(
        spool.audit_budget(owner).await?.owner_reserved_bytes,
        (2 * (PART + 17)).to_string()
    );
    assert!(!second.exists());
    // An active journal must remain unique even through raw SQL.
    assert!(db::query!("INSERT INTO source_repairs(object_id,user_id,target,generation,damaged_bytes,damaged_digest,reserved_bytes)
        SELECT object_id,user_id,target,2,damaged_bytes,damaged_digest,reserved_bytes FROM source_repairs WHERE object_id={id} AND generation=1").insert().await.is_err());
    db::query!("UPDATE source_repairs SET started_at=clock_timestamp()-interval '26 hours',completed_at=clock_timestamp()-interval '25 hours' WHERE object_id={id} AND generation=1").update().await?;
    spool.release_quarantine(owner, id, RecoveryTarget::Spool, 1).await?;
    assert!(!first.exists());
    let first_receipt =
        db::query!("SELECT row_to_json(r)::text FROM source_repairs r WHERE object_id={id} AND generation=1")
            .scalar::<String>()
            .await?;
    std::fs::write(&data, b"second synthetic damage")?;
    spool.recover_corrupted_source(&sim, b, RecoveryTarget::Spool).await?;
    assert_eq!(std::fs::read(&data)?, payload(0, PART + 17));
    assert_eq!(std::fs::read(&second)?, b"second synthetic damage");
    assert_eq!(
        spool.audit_budget(owner).await?.owner_reserved_bytes,
        (2 * (PART + 17)).to_string()
    );
    assert_eq!(
        db::query!("SELECT count(*) FROM source_repairs WHERE object_id={id}")
            .scalar::<i64>()
            .await?,
        Some(2)
    );
    app.command(&format!("spool:repair-status {owner} {id}"))
        .await
        .assert_successful()
        .assert_output_contains("generation=2 target=data")
        .assert_output_contains("generation=1 target=data state=released");
    app.command(&format!("spool:repair-status {owner} {id} --before 2"))
        .await
        .assert_successful()
        .assert_output_contains("generation=1 target=data state=released")
        .assert_output_missing("generation=2");
    app.command(&format!("spool:repair-status {} {id}", owner + 1))
        .await
        .assert_successful()
        .assert_output_missing("generation=");
    app.command(&format!("spool:repair-status {owner} {id} --cache"))
        .await
        .assert_successful()
        .assert_output_missing("generation=");
    spool.release_quarantine(owner, id, RecoveryTarget::Spool, 1).await?;
    assert_eq!(
        spool.settle_repair(owner, id, RecoveryTarget::Spool, 1, true).await?,
        RepairSettlement::AlreadyTerminal
    );
    assert_eq!(std::fs::read(&second)?, b"second synthetic damage");
    assert_eq!(
        db::query!("SELECT row_to_json(r)::text FROM source_repairs r WHERE object_id={id} AND generation=1")
            .scalar::<String>()
            .await?,
        first_receipt
    );
    assert!(spool.audit_orphans(None).await?.candidates.is_empty());
    assert_eq!(spool.audit_orphans(None).await?.unrecognized, 0);
    // A reappearing old quarantine is an orphan, never confused with gen 2.
    std::fs::write(&first, b"synthetic stale file")?;
    let report = spool.audit_orphans(None).await?;
    assert_eq!(report.candidates, vec![format!("{key}.quarantine-data")]);
    assert!(
        spool
            .release_quarantine(owner, id, RecoveryTarget::Spool, 1)
            .await
            .is_err()
    );
    std::fs::remove_file(&first)?;
    assert!(
        spool
            .release_quarantine(owner + 1, id, RecoveryTarget::Spool, 2)
            .await
            .is_err()
    );
    assert!(
        spool
            .release_quarantine(owner, id, RecoveryTarget::Spool, 2)
            .await
            .is_err()
    );
    db::query!("UPDATE source_repairs SET started_at=clock_timestamp()-interval '26 hours',completed_at=clock_timestamp()-interval '25 hours' WHERE object_id={id} AND generation=2").update().await?;
    spool.release_quarantine(owner, id, RecoveryTarget::Spool, 2).await?;
    assert_eq!(
        spool.audit_budget(owner).await?.owner_reserved_bytes,
        (PART + 17).to_string()
    );
    assert!(!second.exists());
    assert_eq!(sim.publishes(), 1);
    assert_eq!(sim.deletes(), 0);
    Ok(())
}

#[laravel::test]
async fn repair_generations_abandon_then_retry_keeps_old_receipt_and_new_reservation(
    _app: Application,
) -> laravel::Result<()> {
    use app::domains::transfers::durable::spool::{RecoveryTarget, RepairSettlement};
    let (root, spool, b) = fixture(PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::from_millis(5), Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, b).await?;
    let owner = b.user_id;
    let id = b.transfer.get();
    let key = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id}")
        .scalar::<String>()
        .await?
        .unwrap();
    let data = root.path().join(format!("{key}.data"));
    std::fs::write(&data, b"synthetic damage")?;
    sim.corrupt_fixture_content()?;
    assert!(
        spool
            .recover_corrupted_source(&sim, b, RecoveryTarget::Spool)
            .await
            .is_err()
    );
    assert_eq!(
        spool.settle_repair(owner, id, RecoveryTarget::Spool, 1, true).await?,
        RepairSettlement::Abandoned
    );
    let first = db::query!("SELECT row_to_json(r)::text FROM source_repairs r WHERE object_id={id} AND generation=1")
        .scalar::<String>()
        .await?;
    assert!(
        spool
            .recover_corrupted_source(&sim, b, RecoveryTarget::Spool)
            .await
            .is_err()
    );
    assert_eq!(
        spool.audit_budget(owner).await?.owner_reserved_bytes,
        (2 * (PART + 17)).to_string()
    );
    assert_eq!(
        spool.settle_repair(owner, id, RecoveryTarget::Spool, 1, true).await?,
        RepairSettlement::AlreadyTerminal
    );
    assert_eq!(
        spool.settle_repair(owner, id, RecoveryTarget::Spool, 2, false).await?,
        RepairSettlement::NeedsRemoteRetry
    );
    sim.corrupt_fixture_content()?;
    spool.recover_corrupted_source(&sim, b, RecoveryTarget::Spool).await?;
    assert_eq!(std::fs::read(&data)?, payload(0, PART + 17));
    assert_eq!(
        std::fs::read(root.path().join(format!("{key}.quarantine-data-g2")))?,
        b"synthetic damage"
    );
    assert_eq!(
        db::query!("SELECT row_to_json(r)::text FROM source_repairs r WHERE object_id={id} AND generation=1")
            .scalar::<String>()
            .await?,
        first
    );
    assert_eq!(
        db::query!("SELECT count(*) FROM source_repairs WHERE object_id={id} AND generation=2 AND state='completed'")
            .scalar::<i64>()
            .await?,
        Some(1)
    );
    assert_eq!(
        spool.audit_budget(owner).await?.owner_reserved_bytes,
        (2 * (PART + 17)).to_string()
    );
    Ok(())
}

#[laravel::test]
async fn supervisor_discovery_drives_local_tcp_pipeline_to_verified_completion(
    _app: Application,
) -> laravel::Result<()> {
    use app::domains::transfers::qos::{DispatchOrder, WorkClass};
    use app::domains::{
        networking::{proxy::ProxyRoute, proxy_registry},
        telegram::orchestration,
    };

    let (_root, spool, b) = empty_fixture(PART + 19, 2).await?;
    let route = ProxyRoute::parse("socks5://127.0.0.1:2080")?;
    let proxy = proxy_registry::create(b.user_id, "Simulator route", &route).await?;
    proxy_registry::assign(b.user_id, b.session_id, Some(proxy)).await?;
    let candidate = orchestration::candidates(0).await?.into_iter().next().unwrap();
    assert_eq!(candidate.session_id, b.session_id);
    assert!(!orchestration::is_ready(candidate, false).await?);
    let sim = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    let mut order = DispatchOrder::default();

    append(&spool, b, 0, PART).await?;
    assert!(orchestration::is_ready(candidate, false).await?);
    let (slot, class, selected) = provider::next_scheduled(b.user_id, b.session_id, b.dc_id, &order, false, true, true)
        .await?
        .unwrap();
    assert_eq!((class, selected), (WorkClass::Upload, b));
    order.dispatched(slot);
    let report = pipeline::tick(&spool, &sim, b.user_id, b.transfer, "automatic-fixture", nz(2)).await?;
    assert_eq!(report.progress.confirmed.get(), PART as u64);
    assert!(!orchestration::is_ready(candidate, false).await?);

    append(&spool, b, PART, PART + 19).await?;
    assert!(orchestration::is_ready(candidate, false).await?);
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    assert!(orchestration::is_ready(candidate, false).await?);
    let (_, class, selected) = provider::next_scheduled(b.user_id, b.session_id, b.dc_id, &order, false, true, true)
        .await?
        .unwrap();
    assert_eq!((class, selected), (WorkClass::Publish, b));
    publication::publish_and_verify(&spool, &sim, selected).await?;
    assert_eq!(sim.publishes(), 1);
    assert_eq!(sim.sends(), 2);
    assert_eq!(
        durable::read_finalization(b.user_id, b.transfer).await?.state,
        "completed"
    );
    assert!(!orchestration::is_ready(candidate, false).await?);
    assert!(orchestration::candidates(0).await?.is_empty());
    Ok(())
}

fn database_workflow_app() -> Application {
    app::testing::configure()
        .with_envs([("WORKFLOW_STORE", "database")])
        .create()
}

#[laravel::test(app = database_workflow_app)]
async fn native_copy_workflow_replays_without_duplicate_catalog_entries(app: Application) -> laravel::Result<()> {
    use app::{domains::catalog::copy_workflow, workflows::CopyCatalogFile};
    let (_root, spool, b) = fixture(64, 1).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 1).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, b).await?;
    let object = b.transfer.get();
    let owner = b.user_id;
    let source = db::query!("SELECT id FROM files WHERE user_id={owner} AND object_id={object}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let user_id = u64::try_from(owner)?;
    let user = User::find_or_fail(user_id).await?;
    let request_id = "58c5a5cc-d105-4a63-ae84-777a552c2a42";
    let make = || CopyCatalogFile {
        user_id,
        request_id: request_id.into(),
        source_file_id: source,
        target_directory_id: None,
        target_name: Some("copy.bin".into()),
    };
    let run = app.workflow(make()).await;
    run.assert_completed();
    let result = db::query!("SELECT result_file_id FROM catalog_copy_receipts WHERE user_id={owner} AND request_id=CAST({request_id} AS uuid)").scalar::<i64>().await?.unwrap();
    assert_ne!(source, result);
    app.workflow(make()).await.assert_completed_with(result);
    assert_eq!(
        copy_workflow::copy_once(&user, request_id, source, None, Some("copy.bin")).await?,
        result
    );
    assert!(
        copy_workflow::copy_once(&user, request_id, source, None, Some("different.bin"))
            .await
            .is_err()
    );
    let other = User::factory().create().await?;
    assert!(
        copy_workflow::copy_once(&other, request_id, source, None, None)
            .await
            .is_err()
    );
    assert_eq!(
        db::query!("SELECT count(*) FROM files WHERE user_id={owner} AND object_id={object}")
            .scalar::<i64>()
            .await?,
        Some(2)
    );
    assert_eq!(
        db::query!("SELECT count(*) FROM catalog_copy_receipts WHERE user_id={owner}")
            .scalar::<i64>()
            .await?,
        Some(1)
    );
    assert_eq!(
        db::query!(
            "SELECT count(*) FROM workflow_runs WHERE workflow='roxifile.catalog.copy.v1' AND status='completed'"
        )
        .scalar::<i64>()
        .await?,
        Some(2)
    );
    assert_eq!(sim.publishes(), 1);
    Ok(())
}

#[laravel::test(app = database_workflow_app)]
async fn verified_storage_cutover_preserves_source_and_rejects_mismatches(app: Application) -> laravel::Result<()> {
    use app::{domains::storage::migration, workflows::VerifiedStorageCutover};
    let (_root, spool, source) = fixture(64, 1).await?;
    let source_sim = Simulator::start(source, Duration::ZERO, Fault::None).await?;
    assert_eq!(
        forward(&spool, &source_sim, source, 1).await?,
        TickOutcome::ReadyToPublish
    );
    publication::publish_and_verify(&spool, &source_sim, source).await?;
    let owner = source.user_id;
    let user_id = u64::try_from(owner)?;
    let user = User::find_or_fail(user_id).await?;
    let source_object = source.transfer.get();
    let file_id = db::query!("SELECT id FROM files WHERE user_id={owner} AND object_id={source_object}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let session = registry::create(owner, ConnectionKind::Personal).await?;
    db::query!("UPDATE telegram_sessions SET state='authorized',telegram_account_id=987654321,verified_home_dc=2,encrypted_snapshot='simulated-test-only' WHERE id={session}").update().await?;
    let (public_id, _) = spool
        .reserve_tus(
            owner,
            FileSize::new(64)?,
            nz(PART as u32),
            nz(4000),
            nz(1),
            TusReservationOptions {
                metadata: String::new(),
                ttl_seconds: 3600,
            },
        )
        .await?;
    let destination = provider::bind(owner, durable::tus_info(owner, &public_id).await?.id, session).await?;
    append(&spool, destination, 0, 64).await?;
    let dest_sim = Simulator::start(destination, Duration::ZERO, Fault::None).await?;
    assert_eq!(
        forward(&spool, &dest_sim, destination, 1).await?,
        TickOutcome::ReadyToPublish
    );
    publication::publish_and_verify(&spool, &dest_sim, destination).await?;
    let dest_object = destination.transfer.get();
    let dest_file = db::query!("SELECT id FROM files WHERE user_id={owner} AND object_id={dest_object}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let request_id = "3ee084e3-1f91-4ce2-bac5-834f92530deb";
    let other = User::factory().create().await?;
    assert!(
        migration::cutover(&other, request_id, file_id, 1, dest_file, 1)
            .await
            .is_err()
    );
    assert!(
        migration::cutover(&user, request_id, file_id, 2, dest_file, 1)
            .await
            .is_err()
    );
    let alias = app::domains::catalog::copy_file(&user, file_id, None, Some("alias")).await?;
    assert!(
        migration::cutover(&user, request_id, file_id, 1, alias, 1)
            .await
            .is_err()
    );
    // A real independently published object with different bytes must not
    // be eligible for cutover, even with an authorized destination account.
    let (different_public_id, _) = spool
        .reserve_tus(
            owner,
            FileSize::new(64)?,
            nz(PART as u32),
            nz(4000),
            nz(1),
            TusReservationOptions {
                metadata: String::new(),
                ttl_seconds: 3600,
            },
        )
        .await?;
    let different = provider::bind(owner, durable::tus_info(owner, &different_public_id).await?.id, session).await?;
    let ingress = durable::acquire_ingress(owner, different.transfer, 60).await?;
    spool.append_ingress(&ingress, ByteCount::ZERO, vec![7; 64]).await?;
    durable::release_ingress(&ingress).await?;
    let different_sim = Simulator::start(different, Duration::ZERO, Fault::None).await?;
    assert_eq!(
        forward(&spool, &different_sim, different, 1).await?,
        TickOutcome::ReadyToPublish
    );
    publication::publish_and_verify(&spool, &different_sim, different).await?;
    let different_object = different.transfer.get();
    let different_file = db::query!("SELECT id FROM files WHERE user_id={owner} AND object_id={different_object}")
        .scalar::<i64>()
        .await?
        .unwrap();
    assert!(
        migration::cutover(&user, request_id, file_id, 1, different_file, 1)
            .await
            .is_err()
    );
    let make = || VerifiedStorageCutover {
        user_id,
        request_id: request_id.into(),
        file_id,
        source_version: 1,
        destination_file_id: dest_file,
        destination_version: 1,
    };
    app.workflow(make()).await.assert_completed_with(2i32);
    app.workflow(make()).await.assert_completed_with(2i32);
    assert_eq!(
        migration::cutover(&user, request_id, file_id, 1, dest_file, 1).await?,
        2
    );
    assert!(
        migration::cutover(&user, request_id, file_id, 1, alias, 1)
            .await
            .is_err()
    );
    assert_eq!(
        db::query!("SELECT object_id FROM files WHERE id={file_id} AND user_id={owner}")
            .scalar::<i64>()
            .await?,
        Some(dest_object)
    );
    assert_eq!(
        db::query!(
            "SELECT object_id FROM file_versions WHERE file_id={file_id} AND user_id={owner} AND version_number=1"
        )
        .scalar::<i64>()
        .await?,
        Some(source_object)
    );
    assert_eq!(
        db::query!("SELECT count(*) FROM file_versions WHERE file_id={file_id} AND user_id={owner}")
            .scalar::<i64>()
            .await?,
        Some(2)
    );
    assert_eq!(
        db::query!("SELECT count(*) FROM storage_objects WHERE user_id={owner}")
            .scalar::<i64>()
            .await?,
        Some(3)
    );
    assert_eq!(db::query!("SELECT count(*) FROM workflow_runs WHERE workflow='roxifile.storage.verified-cutover.v1' AND status='completed'").scalar::<i64>().await?, Some(2));
    assert_eq!(source_sim.publishes(), 1);
    assert_eq!(dest_sim.publishes(), 1);
    Ok(())
}

/// A real refused loopback TCP connection proves that no part frame was
/// dispatched. Resume on a fresh client using the same persisted provider file.
#[laravel::test(app = isolated_tus_app)]
async fn network_interruption_http_tus_resumes_from_durable_ack(app: Application) -> laravel::Result<()> {
    use app::config::SpoolStorage;
    use laravel::http::Method;
    use sha2::{Digest, Sha256};
    use simulator::SimulatorClient;
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id)?;
    let session = registry::create(owner, ConnectionKind::Personal).await?;
    db::query!("UPDATE telegram_sessions SET state='authorized',telegram_account_id=123456789,verified_home_dc=2,encrypted_snapshot='simulated-test-only' WHERE id={session}").update().await?;
    let size = 2 * PART + 17;
    let created = app
        .post("/tus")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", size.to_string())
        .header("roxifile-telegram-session", session.to_string())
        .await;
    created.assert_created();
    let location = created.header("location").unwrap().to_owned();
    let id = durable::tus_info(owner, location.rsplit('/').next().unwrap()).await?.id;
    let key = id.get();
    let binding = provider::read(owner, id).await?.unwrap();
    let spool = app.config().section::<SpoolStorage>().open()?;
    let sim = Simulator::start(binding, Duration::ZERO, Fault::None).await?;
    app.patch(&location)
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("upload-offset", "0")
        .header("content-type", "application/offset+octet-stream")
        .body(payload(0, PART))
        .await
        .assert_no_content();
    let client = SimulatorClient::new(sim.address(), binding)?;
    let first = pipeline::tick(&spool, &client, owner, id, "network-first", nz(1)).await?;
    assert_eq!(first.progress.confirmed.get(), PART as u64);
    assert_eq!(sim.sends(), 1);
    let provider_id = db::query!("SELECT provider_upload_id FROM upload_transfers WHERE id={key}")
        .scalar::<String>()
        .await?
        .unwrap();
    let first_fence = db::query!("SELECT fence FROM upload_transfers WHERE id={key}")
        .scalar::<i64>()
        .await?
        .unwrap();
    app.patch(&location)
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("upload-offset", PART.to_string())
        .header("content-type", "application/offset+octet-stream")
        .body(payload(PART, 2 * PART))
        .await
        .assert_no_content();

    // Reserve a loopback address without listening: connect is refused
    // before any frame can be sent, while the real simulator retains part 0.
    let socket = tokio::net::TcpSocket::new_v4()?;
    socket.bind("127.0.0.1:0".parse().unwrap())?;
    let disconnected = SimulatorClient::new(socket.local_addr()?, binding)?;
    let failed = pipeline::tick(&spool, &disconnected, owner, id, "network-disconnected", nz(1)).await?;
    assert_eq!(failed.outcome, TickOutcome::RetryScheduled);
    assert_eq!(failed.progress.confirmed.get(), PART as u64);
    assert_eq!(sim.sends(), 1);
    let row=db::query!("SELECT state,retry_class,retry_count,retry_at>clock_timestamp() AS waiting,fence,lease_owner IS NULL AS released FROM upload_transfers WHERE id={key}").select_one().await?.unwrap();
    assert_eq!(row.try_get::<String>("state")?, "retry_waiting");
    assert_eq!(row.try_get::<String>("retry_class")?, "network");
    assert_eq!(row.try_get::<i32>("retry_count")?, 1);
    assert!(row.try_get::<bool>("waiting")? && row.try_get::<bool>("released")?);
    assert!(row.try_get::<i64>("fence")? > first_fence);
    assert!(provider::next_ready(owner, session, 2).await?.is_none());
    assert!(
        pipeline::tick(&spool, &client, owner, id, "too-early", nz(1))
            .await
            .is_err()
    );
    app.get("/transfers/status")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("uploads.0.retry_class", "network")
        .assert_json_path("uploads.0.confirmed_bytes", PART.to_string());

    // Browser ingress is independently fenced and remains resumable.
    app.patch(&location)
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("upload-offset", (2 * PART).to_string())
        .header("content-type", "application/offset+octet-stream")
        .body(payload(2 * PART, size))
        .await
        .assert_no_content();
    assert_eq!(
        app.request(Method::HEAD, &location)
            .acting_as(&user)
            .header("tus-resumable", "1.0.0")
            .await
            .header("upload-offset"),
        Some(size.to_string().as_str())
    );
    drop(disconnected);
    drop(socket);
    drop(client);
    drop(spool);
    // Advance only the test retry deadline, not the persisted ACK or generation.
    db::query!("UPDATE upload_transfers SET retry_at=clock_timestamp()-interval '1 second' WHERE id={key}")
        .update()
        .await?;
    let spool = app.config().section::<SpoolStorage>().open()?;
    let restarted = SimulatorClient::new(sim.address(), binding)?;
    assert_eq!(provider::next_ready(owner, session, 2).await?, Some(binding));
    let final_batch = pipeline::tick(&spool, &restarted, owner, id, "network-restarted", nz(2)).await?;
    assert_eq!(final_batch.outcome, TickOutcome::ReadyToPublish);
    assert_eq!(final_batch.progress.generation, first.progress.generation);
    assert_eq!(final_batch.progress.confirmed.get(), size as u64);
    assert_eq!(sim.sends(), 3);
    let mut acked = sim.acknowledged_order();
    acked.sort_unstable();
    assert_eq!(acked, vec![0, 1, 2]);
    assert_eq!(
        db::query!("SELECT provider_upload_id FROM upload_transfers WHERE id={key}")
            .scalar::<String>()
            .await?,
        Some(provider_id)
    );
    publication::publish_and_verify(&spool, &sim, binding).await?;
    assert_eq!(sim.publishes(), 1);
    assert!(publication::publish_and_verify(&spool, &sim, binding).await.is_err());
    assert_eq!(sim.publishes(), 1);
    let expected = Sha256::digest(payload(0, size)).to_vec();
    let row = db::query!("SELECT state,source_digest,verified_digest FROM upload_transfers WHERE id={key}")
        .select_one()
        .await?
        .unwrap();
    assert_eq!(row.try_get::<String>("state")?, "completed");
    assert_eq!(row.try_get::<Vec<u8>>("source_digest")?, expected);
    assert_eq!(row.try_get::<Vec<u8>>("verified_digest")?, expected);
    app.get("/files/verified")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_count_at("data", 1);
    Ok(())
}

/// Test-only SOCKS5 server. Only the exact loopback simulator address is
/// permitted; no proxy DNS or external forwarding is possible.
#[derive(Clone, Copy)]
enum SocksFailureMode {
    Forward,
    RejectConnect,
    DropSecondReply,
    CutSecondRequest,
}
struct SocksFailureFixture {
    address: std::net::SocketAddr,
    connections: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    task: tokio::task::JoinHandle<()>,
}
impl SocksFailureFixture {
    async fn start(destination: std::net::SocketAddr, mode: SocksFailureMode) -> std::io::Result<Self> {
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        assert!(destination.ip().is_loopback() && destination.is_ipv4());
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
        let address = listener.local_addr()?;
        let connections = Arc::new(AtomicUsize::new(0));
        let count = connections.clone();
        let task = tokio::spawn(async move {
            let mut clients = tokio::task::JoinSet::new();
            loop {
                tokio::select! {
                    conn=listener.accept()=>{
                        let Ok((mut incoming,_))=conn else {break;};
                        let index=count.fetch_add(1,Ordering::SeqCst);
                        clients.spawn(async move {
                            let mut greeting=[0u8;3];
                            incoming.read_exact(&mut greeting).await?;
                            if greeting!=[5,1,0] {return Err(std::io::Error::other("unexpected SOCKS5 greeting"));}
                            incoming.write_all(&[5,0]).await?;
                            let mut request=[0u8;10];
                            incoming.read_exact(&mut request).await?;
                            let std::net::SocketAddr::V4(expected)=destination else {unreachable!()};
                            if request[..4]!=[5,1,0,1] || request[4..8]!=expected.ip().octets() || request[8..]!=expected.port().to_be_bytes() {
                                return Err(std::io::Error::other("unexpected SOCKS target"));
                            }
                            if matches!(mode,SocksFailureMode::RejectConnect) {
                                incoming.write_all(&[5,5,0,1,0,0,0,0,0,0]).await?;
                                return Ok(());
                            }
                            let mut outgoing=tokio::net::TcpStream::connect(destination).await?;
                            incoming.write_all(&[5,0,0,1,0,0,0,0,0,0]).await?;
                            if matches!(mode,SocksFailureMode::CutSecondRequest) && index==1 {
                                // Forward only the valid header and 8192 payload
                                // bytes; close both sockets before a full frame.
                                let n=incoming.read_u32().await?;
                                assert!((1..=8192).contains(&n));
                                let mut header=vec![0;n as usize];
                                incoming.read_exact(&mut header).await?;
                                let bytes=incoming.read_u32().await?;
                                assert!(bytes>8192);
                                let mut partial=vec![0;8192];
                                incoming.read_exact(&mut partial).await?;
                                outgoing.write_u32(n).await?;
                                outgoing.write_all(&header).await?;
                                outgoing.write_u32(bytes).await?;
                                outgoing.write_all(&partial).await?;
                                outgoing.shutdown().await?;
                                incoming.shutdown().await?;
                            } else if matches!(mode,SocksFailureMode::DropSecondReply) && index==1 {
                                // Read the first upstream reply byte, proving the
                                // simulator accepted the frame, but forward no reply.
                                let (mut client_read,_)=incoming.split();
                                let (mut upstream_read,mut upstream_write)=outgoing.split();
                                tokio::select! {
                                    result=tokio::io::copy(&mut client_read,&mut upstream_write)=>{result?;}
                                    result=upstream_read.read_u8()=>{result?;}
                                }
                            } else {
                                tokio::io::copy_bidirectional(&mut incoming,&mut outgoing).await?;
                            }
                            Ok::<(),std::io::Error>(())
                        });
                    }
                    _=clients.join_next(),if !clients.is_empty()=>{}
                }
            }
        });
        Ok(Self {
            address,
            connections,
            task,
        })
    }
    fn count(&self) -> usize {
        self.connections.load(std::sync::atomic::Ordering::SeqCst)
    }
}
impl Drop for SocksFailureFixture {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[laravel::test]
async fn interrupted_telegram_partial_upload_request_is_not_proof_of_safe_retry(
    _app: Application,
) -> laravel::Result<()> {
    use simulator::SimulatorClient;
    let (_root, spool, b) = fixture(3 * PART, 1).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    let proxy = SocksFailureFixture::start(sim.address(), SocksFailureMode::CutSecondRequest).await?;
    let client = SimulatorClient::via_proxy(proxy.address, sim.address(), b)?;
    let first = pipeline::tick(&spool, &client, b.user_id, b.transfer, "before-cut", nz(1)).await?;
    assert_eq!(first.progress.confirmed.get(), PART as u64);
    let cut = pipeline::tick(&spool, &client, b.user_id, b.transfer, "partial-frame", nz(1)).await?;
    assert_eq!(cut.outcome, TickOutcome::ReviewRequired);
    assert_eq!(cut.sample.proxy_failures, 1);
    assert_eq!(cut.sample.retryable_failures, 0);
    assert_eq!(cut.progress, first.progress);
    assert_eq!(proxy.count(), 2);
    // The simulator could not parse/accept the second complete frame,
    // but that remote fact is NOT an authorized negative reply.
    assert_eq!(sim.sends(), 1);
    let id = b.transfer.get();
    assert_eq!(db::query!("SELECT count(*) FROM upload_transfer_parts WHERE transfer_id={id} AND part_index=1 AND acknowledged_at IS NULL AND retry_evidence IS NULL").scalar::<i64>().await?,Some(1));
    assert_eq!(durable::read_finalization(b.user_id, b.transfer).await?.state, "paused");
    assert!(provider::next_ready(b.user_id, b.session_id, b.dc_id).await?.is_none());
    assert!(
        pipeline::tick(&spool, &sim, b.user_id, b.transfer, "new-route", nz(1))
            .await
            .is_err()
    );
    assert!(durable::request_spool_cleanup(b.user_id, b.transfer).await.is_err());
    assert_eq!((sim.sends(), sim.publishes()), (1, 0));
    Ok(())
}

#[laravel::test]
async fn proxy_switch_drains_publication_and_cache_before_next_socks_route(_app: Application) -> laravel::Result<()> {
    use app::domains::networking::{
        proxy::{ProxyFile, ProxyRoute},
        proxy_registry,
    };
    use app::domains::transfers::durable::spool::CacheTick;
    use simulator::SimulatorClient;
    let (root, spool, b) = fixture(3 * PART + 17, 4).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    let old = SocksFailureFixture::start(sim.address(), SocksFailureMode::Forward).await?;
    let new = SocksFailureFixture::start(sim.address(), SocksFailureMode::Forward).await?;
    let third = SocksFailureFixture::start(sim.address(), SocksFailureMode::Forward).await?;
    let private = tempfile::tempdir()?;
    std::fs::set_permissions(private.path(), PermissionsExt::from_mode(0o700))?;
    let path = private.path().join("proxy");
    replace_proxy_fixture(&path, old.address)?;
    let control = ProxyFile::open(&path)?;
    let connect = |route: &ProxyRoute| {
        SimulatorClient::via_proxy(
            route.as_str().strip_prefix("socks5://").unwrap().parse().unwrap(),
            sim.address(),
            b,
        )
    };
    let initial = connect(&control.read()?)?;
    let owner = b.user_id;
    let session = b.session_id;
    let id = b.transfer.get();
    let lease = registry::acquire(owner, session).await?;
    let fence = registry::info(owner, session).await?.fence;
    // Register the same three routes independently of the file-control path.
    // These are real owner-scoped route records, not MTProto credentials.
    let old_id = proxy_registry::create(owner, "QA old", &control.read()?).await?;
    proxy_registry::assign(owner, session, Some(old_id)).await?;
    let report = pipeline::tick(&spool, &initial, owner, b.transfer, "proxy-publication-upload", nz(4)).await?;
    assert_eq!(report.outcome, TickOutcome::ReadyToPublish);
    assert_eq!(old.count(), 4);
    let held = HeldRead::new(&initial, 0);
    let (result, changed) = tokio::join!(publication::publish_and_verify(&spool, &held, b), async {
        let result = tokio::time::timeout(Duration::from_secs(8), async {
            held.arrived.notified().await;
            assert_eq!(sim.publishes(), 1);
            assert_eq!(durable::read_finalization(owner, b.transfer).await?.state, "verifying");
            replace_proxy_fixture(&path, new.address)?;
            let route = control.read()?;
            let next = proxy_registry::create(owner, "QA new", &route).await?;
            proxy_registry::assign(owner, session, Some(next)).await?;
            assert_eq!(new.count(), 0);
            assert!(registry::acquire(owner, session).await.is_err());
            Ok::<_, laravel::Error>(())
        })
        .await;
        held.release.notify_one();
        result?
    });
    changed?;
    result?;
    assert_eq!(sim.publishes(), 1);
    assert_eq!(new.count(), 0);
    assert_eq!(durable::read_finalization(owner, b.transfer).await?.state, "completed");
    let old_count = old.count();
    assert!(old_count > 4);
    drop(initial);
    durable::request_spool_cleanup(owner, b.transfer).await?;
    let cleanup = durable::acquire_cleanup(owner, b.transfer, "proxy-cache-fixture", 60).await?;
    spool.cleanup(&cleanup).await?;
    spool.request_cache(owner, id).await?;
    let client = connect(&control.read()?)?;
    assert_eq!(spool.fill_cache(&client, b).await?, CacheTick::Progress);
    assert!(new.count() > 0);
    assert_eq!(spool.cache_status(owner, id).await?.confirmed_bytes, PART.to_string());
    let held = HeldRead::new(&client, PART as i64);
    let (result, changed) = tokio::join!(spool.fill_cache(&held, b), async {
        let result = tokio::time::timeout(Duration::from_secs(8), async {
            held.arrived.notified().await;
            replace_proxy_fixture(&path, third.address)?;
            let next = proxy_registry::create(owner, "QA third", &control.read()?).await?;
            proxy_registry::assign(owner, session, Some(next)).await?;
            assert_eq!(third.count(), 0);
            assert_eq!(spool.cache_status(owner, id).await?.confirmed_bytes, PART.to_string());
            assert!(registry::acquire(owner, session).await.is_err());
            Ok::<_, laravel::Error>(())
        })
        .await;
        held.release.notify_one();
        result?
    });
    changed?;
    assert_eq!(result?, CacheTick::Progress);
    assert_eq!(
        spool.cache_status(owner, id).await?.confirmed_bytes,
        (2 * PART).to_string()
    );
    let new_count = new.count();
    drop(client);
    let client = connect(&control.read()?)?;
    let before = sim.read_offsets().len();
    assert_eq!(spool.fill_cache_parallel(&client, b, 2).await?, CacheTick::Ready);
    let mut offsets = sim.read_offsets()[before..].to_vec();
    offsets.sort_unstable();
    assert_eq!(offsets, vec![(2 * PART) as i64, (3 * PART) as i64]);
    assert!(third.count() > 0);
    assert_eq!((old.count(), new.count()), (old_count, new_count));
    assert_eq!((sim.sends(), sim.publishes()), (4, 1));
    let key = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id}")
        .scalar::<String>()
        .await?
        .unwrap();
    assert_eq!(
        std::fs::read(root.path().join(format!("{key}.cache")))?,
        payload(0, 3 * PART + 17)
    );
    assert_eq!(
        durable::read_progress(owner, b.transfer).await?.generation,
        report.progress.generation
    );
    assert_eq!(provider::read(owner, b.transfer).await?, Some(b));
    assert_eq!(registry::info(owner, session).await?.fence, fence);
    assert!(registry::acquire(owner, session).await.is_err());
    registry::release(&lease).await?;
    println!(
        "PROXY_DRAIN_RESULT old_publication_drained=true cache_prefix=1048576 new_ranges_only=true route_connections={old_count},{new_count},{} sends=4 publications=1",
        third.count()
    );
    Ok(())
}

#[laravel::test]
async fn proxy_failure_before_dispatch_recovers_on_authorized_route_without_replaying_ack(
    _app: Application,
) -> laravel::Result<()> {
    use app::domains::networking::{proxy::ProxyRoute, proxy_registry};
    use sha2::{Digest, Sha256};
    use simulator::SimulatorClient;
    let (_root, spool, b) = fixture(2 * PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    let first = SocksFailureFixture::start(sim.address(), SocksFailureMode::Forward).await?;
    let broken = SocksFailureFixture::start(sim.address(), SocksFailureMode::RejectConnect).await?;
    let replacement = SocksFailureFixture::start(sim.address(), SocksFailureMode::Forward).await?;
    let create_route = |addr| ProxyRoute::parse(&format!("socks5://{addr}"));
    let owner = b.user_id;
    let session = b.session_id;
    let id = b.transfer.get();
    let good_id = proxy_registry::create(owner, "First QA route", &create_route(first.address)?).await?;
    let bad_id = proxy_registry::create(owner, "Rejected QA route", &create_route(broken.address)?).await?;
    let next_id = proxy_registry::create(owner, "Replacement QA route", &create_route(replacement.address)?).await?;
    proxy_registry::assign(owner, session, Some(good_id)).await?;
    let lease = registry::acquire(owner, session).await?;
    let fence = registry::info(owner, session).await?.fence;
    let assigned_client = |route: ProxyRoute| {
        SimulatorClient::via_proxy(
            route.as_str().strip_prefix("socks5://").unwrap().parse().unwrap(),
            sim.address(),
            b,
        )
    };
    let initial = assigned_client(proxy_registry::assigned(owner, session).await?.route)?;
    let first_report = pipeline::tick(&spool, &initial, owner, b.transfer, "first-proxy", nz(1)).await?;
    assert_eq!(first_report.progress.confirmed.get(), PART as u64);
    assert_eq!(first.count(), 1);
    let provider_id = db::query!("SELECT provider_upload_id FROM upload_transfers WHERE id={id}")
        .scalar::<String>()
        .await?
        .unwrap();
    drop(initial);
    proxy_registry::assign(owner, session, Some(bad_id)).await?;
    let failed_client = assigned_client(proxy_registry::assigned(owner, session).await?.route)?;
    let failed = pipeline::tick(&spool, &failed_client, owner, b.transfer, "failed-proxy", nz(1)).await?;
    assert_eq!(failed.outcome, TickOutcome::RetryScheduled);
    assert_eq!(failed.sample.proxy_failures, 1);
    assert_eq!(failed.sample.retryable_failures, 1);
    assert_eq!(failed.sample.acknowledged_bytes, 0);
    assert_eq!(failed.progress.confirmed.get(), PART as u64);
    assert_eq!(broken.count(), 1);
    assert_eq!(sim.sends(), 1);
    let row = db::query!(
        "SELECT retry_class,retry_count,retry_at>clock_timestamp() AS waiting FROM upload_transfers WHERE id={id}"
    )
    .select_one()
    .await?
    .unwrap();
    assert_eq!(row.try_get::<String>("retry_class")?, "proxy");
    assert_eq!(row.try_get::<i32>("retry_count")?, 1);
    assert!(row.try_get::<bool>("waiting")?);
    assert!(provider::next_ready(owner, session, b.dc_id).await?.is_none());
    drop(failed_client);
    // Disabled or foreign routes cannot be selected as implicit fallbacks.
    proxy_registry::configure(owner, bad_id, false, false).await?;
    assert!(proxy_registry::assigned(owner, session).await.is_err());
    let other = i64::try_from(User::factory().create().await?.id)?;
    let foreign = proxy_registry::create(other, "Foreign QA route", &create_route(replacement.address)?).await?;
    assert!(proxy_registry::assign(owner, session, Some(foreign)).await.is_err());
    assert_eq!(replacement.count(), 0);
    proxy_registry::assign(owner, session, Some(next_id)).await?;
    let recovered = assigned_client(proxy_registry::assigned(owner, session).await?.route)?;
    assert!(
        pipeline::tick(&spool, &recovered, owner, b.transfer, "early-proxy", nz(1))
            .await
            .is_err()
    );
    assert_eq!(replacement.count(), 0);
    db::query!("UPDATE upload_transfers SET retry_at=clock_timestamp()-interval '1 second' WHERE id={id}")
        .update()
        .await?;
    assert_eq!(provider::next_ready(owner, session, b.dc_id).await?, Some(b));
    let resumed = pipeline::tick(&spool, &recovered, owner, b.transfer, "replacement-proxy", nz(2)).await?;
    assert_eq!(resumed.outcome, TickOutcome::ReadyToPublish);
    assert_eq!(resumed.progress.generation, first_report.progress.generation);
    assert_eq!(replacement.count(), 2);
    assert_eq!(first.count(), 1);
    assert_eq!(sim.sends(), 3);
    assert_eq!(
        db::query!("SELECT provider_upload_id FROM upload_transfers WHERE id={id}")
            .scalar::<String>()
            .await?,
        Some(provider_id)
    );
    let mut acked = sim.acknowledged_order();
    acked.sort_unstable();
    assert_eq!(acked, vec![0, 1, 2]);
    assert!(registry::acquire(owner, session).await.is_err());
    assert_eq!(registry::info(owner, session).await?.fence, fence);
    // Existing simulator publication verifies the exact remote object, not real MTProto.
    publication::publish_and_verify(&spool, &sim, b).await?;
    assert_eq!(sim.publishes(), 1);
    let expected = Sha256::digest(payload(0, 2 * PART + 17)).to_vec();
    assert_eq!(
        db::query!("SELECT verified_digest FROM upload_transfers WHERE id={id}")
            .scalar::<Vec<u8>>()
            .await?,
        Some(expected)
    );
    assert!(publication::publish_and_verify(&spool, &sim, b).await.is_err());
    assert_eq!(sim.publishes(), 1);
    drop(recovered);
    registry::release(&lease).await?;
    Ok(())
}

#[laravel::test]
async fn proxy_failure_after_dispatch_keeps_ack_and_blocks_unsafe_replay(_app: Application) -> laravel::Result<()> {
    use app::domains::networking::{proxy::ProxyRoute, proxy_registry};
    use simulator::SimulatorClient;
    let (_root, spool, b) = fixture(3 * PART, 1).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    let old = SocksFailureFixture::start(sim.address(), SocksFailureMode::DropSecondReply).await?;
    let new = SocksFailureFixture::start(sim.address(), SocksFailureMode::Forward).await?;
    let owner = b.user_id;
    let session = b.session_id;
    let id = b.transfer.get();
    let old_id = proxy_registry::create(
        owner,
        "Old QA route",
        &ProxyRoute::parse(&format!("socks5://{}", old.address))?,
    )
    .await?;
    let new_id = proxy_registry::create(
        owner,
        "New QA route",
        &ProxyRoute::parse(&format!("socks5://{}", new.address))?,
    )
    .await?;
    proxy_registry::assign(owner, session, Some(old_id)).await?;
    let lease = registry::acquire(owner, session).await?;
    let fence = registry::info(owner, session).await?.fence;
    let first = SimulatorClient::via_proxy(old.address, sim.address(), b)?;
    let progress = pipeline::tick(&spool, &first, owner, b.transfer, "proxy-ack", nz(1)).await?;
    assert_eq!(progress.progress.confirmed.get(), PART as u64);
    let result = pipeline::tick(&spool, &first, owner, b.transfer, "proxy-lost-reply", nz(1)).await?;
    assert_eq!(result.outcome, TickOutcome::ReviewRequired);
    assert_eq!(result.sample.proxy_failures, 1);
    assert_eq!(result.sample.retryable_failures, 0);
    assert_eq!(result.sample.acknowledged_bytes, 0);
    assert_eq!(result.progress.confirmed.get(), PART as u64);
    assert_eq!(result.progress.generation, progress.progress.generation);
    assert_eq!(sim.sends(), 2);
    let row = db::query!("SELECT state,retry_class,retry_count,spool_state FROM upload_transfers WHERE id={id}")
        .select_one()
        .await?
        .unwrap();
    assert_eq!(row.try_get::<String>("state")?, "paused");
    assert_eq!(row.try_get::<String>("retry_class")?, "proxy");
    assert_eq!(row.try_get::<i32>("retry_count")?, 0);
    assert_eq!(row.try_get::<String>("spool_state")?, "retained");
    drop(first);
    proxy_registry::assign(owner, session, Some(new_id)).await?;
    let replacement = SimulatorClient::via_proxy(new.address, sim.address(), b)?;
    assert!(provider::next_ready(owner, session, b.dc_id).await?.is_none());
    assert!(
        pipeline::tick(&spool, &replacement, owner, b.transfer, "proxy-replay", nz(1))
            .await
            .is_err()
    );
    assert!(publication::publish_and_verify(&spool, &sim, b).await.is_err());
    assert_eq!(new.count(), 0);
    assert_eq!(sim.sends(), 2);
    assert_eq!(sim.publishes(), 0);
    // Both parts were accepted remotely, but only part zero was ACKed durably.
    assert_eq!(sim.acknowledged_order(), vec![0, 1]);
    assert_eq!(
        db::query!("SELECT count(*) FROM upload_transfer_parts WHERE transfer_id={id} AND acknowledged_at IS NOT NULL")
            .scalar::<i64>()
            .await?,
        Some(1)
    );
    assert_eq!(registry::info(owner, session).await?.fence, fence);
    assert!(registry::acquire(owner, session).await.is_err());
    drop(replacement);
    registry::release(&lease).await?;
    Ok(())
}

#[laravel::test]
async fn temporary_provider_exhaustion_preserves_transfer_and_blocks_dispatch(
    _app: Application,
) -> laravel::Result<()> {
    let (_root, spool, b) = fixture(PART + 17, 1).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::TemporaryAlways).await?;
    let id = b.transfer.get();
    for attempt in 1..=6 {
        let report = pipeline::tick(&spool, &sim, b.user_id, b.transfer, "temporary-provider", nz(1)).await?;
        assert_eq!(report.progress.confirmed.get(), 0);
        let row = db::query!(
            "SELECT state,retry_class,retry_count,lease_owner IS NULL AS released FROM upload_transfers WHERE id={id}"
        )
        .select_one()
        .await?
        .unwrap();
        assert_eq!(row.try_get::<String>("retry_class")?, "temporary_provider");
        assert!(row.try_get::<bool>("released")?);
        if attempt <= 5 {
            assert_eq!(report.outcome, TickOutcome::RetryScheduled);
            assert_eq!(row.try_get::<i32>("retry_count")?, attempt);
            assert_eq!(row.try_get::<String>("state")?, "retry_waiting");
            let expected = 5_i64 * 2_i64.pow((attempt - 1) as u32);
            let actual = db::query!(
                "SELECT round(extract(epoch FROM (retry_at-updated_at)))::bigint FROM upload_transfers WHERE id={id}"
            )
            .scalar::<i64>()
            .await?
            .unwrap();
            assert!((expected..=expected + ((expected + 3) / 4)).contains(&actual));
            assert!(provider::next_ready(b.user_id, b.session_id, b.dc_id).await?.is_none());

            db::query!("UPDATE upload_transfers SET retry_at=clock_timestamp()-interval '1 second' WHERE id={id}")
                .update()
                .await?;
        } else {
            assert_eq!(report.outcome, TickOutcome::ReviewRequired);
            assert_eq!(row.try_get::<String>("state")?, "paused");
        }
    }
    assert!(provider::next_ready(b.user_id, b.session_id, b.dc_id).await?.is_none());
    assert!(
        pipeline::tick(&spool, &sim, b.user_id, b.transfer, "blocked", nz(1))
            .await
            .is_err()
    );
    assert_eq!(sim.sends(), 6);
    assert_eq!(sim.publishes(), 0);
    Ok(())
}

#[laravel::test]
async fn temporary_verification_reads_retry_same_message_and_offset(_app: Application) -> laravel::Result<()> {
    use sha2::{Digest, Sha256};
    let size = PART + 17;
    let (_root, spool, b) = fixture(size, 2).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::TemporaryVerificationOnce).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    let started = std::time::Instant::now();
    let locator = publication::publish_and_verify(&spool, &sim, b).await?;
    assert!(started.elapsed() >= Duration::from_secs(15));
    assert_eq!(locator.message_id, sim.message_id());
    assert_eq!(sim.publishes(), 1);
    assert_eq!(sim.inspect_calls(), 3);
    assert_eq!(sim.read_offsets(), vec![0, PART as i64, PART as i64]);
    let id = b.transfer.get();
    assert_eq!(
        db::query!("SELECT verified_digest FROM upload_transfers WHERE id={id}")
            .scalar::<Vec<u8>>()
            .await?,
        Some(Sha256::digest(payload(0, size)).to_vec())
    );
    assert_eq!(
        durable::read_finalization(b.user_id, b.transfer).await?.state,
        "completed"
    );
    Ok(())
}

#[laravel::test]
async fn temporary_verification_exhaustion_retains_receipt_without_resend(_app: Application) -> laravel::Result<()> {
    use app::domains::telegram::rpc::TemporaryRpcFailure;
    let (_root, spool, b) = fixture(PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::TemporaryVerificationAlways).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    let error = publication::publish_and_verify(&spool, &sim, b).await.unwrap_err();
    assert!(error.downcast_ref::<TemporaryRpcFailure>().is_some());
    let saved = durable::read_finalization(b.user_id, b.transfer).await?;
    assert_eq!(saved.state, "needs_review");
    assert_eq!(saved.telegram_message_id, Some(sim.message_id()));
    assert_eq!(saved.spool_state, "retained");
    assert!(saved.publication_key.is_some());
    assert_eq!(sim.read_offsets(), vec![0, PART as i64, PART as i64, PART as i64]);
    assert!(
        provider::next_publication(b.user_id, b.session_id, b.dc_id)
            .await?
            .is_none()
    );
    assert!(publication::publish_and_verify(&spool, &sim, b).await.is_err());
    assert_eq!(sim.publishes(), 1);
    Ok(())
}

#[laravel::test]
async fn temporary_publication_response_never_replays_send_media(_app: Application) -> laravel::Result<()> {
    use app::domains::telegram::rpc::TemporaryRpcFailure;
    let (_root, spool, b) = fixture(PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::TemporaryPublicationReply).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    let error = publication::publish_and_verify(&spool, &sim, b).await.unwrap_err();
    assert!(error.downcast_ref::<TemporaryRpcFailure>().is_some());
    let state = durable::read_finalization(b.user_id, b.transfer).await?;
    assert_eq!(state.state, "needs_review");
    assert!(state.publication_key.is_some());
    assert!(state.telegram_message_id.is_none());
    assert_eq!(state.spool_state, "retained");
    assert!(
        provider::next_publication(b.user_id, b.session_id, b.dc_id)
            .await?
            .is_none()
    );
    assert!(publication::publish_and_verify(&spool, &sim, b).await.is_err());
    assert_eq!(sim.publishes(), 1);
    // Expire only the test lease to simulate the prior runtime's settled shutdown.
    let id = b.transfer.get();
    db::query!("UPDATE upload_transfers SET lease_expires_at=clock_timestamp()-interval '1 second' WHERE id={id}")
        .update()
        .await?;
    publication::verify_existing(&sim, b, sim.message_id()).await?;
    assert_eq!(sim.publishes(), 1);
    let result = durable::read_finalization(b.user_id, b.transfer).await?;
    assert_eq!(result.state, "completed");
    assert_eq!(result.publication_key, state.publication_key);
    Ok(())
}

#[laravel::test]
async fn flood_mixed_with_uncertain_ack_retains_long_session_deadline(_app: Application) -> laravel::Result<()> {
    use app::domains::telegram::flood;
    let (_root, spool, b) = fixture(3 * PART, 3).await?;
    let sim = Simulator::start(b, Duration::from_millis(5), Fault::FloodMixedLong).await?;
    let report = pipeline::tick(&spool, &sim, b.user_id, b.transfer, "flood-mixed", nz(3)).await?;
    assert_eq!(report.outcome, TickOutcome::ReviewRequired);
    let id = b.transfer.get();
    let session = b.session_id;
    assert_eq!(durable::read_finalization(b.user_id, b.transfer).await?.state, "paused");
    assert_eq!(sim.sends(), 3);
    assert_eq!(
        db::query!("SELECT count(*) FROM upload_transfer_parts WHERE transfer_id={id} AND acknowledged_at IS NOT NULL")
            .scalar::<i64>()
            .await?,
        Some(1)
    );
    let before = db::query!("SELECT flood_until::text FROM telegram_sessions WHERE id={session}")
        .scalar::<String>()
        .await?
        .unwrap();
    assert_eq!(
        db::query!(
            "SELECT flood_until>=clock_timestamp()+interval '172790 seconds' FROM telegram_sessions WHERE id={session}"
        )
        .scalar::<bool>()
        .await?,
        Some(true)
    );
    flood::record(b.user_id, session, 1).await?;
    assert_eq!(
        db::query!("SELECT flood_until::text FROM telegram_sessions WHERE id={session}")
            .scalar::<String>()
            .await?,
        Some(before)
    );
    assert!(
        pipeline::tick(&spool, &sim, b.user_id, b.transfer, "early", nz(1))
            .await
            .is_err()
    );
    assert_eq!(sim.sends(), 3);
    assert!(provider::next_ready(b.user_id, session, b.dc_id).await?.is_none());
    durable::request_cancellation(b.user_id, b.transfer).await?;
    assert!(flood::ensure_ready(b.user_id, session).await.is_err());
    assert_eq!(sim.publishes(), 0);
    Ok(())
}

#[laravel::test]
async fn flood_publication_reply_preserves_intent_and_blocks_reconciliation_until_due(
    _app: Application,
) -> laravel::Result<()> {
    use app::domains::telegram::publication::RemoteReadError;
    let (_root, spool, b) = fixture(PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::FloodPublicationReply).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    let err = publication::publish_and_verify(&spool, &sim, b).await.unwrap_err();
    assert!(matches!(
        err.downcast_ref::<RemoteReadError>(),
        Some(RemoteReadError::RateLimited(180))
    ));
    let state = durable::read_finalization(b.user_id, b.transfer).await?;
    assert_eq!(state.state, "needs_review");
    assert!(state.publication_key.is_some());
    let session = b.session_id;
    let id = b.transfer.get();
    assert_eq!(
        db::query!(
            "SELECT flood_until>=clock_timestamp()+interval '175 seconds' FROM telegram_sessions WHERE id={session}"
        )
        .scalar::<bool>()
        .await?,
        Some(true)
    );
    db::query!("UPDATE upload_transfers SET lease_expires_at=clock_timestamp()-interval '1 second' WHERE id={id}")
        .update()
        .await?;
    assert!(publication::verify_existing(&sim, b, sim.message_id()).await.is_err());
    assert_eq!(sim.inspect_calls(), 0);
    assert_eq!(sim.publishes(), 1);
    db::query!("UPDATE telegram_sessions SET flood_until=clock_timestamp()-interval '1 second' WHERE id={session}")
        .update()
        .await?;
    publication::verify_existing(&sim, b, sim.message_id()).await?;
    assert_eq!(sim.publishes(), 1);
    let after = durable::read_finalization(b.user_id, b.transfer).await?;
    assert_eq!(after.state, "completed");
    assert_eq!(after.publication_key, state.publication_key);
    Ok(())
}

#[laravel::test]
async fn flood_verification_reply_preserves_receipt_without_read_retry(_app: Application) -> laravel::Result<()> {
    let (_root, spool, b) = fixture(PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::FloodVerificationOnce).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    let err = publication::publish_and_verify(&spool, &sim, b).await.unwrap_err();
    assert!(matches!(
        err.downcast_ref::<publication::RemoteReadError>(),
        Some(publication::RemoteReadError::RateLimited(120))
    ));
    assert_eq!(sim.read_offsets(), vec![0, PART as i64]);
    let state = durable::read_finalization(b.user_id, b.transfer).await?;
    assert_eq!(state.state, "needs_review");
    assert_eq!(state.telegram_message_id, Some(sim.message_id()));
    let id = b.transfer.get();
    let session = b.session_id;
    db::query!("UPDATE upload_transfers SET lease_expires_at=clock_timestamp()-interval '1 second' WHERE id={id}")
        .update()
        .await?;
    assert!(publication::verify_existing(&sim, b, sim.message_id()).await.is_err());
    assert_eq!(sim.read_offsets(), vec![0, PART as i64]);
    db::query!("UPDATE telegram_sessions SET flood_until=clock_timestamp()-interval '1 second' WHERE id={session}")
        .update()
        .await?;
    publication::verify_existing(&sim, b, sim.message_id()).await?;
    assert_eq!(sim.publishes(), 1);
    assert_eq!(
        durable::read_finalization(b.user_id, b.transfer).await?.state,
        "completed"
    );
    Ok(())
}

#[laravel::test]
async fn authentication_part_failure_preserves_acks_and_blocks_other_requests(
    _app: Application,
) -> laravel::Result<()> {
    use app::domains::telegram::rpc::AuthenticationRequired;
    let (_root, spool, b) = fixture(3 * PART, 1).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::AuthenticationPart).await?;
    let first = pipeline::tick(&spool, &sim, b.user_id, b.transfer, "auth-first", nz(1)).await?;
    assert_eq!(first.progress.confirmed.get(), PART as u64);
    let id = b.transfer.get();
    let before = db::query!("SELECT generation,fence,provider_upload_id FROM upload_transfers WHERE id={id}")
        .select_one()
        .await?
        .unwrap();
    let report = pipeline::tick(&spool, &sim, b.user_id, b.transfer, "auth-failed", nz(1)).await?;
    assert_eq!(report.outcome, TickOutcome::ReviewRequired);
    assert_eq!(report.progress.confirmed.get(), PART as u64);
    let after=db::query!("SELECT state,generation,fence,provider_upload_id,retry_class,retry_count,retry_at IS NULL AS no_retry,lease_owner IS NULL AS released FROM upload_transfers WHERE id={id}").select_one().await?.unwrap();
    assert_eq!(after.try_get::<String>("state")?, "paused");
    assert_eq!(after.try_get::<String>("retry_class")?, "authentication");
    assert_eq!(after.try_get::<i32>("retry_count")?, 0);
    assert!(after.try_get::<bool>("no_retry")? && after.try_get::<bool>("released")?);
    assert_eq!(
        before.try_get::<i64>("generation")?,
        after.try_get::<i64>("generation")?
    );
    assert_eq!(
        before.try_get::<String>("provider_upload_id")?,
        after.try_get::<String>("provider_upload_id")?
    );
    assert!(after.try_get::<i64>("fence")? > before.try_get::<i64>("fence")?);
    assert!(registry::info(b.user_id, b.session_id).await?.authentication_required);
    let error = pipeline::tick(&spool, &sim, b.user_id, b.transfer, "auth-restarted", nz(1))
        .await
        .unwrap_err();
    assert!(error.downcast_ref::<AuthenticationRequired>().is_some());
    assert_eq!(sim.sends(), 2);
    assert_eq!(sim.publishes(), 0);
    assert!(provider::next_ready(b.user_id, b.session_id, b.dc_id).await?.is_none());
    assert!(
        provider::next_publication(b.user_id, b.session_id, b.dc_id)
            .await?
            .is_none()
    );
    let owner = User::query()
        .filter(User::id.eq(b.user_id as u64))
        .first_or_fail()
        .await?;
    _app.get("/transfers/status")
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_json_path("uploads.0.authentication_required", true)
        .assert_json_path("uploads.0.retry_class", "authentication")
        .assert_json_count_at("connections", 0);
    let other = User::factory().create().await?;
    _app.get("/transfers/status")
        .acting_as(&other)
        .await
        .assert_ok()
        .assert_json_count_at("uploads", 0);
    Ok(())
}

#[laravel::test]
async fn authentication_publication_failure_keeps_unknown_intent_without_replay(
    _app: Application,
) -> laravel::Result<()> {
    use app::domains::telegram::rpc::AuthenticationRequired;
    let (_root, spool, b) = fixture(PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::AuthenticationPublication).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    let error = publication::publish_and_verify(&spool, &sim, b).await.unwrap_err();
    assert!(error.downcast_ref::<AuthenticationRequired>().is_some());
    let state = durable::read_finalization(b.user_id, b.transfer).await?;
    assert_eq!(state.state, "needs_review");
    assert!(state.publication_key.is_some());
    assert!(state.telegram_message_id.is_none());
    assert_eq!(state.spool_state, "retained");
    assert_eq!(sim.publishes(), 1);
    assert!(publication::publish_and_verify(&spool, &sim, b).await.is_err());
    let id = b.transfer.get();
    db::query!("UPDATE upload_transfers SET lease_expires_at=clock_timestamp()-interval '1 second' WHERE id={id}")
        .update()
        .await?;
    assert!(
        publication::verify_existing(&sim, b, sim.message_id())
            .await
            .unwrap_err()
            .downcast_ref::<AuthenticationRequired>()
            .is_some()
    );
    assert_eq!(sim.inspect_calls(), 0);
    assert_eq!(sim.publishes(), 1);
    assert_eq!(
        durable::read_finalization(b.user_id, b.transfer).await?.publication_key,
        state.publication_key
    );
    Ok(())
}

#[laravel::test]
async fn authentication_verification_failure_keeps_receipt_without_read_retry(
    _app: Application,
) -> laravel::Result<()> {
    use app::domains::telegram::rpc::AuthenticationRequired;
    let (_root, spool, b) = fixture(PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::AuthenticationVerification).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    assert!(
        publication::publish_and_verify(&spool, &sim, b)
            .await
            .unwrap_err()
            .downcast_ref::<AuthenticationRequired>()
            .is_some()
    );
    let state = durable::read_finalization(b.user_id, b.transfer).await?;
    assert_eq!(state.state, "needs_review");
    assert_eq!(state.telegram_message_id, Some(sim.message_id()));
    assert_eq!(state.spool_state, "retained");
    assert_eq!(sim.read_offsets(), vec![0, PART as i64]);
    assert!(publication::verify_existing(&sim, b, sim.message_id()).await.is_err());
    assert_eq!(sim.read_offsets(), vec![0, PART as i64]);
    assert_eq!(sim.publishes(), 1);
    Ok(())
}

struct AuthenticationRead<'a> {
    inner: &'a Simulator,
}
impl publication::PublicationTransport for AuthenticationRead<'_> {
    type Location = i32;
    fn scope(&self) -> &str {
        publication::PublicationTransport::scope(self.inner)
    }
    async fn preflight(&self) -> laravel::Result<()> {
        panic!("read-only test transport cannot preflight publication")
    }
    async fn publish(&self, _: &publication::PublishRequest) -> laravel::Result<i32> {
        panic!("read-only")
    }
    async fn inspect(&self, id: i32) -> laravel::Result<publication::RemoteDocument<i32>> {
        publication::PublicationTransport::inspect(self.inner, id).await
    }
    async fn read_chunk(&self, id: &i32, offset: i64) -> laravel::Result<Vec<u8>> {
        if offset == PART as i64 {
            return Err(app::domains::telegram::rpc::AuthenticationRequired.into());
        }
        if offset == 2 * PART as i64 {
            return Err(publication::RemoteReadError::RateLimited(180).into());
        }
        publication::PublicationTransport::read_chunk(self.inner, id, offset).await
    }
}

#[laravel::test]
async fn authentication_cache_failure_pauses_without_spending_retry_budget(_app: Application) -> laravel::Result<()> {
    use app::domains::telegram::{
        remote_audit::{Outcome, audit},
        rpc::AuthenticationRequired,
    };
    use app::domains::transfers::durable::spool::CacheTick;
    let (_root, spool, b) = fixture(2 * PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, b).await?;
    let id = b.transfer.get();
    let owner = b.user_id;
    durable::request_spool_cleanup(owner, b.transfer).await?;
    let lease = durable::acquire_cleanup(owner, b.transfer, "auth-cache", 60).await?;
    spool.cleanup(&lease).await?;
    spool.request_cache(owner, id).await?;
    assert_eq!(spool.fill_cache_parallel(&sim, b, 1).await?, CacheTick::Progress);
    let prior = spool.cache_status(owner, id).await?;
    assert_eq!(prior.confirmed_bytes, PART.to_string());
    let error = spool
        .fill_cache_parallel(&AuthenticationRead { inner: &sim }, b, 2)
        .await
        .unwrap_err();
    assert!(error.downcast_ref::<AuthenticationRequired>().is_some());
    let status = spool.cache_status(owner, id).await?;
    assert_eq!(status.state, "paused");
    assert_eq!(status.confirmed_bytes, prior.confirmed_bytes);
    let row = db::query!("SELECT failures,retry_at IS NULL AS no_retry FROM download_cache WHERE object_id={id}")
        .select_one()
        .await?
        .unwrap();
    assert_eq!(row.try_get::<i32>("failures")?, 0);
    assert!(row.try_get::<bool>("no_retry")?);
    let session = b.session_id;
    assert_eq!(
        db::query!(
            "SELECT flood_until>=clock_timestamp()+interval '175 seconds' FROM telegram_sessions WHERE id={session}"
        )
        .scalar::<bool>()
        .await?,
        Some(true)
    );
    let user = User::query().filter(User::id.eq(owner as u64)).first_or_fail().await?;
    _app.get("/transfers/status")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("downloads.0.authentication_required", true)
        .assert_json_path("downloads.0.state", "paused");

    let reads = sim.read_offsets();
    let inspections = sim.inspect_calls();
    assert!(
        spool
            .fill_cache_parallel(&sim, b, 1)
            .await
            .unwrap_err()
            .downcast_ref::<AuthenticationRequired>()
            .is_some()
    );
    assert_eq!(audit(&sim, b, true).await?, Outcome::AuthenticationRequired);
    assert_eq!(sim.read_offsets(), reads);
    assert_eq!(sim.inspect_calls(), inspections);
    assert!(provider::next_download(owner, b.session_id, b.dc_id).await?.is_none());
    assert_eq!(sim.publishes(), 1);
    assert_eq!(durable::read_finalization(owner, b.transfer).await?.state, "completed");
    Ok(())
}

#[laravel::test]
async fn invalid_session_part_failure_preserves_acks_and_blocks_other_requests(
    _app: Application,
) -> laravel::Result<()> {
    use app::domains::telegram::rpc::InvalidSession;
    let (_root, spool, b) = fixture(3 * PART, 1).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::InvalidSessionPart).await?;
    let lease = registry::acquire(b.user_id, b.session_id).await?;
    let session_fence = registry::info(b.user_id, b.session_id).await?.fence;
    let first = pipeline::tick(&spool, &sim, b.user_id, b.transfer, "auth-first", nz(1)).await?;
    assert_eq!(first.progress.confirmed.get(), PART as u64);
    let id = b.transfer.get();
    let before = db::query!("SELECT generation,fence,provider_upload_id FROM upload_transfers WHERE id={id}")
        .select_one()
        .await?
        .unwrap();
    let report = pipeline::tick(&spool, &sim, b.user_id, b.transfer, "auth-failed", nz(1)).await?;
    assert_eq!(report.outcome, TickOutcome::ReviewRequired);
    assert_eq!(report.progress.confirmed.get(), PART as u64);
    let after=db::query!("SELECT state,generation,fence,provider_upload_id,retry_class,retry_count,retry_at IS NULL AS no_retry,lease_owner IS NULL AS released FROM upload_transfers WHERE id={id}").select_one().await?.unwrap();
    assert_eq!(after.try_get::<String>("state")?, "paused");
    assert_eq!(after.try_get::<String>("retry_class")?, "invalid_session");
    assert_eq!(after.try_get::<i32>("retry_count")?, 0);
    assert!(after.try_get::<bool>("no_retry")? && after.try_get::<bool>("released")?);
    assert_eq!(
        before.try_get::<i64>("generation")?,
        after.try_get::<i64>("generation")?
    );
    assert_eq!(
        before.try_get::<String>("provider_upload_id")?,
        after.try_get::<String>("provider_upload_id")?
    );
    assert!(after.try_get::<i64>("fence")? > before.try_get::<i64>("fence")?);
    let session = registry::info(b.user_id, b.session_id).await?;
    assert!(session.invalid_session && session.owned);
    assert_eq!(session.fence, session_fence);
    assert_eq!(session.state, registry::SessionState::Authorized);
    assert!(registry::acquire(b.user_id, b.session_id).await.is_err());
    let error = pipeline::tick(&spool, &sim, b.user_id, b.transfer, "auth-restarted", nz(1))
        .await
        .unwrap_err();
    assert!(error.downcast_ref::<InvalidSession>().is_some());
    assert_eq!(sim.sends(), 2);
    assert_eq!(sim.publishes(), 0);
    assert!(provider::next_ready(b.user_id, b.session_id, b.dc_id).await?.is_none());
    assert!(
        provider::next_publication(b.user_id, b.session_id, b.dc_id)
            .await?
            .is_none()
    );
    let owner = User::query()
        .filter(User::id.eq(b.user_id as u64))
        .first_or_fail()
        .await?;
    _app.get("/transfers/status")
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_json_path("uploads.0.invalid_session", true)
        .assert_json_path("uploads.0.retry_class", "invalid_session")
        .assert_json_count_at("connections", 0);
    let other = User::factory().create().await?;
    _app.get("/transfers/status")
        .acting_as(&other)
        .await
        .assert_ok()
        .assert_json_count_at("uploads", 0);
    registry::release(&lease).await?;
    let session = registry::info(b.user_id, b.session_id).await?;
    assert_eq!(session.state, registry::SessionState::Invalidated);
    assert!(!session.owned);
    assert_eq!(session.fence, session_fence + 1);
    // New account authorization must not rebind the old transfer.
    let replacement = registry::create(b.user_id, ConnectionKind::Personal).await?;
    db::query!("UPDATE telegram_sessions SET state='authorized',telegram_account_id=123456789,verified_home_dc=2,encrypted_snapshot='simulated-replacement' WHERE id={replacement}").update().await?;
    assert!(provider::next_ready(b.user_id, replacement, b.dc_id).await?.is_none());
    assert!(provider::bind(b.user_id, b.transfer, replacement).await.is_err());
    assert_eq!(provider::read(b.user_id, b.transfer).await?, Some(b));
    Ok(())
}

#[laravel::test]
async fn invalid_session_publication_failure_keeps_unknown_intent_without_replay(
    _app: Application,
) -> laravel::Result<()> {
    use app::domains::telegram::rpc::InvalidSession;
    let (_root, spool, b) = fixture(PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::InvalidSessionPublication).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    let error = publication::publish_and_verify(&spool, &sim, b).await.unwrap_err();
    assert!(error.downcast_ref::<InvalidSession>().is_some());
    let state = durable::read_finalization(b.user_id, b.transfer).await?;
    assert_eq!(state.state, "needs_review");
    assert!(state.publication_key.is_some());
    assert!(state.telegram_message_id.is_none());
    assert_eq!(state.spool_state, "retained");
    assert_eq!(
        registry::info(b.user_id, b.session_id).await?.state,
        registry::SessionState::Invalidated
    );
    assert_eq!(sim.publishes(), 1);
    assert!(publication::publish_and_verify(&spool, &sim, b).await.is_err());
    let id = b.transfer.get();
    db::query!("UPDATE upload_transfers SET lease_expires_at=clock_timestamp()-interval '1 second' WHERE id={id}")
        .update()
        .await?;
    assert!(
        publication::verify_existing(&sim, b, sim.message_id())
            .await
            .unwrap_err()
            .downcast_ref::<InvalidSession>()
            .is_some()
    );
    assert_eq!(sim.inspect_calls(), 0);
    assert_eq!(sim.publishes(), 1);
    assert_eq!(
        durable::read_finalization(b.user_id, b.transfer).await?.publication_key,
        state.publication_key
    );
    Ok(())
}

#[laravel::test]
async fn invalid_session_verification_failure_keeps_receipt_without_read_retry(
    _app: Application,
) -> laravel::Result<()> {
    use app::domains::telegram::rpc::InvalidSession;
    let (_root, spool, b) = fixture(PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::InvalidSessionVerification).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    assert!(
        publication::publish_and_verify(&spool, &sim, b)
            .await
            .unwrap_err()
            .downcast_ref::<InvalidSession>()
            .is_some()
    );
    let state = durable::read_finalization(b.user_id, b.transfer).await?;
    assert_eq!(state.state, "needs_review");
    assert_eq!(state.telegram_message_id, Some(sim.message_id()));
    assert_eq!(state.spool_state, "retained");
    assert_eq!(
        registry::info(b.user_id, b.session_id).await?.state,
        registry::SessionState::Invalidated
    );
    assert_eq!(sim.read_offsets(), vec![0, PART as i64]);
    assert!(publication::verify_existing(&sim, b, sim.message_id()).await.is_err());
    assert_eq!(sim.read_offsets(), vec![0, PART as i64]);
    assert_eq!(sim.publishes(), 1);
    Ok(())
}

struct InvalidSessionRead<'a> {
    inner: &'a Simulator,
}
impl publication::PublicationTransport for InvalidSessionRead<'_> {
    type Location = i32;
    fn scope(&self) -> &str {
        publication::PublicationTransport::scope(self.inner)
    }
    async fn preflight(&self) -> laravel::Result<()> {
        panic!("read-only test transport cannot preflight publication")
    }
    async fn publish(&self, _: &publication::PublishRequest) -> laravel::Result<i32> {
        panic!("read-only")
    }
    async fn inspect(&self, id: i32) -> laravel::Result<publication::RemoteDocument<i32>> {
        publication::PublicationTransport::inspect(self.inner, id).await
    }
    async fn read_chunk(&self, id: &i32, offset: i64) -> laravel::Result<Vec<u8>> {
        if offset == PART as i64 {
            return Err(app::domains::telegram::rpc::InvalidSession.into());
        }
        if offset == 2 * PART as i64 {
            return Err(publication::RemoteReadError::RateLimited(180).into());
        }
        publication::PublicationTransport::read_chunk(self.inner, id, offset).await
    }
}

#[laravel::test]
async fn invalid_session_cache_failure_pauses_without_spending_retry_budget(_app: Application) -> laravel::Result<()> {
    use app::domains::telegram::{
        remote_audit::{Outcome, audit},
        rpc::InvalidSession,
    };
    use app::domains::transfers::durable::spool::CacheTick;
    let (_root, spool, b) = fixture(2 * PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, b).await?;
    let id = b.transfer.get();
    let owner = b.user_id;
    durable::request_spool_cleanup(owner, b.transfer).await?;
    let lease = durable::acquire_cleanup(owner, b.transfer, "auth-cache", 60).await?;
    spool.cleanup(&lease).await?;
    spool.request_cache(owner, id).await?;
    assert_eq!(spool.fill_cache_parallel(&sim, b, 1).await?, CacheTick::Progress);
    let prior = spool.cache_status(owner, id).await?;
    assert_eq!(prior.confirmed_bytes, PART.to_string());
    let error = spool
        .fill_cache_parallel(&InvalidSessionRead { inner: &sim }, b, 2)
        .await
        .unwrap_err();
    assert!(error.downcast_ref::<InvalidSession>().is_some());
    let status = spool.cache_status(owner, id).await?;
    assert_eq!(status.state, "paused");
    assert_eq!(status.confirmed_bytes, prior.confirmed_bytes);
    let row = db::query!("SELECT failures,retry_at IS NULL AS no_retry FROM download_cache WHERE object_id={id}")
        .select_one()
        .await?
        .unwrap();
    assert_eq!(row.try_get::<i32>("failures")?, 0);
    assert!(row.try_get::<bool>("no_retry")?);
    let session = b.session_id;
    assert_eq!(
        db::query!(
            "SELECT flood_until>=clock_timestamp()+interval '175 seconds' FROM telegram_sessions WHERE id={session}"
        )
        .scalar::<bool>()
        .await?,
        Some(true)
    );
    let user = User::query().filter(User::id.eq(owner as u64)).first_or_fail().await?;
    _app.get("/transfers/status")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("downloads.0.invalid_session", true)
        .assert_json_path("downloads.0.state", "paused");

    let reads = sim.read_offsets();
    let inspections = sim.inspect_calls();
    assert!(
        spool
            .fill_cache_parallel(&sim, b, 1)
            .await
            .unwrap_err()
            .downcast_ref::<InvalidSession>()
            .is_some()
    );
    assert_eq!(audit(&sim, b, true).await?, Outcome::InvalidSession);
    assert_eq!(sim.read_offsets(), reads);
    assert_eq!(sim.inspect_calls(), inspections);
    assert!(provider::next_download(owner, b.session_id, b.dc_id).await?.is_none());
    assert_eq!(sim.publishes(), 1);
    assert_eq!(durable::read_finalization(owner, b.transfer).await?.state, "completed");
    Ok(())
}

#[laravel::test]
async fn file_reference_expiry_verification_refreshes_only_failed_offset(_app: Application) -> laravel::Result<()> {
    use simulator::ReferenceFault;
    let (_root, spool, b) = fixture(PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    sim.arm_reference_fault(ReferenceFault::ExpiresOnce);
    let locator = publication::publish_and_verify(&spool, &sim, b).await?;
    assert_eq!(locator.document_id, 202);
    assert_eq!(sim.read_offsets(), vec![0, PART as i64, PART as i64]);
    assert_eq!(sim.inspect_calls(), 3);
    assert_eq!(sim.publishes(), 1);
    let state = durable::read_finalization(b.user_id, b.transfer).await?;
    assert_eq!(state.state, "completed");
    assert_eq!(state.telegram_message_id, Some(sim.message_id()));
    Ok(())
}

#[laravel::test]
async fn file_reference_expiry_cache_keeps_prefix_and_successful_parallel_reply(
    _app: Application,
) -> laravel::Result<()> {
    use app::domains::transfers::durable::spool::CacheTick;
    use simulator::ReferenceFault;
    let (_root, spool, b) = fixture(2 * PART + 17, 3).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 3).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, b).await?;
    let id = b.transfer.get();
    durable::request_spool_cleanup(b.user_id, b.transfer).await?;
    let lease = durable::acquire_cleanup(b.user_id, b.transfer, "ref-cache", 60).await?;
    spool.cleanup(&lease).await?;
    spool.request_cache(b.user_id, id).await?;
    assert_eq!(spool.fill_cache_parallel(&sim, b, 1).await?, CacheTick::Progress);
    assert_eq!(
        spool.cache_status(b.user_id, id).await?.confirmed_bytes,
        PART.to_string()
    );
    let before = sim.read_offsets().len();
    let inspections = sim.inspect_calls();
    sim.arm_reference_fault(ReferenceFault::ExpiresOnce);
    assert_eq!(spool.fill_cache_parallel(&sim, b, 2).await?, CacheTick::Ready);
    let offsets = sim.read_offsets();
    let mut actual = offsets[before..].to_vec();
    actual.sort_unstable();
    assert_eq!(actual, vec![PART as i64, PART as i64, 2 * PART as i64]);
    assert_eq!(sim.inspect_calls() - inspections, 2);
    let source = spool.verified_source(b.user_id, id).await?;
    let mut offset = 0;
    while offset < source.size {
        let bytes = source.read_next(offset, source.size).await?;
        assert_eq!(bytes, payload(offset as usize, offset as usize + bytes.len()));
        offset += bytes.len() as u64;
    }
    assert_eq!(sim.publishes(), 1);
    Ok(())
}

#[laravel::test]
async fn file_reference_expiry_cache_exhaustion_stops_without_losing_prefix(_app: Application) -> laravel::Result<()> {
    use app::domains::transfers::durable::spool::CacheTick;
    use simulator::ReferenceFault;
    let (_root, spool, b) = fixture(2 * PART + 17, 3).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 3).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, b).await?;
    let id = b.transfer.get();
    durable::request_spool_cleanup(b.user_id, b.transfer).await?;
    let lease = durable::acquire_cleanup(b.user_id, b.transfer, "ref-exhaust", 60).await?;
    spool.cleanup(&lease).await?;
    spool.request_cache(b.user_id, id).await?;
    assert_eq!(spool.fill_cache_parallel(&sim, b, 1).await?, CacheTick::Progress);
    let reads = sim.read_offsets().len();
    let inspections = sim.inspect_calls();
    sim.arm_reference_fault(ReferenceFault::AlwaysExpired);
    let error = spool.fill_cache_parallel(&sim, b, 1).await.unwrap_err();
    assert!(error.downcast_ref::<publication::FileReferenceExpired>().is_some());
    assert_eq!(&sim.read_offsets()[reads..], &[PART as i64; 3]);
    assert_eq!(sim.inspect_calls() - inspections, 3);
    let status = spool.cache_status(b.user_id, id).await?;
    assert_eq!(status.state, "failed");
    assert_eq!(status.confirmed_bytes, PART.to_string());
    assert_eq!(
        db::query!("SELECT retry_at IS NULL FROM download_cache WHERE object_id={id}")
            .scalar::<bool>()
            .await?,
        Some(true)
    );
    assert!(
        provider::next_download(b.user_id, b.session_id, b.dc_id)
            .await?
            .is_none()
    );
    assert_eq!(spool.fill_cache_parallel(&sim, b, 1).await?, CacheTick::Idle);
    assert_eq!(&sim.read_offsets()[reads..], &[PART as i64; 3]);
    assert_eq!(sim.publishes(), 1);
    assert_eq!(
        durable::read_finalization(b.user_id, b.transfer).await?.state,
        "completed"
    );
    Ok(())
}

#[laravel::test]
async fn file_reference_refresh_rejects_replaced_document_and_invalid_identifier(
    _app: Application,
) -> laravel::Result<()> {
    use app::domains::telegram::remote_audit::{self, Outcome};
    use simulator::ReferenceFault;
    let (root, spool, b) = fixture(PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, b).await?;
    let id = b.transfer.get();
    let key = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id}")
        .scalar::<String>()
        .await?
        .unwrap();
    let path = root.path().join(format!("{key}.data"));
    let saved = durable::read_finalization(b.user_id, b.transfer).await?;
    let before = sim.inspect_calls();
    let reads = sim.read_offsets().len();
    sim.arm_reference_fault(ReferenceFault::Invalid);
    assert_eq!(remote_audit::audit(&sim, b, true).await?, Outcome::InvalidFileReference);
    assert_eq!(sim.inspect_calls() - before, 1);
    assert_eq!(&sim.read_offsets()[reads..], &[0, PART as i64]);
    // A replacement on refresh must never install bytes under the old receipt.
    sim.arm_reference_fault(ReferenceFault::ReplacedOnRefresh);
    std::fs::remove_file(&path)?;
    let reads = sim.read_offsets().len();
    let err = spool
        .recover_missing_source(&sim, b, app::domains::transfers::durable::spool::RecoveryTarget::Spool)
        .await
        .unwrap_err();
    assert!(matches!(
        err.downcast_ref::<provider::ProviderError>(),
        Some(provider::ProviderError::ScopeMismatch)
    ));
    assert_eq!(&sim.read_offsets()[reads..], &[0, PART as i64]);
    assert!(!path.exists());
    let after = durable::read_finalization(b.user_id, b.transfer).await?;
    assert_eq!(after.file_identifier, saved.file_identifier);
    assert_eq!(after.publication_key, saved.publication_key);
    assert_eq!(after.state, "completed");
    assert_eq!(sim.publishes(), 1);
    Ok(())
}

#[laravel::test]
async fn file_reference_refresh_audit_and_source_recovery_keep_hash_cursor(_app: Application) -> laravel::Result<()> {
    use app::domains::telegram::remote_audit::{self, Outcome};
    use app::domains::transfers::durable::spool::RecoveryTarget;
    use simulator::ReferenceFault;
    let (root, spool, b) = fixture(PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, b).await?;
    let id = b.transfer.get();
    let before = db::query!("SELECT row_to_json(t)::text FROM upload_transfers t WHERE id={id}")
        .scalar::<String>()
        .await?;
    sim.arm_reference_fault(ReferenceFault::ExpiresOnce);
    let reads = sim.read_offsets().len();
    let inspections = sim.inspect_calls();
    assert_eq!(remote_audit::audit(&sim, b, true).await?, Outcome::ContentMatches);
    assert_eq!(&sim.read_offsets()[reads..], &[0, PART as i64, PART as i64]);
    assert_eq!(sim.inspect_calls() - inspections, 3);
    let key = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id}")
        .scalar::<String>()
        .await?
        .unwrap();
    let path = root.path().join(format!("{key}.data"));
    std::fs::remove_file(&path)?;
    sim.arm_reference_fault(ReferenceFault::ExpiresOnce);
    let reads = sim.read_offsets().len();
    spool.recover_missing_source(&sim, b, RecoveryTarget::Spool).await?;
    assert_eq!(&sim.read_offsets()[reads..], &[0, PART as i64, PART as i64]);
    assert_eq!(std::fs::read(path)?, payload(0, PART + 17));
    assert_eq!(
        db::query!("SELECT row_to_json(t)::text FROM upload_transfers t WHERE id={id}")
            .scalar::<String>()
            .await?,
        before
    );
    assert_eq!(sim.publishes(), 1);
    assert_eq!(sim.deletes(), 0);
    Ok(())
}

#[laravel::test]
async fn file_reference_refresh_flood_wait_stops_new_reads_and_preserves_cache_cursor(
    _app: Application,
) -> laravel::Result<()> {
    use app::domains::transfers::durable::spool::CacheTick;
    use simulator::ReferenceFault;
    let (_root, spool, b) = fixture(PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, b).await?;
    let id = b.transfer.get();
    durable::request_spool_cleanup(b.user_id, b.transfer).await?;
    let lease = durable::acquire_cleanup(b.user_id, b.transfer, "ref-flood", 60).await?;
    spool.cleanup(&lease).await?;
    spool.request_cache(b.user_id, id).await?;
    assert_eq!(spool.fill_cache_parallel(&sim, b, 1).await?, CacheTick::Progress);
    sim.arm_reference_fault(ReferenceFault::FloodOnRefresh);
    let reads = sim.read_offsets().len();
    let inspections = sim.inspect_calls();
    assert_eq!(spool.fill_cache_parallel(&sim, b, 1).await?, CacheTick::RetryWaiting);
    assert_eq!(
        spool.cache_status(b.user_id, id).await?.confirmed_bytes,
        PART.to_string()
    );
    assert_eq!(sim.inspect_calls() - inspections, 2);
    assert_eq!(&sim.read_offsets()[reads..], &[PART as i64]);
    assert_eq!(spool.fill_cache_parallel(&sim, b, 1).await?, CacheTick::Idle);
    let session = b.session_id;
    assert_eq!(
        db::query!(
            "SELECT flood_until>=clock_timestamp()+interval '175 seconds' FROM telegram_sessions WHERE id={session}"
        )
        .scalar::<bool>()
        .await?,
        Some(true)
    );
    assert_eq!(&sim.read_offsets()[reads..], &[PART as i64]);
    assert_eq!(sim.publishes(), 1);
    Ok(())
}

#[laravel::test]
async fn dc_migration_part_failure_preserves_binding_and_acknowledgements(_app: Application) -> laravel::Result<()> {
    use app::domains::telegram::rpc::DcMigrationRequired;
    let (_root, spool, b) = fixture(3 * PART, 1).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::DcMigrationPart).await?;
    let lease = registry::acquire(b.user_id, b.session_id).await?;
    let session_fence = registry::info(b.user_id, b.session_id).await?.fence;
    let first = pipeline::tick(&spool, &sim, b.user_id, b.transfer, "auth-first", nz(1)).await?;
    assert_eq!(first.progress.confirmed.get(), PART as u64);
    let id = b.transfer.get();
    let before = db::query!("SELECT generation,fence,provider_upload_id FROM upload_transfers WHERE id={id}")
        .select_one()
        .await?
        .unwrap();
    let report = pipeline::tick(&spool, &sim, b.user_id, b.transfer, "auth-failed", nz(1)).await?;
    assert_eq!(report.outcome, TickOutcome::ReviewRequired);
    assert_eq!(report.progress.confirmed.get(), PART as u64);
    let after=db::query!("SELECT state,generation,fence,provider_upload_id,retry_class,retry_count,retry_at IS NULL AS no_retry,lease_owner IS NULL AS released FROM upload_transfers WHERE id={id}").select_one().await?.unwrap();
    assert_eq!(after.try_get::<String>("state")?, "paused");
    assert_eq!(after.try_get::<String>("retry_class")?, "dc_migration");
    assert_eq!(after.try_get::<i32>("retry_count")?, 0);
    assert!(after.try_get::<bool>("no_retry")? && after.try_get::<bool>("released")?);
    assert_eq!(
        before.try_get::<i64>("generation")?,
        after.try_get::<i64>("generation")?
    );
    assert_eq!(
        before.try_get::<String>("provider_upload_id")?,
        after.try_get::<String>("provider_upload_id")?
    );
    assert!(after.try_get::<i64>("fence")? > before.try_get::<i64>("fence")?);
    let session = registry::info(b.user_id, b.session_id).await?;
    assert!(session.dc_migration_required && session.owned);
    assert_eq!(session.fence, session_fence);
    assert_eq!(session.state, registry::SessionState::Authorized);
    assert_eq!(session.migration_target_dc, Some(4));
    assert!(registry::acquire(b.user_id, b.session_id).await.is_err());
    let error = pipeline::tick(&spool, &sim, b.user_id, b.transfer, "auth-restarted", nz(1))
        .await
        .unwrap_err();
    assert!(error.downcast_ref::<DcMigrationRequired>().is_some());
    assert_eq!(sim.sends(), 2);
    assert_eq!(sim.publishes(), 0);
    assert!(provider::next_ready(b.user_id, b.session_id, b.dc_id).await?.is_none());
    assert!(
        provider::next_publication(b.user_id, b.session_id, b.dc_id)
            .await?
            .is_none()
    );
    let owner = User::query()
        .filter(User::id.eq(b.user_id as u64))
        .first_or_fail()
        .await?;
    _app.get("/transfers/status")
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_json_path("uploads.0.dc_migration_required", true)
        .assert_json_path("uploads.0.retry_class", "dc_migration")
        .assert_json_count_at("connections", 0);
    let other = User::factory().create().await?;
    _app.get("/transfers/status")
        .acting_as(&other)
        .await
        .assert_ok()
        .assert_json_count_at("uploads", 0);
    registry::release(&lease).await?;
    let session = registry::info(b.user_id, b.session_id).await?;
    assert_eq!(session.state, registry::SessionState::Authorized);
    assert!(!session.owned);
    assert_eq!(session.fence, session_fence + 1);
    let session_id = b.session_id;
    // A redirect must not rebind the old transfer.
    assert!(provider::next_ready(b.user_id, b.session_id, 4).await?.is_none());
    assert_eq!(
        db::query!("SELECT verified_home_dc FROM telegram_sessions WHERE id={session_id}")
            .scalar::<i32>()
            .await?,
        Some(b.dc_id)
    );
    assert_eq!(provider::read(b.user_id, b.transfer).await?, Some(b));
    Ok(())
}

#[laravel::test]
async fn dc_migration_publication_preserves_unknown_intent(_app: Application) -> laravel::Result<()> {
    use app::domains::telegram::rpc::DcMigrationRequired;
    let (_root, spool, b) = fixture(PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::DcMigrationPublication).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    let error = publication::publish_and_verify(&spool, &sim, b).await.unwrap_err();
    assert!(error.downcast_ref::<DcMigrationRequired>().is_some());
    let state = durable::read_finalization(b.user_id, b.transfer).await?;
    assert_eq!(state.state, "needs_review");
    assert!(state.publication_key.is_some());
    assert!(state.telegram_message_id.is_none());
    assert_eq!(state.spool_state, "retained");
    assert_eq!(
        registry::info(b.user_id, b.session_id).await?.state,
        registry::SessionState::Authorized
    );
    assert_eq!(sim.publishes(), 1);
    assert!(publication::publish_and_verify(&spool, &sim, b).await.is_err());
    let id = b.transfer.get();
    db::query!("UPDATE upload_transfers SET lease_expires_at=clock_timestamp()-interval '1 second' WHERE id={id}")
        .update()
        .await?;
    assert!(
        publication::verify_existing(&sim, b, sim.message_id())
            .await
            .unwrap_err()
            .downcast_ref::<DcMigrationRequired>()
            .is_some()
    );
    assert_eq!(sim.inspect_calls(), 0);
    assert_eq!(sim.publishes(), 1);
    assert_eq!(
        durable::read_finalization(b.user_id, b.transfer).await?.publication_key,
        state.publication_key
    );
    Ok(())
}

#[laravel::test]
async fn dc_migration_verification_keeps_receipt_without_read_retry(_app: Application) -> laravel::Result<()> {
    use app::domains::telegram::rpc::DcMigrationRequired;
    let (_root, spool, b) = fixture(PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::DcMigrationVerification).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    assert!(
        publication::publish_and_verify(&spool, &sim, b)
            .await
            .unwrap_err()
            .downcast_ref::<DcMigrationRequired>()
            .is_some()
    );
    let state = durable::read_finalization(b.user_id, b.transfer).await?;
    assert_eq!(state.state, "needs_review");
    assert_eq!(state.telegram_message_id, Some(sim.message_id()));
    assert_eq!(state.spool_state, "retained");
    assert_eq!(
        registry::info(b.user_id, b.session_id).await?.state,
        registry::SessionState::Authorized
    );
    assert_eq!(sim.read_offsets(), vec![0, PART as i64]);
    assert!(publication::verify_existing(&sim, b, sim.message_id()).await.is_err());
    assert_eq!(sim.read_offsets(), vec![0, PART as i64]);
    assert_eq!(sim.publishes(), 1);
    Ok(())
}

struct DcMigrationRead<'a> {
    inner: &'a Simulator,
}
impl publication::PublicationTransport for DcMigrationRead<'_> {
    type Location = i32;
    fn scope(&self) -> &str {
        publication::PublicationTransport::scope(self.inner)
    }
    async fn preflight(&self) -> laravel::Result<()> {
        panic!("read-only test transport cannot preflight publication")
    }
    async fn publish(&self, _: &publication::PublishRequest) -> laravel::Result<i32> {
        panic!("read-only")
    }
    async fn inspect(&self, id: i32) -> laravel::Result<publication::RemoteDocument<i32>> {
        publication::PublicationTransport::inspect(self.inner, id).await
    }
    async fn read_chunk(&self, id: &i32, offset: i64) -> laravel::Result<Vec<u8>> {
        if offset == PART as i64 {
            return Err(app::domains::telegram::rpc::DcMigrationRequired { target: Some(4) }.into());
        }
        if offset == 2 * PART as i64 {
            return Err(publication::RemoteReadError::RateLimited(180).into());
        }
        publication::PublicationTransport::read_chunk(self.inner, id, offset).await
    }
}

#[laravel::test]
async fn dc_migration_cache_preserves_prefix_and_flood_wait(_app: Application) -> laravel::Result<()> {
    use app::domains::telegram::{
        remote_audit::{Outcome, audit},
        rpc::DcMigrationRequired,
    };
    use app::domains::transfers::durable::spool::CacheTick;
    let (_root, spool, b) = fixture(2 * PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, b).await?;
    let id = b.transfer.get();
    let owner = b.user_id;
    durable::request_spool_cleanup(owner, b.transfer).await?;
    let lease = durable::acquire_cleanup(owner, b.transfer, "auth-cache", 60).await?;
    spool.cleanup(&lease).await?;
    spool.request_cache(owner, id).await?;
    assert_eq!(spool.fill_cache_parallel(&sim, b, 1).await?, CacheTick::Progress);
    let prior = spool.cache_status(owner, id).await?;
    assert_eq!(prior.confirmed_bytes, PART.to_string());
    let error = spool
        .fill_cache_parallel(&DcMigrationRead { inner: &sim }, b, 2)
        .await
        .unwrap_err();
    assert!(error.downcast_ref::<DcMigrationRequired>().is_some());
    let status = spool.cache_status(owner, id).await?;
    assert_eq!(status.state, "paused");
    assert_eq!(status.confirmed_bytes, prior.confirmed_bytes);
    let row = db::query!("SELECT failures,retry_at IS NULL AS no_retry FROM download_cache WHERE object_id={id}")
        .select_one()
        .await?
        .unwrap();
    assert_eq!(row.try_get::<i32>("failures")?, 0);
    assert!(row.try_get::<bool>("no_retry")?);
    let session = b.session_id;
    assert_eq!(
        db::query!(
            "SELECT flood_until>=clock_timestamp()+interval '175 seconds' FROM telegram_sessions WHERE id={session}"
        )
        .scalar::<bool>()
        .await?,
        Some(true)
    );
    let user = User::query().filter(User::id.eq(owner as u64)).first_or_fail().await?;
    _app.get("/transfers/status")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("downloads.0.dc_migration_required", true)
        .assert_json_path("downloads.0.state", "paused");

    let reads = sim.read_offsets();
    let inspections = sim.inspect_calls();
    assert!(
        spool
            .fill_cache_parallel(&sim, b, 1)
            .await
            .unwrap_err()
            .downcast_ref::<DcMigrationRequired>()
            .is_some()
    );
    assert_eq!(audit(&sim, b, true).await?, Outcome::DcMigrationRequired);
    assert_eq!(sim.read_offsets(), reads);
    assert_eq!(sim.inspect_calls(), inspections);
    assert!(provider::next_download(owner, b.session_id, b.dc_id).await?.is_none());
    assert_eq!(sim.publishes(), 1);
    assert_eq!(durable::read_finalization(owner, b.transfer).await?.state, "completed");
    Ok(())
}

#[laravel::test]
async fn multipart_expiry_prepublication_replaces_only_the_temporary_generation(
    _app: Application,
) -> laravel::Result<()> {
    let (_root, spool, b) = fixture(3 * PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::MissingUploadPart).await?;
    let first = pipeline::tick(&spool, &sim, b.user_id, b.transfer, "missing-first", nz(1)).await?;
    assert_eq!(first.progress.confirmed.get(), PART as u64);
    let id = b.transfer.get();
    // Existing consumed transient retry budget must survive rotation.
    db::query!("UPDATE upload_transfers SET retry_count=2 WHERE id={id}")
        .update()
        .await?;
    let old = db::query!("SELECT provider_upload_id,fence FROM upload_transfers WHERE id={id}")
        .select_one()
        .await?
        .unwrap();
    let lease = registry::acquire(b.user_id, b.session_id).await?;
    let fence = registry::info(b.user_id, b.session_id).await?.fence;
    let rotated = pipeline::tick(&spool, &sim, b.user_id, b.transfer, "missing-rotate", nz(1)).await?;
    assert_eq!(rotated.outcome, TickOutcome::Progress);
    assert_eq!(rotated.progress.generation.get(), 2);
    assert_eq!(rotated.progress.confirmed, ByteCount::ZERO);
    assert_eq!(rotated.progress.ingress.get(), (3 * PART + 17) as u64);
    let new = db::query!("SELECT provider_upload_id,fence,retry_count FROM upload_transfers WHERE id={id}")
        .select_one()
        .await?
        .unwrap();
    assert_ne!(
        old.try_get::<String>("provider_upload_id")?,
        new.try_get::<String>("provider_upload_id")?
    );
    assert!(new.try_get::<i64>("fence")? > old.try_get::<i64>("fence")?);
    assert_eq!(new.try_get::<i32>("retry_count")?, 2);
    assert_eq!(
        db::query!(
            "SELECT missing_part_index FROM upload_provider_generations WHERE transfer_id={id} AND generation=1"
        )
        .scalar::<i64>()
        .await?,
        Some(0)
    );
    assert_eq!(db::query!("SELECT count(*) FROM upload_transfer_parts WHERE transfer_id={id} AND generation=1 AND acknowledged_at IS NOT NULL").scalar::<i64>().await?,Some(1));
    assert_eq!(sim.sends(), 2);
    assert_eq!(sim.publishes(), 0);
    assert_eq!(provider::read(b.user_id, b.transfer).await?, Some(b));
    assert_eq!(registry::info(b.user_id, b.session_id).await?.fence, fence);
    let fresh = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    assert_eq!(forward(&spool, &fresh, b, 2).await?, TickOutcome::ReadyToPublish);
    assert_eq!(fresh.sends(), 4);
    assert_numbering(b, &fresh, 3 * PART + 17, 2, &[]).await?;
    assert_ne!(sim.file_id(), fresh.file_id());
    assert_eq!(db::query!("SELECT count(*) FROM upload_transfer_parts old JOIN upload_transfer_parts new ON new.transfer_id=old.transfer_id AND new.part_index=old.part_index WHERE old.transfer_id={id} AND old.generation=1 AND new.generation=2 AND old.digest=new.digest").scalar::<i64>().await?,Some(2));
    publication::publish_and_verify(&spool, &fresh, b).await?;
    assert_eq!(
        durable::read_finalization(b.user_id, b.transfer).await?.state,
        "completed"
    );
    assert_eq!(fresh.publishes(), 1);
    assert_eq!(sim.publishes(), 0);
    assert_eq!(registry::info(b.user_id, b.session_id).await?.fence, fence);
    registry::release(&lease).await?;
    Ok(())
}

#[laravel::test]
async fn multipart_expiry_second_generation_requires_review_not_unbounded_reset(
    _app: Application,
) -> laravel::Result<()> {
    let (_root, spool, b) = fixture(3 * PART, 1).await?;
    let old = Simulator::start(b, Duration::ZERO, Fault::MissingUploadPart).await?;
    pipeline::tick(&spool, &old, b.user_id, b.transfer, "missing-one", nz(1)).await?;
    let first = pipeline::tick(&spool, &old, b.user_id, b.transfer, "missing-two", nz(1)).await?;
    assert_eq!(first.progress.generation.get(), 2);
    let next = Simulator::start(b, Duration::ZERO, Fault::MissingUploadPart).await?;
    pipeline::tick(&spool, &next, b.user_id, b.transfer, "missing-three", nz(1)).await?;
    let report = pipeline::tick(&spool, &next, b.user_id, b.transfer, "missing-four", nz(1)).await?;
    assert_eq!(report.outcome, TickOutcome::ReviewRequired);
    assert_eq!(report.progress.generation.get(), 2);
    assert_eq!(report.progress.confirmed.get(), PART as u64);
    let id = b.transfer.get();
    assert_eq!(
        db::query!("SELECT count(*) FROM upload_provider_generations WHERE transfer_id={id} AND missing_part_index=0")
            .scalar::<i64>()
            .await?,
        Some(2)
    );
    assert_eq!(
        db::query!("SELECT count(*) FROM upload_provider_generations WHERE transfer_id={id}")
            .scalar::<i64>()
            .await?,
        Some(2)
    );
    let row = db::query!(
        "SELECT state,retry_class,retry_count,retry_at IS NULL AS no_retry FROM upload_transfers WHERE id={id}"
    )
    .select_one()
    .await?
    .unwrap();
    assert_eq!(row.try_get::<String>("state")?, "paused");
    assert_eq!(row.try_get::<String>("retry_class")?, "expired_multipart");
    assert_eq!(row.try_get::<i32>("retry_count")?, 0);
    assert!(row.try_get::<bool>("no_retry")?);
    assert!(provider::next_ready(b.user_id, b.session_id, b.dc_id).await?.is_none());
    assert!(
        pipeline::tick(&spool, &next, b.user_id, b.transfer, "blocked", nz(1))
            .await
            .is_err()
    );
    assert_eq!(next.sends(), 2);
    assert_eq!(old.publishes() + next.publishes(), 0);
    Ok(())
}

#[laravel::test]
async fn multipart_expiry_mixed_lost_ack_retains_old_generation_for_review(_app: Application) -> laravel::Result<()> {
    let (_root, spool, b) = fixture(4 * PART, 4).await?;
    let sim = Simulator::start(b, Duration::from_millis(5), Fault::MissingPartAndLostAck).await?;
    pipeline::tick(&spool, &sim, b.user_id, b.transfer, "missing-ack", nz(1)).await?;
    let report = pipeline::tick(&spool, &sim, b.user_id, b.transfer, "missing-mixed", nz(3)).await?;
    assert_eq!(report.outcome, TickOutcome::ReviewRequired);
    assert_eq!(report.progress.generation.get(), 1);
    assert_eq!(report.progress.confirmed.get(), PART as u64);
    let id = b.transfer.get();
    assert_eq!(db::query!("SELECT count(*) FROM upload_transfer_parts WHERE transfer_id={id} AND generation=1 AND acknowledged_at IS NOT NULL").scalar::<i64>().await?,Some(2));
    assert_eq!(
        db::query!("SELECT count(*) FROM upload_provider_generations WHERE transfer_id={id} AND missing_part_index=0")
            .scalar::<i64>()
            .await?,
        Some(1)
    );
    assert_eq!(durable::read_finalization(b.user_id, b.transfer).await?.state, "paused");
    assert!(
        pipeline::tick(&spool, &sim, b.user_id, b.transfer, "blocked", nz(1))
            .await
            .is_err()
    );
    assert_eq!(sim.sends(), 4);
    assert_eq!(sim.publishes(), 0);
    Ok(())
}

#[laravel::test]
async fn multipart_expiry_unrelated_pending_claim_blocks_generation_rotation(_app: Application) -> laravel::Result<()> {
    use app::domains::transfers::PartIndex;
    let (_root, spool, b) = fixture(4 * PART, 4).await?;
    let id = b.transfer.get();
    let sim = Simulator::start(b, Duration::ZERO, Fault::MissingUploadPart).await?;
    pipeline::tick(&spool, &sim, b.user_id, b.transfer, "first-ack", nz(1)).await?;
    let lease = durable::acquire(b.user_id, b.transfer, "unrelated-pending", 60).await?;
    let (_, digest) = spool.read_part(&lease, PartIndex::new(3)).await?;
    let _claim = durable::claim(&lease, PartIndex::new(3), digest).await?;
    // Deliberately model inconsistent historical pending evidence left by a
    // prior caller; the ordinary recovery path quarantines this state earlier.
    db::query!("UPDATE upload_transfers SET lease_owner=NULL,lease_expires_at=NULL WHERE id={id}")
        .update()
        .await?;
    let before = durable::read_progress(b.user_id, b.transfer).await?;
    let report = pipeline::tick(&spool, &sim, b.user_id, b.transfer, "missing-with-unknown", nz(1)).await?;
    assert_eq!(report.outcome, TickOutcome::ReviewRequired);
    assert_eq!(report.progress, before);
    assert_eq!(
        db::query!("SELECT count(*) FROM upload_provider_generations WHERE transfer_id={id}")
            .scalar::<i64>()
            .await?,
        Some(1)
    );
    assert_eq!(
        db::query!("SELECT count(*) FROM upload_transfer_parts WHERE transfer_id={id} AND acknowledged_at IS NULL")
            .scalar::<i64>()
            .await?,
        Some(1)
    );
    assert_eq!(durable::read_finalization(b.user_id, b.transfer).await?.state, "paused");
    assert_eq!(sim.sends(), 1);
    assert_eq!(sim.publishes(), 0);
    Ok(())
}

#[laravel::test]
async fn multipart_expiry_rotation_rolls_back_evidence_when_new_generation_insert_fails(
    _app: Application,
) -> laravel::Result<()> {
    let (_root, spool, b) = fixture(3 * PART, 1).await?;
    let id = b.transfer.get();
    let sim = Simulator::start(b, Duration::ZERO, Fault::MissingUploadPart).await?;
    let before = pipeline::tick(&spool, &sim, b.user_id, b.transfer, "before-rotation-failure", nz(1))
        .await?
        .progress;
    let old = db::query!("SELECT provider_upload_id FROM upload_transfers WHERE id={id}")
        .scalar::<String>()
        .await?;
    db::query!("ALTER TABLE upload_provider_generations ADD CONSTRAINT test_reject_generation_two CHECK (generation=1) NOT VALID").statement().await?;
    assert!(
        pipeline::tick(&spool, &sim, b.user_id, b.transfer, "rotation-write-failure", nz(1))
            .await
            .is_err()
    );
    assert_eq!(durable::read_progress(b.user_id, b.transfer).await?, before);
    assert_eq!(
        db::query!("SELECT provider_upload_id FROM upload_transfers WHERE id={id}")
            .scalar::<String>()
            .await?,
        old
    );
    assert_eq!(
        db::query!("SELECT count(*) FROM upload_provider_generations WHERE transfer_id={id}")
            .scalar::<i64>()
            .await?,
        Some(1)
    );
    assert_eq!(db::query!("SELECT count(*) FROM upload_provider_generations WHERE transfer_id={id} AND missing_part_observed_at IS NOT NULL").scalar::<i64>().await?,Some(0));
    assert_eq!(db::query!("SELECT count(*) FROM upload_transfer_parts WHERE transfer_id={id} AND generation=1 AND acknowledged_at IS NOT NULL").scalar::<i64>().await?,Some(1));
    assert_eq!(db::query!("SELECT count(*) FROM upload_transfer_parts WHERE transfer_id={id} AND generation=1 AND acknowledged_at IS NULL").scalar::<i64>().await?,Some(1));
    db::query!("ALTER TABLE upload_provider_generations DROP CONSTRAINT test_reject_generation_two")
        .statement()
        .await?;
    expire_worker(b).await?;
    assert_eq!(
        spool.recover_expired_transfers().await?,
        vec![(b.transfer, durable::recovery::RecoveryOutcome::PartReview)]
    );
    assert_eq!(durable::read_finalization(b.user_id, b.transfer).await?.state, "paused");
    assert!(provider::next_ready(b.user_id, b.session_id, b.dc_id).await?.is_none());
    assert_eq!(sim.sends(), 2);
    assert_eq!(sim.publishes(), 0);
    Ok(())
}

#[laravel::test]
async fn multipart_expiry_incomplete_ingress_does_not_replace_generation(_app: Application) -> laravel::Result<()> {
    let (_root, spool, b) = empty_fixture(3 * PART, 1).await?;
    append(&spool, b, 0, 2 * PART).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::MissingUploadPart).await?;
    pipeline::tick(&spool, &sim, b.user_id, b.transfer, "partial-one", nz(1)).await?;
    let report = pipeline::tick(&spool, &sim, b.user_id, b.transfer, "partial-two", nz(1)).await?;
    assert_eq!(report.outcome, TickOutcome::ReviewRequired);
    assert_eq!(report.progress.generation.get(), 1);
    assert_eq!(report.progress.confirmed.get(), PART as u64);
    assert_eq!(report.progress.ingress.get(), (2 * PART) as u64);
    assert_eq!(sim.sends(), 2);
    assert_eq!(sim.publishes(), 0);
    Ok(())
}

#[laravel::test]
async fn disk_missing_spool_pauses_worker_without_new_claim_or_dispatch(_app: Application) -> laravel::Result<()> {
    use app::domains::transfers::durable::spool::SpoolError;
    let (root, spool, b) = fixture(3 * PART, 2).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    let first = pipeline::tick(&spool, &sim, b.user_id, b.transfer, "disk-first", nz(1)).await?;
    assert_eq!(first.progress.confirmed.get(), PART as u64);
    let id = b.transfer.get();
    let key = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id}")
        .scalar::<String>()
        .await?
        .unwrap();
    // Only the disposable test source is moved, not deleted.
    let path = root.path().join(format!("{key}.data"));
    let saved = root.path().join("fixture-backup");
    std::fs::rename(&path, &saved)?;
    let err = pipeline::tick(&spool, &sim, b.user_id, b.transfer, "disk-missing", nz(2))
        .await
        .unwrap_err();
    assert!(matches!(
        err.downcast_ref::<SpoolError>(),
        Some(SpoolError::MissingBytes)
    ));
    let row=db::query!("SELECT state,retry_class,retry_count,lease_owner IS NULL AS released,generation FROM upload_transfers WHERE id={id}").select_one().await?.unwrap();
    assert_eq!(row.try_get::<String>("state")?, "paused");
    assert_eq!(row.try_get::<String>("retry_class")?, "disk");
    assert_eq!(row.try_get::<i32>("retry_count")?, 0);
    assert!(row.try_get::<bool>("released")?);
    assert_eq!(row.try_get::<i64>("generation")?, 1);
    assert_eq!(durable::read_progress(b.user_id, b.transfer).await?, first.progress);
    assert_eq!(
        db::query!("SELECT count(*) FROM upload_transfer_parts WHERE transfer_id={id}")
            .scalar::<i64>()
            .await?,
        Some(1)
    );
    std::fs::rename(&saved, &path)?;
    assert!(provider::next_ready(b.user_id, b.session_id, b.dc_id).await?.is_none());
    assert_eq!(sim.sends(), 1);
    assert_eq!(sim.publishes(), 0);
    Ok(())
}

#[laravel::test]
async fn disk_missing_prepublication_source_blocks_publish_and_retains_acks(_app: Application) -> laravel::Result<()> {
    use app::domains::transfers::durable::spool::SpoolError;
    let (root, spool, b) = fixture(PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    let id = b.transfer.get();
    let key = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id}")
        .scalar::<String>()
        .await?
        .unwrap();
    let path = root.path().join(format!("{key}.data"));
    let backup = root.path().join("fixture-backup");
    std::fs::rename(&path, &backup)?;
    assert!(matches!(
        publication::publish_and_verify(&spool, &sim, b)
            .await
            .unwrap_err()
            .downcast_ref::<SpoolError>(),
        Some(SpoolError::MissingBytes)
    ));
    let state = durable::read_finalization(b.user_id, b.transfer).await?;
    assert_eq!(state.state, "paused");
    assert_eq!(state.spool_state, "retained");
    assert!(state.publication_key.is_none());
    assert_eq!(
        durable::read_progress(b.user_id, b.transfer).await?.confirmed.get(),
        (PART + 17) as u64
    );
    assert_eq!(
        db::query!("SELECT retry_class FROM upload_transfers WHERE id={id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("disk")
    );
    assert!(
        provider::next_publication(b.user_id, b.session_id, b.dc_id)
            .await?
            .is_none()
    );
    std::fs::rename(backup, path)?;
    assert!(publication::publish_and_verify(&spool, &sim, b).await.is_err());
    assert_eq!(sim.publishes(), 0);
    Ok(())
}

#[laravel::test]
async fn disk_cache_capacity_failure_pauses_and_resumes_verified_prefix(_app: Application) -> laravel::Result<()> {
    use app::domains::transfers::durable::spool::{CacheAction, CacheTick, SpoolError};
    let (root, spool, b) = fixture(2 * PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, b).await?;
    let id = b.transfer.get();
    durable::request_spool_cleanup(b.user_id, b.transfer).await?;
    let cleanup = durable::acquire_cleanup(b.user_id, b.transfer, "disk-cache-clean", 60).await?;
    spool.cleanup(&cleanup).await?;
    spool.request_cache(b.user_id, id).await?;
    assert_eq!(spool.fill_cache(&sim, b).await?, CacheTick::Progress);
    let before = sim.read_offsets();
    let limit = ByteCount::new(64 * 1024 * 1024)?;
    // Impossible free-space floor; no real disk filling.
    let blocked = Spool::open(root.path(), limit, limit, ByteCount::MAX)?;
    assert!(matches!(
        blocked
            .fill_cache(&sim, b)
            .await
            .unwrap_err()
            .downcast_ref::<SpoolError>(),
        Some(SpoolError::DiskSpace)
    ));
    let status = spool.cache_status(b.user_id, id).await?;
    assert_eq!(status.state, "paused");
    assert_eq!(status.confirmed_bytes, PART.to_string());
    let row = db::query!("SELECT failures,retry_at IS NULL AS no_retry FROM download_cache WHERE object_id={id}")
        .select_one()
        .await?
        .unwrap();
    assert_eq!(row.try_get::<i32>("failures")?, 0);
    assert!(row.try_get::<bool>("no_retry")?);
    assert_eq!(sim.read_offsets(), before);
    assert!(
        provider::next_download(b.user_id, b.session_id, b.dc_id)
            .await?
            .is_none()
    );
    assert_eq!(spool.fill_cache(&sim, b).await?, CacheTick::Idle);
    spool.control_cache(b.user_id, id, CacheAction::Resume).await?;
    assert_eq!(spool.fill_cache_parallel(&sim, b, 2).await?, CacheTick::Ready);
    let mut resumed = sim.read_offsets()[before.len()..].to_vec();
    resumed.sort_unstable();
    assert_eq!(resumed, vec![PART as i64, 2 * PART as i64]);
    assert_eq!(sim.publishes(), 1);
    Ok(())
}

fn database_fault_on_query(
    fragment: &'static str,
    remaining: usize,
) -> laravel::Result<std::sync::Arc<std::sync::atomic::AtomicUsize>> {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    let count = Arc::new(AtomicUsize::new(remaining));
    let fault = count.clone();
    db::default_connection()?.before_executing(move |q| {
        if q.sql.contains(fragment)
            && fault
                .try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
                .is_ok()
        {
            // A simulated socket reset invalidates Laravel's enclosing test transaction.
            if fragment.contains("acknowledged_at") || fragment.contains("SET lease_expires_at=") {
                return Err(db::DatabaseError::PoolTimedOut.into());
            }
            return Err(db::DatabaseError::Io(std::io::Error::from(std::io::ErrorKind::ConnectionReset)).into());
        }
        Ok(())
    });
    Ok(count)
}

#[laravel::test]
async fn database_failure_ack_checkpoint_retry_does_not_repeat_rpc(_app: Application) -> laravel::Result<()> {
    use std::sync::atomic::Ordering;
    let (_root, spool, b) = fixture(2 * PART, 2).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    let fault = database_fault_on_query("UPDATE upload_transfer_parts SET acknowledged_at", 1)?;
    let report = pipeline::tick(&spool, &sim, b.user_id, b.transfer, "db-ack-retry", nz(2)).await?;
    assert_eq!(report.outcome, TickOutcome::ReadyToPublish);
    assert_eq!(report.progress.confirmed.get(), (2 * PART) as u64);
    assert_eq!(fault.load(Ordering::SeqCst), 0);
    assert_eq!(sim.sends(), 2);
    let id = b.transfer.get();
    assert_eq!(db::query!("SELECT count(*) FROM upload_transfer_parts WHERE transfer_id={id} AND attempt=1 AND acknowledged_at IS NOT NULL").scalar::<i64>().await?,Some(2));
    publication::publish_and_verify(&spool, &sim, b).await?;
    assert_eq!(sim.publishes(), 1);
    Ok(())
}

#[laravel::test]
async fn database_failure_ack_rollback_drains_batch_and_quarantines_missing_checkpoint(
    _app: Application,
) -> laravel::Result<()> {
    use app::domains::transfers::durable::recovery::RecoveryOutcome;
    let (_root, spool, b) = fixture(3 * PART, 3).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    pipeline::tick(&spool, &sim, b.user_id, b.transfer, "db-first", nz(1)).await?;
    db::query!("ALTER TABLE upload_transfer_parts ADD CONSTRAINT test_db_reject_ack CHECK(part_index<>1 OR acknowledged_at IS NULL) NOT VALID").statement().await?;
    let err = pipeline::tick(&spool, &sim, b.user_id, b.transfer, "db-rollback", nz(2))
        .await
        .unwrap_err();
    assert!(err.downcast_ref::<durable::DatabaseCheckpoint>().is_some());
    let id = b.transfer.get();
    assert_eq!(sim.sends(), 3);
    assert_eq!(
        db::query!("SELECT count(*) FROM upload_transfer_parts WHERE transfer_id={id} AND acknowledged_at IS NOT NULL")
            .scalar::<i64>()
            .await?,
        Some(2)
    );
    assert_eq!(
        durable::read_progress(b.user_id, b.transfer).await?.confirmed.get(),
        PART as u64
    );
    assert_eq!(
        db::query!("SELECT lease_owner IS NOT NULL FROM upload_transfers WHERE id={id}")
            .scalar::<bool>()
            .await?,
        Some(true)
    );
    db::query!("ALTER TABLE upload_transfer_parts DROP CONSTRAINT test_db_reject_ack")
        .statement()
        .await?;
    assert!(
        pipeline::tick(&spool, &sim, b.user_id, b.transfer, "early", nz(1))
            .await
            .is_err()
    );
    db::query!("UPDATE upload_transfers SET lease_expires_at=clock_timestamp()-interval '1 second' WHERE id={id}")
        .update()
        .await?;
    assert_eq!(
        durable::recovery::recover_expired(b.user_id, b.transfer).await?,
        RecoveryOutcome::PartReview
    );
    assert_eq!(durable::read_finalization(b.user_id, b.transfer).await?.state, "paused");
    assert!(provider::next_ready(b.user_id, b.session_id, b.dc_id).await?.is_none());
    assert_eq!(sim.sends(), 3);
    assert_eq!(sim.publishes(), 0);
    Ok(())
}

#[laravel::test]
async fn database_failure_before_dispatch_rolls_back_batch_without_rpc(_app: Application) -> laravel::Result<()> {
    use app::domains::transfers::durable::recovery::RecoveryOutcome;
    use std::sync::atomic::Ordering;
    let (_root, spool, b) = fixture(2 * PART, 2).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    let fault = database_fault_on_query("UPDATE upload_transfers SET lease_expires_at=clock_timestamp()", 1)?;
    assert!(
        pipeline::tick(&spool, &sim, b.user_id, b.transfer, "db-before-rpc", nz(2))
            .await
            .is_err()
    );
    assert_eq!(fault.load(Ordering::SeqCst), 0);
    assert_eq!(sim.sends(), 0);
    let id = b.transfer.get();
    assert_eq!(
        db::query!("SELECT count(*) FROM upload_transfer_parts WHERE transfer_id={id} AND acknowledged_at IS NULL")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    assert_eq!(
        db::query!("UPDATE upload_transfers SET lease_expires_at=clock_timestamp()-interval '1 second' WHERE id={id}")
            .update()
            .await?,
        1
    );
    assert_eq!(
        durable::recovery::recover_expired(b.user_id, b.transfer).await?,
        RecoveryOutcome::Resumable
    );
    assert_eq!(sim.sends(), 0);
    Ok(())
}

#[laravel::test]
async fn database_failure_receipt_checkpoint_retry_and_persistent_failure_never_republish(
    _app: Application,
) -> laravel::Result<()> {
    use std::sync::atomic::Ordering;
    let (_root, spool, b) = fixture(PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    let fault = database_fault_on_query("UPDATE upload_transfers SET telegram_message_id=", 2)?;
    let err = publication::publish_and_verify(&spool, &sim, b).await.unwrap_err();
    assert!(err.downcast_ref::<durable::DatabaseCheckpoint>().is_some());
    assert_eq!(fault.load(Ordering::SeqCst), 0);
    let state = durable::read_finalization(b.user_id, b.transfer).await?;
    assert_eq!(state.state, "needs_review");
    assert!(state.publication_key.is_some() && state.telegram_message_id.is_none());
    assert_eq!(state.spool_state, "retained");
    assert!(publication::publish_and_verify(&spool, &sim, b).await.is_err());
    assert_eq!(sim.publishes(), 1);
    let id = b.transfer.get();
    assert_eq!(
        db::query!("SELECT count(*) FROM storage_objects WHERE id={id}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    db::query!("UPDATE upload_transfers SET lease_expires_at=clock_timestamp()-interval '1 second' WHERE id={id}")
        .update()
        .await?;
    publication::verify_existing(&sim, b, sim.message_id()).await?;
    let final_state = durable::read_finalization(b.user_id, b.transfer).await?;
    assert_eq!(final_state.state, "completed");
    assert_eq!(final_state.publication_key, state.publication_key);
    assert_eq!(sim.publishes(), 1);
    Ok(())
}

#[laravel::test]
async fn database_failure_single_receipt_write_is_recovered_without_second_publish(
    _app: Application,
) -> laravel::Result<()> {
    use std::sync::atomic::Ordering;
    let (_root, spool, b) = fixture(PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    let fault = database_fault_on_query("UPDATE upload_transfers SET telegram_message_id=", 1)?;
    publication::publish_and_verify(&spool, &sim, b).await?;
    assert_eq!(fault.load(Ordering::SeqCst), 0);
    assert_eq!(sim.publishes(), 1);
    assert_eq!(
        durable::read_finalization(b.user_id, b.transfer).await?.state,
        "completed"
    );
    Ok(())
}

#[laravel::test]
async fn database_failure_cache_cursor_keeps_synced_tail_without_network_retry_budget(
    _app: Application,
) -> laravel::Result<()> {
    use app::domains::transfers::durable::spool::CacheTick;
    use std::sync::atomic::Ordering;
    let (root, spool, b) = fixture(2 * PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, b).await?;
    let id = b.transfer.get();
    durable::request_spool_cleanup(b.user_id, b.transfer).await?;
    let cleanup = durable::acquire_cleanup(b.user_id, b.transfer, "db-cache-clean", 60).await?;
    spool.cleanup(&cleanup).await?;
    spool.request_cache(b.user_id, id).await?;
    assert_eq!(spool.fill_cache(&sim, b).await?, CacheTick::Progress);
    let fault = database_fault_on_query("UPDATE download_cache SET confirmed_bytes=", 1)?;
    let reads = sim.read_offsets().len();
    assert!(
        spool
            .fill_cache(&sim, b)
            .await
            .unwrap_err()
            .downcast_ref::<durable::DatabaseCheckpoint>()
            .is_some()
    );
    assert_eq!(fault.load(Ordering::SeqCst), 0);
    assert_eq!(
        spool.cache_status(b.user_id, id).await?.confirmed_bytes,
        PART.to_string()
    );
    let row = db::query!("SELECT failures,retry_at IS NULL AS no_retry FROM download_cache WHERE object_id={id}")
        .select_one()
        .await?
        .unwrap();
    assert_eq!(row.try_get::<i32>("failures")?, 0);
    assert!(row.try_get::<bool>("no_retry")?);
    let key = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id}")
        .scalar::<String>()
        .await?
        .unwrap();
    let path = root.path().join(format!("{key}.cache"));
    assert_eq!(std::fs::metadata(&path)?.len(), (2 * PART) as u64);
    assert!(spool.verified_source(b.user_id, id).await.is_err());
    assert_eq!(spool.fill_cache_parallel(&sim, b, 2).await?, CacheTick::Ready);
    let offsets = sim.read_offsets();
    let mut resumed = offsets[reads..].to_vec();
    resumed.sort_unstable();
    assert_eq!(resumed, vec![PART as i64, PART as i64, 2 * PART as i64]);
    assert_eq!(std::fs::read(path)?, payload(0, 2 * PART + 17));
    assert_eq!(sim.publishes(), 1);
    Ok(())
}

#[path = "support/redis_app.rs"]
mod redis_app;

#[laravel::test(app = isolated_tus_app)]
async fn playback_feedback_default_off_does_not_advertise_or_accept(app: Application) -> laravel::Result<()> {
    use laravel::http::Method;
    use serde_json::json;
    let (user, id) = preview_fixture(&app, b"RIFF\x24\x00\x00\x00WAVEfmt ").await?;
    let response = app
        .request(Method::HEAD, format!("/files/{id}/preview"))
        .acting_as(&user)
        .await;
    response.assert_ok().assert_header("content-type", "audio/wav");
    assert!(response.header("x-roxi-music-aware").is_none());
    app.post(format!("/files/{id}/playback-feedback?version=1"))
        .acting_as(&user)
        .json(json!({"buffer_ms":0,"wait_ms":500}))
        .await
        .assert_not_found();
    Ok(())
}

#[laravel::test(app = redis_app::playback_app)]
#[ignore = "requires installed redis-server/Valkey; private Unix socket only"]
async fn playback_feedback_non_audio_is_rejected_and_reports_are_rate_limited(app: Application) -> laravel::Result<()> {
    use app::domains::transfers::playback::{self, Pressure};
    use laravel::http::Method;
    use serde_json::json;
    let (user, id) = preview_fixture(&app, b"\x89PNG\r\n\x1a\n\x00fixture").await?;
    let owner = i64::try_from(user.id)?;
    let response = app
        .request(Method::HEAD, format!("/files/{id}/preview"))
        .acting_as(&user)
        .await;
    response.assert_ok().assert_header("content-type", "image/png");
    assert!(response.header("x-roxi-music-aware").is_none());
    let path = format!("/files/{id}/playback-feedback?version=1");
    let sample = json!({"buffer_ms":0,"wait_ms":500});
    for _ in 0..60 {
        app.post(&path).acting_as(&user).json(&sample).await.assert_status(415);
    }
    app.post(&path).acting_as(&user).json(&sample).await.assert_status(429);
    assert_eq!(playback::read(owner).await, Pressure::Idle);
    Ok(())
}

#[laravel::test(app = redis_app::playback_app)]
#[ignore = "requires installed redis-server/Valkey; private Unix socket only"]
async fn playback_feedback_authorized_redis_pressure_caps_actual_adaptive_batches_and_expires(
    app: Application,
) -> laravel::Result<()> {
    use app::domains::catalog::{self, Edit};
    use app::domains::transfers::{
        durable::pipeline::adaptive::{AdaptiveWindow, read_inputs},
        playback::{self, Pressure},
    };
    use laravel::http::Method;
    use serde_json::json;
    let (user, file) = preview_fixture(&app, b"RIFF\x24\x00\x00\x00WAVEfmt ").await?;
    let owner = i64::try_from(user.id)?;
    let other = User::factory().create().await?;
    let other_owner = i64::try_from(other.id)?;
    let path = format!("/files/{file}/playback-feedback?version=1");
    let sample = json!({"buffer_ms":0,"wait_ms":500});
    app.request(Method::HEAD, format!("/files/{file}/preview?version=1"))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_header("x-roxi-music-aware", "1");
    app.post(&path).json(&sample).await.assert_status(401);
    app.post(&path).acting_as(&other).json(&sample).await.assert_not_found();
    app.post(format!("/files/{file}/playback-feedback?version=2"))
        .acting_as(&user)
        .json(&sample)
        .await
        .assert_status(409);
    app.post(&path)
        .acting_as(&user)
        .json(json!({"buffer_ms":60001,"wait_ms":0}))
        .await
        .assert_status(422);
    app.post(&path)
        .acting_as(&user)
        .json(json!({"buffer_ms":-1,"wait_ms":0}))
        .await
        .assert_status(422);
    assert_eq!(playback::read(owner).await, Pressure::Idle);
    let session = db::query!("SELECT id FROM telegram_sessions WHERE user_id={owner}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let spool = app.config().section::<app::config::SpoolStorage>().open()?;
    let (public, _) = spool
        .reserve_tus(
            owner,
            FileSize::new((8 * PART) as u64)?,
            nz(PART as u32),
            nz(4000),
            nz(8),
            TusReservationOptions {
                metadata: String::new(),
                ttl_seconds: 3600,
            },
        )
        .await?;
    let binding = provider::bind(owner, durable::tus_info(owner, &public).await?.id, session).await?;
    for offset in (0..8 * PART).step_by(PART) {
        append(&spool, binding, offset, offset + PART).await?;
    }
    let sim = Simulator::start(binding, Duration::ZERO, Fault::None).await?;
    let mut adaptive = AdaptiveWindow::new(nz(8));
    let healthy = json!({"buffer_ms":6000,"wait_ms":0});
    app.post(&path)
        .acting_as(&user)
        .json(&healthy)
        .await
        .assert_no_content();
    assert_eq!(playback::read(owner).await, Pressure::Active);
    let decision = adaptive.prepare_with_decision(read_inputs(binding, false).await?);
    assert_eq!(decision.requested.get(), 2);
    let first =
        pipeline::tick_with_decision(&spool, &sim, owner, binding.transfer, "playback-active", decision).await?;
    app.get("/transfers/status")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("uploads.0.concurrency.music_pressure", "active")
        .assert_json_path("uploads.0.concurrency.music_cap", 2)
        .assert_json_path(
            "uploads.0.concurrency.measured_batch.acknowledged_bytes",
            (2 * PART) as u64,
        )
        .assert_json_path("uploads.0.concurrency.effective", 2);
    assert_eq!(first.sample.dispatched, 2);
    assert_eq!(first.sample.acknowledged, 2);
    adaptive.observe(first.outcome, first.sample);
    app.post(&path).acting_as(&user).json(&sample).await.assert_no_content();
    // Healthy tab must not erase the other tab's risk hint.
    app.post(&path)
        .acting_as(&user)
        .json(&healthy)
        .await
        .assert_no_content();
    assert_eq!(playback::read(owner).await, Pressure::AtRisk);
    assert_eq!(playback::read(other_owner).await, Pressure::Idle);
    let decision = adaptive.prepare_with_decision(read_inputs(binding, false).await?);
    assert_eq!(decision.requested.get(), 1);
    let second = pipeline::tick_with_decision(&spool, &sim, owner, binding.transfer, "playback-risk", decision).await?;
    app.get("/transfers/status")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("uploads.0.concurrency.music_pressure", "at_risk")
        .assert_json_path("uploads.0.concurrency.music_cap", 1)
        .assert_json_path("uploads.0.concurrency.measured_batch.acknowledged_bytes", PART as u64)
        .assert_json_path("uploads.0.concurrency.effective", 1);
    assert_eq!(second.sample.dispatched, 1);
    assert_eq!(second.sample.acknowledged, 1);
    adaptive.observe(second.outcome, second.sample);
    assert_eq!(second.progress.confirmed.get(), (3 * PART) as u64);
    assert_eq!(first.progress.generation, second.progress.generation);
    // Expire only the isolated fixture keys; do not sleep 15s or touch production.
    let conn = laravel::redis::connection("cache")?;
    for suffix in ["active", "pressure"] {
        let key = format!("roxifile:playback:v1:{{{owner}}}:{suffix}");
        let ttl: i64 = conn.command("TTL").arg(&key).await?;
        assert!((1..=15).contains(&ttl));
        let _: i64 = conn.command("EXPIRE").arg(&key).arg(0).await?;
    }
    assert_eq!(playback::read(owner).await, Pressure::Idle);
    assert_eq!(adaptive.prepare(read_inputs(binding, false).await?).get(), 1);
    // Revoked file access can't refresh pressure.
    catalog::edit_file(&user, file.parse()?, Edit::Trash).await?;
    app.post(&path).acting_as(&user).json(&sample).await.assert_not_found();
    assert_eq!(playback::read(owner).await, Pressure::Idle);
    // Redis outage is bounded and not a durable transfer error.
    let fixture = app.config().section::<redis_app::PrivateRedis>();
    fixture.stop()?;
    assert_eq!(read_inputs(binding, false).await?.playback, Pressure::Idle);
    assert_eq!(
        forward(&spool, &sim, binding, adaptive.width().get()).await?,
        TickOutcome::ReadyToPublish
    );
    assert_eq!(sim.sends(), 8);
    publication::publish_and_verify(&spool, &sim, binding).await?;
    assert_eq!(sim.publishes(), 1);
    Ok(())
}

#[laravel::test(app = redis_app::create)]
#[ignore = "requires installed redis-server/Valkey; private Unix socket only"]
async fn redis_failure_during_transfer_preserves_acks_session_flood_and_publication(
    _app: Application,
) -> laravel::Result<()> {
    use app::domains::telegram::flood;
    use app::domains::transfers::durable::spool::CacheTick;
    use laravel::{cache, time::ToSpan};
    let (_root, spool, b) = fixture(3 * PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    let fixture = _app.config().section::<redis_app::PrivateRedis>();
    let lease = registry::acquire(b.user_id, b.session_id).await?;
    let session_fence = registry::info(b.user_id, b.session_id).await?.fence;
    cache::put("volatile-transfer-hint", &b.transfer.get(), 5.minutes()).await?;
    let report = pipeline::tick(&spool, &sim, b.user_id, b.transfer, "redis-before", nz(1)).await?;
    assert_eq!(report.progress.confirmed.get(), PART as u64);
    assert_eq!(sim.sends(), 1);
    let id = b.transfer.get();
    let session = b.session_id;
    let provider_id = db::query!("SELECT provider_upload_id FROM upload_transfers WHERE id={id}")
        .scalar::<String>()
        .await?
        .unwrap();
    flood::record(b.user_id, session, 180).await?;
    let deadline = db::query!("SELECT flood_until::text FROM telegram_sessions WHERE id={session}")
        .scalar::<String>()
        .await?;
    fixture.stop()?;
    assert!(cache::get::<i64>("volatile-transfer-hint").await.is_err());
    assert!(registry::acquire(b.user_id, session).await.is_err());
    assert_eq!(registry::info(b.user_id, session).await?.fence, session_fence);
    assert!(provider::next_ready(b.user_id, session, b.dc_id).await?.is_none());
    assert!(
        pipeline::tick(&spool, &sim, b.user_id, b.transfer, "redis-flood", nz(2))
            .await
            .is_err()
    );
    assert_eq!(sim.sends(), 1);
    assert_eq!(
        db::query!("SELECT flood_until::text FROM telegram_sessions WHERE id={session}")
            .scalar::<String>()
            .await?,
        deadline
    );
    // Advance only the disposable PostgreSQL fixture deadline.
    db::query!("UPDATE telegram_sessions SET flood_until=clock_timestamp()-interval '1 second' WHERE id={session}")
        .update()
        .await?;
    assert_eq!(provider::next_ready(b.user_id, session, b.dc_id).await?, Some(b));
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    assert_eq!(sim.sends(), 4);
    assert_eq!(
        db::query!("SELECT provider_upload_id FROM upload_transfers WHERE id={id}")
            .scalar::<String>()
            .await?,
        Some(provider_id)
    );
    assert_eq!(db::query!("SELECT count(*) FROM upload_transfer_parts WHERE transfer_id={id} AND generation=1 AND attempt=1 AND acknowledged_at IS NOT NULL").scalar::<i64>().await?,Some(4));
    let locator = publication::publish_and_verify(&spool, &sim, b).await?;
    assert_eq!(sim.publishes(), 1);
    assert_eq!(
        durable::read_finalization(b.user_id, b.transfer)
            .await?
            .telegram_message_id,
        Some(locator.message_id)
    );
    assert_eq!(
        durable::read_finalization(b.user_id, b.transfer).await?.state,
        "completed"
    );
    durable::request_spool_cleanup(b.user_id, b.transfer).await?;
    let cleanup = durable::acquire_cleanup(b.user_id, b.transfer, "redis-clean", 60).await?;
    spool.cleanup(&cleanup).await?;
    spool.request_cache(b.user_id, id).await?;
    assert_eq!(spool.fill_cache(&sim, b).await?, CacheTick::Progress);
    assert_eq!(
        spool.cache_status(b.user_id, id).await?.confirmed_bytes,
        PART.to_string()
    );
    fixture.start()?;
    assert_eq!(cache::get::<i64>("volatile-transfer-hint").await?, None);
    assert_eq!(
        spool.cache_status(b.user_id, id).await?.confirmed_bytes,
        PART.to_string()
    );
    assert_eq!(spool.fill_cache_parallel(&sim, b, 2).await?, CacheTick::Progress);
    assert_eq!(spool.fill_cache_parallel(&sim, b, 2).await?, CacheTick::Ready);
    assert_eq!(sim.publishes(), 1);
    assert!(publication::publish_and_verify(&spool, &sim, b).await.is_err());
    assert_eq!(registry::info(b.user_id, session).await?.fence, session_fence);
    registry::release(&lease).await?;
    Ok(())
}

#[laravel::test(app = redis_app::playback_app)]
#[ignore = "requires installed redis-server/Valkey; private Unix socket only"]
async fn redis_restart_during_flood_wait_and_admitted_retry_preserves_exact_ledger(
    app: Application,
) -> laravel::Result<()> {
    use app::domains::transfers::durable::pipeline::adaptive::{AdaptiveWindow, read_inputs};
    use app::domains::transfers::playback::{self, Pressure};
    use laravel::{cache, time::ToSpan};
    use sha2::{Digest, Sha256};
    let (_root, spool, b) = fixture(4 * PART, 4).await?;
    let owner = b.user_id;
    let id = b.transfer.get();
    let session = b.session_id;
    let redis = app.config().section::<redis_app::PrivateRedis>();
    let lease = registry::acquire(owner, session).await?;
    let fence = registry::info(owner, session).await?.fence;
    let sim = Simulator::start(b, Duration::ZERO, Fault::FloodOnceLong).await?;
    playback::record(owner, Pressure::AtRisk).await?;
    cache::put("volatile-retry-hint", &id, 5.minutes()).await?;
    let first = pipeline::tick(&spool, &sim, owner, b.transfer, "redis-retry-before", nz(4)).await?;
    assert_eq!(first.outcome, TickOutcome::RetryScheduled);
    assert_eq!(first.sample.acknowledged, 3);
    assert_eq!(first.progress.confirmed, ByteCount::ZERO);
    let deadline = db::query!(
        "SELECT retry_at::text AS deadline,retry_count,provider_upload_id FROM upload_transfers WHERE id={id}"
    )
    .select_one()
    .await?
    .unwrap();
    let retry_at = deadline.try_get::<String>("deadline")?;
    let retry_count = deadline.try_get::<i32>("retry_count")?;
    let file_id = deadline.try_get::<String>("provider_upload_id")?;
    let flood_until = db::query!("SELECT flood_until::text FROM telegram_sessions WHERE id={session}")
        .scalar::<String>()
        .await?
        .unwrap();
    assert_eq!(db::query!("SELECT count(*) FROM upload_transfer_parts WHERE transfer_id={id} AND acknowledged_at IS NOT NULL AND attempt=1").scalar::<i64>().await?,Some(3));
    assert_eq!(db::query!("SELECT count(*) FROM upload_transfer_parts WHERE transfer_id={id} AND part_index=0 AND retry_evidence='rate_limited' AND attempt=1").scalar::<i64>().await?,Some(1));
    redis.stop()?;
    assert_eq!(playback::read(owner).await, Pressure::Idle);
    assert!(cache::get::<i64>("volatile-retry-hint").await.is_err());
    assert!(provider::next_ready(owner, session, b.dc_id).await?.is_none());
    redis.start()?;
    assert_eq!(cache::get::<i64>("volatile-retry-hint").await?, None);
    assert_eq!(playback::read(owner).await, Pressure::Idle);
    assert_eq!(
        db::query!("SELECT retry_at::text FROM upload_transfers WHERE id={id}")
            .scalar::<String>()
            .await?,
        Some(retry_at)
    );
    assert_eq!(
        db::query!("SELECT flood_until::text FROM telegram_sessions WHERE id={session}")
            .scalar::<String>()
            .await?,
        Some(flood_until)
    );
    assert_eq!(durable::read_progress(owner, b.transfer).await?, first.progress);
    assert!(registry::acquire(owner, session).await.is_err());
    assert_eq!(registry::info(owner, session).await?.fence, fence);
    assert!(provider::next_ready(owner, session, b.dc_id).await?.is_none());
    assert!(
        pipeline::tick(&spool, &sim, owner, b.transfer, "redis-early-retry", nz(1))
            .await
            .is_err()
    );
    assert_eq!(sim.sends(), 4);
    // New controller must use persisted retry history, not the lost cache hint.
    let mut adaptive = AdaptiveWindow::new(nz(8));
    let input = read_inputs(b, false).await?;
    assert!(input.retry_history);
    assert_eq!(adaptive.prepare(input).get(), 1);
    // Advance only the isolated test deadlines; no real wait is bypassed.
    db::query!("UPDATE upload_transfers SET retry_at=clock_timestamp()-interval '1 second' WHERE id={id}")
        .update()
        .await?;
    db::query!("UPDATE telegram_sessions SET flood_until=clock_timestamp()-interval '1 second' WHERE id={session}")
        .update()
        .await?;
    assert_eq!(provider::next_ready(owner, session, b.dc_id).await?, Some(b));
    let gate = sim.hold_next_save();
    let (report, restart) = tokio::join!(
        pipeline::tick(&spool, &sim, owner, b.transfer, "redis-admitted-retry", nz(1)),
        async {
            let result=tokio::time::timeout(Duration::from_secs(12),async {
                gate.arrived.notified().await;
                assert_eq!(db::query!("SELECT count(*) FROM upload_transfer_parts WHERE transfer_id={id} AND part_index=0 AND attempt=2 AND acknowledged_at IS NULL AND retry_evidence IS NULL").scalar::<i64>().await?,Some(1));
                assert_eq!(durable::read_progress(owner,b.transfer).await?.confirmed,ByteCount::ZERO);
                playback::record(owner,Pressure::Active).await?;
                assert_eq!(playback::read(owner).await,Pressure::Active);
                redis.stop()?;
                assert!(provider::next_ready(owner,session,b.dc_id).await?.is_none());
                redis.start()?;
                assert_eq!(playback::read(owner).await,Pressure::Idle);
                assert!(provider::next_ready(owner,session,b.dc_id).await?.is_none());
                assert_eq!(db::query!("SELECT count(*) FROM upload_transfer_parts WHERE transfer_id={id} AND part_index=0 AND attempt=2 AND acknowledged_at IS NULL AND retry_evidence IS NULL").scalar::<i64>().await?,Some(1));
                assert_eq!(registry::info(owner,session).await?.fence,fence);
                Ok::<_,laravel::Error>(())
            }).await;
            gate.release.notify_one();
            result?
        }
    );
    restart?;
    let report = report?;
    assert_eq!(report.outcome, TickOutcome::ReadyToPublish);
    assert_eq!(report.sample.acknowledged, 1);
    assert_eq!(report.progress.confirmed.get(), (4 * PART) as u64);
    assert_eq!(report.progress.generation, first.progress.generation);
    assert_eq!(
        db::query!("SELECT retry_count FROM upload_transfers WHERE id={id}")
            .scalar::<i32>()
            .await?,
        Some(retry_count)
    );
    assert_eq!(
        db::query!("SELECT provider_upload_id FROM upload_transfers WHERE id={id}")
            .scalar::<String>()
            .await?,
        Some(file_id)
    );
    assert_eq!(sim.sends(), 5);
    assert_numbering(b, &sim, 4 * PART, 1, &[0]).await?;
    publication::publish_and_verify(&spool, &sim, b).await?;
    assert_eq!(sim.publishes(), 1);
    assert_eq!(
        db::query!("SELECT verified_digest FROM upload_transfers WHERE id={id}")
            .scalar::<Vec<u8>>()
            .await?
            .unwrap(),
        Sha256::digest(payload(0, 4 * PART)).as_slice()
    );
    assert_eq!(
        db::query!("SELECT count(*) FROM files WHERE object_id={id}")
            .scalar::<i64>()
            .await?,
        Some(1)
    );
    assert!(provider::next_ready(owner, session, b.dc_id).await?.is_none());
    assert!(provider::next_publication(owner, session, b.dc_id).await?.is_none());
    playback::record(owner, Pressure::Active).await?;
    assert_eq!(playback::read(owner).await, Pressure::Active);
    registry::release(&lease).await?;
    println!(
        "REDIS_RESTART_RETRY_RESULT restarts=2 flood_preserved=true exact_attempts=5 acked_parts=4 retry_permission_consumed=true publication=1 sha256_verified=true playback_hint_recovered=true"
    );
    Ok(())
}

struct BudgetTemporaryRead<'a> {
    inner: &'a Simulator,
}
impl publication::PublicationTransport for BudgetTemporaryRead<'_> {
    type Location = i32;
    fn scope(&self) -> &str {
        publication::PublicationTransport::scope(self.inner)
    }
    async fn preflight(&self) -> laravel::Result<()> {
        panic!("read-only test transport cannot preflight publication")
    }
    async fn publish(&self, _: &publication::PublishRequest) -> laravel::Result<i32> {
        panic!("read-only")
    }
    async fn inspect(&self, id: i32) -> laravel::Result<publication::RemoteDocument<i32>> {
        publication::PublicationTransport::inspect(self.inner, id).await
    }
    async fn read_chunk(&self, _: &i32, _: i64) -> laravel::Result<Vec<u8>> {
        Err(app::domains::telegram::rpc::TemporaryRpcFailure.into())
    }
}

#[laravel::test]
async fn retry_budget_cache_survives_successful_progress_and_pause_resume(_app: Application) -> laravel::Result<()> {
    use app::domains::transfers::durable::spool::{CacheAction, CacheTick};
    let (_root, spool, b) = fixture(5 * PART + 17, 4).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 4).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, b).await?;
    let id = b.transfer.get();
    durable::request_spool_cleanup(b.user_id, b.transfer).await?;
    let lease = durable::acquire_cleanup(b.user_id, b.transfer, "budget-cache", 60).await?;
    spool.cleanup(&lease).await?;
    spool.request_cache(b.user_id, id).await?;
    let fail = BudgetTemporaryRead { inner: &sim };
    for n in 1..=4 {
        assert_eq!(spool.fill_cache(&fail, b).await?, CacheTick::RetryWaiting);
        let expected = 60_i64 * 2_i64.pow((n - 1) as u32);
        let actual = db::query!(
            "SELECT round(extract(epoch FROM (retry_at-updated_at)))::bigint FROM download_cache WHERE object_id={id}"
        )
        .scalar::<i64>()
        .await?
        .unwrap();
        assert!((expected..=expected + ((expected + 3) / 4)).contains(&actual));

        assert_eq!(
            db::query!("SELECT failures FROM download_cache WHERE object_id={id}")
                .scalar::<i32>()
                .await?,
            Some(n)
        );
        assert_eq!(spool.fill_cache(&sim, b).await?, CacheTick::Idle);
        db::query!("UPDATE download_cache SET retry_at=clock_timestamp()-interval '1 second' WHERE object_id={id}")
            .update()
            .await?;
        spool.control_cache(b.user_id, id, CacheAction::Pause).await?;
        spool.control_cache(b.user_id, id, CacheAction::Resume).await?;
        assert_eq!(spool.fill_cache(&sim, b).await?, CacheTick::Progress);
        assert_eq!(
            db::query!("SELECT failures FROM download_cache WHERE object_id={id}")
                .scalar::<i32>()
                .await?,
            Some(n)
        );
        assert_eq!(
            spool.cache_status(b.user_id, id).await?.confirmed_bytes,
            (n as usize * PART).to_string()
        );
    }
    assert_eq!(spool.fill_cache(&fail, b).await?, CacheTick::Failed);
    assert_eq!(
        db::query!("SELECT failures FROM download_cache WHERE object_id={id}")
            .scalar::<i32>()
            .await?,
        Some(5)
    );
    assert_eq!(
        spool.cache_status(b.user_id, id).await?.confirmed_bytes,
        (4 * PART).to_string()
    );
    let reads = sim.read_offsets();
    let inspections = sim.inspect_calls();
    assert!(spool.control_cache(b.user_id, id, CacheAction::Resume).await.is_err());
    assert_eq!(spool.request_cache(b.user_id, id).await?.state, "failed");
    assert_eq!(spool.fill_cache(&sim, b).await?, CacheTick::Idle);
    assert_eq!(sim.read_offsets(), reads);
    assert_eq!(sim.inspect_calls(), inspections);
    assert!(
        provider::next_download(b.user_id, b.session_id, b.dc_id)
            .await?
            .is_none()
    );
    assert_eq!(sim.publishes(), 1);
    Ok(())
}

#[laravel::test]
async fn retry_budget_cache_reference_failure_does_not_consume_transient_budget(
    _app: Application,
) -> laravel::Result<()> {
    use app::domains::transfers::durable::spool::CacheTick;
    use simulator::ReferenceFault;
    let (_root, spool, b) = fixture(2 * PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, b).await?;
    let id = b.transfer.get();
    durable::request_spool_cleanup(b.user_id, b.transfer).await?;
    let lease = durable::acquire_cleanup(b.user_id, b.transfer, "budget-ref", 60).await?;
    spool.cleanup(&lease).await?;
    spool.request_cache(b.user_id, id).await?;
    let fail = BudgetTemporaryRead { inner: &sim };
    assert_eq!(spool.fill_cache(&fail, b).await?, CacheTick::RetryWaiting);
    db::query!("UPDATE download_cache SET retry_at=clock_timestamp()-interval '1 second' WHERE object_id={id}")
        .update()
        .await?;
    assert_eq!(spool.fill_cache(&sim, b).await?, CacheTick::Progress);
    sim.arm_reference_fault(ReferenceFault::Invalid);
    assert!(
        spool
            .fill_cache(&sim, b)
            .await
            .unwrap_err()
            .downcast_ref::<publication::InvalidFileReference>()
            .is_some()
    );
    assert_eq!(
        db::query!("SELECT failures FROM download_cache WHERE object_id={id}")
            .scalar::<i32>()
            .await?,
        Some(1)
    );
    assert_eq!(spool.cache_status(b.user_id, id).await?.state, "failed");
    assert_eq!(
        spool.cache_status(b.user_id, id).await?.confirmed_bytes,
        PART.to_string()
    );
    Ok(())
}

#[laravel::test]
async fn flood_scheduler_cache_retry_is_local_but_provider_wait_blocks_all_session_lanes(
    _app: Application,
) -> laravel::Result<()> {
    use app::domains::transfers::{durable::spool::CacheTick, qos::DispatchOrder};
    use app::domains::{
        networking::{proxy::ProxyRoute, proxy_registry},
        telegram::orchestration,
    };

    async fn queued(spool: &Spool, user: i64, session: i64) -> laravel::Result<provider::UploadBinding> {
        let size = PART + 17;
        let (public, _) = spool
            .reserve_tus(
                user,
                FileSize::new(size as u64)?,
                nz(PART as u32),
                nz(4000),
                nz(2),
                TusReservationOptions {
                    metadata: String::new(),
                    ttl_seconds: 3600,
                },
            )
            .await?;
        let id = durable::tus_info(user, &public).await?.id;
        let b = provider::bind(user, id, session).await?;
        append(spool, b, 0, PART).await?;
        append(spool, b, PART, size).await?;
        Ok(b)
    }
    let (_root, spool, a) = fixture(2 * PART + 17, 3).await?;
    let owner = a.user_id;
    let session = a.session_id;
    let proxy = proxy_registry::create(
        owner,
        "Local scheduler route",
        &ProxyRoute::parse("socks5://127.0.0.1:2080")?,
    )
    .await?;
    proxy_registry::assign(owner, session, Some(proxy)).await?;
    let sim = Simulator::start(a, Duration::ZERO, Fault::None).await?;
    assert_eq!(forward(&spool, &sim, a, 3).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, a).await?;
    let id = a.transfer.get();
    durable::request_spool_cleanup(owner, a.transfer).await?;
    let lease = durable::acquire_cleanup(owner, a.transfer, "flood-scheduler-cache", 60).await?;
    spool.cleanup(&lease).await?;
    spool.request_cache(owner, id).await?;
    assert_eq!(spool.fill_cache(&sim, a).await?, CacheTick::Progress);
    let b = queued(&spool, owner, session).await?;
    let c = queued(&spool, owner, session).await?;
    let sim_b = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    let sim_c = Simulator::start(c, Duration::ZERO, Fault::None).await?;
    assert_eq!(forward(&spool, &sim_c, c, 2).await?, TickOutcome::ReadyToPublish);
    let other = User::factory().create().await?;
    let other_owner = i64::try_from(other.id)?;
    let other_session = registry::create(other_owner, ConnectionKind::Personal).await?;
    db::query!("UPDATE telegram_sessions SET state='authorized',telegram_account_id=123456790,verified_home_dc=2,encrypted_snapshot='simulated-test-only' WHERE id={other_session}").update().await?;
    let other_proxy = proxy_registry::create(
        other_owner,
        "Other simulator route",
        &ProxyRoute::parse("socks5://127.0.0.1:2080")?,
    )
    .await?;
    proxy_registry::assign(other_owner, other_session, Some(other_proxy)).await?;
    let d = queued(&spool, other_owner, other_session).await?;
    let sim_d = Simulator::start(d, Duration::ZERO, Fault::None).await?;
    let ca = orchestration::SessionCandidate {
        user_id: owner,
        session_id: session,
        dc_id: 2,
    };
    let cd = orchestration::SessionCandidate {
        user_id: other_owner,
        session_id: other_session,
        dc_id: 2,
    };
    // Ordinary read-only failure delays this cache only.
    let temporary = BudgetTemporaryRead { inner: &sim };
    assert_eq!(spool.fill_cache(&temporary, a).await?, CacheTick::RetryWaiting);
    assert!(provider::next_download(owner, session, 2).await?.is_none());
    assert_eq!(provider::next_ready(owner, session, 2).await?, Some(b));
    assert_eq!(provider::next_publication(owner, session, 2).await?, Some(c));
    assert!(orchestration::is_ready(ca, true).await?);
    assert_eq!(
        db::query!("SELECT flood_until IS NULL FROM telegram_sessions WHERE id={session}")
            .scalar::<bool>()
            .await?,
        Some(true)
    );
    db::query!("UPDATE download_cache SET retry_at=clock_timestamp()-interval '1 second' WHERE object_id={id}")
        .update()
        .await?;
    // A real typed simulated FloodWait on parallel reads is session-wide,
    // even though the cache's retry budget is not exhausted.
    let limited = RateLimitedRead { inner: &sim };
    assert_eq!(
        spool.fill_cache_parallel(&limited, a, 2).await?,
        CacheTick::RetryWaiting
    );
    assert_eq!(spool.cache_status(owner, id).await?.confirmed_bytes, PART.to_string());
    let deadline = db::query!("SELECT flood_until::text FROM telegram_sessions WHERE id={session}")
        .scalar::<String>()
        .await?;
    assert_eq!(orchestration::candidates(0).await?, vec![cd]);
    assert!(!orchestration::is_ready(ca, true).await?);
    assert!(orchestration::is_ready(cd, true).await?);
    assert!(
        provider::next_scheduled(owner, session, 2, &DispatchOrder::default(), true, true, true)
            .await?
            .is_none()
    );
    assert!(provider::next_ready(owner, session, 2).await?.is_none());
    assert!(provider::next_publication(owner, session, 2).await?.is_none());
    assert!(
        pipeline::tick(&spool, &sim_b, owner, b.transfer, "early-upload", nz(1))
            .await
            .is_err()
    );
    assert!(publication::publish_and_verify(&spool, &sim_c, c).await.is_err());
    assert_eq!(spool.fill_cache(&sim, a).await?, CacheTick::Idle);
    assert_eq!(sim_b.sends(), 0);
    assert_eq!(sim_c.publishes(), 0);
    assert_eq!(forward(&spool, &sim_d, d, 2).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim_d, d).await?;
    assert_eq!(sim_d.publishes(), 1);
    // Neither ordinary cache deadline edits nor a shorter provider wait
    // override the full durable session deadline.
    db::query!("UPDATE download_cache SET retry_at=clock_timestamp()-interval '1 second' WHERE object_id={id}")
        .update()
        .await?;
    app::domains::telegram::flood::record(owner, session, 1).await?;
    assert_eq!(
        db::query!("SELECT flood_until::text FROM telegram_sessions WHERE id={session}")
            .scalar::<String>()
            .await?,
        deadline
    );
    assert!(orchestration::candidates(0).await?.is_empty());
    db::query!("UPDATE telegram_sessions SET flood_until=clock_timestamp()-interval '1 second' WHERE id={session}")
        .update()
        .await?;
    assert_eq!(orchestration::candidates(0).await?, vec![ca]);
    assert_eq!(provider::next_download(owner, session, 2).await?, Some(a));
    assert_eq!(spool.fill_cache_parallel(&sim, a, 2).await?, CacheTick::Ready);
    assert_eq!(forward(&spool, &sim_b, b, 2).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim_b, b).await?;
    publication::publish_and_verify(&spool, &sim_c, c).await?;
    assert_eq!(sim.publishes(), 1);
    assert_eq!(sim_b.publishes(), 1);
    assert_eq!(sim_c.publishes(), 1);
    Ok(())
}

#[laravel::test]
async fn retry_countdown_status_reports_owner_scoped_object_and_session_waits(app: Application) -> laravel::Result<()> {
    use app::domains::transfers::durable::spool::CacheTick;
    let (_root, spool, b) = fixture(2 * PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, b).await?;
    let owner = b.user_id;
    let session = b.session_id;
    let object = b.transfer.get();
    let user = User::query().filter(User::id.eq(owner as u64)).first_or_fail().await?;
    let other = User::factory().create().await?;
    durable::request_spool_cleanup(owner, b.transfer).await?;
    let cleanup = durable::acquire_cleanup(owner, b.transfer, "countdown-clean", 60).await?;
    spool.cleanup(&cleanup).await?;
    spool.request_cache(owner, object).await?;
    assert_eq!(spool.fill_cache(&sim, b).await?, CacheTick::Progress);
    let (public, _) = spool
        .reserve_tus(
            owner,
            FileSize::new(PART as u64)?,
            nz(PART as u32),
            nz(4000),
            nz(1),
            TusReservationOptions {
                metadata: String::new(),
                ttl_seconds: 3600,
            },
        )
        .await?;
    let transfer = durable::tus_info(owner, &public).await?.id;
    let next = provider::bind(owner, transfer, session).await?;
    append(&spool, next, 0, PART).await?;
    let id = transfer.get();
    db::query!("UPDATE upload_transfers SET state='retry_waiting',retry_class='temporary_provider',retry_at=clock_timestamp()+interval '10.5 seconds' WHERE id={id}").update().await?;
    db::query!("UPDATE download_cache SET state='retry_waiting',retry_at=clock_timestamp()+interval '40.5 seconds' WHERE object_id={object}").update().await?;
    app::domains::telegram::flood::record(owner, session, 180).await?;
    let response = app.get("/transfers/status").acting_as(&user).await;
    response.assert_ok();
    assert_eq!(response.header("cache-control"), Some("private, no-store"));
    let body = response.json();
    let upload = body["uploads"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == public)
        .unwrap();
    let cache = &body["downloads"][0];
    assert!((9000..=10500).contains(&upload["retry_remaining_ms"].as_i64().unwrap()));
    assert!((39000..=40500).contains(&cache["retry_remaining_ms"].as_i64().unwrap()));
    for row in [upload, cache] {
        assert!((178000..=180000).contains(&row["flood_remaining_ms"].as_i64().unwrap()));
        assert!(row.get("session_id").is_none());
    }
    app.get("/transfers/status")
        .acting_as(&other)
        .await
        .assert_ok()
        .assert_json_count_at("uploads", 0)
        .assert_json_count_at("downloads", 0);
    // Expiring the local retry cannot make the active session eligible.
    db::query!("UPDATE upload_transfers SET retry_at=clock_timestamp()-interval '1 second' WHERE id={id}")
        .update()
        .await?;
    db::query!("UPDATE download_cache SET retry_at=clock_timestamp()-interval '1 second' WHERE object_id={object}")
        .update()
        .await?;
    let due = app.get("/transfers/status").acting_as(&user).await;
    let body = due.json();
    let upload = body["uploads"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == public)
        .unwrap();
    assert_eq!(upload["retry_remaining_ms"], 0);
    assert_eq!(body["downloads"][0]["retry_remaining_ms"], 0);
    assert!(upload["flood_remaining_ms"].as_i64().unwrap() > 0);
    assert_eq!(upload["state"], "retry_waiting");
    assert!(provider::next_ready(owner, session, 2).await?.is_none());
    db::query!("UPDATE telegram_sessions SET flood_until=clock_timestamp()-interval '1 second' WHERE id={session}")
        .update()
        .await?;
    let ended = app.get("/transfers/status").acting_as(&user).await;
    let body = ended.json();
    let upload = body["uploads"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == public)
        .unwrap();
    assert_eq!(upload["flood_remaining_ms"], 0);
    assert_eq!(body["downloads"][0]["flood_remaining_ms"], 0);
    assert_eq!(upload["state"], "retry_waiting");
    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn manual_retry_safe_exhaustion_preserves_ledger_and_rejects_stale_requests(
    app: Application,
) -> laravel::Result<()> {
    use app::{
        config::SpoolStorage,
        domains::{
            networking::{proxy::ProxyRoute, proxy_registry},
            telegram::flood,
        },
    };
    use std::io::{Seek, SeekFrom, Write};
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id)?;
    let other = User::factory().create().await?;
    let session = registry::create(owner, ConnectionKind::Personal).await?;
    db::query!("UPDATE telegram_sessions SET state='authorized',telegram_account_id=123456789,verified_home_dc=2,encrypted_snapshot='simulated-test-only' WHERE id={session}").update().await?;
    let proxy = proxy_registry::create(owner, "Manual retry", &ProxyRoute::parse("socks5://127.0.0.1:2080")?).await?;
    proxy_registry::assign(owner, session, Some(proxy)).await?;
    let config = app.config().section::<SpoolStorage>();
    let spool = config.open()?;
    let (public, _) = spool
        .reserve_tus(
            owner,
            FileSize::new((PART + 17) as u64)?,
            nz(PART as u32),
            nz(4000),
            nz(1),
            TusReservationOptions {
                metadata: String::new(),
                ttl_seconds: 3600,
            },
        )
        .await?;
    let b = provider::bind(owner, durable::tus_info(owner, &public).await?.id, session).await?;
    let id = b.transfer.get();
    append(&spool, b, 0, PART).await?;
    append(&spool, b, PART, PART + 17).await?;
    // One acknowledged part and six definitively failed attempts at the next.
    // The simulator for the transient failure shares no remote state with the
    // healthy one; the first part's durable ACK must never be resent.
    let good = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    let failing = Simulator::start(b, Duration::ZERO, Fault::TemporaryAlways).await?;
    assert_eq!(
        pipeline::tick(&spool, &good, owner, b.transfer, "prefix", nz(1))
            .await?
            .progress
            .confirmed
            .get(),
        PART as u64
    );
    for n in 1..=6 {
        let report = pipeline::tick(&spool, &failing, owner, b.transfer, "manual-budget", nz(1)).await?;
        if n < 6 {
            assert_eq!(report.outcome, TickOutcome::RetryScheduled);
            db::query!("UPDATE upload_transfers SET retry_at=clock_timestamp()-interval '1 second' WHERE id={id}")
                .update()
                .await?;
        } else {
            assert_eq!(report.outcome, TickOutcome::ReviewRequired);
        }
    }
    let before=db::query!("SELECT fence,manual_retry_fence,provider_upload_id,spool_key::text AS key,generation,confirmed_bytes,retry_count FROM upload_transfers WHERE id={id}").select_one().await?.unwrap();
    let fence = before.try_get::<i64>("fence")?;
    assert_eq!(before.try_get::<Option<i64>>("manual_retry_fence")?, Some(fence));
    let provider_id = before.try_get::<String>("provider_upload_id")?;
    let token = fence.to_string();
    let path = format!("/transfers/{public}/retry");
    let body = serde_json::json!({"fence":token});
    let status = app.get("/transfers/status").acting_as(&user).await;
    status.assert_ok();
    assert_eq!(status.json()["uploads"][0]["manual_retry_token"], token);
    let guest = app.post(&path).json(&body).await;
    assert!(matches!(guest.status().as_u16(), 401 | 302 | 303));
    app.post(&path).acting_as(&other).json(&body).await.assert_not_found();
    app.post(&path)
        .acting_as(&user)
        .json(serde_json::json!({"fence":"01"}))
        .await
        .assert_status(422);
    app.post(&path)
        .acting_as(&user)
        .json(serde_json::json!({"fence":(fence-1).to_string()}))
        .await
        .assert_status(409);
    flood::record(owner, session, 180).await?;
    app.post(&path).acting_as(&user).json(&body).await.assert_status(409);
    assert!(app.get("/transfers/status").acting_as(&user).await.json()["uploads"][0]["manual_retry_token"].is_null());
    db::query!("UPDATE telegram_sessions SET flood_until=clock_timestamp()-interval '1 second' WHERE id={session}")
        .update()
        .await?;
    let session_lease = registry::acquire(owner, session).await?;
    app.post(&path).acting_as(&user).json(&body).await.assert_status(409);
    registry::release(&session_lease).await?;
    app::domains::telegram::rpc::record_authentication(owner, session).await?;
    app.post(&path).acting_as(&user).json(&body).await.assert_status(409);
    db::query!("UPDATE telegram_sessions SET authentication_required_at=NULL WHERE id={session}")
        .update()
        .await?;

    proxy_registry::configure(owner, proxy, false, false).await?;
    app.post(&path).acting_as(&user).json(&body).await.assert_status(409);
    proxy_registry::configure(owner, proxy, true, false).await?;
    let key = before.try_get::<String>("key")?;
    let source = std::path::Path::new(&config.path).join(format!("{key}.data"));
    let mut file = std::fs::OpenOptions::new().write(true).open(source)?;
    file.seek(SeekFrom::Start(0))?;
    file.write_all(&[255])?;
    file.sync_all()?;
    app.post(&path).acting_as(&user).json(&body).await.assert_status(409);
    file.seek(SeekFrom::Start(0))?;
    file.write_all(&payload(0, 1))?;
    file.sync_all()?;
    drop(file);
    assert_eq!(good.sends(), 1);
    assert_eq!(failing.sends(), 6);
    app.post(&path).acting_as(&user).json(&body).await.assert_no_content();
    app.post(&path).acting_as(&user).json(&body).await.assert_status(409);
    let after=db::query!("SELECT fence,manual_retry_fence,state,provider_upload_id,generation,confirmed_bytes,retry_count FROM upload_transfers WHERE id={id}").select_one().await?.unwrap();
    assert_eq!(after.try_get::<String>("state")?, "queued");
    assert_eq!(after.try_get::<i64>("fence")?, fence + 1);
    assert_eq!(after.try_get::<Option<i64>>("manual_retry_fence")?, None);
    assert_eq!(after.try_get::<String>("provider_upload_id")?, provider_id);
    assert_eq!(after.try_get::<i32>("retry_count")?, 5);
    assert_eq!(after.try_get::<i64>("generation")?, 1);
    assert_eq!(after.try_get::<i64>("confirmed_bytes")?, PART as i64);
    assert_eq!(good.sends(), 1);
    assert_eq!(failing.sends(), 6);
    assert_eq!(provider::next_ready(owner, session, 2).await?, Some(b));
    // Successful retry skips the first ACK and completes the same temporary file.
    assert_eq!(
        pipeline::tick(&spool, &good, owner, b.transfer, "manual-success", nz(1))
            .await?
            .outcome,
        TickOutcome::ReadyToPublish
    );
    assert_eq!(good.sends(), 2);
    publication::publish_and_verify(&spool, &good, b).await?;
    assert_eq!(good.publishes(), 1);
    assert_eq!(
        db::query!("SELECT retry_count FROM upload_transfers WHERE id={id}")
            .scalar::<i32>()
            .await?,
        Some(5)
    );
    assert_eq!(db::query!("SELECT count(*) FROM upload_transfer_parts WHERE transfer_id={id} AND part_index=0 AND attempt=1 AND acknowledged_at IS NOT NULL").scalar::<i64>().await?,Some(1));
    Ok(())
}

#[laravel::test]
async fn manual_retry_refuses_uncertain_claim_even_with_exhausted_budget(_app: Application) -> laravel::Result<()> {
    let (_root, spool, b) = fixture(2 * PART, 1).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::LostPartAck).await?;
    let id = b.transfer.get();
    db::query!("UPDATE upload_transfers SET retry_count=5,retry_class='network' WHERE id={id}")
        .update()
        .await?;
    let result = pipeline::tick(&spool, &sim, b.user_id, b.transfer, "unknown", nz(1)).await?;
    assert_eq!(result.outcome, TickOutcome::ReviewRequired);
    let row = db::query!("SELECT fence,manual_retry_fence,state FROM upload_transfers WHERE id={id}")
        .select_one()
        .await?
        .unwrap();
    assert_eq!(row.try_get::<String>("state")?, "paused");
    assert!(row.try_get::<Option<i64>>("manual_retry_fence")?.is_none());
    let fence = row.try_get::<i64>("fence")?;
    assert!(spool.manual_retry(b.user_id, b.transfer, fence).await.is_err());
    assert_eq!(sim.sends(), 1);
    assert_eq!(sim.publishes(), 0);
    Ok(())
}

#[laravel::test]
async fn manual_retry_cache_resume_cannot_clear_session_flood_or_budget(_app: Application) -> laravel::Result<()> {
    use app::domains::transfers::durable::spool::{CacheAction, CacheTick};
    let (_root, spool, b) = fixture(2 * PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, b).await?;
    let id = b.transfer.get();
    durable::request_spool_cleanup(b.user_id, b.transfer).await?;
    let cleanup = durable::acquire_cleanup(b.user_id, b.transfer, "manual-cache", 60).await?;
    spool.cleanup(&cleanup).await?;
    spool.request_cache(b.user_id, id).await?;
    assert_eq!(spool.fill_cache(&sim, b).await?, CacheTick::Progress);
    spool.control_cache(b.user_id, id, CacheAction::Pause).await?;
    app::domains::telegram::flood::record(b.user_id, b.session_id, 180).await?;
    assert!(spool.control_cache(b.user_id, id, CacheAction::Resume).await.is_err());
    assert_eq!(spool.cache_status(b.user_id, id).await?.state, "paused");
    let session = b.session_id;
    db::query!("UPDATE telegram_sessions SET flood_until=clock_timestamp()-interval '1 second' WHERE id={session}")
        .update()
        .await?;
    db::query!("UPDATE download_cache SET failures=5 WHERE object_id={id}")
        .update()
        .await?;
    assert!(spool.control_cache(b.user_id, id, CacheAction::Resume).await.is_err());
    assert_eq!(
        spool.cache_status(b.user_id, id).await?.confirmed_bytes,
        PART.to_string()
    );
    assert_eq!(
        db::query!("SELECT failures FROM download_cache WHERE object_id={id}")
            .scalar::<i32>()
            .await?,
        Some(5)
    );
    Ok(())
}

#[laravel::test]
async fn durable_recovery_offline_maintenance_preserves_flood_budget_owner_and_unknown_claim(
    _app: Application,
) -> laravel::Result<()> {
    use app::domains::transfers::PartIndex;
    use durable::recovery::RecoveryOutcome;
    let (_root, spool, b) = fixture(3 * PART, 1).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    assert_eq!(
        pipeline::tick(&spool, &sim, b.user_id, b.transfer, "first", nz(1))
            .await?
            .progress
            .confirmed
            .get(),
        PART as u64
    );
    let lease = durable::acquire(b.user_id, b.transfer, "abandoned", 60).await?;
    let (_, digest) = spool.read_part(&lease, PartIndex::new(1)).await?;
    let claim = durable::claim(&lease, PartIndex::new(1), digest).await?;
    let session = registry::acquire(b.user_id, b.session_id).await?;
    let before = registry::info(b.user_id, b.session_id).await?;
    let id = b.transfer.get();
    let sid = b.session_id;
    db::query!("UPDATE upload_transfers SET retry_count=5,retry_class='network' WHERE id={id}")
        .update()
        .await?;
    app::domains::telegram::flood::record(b.user_id, sid, 180).await?;
    let deadline = db::query!("SELECT flood_until::text FROM telegram_sessions WHERE id={sid}")
        .scalar::<String>()
        .await?;
    assert!(spool.recover_expired_transfers().await?.is_empty());
    expire_worker(b).await?;
    assert_eq!(
        spool.recover_expired_transfers().await?,
        vec![(b.transfer, RecoveryOutcome::PartReview)]
    );
    assert!(spool.recover_expired_transfers().await?.is_empty());
    assert!(durable::acknowledge(&lease, claim).await.is_err());
    let row=db::query!("SELECT state,confirmed_bytes,retry_count,manual_retry_fence,lease_owner IS NULL AS released,spool_state FROM upload_transfers WHERE id={id}").select_one().await?.unwrap();
    assert_eq!(row.try_get::<String>("state")?, "paused");
    assert_eq!(row.try_get::<i64>("confirmed_bytes")?, PART as i64);
    assert_eq!(row.try_get::<i32>("retry_count")?, 5);
    assert_eq!(row.try_get::<Option<i64>>("manual_retry_fence")?, None);
    assert!(row.try_get::<bool>("released")?);
    assert_eq!(row.try_get::<String>("spool_state")?, "retained");
    assert_eq!(
        db::query!("SELECT flood_until::text FROM telegram_sessions WHERE id={sid}")
            .scalar::<String>()
            .await?,
        deadline
    );
    let after = registry::info(b.user_id, sid).await?;
    assert!(after.owned);
    assert_eq!(after.fence, before.fence);
    assert!(provider::next_ready(b.user_id, sid, b.dc_id).await?.is_none());
    assert_eq!(sim.sends(), 1);
    registry::release(&session).await?;
    Ok(())
}

#[laravel::test]
async fn durable_recovery_offline_maintenance_keeps_unknown_publication_for_review(
    _app: Application,
) -> laravel::Result<()> {
    use durable::recovery::RecoveryOutcome;
    let (_root, spool, b) = fixture(2 * PART, 2).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::LostPublicationAck).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    assert!(publication::publish_and_verify(&spool, &sim, b).await.is_err());
    let before = durable::read_finalization(b.user_id, b.transfer).await?;
    expire_worker(b).await?;
    let sid = b.session_id;
    app::domains::telegram::rpc::record_authentication(b.user_id, sid).await?;
    assert_eq!(
        spool.recover_expired_transfers().await?,
        vec![(b.transfer, RecoveryOutcome::PublicationReview)]
    );
    assert!(spool.recover_expired_transfers().await?.is_empty());
    let after = durable::read_finalization(b.user_id, b.transfer).await?;
    assert_eq!(after.state, "needs_review");
    assert_eq!(after.publication_key, before.publication_key);
    assert_eq!(after.source_digest, before.source_digest);
    assert_eq!(after.file_identifier, before.file_identifier);
    assert_eq!(after.spool_state, "retained");
    assert!(publication::publish_and_verify(&spool, &sim, b).await.is_err());
    assert_eq!(sim.publishes(), 1);
    db::query!("UPDATE telegram_sessions SET authentication_required_at=NULL WHERE id={sid}")
        .update()
        .await?;
    publication::verify_existing(&sim, b, sim.message_id()).await?;
    assert_eq!(sim.publishes(), 1);
    assert_eq!(
        durable::read_finalization(b.user_id, b.transfer).await?.state,
        "completed"
    );
    Ok(())
}

#[laravel::test]
async fn durable_recovery_offline_clean_checkpoint_requires_matching_spool_and_keeps_ack(
    _app: Application,
) -> laravel::Result<()> {
    use durable::recovery::RecoveryOutcome;
    let (_root, spool, b) = fixture(3 * PART, 1).await?;
    let sim = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    assert_eq!(
        pipeline::tick(&spool, &sim, b.user_id, b.transfer, "prefix", nz(1))
            .await?
            .progress
            .confirmed
            .get(),
        PART as u64
    );
    let lease = durable::acquire(b.user_id, b.transfer, "abandoned", 60).await?;
    expire_worker(b).await?;
    let wrong = tempfile::tempdir()?;
    std::fs::set_permissions(wrong.path(), std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
    let limit = ByteCount::new(64 * 1024 * 1024)?;
    let wrong_spool = Spool::open(wrong.path(), limit, limit, ByteCount::ZERO)?;
    assert!(wrong_spool.recover_expired_transfers().await.is_err());
    assert_eq!(
        spool.recover_expired_transfers().await?,
        vec![(b.transfer, RecoveryOutcome::Resumable)]
    );
    assert!(durable::renew(&lease, 60).await.is_err());
    assert!(spool.recover_expired_transfers().await?.is_empty());
    assert_eq!(forward(&spool, &sim, b, 1).await?, TickOutcome::ReadyToPublish);
    assert_eq!(sim.sends(), 3);
    publication::publish_and_verify(&spool, &sim, b).await?;
    assert_eq!(sim.publishes(), 1);
    Ok(())
}

#[test]
#[ignore = "only run through scripts/qa-crash-local.sh"]
fn publication_receipt_crash_child() {
    let root = crash_cluster_root();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let app = crash_app(&root);
        app.scope(async || -> laravel::Result<()> {
            verify_crash_cluster(&root).await?;
            let user = std::env::var("ROXI_CRASH_USER").unwrap().parse::<i64>()?;
            let id = durable::UploadId::from_db(std::env::var("ROXI_CRASH_TRANSFER").unwrap().parse::<i64>()?)?;
            let b = provider::read(user, id).await?.unwrap();
            let dir = std::path::PathBuf::from(std::env::var_os("ROXI_CRASH_SPOOL").unwrap());
            let limit = ByteCount::new(64 * 1024 * 1024)?;
            let spool = Spool::open(&dir, limit, limit, ByteCount::ZERO)?;
            let transport = simulator::CrashAfterPublish {
                client: simulator::SimulatorClient::new(std::env::var("ROXI_CRASH_ENDPOINT").unwrap().parse()?, b)?,
                marker: root.join("publication-receipt-ready"),
            };
            publication::publish_and_verify(&spool, &transport, b).await?;
            panic!("publication child was not killed before receipt");
        })
        .await
        .unwrap()
    });
}

#[test]
#[ignore = "requires disposable PostgreSQL cluster; use scripts/qa-crash-local.sh"]
fn local_publication_receipt_worker_crash_never_republishes() {
    use durable::recovery::RecoveryOutcome;
    use std::os::unix::process::ExitStatusExt;
    let root = crash_cluster_root();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async{
        let app=crash_app(&root);
        app.scope(async ||verify_crash_cluster(&root).await).await.unwrap();
        app.command("migrate --force").await.assert_successful();
        app.scope(async ||->laravel::Result<()>{
            let (dir,spool,b)=fixture(2*PART+17,2).await?;
            let sim=Simulator::start(b,Duration::ZERO,Fault::None).await?;
            assert_eq!(forward(&spool,&sim,b,2).await?,TickOutcome::ReadyToPublish);
            let mut child=HttpServerChild(std::process::Command::new(std::env::current_exe()?)
                .args(["--exact","publication_receipt_crash_child","--ignored","--nocapture"])
                .env("ROXI_CRASH_USER",b.user_id.to_string())
                .env("ROXI_CRASH_TRANSFER",b.transfer.get().to_string())
                .env("ROXI_CRASH_SPOOL",dir.path())
                .env("ROXI_CRASH_ENDPOINT",sim.address().to_string())
                .stdin(std::process::Stdio::null()).spawn()?);
            let marker=root.join("publication-receipt-ready");
            let started=Instant::now();
            while !marker.exists() && started.elapsed()<Duration::from_secs(10) {
                if let Some(status)=child.0.try_wait()?{return Err(std::io::Error::other(format!("publication child exited: {status}")).into());}
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            assert!(marker.exists(),"child must reach the post-provider/pre-receipt boundary");
            assert_eq!(child.stop()?.signal(),Some(9));
            assert_eq!(sim.publishes(),1);
            let before=durable::read_finalization(b.user_id,b.transfer).await?;
            assert_eq!(before.state,"publishing");
            assert!(before.publication_key.is_some() && before.telegram_message_id.is_none());
            let id=b.transfer.get();
            assert_eq!(db::query!("SELECT count(*) FROM storage_objects WHERE id={id}").scalar::<i64>().await?,Some(0));
            expire_worker(b).await?;
            assert_eq!(spool.recover_expired_transfers().await?,vec![(b.transfer,RecoveryOutcome::PublicationReview)]);
            assert!(spool.recover_expired_transfers().await?.is_empty());
            let after=durable::read_finalization(b.user_id,b.transfer).await?;
            assert_eq!(after.publication_key,before.publication_key);
            assert_eq!(after.source_digest,before.source_digest);
            assert_eq!(after.spool_state,"retained");
            assert!(publication::publish_and_verify(&spool,&sim,b).await.is_err());
            assert_eq!(sim.publishes(),1);
            let owner=b.user_id;
            let total=2*PART+17;
            let source_key=db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id}").scalar::<String>().await?.unwrap();
            let path=dir.path().join(format!("{source_key}.data"));
            let lock_path=dir.path().join(format!("{source_key}.lock"));
            use std::os::unix::fs::MetadataExt;
            let lock_inode=std::fs::metadata(&lock_path)?.ino();
            assert_eq!(spool.audit_budget(owner).await?.owner_reserved_bytes,total.to_string());
            assert!(spool.request_verified_retirement(owner,b.transfer).await.is_err());
            assert!(durable::request_spool_cleanup(owner,b.transfer).await.is_err());
            // The provider accepted the message, but corrupt remote bytes
            // cannot be treated as success even during operator reconciliation.
            sim.corrupt_fixture_content()?;
            assert!(publication::verify_existing(&sim,b,sim.message_id()).await.is_err());
            let failed=durable::read_finalization(owner,b.transfer).await?;
            assert_eq!(failed.state,"needs_review");
            assert_eq!(failed.publication_key,before.publication_key);
            assert_eq!(failed.spool_state,"retained");
            assert_eq!(db::query!("SELECT count(*) FROM storage_objects WHERE id={id}").scalar::<i64>().await?,Some(0));
            assert_eq!(db::query!("SELECT count(*) FROM files WHERE object_id={id}").scalar::<i64>().await?,Some(0));
            assert!(spool.request_verified_retirement(owner,b.transfer).await.is_err());
            assert!(durable::request_spool_cleanup(owner,b.transfer).await.is_err());
            assert_eq!(spool.retire_spools().await?.cleaned,0);
            assert_eq!(spool.audit_budget(owner).await?.owner_reserved_bytes,total.to_string());
            assert_eq!(std::fs::read(&path)?,payload(0,total));
            assert_eq!(sim.publishes(),1);
            // Restore only the test simulator byte; never repair or rewrite
            // actual Telegram content. A fresh verification must hash all bytes.
            sim.corrupt_fixture_content()?;
            expire_worker(b).await?;
            assert_eq!(spool.recover_expired_transfers().await?,vec![(b.transfer,RecoveryOutcome::PublicationReview)]);
            let reads=sim.read_offsets().len();
            publication::verify_existing(&sim,b,sim.message_id()).await?;
            assert_eq!(&sim.read_offsets()[reads..],&[0,PART as i64,(2*PART) as i64]);
            assert_eq!(sim.publishes(),1);
            assert_eq!(sim.preflights(),1);
            assert_eq!(sim.sends(),3);
            assert_eq!(durable::read_finalization(owner,b.transfer).await?.state,"completed");
            assert_eq!(db::query!("SELECT count(*) FROM storage_objects WHERE id={id}").scalar::<i64>().await?,Some(1));
            assert_eq!(db::query!("SELECT count(*) FROM files WHERE object_id={id}").scalar::<i64>().await?,Some(1));
            assert_eq!(spool.retire_spools().await?.cleaned,0);
            let held=spool.verified_source(owner,id).await?;
            spool.request_verified_retirement(owner,b.transfer).await?;
            assert_eq!(spool.retire_spools().await?.deferred,1);
            assert_eq!(spool.audit_budget(owner).await?.owner_reserved_bytes,total.to_string());
            assert_eq!(held.read_next(0,5).await?,payload(0,5));
            drop(held);
            expire_worker(b).await?;
            assert_eq!(spool.retire_spools().await?.cleaned,1);
            assert!(!path.exists());
            assert_eq!(std::fs::metadata(&lock_path)?.ino(),lock_inode);
            assert_eq!(spool.audit_budget(owner).await?.owner_reserved_bytes,"0");
            assert_eq!(spool.retire_spools().await?.cleaned,0);
            spool.request_cache(owner,id).await?;
            use app::domains::transfers::durable::spool::CacheTick;
            assert_eq!(spool.fill_cache_parallel(&sim,b,3).await?,CacheTick::Ready);
            assert_eq!(std::fs::read(dir.path().join(format!("{source_key}.cache")))?,payload(0,total));
            assert_eq!(spool.audit_budget(owner).await?.owner_reserved_bytes,total.to_string());
            assert_eq!(sim.publishes(),1);
            assert_eq!(sim.deletes(),0);
            assert_eq!(db::query!("SELECT count(*) FROM files WHERE object_id={id}").scalar::<i64>().await?,Some(1));
            println!("PUBLICATION_CRASH_RESULT worker_signal=9 publication_calls=1 pre_receipt_crash=true reconciled=true sha256_verified=true");
            println!("PHASE08_INTEGRATED_RESULT corrupt_verification_rejected=true source_and_quota_retained=true full_reverification=true reader_blocks_cleanup=true stable_lock_preserved=true quota_released_once=true cache_rehydrated=true publications=1");
            Ok(())
        }).await.unwrap()
    });
}

#[laravel::test(app = isolated_tus_app)]
async fn durable_recovery_maintenance_processes_bounded_batches_without_telegram_runtime(
    app: Application,
) -> laravel::Result<()> {
    use app::{config::SpoolStorage, jobs::TransferMaintenance};
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id)?;
    let session = registry::create(owner, ConnectionKind::Personal).await?;
    db::query!("UPDATE telegram_sessions SET state='authorized',telegram_account_id=123456789,verified_home_dc=2,encrypted_snapshot='simulated-test-only' WHERE id={session}").update().await?;
    let spool = app.config().section::<SpoolStorage>().open()?;
    let mut ids = Vec::new();
    for _ in 0..34 {
        let (public, _) = spool
            .reserve_tus(
                owner,
                FileSize::new(4)?,
                nz(PART as u32),
                nz(4000),
                nz(1),
                TusReservationOptions {
                    metadata: String::new(),
                    ttl_seconds: 3600,
                },
            )
            .await?;
        let id = durable::tus_info(owner, &public).await?.id;
        provider::bind(owner, id, session).await?;
        let _ingress = durable::acquire_ingress(owner, id, 60).await?;
        let _worker = durable::acquire(owner, id, "maintenance-batch", 60).await?;
        ids.push(id.get());
    }
    let live = *ids.last().unwrap();
    db::query!("UPDATE upload_transfers SET lease_expires_at=clock_timestamp()-interval '1 second',ingress_lease_expires_at=clock_timestamp()-interval '1 second' WHERE user_id={owner} AND id<>{live}").update().await?;
    let held = registry::acquire(owner, session).await?;
    app::domains::telegram::rpc::record_authentication(owner, session).await?;
    app.job(TransferMaintenance {}).await.assert_succeeded();
    assert_eq!(
        db::query!("SELECT count(*) FROM upload_transfers WHERE user_id={owner} AND lease_owner IS NOT NULL")
            .scalar::<i64>()
            .await?,
        Some(2)
    );
    assert_eq!(
        db::query!("SELECT count(*) FROM upload_transfers WHERE user_id={owner} AND ingress_lease_owner IS NOT NULL")
            .scalar::<i64>()
            .await?,
        Some(2)
    );
    app.job(TransferMaintenance {}).await.assert_succeeded();
    assert_eq!(
        db::query!("SELECT count(*) FROM upload_transfers WHERE user_id={owner} AND lease_owner IS NOT NULL")
            .scalar::<i64>()
            .await?,
        Some(1)
    );
    assert_eq!(
        db::query!("SELECT count(*) FROM upload_transfers WHERE user_id={owner} AND ingress_lease_owner IS NOT NULL")
            .scalar::<i64>()
            .await?,
        Some(1)
    );
    let fences = db::query!("SELECT sum(fence)::bigint FROM upload_transfers WHERE user_id={owner}")
        .scalar::<i64>()
        .await?;
    app.job(TransferMaintenance {}).await.assert_succeeded();
    assert_eq!(
        db::query!("SELECT sum(fence)::bigint FROM upload_transfers WHERE user_id={owner}")
            .scalar::<i64>()
            .await?,
        fences
    );
    assert_eq!(db::query!("SELECT count(*) FROM upload_transfers WHERE user_id={owner} AND spool_state='retained' AND confirmed_bytes=0 AND ingress_bytes=0").scalar::<i64>().await?,Some(34));
    assert!(registry::info(owner, session).await?.owned);
    registry::release(&held).await?;
    Ok(())
}

#[test]
#[ignore = "requires disposable PostgreSQL cluster; use scripts/qa-crash-local.sh --overlap"]
fn local_http_socket_ingress_overlaps_forwarding_and_enforces_backlog_from_binding() {
    use app::domains::transfers::durable::spool::MAX_FORWARD_BACKLOG;
    use app::domains::{
        networking::{proxy::ProxyRoute, proxy_registry},
        telegram::orchestration,
    };
    use sha2::{Digest, Sha256};
    let root = crash_cluster_root();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async{
        let app=crash_app(&root);
        app.scope(async ||verify_crash_cluster(&root).await).await.unwrap();
        app.command("migrate --force").await.assert_successful();
        app.scope(async ||->laravel::Result<()>{
            let user=User::factory().create().await?;
            let owner=i64::try_from(user.id)?;
            let session=registry::create(owner,ConnectionKind::Personal).await?;
            db::query!("UPDATE telegram_sessions SET state='authorized',telegram_account_id=123456789,verified_home_dc=2,encrypted_snapshot='simulated-test-only' WHERE id={session}").update().await?;
            let proxy=proxy_registry::create(owner,"Overlap fixture",&ProxyRoute::parse("socks5://127.0.0.1:2080")?).await?;
            proxy_registry::assign(owner,session,Some(proxy)).await?;
            let dir=tempfile::tempdir()?;
            std::fs::set_permissions(dir.path(),std::fs::Permissions::from_mode(0o700))?;
            let limit=ByteCount::new(64*1024*1024)?;
            let spool=Spool::open(dir.path(),limit,limit,ByteCount::ZERO)?;
            let (mut server,address)=start_http_server(&root,dir.path())?;
            wait_http_server(&mut server,address).await?;
            let (cookies,csrf)=auth_via_http(address,&user.email,"password").await?;
            let cookie=cookie_header(&cookies);
            let cap=MAX_FORWARD_BACKLOG as usize;
            let size=cap+PART+17;
            let created=http_request(address,"POST","/tus",&[
                ("Tus-Resumable","1.0.0".into()),
                ("Upload-Length",size.to_string()),
                ("Upload-Metadata","filename b3ZlcmxhcC5iaW4=".into()),
                ("Roxifile-Telegram-Session",session.to_string()),
                ("X-CSRF-TOKEN",csrf.clone()),("Cookie",cookie.clone()),
            ],&[]).await?;
            assert_eq!(created.status,201,"{}",String::from_utf8_lossy(&created.body));
            let location=created.header("location").unwrap().to_owned();
            let id=durable::tus_info(owner,location.rsplit('/').next().unwrap()).await?.id;
            let key=id.get();
            let b=provider::read(owner,id).await?.unwrap();
            let patch=|start:usize,end:usize|{
                let location=&location;let csrf=&csrf;let cookie=&cookie;
                async move{
                    http_request(address,"PATCH",location,&[
                        ("Tus-Resumable","1.0.0".into()),("Upload-Offset",start.to_string()),
                        ("Content-Type","application/offset+octet-stream".into()),
                        ("X-CSRF-TOKEN",csrf.clone()),("Cookie",cookie.clone()),
                    ],&payload(start,end)).await
                }
            };
            let candidate=orchestration::SessionCandidate{user_id:owner,session_id:session,dc_id:2};
            assert_eq!(patch(0,PART/2).await?.status,204);
            assert!(!orchestration::is_ready(candidate,false).await?);
            assert_eq!(patch(PART/2,PART).await?.status,204);
            assert!(orchestration::is_ready(candidate,false).await?);
            for offset in (PART..cap).step_by(PART*2) {
                let end=(offset+PART*2).min(cap);
                let response=patch(offset,end).await?;
                assert_eq!(response.status,204,"{}",String::from_utf8_lossy(&response.body));
                assert_eq!(response.header("upload-offset"),Some(end.to_string().as_str()));
            }
            // No provider handle exists: the binding alone must enforce the cap.
            assert_eq!(db::query!("SELECT provider_upload_id IS NULL FROM upload_transfers WHERE id={key}").scalar::<bool>().await?,Some(true));
            let denied=patch(cap,cap+PART).await?;
            assert_eq!(denied.status,429);
            assert_eq!(denied.header("retry-after"),Some("1"));
            assert_eq!(denied.header("upload-offset"),Some(cap.to_string().as_str()));
            let progress=durable::read_progress(owner,id).await?;
            assert_eq!(progress.ingress.get(),cap as u64);
            assert_eq!(progress.confirmed,ByteCount::ZERO);
            let spool_key=db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={key}").scalar::<String>().await?.unwrap();
            assert_eq!(std::fs::metadata(dir.path().join(format!("{spool_key}.data")))?.len(),cap as u64);
            assert_eq!(db::query!("SELECT count(*) FROM upload_source_part_digests WHERE transfer_id={key}").scalar::<i64>().await?,Some((cap/PART) as i64));
            let sim=Simulator::start(b,Duration::ZERO,Fault::None).await?;
            assert_eq!(provider::next_ready(owner,session,2).await?,Some(b));
            let first=pipeline::tick(&spool,&sim,owner,id,"socket-worker",nz(1)).await?;
            assert_eq!(first.progress.ingress.get(),cap as u64);
            assert_eq!(first.progress.confirmed.get(),PART as u64);
            assert_eq!(sim.sends(),1);
            assert_eq!(sim.publishes(),0);
            let gate=sim.hold_next_save();
            // The server received the second part RPC but is holding its ACK.
            // A real independently connected HTTP process must commit the PATCH
            // and expose its new offset while this RPC is still in flight.
            let (report,overlap)=tokio::join!(
                pipeline::tick(&spool,&sim,owner,id,"socket-worker",nz(1)),
                async{
                    let result=tokio::time::timeout(Duration::from_secs(3),async{
                        gate.arrived.notified().await;
                        let response=patch(cap,cap+PART).await?;
                        assert_eq!(response.status,204,"{}",String::from_utf8_lossy(&response.body));
                        assert_eq!(response.header("upload-offset"),Some((cap+PART).to_string().as_str()));
                        let status=http_request(address,"GET","/transfers/status",&[("Cookie",cookie.clone()),("Accept","application/json".into())],&[]).await?;
                        assert_eq!(status.status,200);
                        let json:serde_json::Value=serde_json::from_slice(&status.body)?;
                        let row=&json["uploads"][0];
                        assert_eq!(row["ingress_bytes"],(cap+PART).to_string());
                        assert_eq!(row["confirmed_bytes"],PART.to_string());
                        assert_eq!(row["active_part_claims"],1);
                        assert_eq!(row["verified"],false);
                        assert_eq!(sim.sends(),1);
                        assert!(provider::next_publication(owner,session,2).await?.is_none());
                        Ok::<_,laravel::Error>(())
                    }).await;
                    gate.release.notify_one();
                    result?
                }
            );
            overlap?;
            let report=report?;
            assert_eq!(report.progress.ingress.get(),(cap+PART) as u64);
            assert_eq!(report.progress.confirmed.get(),2*PART as u64);
            assert_eq!(patch(cap+PART,size).await?.status,204);
            assert_eq!(forward(&spool,&sim,b,4).await?,TickOutcome::ReadyToPublish);
            assert_eq!(sim.sends(),size.div_ceil(PART));
            assert!(sim.peak()<=4);
            assert_eq!(provider::next_publication(owner,session,2).await?,Some(b));
            publication::publish_and_verify(&spool,&sim,b).await?;
            assert_eq!(sim.publishes(),1);
            let row=db::query!("SELECT state,ingress_bytes,confirmed_bytes,verified_digest FROM upload_transfers WHERE id={key}").select_one().await?.unwrap();
            assert_eq!(row.try_get::<String>("state")?,"completed");
            assert_eq!(row.try_get::<i64>("ingress_bytes")?,size as i64);
            assert_eq!(row.try_get::<i64>("confirmed_bytes")?,size as i64);
            let mut hash=Sha256::new();
            for offset in (0..size).step_by(PART) {hash.update(payload(offset,(offset+PART).min(size)));}
            assert_eq!(row.try_get::<Vec<u8>>("verified_digest")?,hash.finalize().to_vec());
            assert_eq!(db::query!("SELECT count(*) FROM storage_objects WHERE id={key}").scalar::<i64>().await?,Some(1));
            server.stop()?;
            println!("HTTP_OVERLAP_RESULT bytes={size} first_ack_before_final_patch=true committed_patch_during_rpc=true initial_backpressure=429 exact_offset=true parts={} publications=1 sha256_verified=true",sim.sends());
            Ok(())
        }).await.unwrap()
    });
}

#[test]
#[ignore = "requires disposable PostgreSQL cluster; use scripts/qa-crash-local.sh --protected-resume"]
fn local_protected_http_restart_resumes_only_identical_ciphertext() {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    use sha2::{Digest, Sha256};
    use std::os::unix::process::ExitStatusExt;
    use tokio::io::AsyncWriteExt;
    let root = crash_cluster_root();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async{
        let app=crash_app(&root);
        app.scope(async ||verify_crash_cluster(&root).await).await.unwrap();
        app.command("migrate --force").await.assert_successful();
        app.scope(async ||->laravel::Result<()>{
            let user=User::factory().create().await?;
            let owner=i64::try_from(user.id)?;
            let session=registry::create_protected(owner,registry::ProtectedUploadMode::Contents).await?;
            db::query!("UPDATE telegram_sessions SET state='authorized',telegram_account_id=123456789,verified_home_dc=2,encrypted_snapshot='simulated-test-only' WHERE id={session}").update().await?;
            let dir=tempfile::tempdir()?;
            std::fs::set_permissions(dir.path(),std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
            let plain=1024u64;
            let mut bytes=vec![0x55;1104];
            bytes[..8].copy_from_slice(b"ROXIF001");
            bytes[40..48].copy_from_slice(&plain.to_be_bytes());
            bytes[48..56].copy_from_slice(&(session as u64).to_be_bytes());
            bytes[56..60].copy_from_slice(&1048576u32.to_be_bytes());
            bytes[60..64].fill(0);
            let digest=|data:&[u8]|Sha256::digest(data).iter().map(|b|format!("{b:02x}")).collect::<String>();
            let identity=digest(&bytes);
            let body=serde_json::to_vec(&serde_json::json!({
                "length":bytes.len(),"connection_id":session,"filename":"protected-fixture",
                "encryption_header":STANDARD.encode(&bytes[..64]),"expected_sha256":identity,
                "directory_id":null,"protected_metadata":null,"plaintext_mime":null,
            }))?;
            let (mut server,address)=start_http_server_with_protected(&root,dir.path(),true)?;
            wait_http_server(&mut server,address).await?;
            let (cookies,csrf)=auth_via_http(address,&user.email,"password").await?;
            let cookie=cookie_header(&cookies);
            let created=http_request(address,"POST","/tus/register",&[
                ("Tus-Resumable","1.0.0".into()),("Content-Type","application/json".into()),
                ("X-CSRF-TOKEN",csrf.clone()),("Cookie",cookie.clone()),
            ],&body).await?;
            assert_eq!(created.status,201,"{}",String::from_utf8_lossy(&created.body));
            let location=created.header("location").unwrap().to_owned();
            let id=durable::tus_info(owner,location.rsplit('/').next().unwrap()).await?.id;
            let key=id.get();
            let prefix=77usize;
            let first=http_request(address,"PATCH",&location,&[
                ("Tus-Resumable","1.0.0".into()),("Upload-Offset","0".into()),
                ("Content-Type","application/offset+octet-stream".into()),
                ("Upload-Checksum",format!("sha256 {}",STANDARD.encode(Sha256::digest(&bytes[..prefix])))),
                ("Roxifile-Ciphertext-SHA256",identity.clone()),("Roxifile-Committed-SHA256",digest(&[])),
                ("X-CSRF-TOKEN",csrf.clone()),("Cookie",cookie.clone()),
            ],&bytes[..prefix]).await?;
            assert_eq!(first.status,204,"{}",String::from_utf8_lossy(&first.body));
            let prefix_hash=digest(&bytes[..prefix]);
            assert_eq!(db::query!("SELECT encode(protected_committed_sha256,'hex') FROM upload_transfers WHERE id={key}").scalar::<String>().await?,Some(prefix_hash.clone()));
            // Send a partial next request and kill only the private server.
            let mut stream=tokio::net::TcpStream::connect(address).await?;
            let checksum=STANDARD.encode(Sha256::digest(&bytes[prefix..]));
            let headers=format!("PATCH {location} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\nContent-Length: {}\r\nTus-Resumable: 1.0.0\r\nUpload-Offset: {prefix}\r\nUpload-Checksum: sha256 {checksum}\r\nRoxifile-Ciphertext-SHA256: {identity}\r\nRoxifile-Committed-SHA256: {prefix_hash}\r\nContent-Type: application/offset+octet-stream\r\nX-CSRF-TOKEN: {csrf}\r\nCookie: {cookie}\r\n\r\n",bytes.len()-prefix);
            stream.write_all(headers.as_bytes()).await?;
            stream.write_all(&bytes[prefix..prefix+17]).await?;
            assert_eq!(server.stop()?.signal(),Some(9));
            drop(stream);
            let (mut server,address)=start_http_server_with_protected(&root,dir.path(),true)?;
            wait_http_server(&mut server,address).await?;
            let (cookies,csrf)=auth_via_http(address,&user.email,"password").await?;
            let cookie=cookie_header(&cookies);
            let head=http_request(address,"HEAD",&location,&[
                ("Tus-Resumable","1.0.0".into()),("Cookie",cookie.clone()),
                ("Roxifile-Ciphertext-SHA256",identity.clone()),
            ],&[]).await?;
            assert_eq!(head.status,200);
            assert_eq!(head.header("upload-offset"),Some("77"));
            assert_eq!(head.header("roxifile-committed-sha256"),Some(prefix_hash.as_str()));
            let patch=|source:String,committed:String| {
                let location=&location;let csrf=&csrf;let cookie=&cookie;let bytes=&bytes;
                async move{
                    http_request(address,"PATCH",location,&[
                        ("Tus-Resumable","1.0.0".into()),("Upload-Offset",prefix.to_string()),
                        ("Content-Type","application/offset+octet-stream".into()),
                        ("Upload-Checksum",format!("sha256 {}",STANDARD.encode(Sha256::digest(&bytes[prefix..])))),
                        ("Roxifile-Ciphertext-SHA256",source),("Roxifile-Committed-SHA256",committed),
                        ("X-CSRF-TOKEN",csrf.clone()),("Cookie",cookie.clone()),
                    ],&bytes[prefix..]).await
                }
            };
            let mut different=bytes.clone();different[100]^=1;
            assert_eq!(patch(digest(&different),prefix_hash.clone()).await?.status,409);
            assert_eq!(patch(identity.clone(),digest(b"wrong prefix")).await?.status,409);
            let done=patch(identity.clone(),prefix_hash).await?;
            assert_eq!(done.status,204,"{}",String::from_utf8_lossy(&done.body));
            assert_eq!(done.header("roxifile-protected-integrity"),Some("sha256-verified"));
            assert_eq!(done.header("upload-offset"),Some("1104"));
            let row=db::query!("SELECT ingress_bytes,confirmed_bytes,encode(protected_verified_sha256,'hex') AS verified,spool_key::text AS spool_key,state FROM upload_transfers WHERE id={key}").select_one().await?.unwrap();
            assert_eq!(row.try_get::<i64>("ingress_bytes")?,1104);
            assert_eq!(row.try_get::<i64>("confirmed_bytes")?,0);
            assert_eq!(row.try_get::<String>("verified")?,identity);
            assert_eq!(row.try_get::<String>("state")?,"queued");
            assert_eq!(std::fs::read(dir.path().join(format!("{}.data",row.try_get::<String>("spool_key")?)))?,bytes);
            server.stop()?;
            println!("PROTECTED_RESUME_RESULT server_signal=9 recovered_offset=77 wrong_identity_rejected=true wrong_prefix_rejected=true completed_offset=1104 sha256_verified=true");
            Ok(())
        }).await.unwrap()
    });
}

#[laravel::test]
async fn global_trash_verified_files_mixed_restore_and_purge_are_owner_scoped(app: Application) -> laravel::Result<()> {
    use app::domains::catalog::{self, Edit};
    use serde_json::json;
    let (_root, spool, b) = fixture(PART + 17, 2).await?;
    let sim = Simulator::start(b, Duration::from_millis(5), Fault::None).await?;
    assert_eq!(forward(&spool, &sim, b, 2).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, b).await?;
    let owner = b.user_id;
    let user = User::query().filter(User::id.eq(owner as u64)).first_or_fail().await?;
    let other = User::factory().create().await?;
    let id = db::query!("SELECT id FROM files WHERE user_id={owner}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let a = catalog::create_directory(&user, None, "A").await?;
    let bdir = catalog::create_directory(&user, None, "B").await?;
    let deleted_dir = catalog::create_directory(&user, Some(a), "Deleted folder").await?;
    catalog::edit_file(&user, id, Edit::Move(Some(a))).await?;
    let nested = catalog::copy_file(&user, id, Some(deleted_dir), Some("Nested file")).await?;
    let root = catalog::copy_file(&user, id, None, Some("Root file")).await?;
    let active = catalog::copy_file(&user, id, Some(bdir), Some("Active file")).await?;
    let mut trashed = vec![id, root];
    for n in 0..51 {
        let copy = catalog::copy_file(&user, id, Some(bdir), Some(&format!("Deleted {n}"))).await?;
        trashed.push(copy);
    }
    for item in trashed.iter().chain(std::iter::once(&nested)) {
        catalog::edit_file(&user, *item, Edit::Trash).await?;
    }
    catalog::edit_directory(&user, deleted_dir, Edit::Trash).await?;
    let path = "/files/verified?trash=1&trash_scope=all";
    let first = app.get(path).acting_as(&user).await;
    first
        .assert_ok()
        .assert_header("cache-control", "private, no-store")
        .assert_json_count_at("data", 50);
    let cursor = first.json()["next_cursor"].as_str().unwrap().to_owned();
    let second = app.get(format!("{path}&before={cursor}")).acting_as(&user).await;
    second.assert_ok().assert_json_count_at("data", 3);
    assert!(second.json()["next_cursor"].is_null());
    let first_data = first.json();
    let second_data = second.json();
    let mut ids = std::collections::BTreeSet::new();
    for row in first_data["data"]
        .as_array()
        .unwrap()
        .iter()
        .chain(second_data["data"].as_array().unwrap())
    {
        let entry = row["id"].as_str().unwrap().parse::<i64>()?;
        assert!(ids.insert(entry));
        assert!(matches!(row["original_location"].as_str(), Some("/" | "/A" | "/B")));
    }
    assert_eq!(ids, trashed.iter().copied().collect());
    assert!(!ids.contains(&nested) && !ids.contains(&active));
    app.get(path)
        .acting_as(&other)
        .await
        .assert_ok()
        .assert_json_count_at("data", 0);
    app.get(path).await.assert_status(401);
    app.get("/files/verified?trash=1")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.id", root.to_string());
    app.post("/files/bulk").acting_as(&user).json(json!({"action":"restore","items":[{"kind":"directory","id":deleted_dir.to_string()},{"kind":"file","id":id.to_string()}]})).await.assert_ok();
    app.get(format!("/files/verified?directory={deleted_dir}&trash=1"))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("data.0.id", nested.to_string());
    app.get(format!("/files/verified?directory={a}"))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("data.0.id", id.to_string());
    let purge = json!({"confirmation":"PERMANENTLY_DELETE","items":[{"kind":"file","id":nested.to_string()},{"kind":"file","id":root.to_string()}]});
    app.post("/files/purge")
        .acting_as(&other)
        .json(&purge)
        .await
        .assert_not_found();
    app.post("/files/purge")
        .acting_as(&user)
        .json(purge)
        .await
        .assert_ok()
        .assert_json_path("deleted_files", 2)
        .assert_json_path("objects_pending_provider_deletion", 0)
        .assert_json_path("provider_deletion_confirmed", false);
    assert_eq!(sim.publishes(), 1);
    app.assert_database_count("storage_objects", 1).await;
    Ok(())
}

async fn assert_foreign_download_and_upload_routes_hidden(
    app: &Application,
    bob: &User,
    fa: i64,
    fb: i64,
    dbb: i64,
    da: i64,
) -> laravel::Result<()> {
    use serde_json::json;
    let item = |id: i64| json!({"kind":"file","id":id.to_string()});
    // Matching content and a guessed share-looking query cannot broaden scope.
    for suffix in [
        "properties",
        "versions",
        "download?version=1",
        "preview",
        "preview-text",
        "download-status",
    ] {
        let path = format!("/files/{fa}/{suffix}");
        app.get(&path).acting_as(bob).await.assert_not_found();
    }
    app.request(laravel::http::Method::HEAD, format!("/files/{fa}/download"))
        .acting_as(bob)
        .await
        .assert_not_found();
    app.post(format!("/files/{fa}/download-status"))
        .acting_as(bob)
        .await
        .assert_not_found();
    for action in ["pause", "resume", "cancel", "evict"] {
        app.patch(format!("/files/{fa}/download-status"))
            .acting_as(bob)
            .json(json!({"action":action}))
            .await
            .assert_not_found();
    }
    app.get(format!("/directories/{da}/breadcrumbs"))
        .acting_as(bob)
        .await
        .assert_not_found();
    app.get(format!("/files/verified?directory={da}"))
        .acting_as(bob)
        .await
        .assert_not_found();
    app.get(format!("/directories?directory={da}"))
        .acting_as(bob)
        .await
        .assert_not_found();
    app.get("/files/verified?collection=duplicates")
        .acting_as(bob)
        .await
        .assert_ok()
        .assert_json_count_at("data", 0);
    for action in ["copy", "move"] {
        app.post("/files/bulk")
            .acting_as(bob)
            .json(json!({"action":action,"items":[item(fb),item(fa)],"parent_id":dbb.to_string()}))
            .await
            .assert_not_found();
        app.post("/files/bulk")
            .acting_as(bob)
            .json(json!({"action":action,"items":[item(fb)],"parent_id":da.to_string()}))
            .await
            .assert_not_found();
        app.post("/files/bulk")
            .acting_as(bob)
            .json(
                json!({"action":action,"items":[{"kind":"directory","id":dbb.to_string()}],"parent_id":da.to_string()}),
            )
            .await
            .assert_not_found();
    }
    app.post(format!("/files/{fa}/copy"))
        .acting_as(bob)
        .json(json!({"parent_id":dbb.to_string()}))
        .await
        .assert_not_found();
    app.post(format!("/files/{fb}/copy"))
        .acting_as(bob)
        .json(json!({"parent_id":da.to_string()}))
        .await
        .assert_not_found();
    app.patch(format!("/files/{fb}"))
        .acting_as(bob)
        .json(json!({"action":"move","parent_id":da.to_string()}))
        .await
        .assert_not_found();
    app.post(format!("/files/{fb}/versions"))
        .acting_as(bob)
        .json(json!({"expected_version":1,"source_file_id":fa.to_string(),"source_version":1}))
        .await
        .assert_not_found();
    app.patch("/files/bulk-metadata").acting_as(bob).json(json!({"items":[{"id":fb.to_string(),"revision":"0"},{"id":fa.to_string(),"revision":"0"}],"key":"project","action":"set","value":"forged"})).await.assert_not_found();
    for action in ["trash", "restore"] {
        app.post("/files/bulk")
            .acting_as(bob)
            .json(json!({"action":action,"items":[item(fb),item(fa)]}))
            .await
            .assert_not_found();
    }
    Ok(())
}

/// Until explicit grants exist, knowing another owner's IDs or identical
/// content digest must not confer catalog, storage or destination authority.
#[laravel::test(app = isolated_tus_app)]
async fn sharing_boundary_never_combines_foreign_sources_or_destinations(app: Application) -> laravel::Result<()> {
    use app::domains::{
        catalog::{self, Edit, copy_workflow},
        storage::migration,
    };
    use serde_json::json;
    let spool = app.config().section::<app::config::SpoolStorage>().open()?;
    let alice = User::factory().create().await?;
    let alice_id = i64::try_from(alice.id)?;
    let alice_session = registry::create(alice_id, ConnectionKind::Personal).await?;
    db::query!("UPDATE telegram_sessions SET state='authorized',telegram_account_id=123456789,verified_home_dc=2,encrypted_snapshot='simulated-test-only' WHERE id={alice_session}").update().await?;
    let (public_a, _) = spool
        .reserve_tus(
            alice_id,
            FileSize::new(64)?,
            nz(PART as u32),
            nz(4000),
            nz(1),
            TusReservationOptions {
                metadata: String::new(),
                ttl_seconds: 3600,
            },
        )
        .await?;
    let a = provider::bind(
        alice_id,
        durable::tus_info(alice_id, &public_a).await?.id,
        alice_session,
    )
    .await?;
    append(&spool, a, 0, 64).await?;
    let sim_a = Simulator::start(a, Duration::ZERO, Fault::None).await?;
    assert_eq!(forward(&spool, &sim_a, a, 1).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim_a, a).await?;
    let bob = User::factory().create().await?;
    let bob_id = i64::try_from(bob.id)?;
    let session = registry::create(bob_id, ConnectionKind::Personal).await?;
    db::query!("UPDATE telegram_sessions SET state='authorized',telegram_account_id=987654321,verified_home_dc=2,encrypted_snapshot='simulated-test-only' WHERE id={session}").update().await?;
    let (public, _) = spool
        .reserve_tus(
            bob_id,
            FileSize::new(64)?,
            nz(PART as u32),
            nz(4000),
            nz(1),
            TusReservationOptions {
                metadata: String::new(),
                ttl_seconds: 3600,
            },
        )
        .await?;
    let b = provider::bind(bob_id, durable::tus_info(bob_id, &public).await?.id, session).await?;
    append(&spool, b, 0, 64).await?;
    let sim_b = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    assert_eq!(forward(&spool, &sim_b, b, 1).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim_b, b).await?;
    let oa = a.transfer.get();
    let ob = b.transfer.get();
    let fa = db::query!("SELECT id FROM files WHERE user_id={alice_id} AND object_id={oa}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let fb = db::query!("SELECT id FROM files WHERE user_id={bob_id} AND object_id={ob}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let da = catalog::create_directory(&alice, None, "Alice private").await?;
    let dbb = catalog::create_directory(&bob, None, "Bob private").await?;
    catalog::edit_file(&alice, fa, Edit::Move(Some(da))).await?;
    catalog::edit_file(&bob, fb, Edit::Move(Some(dbb))).await?;
    let pa = catalog::properties(&alice, fa).await?;
    let pb = catalog::properties(&bob, fb).await?;
    assert_eq!(pa.sha256, pb.sha256);
    assert_ne!(oa, ob);
    app.get(format!("/files/{fa}/download?version=1&share_token={}", "a".repeat(64)))
        .acting_as(&bob)
        .await
        .assert_not_found();
    app.post(format!("/s/{}/files/{fa}/save", "a".repeat(64)))
        .acting_as(&bob)
        .json(json!({"parent_id":dbb.to_string()}))
        .await
        .assert_not_found();
    app.post(format!("/workspaces/1/files/{fa}/save"))
        .acting_as(&bob)
        .json(json!({"parent_id":dbb.to_string()}))
        .await
        .assert_not_found();
    app.post("/tus")
        .acting_as(&bob)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", "64")
        .header("roxifile-telegram-session", session.to_string())
        .header("roxifile-directory", da.to_string())
        .await
        .assert_not_found();
    app.post("/tus")
        .acting_as(&bob)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", "64")
        .header("roxifile-telegram-session", alice_session.to_string())
        .header("roxifile-directory", dbb.to_string())
        .await
        .assert_not_found();
    assert_eq!(
        db::query!("SELECT count(*) FROM upload_transfers")
            .scalar::<i64>()
            .await?,
        Some(2)
    );
    let reserved_a = spool.audit_budget(alice_id).await?.owner_reserved_bytes;
    let reserved_b = spool.audit_budget(bob_id).await?.owner_reserved_bytes;
    let item = |id: i64| json!({"kind":"file","id":id.to_string()});
    assert_foreign_download_and_upload_routes_hidden(&app, &bob, fa, fb, dbb, da).await?;
    let request = "c5dfd923-798b-45d0-9991-c9e8e7c00101";
    let copy = copy_workflow::copy_once(&alice, request, fa, Some(da), Some("Alice alias")).await?;
    assert!(
        copy_workflow::copy_once(&bob, request, fa, Some(dbb), Some("Alice alias"))
            .await
            .is_err()
    );
    assert!(migration::cutover(&bob, request, fb, 1, fa, 1).await.is_err());
    // Direct database writes cannot create cross-owner references either.
    let rejected = db::transaction(async |_| {
        db::query!(
            "INSERT INTO files(user_id,object_id,directory_id,name) VALUES({bob_id},{oa},{dbb},'foreign alias')"
        )
        .insert()
        .await?;
        Ok::<_, laravel::Error>(())
    })
    .await;
    assert!(rejected.is_err());
    assert!(
        db::transaction(async |_| {
            db::query!("UPDATE files SET directory_id={da} WHERE id={fb} AND user_id={bob_id}")
                .update()
                .await?;
            Ok::<_, laravel::Error>(())
        })
        .await
        .is_err()
    );
    assert!(
        db::transaction(async |_| {
            db::query!(
                "INSERT INTO file_versions(file_id,user_id,version_number,object_id) VALUES({fb},{bob_id},2,{oa})"
            )
            .insert()
            .await?;
            Ok::<_, laravel::Error>(())
        })
        .await
        .is_err()
    );
    // No mixed selection can purge an owned item when another item is foreign.
    catalog::edit_file(&alice, fa, Edit::Trash).await?;
    catalog::edit_file(&bob, fb, Edit::Trash).await?;
    app.post("/files/purge")
        .acting_as(&bob)
        .json(json!({"confirmation":"PERMANENTLY_DELETE","items":[item(fb),item(fa)]}))
        .await
        .assert_not_found();
    assert_eq!(
        db::query!("SELECT count(*) FROM files WHERE id IN ({fa},{fb}) AND deleted_at IS NOT NULL")
            .scalar::<i64>()
            .await?,
        Some(2)
    );
    catalog::edit_file(&alice, fa, Edit::Restore).await?;
    catalog::edit_file(&bob, fb, Edit::Restore).await?;
    let now_a = catalog::properties(&alice, fa).await?;
    let now_b = catalog::properties(&bob, fb).await?;
    assert_eq!(now_a.custom_metadata, pa.custom_metadata);
    assert_eq!(now_b.custom_metadata, pb.custom_metadata);
    assert_eq!(now_a.metadata_revision, pa.metadata_revision);
    assert_eq!(now_b.metadata_revision, pb.metadata_revision);
    assert_eq!(db::query!("SELECT count(*) FROM files WHERE (id IN ({fa},{copy}) AND user_id={alice_id} AND directory_id={da} AND object_id={oa} AND current_version=1) OR (id={fb} AND user_id={bob_id} AND directory_id={dbb} AND object_id={ob} AND current_version=1)").scalar::<i64>().await?,Some(3));
    assert_eq!(db::query!("SELECT count(*) FROM files").scalar::<i64>().await?, Some(3));
    assert_eq!(
        db::query!("SELECT count(*) FROM storage_objects")
            .scalar::<i64>()
            .await?,
        Some(2)
    );
    assert_eq!(
        db::query!("SELECT count(*) FROM storage_object_deletion_requests")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    assert_eq!(
        db::query!("SELECT count(*) FROM catalog_copy_receipts WHERE user_id={bob_id}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    assert_eq!(
        db::query!("SELECT count(*) FROM storage_cutover_receipts")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    assert_eq!(spool.audit_budget(alice_id).await?.owner_reserved_bytes, reserved_a);
    assert_eq!(spool.audit_budget(bob_id).await?.owner_reserved_bytes, reserved_b);
    assert_eq!(sim_a.publishes(), 1);
    assert_eq!(sim_b.publishes(), 1);
    assert_eq!(sim_a.deletes(), 0);
    assert_eq!(sim_b.deletes(), 0);
    app.get(format!("/files/{fb}/download"))
        .acting_as(&bob)
        .await
        .assert_ok();
    println!(
        "SHARING_BOUNDARY_RESULT owners=2 equal_digest=true foreign_access_denied=true mixed_atomic=true owner_references=true receipts_scoped=true quota_unchanged=true provider_deletes=0"
    );
    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn storage_quota_tracks_unique_objects_versions_and_verified_reclamation(
    app: Application,
) -> laravel::Result<()> {
    use app::domains::telegram::deletion::{self, Mode};
    use app::domains::{
        catalog::{self, BulkItem, Edit, ItemKind, versions},
        storage::quota,
    };
    let (root, spool, a) = fixture(64, 1).await?;
    let owner = a.user_id;
    let user = User::find_or_fail(u64::try_from(owner)?).await?;
    db::query!("UPDATE storage_quota_limits SET limit_bytes=128 WHERE user_id={owner}")
        .update()
        .await?;
    let charge = quota::usage(&user).await?;
    assert_eq!(charge.charged_bytes, "64");
    assert_eq!(charge.reserved_bytes, "64");
    assert_eq!(charge.verified_bytes, "0");
    let sim = Simulator::start(a, Duration::ZERO, Fault::None).await?;
    assert_eq!(forward(&spool, &sim, a, 1).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, a).await?;
    let oa = a.transfer.get();
    let fa = db::query!("SELECT id FROM files WHERE user_id={owner} AND object_id={oa}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let usage = quota::usage(&user).await?;
    assert_eq!(usage.charged_bytes, "64");
    assert_eq!(usage.reserved_bytes, "0");
    assert_eq!(usage.verified_bytes, "64");
    assert_eq!(usage.logical_file_bytes, "64");
    let alias = catalog::copy_file(&user, fa, None, Some("Logical alias")).await?;
    let usage = quota::usage(&user).await?;
    assert_eq!(usage.logical_file_bytes, "128");
    assert_eq!(usage.charged_bytes, "64");
    catalog::edit_file(&user, alias, Edit::Trash).await?;
    assert_eq!(quota::usage(&user).await?.logical_file_bytes, "128");
    catalog::edit_file(&user, alias, Edit::Restore).await?;
    let (public, _) = spool
        .reserve_tus(
            owner,
            FileSize::new(64)?,
            nz(PART as u32),
            nz(4000),
            nz(1),
            TusReservationOptions {
                metadata: String::new(),
                ttl_seconds: 3600,
            },
        )
        .await?;
    let b = provider::bind(owner, durable::tus_info(owner, &public).await?.id, a.session_id).await?;
    assert_eq!(provider::bind(owner, b.transfer, b.session_id).await?, b);
    assert_eq!(quota::usage(&user).await?.charged_bytes, "128");
    append(&spool, b, 0, 64).await?;
    let sim_b = Simulator::start(b, Duration::ZERO, Fault::None).await?;
    assert_eq!(forward(&spool, &sim_b, b, 1).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim_b, b).await?;
    let ob = b.transfer.get();
    let fb = db::query!("SELECT id FROM files WHERE user_id={owner} AND object_id={ob}")
        .scalar::<i64>()
        .await?
        .unwrap();
    // Independently published equal bytes are separate objects, but aliases
    // and version references do not multiply their charge.
    assert_eq!(
        catalog::properties(&user, fa).await?.sha256,
        catalog::properties(&user, fb).await?.sha256
    );
    versions::append(&user, fa, 1, versions::Source::File(fb, 1)).await?;
    let usage = quota::usage(&user).await?;
    assert_eq!(usage.charged_bytes, "128");
    assert_eq!(usage.verified_bytes, "128");
    assert_eq!(usage.logical_file_bytes, "192");
    assert_eq!(usage.logical_file_count, "3");
    let purge = |id| BulkItem {
        kind: ItemKind::File,
        id,
    };
    catalog::edit_file(&user, alias, Edit::Trash).await?;
    assert_eq!(catalog::purge(&user, &[purge(alias)]).await?.objects_pending, 0);
    catalog::edit_file(&user, fb, Edit::Trash).await?;
    assert_eq!(catalog::purge(&user, &[purge(fb)]).await?.objects_pending, 0);
    assert_eq!(quota::usage(&user).await?.charged_bytes, "128");
    // Only the remaining file's two historical objects are still charged.
    spool.request_verified_retirement(owner, a.transfer).await?;
    assert_eq!(spool.retire_spools().await?.cleaned, 1);
    assert_eq!(quota::usage(&user).await?.charged_bytes, "128");
    assert_eq!(spool.audit_budget(owner).await?.owner_reserved_bytes, "64");
    spool.request_cache(owner, oa).await?;
    assert_eq!(
        spool.fill_cache_parallel(&sim, a, 1).await?,
        app::domains::transfers::durable::spool::CacheTick::Ready
    );
    assert_eq!(spool.audit_budget(owner).await?.owner_reserved_bytes, "128");
    assert_eq!(quota::usage(&user).await?.charged_bytes, "128");
    catalog::edit_file(&user, fa, Edit::Trash).await?;
    assert_eq!(catalog::purge(&user, &[purge(fa)]).await?.objects_pending, 2);
    let usage = quota::usage(&user).await?;
    assert_eq!(usage.retirement_pending_bytes, "128");
    assert_eq!(usage.verified_bytes, "0");
    assert_eq!(usage.logical_file_bytes, "0");
    assert_eq!(usage.remaining_bytes, "0");
    deletion::settle(&spool, &sim, a, Mode::Dispatch).await?;
    assert_eq!(app::domains::storage::actions::deletion::record_reclaimed().await?, 0);
    assert_eq!(quota::usage(&user).await?.charged_bytes, "128");
    assert_eq!(spool.reconcile_download_cache_removals().await?, 1);
    assert_eq!(app::domains::storage::actions::deletion::record_reclaimed().await?, 1);
    assert_eq!(quota::usage(&user).await?.charged_bytes, "64");
    deletion::settle(&spool, &sim_b, b, Mode::Dispatch).await?;
    assert_eq!(quota::usage(&user).await?.charged_bytes, "64");
    assert_eq!(spool.retire_spools().await?.cleaned, 1);
    assert_eq!(app::domains::storage::actions::deletion::record_reclaimed().await?, 1);
    assert_eq!(app::domains::storage::actions::deletion::record_reclaimed().await?, 0);
    app.get("/files/quota")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_path("charged_bytes", "0")
        .assert_json_path("remaining_bytes", "128")
        .assert_json_path("retirement_pending_bytes", "0");
    assert_eq!(spool.audit_budget(owner).await?.owner_reserved_bytes, "0");
    assert_eq!(sim.publishes(), 1);
    assert_eq!(sim_b.publishes(), 1);
    assert_eq!(sim.deletes(), 1);
    assert_eq!(sim_b.deletes(), 1);
    assert!(root.path().exists());
    println!(
        "STORAGE_QUOTA_RESULT unique_objects=2 alias_free=true versions_preserved=true cache_separate=true purge_retained=true reclaimed_bytes=128"
    );
    Ok(())
}

#[test]
#[ignore = "requires disposable private PostgreSQL cluster; scripts/qa-crash-local.sh --storage-quota"]
fn local_storage_quota_concurrent_binding_admission() {
    use app::domains::storage::quota::{self, QuotaExceeded};
    let root = crash_cluster_root();
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
        let app=crash_app(&root);
        app.scope(async ||verify_crash_cluster(&root).await).await.unwrap();
        app.command("migrate --force").await.assert_successful();
        let other_app=crash_app(&root);
        app.scope(async || -> laravel::Result<()> {
            let (_dir,spool,owner,session,left)=unbound_fixture(60,1).await?;
            let user=User::find_or_fail(u64::try_from(owner)?).await?;
            let second_session=registry::create(owner,ConnectionKind::Personal).await?;
            db::query!("UPDATE telegram_sessions SET state='authorized',telegram_account_id=987654321,verified_home_dc=2,encrypted_snapshot='simulated-test-only' WHERE id={second_session}").update().await?;
            let (public,_)=spool.reserve_tus(owner,FileSize::new(60)?,nz(PART as u32),nz(4000),nz(1),TusReservationOptions{metadata:String::new(),ttl_seconds:3600}).await?;
            let right=durable::tus_info(owner,&public).await?.id;
            db::query!("INSERT INTO storage_quota_limits(user_id,limit_bytes) VALUES({owner},100)").insert().await?;
            // Pre-reserve both physical sources, so only the remote quota
            // row can arbitrate the race, not the global spool budget lock.
            let (l,r)=tokio::time::timeout(Duration::from_secs(10),async {
                tokio::join!(
                    app.scope(async ||db::transaction(async |_| {
                        let pid=db::query!("SELECT pg_backend_pid()::bigint").scalar::<i64>().await?.unwrap();
                        let result=provider::bind(owner,left,session).await;
                        Ok::<_,laravel::Error>((pid,result))
                    }).await),
                    other_app.scope(async ||db::transaction(async |_| {
                        let pid=db::query!("SELECT pg_backend_pid()::bigint").scalar::<i64>().await?.unwrap();
                        let result=provider::bind(owner,right,second_session).await;
                        Ok::<_,laravel::Error>((pid,result))
                    }).await)
                )
            }).await.expect("quota admission contention deadline");
            let (lp,l)=l?;let (rp,r)=r?;
            assert_ne!(lp,rp);
            let winner=match (l,r) {
                (Ok(binding),Err(e))|(Err(e),Ok(binding))=>{
                    assert!(e.downcast_ref::<QuotaExceeded>().is_some());binding
                },
                _=>panic!("exactly one reservation must win")
            };
            assert_eq!(quota::usage(&user).await?.charged_bytes,"60");
            assert_eq!(quota::usage(&user).await?.remaining_bytes,"40");
            assert_eq!(provider::bind(owner,winner.transfer,winner.session_id).await?,winner);
            assert_eq!(db::query!("SELECT count(*) FROM telegram_upload_bindings WHERE user_id={owner}").scalar::<i64>().await?,Some(1));
            assert_eq!(spool.audit_budget(owner).await?.owner_reserved_bytes,"120");
            println!("STORAGE_QUOTA_RACE_RESULT independent_connections=true winners=1 remote_bytes=60 physical_reserved=120 replay_free=true");
            Ok(())
        }).await.unwrap()
    });
}
