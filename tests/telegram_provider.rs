#[path = "support/tus_app.rs"]
mod tus_app;
use tus_app::isolated_tus_app;

use app::{
    config::SpoolStorage,
    domains::{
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
    models::User,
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
    let transport = FakeTransport(provider::read(owner, second).await?.unwrap().scope());
    assert!(
        pipeline::tick(
            &spool,
            &transport,
            owner,
            second,
            "early-other-transfer",
            NonZeroU32::new(1).unwrap()
        )
        .await
        .is_err()
    );
    let key = first.get();
    db::query!("UPDATE upload_transfers SET retry_at=clock_timestamp()-interval '1 second' WHERE id={key}")
        .update()
        .await?;
    assert!(provider::next_ready(owner, session, 2).await?.is_none());
    db::query!("UPDATE telegram_sessions SET flood_until=clock_timestamp()-interval '1 second' WHERE id={session}")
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
    use app::domains::{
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
        InspectUnavailable,
        AuthorizationChanged,
        PreflightAuthorizationChanged,
        PreflightCancelled,
        PreflightFlood,
        PreflightAuthentication,
        ReferenceExpiresOnce,
        ReferenceAlwaysExpires,
        ReferenceReplaced,
        ChangedAfterRead,
        WrongMessage,
        WrongDc,
        WrongFilename,
        WrongCaption,
        WrongSize,
        MissingDocument,
        ReadFloodWait,
    }

    struct FakePublication {
        binding: provider::UploadBinding,
        scope: String,
        fault: Fault,
        sends: AtomicUsize,
        preflights: AtomicUsize,
        inspections: AtomicUsize,
        reads: Mutex<Vec<(usize, i64)>>,
        intent: Mutex<Option<(i64, String, String)>>,
    }
    impl FakePublication {
        fn new(binding: provider::UploadBinding, fault: Fault) -> Self {
            Self {
                binding,
                scope: binding.scope(),
                fault,
                sends: AtomicUsize::new(0),
                preflights: AtomicUsize::new(0),
                inspections: AtomicUsize::new(0),
                reads: Mutex::new(Vec::new()),
                intent: Mutex::new(None),
            }
        }
    }

    impl PublicationTransport for FakePublication {
        type Location = usize;
        fn scope(&self) -> &str {
            &self.scope
        }
        async fn preflight(&self) -> laravel::Result<()> {
            self.preflights.fetch_add(1, Ordering::SeqCst);
            let b = self.binding;
            let state = durable::read_finalization(b.user_id, b.transfer).await?;
            assert_eq!(state.state, "ready_to_publish");
            assert!(state.publication_key.is_none());
            match self.fault {
                Fault::PreflightAuthorizationChanged => {
                    let session = b.session_id;
                    db::query!("UPDATE telegram_sessions SET verified_home_dc=3 WHERE id={session}")
                        .update()
                        .await?;
                }
                Fault::PreflightCancelled => {
                    durable::request_cancellation(b.user_id, b.transfer).await?;
                }
                Fault::PreflightFlood => return Err(publication::RemoteReadError::RateLimited(180).into()),
                Fault::PreflightAuthentication => {
                    return Err(app::domains::telegram::rpc::AuthenticationRequired.into());
                }
                _ => {}
            }
            Ok(())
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
        async fn inspect(&self, id: i32) -> laravel::Result<RemoteDocument<usize>> {
            let inspection = self.inspections.fetch_add(1, Ordering::SeqCst) + 1;
            if matches!(self.fault, Fault::InspectUnavailable) {
                return Err(laravel::abort_with(503, "synthetic inspection failure"));
            }
            let (_, filename, caption) = self.intent.lock().unwrap().clone().unwrap();
            Ok(RemoteDocument {
                locator: MessageLocator {
                    destination: self.binding.destination,
                    account_id: if matches!(self.fault, Fault::WrongPeer) {
                        999999
                    } else {
                        self.binding.account_id
                    },
                    message_id: if matches!(self.fault, Fault::WrongMessage) {
                        id + 1
                    } else {
                        id
                    },
                    document_id: if matches!(self.fault, Fault::MissingDocument) {
                        0
                    } else if inspection > 1 && matches!(self.fault, Fault::ReferenceReplaced | Fault::ChangedAfterRead)
                    {
                        203
                    } else {
                        202
                    },
                    dc_id: if matches!(self.fault, Fault::WrongDc) {
                        3
                    } else {
                        self.binding.dc_id
                    },
                },
                size: FileSize::new((PART + 4 + usize::from(matches!(self.fault, Fault::WrongSize))) as u64)?,
                filename: if matches!(self.fault, Fault::WrongFilename) {
                    "wrong.bin".into()
                } else {
                    filename
                },
                caption: if matches!(self.fault, Fault::WrongCaption) {
                    "wrong".into()
                } else {
                    caption
                },
                location: inspection,
            })
        }
        async fn read_chunk(&self, location: &usize, offset: i64) -> laravel::Result<Vec<u8>> {
            self.reads.lock().unwrap().push((*location, offset));
            if offset != 0
                && (matches!(self.fault, Fault::ReferenceAlwaysExpires)
                    || (*location == 1 && matches!(self.fault, Fault::ReferenceExpiresOnce | Fault::ReferenceReplaced)))
            {
                return Err(publication::FileReferenceExpired.into());
            }
            if matches!(self.fault, Fault::ReadFloodWait) {
                return Err(publication::RemoteReadError::RateLimited(120).into());
            }
            if offset != 0 && matches!(self.fault, Fault::AuthorizationChanged) {
                let session = self.binding.session_id;
                db::query!("UPDATE telegram_sessions SET verified_home_dc=3 WHERE id={session}")
                    .update()
                    .await?;
            }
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
        assert_eq!(final_state.telegram_message_id, Some(101));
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
        assert!(state.telegram_message_id.is_none());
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
        assert_eq!(state.state, "paused");
        assert!(state.publication_key.is_none());
        assert_eq!(
            provider::next_publication(binding.user_id, binding.session_id, binding.dc_id).await?,
            None
        );
        Ok(())
    }

    async fn assert_no_catalog(binding: provider::UploadBinding) -> laravel::Result<()> {
        let id = binding.transfer.get();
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
        Ok(())
    }

    #[laravel::test]
    async fn receipt_survives_inspection_failure_and_rejects_other_message(_app: Application) -> laravel::Result<()> {
        let (_dir, spool, b) = ready().await?;
        let failed = FakePublication::new(b, Fault::InspectUnavailable);
        assert!(publication::publish_and_verify(&spool, &failed, b).await.is_err());
        let snapshot = durable::read_finalization(b.user_id, b.transfer).await?;
        assert_eq!(snapshot.state, "needs_review");
        assert_eq!(snapshot.telegram_message_id, Some(101));
        assert!(snapshot.file_identifier.is_none());
        assert_no_catalog(b).await?;
        let id = b.transfer.get();
        db::query!("UPDATE upload_transfers SET lease_expires_at=clock_timestamp()-interval '1 second' WHERE id={id}")
            .update()
            .await?;
        let recovery = FakePublication::new(b, Fault::None);
        *recovery.intent.lock().unwrap() = failed.intent.lock().unwrap().clone();
        assert!(publication::verify_existing(&recovery, b, 102).await.is_err());
        let lease = durable::acquire_finalization(b.user_id, b.transfer, "receipt-test", 60).await?;
        assert!(
            durable::reconcile_absent(
                &lease,
                snapshot.publication_key.as_deref().unwrap(),
                &b.destination_key()
            )
            .await
            .is_err()
        );
        db::query!("UPDATE upload_transfers SET lease_expires_at=clock_timestamp()-interval '1 second' WHERE id={id}")
            .update()
            .await?;
        publication::verify_existing(&recovery, b, 101).await?;
        assert_eq!(failed.sends.load(Ordering::SeqCst), 1);
        assert_eq!(recovery.sends.load(Ordering::SeqCst), 0);
        assert_eq!(
            db::query!("SELECT count(*) FROM files WHERE object_id={id}")
                .scalar::<i64>()
                .await?,
            Some(1)
        );
        assert!(publication::verify_existing(&recovery, b, 101).await.is_err());
        assert_eq!(
            db::query!("SELECT count(*) FROM files WHERE object_id={id}")
                .scalar::<i64>()
                .await?,
            Some(1)
        );
        Ok(())
    }

    #[laravel::test]
    async fn finalization_catalog_failure_rolls_back_completion_and_reconciles(
        _app: Application,
    ) -> laravel::Result<()> {
        let (_dir, spool, b) = ready().await?;
        // Simulate a database-side catalog write failure, after Telegram
        // accepted the publication and the remote bytes were verified.
        db::query!("ALTER TABLE storage_objects ADD CONSTRAINT test_reject_catalog CHECK (false) NOT VALID")
            .statement()
            .await?;
        let remote = FakePublication::new(b, Fault::None);
        assert!(publication::publish_and_verify(&spool, &remote, b).await.is_err());
        let state = durable::read_finalization(b.user_id, b.transfer).await?;
        assert_eq!(state.state, "needs_review");
        assert_eq!(state.telegram_message_id, Some(101));
        assert!(state.file_identifier.is_some());
        assert_no_catalog(b).await?;
        assert!(durable::request_spool_cleanup(b.user_id, b.transfer).await.is_err());
        db::query!("ALTER TABLE storage_objects DROP CONSTRAINT test_reject_catalog")
            .statement()
            .await?;
        let id = b.transfer.get();
        db::query!("UPDATE upload_transfers SET lease_expires_at=clock_timestamp()-interval '1 second' WHERE id={id}")
            .update()
            .await?;
        publication::verify_existing(&remote, b, 101).await?;
        assert_eq!(remote.sends.load(Ordering::SeqCst), 1);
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
        Ok(())
    }

    #[laravel::test]
    async fn destination_preflight_rechecks_authorization_and_cancellation_before_intent(
        _app: Application,
    ) -> laravel::Result<()> {
        let (_dir, spool, b) = ready().await?;
        let remote = FakePublication::new(b, Fault::PreflightAuthorizationChanged);
        assert!(publication::publish_and_verify(&spool, &remote, b).await.is_err());
        assert_eq!(remote.preflights.load(Ordering::SeqCst), 1);
        assert_eq!(remote.sends.load(Ordering::SeqCst), 0);
        let id = b.transfer.get();
        let session = b.session_id;
        assert!(
            durable::read_finalization(b.user_id, b.transfer)
                .await?
                .publication_key
                .is_none()
        );
        assert_eq!(
            db::query!("SELECT lease_owner IS NULL FROM upload_transfers WHERE id={id}")
                .scalar::<bool>()
                .await?,
            Some(true)
        );
        db::query!("UPDATE telegram_sessions SET verified_home_dc=2 WHERE id={session}")
            .update()
            .await?;
        let remote = FakePublication::new(b, Fault::PreflightCancelled);
        assert!(publication::publish_and_verify(&spool, &remote, b).await.is_err());
        assert_eq!(remote.preflights.load(Ordering::SeqCst), 1);
        assert_eq!(remote.sends.load(Ordering::SeqCst), 0);
        assert!(
            durable::read_finalization(b.user_id, b.transfer)
                .await?
                .publication_key
                .is_none()
        );
        assert_no_catalog(b).await?;
        Ok(())
    }

    #[laravel::test]
    async fn destination_preflight_records_restrictions_without_publication_intent(
        _app: Application,
    ) -> laravel::Result<()> {
        let (_dir, spool, b) = ready().await?;
        let session = b.session_id;
        let id = b.transfer.get();
        for fault in [Fault::PreflightFlood, Fault::PreflightAuthentication] {
            let remote = FakePublication::new(b, fault);
            assert!(publication::publish_and_verify(&spool, &remote, b).await.is_err());
            assert_eq!(remote.preflights.load(Ordering::SeqCst), 1);
            assert_eq!(remote.sends.load(Ordering::SeqCst), 0);
            let state = durable::read_finalization(b.user_id, b.transfer).await?;
            assert_eq!(state.state, "ready_to_publish");
            assert!(state.publication_key.is_none());
            assert_eq!(state.spool_state, "retained");
            assert_eq!(
                db::query!("SELECT lease_owner IS NULL FROM upload_transfers WHERE id={id}")
                    .scalar::<bool>()
                    .await?,
                Some(true)
            );
            assert!(provider::next_publication(b.user_id, session, b.dc_id).await?.is_none());
            assert_no_catalog(b).await?;
            assert_eq!(db::query!("SELECT (flood_until>clock_timestamp() OR authentication_required_at IS NOT NULL) FROM telegram_sessions WHERE id={session}").scalar::<bool>().await?,Some(true));
            let clean = FakePublication::new(b, Fault::None);
            assert!(publication::publish_and_verify(&spool, &clean, b).await.is_err());
            assert_eq!(clean.preflights.load(Ordering::SeqCst), 0);
            // Isolated fixture only: model operator-authorized recovery and
            // expiry of the provider's recorded waiting period.
            db::query!("UPDATE telegram_sessions SET flood_until=clock_timestamp()-interval '1 second',authentication_required_at=NULL WHERE id={session}").update().await?;
        }
        let clean = FakePublication::new(b, Fault::None);
        publication::publish_and_verify(&spool, &clean, b).await?;
        assert_eq!(clean.preflights.load(Ordering::SeqCst), 1);
        assert_eq!(clean.sends.load(Ordering::SeqCst), 1);
        assert_eq!(
            db::query!("SELECT count(*) FROM files WHERE object_id={id}")
                .scalar::<i64>()
                .await?,
            Some(1)
        );
        Ok(())
    }

    #[laravel::test]
    async fn finalization_rechecks_authorization_before_catalog_commit(_app: Application) -> laravel::Result<()> {
        let (_dir, spool, b) = ready().await?;
        let remote = FakePublication::new(b, Fault::AuthorizationChanged);
        assert!(publication::publish_and_verify(&spool, &remote, b).await.is_err());
        assert_eq!(
            durable::read_finalization(b.user_id, b.transfer).await?.state,
            "needs_review"
        );
        assert_no_catalog(b).await?;
        assert_eq!(remote.sends.load(Ordering::SeqCst), 1);
        Ok(())
    }

    #[laravel::test]
    async fn finalization_cancellation_before_intent_never_publishes(_app: Application) -> laravel::Result<()> {
        let (_dir, spool, b) = ready().await?;
        let lease = durable::acquire_finalization(b.user_id, b.transfer, "cancel-race", 60).await?;
        let source = spool.publication_source(&lease).await?;
        durable::request_cancellation(b.user_id, b.transfer).await?;
        assert!(
            durable::begin_publication(&lease, "telegram:publication:123", &b.destination_key(), source.sha256)
                .await
                .is_err()
        );
        let remote = FakePublication::new(b, Fault::None);
        assert!(publication::publish_and_verify(&spool, &remote, b).await.is_err());
        assert_eq!(remote.sends.load(Ordering::SeqCst), 0);
        assert_no_catalog(b).await?;
        Ok(())
    }

    #[laravel::test]
    async fn finalization_missing_active_ack_never_publishes(_app: Application) -> laravel::Result<()> {
        let (_dir, spool, b) = ready().await?;
        let lease = durable::acquire_finalization(b.user_id, b.transfer, "missing-ack", 60).await?;
        let source = spool.publication_source(&lease).await?;
        let id = b.transfer.get();
        db::query!("DELETE FROM upload_transfer_parts WHERE transfer_id={id} AND part_index=0")
            .delete()
            .await?;
        assert!(
            durable::begin_publication(&lease, "telegram:publication:123", &b.destination_key(), source.sha256)
                .await
                .is_err()
        );
        assert!(
            durable::read_finalization(b.user_id, b.transfer)
                .await?
                .publication_key
                .is_none()
        );
        assert_no_catalog(b).await?;
        Ok(())
    }
    #[laravel::test]
    async fn finalization_rechecks_source_digest_at_intent_after_source_scan(_app: Application) -> laravel::Result<()> {
        let (_dir, spool, b) = ready().await?;
        let lease = durable::acquire_finalization(b.user_id, b.transfer, "changed-ledger", 60).await?;
        let source = spool.publication_source(&lease).await?;
        let id = b.transfer.get();
        let original = db::query!("SELECT digest FROM upload_transfer_parts WHERE transfer_id={id} AND part_index=0")
            .scalar::<Vec<u8>>()
            .await?
            .unwrap();
        let wrong = vec![0_u8; 32];
        assert_ne!(original, wrong);
        db::query!("UPDATE upload_transfer_parts SET digest={wrong} WHERE transfer_id={id} AND part_index=0")
            .update()
            .await?;
        assert!(
            durable::begin_publication(&lease, "telegram:publication:123", &b.destination_key(), source.sha256)
                .await
                .is_err()
        );
        assert!(
            durable::read_finalization(b.user_id, b.transfer)
                .await?
                .publication_key
                .is_none()
        );
        assert_no_catalog(b).await?;
        db::query!("UPDATE upload_transfer_parts SET digest={original} WHERE transfer_id={id} AND part_index=0")
            .update()
            .await?;
        for key in [
            "telegram:publication:0",
            "telegram:publication:+123",
            "telegram:publication:00123",
            "other",
        ] {
            assert!(
                durable::begin_publication(&lease, key, &b.destination_key(), source.sha256)
                    .await
                    .is_err()
            );
        }
        durable::begin_publication(&lease, "telegram:publication:123", &b.destination_key(), source.sha256).await?;
        assert_eq!(
            durable::read_finalization(b.user_id, b.transfer).await?.state,
            "publishing"
        );
        assert_no_catalog(b).await?;
        Ok(())
    }

    #[laravel::test]
    async fn finalization_rejects_stale_session_and_wrong_destination_at_intent(
        _app: Application,
    ) -> laravel::Result<()> {
        let (_dir, spool, b) = ready().await?;
        let lease = durable::acquire_finalization(b.user_id, b.transfer, "authorization-race", 60).await?;
        let source = spool.publication_source(&lease).await?;
        assert!(
            durable::begin_publication(
                &lease,
                "telegram:publication:123",
                "telegram:saved_messages:999",
                source.sha256
            )
            .await
            .is_err()
        );
        let session = b.session_id;
        db::query!("UPDATE telegram_sessions SET verified_home_dc=3 WHERE id={session}")
            .update()
            .await?;
        assert!(
            durable::begin_publication(&lease, "telegram:publication:123", &b.destination_key(), source.sha256)
                .await
                .is_err()
        );
        assert!(
            durable::read_finalization(b.user_id, b.transfer)
                .await?
                .publication_key
                .is_none()
        );
        assert_no_catalog(b).await?;
        Ok(())
    }

    #[laravel::test]
    async fn receipt_is_unique_per_destination_across_transfers(_app: Application) -> laravel::Result<()> {
        let (_dir, spool, b) = ready().await?;
        let remote = FakePublication::new(b, Fault::None);
        publication::publish_and_verify(&spool, &remote, b).await?;
        let owner = b.user_id;
        let (public_id, _) = spool
            .reserve_tus(
                owner,
                FileSize::new((PART + 4) as u64)?,
                NonZeroU32::new(PART as u32).unwrap(),
                NonZeroU32::new(4000).unwrap(),
                NonZeroU32::new(2).unwrap(),
                TusReservationOptions {
                    metadata: String::new(),
                    ttl_seconds: 3600,
                },
            )
            .await?;
        let id = durable::tus_info(owner, &public_id).await?.id;
        let second = provider::bind(owner, id, b.session_id).await?;
        let ingress = durable::acquire_ingress(owner, id, 60).await?;
        spool
            .append_ingress(&ingress, ByteCount::ZERO, vec![7; PART + 4])
            .await?;
        durable::release_ingress(&ingress).await?;
        assert_eq!(
            pipeline::tick(
                &spool,
                &FakeTransport(second.scope()),
                owner,
                id,
                "second",
                NonZeroU32::new(2).unwrap()
            )
            .await?
            .outcome,
            TickOutcome::ReadyToPublish
        );
        let duplicate = FakePublication::new(second, Fault::None);
        // A buggy remote adapter claims the first transfer's message ID.
        assert!(
            publication::publish_and_verify(&spool, &duplicate, second)
                .await
                .is_err()
        );
        assert_eq!(duplicate.sends.load(Ordering::SeqCst), 1);
        assert!(
            durable::read_finalization(owner, id)
                .await?
                .telegram_message_id
                .is_none()
        );
        assert_no_catalog(second).await?;
        assert_eq!(
            durable::read_finalization(owner, b.transfer).await?.telegram_message_id,
            Some(101)
        );
        Ok(())
    }
    #[laravel::test]
    async fn destination_reference_refresh_resumes_only_failed_offset(_app: Application) -> laravel::Result<()> {
        let (_dir, spool, b) = ready().await?;
        let remote = FakePublication::new(b, Fault::ReferenceExpiresOnce);
        let locator = publication::publish_and_verify(&spool, &remote, b).await?;
        assert_eq!(locator.document_id, 202);
        assert_eq!(remote.sends.load(Ordering::SeqCst), 1);
        assert_eq!(remote.inspections.load(Ordering::SeqCst), 3);
        assert_eq!(
            *remote.reads.lock().unwrap(),
            vec![(1, 0), (1, PART as i64), (2, PART as i64)]
        );
        assert_eq!(
            durable::read_finalization(b.user_id, b.transfer).await?.state,
            "completed"
        );
        Ok(())
    }

    async fn verification_refused(fault: Fault, inspections: usize, reads: usize) -> laravel::Result<()> {
        let (_dir, spool, b) = ready().await?;
        let remote = FakePublication::new(b, fault);
        assert!(publication::publish_and_verify(&spool, &remote, b).await.is_err());
        let state = durable::read_finalization(b.user_id, b.transfer).await?;
        assert_eq!(state.state, "needs_review");
        assert_eq!(state.telegram_message_id, Some(101));
        assert_eq!(state.spool_state, "retained");
        assert_eq!(remote.sends.load(Ordering::SeqCst), 1);
        assert_eq!(remote.inspections.load(Ordering::SeqCst), inspections);
        assert_eq!(remote.reads.lock().unwrap().len(), reads);
        assert_no_catalog(b).await?;
        assert!(durable::request_spool_cleanup(b.user_id, b.transfer).await.is_err());
        Ok(())
    }

    #[laravel::test]
    async fn destination_reference_refresh_is_bounded(_app: Application) -> laravel::Result<()> {
        verification_refused(Fault::ReferenceAlwaysExpires, 3, 4).await
    }

    #[laravel::test]
    async fn destination_reference_refresh_rejects_replaced_document(_app: Application) -> laravel::Result<()> {
        verification_refused(Fault::ReferenceReplaced, 2, 2).await
    }

    #[laravel::test]
    async fn destination_final_inspection_rejects_changed_document(_app: Application) -> laravel::Result<()> {
        verification_refused(Fault::ChangedAfterRead, 2, 2).await
    }

    #[laravel::test]
    async fn destination_wrong_message_refused(_app: Application) -> laravel::Result<()> {
        verification_refused(Fault::WrongMessage, 1, 0).await
    }
    #[laravel::test]
    async fn destination_wrong_dc_refused(_app: Application) -> laravel::Result<()> {
        verification_refused(Fault::WrongDc, 1, 0).await
    }
    #[laravel::test]
    async fn destination_wrong_filename_refused(_app: Application) -> laravel::Result<()> {
        verification_refused(Fault::WrongFilename, 1, 0).await
    }
    #[laravel::test]
    async fn destination_wrong_caption_refused(_app: Application) -> laravel::Result<()> {
        verification_refused(Fault::WrongCaption, 1, 0).await
    }
    #[laravel::test]
    async fn destination_wrong_size_refused(_app: Application) -> laravel::Result<()> {
        verification_refused(Fault::WrongSize, 1, 0).await
    }
    #[laravel::test]
    async fn destination_missing_document_refused(_app: Application) -> laravel::Result<()> {
        verification_refused(Fault::MissingDocument, 1, 0).await
    }
    #[laravel::test]
    async fn destination_flood_wait_does_not_refresh_or_resend(_app: Application) -> laravel::Result<()> {
        verification_refused(Fault::ReadFloodWait, 1, 1).await
    }
}

#[laravel::test(app = isolated_tus_app)]
async fn supervisor_discovers_only_routed_ready_unowned_sessions(app: Application) -> laravel::Result<()> {
    use app::domains::{
        networking::{proxy::ProxyRoute, proxy_registry},
        telegram::orchestration,
    };
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id).unwrap();
    let session = fixture(&user, ConnectionKind::Personal, 98101).await?;
    let id = create_bound(&app, &user, session, PART + 4).await?;
    let spool = app.config().section::<SpoolStorage>().open()?;
    let ingress = durable::acquire_ingress(owner, id, 60).await?;
    let route = ProxyRoute::parse("socks5://127.0.0.1:2080")?;
    let proxy = proxy_registry::create(owner, "Supervisor fixture", &route).await?;
    assert!(orchestration::candidates(0).await?.is_empty());
    proxy_registry::assign(owner, session, Some(proxy)).await?;
    let candidate = orchestration::SessionCandidate {
        user_id: owner,
        session_id: session,
        dc_id: 2,
    };
    assert_eq!(orchestration::candidates(0).await?, vec![candidate]);
    assert!(orchestration::candidates(session).await?.is_empty());
    assert!(!orchestration::is_ready(candidate, false).await?);
    spool.append_ingress(&ingress, ByteCount::ZERO, vec![7; PART]).await?;
    assert!(orchestration::is_ready(candidate, false).await?);
    let lease = registry::acquire(owner, session).await?;
    assert!(orchestration::candidates(0).await?.is_empty());
    registry::release(&lease).await?;
    assert_eq!(orchestration::candidates(0).await?, vec![candidate]);
    proxy_registry::configure(owner, proxy, false, false).await?;
    assert!(orchestration::candidates(0).await?.is_empty());
    proxy_registry::configure(owner, proxy, true, false).await?;
    assert_eq!(orchestration::candidates(0).await?, vec![candidate]);
    let binding = provider::read(owner, id).await?.unwrap();
    let report = pipeline::tick(
        &spool,
        &FakeTransport(binding.scope()),
        owner,
        id,
        "supervisor-test",
        NonZeroU32::new(1).unwrap(),
    )
    .await?;
    assert_eq!(report.outcome, TickOutcome::Progress);
    assert!(!orchestration::is_ready(candidate, false).await?);
    spool
        .append_ingress(&ingress, ByteCount::new(PART as u64)?, vec![7; 4])
        .await?;
    assert!(orchestration::is_ready(candidate, false).await?);
    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn flood_scheduler_skips_future_waits_across_keyset_page_and_rechecks_candidates(
    app: Application,
) -> laravel::Result<()> {
    use app::domains::{
        networking::{proxy::ProxyRoute, proxy_registry},
        telegram::{flood, orchestration},
    };
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id)?;
    // Allow 34 concurrent fixture uploads for this user to exceed a single keyset discovery page.
    db::query!("INSERT INTO user_limit_overrides (user_id, max_concurrent_uploads) VALUES ({owner}, 50)")
        .insert()
        .await?;
    let other = User::factory().create().await?;
    let foreign = i64::try_from(other.id)?;
    let proxy = proxy_registry::create(
        owner,
        "Flood scheduling fixture",
        &ProxyRoute::parse("socks5://127.0.0.1:2080")?,
    )
    .await?;
    let spool = app.config().section::<SpoolStorage>().open()?;
    let mut blocked = Vec::new();
    // More than one discovery page of future transfer deadlines. None
    // should take a page slot from an eligible session.
    for n in 0..34_i64 {
        let session = fixture(&user, ConnectionKind::Personal, 99000 + n).await?;
        proxy_registry::assign(owner, session, Some(proxy)).await?;
        let id = create_bound(&app, &user, session, PART + 4).await?;
        let ingress = durable::acquire_ingress(owner, id, 60).await?;
        spool.append_ingress(&ingress, ByteCount::ZERO, vec![7; PART]).await?;
        durable::release_ingress(&ingress).await?;
        let lease = durable::acquire(owner, id, "waiting", 60).await?;
        durable::schedule_retry(&lease, durable::RetryClass::TemporaryProvider, 60).await?;
        if n % 2 == 0 {
            flood::record(owner, session, 180).await?;
        }
        blocked.push((session, id));
    }
    let session = fixture(&other, ConnectionKind::Personal, 99100).await?;
    let proxy_other =
        proxy_registry::create(foreign, "Other account", &ProxyRoute::parse("socks5://127.0.0.1:2080")?).await?;
    proxy_registry::assign(foreign, session, Some(proxy_other)).await?;
    let id = create_bound(&app, &other, session, PART + 4).await?;
    let ingress = durable::acquire_ingress(foreign, id, 60).await?;
    spool.append_ingress(&ingress, ByteCount::ZERO, vec![7; PART]).await?;
    durable::release_ingress(&ingress).await?;
    let candidate = orchestration::SessionCandidate {
        user_id: foreign,
        session_id: session,
        dc_id: 2,
    };
    assert_eq!(orchestration::candidates(0).await?, vec![candidate]);
    assert!(orchestration::is_ready(candidate, true).await?);
    assert!(flood::record(owner, session, 180).await.is_err());
    // Discovery does not grant admission after a newer durable wait.
    flood::record(foreign, session, 180).await?;
    assert!(!orchestration::is_ready(candidate, true).await?);
    assert!(orchestration::candidates(0).await?.is_empty());
    let (due, transfer) = blocked[0];
    let key = transfer.get();
    db::query!("UPDATE upload_transfers SET retry_at=clock_timestamp()-interval '1 second' WHERE id={key}")
        .update()
        .await?;
    assert!(orchestration::candidates(0).await?.is_empty());
    db::query!("UPDATE telegram_sessions SET flood_until=clock_timestamp()-interval '1 second' WHERE id={due}")
        .update()
        .await?;
    let due_candidate = orchestration::SessionCandidate {
        user_id: owner,
        session_id: due,
        dc_id: 2,
    };
    assert_eq!(orchestration::candidates(0).await?, vec![due_candidate]);
    assert!(orchestration::is_ready(due_candidate, true).await?);
    let lease = registry::acquire(owner, due).await?;
    assert!(!orchestration::is_ready(due_candidate, true).await?);
    registry::release(&lease).await?;
    proxy_registry::configure(owner, proxy, false, false).await?;
    assert!(!orchestration::is_ready(due_candidate, true).await?);
    proxy_registry::configure(owner, proxy, true, false).await?;
    assert!(orchestration::is_ready(due_candidate, true).await?);
    let binding = provider::read(owner, transfer).await?.unwrap();
    let report = pipeline::tick(
        &spool,
        &FakeTransport(binding.scope()),
        owner,
        transfer,
        "due",
        NonZeroU32::new(1).unwrap(),
    )
    .await?;
    assert_eq!(report.progress.confirmed.get(), PART as u64);
    assert_eq!(
        db::query!("SELECT retry_count FROM upload_transfers WHERE id={key}")
            .scalar::<i32>()
            .await?,
        Some(1)
    );
    Ok(())
}
