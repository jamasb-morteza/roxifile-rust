#[path = "support/tus_app.rs"]
mod tus_app;
use tus_app::isolated_tus_app;

use app::{config::SpoolStorage, domains::transfers::durable, models::User};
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
        .read_part(&lease, app::domains::transfers::PartIndex::new(0))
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
async fn partial_patch_checkpoint_rolls_back_all_new_digests_and_recovers_committed_prefix(
    app: Application,
) -> laravel::Result<()> {
    const PART: usize = 524_288;
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id)?;
    let total = 3 * PART;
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
    let key = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id}")
        .scalar::<String>()
        .await?
        .unwrap();
    let path = std::path::Path::new(&app.config().section::<SpoolStorage>().path).join(format!("{key}.data"));
    let prefix = vec![0x31; PART];
    let abandoned = vec![0x72; 2 * PART];
    let retry_body = (0..2 * PART).map(|i| (i % 251) as u8).collect::<Vec<_>>();
    let patch = |offset: usize, body: Vec<u8>| {
        let checksum = format!("sha256 {}", base64(&sha2::Sha256::digest(&body)));
        app.patch(&location)
            .acting_as(&user)
            .header("tus-resumable", "1.0.0")
            .header("upload-offset", offset.to_string())
            .header("content-type", "application/offset+octet-stream")
            .header("upload-checksum", checksum)
            .body(body)
    };
    let first = patch(0, prefix.clone()).await;
    first.assert_no_content();
    assert_eq!(first.header("upload-offset"), Some(PART.to_string().as_str()));
    assert_eq!(std::fs::read(&path)?, prefix);

    // Force the last of two new digest inserts to conflict, after the first
    // new digest has already been inserted inside the ingress transaction.
    let start = (2 * PART) as i64;
    let end = total as i64;
    let sentinel = vec![0u8; 32];
    db::query!("INSERT INTO upload_source_part_digests (transfer_id,part_index,start_byte,end_byte,digest) VALUES ({id},2,{start},{end},{sentinel})")
        .insert().await?;
    let failed = patch(PART, abandoned.clone()).await;
    assert_eq!(failed.status().as_u16(), 500);
    assert_eq!(failed.header("upload-offset"), Some(PART.to_string().as_str()));
    let row = db::query!("SELECT ingress_bytes, confirmed_bytes, ingress_lease_owner IS NULL AS released FROM upload_transfers WHERE id={id}")
        .select_one().await?.unwrap();
    assert_eq!(row.try_get::<i64>("ingress_bytes")?, PART as i64);
    assert_eq!(row.try_get::<i64>("confirmed_bytes")?, 0);
    assert!(row.try_get::<bool>("released")?);
    let rows = db::query!(
        "SELECT part_index,digest FROM upload_source_part_digests WHERE transfer_id={id} ORDER BY part_index"
    )
    .select()
    .await?;
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].try_get::<i64>("part_index")?, 0);
    assert_eq!(
        rows[0].try_get::<Vec<u8>>("digest")?,
        sha2::Sha256::digest(&prefix).as_slice()
    );
    assert_eq!(rows[1].try_get::<i64>("part_index")?, 2);
    assert_eq!(rows[1].try_get::<Vec<u8>>("digest")?, sentinel);
    let mut uncommitted = prefix.clone();
    uncommitted.extend_from_slice(&abandoned);
    assert_eq!(std::fs::read(&path)?, uncommitted);

    let head = app
        .request(Method::HEAD, &location)
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .await;
    head.assert_ok();
    assert_eq!(head.header("upload-offset"), Some(PART.to_string().as_str()));
    assert_eq!(std::fs::read(&path)?, uncommitted);
    let stale = patch(2 * PART, vec![0x55; PART]).await;
    assert_eq!(stale.status().as_u16(), 409);
    assert_eq!(stale.header("upload-offset"), Some(PART.to_string().as_str()));
    assert_eq!(std::fs::read(&path)?, uncommitted);

    db::query!("DELETE FROM upload_source_part_digests WHERE transfer_id={id} AND part_index=2")
        .delete()
        .await?;
    let retry = patch(PART, retry_body.clone()).await;
    retry.assert_no_content();
    assert_eq!(retry.header("upload-offset"), Some(total.to_string().as_str()));
    let mut expected = prefix;
    expected.extend_from_slice(&retry_body);
    assert_eq!(std::fs::read(&path)?, expected);
    let rows = db::query!("SELECT part_index,start_byte,end_byte,digest FROM upload_source_part_digests WHERE transfer_id={id} ORDER BY part_index")
        .select().await?;
    assert_eq!(rows.len(), 3);
    for (i, row) in rows.iter().enumerate() {
        assert_eq!(row.try_get::<i64>("part_index")?, i as i64);
        assert_eq!(row.try_get::<i64>("start_byte")?, (i * PART) as i64);
        assert_eq!(row.try_get::<i64>("end_byte")?, ((i + 1) * PART) as i64);
        assert_eq!(
            row.try_get::<Vec<u8>>("digest")?,
            sha2::Sha256::digest(&expected[i * PART..(i + 1) * PART]).as_slice()
        );
    }
    assert_eq!(durable::tus_info(owner, public_id).await?.offset.get(), total as u64);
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
    use laravel::queue::Job;

    assert_eq!(TransferMaintenance::NAME, "app::jobs::TransferMaintenance");
    assert_eq!(TransferMaintenance::options().queue, Some("roxifile-maintenance"));
    assert_eq!(TransferMaintenance::options().unique_for.unwrap().as_secs(), 480);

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
            return Err(db::DatabaseError::PoolTimedOut.into());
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

fn protected_descriptor(session: i64, plaintext: u64) -> serde_json::Value {
    let mut header = vec![0u8; 64];
    header[..8].copy_from_slice(b"ROXIF001");
    header[8..40].fill(7);
    header[40..48].copy_from_slice(&plaintext.to_be_bytes());
    header[48..56].copy_from_slice(&(session as u64).to_be_bytes());
    header[56..60].copy_from_slice(&1048576u32.to_be_bytes());
    serde_json::json!({
        "length":64+plaintext+16*plaintext.div_ceil(1048576).max(1),
        "connection_id":session,"directory_id":null,
        "filename":"opaque_Identifier-01","encryption_header":base64(&header),
        "expected_sha256":"ab".repeat(32),
        "protected_metadata":{"version":1,"salt":base64(&[3;32]),"iv":base64(&[5;12]),"ciphertext":base64(&[6;32])},
        "plaintext_mime":null
    })
}

async fn protected_session(user: &User, account: i64) -> laravel::Result<i64> {
    protected_session_mode(
        user,
        account,
        app::domains::telegram::registry::ProtectedUploadMode::ContentsAndMetadata,
    )
    .await
}

async fn protected_session_mode(
    user: &User,
    account: i64,
    mode: app::domains::telegram::registry::ProtectedUploadMode,
) -> laravel::Result<i64> {
    let owner = i64::try_from(user.id)?;
    let session = app::domains::telegram::registry::create_protected(owner, mode).await?;
    db::query!("UPDATE telegram_sessions SET state='authorized',telegram_account_id={account},verified_home_dc=2,encrypted_snapshot='protected-test-only' WHERE id={session}").update().await?;
    Ok(session)
}

#[laravel::test(app = isolated_tus_app)]
async fn protected_registration_is_disabled_by_default(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    app.post("/tus/register")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .json(protected_descriptor(1, 0))
        .await
        .assert_not_found();
    assert_eq!(
        db::query!("SELECT count(*) FROM upload_transfers")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    Ok(())
}

#[laravel::test(app = tus_app::protected_registration_app)]
async fn protected_registration_records_exact_descriptor_but_blocks_ingress_and_forwarding(
    app: Application,
) -> laravel::Result<()> {
    use app::domains::{
        networking::{proxy::ProxyRoute, proxy_registry},
        telegram::{orchestration, provider},
    };
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id)?;
    let other = User::factory().create().await?;
    let session = protected_session(&user, 19901).await?;
    let proxy = proxy_registry::create(
        owner,
        "Protected registration fixture",
        &ProxyRoute::parse("socks5://127.0.0.1:2080")?,
    )
    .await?;
    proxy_registry::assign(owner, session, Some(proxy)).await?;
    let body = protected_descriptor(session, 1048577);
    let response = app
        .post("/tus/register")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .json(&body)
        .await;
    response.assert_created();
    assert_eq!(response.header("upload-offset"), Some("0"));
    assert_eq!(response.header("cache-control"), Some("no-store"));
    let location = response.header("location").unwrap().to_owned();
    assert!(location.starts_with("/tus/"));
    let public = location.rsplit('/').next().unwrap();
    let info = durable::tus_info(owner, public).await?;
    assert!(info.protected_registration);
    assert_eq!(info.total.get(), 1048673);
    let id = info.id.get();
    let row=db::query!("SELECT total_bytes,ingress_bytes,confirmed_bytes,protected_header,expected_ciphertext_sha256,protected_filename,protected_metadata::text AS envelope,protected_plaintext_mime,tus_metadata FROM upload_transfers WHERE id={id}").select_one().await?.unwrap();
    assert_eq!(row.try_get::<i64>("total_bytes")?, 1048673);
    assert_eq!(row.try_get::<i64>("ingress_bytes")?, 0);
    assert_eq!(row.try_get::<i64>("confirmed_bytes")?, 0);
    assert_eq!(
        base64(&row.try_get::<Vec<u8>>("protected_header")?),
        body["encryption_header"].as_str().unwrap()
    );
    assert_eq!(row.try_get::<Vec<u8>>("expected_ciphertext_sha256")?, vec![0xab; 32]);
    assert_eq!(row.try_get::<String>("protected_filename")?, "opaque_Identifier-01");
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&row.try_get::<String>("envelope")?)?,
        body["protected_metadata"]
    );
    assert_eq!(row.try_get::<Option<String>>("protected_plaintext_mime")?, None);
    assert_eq!(row.try_get::<String>("tus_metadata")?, "");
    let binding = provider::read(owner, info.id).await?.unwrap();
    assert_eq!(binding.session_id, session);
    assert_eq!(binding.dc_id, 2);
    let head = app
        .request(Method::HEAD, &location)
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .await;
    head.assert_ok();
    assert_eq!(head.header("upload-length"), Some("1048673"));
    assert_eq!(head.header("upload-offset"), Some("0"));
    assert!(head.header("upload-metadata").is_none());
    app.request(Method::HEAD, &location)
        .acting_as(&other)
        .header("tus-resumable", "1.0.0")
        .await
        .assert_not_found();
    let patch = app
        .patch(&location)
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("upload-offset", "0")
        .header("content-type", "application/offset+octet-stream")
        .body(vec![7u8; 64])
        .await;
    assert_eq!(patch.status().as_u16(), 409);
    assert_eq!(patch.header("upload-offset"), Some("0"));
    assert!(durable::acquire_ingress(owner, info.id, 60).await.is_err());
    assert!(durable::acquire(owner, info.id, "protected-worker", 60).await.is_err());
    assert!(provider::next_ready(owner, session, 2).await?.is_none());
    assert!(orchestration::candidates(0).await?.is_empty());
    let status = app.get("/transfers/status").acting_as(&user).await;
    status.assert_ok();
    let payload = status.json().to_string();
    for secret in [
        body["encryption_header"].as_str().unwrap(),
        body["expected_sha256"].as_str().unwrap(),
        body["protected_metadata"]["ciphertext"].as_str().unwrap(),
        "opaque_Identifier-01",
    ] {
        assert!(!payload.contains(secret));
    }
    assert!(durable::tus_info(owner, public).await?.offset.get() == 0);
    let spool = app.config().section::<SpoolStorage>();
    assert_eq!(std::fs::read_dir(&spool.path)?.count(), 0);
    // Reject even a direct database attempt to complete protected ingress.
    let rejected = db::transaction(async |_| {
        db::query!("UPDATE upload_transfers SET ingress_bytes=total_bytes WHERE id={id}")
            .update()
            .await?;
        Ok::<_, laravel::Error>(())
    })
    .await;
    assert!(rejected.is_err());
    app.delete(&location)
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .await
        .assert_no_content();
    assert_eq!(durable::tus_info(owner, public).await?.state, "cancellation_requested");
    let report = spool.open()?.retire_spools().await?;
    assert_eq!(report.settled, 1);
    assert_eq!(report.cleaned, 1);
    assert_eq!(
        db::query!("SELECT spool_state FROM upload_transfers WHERE id={id}")
            .scalar::<String>()
            .await?,
        Some("cleaned".into())
    );
    Ok(())
}

#[laravel::test(app = tus_app::protected_registration_app)]
async fn protected_registration_rejects_malformed_secret_fields_and_foreign_destinations(
    app: Application,
) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let other = User::factory().create().await?;
    let session = protected_session(&user, 19902).await?;
    let foreign = protected_session(&other, 19903).await?;
    let body = protected_descriptor(session, 0);
    let guest = app
        .post("/tus/register")
        .header("tus-resumable", "1.0.0")
        .json(&body)
        .await;
    assert!(matches!(guest.status().as_u16(), 401 | 302 | 303));
    app.post("/tus/register")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .json(protected_descriptor(foreign, 0))
        .await
        .assert_not_found();
    let foreign_folder = app
        .post("/directories")
        .acting_as(&other)
        .json(serde_json::json!({"name":"Private"}))
        .await;
    foreign_folder.assert_created();
    let mut invalid_directory = body.clone();
    invalid_directory["directory_id"] = foreign_folder.json()["id"].as_str().unwrap().parse::<i64>()?.into();
    app.post("/tus/register")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .json(&invalid_directory)
        .await
        .assert_not_found();
    for (field, value) in [
        ("key", serde_json::json!("must-not-persist")),
        ("plaintext_mime", serde_json::json!("text/plain")),
        ("filename", serde_json::json!("private name.txt")),
        ("length", serde_json::json!(81)),
        ("expected_sha256", serde_json::json!("AB".repeat(32))),
        ("encryption_header", serde_json::json!(base64(&[0; 64]))),
        ("connection_id", serde_json::json!(session + 1)),
        (
            "protected_metadata",
            serde_json::json!({"version":1,"salt":base64(&[3;32]),"iv":base64(&[5;12]),"ciphertext":base64(&[6;32]),"key":"never"}),
        ),
    ] {
        let mut bad = body.clone();
        bad[field] = value;
        let response = app
            .post("/tus/register")
            .acting_as(&user)
            .header("tus-resumable", "1.0.0")
            .json(&bad)
            .await;
        assert!(
            matches!(response.status().as_u16(), 400 | 422),
            "{field}: {}",
            response.status()
        );
    }
    let mut positional = body.clone();
    positional["protected_metadata"] = serde_json::json!([1, base64(&[3; 32]), base64(&[5; 12]), base64(&[6; 32])]);
    app.post("/tus/register")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .json(&positional)
        .await
        .assert_status(400);
    let list = serde_json::json!([
        body["length"],
        body["connection_id"],
        null,
        body["filename"],
        body["encryption_header"],
        body["expected_sha256"],
        body["protected_metadata"],
        null
    ]);
    app.post("/tus/register")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .json(list)
        .await
        .assert_status(400);
    app.post("/tus/register")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("content-type", "application/json")
        .body(vec![b' '; 128 * 1024 + 1])
        .await
        .assert_status(413);
    let raw = serde_json::to_string(&body)?;
    let duplicate = format!("{{\"length\":80,{}", &raw[1..]);
    app.post("/tus/register")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("content-type", "application/json")
        .body(duplicate.into_bytes())
        .await
        .assert_status(400);
    app.post("/tus/register?key=never")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .json(&body)
        .await
        .assert_status(400);
    app.post("/tus/register")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("content-encoding", "identity")
        .json(&body)
        .await
        .assert_status(400);
    app.post("/tus/register")
        .acting_as(&user)
        .header("tus-resumable", "0.2.2")
        .json(&body)
        .await
        .assert_status(412);
    app.post("/tus/register")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("content-type", "text/plain")
        .body(raw.into_bytes())
        .await
        .assert_status(415);
    assert_eq!(
        db::query!("SELECT count(*) FROM upload_transfers")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    // Zero-length plaintext is valid ciphertext (64-byte header + tag).
    let created = app
        .post("/tus/register")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .json(&body)
        .await;
    created.assert_created();
    let location = created.header("location").unwrap();
    assert_eq!(
        app.request(Method::HEAD, location)
            .acting_as(&user)
            .header("tus-resumable", "1.0.0")
            .await
            .header("upload-length"),
        Some("80")
    );
    Ok(())
}

#[laravel::test(app = tus_app::protected_registration_app)]
async fn protected_registration_reserves_full_ciphertext_quota_and_rolls_back_failure(
    app: Application,
) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id)?;
    let session = protected_session_mode(
        &user,
        19904,
        app::domains::telegram::registry::ProtectedUploadMode::Contents,
    )
    .await?;
    let mut body = protected_descriptor(session, 40 * 1024 * 1024);
    body["protected_metadata"] = serde_json::Value::Null;
    body["filename"] = "visible-name.bin".into();
    body["plaintext_mime"] = "application/octet-stream".into();
    let size = body["length"].as_i64().unwrap();
    app.post("/tus/register")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .json(&body)
        .await
        .assert_created();
    let rejected = app
        .post("/tus/register")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .json(&body)
        .await;
    assert_eq!(rejected.status().as_u16(), 507);
    assert_eq!(
        db::query!(
            "SELECT sum(total_bytes)::bigint FROM upload_transfers WHERE user_id={owner} AND spool_state='retained'"
        )
        .scalar::<i64>()
        .await?,
        Some(size)
    );
    assert_eq!(
        db::query!("SELECT count(*) FROM telegram_upload_bindings WHERE user_id={owner}")
            .scalar::<i64>()
            .await?,
        Some(1)
    );
    let huge = protected_descriptor(session, 2097152000);
    app.post("/tus/register")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .json(&huge)
        .await
        .assert_status(413);
    assert_eq!(
        std::fs::read_dir(&app.config().section::<SpoolStorage>().path)?.count(),
        0
    );
    Ok(())
}

#[laravel::test(app = tus_app::protected_header_app)]
async fn protected_header_split_patches_reject_mismatch_and_preserve_committed_prefix(
    app: Application,
) -> laravel::Result<()> {
    use ::base64::{Engine as _, engine::general_purpose::STANDARD};
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id)?;
    let session = protected_session(&user, 19905).await?;
    let mut body = protected_descriptor(session, 32);
    let header = STANDARD.decode(body["encryption_header"].as_str().unwrap())?;
    let mut complete = header.clone();
    complete.resize(112, 0x42);
    body["expected_sha256"] = protected_test_sha256(&complete).into();
    let created = app
        .post("/tus/register")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .json(&body)
        .await;
    created.assert_created();
    let location = created.header("location").unwrap().to_owned();
    let public = location.rsplit('/').next().unwrap();
    let id = durable::tus_info(owner, public).await?.id.get();
    let key = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id}")
        .scalar::<String>()
        .await?
        .unwrap();
    let file = std::path::Path::new(&app.config().section::<SpoolStorage>().path).join(format!("{key}.data"));
    let patch = |offset: usize, bytes: Vec<u8>| {
        app.patch(&location)
            .acting_as(&user)
            .header("tus-resumable", "1.0.0")
            .header("content-type", "application/offset+octet-stream")
            .header("upload-offset", offset.to_string())
            .header("roxifile-ciphertext-sha256", body["expected_sha256"].as_str().unwrap())
            .header(
                "roxifile-committed-sha256",
                protected_test_sha256(&complete[..offset.min(complete.len())]),
            )
            .header("upload-checksum", protected_patch_checksum(&bytes))
            .body(bytes)
    };
    let mut wrong = header[..9].to_vec();
    wrong[8] ^= 1;
    let rejected = patch(0, wrong).await;
    rejected.assert_status(460);
    assert_eq!(rejected.header("upload-offset"), Some("0"));
    assert!(!file.exists());
    patch(0, header[..9].to_vec()).await.assert_no_content();
    let head = app
        .request(Method::HEAD, &location)
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .await;
    head.assert_ok();
    assert_eq!(head.header("upload-offset"), Some("9"));
    let mut wrong = header[9..64].to_vec();
    wrong[31] ^= 1;
    wrong.extend_from_slice(&[0x42; 10]);
    let rejected = patch(9, wrong).await;
    rejected.assert_status(460);
    assert_eq!(rejected.header("upload-offset"), Some("9"));
    assert_eq!(std::fs::read(&file)?, header[..9]);
    // Emulate a synced but uncommitted tail from an interrupted PATCH.
    // HEAD validates only committed bytes and must not truncate it.
    let mut tail = header[..9].to_vec();
    tail.extend_from_slice(&[0xff; 55]);
    std::fs::write(&file, &tail)?;
    let head = app
        .request(Method::HEAD, &location)
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .await;
    head.assert_ok();
    assert_eq!(head.header("upload-offset"), Some("9"));
    assert_eq!(std::fs::read(&file)?, tail);
    let mut crossing = header[9..64].to_vec();
    crossing.extend_from_slice(&[0x42; 10]);
    let accepted = patch(9, crossing).await;
    accepted.assert_no_content();
    assert_eq!(accepted.header("upload-offset"), Some("74"));
    let mut committed = header.clone();
    committed.extend_from_slice(&[0x42; 10]);
    assert_eq!(std::fs::read(&file)?, committed);
    // Duplicate/old offsets never rewind or overwrite committed ciphertext.
    patch(9, header[9..64].to_vec()).await.assert_status(409);
    let final_patch = patch(74, vec![0x42; 38]).await;
    final_patch.assert_no_content();
    assert_eq!(final_patch.header("upload-offset"), Some("112"));
    assert_eq!(
        final_patch.header("roxifile-protected-integrity"),
        Some("sha256-verified")
    );
    committed.extend_from_slice(&[0x42; 38]);
    assert_eq!(std::fs::read(&file)?, committed);
    let info = durable::tus_info(owner, public).await?;
    assert_eq!(info.offset.get(), 112);
    assert_eq!(info.state, "queued");
    assert!(durable::acquire_ingress(owner, info.id, 60).await.is_err());
    assert!(durable::acquire(owner, info.id, "protected-worker", 60).await.is_err());
    Ok(())
}

#[laravel::test(app = tus_app::protected_header_app)]
async fn protected_header_reopen_fails_closed_on_committed_corruption_and_missing_bytes(
    app: Application,
) -> laravel::Result<()> {
    use ::base64::{Engine as _, engine::general_purpose::STANDARD};
    use app::domains::{
        networking::{proxy::ProxyRoute, proxy_registry},
        telegram::{orchestration, provider},
    };
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id)?;
    let session = protected_session(&user, 19906).await?;
    let proxy = proxy_registry::create(
        owner,
        "Header test proxy",
        &ProxyRoute::parse("socks5://127.0.0.1:2080")?,
    )
    .await?;
    proxy_registry::assign(owner, session, Some(proxy)).await?;
    let body = protected_descriptor(session, 1048577);
    let header = STANDARD.decode(body["encryption_header"].as_str().unwrap())?;
    let created = app
        .post("/tus/register")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .json(&body)
        .await;
    created.assert_created();
    let location = created.header("location").unwrap().to_owned();
    let public = location.rsplit('/').next().unwrap();
    let info = durable::tus_info(owner, public).await?;
    let id = info.id.get();
    let key = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id}")
        .scalar::<String>()
        .await?
        .unwrap();
    let file = std::path::Path::new(&app.config().section::<SpoolStorage>().path).join(format!("{key}.data"));
    let mut source = header.clone();
    source.resize(1048673, 0x55);
    let patch = |offset: usize, bytes: Vec<u8>| {
        app.patch(&location)
            .acting_as(&user)
            .header("tus-resumable", "1.0.0")
            .header("content-type", "application/offset+octet-stream")
            .header("upload-offset", offset.to_string())
            .header("roxifile-ciphertext-sha256", body["expected_sha256"].as_str().unwrap())
            .header(
                "roxifile-committed-sha256",
                protected_test_sha256(&source[..offset.min(source.len())]),
            )
            .header("upload-checksum", protected_patch_checksum(&bytes))
            .body(bytes)
    };
    let head = || {
        app.request(Method::HEAD, &location)
            .acting_as(&user)
            .header("tus-resumable", "1.0.0")
    };
    patch(0, header[..31].to_vec()).await.assert_no_content();
    let mut corrupt = header[..31].to_vec();
    corrupt[15] ^= 1;
    std::fs::write(&file, &corrupt)?;
    head().await.assert_status(500);
    patch(31, header[31..64].to_vec()).await.assert_status(500);
    assert_eq!(durable::tus_info(owner, public).await?.offset.get(), 31);
    assert_eq!(std::fs::read(&file)?, corrupt);
    // The test repairs fixture bytes explicitly, never the application.
    std::fs::write(&file, &header[..31])?;
    let mut remainder = header[31..64].to_vec();
    remainder.resize(524288 - 31, 0x55);
    patch(31, remainder).await.assert_no_content();
    assert_eq!(head().await.header("upload-offset"), Some("524288"));
    assert_eq!(
        db::query!("SELECT count(*) FROM upload_source_part_digests WHERE transfer_id={id}")
            .scalar::<i64>()
            .await?,
        Some(1)
    );
    assert!(provider::next_ready(owner, session, 2).await?.is_none());
    assert!(orchestration::candidates(0).await?.is_empty());
    assert!(durable::acquire(owner, info.id, "protected-worker", 60).await.is_err());
    // Header must still be checked when a later PATCH does not overlap it.
    let mut data = std::fs::read(&file)?;
    data[60] ^= 1;
    std::fs::write(&file, &data)?;
    head().await.assert_status(500);
    patch(524288, vec![]).await.assert_status(500);
    patch(524288, vec![0x55]).await.assert_status(500);
    assert_eq!(std::fs::read(&file)?, data);
    data[60] ^= 1;
    data.truncate(524287);
    std::fs::write(&file, &data)?;
    head().await.assert_status(500);
    patch(524288, vec![0x55]).await.assert_status(500);
    assert_eq!(durable::tus_info(owner, public).await?.offset.get(), 524288);
    assert_eq!(std::fs::metadata(&file)?.len(), 524287);
    app.delete(&location)
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .await
        .assert_no_content();
    let report = app.config().section::<SpoolStorage>().open()?.retire_spools().await?;
    assert_eq!(report.cleaned, 1);
    assert!(!file.exists());
    Ok(())
}

#[laravel::test(app = tus_app::protected_header_app)]
async fn protected_size_exact_ciphertext_geometry_and_local_completion_never_dispatch(
    app: Application,
) -> laravel::Result<()> {
    use ::base64::{Engine as _, engine::general_purpose::STANDARD};
    use app::domains::{
        networking::{proxy::ProxyRoute, proxy_registry},
        telegram::{orchestration, provider},
    };
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id)?;
    let session = protected_session(&user, 19907).await?;
    let proxy =
        proxy_registry::create(owner, "Size test proxy", &ProxyRoute::parse("socks5://127.0.0.1:2080")?).await?;
    proxy_registry::assign(owner, session, Some(proxy)).await?;
    for (plain, expected) in [
        (0, 80),
        (1, 81),
        (1048575, 1048655),
        (1048576, 1048656),
        (1048577, 1048673),
    ] {
        let mut body = protected_descriptor(session, plain);
        assert_eq!(body["length"], expected);
        let mut bytes = STANDARD.decode(body["encryption_header"].as_str().unwrap())?;
        bytes.resize(expected as usize, 0x55);
        body["expected_sha256"] = protected_test_sha256(&bytes).into();
        let mut bad = body.clone();
        bad["length"] = (expected - 1).into();
        app.post("/tus/register")
            .acting_as(&user)
            .header("tus-resumable", "1.0.0")
            .json(&bad)
            .await
            .assert_status(422);
        bad["length"] = (expected + 1).into();
        app.post("/tus/register")
            .acting_as(&user)
            .header("tus-resumable", "1.0.0")
            .json(&bad)
            .await
            .assert_status(422);
        let created = app
            .post("/tus/register")
            .acting_as(&user)
            .header("tus-resumable", "1.0.0")
            .json(&body)
            .await;
        created.assert_created();
        let location = created.header("location").unwrap().to_owned();
        let public = location.rsplit('/').next().unwrap();
        let info = durable::tus_info(owner, public).await?;
        let id = info.id.get();
        let patch = |offset: usize, data: Vec<u8>| {
            app.patch(&location)
                .acting_as(&user)
                .header("tus-resumable", "1.0.0")
                .header("content-type", "application/offset+octet-stream")
                .header("upload-offset", offset.to_string())
                .header("roxifile-ciphertext-sha256", body["expected_sha256"].as_str().unwrap())
                .header(
                    "roxifile-committed-sha256",
                    protected_test_sha256(&bytes[..offset.min(bytes.len())]),
                )
                .header("upload-checksum", protected_patch_checksum(&data))
                .body(data)
        };
        let key = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id}")
            .scalar::<String>()
            .await?
            .unwrap();
        let path = std::path::Path::new(&app.config().section::<SpoolStorage>().path).join(format!("{key}.data"));
        let prefix = bytes.len() - 1;
        for offset in (0..prefix).step_by(1024 * 1024) {
            let end = (offset + 1024 * 1024).min(prefix);
            patch(offset, bytes[offset..end].to_vec()).await.assert_no_content();
        }
        let row = db::query!(
            "SELECT ingress_bytes,protected_size_verified_at IS NULL AS unverified FROM upload_transfers WHERE id={id}"
        )
        .select_one()
        .await?
        .unwrap();
        assert_eq!(row.try_get::<i64>("ingress_bytes")?, prefix as i64);
        assert!(row.try_get::<bool>("unverified")?);
        let rejected = patch(prefix, vec![0x55; 2]).await;
        rejected.assert_status(409);
        assert_eq!(rejected.header("upload-offset"), Some(prefix.to_string().as_str()));
        assert_eq!(std::fs::metadata(&path)?.len(), prefix as u64);
        // Simulate uncommitted physical tail from an interrupted final PATCH.
        let mut tail = bytes[..prefix].to_vec();
        tail.extend_from_slice(&[0x99; 8]);
        std::fs::write(&path, tail)?;
        let accepted = patch(prefix, bytes[prefix..].to_vec()).await;
        accepted.assert_no_content();
        assert_eq!(accepted.header("upload-offset"), Some(expected.to_string().as_str()));
        assert_eq!(accepted.header("roxifile-protected-integrity"), Some("sha256-verified"));
        assert!(accepted.header("upload-expires").is_some());
        assert_eq!(std::fs::read(&path)?, bytes);
        let row=db::query!("SELECT state,ingress_bytes,confirmed_bytes,protected_size_verified_at::text AS receipt,provider_upload_id,publication_key FROM upload_transfers WHERE id={id}").select_one().await?.unwrap();
        assert_eq!(row.try_get::<String>("state")?, "queued");
        assert_eq!(row.try_get::<i64>("ingress_bytes")?, expected as i64);
        assert_eq!(row.try_get::<i64>("confirmed_bytes")?, 0);
        let receipt = row.try_get::<String>("receipt")?;
        assert!(row.try_get::<Option<String>>("provider_upload_id")?.is_none());
        assert!(
            db::query!("SELECT publication_key IS NULL FROM upload_transfers WHERE id={id}")
                .scalar::<bool>()
                .await?
                == Some(true)
        );
        let head = app
            .request(Method::HEAD, &location)
            .acting_as(&user)
            .header("tus-resumable", "1.0.0")
            .await;
        head.assert_ok();
        assert_eq!(head.header("upload-length"), Some(expected.to_string().as_str()));
        assert_eq!(head.header("upload-offset"), Some(expected.to_string().as_str()));
        assert_eq!(head.header("roxifile-protected-integrity"), Some("sha256-verified"));
        patch(expected as usize, vec![0x55]).await.assert_status(409);
        let empty = patch(expected as usize, vec![]).await;
        empty.assert_no_content();
        assert_eq!(empty.header("roxifile-protected-integrity"), Some("sha256-verified"));
        assert_eq!(
            db::query!("SELECT protected_size_verified_at::text FROM upload_transfers WHERE id={id}")
                .scalar::<String>()
                .await?,
            Some(receipt)
        );
        assert!(provider::next_ready(owner, session, 2).await?.is_none());
        assert!(orchestration::candidates(0).await?.is_empty());
        assert!(durable::acquire(owner, info.id, "protected-worker", 60).await.is_err());
    }
    Ok(())
}

#[laravel::test(app = tus_app::protected_header_app)]
async fn protected_size_rejects_reopen_length_drift_and_expires_unverified_staging(
    app: Application,
) -> laravel::Result<()> {
    use ::base64::{Engine as _, engine::general_purpose::STANDARD};
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id)?;
    let session = protected_session(&user, 19908).await?;
    let mut body = protected_descriptor(session, 0);
    let mut bytes = STANDARD.decode(body["encryption_header"].as_str().unwrap())?;
    bytes.resize(80, 0x44);
    body["expected_sha256"] = protected_test_sha256(&bytes).into();
    let created = app
        .post("/tus/register")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .json(&body)
        .await;
    created.assert_created();
    let location = created.header("location").unwrap().to_owned();
    let public = location.rsplit('/').next().unwrap();
    let id = durable::tus_info(owner, public).await?.id.get();
    let patch = |offset: usize, data: Vec<u8>| {
        app.patch(&location)
            .acting_as(&user)
            .header("tus-resumable", "1.0.0")
            .header("content-type", "application/offset+octet-stream")
            .header("upload-offset", offset.to_string())
            .header("roxifile-ciphertext-sha256", body["expected_sha256"].as_str().unwrap())
            .header(
                "roxifile-committed-sha256",
                protected_test_sha256(&bytes[..offset.min(bytes.len())]),
            )
            .header("upload-checksum", protected_patch_checksum(&data))
            .body(data)
    };
    let head = || {
        app.request(Method::HEAD, &location)
            .acting_as(&user)
            .header("tus-resumable", "1.0.0")
    };
    // All committed ingress and its size receipt must appear together.
    assert!(
        db::transaction(async |_| {
            db::query!("UPDATE upload_transfers SET ingress_bytes=total_bytes WHERE id={id}")
                .update()
                .await?;
            Ok::<_, laravel::Error>(())
        })
        .await
        .is_err()
    );
    assert!(
        db::transaction(async |_| {
            db::query!("UPDATE upload_transfers SET protected_size_verified_at=clock_timestamp() WHERE id={id}")
                .update()
                .await?;
            Ok::<_, laravel::Error>(())
        })
        .await
        .is_err()
    );
    patch(0, bytes.clone()).await.assert_no_content();
    let key = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id}")
        .scalar::<String>()
        .await?
        .unwrap();
    let file = std::path::Path::new(&app.config().section::<SpoolStorage>().path).join(format!("{key}.data"));
    for length in [79, 81] {
        let mut drift = bytes.clone();
        drift.resize(length, 0x44);
        std::fs::write(&file, &drift)?;
        head().await.assert_status(500);
        patch(80, vec![]).await.assert_status(500);
        assert_eq!(std::fs::read(&file)?, drift);
        assert_eq!(durable::tus_info(owner, public).await?.offset.get(), 80);
    }
    std::fs::write(&file, &bytes)?;
    head().await.assert_ok();
    // Fault-inject an inconsistent stored public geometry without changing
    // the physical header; validation must fail before touching the file.
    db::query!("UPDATE upload_transfers SET protected_header=set_byte(protected_header,47,1) WHERE id={id}")
        .update()
        .await?;
    head().await.assert_status(500);
    db::query!("UPDATE upload_transfers SET protected_header=set_byte(protected_header,47,0) WHERE id={id}")
        .update()
        .await?;
    head().await.assert_ok();
    db::query!("UPDATE upload_transfers SET tus_expires_at=clock_timestamp()-interval '1 second' WHERE id={id}")
        .update()
        .await?;
    head().await.assert_status(410);
    assert_eq!(durable::expire_incomplete_tus().await?, 1);
    let report = app.config().section::<SpoolStorage>().open()?.retire_spools().await?;
    assert_eq!(report.cleaned, 1);
    assert!(!file.exists());
    assert_eq!(
        db::query!("SELECT spool_state FROM upload_transfers WHERE id={id}")
            .scalar::<String>()
            .await?,
        Some("cleaned".into())
    );
    Ok(())
}

fn protected_test_sha256(data: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

#[laravel::test(app = tus_app::protected_header_app)]
async fn protected_checksum_rejects_same_length_wrong_ciphertext_and_commits_only_exact_digest(
    app: Application,
) -> laravel::Result<()> {
    use ::base64::{Engine as _, engine::general_purpose::STANDARD};
    use sha2::{Digest, Sha256};
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id)?;
    let session = protected_session(&user, 19909).await?;
    let mut body = protected_descriptor(session, 1048577);
    let mut bytes = STANDARD.decode(body["encryption_header"].as_str().unwrap())?;
    bytes.resize(1048673, 0x55);
    body["expected_sha256"] = protected_test_sha256(&bytes).into();
    let created = app
        .post("/tus/register")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .json(&body)
        .await;
    created.assert_created();
    let location = created.header("location").unwrap().to_owned();
    let public = location.rsplit('/').next().unwrap();
    let info = durable::tus_info(owner, public).await?;
    let id = info.id.get();
    let key = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id}")
        .scalar::<String>()
        .await?
        .unwrap();
    let file = std::path::Path::new(&app.config().section::<SpoolStorage>().path).join(format!("{key}.data"));
    let patch = |offset: usize, data: Vec<u8>| {
        app.patch(&location)
            .acting_as(&user)
            .header("tus-resumable", "1.0.0")
            .header("content-type", "application/offset+octet-stream")
            .header("upload-offset", offset.to_string())
            .header("roxifile-ciphertext-sha256", body["expected_sha256"].as_str().unwrap())
            .header(
                "roxifile-committed-sha256",
                protected_test_sha256(&bytes[..offset.min(bytes.len())]),
            )
            .header("upload-checksum", protected_patch_checksum(&data))
            .body(data)
    };
    let head = || {
        app.request(Method::HEAD, &location)
            .acting_as(&user)
            .header("tus-resumable", "1.0.0")
    };
    let prefix = 1024 * 1024;
    patch(0, bytes[..prefix].to_vec()).await.assert_no_content();
    let before = db::query!("SELECT count(*) FROM upload_source_part_digests WHERE transfer_id={id}")
        .scalar::<i64>()
        .await?;
    let mut wrong = bytes[prefix..].to_vec();
    wrong[0] ^= 1;
    let rejected = patch(prefix, wrong).await;
    rejected.assert_status(460);
    assert_eq!(rejected.header("upload-offset"), Some(prefix.to_string().as_str()));
    assert_eq!(std::fs::read(&file)?, bytes[..prefix]);
    assert_eq!(
        db::query!("SELECT count(*) FROM upload_source_part_digests WHERE transfer_id={id}")
            .scalar::<i64>()
            .await?,
        before
    );
    assert_eq!(db::query!("SELECT protected_checksum_verified_at IS NULL AND protected_verified_sha256 IS NULL AND protected_size_verified_at IS NULL FROM upload_transfers WHERE id={id}").scalar::<bool>().await?,Some(true));
    // The full scan must also detect corruption in an earlier, committed
    // provider-sized part, not just in the incoming final request.
    let mut corrupt = bytes[..prefix].to_vec();
    corrupt[70000] ^= 1;
    std::fs::write(&file, &corrupt)?;
    patch(prefix, bytes[prefix..].to_vec()).await.assert_status(500);
    assert_eq!(std::fs::read(&file)?, corrupt);
    assert_eq!(durable::tus_info(owner, public).await?.offset.get(), prefix as u64);
    // Explicit fixture-only repair; no application path rewrites committed bytes.
    std::fs::write(&file, &bytes[..prefix])?;
    let accepted = patch(prefix, bytes[prefix..].to_vec()).await;
    accepted.assert_no_content();
    assert_eq!(accepted.header("roxifile-protected-integrity"), Some("sha256-verified"));
    let row=db::query!("SELECT protected_verified_sha256,protected_checksum_verified_at::text AS receipt,protected_size_verified_at IS NOT NULL AS size_verified,confirmed_bytes,state FROM upload_transfers WHERE id={id}").select_one().await?.unwrap();
    assert_eq!(
        row.try_get::<Vec<u8>>("protected_verified_sha256")?,
        Sha256::digest(&bytes).to_vec()
    );
    let receipt = row.try_get::<String>("receipt")?;
    assert!(row.try_get::<bool>("size_verified")?);
    assert_eq!(row.try_get::<i64>("confirmed_bytes")?, 0);
    assert_eq!(row.try_get::<String>("state")?, "queued");
    assert_eq!(
        head().await.header("roxifile-protected-integrity"),
        Some("sha256-verified")
    );
    let mut corrupt = bytes.clone();
    corrupt[70000] ^= 1;
    std::fs::write(&file, &corrupt)?;
    head().await.assert_status(500);
    patch(bytes.len(), vec![]).await.assert_status(500);
    assert_eq!(std::fs::read(&file)?, corrupt);
    assert_eq!(
        db::query!("SELECT protected_checksum_verified_at::text FROM upload_transfers WHERE id={id}")
            .scalar::<String>()
            .await?,
        Some(receipt)
    );
    assert!(durable::acquire(owner, info.id, "protected-worker", 60).await.is_err());
    Ok(())
}

#[laravel::test(app = tus_app::protected_header_app)]
async fn protected_checksum_requires_atomic_receipt_and_does_not_certify_legacy_staging(
    app: Application,
) -> laravel::Result<()> {
    use ::base64::{Engine as _, engine::general_purpose::STANDARD};
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id)?;
    let session = protected_session(&user, 19910).await?;
    let mut body = protected_descriptor(session, 0);
    let mut bytes = STANDARD.decode(body["encryption_header"].as_str().unwrap())?;
    bytes.resize(80, 0x55);
    body["expected_sha256"] = protected_test_sha256(&bytes).into();
    let created = app
        .post("/tus/register")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .json(&body)
        .await;
    created.assert_created();
    let location = created.header("location").unwrap().to_owned();
    let public = location.rsplit('/').next().unwrap();
    let id = durable::tus_info(owner, public).await?.id.get();
    // Complete offset and size receipt alone are no longer sufficient.
    assert!(db::transaction(async |_|{
        db::query!("UPDATE upload_transfers SET ingress_bytes=total_bytes,protected_size_verified_at=clock_timestamp() WHERE id={id}").update().await?;
        Ok::<_,laravel::Error>(())
    }).await.is_err());
    assert!(db::transaction(async |_|{
        db::query!("UPDATE upload_transfers SET ingress_bytes=total_bytes,protected_size_verified_at=clock_timestamp(),protected_checksum_verified_at=clock_timestamp(),protected_verified_sha256=decode(repeat('00',32),'hex') WHERE id={id}").update().await?;
        Ok::<_,laravel::Error>(())
    }).await.is_err());
    let patch = |data: Vec<u8>| {
        app.patch(&location)
            .acting_as(&user)
            .header("tus-resumable", "1.0.0")
            .header("content-type", "application/offset+octet-stream")
            .header("upload-offset", "0")
            .header("roxifile-ciphertext-sha256", body["expected_sha256"].as_str().unwrap())
            .header("roxifile-committed-sha256", protected_test_sha256(&[]))
            .header("upload-checksum", protected_patch_checksum(&data))
            .body(data)
    };
    let mut wrong = bytes.clone();
    wrong[79] ^= 1;
    let rejected = patch(wrong).await;
    rejected.assert_status(460);
    assert_eq!(rejected.header("upload-offset"), Some("0"));
    let key = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id}")
        .scalar::<String>()
        .await?
        .unwrap();
    let file = std::path::Path::new(&app.config().section::<SpoolStorage>().path).join(format!("{key}.data"));
    assert_eq!(std::fs::metadata(&file)?.len(), 0);
    patch(bytes.clone()).await.assert_no_content();
    // Model a pre-migration size-only row. It is intentionally not promoted
    // by HEAD even when its bytes happen to match the declared digest.
    db::query!("UPDATE upload_transfers SET protected_size_only_legacy=true,protected_verified_sha256=NULL,protected_checksum_verified_at=NULL,protected_resume_legacy=true,protected_committed_sha256=NULL WHERE id={id}").update().await?;
    let head = app
        .request(Method::HEAD, &location)
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .await;
    head.assert_status(409);
    assert!(head.header("roxifile-protected-integrity").is_none());
    assert_eq!(db::query!("SELECT protected_checksum_verified_at IS NULL AND protected_verified_sha256 IS NULL FROM upload_transfers WHERE id={id}").scalar::<bool>().await?,Some(true));
    assert_eq!(std::fs::read(&file)?, bytes);
    app.delete(&location)
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .await
        .assert_no_content();
    let report = app.config().section::<SpoolStorage>().open()?.retire_spools().await?;
    assert_eq!(report.cleaned, 1);
    assert!(!file.exists());
    Ok(())
}

fn protected_patch_checksum(data: &[u8]) -> String {
    format!("sha256 {}", base64(&sha2::Sha256::digest(data)))
}

#[laravel::test(app = tus_app::protected_header_app)]
async fn protected_request_checksum_is_mandatory_and_rejects_bad_requests_before_spool_or_lease(
    app: Application,
) -> laravel::Result<()> {
    use ::base64::{Engine as _, engine::general_purpose::STANDARD};
    let user = User::factory().create().await?;
    let other = User::factory().create().await?;
    let owner = i64::try_from(user.id)?;
    let session = protected_session(&user, 19911).await?;
    let mut body = protected_descriptor(session, 32);
    let mut bytes = STANDARD.decode(body["encryption_header"].as_str().unwrap())?;
    bytes.resize(112, 0x55);
    body["expected_sha256"] = protected_test_sha256(&bytes).into();
    let created = app
        .post("/tus/register")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .json(&body)
        .await;
    created.assert_created();
    let location = created.header("location").unwrap().to_owned();
    let public = location.rsplit('/').next().unwrap();
    let id = durable::tus_info(owner, public).await?.id.get();
    let spool_path = app.config().section::<SpoolStorage>().path.clone();
    let key = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id}")
        .scalar::<String>()
        .await?
        .unwrap();
    let file = std::path::Path::new(&spool_path).join(format!("{key}.data"));
    let patch = |offset: usize, data: Vec<u8>, checksum: Option<String>| {
        let mut req = app
            .patch(&location)
            .acting_as(&user)
            .header("tus-resumable", "1.0.0")
            .header("content-type", "application/offset+octet-stream")
            .header("upload-offset", offset.to_string())
            .header("roxifile-ciphertext-sha256", body["expected_sha256"].as_str().unwrap())
            .header(
                "roxifile-committed-sha256",
                protected_test_sha256(&bytes[..offset.min(bytes.len())]),
            );
        if let Some(checksum) = checksum {
            req = req.header("upload-checksum", checksum);
        }
        req.body(data)
    };
    let initial = bytes[..64].to_vec();
    let fence = db::query!("SELECT ingress_fence FROM upload_transfers WHERE id={id}")
        .scalar::<i64>()
        .await?;
    for (checksum, status) in [
        (None, 400),
        (Some(format!("sha1 {}", base64(&sha1::Sha1::digest(&initial)))), 400),
        (Some("sha256 abc=".into()), 400),
        (Some(format!("sha256 {}", base64(&[0; 31]))), 400),
        (
            Some(format!("sha256  {}", base64(&sha2::Sha256::digest(&initial)))),
            400,
        ),
        (
            Some(format!("sha256 {}, sha256 {}", base64(&[0; 32]), base64(&[0; 32]))),
            400,
        ),
        (Some(format!("sha256 {}", base64(&[0; 32]))), 460),
    ] {
        let rejected = patch(0, initial.clone(), checksum).await;
        rejected.assert_status(status);
        assert_eq!(rejected.header("upload-offset"), Some("0"));
        assert!(!file.exists());
        assert_eq!(
            db::query!("SELECT ingress_fence FROM upload_transfers WHERE id={id}")
                .scalar::<i64>()
                .await?,
            fence
        );
    }
    // A foreign owner never obtains an authoritative offset or checksum result.
    let foreign = app
        .patch(&location)
        .acting_as(&other)
        .header("tus-resumable", "1.0.0")
        .header("content-type", "application/offset+octet-stream")
        .header("upload-offset", "0")
        .header("upload-checksum", format!("sha256 {}", base64(&[0; 32])))
        .body(initial.clone())
        .await;
    foreign.assert_not_found();
    assert!(foreign.header("upload-offset").is_none());
    patch(0, initial.clone(), Some(protected_patch_checksum(&initial)))
        .await
        .assert_no_content();
    let next = bytes[64..].to_vec();
    let fence = db::query!("SELECT ingress_fence FROM upload_transfers WHERE id={id}")
        .scalar::<i64>()
        .await?;
    for (data, checksum, status) in [
        (next.clone(), None, 400),
        (next.clone(), Some(protected_patch_checksum(b"wrong")), 460),
        (Vec::new(), None, 400),
        (Vec::new(), Some(protected_patch_checksum(&next)), 460),
    ] {
        let rejected = patch(64, data, checksum).await;
        rejected.assert_status(status);
        assert_eq!(rejected.header("upload-offset"), Some("64"));
        assert_eq!(std::fs::read(&file)?, initial);
        assert_eq!(
            db::query!("SELECT ingress_fence FROM upload_transfers WHERE id={id}")
                .scalar::<i64>()
                .await?,
            fence
        );
        assert_eq!(
            db::query!("SELECT count(*) FROM upload_source_part_digests WHERE transfer_id={id}")
                .scalar::<i64>()
                .await?,
            Some(0)
        );
    }
    patch(64, vec![], Some(protected_patch_checksum(&[])))
        .await
        .assert_no_content();
    let accepted = patch(64, next.clone(), Some(protected_patch_checksum(&next))).await;
    accepted.assert_no_content();
    assert_eq!(accepted.header("roxifile-protected-integrity"), Some("sha256-verified"));
    assert_eq!(std::fs::read(&file)?, bytes);
    assert_eq!(durable::tus_info(owner, public).await?.offset.get(), 112);
    patch(112, vec![], None).await.assert_status(400);
    let empty = patch(112, vec![], Some(protected_patch_checksum(&[]))).await;
    empty.assert_no_content();
    assert_eq!(empty.header("roxifile-protected-integrity"), Some("sha256-verified"));
    Ok(())
}

#[laravel::test(app = tus_app::protected_header_app)]
async fn protected_resume_checks_both_identities_and_committed_prefix_before_append(
    app: Application,
) -> laravel::Result<()> {
    use ::base64::{Engine as _, engine::general_purpose::STANDARD};
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id)?;
    let other = User::factory().create().await?;
    let session = protected_session(&user, 19912).await?;
    let mut body = protected_descriptor(session, 64);
    let mut bytes = STANDARD.decode(body["encryption_header"].as_str().unwrap())?;
    bytes.resize(144, 0x55);
    body["expected_sha256"] = protected_test_sha256(&bytes).into();
    let identity = body["expected_sha256"].as_str().unwrap();
    let created = app
        .post("/tus/register")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .json(&body)
        .await;
    created.assert_created();
    let location = created.header("location").unwrap().to_owned();
    let public = location.rsplit('/').next().unwrap();
    let info = durable::tus_info(owner, public).await?;
    let id = info.id.get();
    let key = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id}")
        .scalar::<String>()
        .await?
        .unwrap();
    let file = std::path::Path::new(&app.config().section::<SpoolStorage>().path).join(format!("{key}.data"));
    let patch = |offset: usize, data: Vec<u8>, source: Option<&str>, prefix: Option<&str>| {
        let mut req = app
            .patch(&location)
            .acting_as(&user)
            .header("tus-resumable", "1.0.0")
            .header("content-type", "application/offset+octet-stream")
            .header("upload-offset", offset.to_string())
            .header("upload-checksum", protected_patch_checksum(&data));
        if let Some(source) = source {
            req = req.header("roxifile-ciphertext-sha256", source);
        }
        if let Some(prefix) = prefix {
            req = req.header("roxifile-committed-sha256", prefix);
        }
        req.body(data)
    };
    let head = || {
        app.request(Method::HEAD, &location)
            .acting_as(&user)
            .header("tus-resumable", "1.0.0")
    };
    assert!(head().await.header("roxifile-committed-sha256").is_none());
    let empty = protected_test_sha256(&[]);
    assert_eq!(
        head()
            .header("roxifile-ciphertext-sha256", identity)
            .await
            .header("roxifile-committed-sha256"),
        Some(empty.as_str())
    );
    patch(0, bytes[..77].to_vec(), None, Some(&empty))
        .await
        .assert_status(400);
    patch(0, bytes[..77].to_vec(), Some(identity), None)
        .await
        .assert_status(400);
    patch(0, bytes[..77].to_vec(), Some(identity), Some(&empty))
        .await
        .assert_no_content();
    let prefix = protected_test_sha256(&bytes[..77]);
    let fence = db::query!("SELECT ingress_fence FROM upload_transfers WHERE id={id}")
        .scalar::<i64>()
        .await?;
    let mut different = bytes.clone();
    different[110] ^= 1;
    let wrong_source = protected_test_sha256(&different);
    let wrong_prefix = protected_test_sha256(b"different prefix");
    head()
        .header("roxifile-ciphertext-sha256", &wrong_source)
        .await
        .assert_status(409);
    let foreign = app
        .request(Method::HEAD, &location)
        .acting_as(&other)
        .header("tus-resumable", "1.0.0")
        .header("roxifile-ciphertext-sha256", identity)
        .await;
    foreign.assert_not_found();
    assert!(foreign.header("roxifile-committed-sha256").is_none());
    for (source, prefix_value, status) in [
        (None, Some(prefix.as_str()), 400),
        (Some(identity), None, 400),
        (Some(wrong_source.as_str()), Some(prefix.as_str()), 409),
        (Some(identity), Some(wrong_prefix.as_str()), 409),
    ] {
        let denied = patch(77, bytes[77..].to_vec(), source, prefix_value).await;
        denied.assert_status(status);
        assert_eq!(denied.header("upload-offset"), Some("77"));
        assert_eq!(std::fs::read(&file)?, bytes[..77]);
        assert_eq!(
            db::query!("SELECT ingress_fence FROM upload_transfers WHERE id={id}")
                .scalar::<i64>()
                .await?,
            fence
        );
    }
    // Same-size corruption outside the 64-byte header is detected before
    // tail reconciliation or append, even for an incomplete provider part.
    let mut damaged = bytes[..77].to_vec();
    damaged[70] ^= 1;
    std::fs::write(&file, &damaged)?;
    head()
        .header("roxifile-ciphertext-sha256", identity)
        .await
        .assert_status(500);
    patch(77, bytes[77..].to_vec(), Some(identity), Some(&prefix))
        .await
        .assert_status(500);
    assert_eq!(std::fs::read(&file)?, damaged);
    assert_eq!(durable::tus_info(owner, public).await?.offset.get(), 77);
    // Test-only restoration of committed bytes plus an uncommitted crash tail.
    let mut tail = bytes[..77].to_vec();
    tail.extend_from_slice(&[0x99; 16]);
    std::fs::write(&file, &tail)?;
    assert_eq!(
        head()
            .header("roxifile-ciphertext-sha256", identity)
            .await
            .header("roxifile-committed-sha256"),
        Some(prefix.as_str())
    );
    assert_eq!(std::fs::read(&file)?, tail);
    patch(77, bytes[77..].to_vec(), Some(identity), Some(&prefix))
        .await
        .assert_no_content();
    assert_eq!(std::fs::read(&file)?, bytes);
    assert_eq!(
        head()
            .header("roxifile-ciphertext-sha256", identity)
            .await
            .header("roxifile-committed-sha256"),
        Some(identity)
    );
    assert_eq!(
        db::query!("SELECT encode(protected_committed_sha256,'hex') FROM upload_transfers WHERE id={id}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some(identity)
    );
    assert!(durable::acquire(owner, info.id, "protected-worker", 60).await.is_err());
    Ok(())
}

#[laravel::test(app = tus_app::protected_header_app)]
async fn protected_resume_legacy_partial_without_evidence_requires_new_registration(
    app: Application,
) -> laravel::Result<()> {
    use ::base64::{Engine as _, engine::general_purpose::STANDARD};
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id)?;
    let session = protected_session(&user, 19913).await?;
    let mut body = protected_descriptor(session, 0);
    let mut bytes = STANDARD.decode(body["encryption_header"].as_str().unwrap())?;
    bytes.resize(80, 0x55);
    body["expected_sha256"] = protected_test_sha256(&bytes).into();
    let identity = body["expected_sha256"].as_str().unwrap();
    let created = app
        .post("/tus/register")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .json(&body)
        .await;
    created.assert_created();
    let location = created.header("location").unwrap().to_owned();
    let public = location.rsplit('/').next().unwrap();
    let id = durable::tus_info(owner, public).await?.id.get();
    let patch = |offset: usize, data: Vec<u8>| {
        app.patch(&location)
            .acting_as(&user)
            .header("tus-resumable", "1.0.0")
            .header("content-type", "application/offset+octet-stream")
            .header("upload-offset", offset.to_string())
            .header("roxifile-ciphertext-sha256", identity)
            .header("roxifile-committed-sha256", protected_test_sha256(&bytes[..offset]))
            .header("upload-checksum", protected_patch_checksum(&data))
            .body(data)
    };
    patch(0, bytes[..70].to_vec()).await.assert_no_content();
    // Model a pre-090016 partial staging row with no trustworthy receipt.
    assert!(
        db::transaction(async |_| {
            db::query!("UPDATE upload_transfers SET protected_committed_sha256=NULL WHERE id={id}")
                .update()
                .await?;
            Ok::<_, laravel::Error>(())
        })
        .await
        .is_err()
    );
    db::query!(
        "UPDATE upload_transfers SET protected_resume_legacy=true,protected_committed_sha256=NULL WHERE id={id}"
    )
    .update()
    .await?;
    let head = app
        .request(Method::HEAD, &location)
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("roxifile-ciphertext-sha256", identity)
        .await;
    head.assert_status(409);
    assert!(head.header("roxifile-committed-sha256").is_none());
    patch(70, bytes[70..].to_vec()).await.assert_status(409);
    assert_eq!(durable::tus_info(owner, public).await?.offset.get(), 70);
    assert_eq!(
        db::query!("SELECT protected_committed_sha256 IS NULL FROM upload_transfers WHERE id={id}")
            .scalar::<bool>()
            .await?,
        Some(true)
    );
    app.delete(&location)
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .await
        .assert_no_content();
    assert_eq!(
        app.config()
            .section::<SpoolStorage>()
            .open()?
            .retire_spools()
            .await?
            .cleaned,
        1
    );
    Ok(())
}

#[laravel::test(app = tus_app::protected_header_app)]
async fn protected_metadata_policy_prevents_plaintext_and_envelope_downgrades(app: Application) -> laravel::Result<()> {
    use app::domains::telegram::registry::{self, ConnectionKind, ProtectedUploadMode};
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id)?;
    let opaque = protected_session(&user, 19914).await?;
    let contents = protected_session_mode(&user, 19915, ProtectedUploadMode::Contents).await?;
    let ordinary = registry::create(owner, ConnectionKind::Personal).await?;
    db::query!("UPDATE telegram_sessions SET state='authorized',telegram_account_id=19916,verified_home_dc=2,encrypted_snapshot='ordinary-test-only' WHERE id={ordinary}").update().await?;
    // Non-protected bot sessions remain creatable.
    let bot = registry::create(owner, ConnectionKind::Bot).await?;
    assert_eq!(registry::info(owner, bot).await?.kind, ConnectionKind::Bot);
    let registration = |body: serde_json::Value| {
        app.post("/tus/register")
            .acting_as(&user)
            .header("tus-resumable", "1.0.0")
            .json(body)
    };
    let plain = |session: i64| {
        app.post("/tus")
            .acting_as(&user)
            .header("tus-resumable", "1.0.0")
            .header("upload-length", "80")
            .header("upload-metadata", "filename cHJpdmF0ZS50eHQ=")
            .header("roxifile-telegram-session", session.to_string())
    };
    let mut downgrade = protected_descriptor(opaque, 0);
    downgrade["protected_metadata"] = serde_json::Value::Null;
    downgrade["filename"] = "private.txt".into();
    downgrade["plaintext_mime"] = "text/plain".into();
    registration(downgrade).await.assert_status(409);
    registration(protected_descriptor(contents, 0)).await.assert_status(409);
    registration(protected_descriptor(ordinary, 0)).await.assert_status(409);
    plain(opaque).await.assert_status(409);
    plain(contents).await.assert_status(409);
    assert_eq!(
        db::query!("SELECT count(*) FROM upload_transfers")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    assert_eq!(
        db::query!("SELECT count(*) FROM telegram_upload_bindings")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    // The operator-selected mode cannot be edited or silently downgraded.
    assert!(
        db::transaction(async |_| {
            db::query!("UPDATE telegram_sessions SET protected_upload_mode=NULL WHERE id={opaque}")
                .update()
                .await?;
            Ok::<_, laravel::Error>(())
        })
        .await
        .is_err()
    );
    registration(protected_descriptor(opaque, 0)).await.assert_created();
    let mut visible = protected_descriptor(contents, 0);
    visible["protected_metadata"] = serde_json::Value::Null;
    visible["filename"] = "visible.txt".into();
    visible["plaintext_mime"] = "text/plain".into();
    let registered = registration(visible).await;
    registered.assert_created();
    app.get(format!("{}/protected-metadata", registered.header("location").unwrap()))
        .acting_as(&user)
        .await
        .assert_not_found();
    plain(ordinary).await.assert_created();
    let status = app.get("/transfers/status").acting_as(&user).await;
    status.assert_ok();
    assert_eq!(status.json()["connections"], serde_json::json!([ordinary.to_string()]));
    assert_eq!(
        db::query!("SELECT count(*) FROM upload_transfers WHERE user_id={owner}")
            .scalar::<i64>()
            .await?,
        Some(3)
    );
    Ok(())
}

#[laravel::test(app = tus_app::protected_header_app)]
async fn protected_metadata_is_opaque_immutable_and_readable_only_by_owner(app: Application) -> laravel::Result<()> {
    use ::base64::{Engine as _, engine::general_purpose::STANDARD};
    let user = User::factory().create().await?;
    let other = User::factory().create().await?;
    let owner = i64::try_from(user.id)?;
    let session = protected_session(&user, 19917).await?;
    let mut body = protected_descriptor(session, 0);
    let mut bytes = STANDARD.decode(body["encryption_header"].as_str().unwrap())?;
    bytes.resize(80, 0x55);
    body["expected_sha256"] = protected_test_sha256(&bytes).into();
    let identity = body["expected_sha256"].as_str().unwrap();
    let envelope = &body["protected_metadata"];
    let created = app
        .post("/tus/register")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .json(&body)
        .await;
    created.assert_created();
    let location = created.header("location").unwrap().to_owned();
    let metadata_path = format!("{location}/protected-metadata");
    let public = location.rsplit('/').next().unwrap();
    let id = durable::tus_info(owner, public).await?.id.get();
    let read = app.get(&metadata_path).acting_as(&user).await;
    read.assert_ok();
    assert_eq!(read.header("cache-control"), Some("private, no-store"));
    assert_eq!(read.header("content-type"), Some("application/json"));
    assert_eq!(
        read.json(),
        serde_json::json!({"filename":body["filename"],"connection_id":session.to_string(),"protected_metadata":envelope})
    );
    let guest = app.get(&metadata_path).await;
    assert!(matches!(guest.status().as_u16(), 401 | 302 | 303));
    app.get(&metadata_path).acting_as(&other).await.assert_not_found();
    app.get("/tus/not-a-uuid/protected-metadata")
        .acting_as(&user)
        .await
        .assert_not_found();
    app.get(format!("{metadata_path}?include=key"))
        .acting_as(&user)
        .await
        .assert_status(400);
    let status = app.get("/transfers/status").acting_as(&user).await;
    status.assert_ok();
    let snapshot = status.json();
    let upload = &snapshot["uploads"][0];
    assert_eq!(upload["protected"], true);
    assert_eq!(upload["metadata_protected"], true);
    assert_eq!(upload["fingerprint"], serde_json::Value::Null);
    assert_eq!(upload["name"], format!("protected-upload-{id}.bin"));
    let payload = snapshot.to_string();
    for secret in [
        body["filename"].as_str().unwrap(),
        envelope["salt"].as_str().unwrap(),
        envelope["iv"].as_str().unwrap(),
        envelope["ciphertext"].as_str().unwrap(),
        identity,
    ] {
        assert!(!payload.contains(secret));
    }
    let head = app
        .request(Method::HEAD, &location)
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .await;
    head.assert_ok();
    assert!(head.header("upload-metadata").is_none());
    assert!(head.header("roxifile-committed-sha256").is_none());
    let fence = db::query!("SELECT ingress_fence FROM upload_transfers WHERE id={id}")
        .scalar::<i64>()
        .await?;
    let attempt = app
        .patch(&location)
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("content-type", "application/offset+octet-stream")
        .header("upload-offset", "0")
        .header("roxifile-ciphertext-sha256", identity)
        .header("roxifile-committed-sha256", protected_test_sha256(&[]))
        .header("upload-checksum", protected_patch_checksum(&bytes))
        .header("upload-metadata", "filename c2VjcmV0LnR4dA==")
        .body(bytes.clone())
        .await;
    attempt.assert_status(400);
    assert_eq!(
        db::query!("SELECT ingress_fence FROM upload_transfers WHERE id={id}")
            .scalar::<i64>()
            .await?,
        fence
    );
    assert!(db::transaction(async |_|{
        db::query!("UPDATE upload_transfers SET protected_metadata=NULL,protected_filename='leak.txt',protected_plaintext_mime='text/plain' WHERE id={id}").update().await?;
        Ok::<_,laravel::Error>(())
    }).await.is_err());
    assert!(db::transaction(async |_|{
        db::query!("UPDATE upload_transfers SET protected_metadata=jsonb_set(protected_metadata,'{{ciphertext}}','\"AAAAAAAAAAAAAAAAAAAAAA==\"'::jsonb) WHERE id={id}").update().await?;
        Ok::<_,laravel::Error>(())
    }).await.is_err());
    // Correct ingress and resume preserve the same envelope byte-for-byte
    // (JSON key order is irrelevant).
    app.patch(&location)
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("content-type", "application/offset+octet-stream")
        .header("upload-offset", "0")
        .header("roxifile-ciphertext-sha256", identity)
        .header("roxifile-committed-sha256", protected_test_sha256(&[]))
        .header("upload-checksum", protected_patch_checksum(&bytes))
        .body(bytes)
        .await
        .assert_no_content();
    let read = app.get(&metadata_path).acting_as(&user).await;
    read.assert_ok();
    assert_eq!(read.json()["protected_metadata"], *envelope);
    db::query!("UPDATE telegram_sessions SET authentication_required_at=clock_timestamp() WHERE id={session}")
        .update()
        .await?;
    app.get(&metadata_path).acting_as(&user).await.assert_not_found();
    db::query!("UPDATE telegram_sessions SET authentication_required_at=NULL WHERE id={session}")
        .update()
        .await?;
    app.delete(&location)
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .await
        .assert_no_content();
    app.get(&metadata_path).acting_as(&user).await.assert_not_found();
    let report = app.config().section::<SpoolStorage>().open()?.retire_spools().await?;
    assert_eq!(report.cleaned, 1);
    Ok(())
}

#[laravel::test(app = tus_app::protected_header_app)]
async fn protected_metadata_legacy_unconfigured_rows_are_not_promoted_or_disclosed(
    app: Application,
) -> laravel::Result<()> {
    use ::base64::{Engine as _, engine::general_purpose::STANDARD};
    use app::domains::telegram::registry::{self, ConnectionKind};
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id)?;
    let session = registry::create(owner, ConnectionKind::Personal).await?;
    db::query!("UPDATE telegram_sessions SET state='authorized',telegram_account_id=19918,verified_home_dc=2,encrypted_snapshot='legacy-fixture' WHERE id={session}").update().await?;
    let created = app
        .post("/tus")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", "80")
        .header("roxifile-telegram-session", session.to_string())
        .await;
    created.assert_created();
    let location = created.header("location").unwrap().to_owned();
    let public = location.rsplit('/').next().unwrap();
    let id = durable::tus_info(owner, public).await?.id.get();
    let body = protected_descriptor(session, 0);
    let header = STANDARD.decode(body["encryption_header"].as_str().unwrap())?;
    let header = header.as_slice();
    let digest = [0xab_u8; 32].as_slice();
    let envelope = serde_json::to_string(&body["protected_metadata"])?;
    // Model a historical registration created before immutable policy was
    // required. It remains cancellable, but cannot acquire new ingress.
    db::query!("UPDATE upload_transfers SET protected_header={header},expected_ciphertext_sha256={digest},protected_filename='legacy_opaque',protected_metadata=CAST({envelope} AS jsonb) WHERE id={id}").update().await?;
    app.request(Method::HEAD, &location)
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .await
        .assert_status(409);
    app.get(format!("{location}/protected-metadata"))
        .acting_as(&user)
        .await
        .assert_not_found();
    app.patch(&location)
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("content-type", "application/offset+octet-stream")
        .header("upload-offset", "0")
        .header("roxifile-ciphertext-sha256", body["expected_sha256"].as_str().unwrap())
        .header("roxifile-committed-sha256", protected_test_sha256(&[]))
        .header("upload-checksum", protected_patch_checksum(header))
        .body(header.to_vec())
        .await
        .assert_status(409);
    assert_eq!(durable::tus_info(owner, public).await?.offset.get(), 0);
    app.delete(&location)
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .await
        .assert_no_content();
    assert_eq!(
        app.config()
            .section::<SpoolStorage>()
            .open()?
            .retire_spools()
            .await?
            .cleaned,
        1
    );
    Ok(())
}

#[laravel::test(app = tus_app::protected_header_app)]
async fn protected_spool_rejects_unsafe_entries_and_never_touches_external_bytes(
    app: Application,
) -> laravel::Result<()> {
    use ::base64::{Engine as _, engine::general_purpose::STANDARD};
    use std::os::unix::fs::PermissionsExt;
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id)?;
    let session = protected_session(&user, 19919).await?;
    let mut body = protected_descriptor(session, 64);
    let mut bytes = STANDARD.decode(body["encryption_header"].as_str().unwrap())?;
    bytes.resize(144, 0x55);
    body["expected_sha256"] = protected_test_sha256(&bytes).into();
    let identity = body["expected_sha256"].as_str().unwrap();
    let created = app
        .post("/tus/register")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .json(&body)
        .await;
    created.assert_created();
    let location = created.header("location").unwrap().to_owned();
    let public = location.rsplit('/').next().unwrap();
    let id = durable::tus_info(owner, public).await?.id.get();
    let key = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id}")
        .scalar::<String>()
        .await?
        .unwrap();
    let path = std::path::Path::new(&app.config().section::<SpoolStorage>().path).join(format!("{key}.data"));
    let lock = path.with_extension("lock");
    let patch = |offset: usize, data: Vec<u8>| {
        app.patch(&location)
            .acting_as(&user)
            .header("tus-resumable", "1.0.0")
            .header("content-type", "application/offset+octet-stream")
            .header("upload-offset", offset.to_string())
            .header("roxifile-ciphertext-sha256", identity)
            .header("roxifile-committed-sha256", protected_test_sha256(&bytes[..offset]))
            .header("upload-checksum", protected_patch_checksum(&data))
            .body(data)
    };
    let head = || {
        app.request(Method::HEAD, &location)
            .acting_as(&user)
            .header("tus-resumable", "1.0.0")
            .header("roxifile-ciphertext-sha256", identity)
    };
    let outside = tempfile::tempdir()?;
    let target = outside.path().join("untouched");
    std::fs::write(&target, b"external sentinel")?;
    std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o600))?;
    std::os::unix::fs::symlink(&target, &lock)?;
    patch(0, bytes[..77].to_vec()).await.assert_status(500);
    assert!(!path.exists());
    std::fs::remove_file(&lock)?;
    for kind in ["symlink", "hardlink", "directory", "fifo", "world-readable"] {
        match kind {
            "symlink" => std::os::unix::fs::symlink(&target, &path)?,
            "hardlink" => std::fs::hard_link(&target, &path)?,
            "directory" => std::fs::create_dir(&path)?,
            "fifo" => rustix::fs::mknodat(
                rustix::fs::CWD,
                &path,
                rustix::fs::FileType::Fifo,
                rustix::fs::Mode::RUSR | rustix::fs::Mode::WUSR,
                0,
            )?,
            _ => {
                std::fs::write(&path, b"do not modify")?;
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644))?;
            }
        }
        patch(0, bytes[..77].to_vec()).await.assert_status(500);
        assert_eq!(durable::tus_info(owner, public).await?.offset.get(), 0);
        assert_eq!(std::fs::read(&target)?, b"external sentinel");
        if kind == "directory" {
            std::fs::remove_dir(&path)?;
        } else {
            std::fs::remove_file(&path)?;
        }
    }
    patch(0, bytes[..77].to_vec()).await.assert_no_content();
    assert_eq!(std::fs::metadata(&path)?.permissions().mode() & 0o7777, 0o600);
    assert_eq!(std::fs::metadata(&lock)?.permissions().mode() & 0o7777, 0o600);
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644))?;
    head().await.assert_status(500);
    patch(77, bytes[77..].to_vec()).await.assert_status(500);
    assert_eq!(std::fs::read(&path)?, bytes[..77]);
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    let linked = outside.path().join("alias");
    std::fs::hard_link(&path, &linked)?;
    head().await.assert_status(500);
    patch(77, bytes[77..].to_vec()).await.assert_status(500);
    assert_eq!(std::fs::read(&linked)?, bytes[..77]);
    std::fs::remove_file(linked)?;
    patch(77, bytes[77..].to_vec()).await.assert_no_content();
    assert_eq!(std::fs::read(&path)?, bytes);
    assert_eq!(
        head().await.header("roxifile-protected-integrity"),
        Some("sha256-verified")
    );
    Ok(())
}

#[laravel::test(app = tus_app::protected_header_app)]
async fn protected_spool_retirement_defers_unsafe_file_and_releases_quota_only_after_unlink(
    app: Application,
) -> laravel::Result<()> {
    use ::base64::{Engine as _, engine::general_purpose::STANDARD};
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id)?;
    let session = protected_session(&user, 19920).await?;
    let mut body = protected_descriptor(session, 0);
    let mut bytes = STANDARD.decode(body["encryption_header"].as_str().unwrap())?;
    bytes.resize(80, 0x55);
    body["expected_sha256"] = protected_test_sha256(&bytes).into();
    let created = app
        .post("/tus/register")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .json(&body)
        .await;
    created.assert_created();
    let location = created.header("location").unwrap().to_owned();
    let id = durable::tus_info(owner, location.rsplit('/').next().unwrap())
        .await?
        .id
        .get();
    let key = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id}")
        .scalar::<String>()
        .await?
        .unwrap();
    let config = app.config().section::<SpoolStorage>();
    let path = std::path::Path::new(&config.path).join(format!("{key}.data"));
    app.patch(&location)
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("content-type", "application/offset+octet-stream")
        .header("upload-offset", "0")
        .header("roxifile-ciphertext-sha256", body["expected_sha256"].as_str().unwrap())
        .header("roxifile-committed-sha256", protected_test_sha256(&[]))
        .header("upload-checksum", protected_patch_checksum(&bytes))
        .body(bytes.clone())
        .await
        .assert_no_content();
    let lock = path.with_extension("lock");
    let inode = std::fs::metadata(&lock)?.ino();
    let outside = tempfile::tempdir()?;
    let target = outside.path().join("external");
    std::fs::write(&target, b"do not unlink or modify")?;
    std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o600))?;
    let saved = outside.path().join("saved");
    std::fs::rename(&path, &saved)?;
    std::os::unix::fs::symlink(&target, &path)?;
    app.delete(&location)
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .await
        .assert_no_content();
    let s = config.open()?;
    let report = s.retire_spools().await?;
    assert_eq!(report.settled, 1);
    assert_eq!(report.cleaned, 0);
    assert_eq!(report.deferred, 1);
    assert!(std::fs::symlink_metadata(&path)?.file_type().is_symlink());
    assert_eq!(std::fs::read(&target)?, b"do not unlink or modify");
    assert_eq!(
        db::query!(
            "SELECT sum(total_bytes)::bigint FROM upload_transfers WHERE user_id={owner} AND spool_state<>'cleaned'"
        )
        .scalar::<i64>()
        .await?,
        Some(80)
    );
    std::fs::remove_file(&path)?;
    std::fs::rename(&saved, &path)?;
    db::query!("UPDATE upload_transfers SET lease_expires_at=clock_timestamp()-interval '1 second' WHERE id={id}")
        .update()
        .await?;
    let report = s.retire_spools().await?;
    assert_eq!(report.cleaned, 1);
    assert!(!path.exists());
    assert_eq!(std::fs::metadata(&lock)?.ino(), inode);
    assert_eq!(std::fs::read(&target)?, b"do not unlink or modify");
    assert_eq!(db::query!("SELECT COALESCE(sum(total_bytes),0)::bigint FROM upload_transfers WHERE user_id={owner} AND spool_state<>'cleaned'").scalar::<i64>().await?,Some(0));
    assert_eq!(s.retire_spools().await?.cleaned, 0);
    Ok(())
}

/// A completed ciphertext staging receipt is not a catalog publication.
/// Exercise all ordinary catalog entry points against the actual transfer ID;
/// the DB fence independently prevents creating any logical reference to it.
#[laravel::test(app = tus_app::protected_header_app)]
async fn protected_catalog_boundary_rejects_staging_as_ordinary_objects(app: Application) -> laravel::Result<()> {
    use ::base64::{Engine as _, engine::general_purpose::STANDARD};
    use app::domains::telegram::registry::ProtectedUploadMode;
    use serde_json::json;
    let user = User::factory().create().await?;
    let other = User::factory().create().await?;
    let owner = i64::try_from(user.id)?;
    let opaque = protected_session(&user, 19931).await?;
    let contents = protected_session_mode(&user, 19932, ProtectedUploadMode::Contents).await?;
    let spool = app.config().section::<SpoolStorage>();
    for session in [opaque, contents] {
        let mut descriptor = protected_descriptor(session, 0);
        if session == contents {
            descriptor["protected_metadata"] = serde_json::Value::Null;
            descriptor["filename"] = "contents-only.pdf".into();
            descriptor["plaintext_mime"] = "application/pdf".into();
        }
        let mut bytes = STANDARD.decode(descriptor["encryption_header"].as_str().unwrap())?;
        bytes.resize(80, 0x55);
        descriptor["expected_sha256"] = protected_test_sha256(&bytes).into();
        let response = app
            .post("/tus/register")
            .acting_as(&user)
            .header("tus-resumable", "1.0.0")
            .json(&descriptor)
            .await;
        response.assert_created();
        let path = response.header("location").unwrap().to_owned();
        let public = path.rsplit('/').next().unwrap();
        let id = durable::tus_info(owner, public).await?.id.get();
        let attempt = || async {
            db::transaction(async |_| {
                db::query!(
                    "INSERT INTO storage_objects(id,user_id,original_name,size_bytes,sha256,verified_at)
                    VALUES({id},{owner},'forged.pdf',80,decode(repeat('00',32),'hex'),clock_timestamp())"
                )
                .insert()
                .await?;
                Ok::<_, laravel::Error>(())
            })
            .await
        };
        let rejected = attempt()
            .await
            .expect_err("registered ciphertext must not be cataloged before ingress");
        assert!(
            format!("{rejected:?}").contains("storage_objects_ordinary_transfer_fk"),
            "unexpected database error: {rejected:?}"
        );
        let patched = app
            .patch(&path)
            .acting_as(&user)
            .header("tus-resumable", "1.0.0")
            .header("upload-offset", "0")
            .header("content-type", "application/offset+octet-stream")
            .header(
                "roxifile-ciphertext-sha256",
                descriptor["expected_sha256"].as_str().unwrap(),
            )
            .header("roxifile-committed-sha256", protected_test_sha256(&[]))
            .header("upload-checksum", protected_patch_checksum(&bytes))
            .body(bytes.clone())
            .await;
        patched.assert_no_content();
        assert_eq!(patched.header("roxifile-protected-integrity"), Some("sha256-verified"));
        let rejected = attempt()
            .await
            .expect_err("verified local ciphertext is still not an ordinary object");
        assert!(
            format!("{rejected:?}").contains("storage_objects_ordinary_transfer_fk"),
            "unexpected database error: {rejected:?}"
        );
        for suffix in [
            "properties",
            "versions",
            "download",
            "preview",
            "preview-text",
            "download-status",
        ] {
            let url = format!("/files/{id}/{suffix}");
            app.get(&url).acting_as(&user).await.assert_not_found();
            app.get(&url).acting_as(&other).await.assert_not_found();
        }
        app.post(format!("/files/{id}/download-status"))
            .acting_as(&user)
            .await
            .assert_not_found();
        app.post(format!("/files/{id}/copy"))
            .acting_as(&user)
            .json(json!({"name":"copy.pdf"}))
            .await
            .assert_not_found();
        app.post(format!("/files/{id}/versions"))
            .acting_as(&user)
            .json(json!({"expected_version":1,"restore_version":1}))
            .await
            .assert_not_found();
        app.patch(format!("/files/{id}/metadata"))
            .acting_as(&user)
            .json(json!({"revision":"0","entries":[{"key":"project","value":"forged"}]}))
            .await
            .assert_not_found();
        for action in ["move", "copy", "trash", "restore"] {
            app.post("/files/bulk")
                .acting_as(&user)
                .json(json!({"action":action,"items":[{"kind":"file","id":id.to_string()}],"parent_id":null}))
                .await
                .assert_not_found();
        }
        app.post("/files/purge")
            .acting_as(&user)
            .json(json!({"confirmation":"PERMANENTLY_DELETE","items":[{"kind":"file","id":id.to_string()}]}))
            .await
            .assert_not_found();
        for url in [
            "/files/verified",
            "/files/verified?trash=1&trash_scope=all",
            "/files/verified?collection=favorites",
            "/files/verified?collection=recent",
        ] {
            app.get(url)
                .acting_as(&user)
                .await
                .assert_ok()
                .assert_json_count_at("data", 0);
        }
        let search = format!(
            "/search/results?{}",
            url::form_urlencoded::Serializer::new(String::new())
                .append_pair("spec", &json!({"kind":"file"}).to_string())
                .finish()
        );
        app.get(search)
            .acting_as(&user)
            .await
            .assert_ok()
            .assert_json_count_at("data", 0);
        assert_eq!(
            db::query!("SELECT count(*) FROM storage_objects WHERE user_id={owner}")
                .scalar::<i64>()
                .await?,
            Some(0)
        );
        assert_eq!(
            db::query!("SELECT count(*) FROM files WHERE user_id={owner}")
                .scalar::<i64>()
                .await?,
            Some(0)
        );
        assert_eq!(
            db::query!("SELECT count(*) FROM storage_object_deletion_requests WHERE user_id={owner}")
                .scalar::<i64>()
                .await?,
            Some(0)
        );
        assert_eq!(durable::tus_info(owner, public).await?.offset.get(), 80);
        let spool_key = db::query!("SELECT spool_key::text FROM upload_transfers WHERE id={id}")
            .scalar::<String>()
            .await?
            .unwrap();
        assert_eq!(
            std::fs::read(std::path::Path::new(&spool.path).join(format!("{spool_key}.data")))?,
            bytes
        );
        app.delete(&path)
            .acting_as(&user)
            .header("tus-resumable", "1.0.0")
            .await
            .assert_no_content();
        assert_eq!(spool.open()?.retire_spools().await?.cleaned, 1);
    }
    Ok(())
}

/// The reverse direction is fenced too: a parent referenced by an ordinary
/// object cannot subsequently be registered as protected. The synthetic
/// ordinary object deliberately has no file or publication, to isolate the FK.
#[laravel::test(app = tus_app::protected_header_app)]
async fn ordinary_catalog_reference_blocks_late_protected_registration(app: Application) -> laravel::Result<()> {
    use ::base64::{Engine as _, engine::general_purpose::STANDARD};
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id)?;
    let session = protected_session(&user, 19933).await?;
    let created = app
        .post("/tus")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", "80")
        .await;
    created.assert_created();
    let path = created.header("location").unwrap();
    let id = durable::tus_info(owner, path.rsplit('/').next().unwrap())
        .await?
        .id
        .get();
    db::query!(
        "INSERT INTO storage_objects(id,user_id,original_name,size_bytes,sha256,verified_at)
        VALUES({id},{owner},'ordinary.bin',80,decode(repeat('00',32),'hex'),clock_timestamp())"
    )
    .insert()
    .await?;
    let descriptor = protected_descriptor(session, 0);
    let header = STANDARD.decode(descriptor["encryption_header"].as_str().unwrap())?;
    let rejected=db::transaction(async |_| {
        db::query!("UPDATE upload_transfers SET protected_header={header},expected_ciphertext_sha256=decode(repeat('ab',32),'hex'),
            protected_filename='opaque_fixture' WHERE id={id} AND user_id={owner}").update().await?;
        Ok::<_,laravel::Error>(())
    }).await.expect_err("referenced transfer cannot become protected");
    assert!(
        format!("{rejected:?}").contains("storage_objects_ordinary_transfer_fk"),
        "unexpected database error: {rejected:?}"
    );
    assert_eq!(
        db::query!("SELECT ordinary_catalog_eligible FROM upload_transfers WHERE id={id}")
            .scalar::<bool>()
            .await?,
        Some(true)
    );
    assert_eq!(
        db::query!("SELECT count(*) FROM storage_objects WHERE id={id} AND user_id={owner}")
            .scalar::<i64>()
            .await?,
        Some(1)
    );
    Ok(())
}

#[laravel::test(app = tus_app::protected_header_app)]
async fn durable_storage_quota_rejects_growth_and_releases_only_settled_reservations(
    app: Application,
) -> laravel::Result<()> {
    use app::domains::telegram::registry::{self, ConnectionKind};
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id)?;
    let other = User::factory().create().await?;
    let ordinary = registry::create(owner, ConnectionKind::Personal).await?;
    db::query!("UPDATE telegram_sessions SET state='authorized',telegram_account_id=19934,verified_home_dc=2,encrypted_snapshot='ordinary-test-only' WHERE id={ordinary}").update().await?;
    let protected = protected_session(&user, 19935).await?;
    db::query!("INSERT INTO storage_quota_limits(user_id,limit_bytes) VALUES({owner},100)")
        .insert()
        .await?;
    let usage = |_| app.get("/files/quota").acting_as(&user);
    app.get("/files/quota")
        .header("Accept", "application/json")
        .await
        .assert_status(401);
    usage(())
        .await
        .assert_ok()
        .assert_json_path("limit_bytes", "100")
        .assert_json_path("charged_bytes", "0");
    let plain = |size: u64| {
        app.post("/tus")
            .acting_as(&user)
            .header("tus-resumable", "1.0.0")
            .header("upload-length", size.to_string())
            .header("roxifile-telegram-session", ordinary.to_string())
    };
    let first = plain(20).await;
    first.assert_created();
    let first_path = first.header("location").unwrap().to_owned();
    let body = protected_descriptor(protected, 0); // 80 ciphertext bytes
    let register = || {
        app.post("/tus/register")
            .acting_as(&user)
            .header("tus-resumable", "1.0.0")
            .json(&body)
    };
    let second = register().await;
    second.assert_created();
    let second_path = second.header("location").unwrap().to_owned();
    let full = usage(()).await;
    full.assert_ok()
        .assert_json_path("charged_bytes", "100")
        .assert_json_path("remaining_bytes", "0")
        .assert_json_path("reserved_bytes", "100")
        .assert_json_path("verified_bytes", "0");
    assert_eq!(full.header("cache-control"), Some("private, no-store"));
    plain(1).await.assert_status(507);
    register().await.assert_status(507);
    app.get("/files/quota?user_id=".to_owned() + &owner.to_string())
        .acting_as(&other)
        .await
        .assert_ok()
        .assert_json_path("charged_bytes", "0");
    assert_eq!(
        db::query!("SELECT count(*) FROM upload_transfers WHERE user_id={owner}")
            .scalar::<i64>()
            .await?,
        Some(2)
    );
    assert_eq!(
        db::query!("SELECT count(*) FROM telegram_upload_bindings WHERE user_id={owner}")
            .scalar::<i64>()
            .await?,
        Some(2)
    );
    let spool = app.config().section::<SpoolStorage>().open()?;
    assert_eq!(spool.audit_budget(owner).await?.owner_reserved_bytes, "100");
    app.delete(&second_path)
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .await
        .assert_no_content();
    usage(()).await.assert_json_path("charged_bytes", "100");
    plain(1).await.assert_status(507);
    assert_eq!(spool.retire_spools().await?.cleaned, 1);
    usage(())
        .await
        .assert_json_path("charged_bytes", "20")
        .assert_json_path("remaining_bytes", "80");
    assert_eq!(spool.audit_budget(owner).await?.owner_reserved_bytes, "20");
    let third = plain(80).await;
    third.assert_created();
    usage(()).await.assert_json_path("charged_bytes", "100");
    app.delete(&first_path)
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .await
        .assert_no_content();
    assert_eq!(spool.retire_spools().await?.cleaned, 1);
    usage(()).await.assert_json_path("charged_bytes", "80");
    assert_eq!(spool.audit_budget(owner).await?.owner_reserved_bytes, "80");
    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn repeated_scheduler_ticks_queue_one_pending_maintenance_job(app: Application) -> laravel::Result<()> {
    use app::jobs::{TransferMaintenance, dispatch_maintenance};
    let queue = laravel::queue::fake();
    let config = app.config().section::<SpoolStorage>();
    dispatch_maintenance(config, true).await?;
    dispatch_maintenance(config, true).await?;
    queue.assert_pushed_times::<TransferMaintenance>(1);
    Ok(())
}
