#[path = "support/tus_app.rs"]
mod tus_app;
use tus_app::isolated_tus_app;

use app::{config::SpoolStorage, models::User, support::transfers::durable};
use laravel::{db, http::Method, testing::prelude::*};
use sha2::Digest;

fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut output = String::new();
    for chunk in bytes.chunks(3) {
        let a = chunk[0];
        let b = *chunk.get(1).unwrap_or(&0);
        let c = *chunk.get(2).unwrap_or(&0);
        output.push(TABLE[(a >> 2) as usize] as char);
        output.push(TABLE[(((a & 3) << 4) | (b >> 4)) as usize] as char);
        output.push(if chunk.len() > 1 {
            TABLE[(((b & 15) << 2) | (c >> 6)) as usize] as char
        } else {
            '='
        });
        output.push(if chunk.len() > 2 {
            TABLE[(c & 63) as usize] as char
        } else {
            '='
        });
    }
    output
}

#[laravel::test(app = isolated_tus_app)]
async fn tus_http_lifecycle_is_authenticated_resumable_and_owner_scoped(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let other = User::factory().create().await?;
    let owner_id = i64::try_from(user.id).unwrap();

    let capabilities = app.request(Method::OPTIONS, "/tus").await;
    capabilities.assert_ok();
    assert_eq!(capabilities.header("tus-version"), Some("1.0.0"));
    assert_eq!(capabilities.header("tus-checksum-algorithm"), Some("sha1,sha256"));
    assert!(capabilities.header("tus-extension").unwrap().contains("termination"));

    let created = app
        .post("/tus")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", "8")
        .header("upload-metadata", "filename dGVzdC50eHQ=")
        .await;
    created.assert_created();
    assert_eq!(created.header("upload-offset"), Some("0"));
    let location = created.header("location").expect("TUS creation must return Location");
    let public_id = location
        .rsplit('/')
        .next()
        .expect("Location must end with the opaque upload ID")
        .to_owned();

    let head = app
        .request(Method::HEAD, format!("/tus/{public_id}"))
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .await;
    head.assert_ok();
    assert_eq!(head.header("upload-offset"), Some("0"));
    assert_eq!(head.header("upload-length"), Some("8"));
    assert_eq!(head.header("upload-metadata"), Some("filename dGVzdC50eHQ="));
    assert!(head.header("upload-expires").is_some());

    let invalid_checksum = app
        .patch(format!("/tus/{public_id}"))
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("upload-offset", "0")
        .header("content-type", "application/offset+octet-stream")
        .header("upload-checksum", format!("sha256 {}", base64(&[0; 32])))
        .body(b"abcd".to_vec())
        .await;
    assert_eq!(invalid_checksum.status().as_u16(), 460);
    assert_eq!(durable::tus_info(owner_id, &public_id).await?.offset.get(), 0);

    let checksum = format!("sha1 {}", base64(&sha1::Sha1::digest(b"abcd")));
    let patched = app
        .patch(format!("/tus/{public_id}"))
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("upload-offset", "0")
        .header("content-type", "application/offset+octet-stream")
        .header("upload-checksum", checksum)
        .body(b"abcd".to_vec())
        .await;
    patched.assert_no_content();
    assert_eq!(patched.header("upload-offset"), Some("4"));

    let stale_offset = app
        .patch(format!("/tus/{public_id}"))
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("upload-offset", "0")
        .header("content-type", "application/offset+octet-stream")
        .body(b"xxxx".to_vec())
        .await;
    assert_eq!(stale_offset.status().as_u16(), 409);
    assert_eq!(stale_offset.header("upload-offset"), Some("4"));

    let forbidden_owner = app
        .request(Method::HEAD, format!("/tus/{public_id}"))
        .acting_as(&other)
        .header("tus-resumable", "1.0.0")
        .await;
    assert_eq!(forbidden_owner.status().as_u16(), 404);

    let terminated = app
        .delete(format!("/tus/{public_id}"))
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .await;
    terminated.assert_no_content();
    let info = durable::tus_info(owner_id, &public_id).await?;
    assert!(info.terminated);

    // The endpoint fences the transfer immediately; physical deletion waits for cancellation settlement.
    let settlement = durable::acquire_finalization(owner_id, info.id, "tus-http-test-settler", 60).await?;
    durable::settle_cancellation(&settlement).await?;
    durable::request_spool_cleanup(owner_id, info.id).await?;
    let cleanup = durable::acquire_cleanup(owner_id, info.id, "tus-http-test-cleaner", 60).await?;
    app.config().section::<SpoolStorage>().open()?.cleanup(&cleanup).await?;

    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn tus_expiration_fences_ingress_and_returns_gone(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let owner_id = i64::try_from(user.id).unwrap();
    let created = app
        .post("/tus")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", "4")
        .await;
    created.assert_created();
    let public_id = created
        .header("location")
        .unwrap()
        .rsplit('/')
        .next()
        .unwrap()
        .to_owned();
    let info = durable::tus_info(owner_id, &public_id).await?;
    let key = info.id.get();
    db::query!("UPDATE upload_transfers SET tus_expires_at=clock_timestamp()-interval '1 second' WHERE id={key}")
        .update()
        .await?;

    let expired = app
        .request(Method::HEAD, format!("/tus/{public_id}"))
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .await;
    assert_eq!(expired.status().as_u16(), 410);
    let expired_info = durable::tus_info(owner_id, &public_id).await?;
    assert!(!expired_info.terminated);
    assert_eq!(expired_info.state, "queued");
    assert_eq!(durable::expire_incomplete_tus().await?, 1);
    assert_eq!(durable::expire_incomplete_tus().await?, 0);

    let settlement = durable::acquire_finalization(owner_id, info.id, "tus-expiry-settler", 60).await?;
    durable::settle_cancellation(&settlement).await?;
    durable::request_spool_cleanup(owner_id, info.id).await?;
    let cleanup = durable::acquire_cleanup(owner_id, info.id, "tus-expiry-cleaner", 60).await?;
    app.config().section::<SpoolStorage>().open()?.cleanup(&cleanup).await?;
    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn tus_http_rejects_missing_auth_version_and_invalid_offsets(app: Application) -> laravel::Result<()> {
    let guest = app
        .post("/tus")
        .header("tus-resumable", "1.0.0")
        .header("upload-length", "4")
        .await;
    assert_eq!(guest.status().as_u16(), 401);

    let user = User::factory().create().await?;
    let unsupported = app
        .post("/tus")
        .acting_as(&user)
        .header("tus-resumable", "2.0.0")
        .header("upload-length", "4")
        .await;
    assert_eq!(unsupported.status().as_u16(), 412);
    assert_eq!(unsupported.header("tus-version"), Some("1.0.0"));
    assert_eq!(unsupported.header("tus-resumable"), Some("1.0.0"));

    let invalid = app
        .post("/tus")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", "04")
        .await;
    assert_eq!(invalid.status().as_u16(), 400);
    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn completed_ingress_survives_expiration_and_empty_patch(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id).unwrap();
    let created = app
        .post("/tus")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", "4")
        .header("upload-metadata", "binary /w==")
        .await;
    created.assert_created();
    let location = created.header("location").unwrap().to_owned();
    assert!(location.starts_with("/tus/"));
    let public_id = location.rsplit('/').next().unwrap();
    let patch = app
        .patch(&location)
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("upload-offset", "0")
        .header("content-type", "application/offset+octet-stream")
        .body(b"abcd".to_vec())
        .await;
    patch.assert_no_content();
    assert_eq!(patch.header("upload-offset"), Some("4"));
    assert!(patch.header("upload-expires").is_none());
    let info = durable::tus_info(owner, public_id).await?;
    let id = info.id.get();
    db::query!("UPDATE upload_transfers SET tus_expires_at=clock_timestamp()-interval '1 second' WHERE id={id}")
        .update()
        .await?;
    assert_eq!(durable::expire_incomplete_tus().await?, 0);
    let head = app
        .request(Method::HEAD, &location)
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .await;
    head.assert_ok();
    assert_eq!(head.header("upload-offset"), Some("4"));
    assert_eq!(head.header("upload-metadata"), Some("binary /w=="));
    assert!(head.header("upload-expires").is_none());
    let empty = app
        .patch(&location)
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("upload-offset", "4")
        .header("content-type", "application/offset+octet-stream")
        .await;
    empty.assert_no_content();
    assert_eq!(empty.header("upload-offset"), Some("4"));
    // A worker is still allowed to acquire/read the full source after ingress expiration.
    let lease = durable::acquire(owner, info.id, "expiry-test-worker", 60).await?;
    let spool = app.config().section::<SpoolStorage>().open()?;
    let (data, _) = spool
        .read_part(&lease, app::support::transfers::PartIndex::new(0))
        .await?;
    assert_eq!(data, b"abcd");
    durable::request_cancellation(owner, info.id).await?;
    let settlement = durable::acquire_finalization(owner, info.id, "settler", 60).await?;
    durable::settle_cancellation(&settlement).await?;
    durable::request_spool_cleanup(owner, info.id).await?;
    let cleanup = durable::acquire_cleanup(owner, info.id, "cleaner", 60).await?;
    spool.cleanup(&cleanup).await?;
    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn concurrent_tus_patches_at_one_offset_commit_only_one_body(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id).unwrap();
    let created = app
        .post("/tus")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", "4")
        .await;
    created.assert_created();
    let location = created.header("location").unwrap().to_owned();
    let public_id = location.rsplit('/').next().unwrap();

    let request = |body: &'static [u8]| {
        app.patch(&location)
            .acting_as(&user)
            .header("tus-resumable", "1.0.0")
            .header("upload-offset", "0")
            .header("content-type", "application/offset+octet-stream")
            .body(body.to_vec())
    };
    let (first, second) = tokio::join!(request(b"AAAA"), request(b"BBBB"));
    let first_status = first.status().as_u16();
    let second_status = second.status().as_u16();
    assert!(
        (first_status == 204 && second_status == 409) || (first_status == 409 && second_status == 204),
        "exactly one same-offset PATCH must commit, got {first_status} and {second_status}"
    );
    let conflict = if first_status == 409 { first } else { second };
    let observed_conflict_offset = conflict
        .header("upload-offset")
        .expect("conflict includes the offset observed while handling the request")
        .parse::<u64>()
        .expect("TUS offset is decimal");
    assert!(observed_conflict_offset <= 4);

    let info = durable::tus_info(owner, public_id).await?;
    assert_eq!(info.offset.get(), 4);
    let id = info.id.get();
    let spool_key = db::query!("SELECT spool_key FROM upload_transfers WHERE id={id}")
        .scalar::<String>()
        .await?
        .expect("upload retains its private spool key");
    let spool_path = &app.config().section::<SpoolStorage>().path;
    let bytes = std::fs::read(std::path::Path::new(spool_path).join(format!("{spool_key}.data")))?;
    assert!(
        bytes == b"AAAA" || bytes == b"BBBB",
        "only a single request body may reach the spool"
    );

    let head = app
        .request(Method::HEAD, &location)
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .await;
    assert_eq!(head.header("upload-offset"), Some("4"));
    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn tus_source_digests_follow_part_boundaries_across_arbitrary_patches(app: Application) -> laravel::Result<()> {
    const PART: usize = 524_288;
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id).unwrap();
    let total = PART + 17;
    let body = (0..total).map(|index| (index % 239) as u8).collect::<Vec<_>>();
    let created = app
        .post("/tus")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", total.to_string())
        .await;
    created.assert_created();
    let location = created.header("location").unwrap().to_owned();
    let public_id = location.rsplit('/').next().unwrap();
    let id = durable::tus_info(owner, public_id).await?.id.get();
    assert_eq!(
        db::query!("SELECT ingress_integrity FROM upload_transfers WHERE id={id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("verified")
    );

    let patch = |offset: usize, bytes: Vec<u8>| {
        app.patch(&location)
            .acting_as(&user)
            .header("tus-resumable", "1.0.0")
            .header("upload-offset", offset.to_string())
            .header("content-type", "application/offset+octet-stream")
            .body(bytes)
    };
    let first = patch(0, body[..123].to_vec()).await;
    first.assert_no_content();
    assert_eq!(
        db::query!("SELECT count(*) FROM upload_source_part_digests WHERE transfer_id={id}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );

    let middle_end = PART + 7;
    let middle = patch(123, body[123..middle_end].to_vec()).await;
    middle.assert_no_content();
    let rows = db::query!("SELECT part_index,start_byte,end_byte,digest FROM upload_source_part_digests WHERE transfer_id={id} ORDER BY part_index")
        .select().await?;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].try_get::<i64>("part_index")?, 0);
    assert_eq!(rows[0].try_get::<i64>("start_byte")?, 0);
    assert_eq!(rows[0].try_get::<i64>("end_byte")?, PART as i64);
    assert_eq!(
        rows[0].try_get::<Vec<u8>>("digest")?,
        sha2::Sha256::digest(&body[..PART]).as_slice()
    );

    let final_patch = patch(middle_end, body[middle_end..].to_vec()).await;
    final_patch.assert_no_content();
    let rows = db::query!("SELECT part_index,start_byte,end_byte,digest FROM upload_source_part_digests WHERE transfer_id={id} ORDER BY part_index")
        .select().await?;
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1].try_get::<i64>("part_index")?, 1);
    assert_eq!(rows[1].try_get::<i64>("start_byte")?, PART as i64);
    assert_eq!(rows[1].try_get::<i64>("end_byte")?, total as i64);
    assert_eq!(
        rows[1].try_get::<Vec<u8>>("digest")?,
        sha2::Sha256::digest(&body[PART..]).as_slice()
    );
    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn failed_source_digest_checkpoint_keeps_offset_and_reconciles_tail(app: Application) -> laravel::Result<()> {
    const PART: usize = 524_288;
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id).unwrap();
    let created = app
        .post("/tus")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", PART.to_string())
        .await;
    created.assert_created();
    let location = created.header("location").unwrap().to_owned();
    let public_id = location.rsplit('/').next().unwrap();
    let info = durable::tus_info(owner, public_id).await?;
    let id = info.id.get();
    let sentinel = [0_u8; 32].to_vec();
    let part_size = PART as i64;
    db::query!("INSERT INTO upload_source_part_digests (transfer_id,part_index,start_byte,end_byte,digest) VALUES ({id},0,0,{part_size},{sentinel})")
        .insert().await?;

    let body = vec![23_u8; PART];
    let failed = app
        .patch(&location)
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("upload-offset", "0")
        .header("content-type", "application/offset+octet-stream")
        .body(body.clone())
        .await;
    assert_eq!(failed.status().as_u16(), 500);
    assert_eq!(durable::tus_info(owner, public_id).await?.offset.get(), 0);

    db::query!("DELETE FROM upload_source_part_digests WHERE transfer_id={id}")
        .delete()
        .await?;
    let retry = app
        .patch(&location)
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("upload-offset", "0")
        .header("content-type", "application/offset+octet-stream")
        .body(body.clone())
        .await;
    retry.assert_no_content();
    assert_eq!(durable::tus_info(owner, public_id).await?.offset.get(), PART as u64);

    let key = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id}")
        .scalar::<String>()
        .await?
        .expect("spool key exists");
    let spool_path = &app.config().section::<SpoolStorage>().path;
    let stored = std::fs::read(std::path::Path::new(spool_path).join(format!("{key}.data")))?;
    assert_eq!(stored, body);
    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn malformed_checksum_and_encoded_body_are_rejected_without_progress(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id).unwrap();
    let created = app
        .post("/tus")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", "4")
        .await;
    created.assert_created();
    let location = created.header("location").unwrap().to_owned();
    let info = durable::tus_info(owner, location.rsplit('/').next().unwrap()).await?;
    let bad = app
        .patch(&location)
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("upload-offset", "0")
        .header("content-type", "application/offset+octet-stream")
        .header("upload-checksum", "sha1 abc=")
        .body(b"abcd".to_vec())
        .await;
    assert_eq!(bad.status().as_u16(), 400);
    let encoded = app
        .patch(&location)
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("upload-offset", "0")
        .header("content-type", "application/offset+octet-stream")
        .header("content-encoding", "gzip")
        .body(b"abcd".to_vec())
        .await;
    assert_eq!(encoded.status().as_u16(), 415);
    assert_eq!(durable::read_progress(owner, info.id).await?.ingress.get(), 0);
    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn queued_transfer_maintenance_is_locked_replay_safe_and_emits_metrics(app: Application) -> laravel::Result<()> {
    use app::{events::TransferMaintenanceCompleted, jobs::TransferMaintenance};
    use laravel::event;

    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id)?;
    let created = app
        .post("/tus")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", "4")
        .await;
    created.assert_created();
    let public_id = created.header("location").unwrap().rsplit('/').next().unwrap();
    let id = durable::tus_info(owner, public_id).await?.id.get();
    db::query!("UPDATE upload_transfers SET tus_expires_at=clock_timestamp()-interval '1 second' WHERE id={id}")
        .update()
        .await?;

    let events = event::fake();
    let identity = db::query!("SELECT root_identity FROM upload_spool_budget WHERE singleton")
        .scalar::<String>()
        .await?
        .unwrap();
    db::query!("UPDATE upload_spool_budget SET root_identity='wrong-host-test' WHERE singleton")
        .update()
        .await?;
    app.job(TransferMaintenance {}).await.assert_failed();
    assert_eq!(durable::tus_info(owner, public_id).await?.state, "queued");
    events.assert_not_dispatched::<TransferMaintenanceCompleted>();
    db::query!("UPDATE upload_spool_budget SET root_identity={identity} WHERE singleton")
        .update()
        .await?;
    let spool_path = &app.config().section::<SpoolStorage>().path;
    let lock_path = std::path::Path::new(spool_path).join(".transfer-maintenance.lock");
    use std::os::unix::fs::OpenOptionsExt;
    let lock = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(&lock_path)?;
    rustix::fs::flock(&lock, rustix::fs::FlockOperation::NonBlockingLockExclusive)?;
    let inode = std::os::unix::fs::MetadataExt::ino(&lock.metadata()?);
    app.job(TransferMaintenance {}).await.assert_succeeded();
    assert_eq!(durable::tus_info(owner, public_id).await?.state, "queued");
    events.assert_not_dispatched::<TransferMaintenanceCompleted>();
    drop(lock);

    app.job(TransferMaintenance {}).await.assert_succeeded();
    let info = durable::tus_info(owner, public_id).await?;
    assert!(info.terminated);
    assert_eq!(info.state, "cancelled");
    events.assert_dispatched_where::<TransferMaintenanceCompleted>(|event| event.expired == 1 && event.retired == 1);

    app.job(TransferMaintenance {}).await.assert_succeeded();
    events.assert_dispatched_where::<TransferMaintenanceCompleted>(|event| event.expired == 0 && event.retired == 0);
    assert_eq!(durable::tus_info(owner, public_id).await?.state, "cancelled");
    assert_eq!(
        std::os::unix::fs::MetadataExt::ino(&std::fs::metadata(lock_path)?),
        inode
    );
    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn database_failure_tus_lookup_returns_503_and_preserves_committed_offset(
    app: Application,
) -> laravel::Result<()> {
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id)?;
    let created = app
        .post("/tus")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", "8")
        .await;
    created.assert_created();
    let location = created.header("location").unwrap().to_owned();
    let public_id = location.rsplit('/').next().unwrap();
    let first = app
        .patch(&location)
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("upload-offset", "0")
        .header("content-type", "application/offset+octet-stream")
        .body(b"abcd".to_vec())
        .await;
    first.assert_no_content();
    let fault = Arc::new(AtomicBool::new(true));
    let active = fault.clone();
    db::default_connection()?.before_executing(move |query| {
        if query.sql.contains("SELECT id,total_bytes,ingress_bytes,tus_metadata") && active.load(Ordering::Acquire) {
            return Err(db::sqlx::Error::PoolTimedOut.into());
        }
        Ok(())
    });
    let head = app
        .request(Method::HEAD, &location)
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .await;
    assert_eq!(head.status().as_u16(), 503);
    assert!(head.header("upload-offset").is_none());
    let patch = app
        .patch(&location)
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("upload-offset", "4")
        .header("content-type", "application/offset+octet-stream")
        .body(b"efgh".to_vec())
        .await;
    assert_eq!(patch.status().as_u16(), 503);
    assert!(patch.header("upload-offset").is_none());
    fault.store(false, Ordering::Release);
    assert_eq!(durable::tus_info(owner, public_id).await?.offset.get(), 4);
    let head = app
        .request(Method::HEAD, &location)
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .await;
    head.assert_ok();
    assert_eq!(head.header("upload-offset"), Some("4"));
    let resumed = app
        .patch(&location)
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("upload-offset", "4")
        .header("content-type", "application/offset+octet-stream")
        .body(b"efgh".to_vec())
        .await;
    resumed.assert_no_content();
    assert_eq!(resumed.header("upload-offset"), Some("8"));
    Ok(())
}

#[path = "support/redis_app.rs"]
mod redis_app;

#[laravel::test(app = redis_app::create)]
#[ignore = "requires installed redis-server/Valkey; private Unix socket only"]
async fn redis_failure_queue_loss_and_restart_preserve_local_maintenance_fences(
    app: Application,
) -> laravel::Result<()> {
    use app::{
        events::TransferMaintenanceCompleted,
        jobs::{TransferMaintenance, dispatch_maintenance},
    };
    use laravel::{cache, event, queue, redis, time::ToSpan};
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    let fixture = app.config().section::<redis_app::PrivateRedis>();
    let config = app.config().section::<SpoolStorage>();
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id)?;
    let created = app
        .post("/tus")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", "8")
        .await;
    created.assert_created();
    let location = created.header("location").unwrap().to_owned();
    let public_id = location.rsplit('/').next().unwrap();
    let id = durable::tus_info(owner, public_id).await?.id.get();
    db::query!("UPDATE upload_transfers SET tus_expires_at=clock_timestamp()-interval '1 second' WHERE id={id}")
        .update()
        .await?;
    let event = event::fake();
    let pong: String = redis::connection("default")?.command("PING").await?;
    assert_eq!(pong, "PONG");
    let pong: String = redis::connection("cache")?.command("PING").await?;
    assert_eq!(pong, "PONG");
    app.get("/api/ready").await.assert_ok();
    cache::put("volatile-only", &42_u32, 5.minutes()).await?;
    assert_eq!(cache::get::<u32>("volatile-only").await?, Some(42));
    let legacy_lock = cache::lock("roxifile:transfer-maintenance:v1", 5.minutes())?;
    assert!(legacy_lock.acquire().await?);
    dispatch_maintenance(config, true).await?;
    let count = queue::manager().sizes("redis", "roxifile-maintenance").await?.unwrap();
    assert_eq!(count.pending, 1);
    assert_eq!(durable::tus_info(owner, public_id).await?.state, "queued");
    let guard_path = std::path::Path::new(&config.path).join(".transfer-maintenance.lock");
    let guard = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(&guard_path)?;
    rustix::fs::flock(&guard, rustix::fs::FlockOperation::NonBlockingLockExclusive)?;
    let inode = guard.metadata()?.ino();
    fixture.stop()?;
    assert_eq!(app.get("/api/ready").await.status().as_u16(), 503);
    assert!(cache::get::<u32>("volatile-only").await.is_err());
    // No Redis-backed lock may silently fall back to process-local memory.
    assert!(cache::lock("security-probe", 5.minutes())?.acquire().await.is_err());
    assert!(queue::manager().sizes("redis", "roxifile-maintenance").await.is_err());
    dispatch_maintenance(config, true).await?;
    app.job(TransferMaintenance {}).await.assert_succeeded();
    assert_eq!(durable::tus_info(owner, public_id).await?.state, "queued");
    event.assert_not_dispatched::<TransferMaintenanceCompleted>();
    drop(guard);
    // Fallback is guarded by the same inode, not by the vanished Redis key.
    dispatch_maintenance(config, true).await?;
    assert_eq!(durable::tus_info(owner, public_id).await?.state, "cancelled");
    event.assert_dispatched_where::<TransferMaintenanceCompleted>(|e| e.expired == 1 && e.retired == 1);
    assert_eq!(
        db::query!("SELECT spool_state FROM upload_transfers WHERE id={id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("cleaned")
    );
    assert_eq!(std::fs::metadata(&guard_path)?.ino(), inode);
    fixture.start()?;
    app.get("/api/ready").await.assert_ok();
    // The restart deliberately loses volatile queue payload, lock, and cache.
    assert_eq!(cache::get::<u32>("volatile-only").await?, None);
    let replacement = cache::lock("roxifile:transfer-maintenance:v1", 5.minutes())?;
    assert!(replacement.acquire().await?);
    assert!(!legacy_lock.release().await?);
    assert!(replacement.release().await?);
    assert_eq!(
        queue::manager()
            .sizes("redis", "roxifile-maintenance")
            .await?
            .unwrap()
            .total(),
        0
    );
    dispatch_maintenance(config, true).await?;
    assert_eq!(
        queue::manager()
            .sizes("redis", "roxifile-maintenance")
            .await?
            .unwrap()
            .pending,
        1
    );
    // A redelivered job does not repeat durable cancellation or cleanup.
    app.job(TransferMaintenance {}).await.assert_succeeded();
    event.assert_dispatched_where::<TransferMaintenanceCompleted>(|e| e.expired == 0 && e.retired == 0);
    assert_eq!(durable::tus_info(owner, public_id).await?.state, "cancelled");
    assert_eq!(std::fs::metadata(guard_path)?.ino(), inode);
    Ok(())
}
