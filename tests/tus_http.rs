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
