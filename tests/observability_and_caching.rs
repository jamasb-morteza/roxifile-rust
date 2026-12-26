use app::models::User;
use app::observability::{cache, correlation, metrics, reverb};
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

async fn seed_verified_file(owner: i64, dir_id: Option<i64>, name: &str, seq: i64) -> laravel::Result<i64> {
    let session = match db::query!(
        "SELECT id FROM telegram_sessions WHERE user_id = {owner} AND telegram_account_id = {owner} LIMIT 1"
    )
    .scalar::<i64>()
    .await?
    {
        Some(id) => id,
        None => db::query!(
            "INSERT INTO telegram_sessions(user_id,kind,state,telegram_account_id,encrypted_snapshot)
             VALUES({owner},'personal','authorized',{owner},'synthetic')
             RETURNING id"
        )
        .insert_returning()
        .await?
        .unwrap()
        .try_get::<i64>("id")?,
    };

    let pub_key = format!("obs-cat-{owner}-{seq}");
    let transfer = db::query!(
        "INSERT INTO upload_transfers(user_id,total_bytes,ingress_bytes,confirmed_bytes,part_size,part_count,window_width,state,publication_key,destination_key,source_digest,verified_digest,verified_bytes,destination_verified_at,file_identifier)
         VALUES({owner},256,256,256,256,1,1,'completed',{pub_key},'synthetic',decode(repeat('11',32),'hex'),decode(repeat('11',32),'hex'),256,clock_timestamp(),'synthetic')
         RETURNING id"
    )
    .insert_returning()
    .await?
    .unwrap()
    .try_get::<i64>("id")?;

    db::query!(
        "INSERT INTO telegram_upload_bindings(transfer_id,user_id,session_id,account_id,dc_id)
         VALUES({transfer},{owner},{session},{owner},2)"
    )
    .insert()
    .await?;

    db::query!(
        "INSERT INTO storage_objects(id,user_id,original_name,size_bytes,sha256,verified_at,mime_type)
         SELECT id,user_id,{name},total_bytes,verified_digest,destination_verified_at,'text/plain'
         FROM upload_transfers WHERE id={transfer}"
    )
    .insert()
    .await?;

    let file_id = db::query!(
        "INSERT INTO files(user_id,object_id,directory_id,name)
         VALUES({owner},{transfer},{dir_id},{name})
         RETURNING id"
    )
    .insert_returning()
    .await?
    .unwrap()
    .try_get::<i64>("id")?;

    Ok(file_id)
}

#[laravel::test]
async fn catalog_pagination_and_revision_based_caching_invalidate_and_isolate(app: Application) -> laravel::Result<()> {
    cache::reset_metrics();

    let alice = User::factory().create().await?;
    let bob = User::factory().create().await?;
    let alice_id = i64::try_from(alice.id)?;

    let f1 = seed_verified_file(alice_id, None, "Alpha.txt", 1).await?;
    let _f2 = seed_verified_file(alice_id, None, "Beta.txt", 2).await?;
    let f3 = seed_verified_file(alice_id, None, "Gamma.txt", 3).await?;

    let d1 = app
        .post("/directories")
        .acting_as(&alice)
        .json(json!({ "name": "Projects" }))
        .await;
    d1.assert_created();
    let d1_id = d1.json()["id"].as_str().unwrap().to_owned();
    app.post("/directories")
        .acting_as(&alice)
        .json(json!({ "name": "Archive" }))
        .await
        .assert_created();
    app.post("/directories")
        .acting_as(&alice)
        .json(json!({ "name": "Notes" }))
        .await
        .assert_created();
    let child = app
        .post("/directories")
        .acting_as(&alice)
        .json(json!({ "name": "Q4", "parent_id": d1_id }))
        .await;
    child.assert_created();
    let child_id = child.json()["id"].as_str().unwrap().to_owned();

    // Invalid pagination bounds & before+page conflict fail closed with 400.
    app.get("/files/verified?per_page=0")
        .acting_as(&alice)
        .await
        .assert_status(400);
    app.get("/files/verified?per_page=201")
        .acting_as(&alice)
        .await
        .assert_status(400);
    app.get("/files/verified?page=0")
        .acting_as(&alice)
        .await
        .assert_status(400);
    app.get("/files/verified?before=10&page=2")
        .acting_as(&alice)
        .await
        .assert_status(400);

    // Page & per_page pagination on files & directories.
    let fp1 = app.get("/files/verified?per_page=2&page=1").acting_as(&alice).await;
    fp1.assert_ok();
    assert_eq!(fp1.json()["data"].as_array().map(Vec::len), Some(2));
    assert_eq!(fp1.json()["total"].as_i64(), Some(3));
    assert_eq!(fp1.json()["page"].as_i64(), Some(1));
    assert_eq!(fp1.json()["per_page"].as_i64(), Some(2));
    assert_eq!(fp1.json()["data"][0]["name"].as_str(), Some("Gamma.txt"));

    let fp2 = app.get("/files/verified?per_page=2&page=2").acting_as(&alice).await;
    fp2.assert_ok();
    assert_eq!(fp2.json()["data"].as_array().map(Vec::len), Some(1));
    assert_eq!(fp2.json()["total"].as_i64(), Some(3));
    assert_eq!(fp2.json()["page"].as_i64(), Some(2));
    assert!(fp2.json()["next_cursor"].is_null());
    assert_eq!(fp2.json()["data"][0]["name"].as_str(), Some("Alpha.txt"));

    let dp2 = app.get("/directories?per_page=2&page=2").acting_as(&alice).await;
    dp2.assert_ok();
    assert_eq!(dp2.json()["data"].as_array().map(Vec::len), Some(1));
    assert_eq!(dp2.json()["total"].as_i64(), Some(3));
    assert_eq!(dp2.json()["page"].as_i64(), Some(2));

    // Read-through hits for files, directories, breadcrumbs, properties, and quota.
    let hits_before_files = cache::snapshot().hits;
    app.get("/files/verified?per_page=2&page=2")
        .acting_as(&alice)
        .await
        .assert_ok();
    assert_eq!(cache::snapshot().hits, hits_before_files + 1);

    let hits_before_dirs = cache::snapshot().hits;
    app.get("/directories?per_page=2&page=2")
        .acting_as(&alice)
        .await
        .assert_ok();
    assert_eq!(cache::snapshot().hits, hits_before_dirs + 1);

    let bc1 = app
        .get(format!("/directories/{child_id}/breadcrumbs"))
        .acting_as(&alice)
        .await;
    bc1.assert_ok();
    let hits_before_bc = cache::snapshot().hits;
    app.get(format!("/directories/{child_id}/breadcrumbs"))
        .acting_as(&alice)
        .await
        .assert_ok();
    assert_eq!(cache::snapshot().hits, hits_before_bc + 1);

    let prop1 = app.get(format!("/files/{f3}/properties")).acting_as(&alice).await;
    prop1.assert_ok();
    let hits_before_prop = cache::snapshot().hits;
    app.get(format!("/files/{f3}/properties"))
        .acting_as(&alice)
        .await
        .assert_ok();
    assert_eq!(cache::snapshot().hits, hits_before_prop + 1);

    let q1 = app.get("/files/quota").acting_as(&alice).await;
    q1.assert_ok();
    assert_eq!(q1.json()["logical_file_count"].as_str(), Some("3"));
    let hits_before_q = cache::snapshot().hits;
    app.get("/files/quota").acting_as(&alice).await.assert_ok();
    assert_eq!(cache::snapshot().hits, hits_before_q + 1);

    // Owner mutation bumps catalog epoch and invalidates cached listing/properties.
    let inv_before = cache::snapshot().invalidations;
    app.patch(format!("/files/{f3}"))
        .acting_as(&alice)
        .json(json!({ "action": "rename", "name": "GammaRenamed.txt" }))
        .await
        .assert_status(204);
    assert!(cache::snapshot().invalidations > inv_before);

    let prop_after = app.get(format!("/files/{f3}/properties")).acting_as(&alice).await;
    prop_after.assert_ok();
    assert_eq!(prop_after.json()["name"].as_str(), Some("GammaRenamed.txt"));

    // Direct SQL mutation changes fingerprint so stale cache entries are never served.
    db::query!("UPDATE files SET name = 'DirectSql.txt' WHERE id = {f1} AND user_id = {alice_id}")
        .update()
        .await?;
    let fp2_after_sql = app.get("/files/verified?per_page=2&page=2").acting_as(&alice).await;
    fp2_after_sql.assert_ok();
    assert_eq!(fp2_after_sql.json()["data"][0]["name"].as_str(), Some("DirectSql.txt"));

    // Cross-owner isolation: Bob's listing & quota never hit Alice's cache keys.
    let bob_files = app.get("/files/verified?per_page=2&page=1").acting_as(&bob).await;
    bob_files.assert_ok();
    assert_eq!(bob_files.json()["total"].as_i64(), Some(0));
    let bob_quota = app.get("/files/quota").acting_as(&bob).await;
    bob_quota.assert_ok();
    assert_eq!(bob_quota.json()["logical_file_count"].as_str(), Some("0"));

    Ok(())
}

#[laravel::test]
async fn admin_dashboard_statistics_cache_hits_invalidates_and_exposes_budgets(
    app: Application,
) -> laravel::Result<()> {
    cache::reset_metrics();

    let admin = User::factory().create().await?;
    let ordinary = User::factory().create().await?;
    let admin_id = i64::try_from(admin.id)?;
    db::query!("INSERT INTO account_administrators(user_id) VALUES ({admin_id})")
        .insert()
        .await?;

    // Auth check stays uncached and fails closed for ordinary users.
    app.get("/admin/overview").acting_as(&ordinary).await.assert_status(403);

    let first = app.get("/admin/overview").acting_as(&admin).await;
    first.assert_ok();
    let hits_after_first = cache::snapshot().hits;
    let first_json = first.json();
    assert_eq!(first_json["users_suspended"].as_i64(), Some(0));
    assert_eq!(
        first_json["resource_budgets"]["checks"].as_array().map(Vec::len),
        Some(9)
    );
    assert_eq!(first_json["resource_budgets"]["any_exceeded"].as_bool(), Some(false));

    let second = app.get("/admin/overview").acting_as(&admin).await;
    second.assert_ok();
    assert_eq!(cache::snapshot().hits, hits_after_first + 1);

    let metrics_res = app.get("/admin/metrics").acting_as(&admin).await;
    metrics_res.assert_ok();
    let body = metrics_res.text();
    assert!(body.contains("roxifile_budget_limit{resource=\"active_transfers\"}"));
    assert!(body.contains("roxifile_cache_oversized_skips_total"));
    assert!(body.contains("roxifile_db_deadlock_retries_total"));

    // Suspending an ordinary user invalidates dashboard stats and reflects immediately.
    let inv_before = cache::snapshot().invalidations;
    app.patch(format!("/admin/users/{}/suspension", ordinary.id))
        .acting_as(&admin)
        .json(json!({ "suspend": true, "reason": "cache invalidation check", "password": "password" }))
        .await
        .assert_ok();
    assert!(cache::snapshot().invalidations > inv_before);

    let after_suspend = app.get("/admin/overview").acting_as(&admin).await;
    after_suspend.assert_ok();
    assert_eq!(after_suspend.json()["users_suspended"].as_i64(), Some(1));

    Ok(())
}

#[laravel::test]
async fn cache_capacity_guard_skips_oversized_payloads(_app: Application) -> laravel::Result<()> {
    cache::reset_metrics();

    let skips_before = cache::snapshot().oversized_skips;
    let mut loader_calls = 0_u64;

    for _ in 0..2 {
        let value = cache::get_or_load_bounded(
            "roxi:v1:test:oversized-guard",
            laravel::time::ToSpan::seconds(30),
            32,
            || async {
                loader_calls += 1;
                Ok("payload-exceeding-thirty-two-bytes-serialized-limit".to_owned())
            },
        )
        .await?;
        assert_eq!(value, "payload-exceeding-thirty-two-bytes-serialized-limit");
    }

    assert_eq!(loader_calls, 2);
    assert_eq!(cache::snapshot().oversized_skips, skips_before + 2);
    Ok(())
}

#[laravel::test]
async fn reverb_connectivity_probe_and_error_classification_and_correlation_work(
    app: Application,
) -> laravel::Result<()> {
    correlation::reset_metrics();

    // 1. Reverb TCP probe against loopback listener vs closed port.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind ephemeral loopback port");
    let port = listener.local_addr().expect("local_addr").port();
    let accept_task = tokio::spawn(async move {
        let _ = listener.accept().await;
    });
    let (ok, latency) = reverb::probe_reverb_endpoint("127.0.0.1", port).await;
    assert!(ok, "Reverb probe should succeed against open TCP listener");
    assert!(latency.is_some());
    let _ = accept_task.await;

    let (closed_ok, closed_latency) = reverb::probe_reverb_endpoint("127.0.0.1", port).await;
    assert!(!closed_ok);
    assert!(closed_latency.is_none());

    // 2. Error classification maps HTTP status & domain errors cleanly with bounded labels.
    assert_eq!(correlation::classify_http_status(200), None);
    assert_eq!(
        correlation::classify_http_status(401),
        Some(correlation::ErrorClass::Auth)
    );
    assert_eq!(
        correlation::classify_http_status(422),
        Some(correlation::ErrorClass::Validation)
    );
    assert_eq!(
        correlation::classify_http_status(429),
        Some(correlation::ErrorClass::RateLimit)
    );
    assert_eq!(
        correlation::classify_http_status(507),
        Some(correlation::ErrorClass::Quota)
    );
    assert_eq!(
        correlation::classify_error(&laravel::abort_with(500, "SQLSTATE 40P01 deadlock detected")),
        correlation::ErrorClass::Database
    );
    assert_eq!(
        correlation::classify_error(&laravel::abort_with(502, "SOCKS proxy timed out")),
        correlation::ErrorClass::Network
    );

    // 3. Worker, transfer, and workflow identifiers/spans format cleanly without leaking secrets.
    let wid = correlation::worker_identifier("transfer@supervisor!", Some(7));
    assert!(wid.starts_with("transfersupervisor:pid"));
    assert!(wid.ends_with(":slot7"));
    let _ts = correlation::transfer_span(42, 9, &wid);
    let _ws = correlation::workflow_span("roxifile.catalog.copy.v1", "req-1", "req-1");
    let _wks = correlation::worker_span(&wid, Some(7));
    correlation::bind_transfer_context(42, &wid);
    correlation::bind_workflow_context("roxifile.catalog.copy.v1", "req-1", "req-1");

    // 4. HTTP error middleware & AdminOverview / Prometheus expose Reverb & classified error counts.
    let admin = User::factory().create().await?;
    let ordinary = User::factory().create().await?;
    let admin_id = i64::try_from(admin.id)?;
    db::query!("INSERT INTO account_administrators(user_id) VALUES ({admin_id})")
        .insert()
        .await?;

    app.get("/admin/overview").acting_as(&ordinary).await.assert_status(403);

    let overview = app.get("/admin/overview").acting_as(&admin).await;
    overview.assert_ok();
    let oj = overview.json();
    assert!(oj["reverb_configured"].is_boolean());
    assert!(oj["reverb_ok"].is_boolean());
    assert!(oj["error_counts_by_class"]["auth"].as_u64().unwrap_or(0) >= 1);

    let metrics_res = app.get("/admin/metrics").acting_as(&admin).await;
    metrics_res.assert_ok();
    let metrics_body = metrics_res.text();
    assert!(metrics_body.contains("roxifile_reverb_configured "));
    assert!(metrics_body.contains("roxifile_reverb_up "));
    assert!(metrics_body.contains("roxifile_errors_total{class=\"auth\"} "));

    Ok(())
}

#[laravel::test]
async fn native_atomic_epochs_and_locked_read_through_fail_open(_app: Application) -> laravel::Result<()> {
    use laravel::time::ToSpan;

    cache::reset_metrics();

    // 1. Atomic catalog_epoch increments via cache::increment_or_add and stays owner-isolated.
    assert_eq!(cache::catalog_epoch(701).await, 0);
    cache::bump_catalog_epoch(701).await;
    let e1 = cache::catalog_epoch(701).await;
    cache::bump_catalog_epoch(701).await;
    let e2 = cache::catalog_epoch(701).await;
    assert_eq!(e1, 1);
    assert_eq!(e2, 2);
    assert_eq!(cache::catalog_epoch(702).await, 0);

    // 2. Admin dashboard async epoch advances monotonically in both cache store and local counter.
    let admin_before = cache::admin_dashboard_epoch_async().await;
    let admin_after = cache::bump_admin_dashboard_epoch_async().await;
    assert!(admin_after > admin_before);
    assert!(cache::admin_dashboard_epoch_async().await >= admin_after);

    // 3. get_or_load_locked caches on first miss and serves subsequent hits without re-running loader.
    let key = "roxi:v1:test:locked-singleflight";
    let mut calls = 0_u32;
    let first: String = cache::get_or_load_locked(key, 30.seconds(), 5.seconds(), || async {
        calls += 1;
        Ok("computed-once".to_owned())
    })
    .await?;
    let second: String = cache::get_or_load_locked(key, 30.seconds(), 5.seconds(), || async {
        calls += 1;
        Ok("should-not-run".to_owned())
    })
    .await?;
    assert_eq!(first, "computed-once");
    assert_eq!(second, "computed-once");
    assert_eq!(calls, 1);

    // 4. When the underlying cache::lock is held past its wait budget, get_or_load_locked fails open
    // and still returns fresh data from the loader without returning 503.
    let busy_key = "roxi:v1:test:locked-busy-fail-open";
    let held = laravel::cache::lock(&format!("{busy_key}:lock"), 10.seconds())?;
    assert!(held.acquire().await?);
    let errors_before = cache::snapshot().errors;
    let fallback: String = cache::get_or_load_locked(busy_key, 30.seconds(), 5.seconds(), || async {
        Ok("fail-open-value".to_owned())
    })
    .await?;
    let _ = held.release().await;
    assert_eq!(fallback, "fail-open-value");
    assert!(cache::snapshot().errors > errors_before);

    Ok(())
}
