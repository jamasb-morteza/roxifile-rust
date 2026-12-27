use app::domains::transfers::{
    ByteCount, FileSize, PartIndex,
    durable::{
        self,
        spool::{MAX_CHUNK, Spool, TusReservationOptions},
    },
};
use app::models::User;
use laravel::{db, testing::prelude::*};
use sha2::{Digest, Sha256};
use std::{io::Write, num::NonZeroU32, os::unix::fs::PermissionsExt, path::Path};
use tempfile::TempDir;

fn b(n: u64) -> ByteCount {
    ByteCount::new(n).unwrap()
}
fn nz(n: u32) -> NonZeroU32 {
    NonZeroU32::new(n).unwrap()
}
fn root() -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
    dir
}
fn spool(path: &Path, global: u64, user: u64) -> Spool {
    Spool::open(path, b(global), b(user), b(0)).unwrap()
}
async fn user() -> laravel::Result<i64> {
    Ok(i64::try_from(User::factory().create().await?.id).unwrap())
}
async fn reserve(s: &Spool, user: i64, size: u64) -> laravel::Result<durable::UploadId> {
    s.reserve(user, FileSize::new(size)?, nz(4), nz(100), nz(4)).await
}
async fn data_path(dir: &Path, id: durable::UploadId) -> laravel::Result<std::path::PathBuf> {
    let key = id.get();
    let name = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={key}")
        .scalar::<String>()
        .await?
        .unwrap();
    Ok(dir.join(format!("{name}.data")))
}

#[laravel::test]
async fn durable_append_hash_and_uncommitted_tail_recovery(_app: Application) -> laravel::Result<()> {
    let dir = root();
    let s = spool(dir.path(), 100, 100);
    let user = user().await?;
    let id = reserve(&s, user, 12).await?;
    let lease = durable::acquire(user, id, "writer", 60).await?;
    assert!(durable::commit_ingress(&lease, b(0), b(4)).await.is_err());
    assert_eq!(s.append(&lease, b(0), b"abcd".to_vec()).await?.ingress, b(4));
    let path = data_path(dir.path(), id).await?;
    assert_eq!(std::fs::metadata(&path)?.permissions().mode() & 0o777, 0o600);
    assert_eq!(std::fs::read(&path)?, b"abcd");
    assert!(s.append(&lease, b(0), b"bad!".to_vec()).await.is_err());
    assert!(s.read_part(&lease, PartIndex::new(1)).await.is_err());
    let (data, digest) = s.read_part(&lease, PartIndex::new(0)).await?;
    assert_eq!(data, b"abcd");
    assert_eq!(digest.as_bytes().as_slice(), Sha256::digest(b"abcd").as_slice());
    let mut file = std::fs::OpenOptions::new().append(true).open(&path)?;
    file.write_all(b"tail")?;
    file.sync_all()?;
    drop(file);
    assert_eq!(s.recover(&lease).await?.ingress, b(4));
    assert_eq!(std::fs::read(&path)?, b"abcd");
    assert_eq!(s.append(&lease, b(4), b"efgh".to_vec()).await?.ingress, b(8));
    std::fs::OpenOptions::new().write(true).open(&path)?.set_len(6)?;
    assert!(s.recover(&lease).await.is_err());
    assert!(s.append(&lease, b(8), b"ijkl".to_vec()).await.is_err());
    std::fs::remove_file(&path)?;
    assert!(s.recover(&lease).await.is_err());
    assert_eq!(durable::read_progress(user, id).await?.ingress, b(8));
    Ok(())
}

#[laravel::test]
async fn quota_and_cleanup_release_only_after_physical_removal(_app: Application) -> laravel::Result<()> {
    let dir = root();
    let s = spool(dir.path(), 12, 8);
    let a = user().await?;
    let other = user().await?;
    let id = reserve(&s, a, 8).await?;
    assert!(reserve(&s, a, 1).await.is_err());
    let _other_id = reserve(&s, other, 4).await?;
    assert!(reserve(&s, other, 1).await.is_err());
    let lease = durable::acquire(a, id, "writer", 60).await?;
    s.append(&lease, b(0), b"data".to_vec()).await?;
    assert!(s.cleanup(&lease).await.is_err());
    durable::request_cancellation(a, id).await?;
    let settlement = durable::acquire_finalization(a, id, "settler", 60).await?;
    durable::settle_cancellation(&settlement).await?;
    durable::request_spool_cleanup(a, id).await?;
    let cleanup = durable::acquire_cleanup(a, id, "cleaner", 60).await?;
    assert!(durable::record_spool_cleaned(&cleanup).await.is_err());
    assert!(reserve(&s, a, 1).await.is_err());
    // Simulate a crash after unlink + directory sync but before the PostgreSQL receipt.
    let path = data_path(dir.path(), id).await?;
    std::fs::remove_file(&path)?;
    std::fs::File::open(dir.path())?.sync_all()?;
    s.cleanup(&cleanup).await?;
    assert!(!path.exists());
    assert_eq!(durable::read_finalization(a, id).await?.spool_state, "cleaned");
    assert!(reserve(&s, a, 8).await.is_ok());
    Ok(())
}

#[laravel::test]
async fn wrong_root_symlink_and_stale_writer_are_rejected(_app: Application) -> laravel::Result<()> {
    let dir = root();
    let wrong = root();
    let s = spool(dir.path(), 100, 100);
    let wrong_spool = spool(wrong.path(), 100, 100);
    let user = user().await?;
    let id = reserve(&s, user, 8).await?;
    let old = durable::acquire(user, id, "old", 60).await?;
    assert!(wrong_spool.append(&old, b(0), b"abcd".to_vec()).await.is_err());
    assert!(reserve(&wrong_spool, user, 1).await.is_err());
    assert!(s.append(&old, b(0), vec![0; MAX_CHUNK + 1]).await.is_err());
    let path = data_path(dir.path(), id).await?;
    let outside = wrong.path().join("unrelated");
    std::fs::write(&outside, b"keep")?;
    std::os::unix::fs::symlink(&outside, &path)?;
    assert!(s.append(&old, b(0), b"abcd".to_vec()).await.is_err());
    assert_eq!(std::fs::read(&outside)?, b"keep");
    std::fs::remove_file(&path)?;
    s.append(&old, b(0), b"abcd".to_vec()).await?;
    let key = id.get();
    db::query!("UPDATE upload_transfers SET lease_expires_at=clock_timestamp()-interval '1 second' WHERE id={key}")
        .update()
        .await?;
    let new = durable::acquire(user, id, "new", 60).await?;
    assert!(s.append(&old, b(4), b"bad!".to_vec()).await.is_err());
    assert_eq!(std::fs::read(&path)?, b"abcd");
    s.append(&new, b(4), b"efgh".to_vec()).await?;
    assert_eq!(std::fs::read(&path)?, b"abcdefgh");
    Ok(())
}

#[laravel::test]
async fn private_root_disk_floor_and_exclusive_writer(_app: Application) -> laravel::Result<()> {
    let dir = root();
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o755))?;
    assert!(Spool::open(dir.path(), b(100), b(100), b(0)).is_err());
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700))?;
    let blocked = Spool::open(dir.path(), b(100), b(100), ByteCount::MAX)?;
    let user = user().await?;
    assert!(reserve(&blocked, user, 4).await.is_err());
    let s = spool(dir.path(), 100, 100);
    let id = reserve(&s, user, 8).await?;
    let lease = durable::acquire(user, id, "writer", 60).await?;
    s.append(&lease, b(0), b"abcd".to_vec()).await?;
    let path = data_path(dir.path(), id).await?;
    let lock = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path.with_extension("lock"))?;
    rustix::fs::flock(&lock, rustix::fs::FlockOperation::NonBlockingLockExclusive)?;
    assert!(s.append(&lease, b(4), b"efgh".to_vec()).await.is_err());
    drop(lock);
    s.append(&lease, b(4), b"efgh".to_vec()).await?;
    Ok(())
}

#[laravel::test]
async fn cleanup_unlinks_existing_private_data_file(_app: Application) -> laravel::Result<()> {
    let dir = root();
    let s = spool(dir.path(), 100, 100);
    let user = user().await?;
    let id = reserve(&s, user, 4).await?;
    let lease = durable::acquire(user, id, "writer", 60).await?;
    s.append(&lease, b(0), b"data".to_vec()).await?;
    let path = data_path(dir.path(), id).await?;
    assert!(path.exists());
    durable::request_cancellation(user, id).await?;
    let settlement = durable::acquire_finalization(user, id, "settler", 60).await?;
    durable::settle_cancellation(&settlement).await?;
    durable::request_spool_cleanup(user, id).await?;
    let cleanup = durable::acquire_cleanup(user, id, "cleaner", 60).await?;
    s.cleanup(&cleanup).await?;
    assert!(!path.exists());
    assert_eq!(durable::read_finalization(user, id).await?.spool_state, "cleaned");
    Ok(())
}

#[laravel::test]
async fn tus_ingress_uses_an_independent_fence_and_shares_the_worker_spool_safely(
    _app: Application,
) -> laravel::Result<()> {
    let dir = root();
    let s = spool(dir.path(), 100, 100);
    let user = user().await?;
    let (public_id, _expires_at) = s
        .reserve_tus(
            user,
            FileSize::new(8)?,
            nz(4),
            nz(10),
            nz(4),
            TusReservationOptions {
                metadata: "filename dGVzdC50eHQ=".to_owned(),
                ttl_seconds: 3600,
            },
        )
        .await?;
    let info = durable::tus_info(user, &public_id).await?;
    assert_eq!(info.total, b(8));
    assert_eq!(info.offset, b(0));
    assert!(!info.expired);
    assert!(!info.terminated);

    // Browser ingress and Telegram forwarding own separate DB fences.
    let worker = durable::acquire(user, info.id, "telegram-worker", 60).await?;
    let old_ingress = durable::acquire_ingress(user, info.id, 60).await?;
    assert_eq!(
        s.append_ingress(&old_ingress, b(0), b"abcd".to_vec()).await?.ingress,
        b(4)
    );
    let (part, _) = s.read_part(&worker, PartIndex::new(0)).await?;
    assert_eq!(part, b"abcd");
    durable::renew(&worker, 60).await?;

    // An expired ingress owner cannot append or release a successor's lease.
    let key = info.id.get();
    db::query!(
        "UPDATE upload_transfers SET ingress_lease_expires_at=clock_timestamp()-interval '1 second' WHERE id={key}"
    )
    .update()
    .await?;
    let worker_fence = worker.fence();
    assert_eq!(s.recover_expired_ingress().await?, 1);
    assert_eq!(s.recover_expired_ingress().await?, 0);
    assert_eq!(durable::read_progress(user, info.id).await?.ingress, b(4));
    assert_eq!(
        db::query!("SELECT fence FROM upload_transfers WHERE id={key}")
            .scalar::<i64>()
            .await?,
        Some(worker_fence)
    );
    let next_ingress = durable::acquire_ingress(user, info.id, 60).await?;
    assert!(s.append_ingress(&old_ingress, b(4), b"bad!".to_vec()).await.is_err());
    assert_eq!(
        s.append_ingress(&next_ingress, b(4), b"efgh".to_vec()).await?.ingress,
        b(8)
    );
    durable::release_ingress(&old_ingress).await?;
    assert!(durable::acquire_ingress(user, info.id, 60).await.is_err());
    assert_eq!(
        db::query!("SELECT fence FROM upload_transfers WHERE id={key}")
            .scalar::<i64>()
            .await?,
        Some(worker_fence)
    );
    durable::release_ingress(&next_ingress).await?;
    let (part, _) = s.read_part(&worker, PartIndex::new(1)).await?;
    assert_eq!(part, b"efgh");
    durable::renew(&worker, 60).await?;

    // Termination fences both ingress and worker, but physical cleanup waits for settlement.
    durable::terminate_tus(user, info.id).await?;
    assert!(durable::tus_info(user, &public_id).await?.terminated);
    assert!(durable::acquire_ingress(user, info.id, 60).await.is_err());
    assert!(durable::renew(&worker, 60).await.is_err());
    let settlement = durable::acquire_finalization(user, info.id, "settler", 60).await?;
    durable::settle_cancellation(&settlement).await?;
    durable::request_spool_cleanup(user, info.id).await?;
    let cleanup = durable::acquire_cleanup(user, info.id, "cleaner", 60).await?;
    s.cleanup(&cleanup).await?;
    Ok(())
}

mod pipeline_tests {
    use super::*;
    use app::domains::transfers::durable::pipeline::{PartTransport, PartUpload, SendError, TickOutcome, tick};
    use std::{
        sync::{
            Mutex,
            atomic::{AtomicUsize, Ordering},
        },
        time::Duration,
    };

    struct Fake {
        sent: Mutex<Vec<(i64, u32, Vec<u8>)>>,
        active: AtomicUsize,
        peak: AtomicUsize,
        failure: Option<(u32, SendError)>,
    }
    impl Fake {
        fn new(failure: Option<(u32, SendError)>) -> Self {
            Self {
                sent: Mutex::new(Vec::new()),
                active: AtomicUsize::new(0),
                peak: AtomicUsize::new(0),
                failure,
            }
        }
    }
    impl PartTransport for Fake {
        fn scope(&self) -> &str {
            "test:account:2"
        }
        async fn send(&self, part: PartUpload, data: Vec<u8>) -> Result<(), SendError> {
            let active = self.active.fetch_add(1, Ordering::SeqCst) + 1;
            self.peak.fetch_max(active, Ordering::SeqCst);
            tokio::time::sleep(Duration::from_millis(if part.index.get() == 0 { 20 } else { 1 })).await;
            self.active.fetch_sub(1, Ordering::SeqCst);
            self.sent.lock().unwrap().push((part.file_id, part.index.get(), data));
            if let Some((index, error)) = self.failure
                && index == part.index.get()
            {
                return Err(error);
            }
            Ok(())
        }
    }

    async fn tus_fixture(s: &Spool, size: u64) -> laravel::Result<(i64, durable::UploadId)> {
        let user = user().await?;
        let (key, _) = s
            .reserve_tus(
                user,
                FileSize::new(size)?,
                nz(4),
                nz(100),
                nz(4),
                TusReservationOptions {
                    metadata: String::new(),
                    ttl_seconds: 3600,
                },
            )
            .await?;
        Ok((user, durable::tus_info(user, &key).await?.id))
    }

    #[laravel::test]
    async fn pipeline_sends_before_ingress_finishes_and_preserves_provider_id(
        _app: Application,
    ) -> laravel::Result<()> {
        let dir = root();
        let s = spool(dir.path(), 100, 100);
        let (user, id) = tus_fixture(&s, 14).await?;
        let fake = Fake::new(None);
        assert_eq!(
            tick(&s, &fake, user, id, "worker", nz(2)).await?.outcome,
            TickOutcome::WaitingForIngress
        );
        let ingress = durable::acquire_ingress(user, id, 60).await?;
        s.append_ingress(&ingress, b(0), b"abcdefghij".to_vec()).await?;
        let report = tick(&s, &fake, user, id, "worker", nz(2)).await?;
        assert_eq!(report.outcome, TickOutcome::Progress);
        assert_eq!(report.progress.ingress, b(10));
        assert_eq!(report.progress.confirmed, b(8));
        assert_eq!(fake.peak.load(Ordering::SeqCst), 2);
        {
            let sent = fake.sent.lock().unwrap();
            assert_eq!(sent[0].1, 1);
            assert_eq!(sent[1].1, 0);
        }
        s.append_ingress(&ingress, b(10), b"klmn".to_vec()).await?;
        let report = tick(&s, &fake, user, id, "worker", nz(2)).await?;
        assert_eq!(report.outcome, TickOutcome::ReadyToPublish);
        assert_eq!(report.progress.confirmed, b(14));
        assert_eq!(durable::read_finalization(user, id).await?.state, "ready_to_publish");
        let sent = fake.sent.lock().unwrap();
        assert_eq!(sent.len(), 4);
        assert!(sent.iter().all(|p| p.0 == sent[0].0));
        assert_eq!(sent.iter().find(|p| p.1 == 3).unwrap().2, b"mn");
        Ok(())
    }

    #[laravel::test]
    async fn pipeline_retry_keeps_ingress_and_skips_acknowledged_parts(_app: Application) -> laravel::Result<()> {
        let dir = root();
        let s = spool(dir.path(), 100, 100);
        let (user, id) = tus_fixture(&s, 12).await?;
        let ingress = durable::acquire_ingress(user, id, 60).await?;
        s.append_ingress(&ingress, b(0), b"abcdefgh".to_vec()).await?;
        let failed = Fake::new(Some((0, SendError::RateLimited(30))));
        let report = tick(&s, &failed, user, id, "worker", nz(2)).await?;
        assert_eq!(report.outcome, TickOutcome::RetryScheduled);
        assert_eq!(report.progress.confirmed, b(0));
        assert!(tick(&s, &failed, user, id, "worker", nz(2)).await.is_err());
        s.append_ingress(&ingress, b(8), b"ijkl".to_vec()).await?;
        let key = id.get();
        db::query!("UPDATE upload_transfers SET retry_at=clock_timestamp()-interval '1 second' WHERE id={key}")
            .update()
            .await?;
        let good = Fake::new(None);
        let report = tick(&s, &good, user, id, "worker", nz(2)).await?;
        assert_eq!(report.outcome, TickOutcome::ReadyToPublish);
        assert_eq!(report.progress.confirmed, b(12));
        let sent = good.sent.lock().unwrap();
        assert_eq!(sent.len(), 2);
        assert!(sent.iter().all(|p| p.1 != 1));
        assert_eq!(sent[0].0, failed.sent.lock().unwrap()[0].0);
        Ok(())
    }

    #[laravel::test]
    async fn uncertain_provider_result_pauses_without_publication_or_cleanup(_app: Application) -> laravel::Result<()> {
        let dir = root();
        let s = spool(dir.path(), 100, 100);
        let (user, id) = tus_fixture(&s, 8).await?;
        let ingress = durable::acquire_ingress(user, id, 60).await?;
        s.append_ingress(&ingress, b(0), b"abcd".to_vec()).await?;
        let fake = Fake::new(Some((0, SendError::Uncertain)));
        assert_eq!(
            tick(&s, &fake, user, id, "worker", nz(2)).await?.outcome,
            TickOutcome::ReviewRequired
        );
        let info = durable::read_finalization(user, id).await?;
        assert_eq!(info.state, "paused");
        assert_eq!(info.spool_state, "retained");
        assert!(durable::request_spool_cleanup(user, id).await.is_err());
        assert_eq!(durable::read_progress(user, id).await?.confirmed, b(0));
        Ok(())
    }

    struct DuringSend<'a> {
        spool: &'a Spool,
        ingress: &'a durable::IngressLease,
    }

    impl PartTransport for DuringSend<'_> {
        fn scope(&self) -> &str {
            "test:overlap:2"
        }
        async fn send(&self, part: PartUpload, data: Vec<u8>) -> Result<(), SendError> {
            assert_eq!(part.index.get(), 0);
            assert_eq!(data, b"abcd");
            // This happens before the remote ACK is returned to the pipeline.
            let p = self
                .spool
                .append_ingress(self.ingress, b(4), b"efgh".to_vec())
                .await
                .map_err(|_| SendError::Rejected)?;
            assert_eq!(p.ingress, b(8));
            assert_eq!(p.confirmed, b(0));
            Ok(())
        }
    }

    #[laravel::test]
    async fn ingress_can_commit_while_provider_call_is_in_flight(_app: Application) -> laravel::Result<()> {
        let dir = root();
        let s = spool(dir.path(), 100, 100);
        let (user, id) = tus_fixture(&s, 12).await?;
        let ingress = durable::acquire_ingress(user, id, 60).await?;
        s.append_ingress(&ingress, b(0), b"abcd".to_vec()).await?;
        let transport = DuringSend {
            spool: &s,
            ingress: &ingress,
        };
        let report = tick(&s, &transport, user, id, "worker", nz(1)).await?;
        assert_eq!(report.progress.ingress, b(8));
        assert_eq!(report.progress.confirmed, b(4));
        assert_eq!(report.outcome, TickOutcome::Progress);
        Ok(())
    }

    #[laravel::test]
    async fn expired_tus_cannot_dispatch_new_provider_parts(_app: Application) -> laravel::Result<()> {
        let dir = root();
        let s = spool(dir.path(), 100, 100);
        let (user, id) = tus_fixture(&s, 8).await?;
        let ingress = durable::acquire_ingress(user, id, 60).await?;
        s.append_ingress(&ingress, b(0), b"abcd".to_vec()).await?;
        let key = id.get();
        db::query!("UPDATE upload_transfers SET tus_expires_at=clock_timestamp()-interval '1 second' WHERE id={key}")
            .update()
            .await?;
        let fake = Fake::new(None);
        assert!(tick(&s, &fake, user, id, "worker", nz(2)).await.is_err());
        assert!(fake.sent.lock().unwrap().is_empty());
        Ok(())
    }

    #[laravel::test]
    async fn forwarding_backpressure_preserves_offset(_app: Application) -> laravel::Result<()> {
        use app::domains::transfers::durable::spool::MAX_FORWARD_BACKLOG;
        let dir = root();
        let size = MAX_FORWARD_BACKLOG + MAX_CHUNK as u64;
        let s = spool(dir.path(), size, size);
        let user = user().await?;
        let (public_id, _) = s
            .reserve_tus(
                user,
                FileSize::new(size)?,
                nz(MAX_CHUNK as u32),
                nz(100),
                nz(4),
                TusReservationOptions {
                    metadata: String::new(),
                    ttl_seconds: 3600,
                },
            )
            .await?;
        let id = durable::tus_info(user, &public_id).await?.id;
        let ingress = durable::acquire_ingress(user, id, 60).await?;
        let worker = durable::acquire(user, id, "worker", 60).await?;
        durable::bind_provider_upload(&worker, "test:account:2:123").await?;
        for offset in (0..MAX_FORWARD_BACKLOG).step_by(MAX_CHUNK) {
            s.append_ingress(&ingress, b(offset), vec![7; MAX_CHUNK]).await?;
        }
        assert!(
            s.append_ingress(&ingress, b(MAX_FORWARD_BACKLOG), vec![8; MAX_CHUNK])
                .await
                .is_err()
        );
        assert_eq!(durable::read_progress(user, id).await?.ingress, b(MAX_FORWARD_BACKLOG));
        let (_, digest) = s.read_part(&worker, PartIndex::new(0)).await?;
        let part = durable::claim(&worker, PartIndex::new(0), digest).await?;
        durable::acknowledge(&worker, part).await?;
        s.append_ingress(&ingress, b(MAX_FORWARD_BACKLOG), vec![8; MAX_CHUNK])
            .await?;
        assert_eq!(durable::read_progress(user, id).await?.ingress, b(size));
        Ok(())
    }
}

#[laravel::test]
async fn retirement_settles_expiry_only_after_local_io_drains(_app: Application) -> laravel::Result<()> {
    let dir = root();
    let s = spool(dir.path(), 8, 8);
    let owner = user().await?;
    let (public_id, _) = s
        .reserve_tus(
            owner,
            FileSize::new(8)?,
            nz(4),
            nz(100),
            nz(2),
            TusReservationOptions {
                metadata: String::new(),
                ttl_seconds: 60,
            },
        )
        .await?;
    let id = durable::tus_info(owner, &public_id).await?.id;
    let ingress = durable::acquire_ingress(owner, id, 60).await?;
    s.append_ingress(&ingress, b(0), b"abcd".to_vec()).await?;
    let path = data_path(dir.path(), id).await?;
    let lock = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path.with_extension("lock"))?;
    rustix::fs::flock(&lock, rustix::fs::FlockOperation::NonBlockingLockExclusive)?;
    let key = id.get();
    db::query!("UPDATE upload_transfers SET tus_expires_at=clock_timestamp()-interval '1 second' WHERE id={key}")
        .update()
        .await?;
    assert_eq!(durable::expire_incomplete_tus().await?, 1);
    let report = s.retire_spools().await?;
    assert_eq!((report.settled, report.cleaned, report.deferred), (0, 0, 1));
    assert!(path.exists());
    assert!(reserve(&s, owner, 1).await.is_err());
    drop(lock);
    let report = s.retire_spools().await?;
    assert_eq!((report.settled, report.cleaned, report.deferred), (1, 1, 0));
    assert!(!path.exists());
    assert!(path.with_extension("lock").exists());
    assert_eq!(durable::read_finalization(owner, id).await?.spool_state, "cleaned");
    assert!(s.append_ingress(&ingress, b(4), b"efgh".to_vec()).await.is_err());
    assert_eq!(s.retire_spools().await?.cleaned, 0);
    assert!(reserve(&s, owner, 8).await.is_ok());
    Ok(())
}

#[laravel::test]
async fn retirement_preserves_uncertain_parts_and_active_transfers(_app: Application) -> laravel::Result<()> {
    let dir = root();
    let s = spool(dir.path(), 100, 100);
    let owner = user().await?;
    let id = reserve(&s, owner, 8).await?;
    let writer = durable::acquire(owner, id, "writer", 60).await?;
    durable::bind_provider_upload(&writer, "fixture:123").await?;
    s.append(&writer, b(0), b"abcd".to_vec()).await?;
    let (_, hash) = s.read_part(&writer, PartIndex::new(0)).await?;
    let _claim = durable::claim(&writer, PartIndex::new(0), hash).await?;
    assert_eq!(s.retire_spools().await?.cleaned, 0);
    durable::request_cancellation(owner, id).await?;
    assert_eq!(s.retire_spools().await?.settled, 0);
    assert!(durable::acquire_finalization(owner, id, "settler", 60).await.is_err());
    assert!(durable::request_spool_cleanup(owner, id).await.is_err());
    assert!(data_path(dir.path(), id).await?.exists());
    assert_eq!(
        durable::read_finalization(owner, id).await?.state,
        "cancellation_requested"
    );
    Ok(())
}

#[laravel::test]
async fn retirement_reconciles_expired_cleanup_lease_after_unlink(_app: Application) -> laravel::Result<()> {
    let dir = root();
    let s = spool(dir.path(), 8, 8);
    let owner = user().await?;
    let id = reserve(&s, owner, 8).await?;
    let writer = durable::acquire(owner, id, "writer", 60).await?;
    s.append(&writer, b(0), b"abcd".to_vec()).await?;
    durable::request_cancellation(owner, id).await?;
    let settled = durable::acquire_finalization(owner, id, "settler", 60).await?;
    durable::settle_cancellation(&settled).await?;
    durable::request_spool_cleanup(owner, id).await?;
    let old = durable::acquire_cleanup(owner, id, "old", 60).await?;
    let path = data_path(dir.path(), id).await?;
    // Simulated process loss after directory fsync, before the receipt.
    std::fs::remove_file(&path)?;
    std::fs::File::open(dir.path())?.sync_all()?;
    assert!(reserve(&s, owner, 1).await.is_err());
    let key = id.get();
    db::query!("UPDATE upload_transfers SET lease_expires_at=clock_timestamp()-interval '1 second' WHERE id={key}")
        .update()
        .await?;
    assert_eq!(s.retire_spools().await?.cleaned, 1);
    assert!(s.cleanup(&old).await.is_err());
    assert_eq!(durable::read_finalization(owner, id).await?.spool_state, "cleaned");
    assert!(reserve(&s, owner, 8).await.is_ok());
    Ok(())
}

#[laravel::test]
async fn retirement_audit_preserves_unknown_files_and_rejects_wrong_root(_app: Application) -> laravel::Result<()> {
    let dir = root();
    let s = spool(dir.path(), 100, 100);
    let owner = user().await?;
    let id = reserve(&s, owner, 8).await?;
    let writer = durable::acquire(owner, id, "writer", 60).await?;
    s.append(&writer, b(0), b"abcd".to_vec()).await?;
    let path = data_path(dir.path(), id).await?;
    let unowned = "00000000-0000-4000-8000-000000000001.data";
    let unknown = dir.path().join(unowned);
    std::fs::write(&unknown, b"preserve")?;
    std::fs::write(dir.path().join("unrecognized"), b"preserve")?;
    let report = s.audit_orphans(None).await?;
    assert!(report.budget_initialized);
    assert_eq!(report.candidates, vec![unowned.to_owned()]);
    assert_eq!(report.unrecognized, 1);
    assert!(report.next_after.is_none());
    assert_eq!(s.retire_spools().await?.cleaned, 0);
    assert_eq!(std::fs::read(&unknown)?, b"preserve");
    assert!(path.exists());
    let wrong = root();
    assert!(spool(wrong.path(), 100, 100).audit_orphans(None).await.is_err());
    assert!(spool(wrong.path(), 100, 100).retire_spools().await.is_err());
    Ok(())
}

#[laravel::test]
async fn audit_orphans_allows_uninitialized_budget_read_only_and_fails_closed_if_rows_exist(
    _app: Application,
) -> laravel::Result<()> {
    let dir = root();
    let s = spool(dir.path(), 100, 100);
    std::fs::write(dir.path().join(".transfer-supervisor.lock"), b"")?;

    let initial = s.audit_orphans(None).await?;
    assert!(!initial.budget_initialized);
    assert!(initial.candidates.is_empty());
    assert_eq!(initial.unrecognized, 0);
    let budget_count = db::query!("SELECT count(*)::bigint FROM upload_spool_budget")
        .scalar::<i64>()
        .await?
        .unwrap_or(-1);
    assert_eq!(budget_count, 0);

    let unowned = "00000000-0000-4000-8000-000000000002.data";
    let unknown = dir.path().join(unowned);
    let unrecognized = dir.path().join("stray-note");
    std::fs::write(&unknown, b"preserve")?;
    std::fs::write(&unrecognized, b"note")?;

    let report = s.audit_orphans(None).await?;
    assert!(!report.budget_initialized);
    assert_eq!(report.candidates, vec![unowned.to_owned()]);
    assert_eq!(report.unrecognized, 1);
    assert_eq!(std::fs::read(&unknown)?, b"preserve");
    assert_eq!(std::fs::read(&unrecognized)?, b"note");
    let budget_count = db::query!("SELECT count(*)::bigint FROM upload_spool_budget")
        .scalar::<i64>()
        .await?
        .unwrap_or(-1);
    assert_eq!(budget_count, 0);

    let owner = user().await?;
    let _id = reserve(&s, owner, 8).await?;
    let initialized = s.audit_orphans(None).await?;
    assert!(initialized.budget_initialized);

    let wrong = root();
    assert!(spool(wrong.path(), 100, 100).audit_orphans(None).await.is_err());

    db::query!("DELETE FROM upload_spool_budget WHERE singleton")
        .delete()
        .await?;
    assert!(s.audit_orphans(None).await.is_err());
    Ok(())
}

#[laravel::test]
async fn spool_root_rejects_linked_or_untrusted_ancestors_and_detects_replacement(
    _app: Application,
) -> laravel::Result<()> {
    let parent = root();
    let actual = parent.path().join("actual");
    let path = actual.join("private");
    std::fs::create_dir(&actual)?;
    std::fs::create_dir(&path)?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700))?;
    let alias = parent.path().join("alias");
    std::os::unix::fs::symlink(&actual, &alias)?;
    assert!(Spool::open(&alias.join("private"), b(100), b(100), b(0)).is_err());
    assert!(Spool::open(&actual.join("../actual/private"), b(100), b(100), b(0)).is_err());
    std::fs::set_permissions(&actual, std::fs::Permissions::from_mode(0o777))?;
    assert!(Spool::open(&path, b(100), b(100), b(0)).is_err());
    std::fs::set_permissions(&actual, std::fs::Permissions::from_mode(0o700))?;
    let s = spool(&path, 100, 100);
    let owner = user().await?;
    let id = reserve(&s, owner, 8).await?;
    let lease = durable::acquire(owner, id, "root-check", 60).await?;
    let file = data_path(&path, id).await?;
    s.append(&lease, b(0), b"abcd".to_vec()).await?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o750))?;
    assert!(s.append(&lease, b(4), b"efgh".to_vec()).await.is_err());
    assert!(reserve(&s, owner, 4).await.is_err());
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700))?;
    let moved = actual.join("moved");
    std::fs::rename(&path, &moved)?;
    std::fs::create_dir(&path)?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700))?;
    assert!(s.append(&lease, b(4), b"efgh".to_vec()).await.is_err());
    assert!(reserve(&s, owner, 4).await.is_err());
    assert!(!file.exists());
    assert_eq!(std::fs::read(moved.join(file.file_name().unwrap()))?, b"abcd");
    std::fs::remove_dir(&path)?;
    std::fs::rename(&moved, &path)?;
    s.append(&lease, b(4), b"efgh".to_vec()).await?;
    assert_eq!(std::fs::read(file)?, b"abcdefgh");
    Ok(())
}
