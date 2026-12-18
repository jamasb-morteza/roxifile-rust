use app::{domains::telegram::actions::pairings, models::User};
use laravel::{db, testing::prelude::*};
use serde_json::json;

async fn service_account(app: &Application, service_user: &User, telegram_id: i64) -> laravel::Result<(i64, i64)> {
    let owner_id = i64::try_from(service_user.id)?;
    db::query!("INSERT INTO account_administrators (user_id) VALUES ({owner_id}) ON CONFLICT DO NOTHING")
        .insert()
        .await?;
    let response = app
        .post("/account/telegram-connections")
        .acting_as(service_user)
        .json(json!({ "kind": "personal", "label": "RoxiFile service" }))
        .await;
    response.assert_created();
    let session_id: i64 = response.json()["id"].as_str().unwrap().parse().unwrap();
    db::query!(
        "UPDATE telegram_sessions SET state='authorized', telegram_account_id={telegram_id},
         verified_home_dc=2, encrypted_snapshot='fixture', shared_enabled=FALSE
         WHERE id={session_id}"
    )
    .update()
    .await?;
    let service_owner = i64::try_from(service_user.id)?;
    let account = db::query!(
        "INSERT INTO managed_telegram_accounts
         (session_id, owner_user_id, telegram_account_id, state, username, username_verified_at,
          quota_mib, max_file_mib, max_users)
         VALUES ({session_id}, {service_owner}, {telegram_id}, 'pairing', 'roxifile_storage',
                 clock_timestamp(), 1024, 100, 10) RETURNING id"
    )
    .insert_returning()
    .await?
    .unwrap();
    use app::domains::networking::{proxy::ProxyRoute, proxy_registry};
    let proxy = proxy_registry::create(
        owner_id,
        "Managed test proxy",
        &ProxyRoute::parse("socks5://127.0.0.1:2080")?,
    )
    .await?;
    proxy_registry::assign(owner_id, session_id, Some(proxy)).await?;
    Ok((account.try_get("id")?, session_id))
}

#[laravel::test]
async fn pairing_observation_confirmation_and_revocation_are_scoped_and_single_use(
    app: Application,
) -> laravel::Result<()> {
    let service_admin = User::factory().create().await?;
    let beneficiary = User::factory().create().await?;
    let stranger = User::factory().create().await?;
    let (account_id, session) = service_account(&app, &service_admin, 991_001).await?;

    let started = pairings::start(&beneficiary).await?;
    assert_eq!(started.username, "roxifile_storage");
    assert_eq!(started.code.len(), 32);
    let pairing_id = started.id.parse::<i64>().unwrap();
    let stored_digest = db::query!("SELECT code_digest FROM managed_telegram_pairings WHERE id={pairing_id}")
        .scalar::<String>()
        .await?
        .unwrap();
    assert_ne!(stored_digest, started.code);

    assert!(!pairings::observe(900_001, 991_001, 700_101, &started.code).await?);
    assert!(pairings::observe(session, 991_001, 700_101, &started.code).await?);
    assert!(!pairings::observe(session, 991_001, 700_101, &started.code).await?);
    let observed = pairings::status(&beneficiary).await?;
    assert_eq!(observed.state.as_deref(), Some("observed"));
    assert_eq!(observed.peer_id.as_deref(), Some("700101"));

    assert!(pairings::confirm(&stranger, pairing_id, 700_101).await.is_err());
    let paired = pairings::confirm(&beneficiary, pairing_id, 700_101).await?;
    assert_eq!(paired.state.as_deref(), Some("paired"));
    assert!(paired.drive_id.is_some());
    assert!(pairings::confirm(&beneficiary, pairing_id, 700_101).await.is_err());
    let drive_id = paired.drive_id.unwrap().parse::<i64>().unwrap();
    let beneficiary_id = i64::try_from(beneficiary.id)?;
    let count = db::query!(
        "SELECT COUNT(*) FROM managed_telegram_drives WHERE id={drive_id} AND user_id={beneficiary_id}
           AND managed_account_id={account_id} AND peer_id=700101 AND state='active'"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or_default();
    assert_eq!(count, 1);

    pairings::cancel(&beneficiary, pairing_id).await?;
    let status = pairings::status(&beneficiary).await?;
    assert_eq!(status.state.as_deref(), Some("revoked"));
    let generation = db::query!("SELECT generation FROM managed_telegram_drives WHERE id={drive_id}")
        .scalar::<i64>()
        .await?
        .unwrap_or_default();
    assert_eq!(generation, 2);
    Ok(())
}

#[laravel::test]
async fn pairing_expiry_and_full_capacity_fail_closed(app: Application) -> laravel::Result<()> {
    let service_admin = User::factory().create().await?;
    let beneficiary = User::factory().create().await?;
    let (_, session) = service_account(&app, &service_admin, 991_002).await?;
    let started = pairings::start(&beneficiary).await?;
    let pairing_id = started.id.parse::<i64>().unwrap();
    db::query!(
        "UPDATE managed_telegram_pairings SET expires_at=clock_timestamp()-interval '1 second' WHERE id={pairing_id}"
    )
    .update()
    .await?;
    assert!(!pairings::observe(session, 991_002, 700_102, &started.code).await?);
    assert_eq!(pairings::status(&beneficiary).await?.state.as_deref(), Some("expired"));

    pairings::expire_pending().await?;
    pairings::expire_pending().await?;
    let expired = db::query!("SELECT state FROM managed_telegram_pairings WHERE id={pairing_id}")
        .scalar::<String>()
        .await?;
    assert_eq!(expired.as_deref(), Some("expired"));
    let active_user = User::factory().create().await?;
    let active = pairings::start(&active_user).await?;
    assert!(pairings::observe(session, 991_002, 700_103, &active.code).await?);
    pairings::confirm(&active_user, active.id.parse().unwrap(), 700_103).await?;
    let account_id = db::query!("SELECT id FROM managed_telegram_accounts WHERE telegram_account_id=991002")
        .scalar::<i64>()
        .await?
        .unwrap();
    db::query!("UPDATE managed_telegram_accounts SET max_users=1 WHERE id={account_id}")
        .update()
        .await?;
    let another_user = User::factory().create().await?;
    assert!(pairings::start(&another_user).await.is_err());
    Ok(())
}

#[path = "support/tus_app.rs"]
mod tus_app;
use tus_app::isolated_tus_app;

#[laravel::test(app = isolated_tus_app)]
async fn quick_drive_reservations_are_scoped_and_charged_once(app: Application) -> laravel::Result<()> {
    use app::domains::{telegram::actions::managed_uploads, transfers::durable};
    let admin = User::factory().create().await?;
    let actor = User::factory().create().await?;
    let other = User::factory().create().await?;
    let owner = i64::try_from(actor.id)?;
    let (_, session) = service_account(&app, &admin, 991003).await?;
    let response = app.post("/account/telegram-pairings").acting_as(&actor).await;
    response.assert_created();
    let body = response.json();
    let code = body["code"].as_str().unwrap();
    let id = body["id"].as_str().unwrap();
    assert!(!pairings::observe(session, 998899, 700104, code).await?);
    assert!(pairings::observe(session, 991003, 700104, code).await?);
    app.get("/account/telegram-pairings")
        .acting_as(&other)
        .await
        .assert_json_path("state", json!(null));
    let url = format!("/account/telegram-pairings/{id}/confirm");
    app.post(&url)
        .acting_as(&actor)
        .json(json!({"peer_id":"700105"}))
        .await
        .assert_status(409);
    let paired = app.post(&url).acting_as(&actor).json(json!({"peer_id":"700104"})).await;
    paired.assert_ok();
    let drive = paired.json()["drive_id"].as_str().unwrap().parse::<i64>()?;
    let response = app
        .post("/tus")
        .acting_as(&actor)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", "1024")
        .header("roxifile-managed-drive", drive.to_string())
        .await;
    response.assert_created();
    let public_id = response.header("location").unwrap().rsplit('/').next().unwrap();
    let transfer = durable::tus_info(owner, public_id).await?.id;
    assert!(managed_uploads::resolve(&other, transfer).await.is_err());
    let duplicate = app
        .post("/tus")
        .acting_as(&actor)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", "1024")
        .header("roxifile-managed-drive", format!("{drive}, {drive}"))
        .await;
    duplicate.assert_status(400);
    let conflict = app
        .post("/tus")
        .acting_as(&actor)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", "1024")
        .header("roxifile-managed-drive", drive.to_string())
        .header("roxifile-telegram-session", session.to_string())
        .await;
    conflict.assert_status(400);
    let foreign = app
        .post("/tus")
        .acting_as(&other)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", "1024")
        .header("roxifile-managed-drive", drive.to_string())
        .await;
    foreign.assert_status(404);
    let route = managed_uploads::resolve(&actor, transfer).await?;
    assert_eq!(route.service_owner, i64::try_from(admin.id)?);
    assert_eq!((route.session, route.account, route.peer), (session, 991003, 700104));
    assert!(managed_uploads::resolve(&other, transfer).await.is_err());
    db::query!("UPDATE managed_telegram_accounts SET state='paused' WHERE session_id={session}")
        .update()
        .await?;
    assert!(managed_uploads::resolve(&actor, transfer).await.is_err());
    db::query!("UPDATE managed_telegram_accounts SET state='pairing' WHERE session_id={session}")
        .update()
        .await?;
    managed_uploads::resolve(&actor, transfer).await?;
    db::query!("UPDATE managed_telegram_drives SET generation=generation+1 WHERE id={drive}")
        .update()
        .await?;
    assert!(managed_uploads::resolve(&actor, transfer).await.is_err());
    use app::domains::transfers::durable::pipeline::{self, PartTransport, PartUpload, SendError};
    struct UnrelatedTransport;
    impl PartTransport for UnrelatedTransport {
        fn scope(&self) -> &str {
            "other-provider"
        }
        async fn send(&self, _part: PartUpload, _data: Vec<u8>) -> Result<(), SendError> {
            panic!("managed data must not reach a fallback transport")
        }
    }
    let spool = app.config().section::<app::config::SpoolStorage>().open()?;
    let rejected = pipeline::tick(
        &spool,
        &UnrelatedTransport,
        owner,
        transfer,
        "fallback",
        std::num::NonZeroU32::MIN,
    )
    .await;
    assert!(matches!(
        rejected
            .as_ref()
            .err()
            .and_then(|e| e.downcast_ref::<app::domains::telegram::provider::ProviderError>()),
        Some(app::domains::telegram::provider::ProviderError::ScopeMismatch)
    ));
    let charge = db::query!("SELECT SUM(total_bytes)::bigint FROM storage_quota_charges WHERE user_id={owner}")
        .scalar::<i64>()
        .await?;
    assert_eq!(charge, Some(1024));
    app.delete(format!("/account/telegram-pairings/{id}"))
        .acting_as(&actor)
        .await
        .assert_status(204);
    assert!(managed_uploads::resolve(&actor, transfer).await.is_err());
    assert!(managed_uploads::reserve(&actor, transfer, drive).await.is_err());
    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn managed_quick_drive_upload_is_forwarded_published_and_owned_by_beneficiary(
    app: Application,
) -> laravel::Result<()> {
    use app::domains::{
        telegram::{
            actions::publication::{self, MessageLocator, PublicationTransport, PublishRequest, RemoteDocument},
            actions::{managed_uploads, pairings},
            provider::{self, UploadDestination},
        },
        transfers::{
            FileSize,
            durable::{
                self,
                pipeline::{self, PartTransport, PartUpload, SendError, TickOutcome},
            },
        },
    };
    use std::{
        num::NonZeroU32,
        sync::{
            Mutex,
            atomic::{AtomicUsize, Ordering},
        },
    };

    struct Parts(String);
    impl PartTransport for Parts {
        fn scope(&self) -> &str {
            &self.0
        }
        async fn send(&self, part: PartUpload, bytes: Vec<u8>) -> Result<(), SendError> {
            assert_eq!(part.index.get(), 0);
            assert_eq!(bytes, vec![7; 1024]);
            Ok(())
        }
    }
    struct Published {
        scope: String,
        sends: AtomicUsize,
        intent: Mutex<Option<(String, String)>>,
    }
    impl PublicationTransport for Published {
        type Location = ();
        fn scope(&self) -> &str {
            &self.scope
        }
        async fn preflight(&self) -> laravel::Result<()> {
            Ok(())
        }
        async fn publish(&self, req: &PublishRequest) -> laravel::Result<i32> {
            self.sends.fetch_add(1, Ordering::SeqCst);
            assert_eq!(req.size.get(), 1024);
            assert_eq!(req.md5, format!("{:x}", md5::compute(vec![7; 1024])));
            *self.intent.lock().unwrap() = Some((req.filename.clone(), req.caption.clone()));
            Ok(901)
        }
        async fn inspect(&self, id: i32) -> laravel::Result<RemoteDocument<()>> {
            let (filename, caption) = self.intent.lock().unwrap().clone().unwrap();
            Ok(RemoteDocument {
                locator: MessageLocator {
                    destination: UploadDestination::DirectUser(700201),
                    account_id: 991004,
                    message_id: id,
                    document_id: 902,
                    dc_id: 2,
                },
                size: FileSize::new(1024)?,
                filename,
                caption,
                location: (),
            })
        }
        async fn read_chunk(&self, _: &(), offset: i64) -> laravel::Result<Vec<u8>> {
            Ok(if offset == 0 { vec![7; 1024] } else { vec![] })
        }
    }

    let admin = User::factory().create().await?;
    let actor = User::factory().create().await?;
    let other = User::factory().create().await?;
    let (_, session) = service_account(&app, &admin, 991004).await?;
    let start = pairings::start(&actor).await?;
    assert!(pairings::observe(session, 991004, 700201, &start.code).await?);
    let paired = pairings::confirm(&actor, start.id.parse()?, 700201).await?;
    let drive = paired.drive_id.unwrap().parse::<i64>()?;
    app.get("/transfers/status")
        .acting_as(&actor)
        .await
        .assert_json_path("managed_drive.id", json!(drive.to_string()));
    app.get("/transfers/status")
        .acting_as(&other)
        .await
        .assert_json_path("managed_drive", json!(null));
    let created = app
        .post("/tus")
        .acting_as(&actor)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", "1024")
        .header("roxifile-managed-drive", drive.to_string())
        .await;
    created.assert_created();
    let public_id = created.header("location").unwrap().rsplit('/').next().unwrap();
    let owner = i64::try_from(actor.id)?;
    let transfer = durable::tus_info(owner, public_id).await?.id;
    let patched = app
        .patch(format!("/tus/{public_id}"))
        .acting_as(&actor)
        .header("tus-resumable", "1.0.0")
        .header("upload-offset", "0")
        .header("content-type", "application/offset+octet-stream")
        .body(vec![7; 1024])
        .await;
    patched.assert_status(204);
    let admin_owner = i64::try_from(admin.id)?;
    let routes = app::domains::telegram::orchestration::candidates(0).await?;
    assert!(
        routes
            .iter()
            .any(|r| r.user_id == admin_owner && r.session_id == session)
    );
    let binding = provider::next_ready(admin_owner, session, 2)
        .await?
        .expect("managed transfer is scheduled on service account");
    assert_eq!(binding.user_id, owner);
    assert_eq!(binding.destination, UploadDestination::DirectUser(700201));
    let spool = app.config().section::<app::config::SpoolStorage>().open()?;
    assert!(
        pipeline::tick(
            &spool,
            &Parts("wrong-service".into()),
            owner,
            transfer,
            "managed-e2e",
            NonZeroU32::new(4).unwrap()
        )
        .await
        .is_err()
    );
    let report = pipeline::tick(
        &spool,
        &Parts(binding.scope()),
        owner,
        transfer,
        "managed-e2e",
        NonZeroU32::new(4).unwrap(),
    )
    .await?;
    assert_eq!(report.outcome, TickOutcome::ReadyToPublish);
    assert!(provider::next_ready(admin_owner, session, 2).await?.is_none());
    assert_eq!(
        provider::next_publication(admin_owner, session, 2).await?,
        Some(binding)
    );
    let publication = Published {
        scope: binding.scope(),
        sends: AtomicUsize::new(0),
        intent: Mutex::new(None),
    };
    let locator = publication::publish_and_verify(&spool, &publication, binding).await?;
    assert_eq!(locator.destination, UploadDestination::DirectUser(700201));
    assert_eq!(publication.sends.load(Ordering::SeqCst), 1);
    let transfer_id = transfer.get();
    let object = db::query!("SELECT user_id FROM storage_objects WHERE id={transfer_id} AND user_id={owner}")
        .select_one()
        .await?
        .expect("verified object belongs to beneficiary");
    assert_eq!(object.try_get::<i64>("user_id")?, owner);
    let receipt =
        db::query!("SELECT telegram_message_id FROM upload_transfers WHERE id={transfer_id} AND user_id={owner}")
            .scalar::<Option<i32>>()
            .await?;
    assert_eq!(receipt, Some(Some(901)));
    assert!(managed_uploads::resolve(&other, transfer).await.is_err());
    assert!(
        provider::next_publication(i64::try_from(other.id)?, session, 2)
            .await?
            .is_none()
    );
    let file_id = db::query!("SELECT id FROM files WHERE user_id={owner} AND object_id={transfer_id}")
        .scalar::<i64>()
        .await?
        .unwrap();
    let path = format!("/files/{file_id}/download?version=1");
    let range = app.get(&path).acting_as(&actor).header("range", "bytes=32-95").await;
    range
        .assert_status(206)
        .assert_header("content-range", "bytes 32-95/1024");
    assert_eq!(range.text().as_bytes(), &[7; 64]);
    app.get(&path).acting_as(&other).await.assert_status(404);
    spool.request_verified_retirement(owner, transfer).await?;
    assert_eq!(spool.retire_spools().await?.cleaned, 1);
    spool.request_cache(owner, transfer_id).await?;
    assert_eq!(provider::next_download(admin_owner, session, 2).await?, Some(binding));
    assert!(provider::next_download(owner, session, 2).await?.is_none());
    assert_eq!(
        spool.fill_cache_parallel(&publication, binding, 2).await?,
        durable::spool::CacheTick::Ready
    );
    let cached = app.get(&path).acting_as(&actor).header("range", "bytes=-32").await;
    cached
        .assert_status(206)
        .assert_header("content-range", "bytes 992-1023/1024");
    assert_eq!(cached.text().as_bytes(), &[7; 32]);
    pairings::cancel(&actor, start.id.parse()?).await?;
    assert!(spool.verified_source(owner, transfer_id).await.is_err());
    app.get("/transfers/status")
        .acting_as(&actor)
        .await
        .assert_json_path("managed_drive", json!(null));
    assert!(managed_uploads::resolve(&actor, transfer).await.is_err());
    Ok(())
}
