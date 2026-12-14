use app::config::ResourceBudgets;
use app::models::User;
use app::observability::{budgets, cache, db_retry};
use laravel::{db, testing::prelude::*};
use std::sync::atomic::{AtomicUsize, Ordering};

#[laravel::test]
async fn postgresql_deadlock_is_detected_and_recovered_by_bounded_retry(_app: Application) -> laravel::Result<()> {
    db_retry::reset_metrics();
    let owner = User::factory().create().await?;
    let owner_id = i64::try_from(owner.id)?;

    let dir_a = db::query!(
        "INSERT INTO directories(user_id, parent_id, name) VALUES ({owner_id}, NULL, 'Deadlock-A') RETURNING id"
    )
    .insert_returning()
    .await?
    .expect("dir_a")
    .try_get::<i64>("id")?;
    let dir_b = db::query!(
        "INSERT INTO directories(user_id, parent_id, name) VALUES ({owner_id}, NULL, 'Deadlock-B') RETURNING id"
    )
    .insert_returning()
    .await?
    .expect("dir_b")
    .try_get::<i64>("id")?;

    // 1. Genuine PostgreSQL SQLSTATE 40P01 deadlock triggers retry and commits cleanly on attempt 2.
    let attempts_40p01 = AtomicUsize::new(0);
    db_retry::retry_on_deadlock(4, || {
        let attempt = attempts_40p01.fetch_add(1, Ordering::SeqCst) + 1;
        async move {
            db::transaction(async |_| {
                if attempt == 1 {
                    db::query!("DO $$ BEGIN RAISE EXCEPTION 'deadlock detected' USING ERRCODE = '40P01'; END $$;")
                        .update()
                        .await?;
                }
                db::query!("UPDATE directories SET name = 'Deadlock-A-Updated' WHERE id = {dir_a}")
                    .update()
                    .await?;
                Ok::<_, laravel::Error>(())
            })
            .await
        }
    })
    .await?;
    assert_eq!(attempts_40p01.load(Ordering::SeqCst), 2);
    assert_eq!(db_retry::deadlock_retries_total(), 1);

    // 2. Genuine PostgreSQL SQLSTATE 40001 serialization conflict also recovers deterministically.
    let attempts_40001 = AtomicUsize::new(0);
    db_retry::retry_on_deadlock(4, || {
        let attempt = attempts_40001.fetch_add(1, Ordering::SeqCst) + 1;
        async move {
            db::transaction(async |_| {
                if attempt == 1 {
                    db::query!(
                        "DO $$ BEGIN RAISE EXCEPTION 'could not serialize access due to concurrent update' USING ERRCODE = '40001'; END $$;"
                    )
                    .update()
                    .await?;
                }
                db::query!("UPDATE directories SET name = 'Deadlock-B-Updated' WHERE id = {dir_b}")
                    .update()
                    .await?;
                Ok::<_, laravel::Error>(())
            })
            .await
        }
    })
    .await?;
    assert_eq!(attempts_40001.load(Ordering::SeqCst), 2);
    assert_eq!(db_retry::deadlock_retries_total(), 2);

    // 3. Non-retryable domain/validation error fails immediately without wasting retry budget.
    let non_retry_attempts = AtomicUsize::new(0);
    let err = db_retry::retry_on_deadlock::<(), _, _>(4, || {
        non_retry_attempts.fetch_add(1, Ordering::SeqCst);
        async move { Err(laravel::abort_with(422, "Invalid destination.")) }
    })
    .await
    .unwrap_err();
    assert_eq!(non_retry_attempts.load(Ordering::SeqCst), 1);
    assert_eq!(db_retry::deadlock_retries_total(), 2);
    assert!(err.to_string().contains("Invalid destination") || err.status() == 422);

    let name_a = db::query!("SELECT name FROM directories WHERE id = {dir_a}")
        .scalar::<String>()
        .await?;
    let name_b = db::query!("SELECT name FROM directories WHERE id = {dir_b}")
        .scalar::<String>()
        .await?;
    assert_eq!(name_a.as_deref(), Some("Deadlock-A-Updated"));
    assert_eq!(name_b.as_deref(), Some("Deadlock-B-Updated"));
    Ok(())
}

#[laravel::test]
async fn lost_invalidation_and_broadcast_events_recover_from_durable_state(app: Application) -> laravel::Result<()> {
    cache::reset_metrics();
    let owner = User::factory().create().await?;
    let owner_id = i64::try_from(owner.id)?;

    let session = db::query!(
        "INSERT INTO telegram_sessions(user_id,kind,state,telegram_account_id,encrypted_snapshot)
         VALUES({owner_id},'personal','authorized',{owner_id},'synthetic')
         RETURNING id"
    )
    .insert_returning()
    .await?
    .unwrap()
    .try_get::<i64>("id")?;

    let pub_key = format!("lost-evt-{owner_id}");
    let transfer_id = db::query!(
        "INSERT INTO upload_transfers(user_id,total_bytes,ingress_bytes,confirmed_bytes,part_size,part_count,window_width,state,publication_key,destination_key,source_digest,verified_digest,verified_bytes,destination_verified_at,file_identifier)
         VALUES({owner_id},256,256,256,256,1,1,'completed',{pub_key},'synthetic',decode(repeat('22',32),'hex'),decode(repeat('22',32),'hex'),256,clock_timestamp(),'synthetic')
         RETURNING id"
    )
    .insert_returning()
    .await?
    .unwrap()
    .try_get::<i64>("id")?;

    db::query!(
        "INSERT INTO telegram_upload_bindings(transfer_id,user_id,session_id,account_id,dc_id)
         VALUES({transfer_id},{owner_id},{session},{owner_id},2)"
    )
    .insert()
    .await?;

    db::query!(
        "INSERT INTO storage_objects(id,user_id,original_name,size_bytes,sha256,verified_at,mime_type)
         SELECT id,user_id,'BeforeLoss.txt',total_bytes,verified_digest,destination_verified_at,'text/plain'
         FROM upload_transfers WHERE id={transfer_id}"
    )
    .insert()
    .await?;

    let file_id = db::query!(
        "INSERT INTO files(user_id,object_id,directory_id,name)
         VALUES({owner_id},{transfer_id},NULL,'BeforeLoss.txt')
         RETURNING id"
    )
    .insert_returning()
    .await?
    .unwrap()
    .try_get::<i64>("id")?;

    // Warm files cache and prove read-through hit.
    app.get("/files/verified").acting_as(&owner).await.assert_ok();
    let hits_before = cache::snapshot().hits;
    app.get("/files/verified").acting_as(&owner).await.assert_ok();
    assert_eq!(cache::snapshot().hits, hits_before + 1);

    // Simulate lost cache-invalidation event (out-of-band DB commit without bump_catalog_epoch).
    db::query!(
        "UPDATE files SET name = 'RecoveredWithoutEvent.txt', updated_at = clock_timestamp() WHERE id = {file_id}"
    )
    .update()
    .await?;
    let after_lost_inv = app.get("/files/verified").acting_as(&owner).await;
    after_lost_inv.assert_ok();
    assert_eq!(
        after_lost_inv.json()["data"][0]["name"].as_str(),
        Some("RecoveredWithoutEvent.txt")
    );

    // Simulate lost transfer broadcast: direct durable row is immediately visible on /transfers/status.
    let active_key = format!("lost-bcast-{owner_id}");
    db::query!(
        "INSERT INTO upload_transfers(user_id,tus_enabled,tus_id,tus_metadata,tus_expires_at,total_bytes,ingress_bytes,confirmed_bytes,part_size,part_count,window_width,state,publication_key,destination_key,source_digest)
         VALUES({owner_id},true,gen_random_uuid(),'filename U3RyZWFtZWQuYmlu',clock_timestamp() + interval '1 hour',1024,512,512,512,2,2,'transferring',{active_key},'synthetic',decode(repeat('33',32),'hex'))"
    )
    .insert()
    .await?;
    let status = app.get("/transfers/status").acting_as(&owner).await;
    status.assert_ok().assert_json_count_at("uploads", 1);
    let body = status.json();
    let streamed = body["uploads"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"].as_str() == Some("Streamed.bin"))
        .expect("Streamed.bin upload present without broadcast");
    assert_eq!(streamed["confirmed_bytes"].as_str(), Some("512"));

    Ok(())
}

#[laravel::test]
async fn resource_budgets_enforce_in_flight_slots_and_detect_threshold_breaches(
    _app: Application,
) -> laravel::Result<()> {
    let base_parts = budgets::current_in_flight_parts();
    let g1 = budgets::try_acquire_in_flight_part(base_parts + 2);
    let g2 = budgets::try_acquire_in_flight_part(base_parts + 2);
    let g3 = budgets::try_acquire_in_flight_part(base_parts + 2);
    assert!(g1.is_some());
    assert!(g2.is_some());
    assert!(g3.is_none());
    assert_eq!(budgets::current_in_flight_parts(), base_parts + 2);

    drop(g1);
    assert_eq!(budgets::current_in_flight_parts(), base_parts + 1);
    let g4 = budgets::try_acquire_in_flight_part(base_parts + 2);
    assert!(g4.is_some());
    drop(g2);
    drop(g4);
    assert_eq!(budgets::current_in_flight_parts(), base_parts);

    let cfg = ResourceBudgets {
        max_active_transfers: 2,
        max_active_telegram_sessions: 3,
        max_in_flight_parts: 4,
        max_open_fds: 100,
        max_db_connections: 10,
        max_pending_jobs: 50,
        max_process_memory_bytes: 1024,
        max_cache_entries: 10,
        max_cache_value_bytes: 2048,
    };
    let report = budgets::evaluate_budgets(
        &cfg,
        budgets::ResourceBudgetObserved {
            active_transfers: 3,
            active_telegram_sessions: 2,
            in_flight_parts: 4,
            open_fds: Some(120),
            db_connections_in_use: Some(9),
            pending_jobs: 60,
            process_memory_bytes: Some(2048),
            spool_bytes: 512,
            spool_limit_bytes: 256,
            cache_entries: 11,
        },
    );
    assert!(report.any_exceeded);
    assert_eq!(report.checks.len(), 9);
    let exceeded: Vec<&str> = report
        .checks
        .iter()
        .filter(|c| c.exceeded)
        .map(|c| c.resource)
        .collect();
    assert_eq!(
        exceeded,
        vec![
            "active_transfers",
            "open_fds",
            "pending_jobs",
            "process_memory_bytes",
            "spool_bytes",
            "cache_entries",
        ]
    );
    Ok(())
}
