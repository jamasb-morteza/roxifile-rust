use app::models::User;
use app::observability::{cache, metrics};
use laravel::{db, testing::prelude::*};
use serde_json::json;

#[laravel::test]
async fn read_through_metadata_caching_hits_invalidates_and_isolates_by_owner(app: Application) -> laravel::Result<()> {
    cache::reset_metrics();

    let alice = User::factory().create().await?;
    let bob = User::factory().create().await?;

    // 1. Tags read-through + mutation invalidation + owner isolation
    let created = app
        .post("/tags")
        .acting_as(&alice)
        .json(json!({ "name": "Invoices", "category": "finance" }))
        .await;
    created.assert_status(201);
    let tag_id = created.json()["id"].as_str().expect("tag id").to_owned();

    let before_tags = cache::snapshot();
    let first_tags = app.get("/tags").acting_as(&alice).await;
    first_tags.assert_ok();
    assert_eq!(first_tags.json()["data"].as_array().map(Vec::len), Some(1));
    let after_miss = cache::snapshot();
    assert_eq!(after_miss.misses, before_tags.misses + 1);

    let second_tags = app.get("/tags").acting_as(&alice).await;
    second_tags.assert_ok();
    assert_eq!(second_tags.json()["data"][0]["name"].as_str(), Some("Invoices"));
    let after_hit = cache::snapshot();
    assert_eq!(after_hit.hits, after_miss.hits + 1);

    // Bob's namespace is isolated from Alice's cached entry.
    let bob_tags = app.get("/tags").acting_as(&bob).await;
    bob_tags.assert_ok();
    assert_eq!(bob_tags.json()["data"].as_array().map(Vec::len), Some(0));

    let upd = app
        .patch(format!("/tags/{tag_id}"))
        .acting_as(&alice)
        .json(json!({ "name": "Taxes" }))
        .await;
    upd.assert_ok();
    let after_inv = cache::snapshot();
    assert!(after_inv.invalidations > after_hit.invalidations);

    let reloaded_tags = app.get("/tags").acting_as(&alice).await;
    reloaded_tags.assert_ok();
    assert_eq!(reloaded_tags.json()["data"][0]["name"].as_str(), Some("Taxes"));

    // 2. Saved searches read-through + delete invalidation
    let saved_post = app
        .post("/search/saved")
        .acting_as(&alice)
        .json(json!({
            "name": "Large PDFs",
            "kind": "search",
            "definition": "{\"version\":1,\"q\":\"invoice\",\"kind\":\"file\"}"
        }))
        .await;
    saved_post.assert_ok();

    let s1 = app.get("/search/saved").acting_as(&alice).await;
    s1.assert_ok();
    assert_eq!(s1.json().as_array().map(Vec::len), Some(1));
    let saved_id = s1.json()[0]["id"].as_str().expect("saved search id").to_owned();
    let hits_before_saved = cache::snapshot().hits;
    let s2 = app.get("/search/saved").acting_as(&alice).await;
    s2.assert_ok();
    assert_eq!(cache::snapshot().hits, hits_before_saved + 1);

    app.delete(format!("/search/saved/{saved_id}"))
        .acting_as(&alice)
        .await
        .assert_ok();
    let s3 = app.get("/search/saved").acting_as(&alice).await;
    s3.assert_ok();
    assert_eq!(s3.json().as_array().map(Vec::len), Some(0));

    // 3. Media chats & music listening stats read-through + invalidation
    let chat = app
        .post("/media/chats")
        .acting_as(&alice)
        .json(json!({
            "peer_kind": "channel",
            "external_chat_id": "audio-chan-1",
            "title": "Lossless Vault"
        }))
        .await;
    chat.assert_created();

    let mc1 = app.get("/media/chats").acting_as(&alice).await;
    mc1.assert_ok();
    assert_eq!(mc1.json()["data"].as_array().map(Vec::len), Some(1));
    let hits_before_chats = cache::snapshot().hits;
    let mc2 = app.get("/media/chats").acting_as(&alice).await;
    mc2.assert_ok();
    assert_eq!(cache::snapshot().hits, hits_before_chats + 1);

    let ms1 = app.get("/media/stats").acting_as(&alice).await;
    ms1.assert_ok();
    let hits_before_stats = cache::snapshot().hits;
    let ms2 = app.get("/media/stats").acting_as(&alice).await;
    ms2.assert_ok();
    assert_eq!(cache::snapshot().hits, hits_before_stats + 1);

    // 4. Storage capabilities read-through + S3 mutation invalidation
    let caps1 = app.get("/storage-network/capabilities").acting_as(&alice).await;
    caps1.assert_ok();
    assert_eq!(caps1.json()["s3_connections"].as_array().map(Vec::len), Some(0));
    let hits_before_caps = cache::snapshot().hits;
    let caps2 = app.get("/storage-network/capabilities").acting_as(&alice).await;
    caps2.assert_ok();
    assert_eq!(cache::snapshot().hits, hits_before_caps + 1);

    let s3_create = app
        .post("/storage-network/s3")
        .acting_as(&alice)
        .json(json!({
            "label": "Archive Bucket",
            "endpoint_url": "https://s3.example.com",
            "region": "us-east-1",
            "bucket": "roxi-archive",
            "key_prefix": "roxi",
            "access_key_id": "AKIAEXAMPLE",
            "secret_access_key": "secret-value-example",
            "path_style": true
        }))
        .await;
    s3_create.assert_created();

    let caps3 = app.get("/storage-network/capabilities").acting_as(&alice).await;
    caps3.assert_ok();
    assert_eq!(caps3.json()["s3_connections"].as_array().map(Vec::len), Some(1));

    // 5. Loader failure propagates cleanly without polluting cache hits
    let fail_res: laravel::Result<Vec<String>> =
        cache::get_or_load("roxi:v1:fail:test", cache::metadata_ttl(), || async {
            Err(laravel::abort_with(503, "Downstream unavailable"))
        })
        .await;
    assert!(fail_res.is_err());

    Ok(())
}

#[laravel::test]
async fn admin_prometheus_metrics_and_overview_expose_live_counters_and_enforce_auth(
    app: Application,
) -> laravel::Result<()> {
    cache::reset_metrics();
    metrics::reset_metrics();

    let admin = User::factory().create().await?;
    let unverified_admin = User::factory().unverified().create().await?;
    let ordinary = User::factory().create().await?;

    let admin_id = i64::try_from(admin.id)?;
    let unverified_id = i64::try_from(unverified_admin.id)?;
    db::query!("INSERT INTO account_administrators(user_id) VALUES ({admin_id}), ({unverified_id})")
        .insert()
        .await?;

    app.get("/admin/metrics").await.assert_status(401);
    app.get("/admin/metrics").acting_as(&ordinary).await.assert_status(403);
    app.get("/admin/metrics")
        .acting_as(&unverified_admin)
        .await
        .assert_status(403);

    metrics::record_upload_part(524_288, 18, true);
    metrics::record_upload_part(524_288, 30, false);
    metrics::record_download_chunk(262_144, 12, true);
    metrics::record_retry_scheduled();
    metrics::record_flood_wait(15);

    let overview = app
        .get("/admin/overview")
        .acting_as(&admin)
        .header("x-request-id", "obs-slice-e-01")
        .await;
    overview.assert_ok();
    assert_eq!(overview.header("x-request-id"), Some("obs-slice-e-01"));
    let body = overview.json();
    assert_eq!(body["transfer_upload_bytes_total"].as_u64(), Some(524_288));
    assert_eq!(body["transfer_upload_part_rpcs_total"].as_u64(), Some(2));
    assert_eq!(body["transfer_upload_part_failures_total"].as_u64(), Some(1));
    assert_eq!(body["transfer_download_bytes_total"].as_u64(), Some(262_144));
    assert_eq!(body["transfer_download_chunks_total"].as_u64(), Some(1));
    assert_eq!(body["transfer_retries_scheduled_total"].as_u64(), Some(1));
    assert_eq!(body["telegram_flood_waits_total"].as_u64(), Some(1));
    assert_eq!(body["telegram_flood_wait_seconds_total"].as_u64(), Some(15));
    assert!(body["cache_hits"].as_u64().is_some());
    assert!(body["cache_misses"].as_u64().is_some());
    assert!(body["process_rss_bytes"].as_u64().is_some());
    assert!(body["process_open_fds"].as_u64().is_some());
    assert!(body["opentelemetry_compiled"].as_bool().is_some());
    assert!(body["opentelemetry_configured"].as_bool().is_some());

    let metrics_resp = app
        .get("/admin/metrics")
        .acting_as(&admin)
        .header("x-request-id", "prom-slice-e-01")
        .await;
    metrics_resp.assert_ok();
    assert_eq!(metrics_resp.header("x-request-id"), Some("prom-slice-e-01"));
    assert_eq!(
        metrics_resp.header("content-type"),
        Some("text/plain; version=0.0.4; charset=utf-8")
    );
    let prom = metrics_resp.text();
    assert!(prom.contains("roxifile_db_up 1"));
    assert!(prom.contains("roxifile_transfer_upload_bytes_total 524288"));
    assert!(prom.contains("roxifile_transfer_upload_part_rpcs_total 2"));
    assert!(prom.contains("roxifile_transfer_upload_part_failures_total 1"));
    assert!(prom.contains("roxifile_transfer_download_bytes_total 262144"));
    assert!(prom.contains("roxifile_transfer_retries_scheduled_total 1"));
    assert!(prom.contains("roxifile_telegram_flood_waits_total 1"));
    assert!(prom.contains("roxifile_telegram_flood_wait_seconds_total 15"));
    assert!(prom.contains("roxifile_opentelemetry_compiled "));

    Ok(())
}
