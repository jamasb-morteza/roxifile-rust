#[path = "support/tus_app.rs"]
mod tus_app;
use tus_app::isolated_tus_app;

use app::{
    config::SpoolStorage,
    models::User,
    support::{
        telegram::{
            provider,
            registry::{self, ConnectionKind},
        },
        transfers::{
            ByteCount,
            durable::{
                self, UploadId,
                pipeline::{self, PartTransport, PartUpload, SendError, TickOutcome},
            },
        },
    },
};
use laravel::{db, testing::prelude::*};
use std::num::NonZeroU32;

const PART: usize = 524288;

async fn fixture(user: &User, kind: ConnectionKind, account: i64) -> laravel::Result<i64> {
    let owner = i64::try_from(user.id).unwrap();
    let id = registry::create(owner, kind).await?;
    // Synthetic authorized registry row. No real Telegram session or key.
    db::query!("UPDATE telegram_sessions SET state='authorized',telegram_account_id={account},verified_home_dc=2,encrypted_snapshot='synthetic-fixture' WHERE id={id}").update().await?;
    Ok(id)
}

async fn create_bound(app: &Application, user: &User, session: i64, size: usize) -> laravel::Result<UploadId> {
    let result = app
        .post("/tus")
        .acting_as(user)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", size.to_string())
        .header("roxifile-telegram-session", session.to_string())
        .await;
    result.assert_created();
    let public_id = result.header("location").unwrap().rsplit('/').next().unwrap();
    Ok(durable::tus_info(i64::try_from(user.id).unwrap(), public_id).await?.id)
}

struct FakeTransport(String);
impl PartTransport for FakeTransport {
    fn scope(&self) -> &str {
        &self.0
    }
    async fn send(&self, part: PartUpload, data: Vec<u8>) -> Result<(), SendError> {
        assert_eq!(data.len(), if part.index.get() == 0 { PART } else { 4 });
        assert!(data.iter().all(|n| *n == 7));
        Ok(())
    }
}

#[laravel::test(app = isolated_tus_app)]
async fn authenticated_tus_creation_binds_only_own_authorized_personal_session(
    app: Application,
) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let other = User::factory().create().await?;
    let owner = i64::try_from(user.id).unwrap();
    let personal = fixture(&user, ConnectionKind::Personal, 7001).await?;
    let bot = fixture(&user, ConnectionKind::Bot, 7002).await?;
    let foreign = fixture(&other, ConnectionKind::Personal, 7003).await?;
    let pending = registry::create(owner, ConnectionKind::Personal).await?;
    for session in [bot, foreign, pending] {
        let response = app
            .post("/tus")
            .acting_as(&user)
            .header("tus-resumable", "1.0.0")
            .header("upload-length", "524292")
            .header("roxifile-telegram-session", session.to_string())
            .await;
        assert_eq!(response.status().as_u16(), 404);
    }
    app.assert_database_count("upload_transfers", 0).await;
    app.assert_database_count("telegram_upload_bindings", 0).await;
    let id = create_bound(&app, &user, personal, PART + 4).await?;
    let binding = provider::read(owner, id).await?.unwrap();
    assert_eq!(binding.session_id, personal);
    assert_eq!(binding.account_id, 7001);
    assert_eq!(binding.dc_id, 2);
    assert_eq!(binding.destination_key(), "telegram:saved_messages:7001");
    assert!(provider::read(i64::try_from(other.id).unwrap(), id).await?.is_none());
    let another = fixture(&user, ConnectionKind::Personal, 7004).await?;
    assert!(provider::bind(owner, id, another).await.is_err());
    assert_eq!(provider::read(owner, id).await?, Some(binding));
    let key = id.get();
    // Database FK prevents forging the session's owning user/account.
    assert!(
        db::query!("UPDATE telegram_upload_bindings SET session_id={foreign} WHERE transfer_id={key}")
            .update()
            .await
            .is_err()
    );
    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn bound_pipeline_discovers_and_forwards_before_ingress_finishes(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id).unwrap();
    let session = fixture(&user, ConnectionKind::Personal, 8001).await?;
    let id = create_bound(&app, &user, session, PART + 4).await?;
    let binding = provider::read(owner, id).await?.unwrap();
    let spool = app.config().section::<SpoolStorage>().open()?;
    let width = NonZeroU32::new(4).unwrap();
    assert!(provider::next_ready(owner, session, 2).await?.is_none());
    let ingress = durable::acquire_ingress(owner, id, 60).await?;
    spool.append_ingress(&ingress, ByteCount::ZERO, vec![7; PART]).await?;
    assert_eq!(provider::next_ready(owner, session, 2).await?, Some(binding));
    assert!(provider::next_ready(owner, session, 4).await?.is_none());
    assert!(
        pipeline::tick(&spool, &FakeTransport("wrong".to_owned()), owner, id, "test", width)
            .await
            .is_err()
    );
    assert_eq!(durable::read_progress(owner, id).await?.confirmed, ByteCount::ZERO);
    let fake = FakeTransport(binding.scope());
    let report = pipeline::tick(&spool, &fake, owner, id, "test", width).await?;
    assert_eq!(report.outcome, TickOutcome::Progress);
    assert_eq!(report.progress.confirmed.get(), PART as u64);
    assert!(provider::next_ready(owner, session, 2).await?.is_none());
    spool
        .append_ingress(&ingress, ByteCount::new(PART as u64)?, vec![7; 4])
        .await?;
    let report = pipeline::tick(&spool, &fake, owner, id, "test", width).await?;
    assert_eq!(report.outcome, TickOutcome::ReadyToPublish);
    assert_eq!(report.progress.confirmed.get(), (PART + 4) as u64);
    assert!(provider::next_ready(owner, session, 2).await?.is_none());
    assert_eq!(durable::read_finalization(owner, id).await?.state, "ready_to_publish");
    // No publication is performed by a part-forwarding tick.
    durable::request_cancellation(owner, id).await?;
    let settle = durable::acquire_finalization(owner, id, "settler", 60).await?;
    durable::settle_cancellation(&settle).await?;
    durable::request_spool_cleanup(owner, id).await?;
    let cleanup = durable::acquire_cleanup(owner, id, "cleaner", 60).await?;
    spool.cleanup(&cleanup).await?;
    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn scheduler_rejects_stale_session_dc_and_expired_worker_takeover(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id).unwrap();
    let session = fixture(&user, ConnectionKind::Personal, 9001).await?;
    let id = create_bound(&app, &user, session, PART + 4).await?;
    let spool = app.config().section::<SpoolStorage>().open()?;
    let ingress = durable::acquire_ingress(owner, id, 60).await?;
    spool.append_ingress(&ingress, ByteCount::ZERO, vec![7; PART]).await?;
    db::query!("UPDATE telegram_sessions SET verified_home_dc=3 WHERE id={session}")
        .update()
        .await?;
    assert!(provider::next_ready(owner, session, 2).await?.is_none());
    let binding = provider::read(owner, id).await?.unwrap();
    assert!(
        pipeline::tick(
            &spool,
            &FakeTransport(binding.scope()),
            owner,
            id,
            "test",
            NonZeroU32::new(1).unwrap()
        )
        .await
        .is_err()
    );
    db::query!("UPDATE telegram_sessions SET verified_home_dc=2 WHERE id={session}")
        .update()
        .await?;
    let _lease = durable::acquire(owner, id, "abandoned-worker", 60).await?;
    let key = id.get();
    db::query!("UPDATE upload_transfers SET lease_expires_at=clock_timestamp()-interval '1 second' WHERE id={key}")
        .update()
        .await?;
    assert!(provider::next_ready(owner, session, 2).await?.is_none());
    assert!(durable::acquire(owner, id, "new-worker", 60).await.is_err());
    assert!(
        pipeline::tick(
            &spool,
            &FakeTransport(binding.scope()),
            owner,
            id,
            "test",
            NonZeroU32::new(1).unwrap()
        )
        .await
        .is_err()
    );
    durable::request_cancellation(owner, id).await?;
    let settle = durable::acquire_finalization(owner, id, "settler", 60).await?;
    durable::settle_cancellation(&settle).await?;
    durable::request_spool_cleanup(owner, id).await?;
    let cleanup = durable::acquire_cleanup(owner, id, "cleaner", 60).await?;
    spool.cleanup(&cleanup).await?;
    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn account_scheduler_honors_flood_wait_and_blocks_uncertain_dispatch(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id).unwrap();
    let session = fixture(&user, ConnectionKind::Personal, 9101).await?;
    let first = create_bound(&app, &user, session, PART + 4).await?;
    let second = create_bound(&app, &user, session, PART + 4).await?;
    let spool = app.config().section::<SpoolStorage>().open()?;
    let ingress = durable::acquire_ingress(owner, second, 60).await?;
    spool.append_ingress(&ingress, ByteCount::ZERO, vec![7; PART]).await?;
    let lease = durable::acquire(owner, first, "fake-worker", 60).await?;
    durable::schedule_retry(&lease, durable::RetryClass::RateLimited, 60).await?;
    assert!(provider::next_ready(owner, session, 2).await?.is_none());
    let key = first.get();
    db::query!("UPDATE upload_transfers SET retry_at=clock_timestamp()-interval '1 second' WHERE id={key}")
        .update()
        .await?;
    assert_eq!(provider::next_ready(owner, session, 2).await?.unwrap().transfer, second);
    let binding = provider::read(owner, first).await?.unwrap();
    let scope = format!("{}:1234", binding.scope());
    let lease = durable::acquire(owner, first, "fake-worker", 60).await?;
    durable::bind_provider_upload(&lease, &scope).await?;
    // Synthetic outcome matching the uncertainty pause in the real pipeline.
    db::query!("UPDATE upload_transfers SET state='paused',lease_owner=NULL,lease_expires_at=NULL WHERE id={key}")
        .update()
        .await?;
    assert!(provider::next_ready(owner, session, 2).await?.is_none());
    durable::request_cancellation(owner, second).await?;
    let settle = durable::acquire_finalization(owner, second, "settler", 60).await?;
    durable::settle_cancellation(&settle).await?;
    durable::request_spool_cleanup(owner, second).await?;
    let cleanup = durable::acquire_cleanup(owner, second, "cleaner", 60).await?;
    spool.cleanup(&cleanup).await?;
    Ok(())
}

mod publication_tests {
    use super::*;
    use app::support::{
        telegram::publication::{self, MessageLocator, PublicationTransport, PublishRequest, RemoteDocument},
        transfers::{
            FileSize,
            durable::spool::{Spool, TusReservationOptions},
        },
    };
    use std::{
        os::unix::fs::PermissionsExt,
        sync::{
            Mutex,
            atomic::{AtomicUsize, Ordering},
        },
    };

    #[derive(Clone, Copy)]
    enum Fault {
        None,
        Ambiguous,
        WrongPeer,
        WrongBytes,
        ShortRead,
    }

    struct FakePublication {
        binding: provider::UploadBinding,
        scope: String,
        fault: Fault,
        sends: AtomicUsize,
        intent: Mutex<Option<(i64, String, String)>>,
    }
    impl FakePublication {
        fn new(binding: provider::UploadBinding, fault: Fault) -> Self {
            Self {
                binding,
                scope: binding.scope(),
                fault,
                sends: AtomicUsize::new(0),
                intent: Mutex::new(None),
            }
        }
    }

    impl PublicationTransport for FakePublication {
        type Location = ();
        fn scope(&self) -> &str {
            &self.scope
        }
        async fn publish(&self, r: &PublishRequest) -> laravel::Result<i32> {
            self.sends.fetch_add(1, Ordering::SeqCst);
            let state = durable::read_finalization(self.binding.user_id, self.binding.transfer).await?;
            assert_eq!(state.state, "publishing");
            assert_eq!(
                state.publication_key.as_deref(),
                Some(format!("telegram:publication:{}", r.random_id).as_str())
            );
            assert_eq!(r.size.get(), (PART + 4) as u64);
            assert_eq!(r.parts, 2);
            assert_eq!(r.md5, format!("{:x}", md5::compute(vec![7; PART + 4])));
            *self.intent.lock().unwrap() = Some((r.random_id, r.filename.clone(), r.caption.clone()));
            if matches!(self.fault, Fault::Ambiguous) {
                return Err(laravel::abort_with(503, "synthetic ambiguous result"));
            }
            Ok(101)
        }
        async fn inspect(&self, id: i32) -> laravel::Result<RemoteDocument<()>> {
            let (_, filename, caption) = self.intent.lock().unwrap().clone().unwrap();
            Ok(RemoteDocument {
                locator: MessageLocator {
                    account_id: if matches!(self.fault, Fault::WrongPeer) {
                        999999
                    } else {
                        self.binding.account_id
                    },
                    message_id: id,
                    document_id: 202,
                    dc_id: self.binding.dc_id,
                },
                size: FileSize::new((PART + 4) as u64)?,
                filename,
                caption,
                location: (),
            })
        }
        async fn read_chunk(&self, _: &(), offset: i64) -> laravel::Result<Vec<u8>> {
            let len = if offset == 0 { PART } else { 4 };
            let len = if matches!(self.fault, Fault::ShortRead) {
                len - 1
            } else {
                len
            };
            Ok(vec![if matches!(self.fault, Fault::WrongBytes) { 8 } else { 7 }; len])
        }
    }

    async fn ready() -> laravel::Result<(tempfile::TempDir, Spool, provider::UploadBinding)> {
        let user = User::factory().create().await?;
        let owner = i64::try_from(user.id).unwrap();
        let session = fixture(&user, ConnectionKind::Personal, 12345).await?;
        let dir = tempfile::tempdir()?;
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700))?;
        let spool = Spool::open(
            dir.path(),
            ByteCount::new(2_000_000)?,
            ByteCount::new(2_000_000)?,
            ByteCount::ZERO,
        )?;
        let nz = |n| NonZeroU32::new(n).unwrap();
        let (public_id, _) = spool
            .reserve_tus(
                owner,
                FileSize::new((PART + 4) as u64)?,
                nz(PART as u32),
                nz(4000),
                nz(4),
                TusReservationOptions {
                    metadata: String::new(),
                    ttl_seconds: 3600,
                },
            )
            .await?;
        let id = durable::tus_info(owner, &public_id).await?.id;
        let binding = provider::bind(owner, id, session).await?;
        let ingress = durable::acquire_ingress(owner, id, 60).await?;
        spool
            .append_ingress(&ingress, ByteCount::ZERO, vec![7; PART + 4])
            .await?;
        durable::release_ingress(&ingress).await?;
        let report = pipeline::tick(&spool, &FakeTransport(binding.scope()), owner, id, "fixture", nz(4)).await?;
        assert_eq!(report.outcome, TickOutcome::ReadyToPublish);
        Ok((dir, spool, binding))
    }

    #[laravel::test]
    async fn publishes_once_then_completes_only_after_full_remote_hash(_app: Application) -> laravel::Result<()> {
        let (_dir, spool, binding) = ready().await?;
        assert_eq!(
            provider::next_publication(binding.user_id, binding.session_id, binding.dc_id).await?,
            Some(binding)
        );
        let transport = FakePublication::new(binding, Fault::None);
        let locator = publication::publish_and_verify(&spool, &transport, binding).await?;
        let final_state = durable::read_finalization(binding.user_id, binding.transfer).await?;
        assert_eq!(final_state.state, "completed");
        assert_eq!(final_state.file_identifier.as_deref(), Some(locator.key().as_str()));
        assert_eq!(final_state.spool_state, "retained");
        assert!(
            publication::publish_and_verify(&spool, &transport, binding)
                .await
                .is_err()
        );
        assert_eq!(transport.sends.load(Ordering::SeqCst), 1);
        assert!(
            provider::next_publication(binding.user_id, binding.session_id, binding.dc_id)
                .await?
                .is_none()
        );
        Ok(())
    }

    #[laravel::test]
    async fn ambiguous_publish_does_not_send_again(_app: Application) -> laravel::Result<()> {
        let (_dir, spool, binding) = ready().await?;
        let transport = FakePublication::new(binding, Fault::Ambiguous);
        assert!(
            publication::publish_and_verify(&spool, &transport, binding)
                .await
                .is_err()
        );
        let state = durable::read_finalization(binding.user_id, binding.transfer).await?;
        assert_eq!(state.state, "needs_review");
        assert!(state.publication_key.is_some());
        assert!(state.file_identifier.is_none());
        assert!(
            publication::publish_and_verify(&spool, &transport, binding)
                .await
                .is_err()
        );
        assert_eq!(transport.sends.load(Ordering::SeqCst), 1);
        assert!(
            durable::request_spool_cleanup(binding.user_id, binding.transfer)
                .await
                .is_err()
        );
        Ok(())
    }

    async fn mismatch(fault: Fault) -> laravel::Result<()> {
        let (_dir, spool, binding) = ready().await?;
        let transport = FakePublication::new(binding, fault);
        assert!(
            publication::publish_and_verify(&spool, &transport, binding)
                .await
                .is_err()
        );
        let state = durable::read_finalization(binding.user_id, binding.transfer).await?;
        assert_eq!(state.state, "needs_review");
        assert_eq!(state.spool_state, "retained");
        assert!(
            durable::request_spool_cleanup(binding.user_id, binding.transfer)
                .await
                .is_err()
        );
        assert_eq!(transport.sends.load(Ordering::SeqCst), 1);
        Ok(())
    }
    #[laravel::test]
    async fn wrong_destination_never_completes(_app: Application) -> laravel::Result<()> {
        mismatch(Fault::WrongPeer).await
    }
    #[laravel::test]
    async fn wrong_destination_digest_never_completes(_app: Application) -> laravel::Result<()> {
        mismatch(Fault::WrongBytes).await
    }
    #[laravel::test]
    async fn short_destination_read_never_completes(_app: Application) -> laravel::Result<()> {
        mismatch(Fault::ShortRead).await
    }

    #[laravel::test]
    async fn reconcile_existing_message_never_dispatches_again(_app: Application) -> laravel::Result<()> {
        let (_dir, spool, binding) = ready().await?;
        let initial = FakePublication::new(binding, Fault::Ambiguous);
        assert!(
            publication::publish_and_verify(&spool, &initial, binding)
                .await
                .is_err()
        );
        let id = binding.transfer.get();
        db::query!("UPDATE upload_transfers SET lease_expires_at=clock_timestamp()-interval '1 second' WHERE id={id}")
            .update()
            .await?;
        let recovery = FakePublication::new(binding, Fault::None);
        *recovery.intent.lock().unwrap() = initial.intent.lock().unwrap().clone();
        let recovered = publication::verify_existing(&recovery, binding, 101).await?;
        assert_eq!(recovered.message_id, 101);
        assert_eq!(initial.sends.load(Ordering::SeqCst), 1);
        assert_eq!(recovery.sends.load(Ordering::SeqCst), 0);
        let state = durable::read_finalization(binding.user_id, binding.transfer).await?;
        assert_eq!(state.state, "completed");
        assert_eq!(state.file_identifier.as_deref(), Some(recovered.key().as_str()));
        Ok(())
    }

    #[laravel::test]
    async fn changed_source_prevents_any_publication_rpc(_app: Application) -> laravel::Result<()> {
        let (dir, spool, binding) = ready().await?;
        let id = binding.transfer.get();
        let key = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id}")
            .scalar::<String>()
            .await?
            .unwrap();
        std::fs::write(dir.path().join(format!("{key}.data")), vec![8; PART + 4])?;
        let transport = FakePublication::new(binding, Fault::None);
        assert!(
            publication::publish_and_verify(&spool, &transport, binding)
                .await
                .is_err()
        );
        assert_eq!(transport.sends.load(Ordering::SeqCst), 0);
        let state = durable::read_finalization(binding.user_id, binding.transfer).await?;
        assert_eq!(state.state, "ready_to_publish");
        assert!(state.publication_key.is_none());
        Ok(())
    }
}
