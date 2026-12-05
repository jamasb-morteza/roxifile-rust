use app::models::User;
use app::support::transfers::{ByteCount, FileSize, PartIndex, Sha256Digest, durable::*};
use laravel::db;
use laravel::testing::prelude::*;
use std::num::NonZeroU32;

fn bytes(n: u64) -> ByteCount {
    ByteCount::new(n).unwrap()
}
fn nz(n: u32) -> NonZeroU32 {
    NonZeroU32::new(n).unwrap()
}
fn digest(n: u8) -> Sha256Digest {
    Sha256Digest::from_bytes([n; 32])
}

async fn fixture(total: u64, width: u32) -> laravel::Result<(i64, UploadId, UploadLease)> {
    let user = User::factory().create().await?;
    let user_id = i64::try_from(user.id).unwrap();
    let id = create(user_id, FileSize::new(total)?, nz(4), nz(100), nz(width)).await?;
    let lease = acquire(user_id, id, "worker-a", 60).await?;
    bind_provider_upload(&lease, "temporary-upload-a").await?;
    Ok((user_id, id, lease))
}

#[laravel::test]
async fn durable_ack_prefix_survives_reload_and_duplicate_ack(_app: Application) -> laravel::Result<()> {
    let (user, id, lease) = fixture(9, 3).await?;
    commit_ingress(&lease, bytes(0), bytes(9)).await?;
    let a = claim(&lease, PartIndex::new(0), digest(0)).await?;
    let b = claim(&lease, PartIndex::new(1), digest(1)).await?;
    let c = claim(&lease, PartIndex::new(2), digest(2)).await?;
    assert_eq!(acknowledge(&lease, c).await?.confirmed, bytes(0));
    assert_eq!(acknowledge(&lease, b).await?.confirmed, bytes(0));
    assert_eq!(read_progress(user, id).await?.confirmed, bytes(0));
    assert!(mark_parts_ready(&lease).await.is_err());
    assert_eq!(acknowledge(&lease, a).await?.confirmed, bytes(9));
    assert_eq!(acknowledge(&lease, a).await?.confirmed, bytes(9));
    assert_eq!(read_progress(user, id).await?.confirmed, bytes(9));
    let key = id.get();
    assert_eq!(
        db::query!(
            "SELECT count(*) FROM upload_transfer_parts WHERE transfer_id={key} AND acknowledged_at IS NOT NULL"
        )
        .scalar::<i64>()
        .await?,
        Some(3)
    );
    mark_parts_ready(&lease).await?;
    assert_eq!(
        db::query!("SELECT state FROM upload_transfers WHERE id={key}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("ready_to_publish")
    );
    Ok(())
}

#[laravel::test]
async fn durable_ack_prefix_folds_previously_admitted_parts_after_window_shrinks(
    _app: Application,
) -> laravel::Result<()> {
    let (user, id, lease) = fixture(13, 4).await?;
    commit_ingress(&lease, bytes(0), bytes(13)).await?;
    let mut claims = Vec::new();
    for index in 0..4 {
        claims.push(claim(&lease, PartIndex::new(index), digest(index as u8)).await?);
    }
    for index in [3, 2, 1] {
        assert_eq!(acknowledge(&lease, claims[index]).await?.confirmed, bytes(0));
    }
    let key = id.get();
    db::query!("UPDATE upload_transfers SET window_width=1 WHERE id={key}")
        .update()
        .await?;
    assert_eq!(acknowledge(&lease, claims[0]).await?.confirmed, bytes(13));
    let before =
        db::query!("SELECT acknowledged_at::text FROM upload_transfer_parts WHERE transfer_id={key} AND part_index=0")
            .scalar::<String>()
            .await?;
    assert_eq!(acknowledge(&lease, claims[0]).await?.confirmed, bytes(13));
    assert_eq!(
        db::query!("SELECT acknowledged_at::text FROM upload_transfer_parts WHERE transfer_id={key} AND part_index=0")
            .scalar::<String>()
            .await?,
        before
    );
    assert_eq!(read_progress(user, id).await?.confirmed, bytes(13));
    mark_parts_ready(&lease).await?;
    Ok(())
}

#[laravel::test]
async fn durable_ready_rejects_missing_ack_despite_complete_cursor(_app: Application) -> laravel::Result<()> {
    let (_user, id, lease) = fixture(8, 2).await?;
    commit_ingress(&lease, bytes(0), bytes(8)).await?;
    for index in 0..2 {
        let c = claim(&lease, PartIndex::new(index), digest(index as u8)).await?;
        acknowledge(&lease, c).await?;
    }
    let key = id.get();
    // Simulate inconsistent durable evidence in this disposable fixture.
    db::query!("UPDATE upload_transfer_parts SET acknowledged_at=NULL WHERE transfer_id={key} AND part_index=1")
        .update()
        .await?;
    assert!(matches!(
        mark_parts_ready(&lease)
            .await
            .unwrap_err()
            .downcast_ref::<DurableError>(),
        Some(DurableError::CorruptCheckpoint)
    ));
    assert_eq!(
        db::query!("SELECT state FROM upload_transfers WHERE id={key}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("transferring")
    );
    Ok(())
}

#[laravel::test]
async fn durable_claims_reject_uncommitted_window_and_changed_digest(_app: Application) -> laravel::Result<()> {
    let (user, id, lease) = fixture(13, 2).await?;
    commit_ingress(&lease, bytes(0), bytes(7)).await?;
    assert!(commit_ingress(&lease, bytes(0), bytes(8)).await.is_err());
    assert!(commit_ingress(&lease, bytes(7), bytes(6)).await.is_err());
    assert!(commit_ingress(&lease, bytes(7), bytes(14)).await.is_err());
    assert!(claim(&lease, PartIndex::new(1), digest(1)).await.is_err());
    assert!(claim(&lease, PartIndex::new(2), digest(2)).await.is_err());
    let first = claim(&lease, PartIndex::new(0), digest(0)).await?;
    assert!(claim(&lease, PartIndex::new(0), digest(9)).await.is_err());
    let retry = claim(&lease, PartIndex::new(0), digest(0)).await?;
    assert_eq!(retry.attempt().get(), first.attempt().get() + 1);
    assert!(acknowledge(&lease, first).await.is_err());
    assert_eq!(read_progress(user, id).await?.confirmed, bytes(0));
    assert_eq!(acknowledge(&lease, retry).await?.confirmed, bytes(4));
    Ok(())
}

#[laravel::test]
async fn expired_lease_takeover_fences_old_worker_and_keeps_committed_ack(_app: Application) -> laravel::Result<()> {
    let (user, id, old) = fixture(12, 3).await?;
    commit_ingress(&old, bytes(0), bytes(12)).await?;
    let a = claim(&old, PartIndex::new(0), digest(0)).await?;
    let b = claim(&old, PartIndex::new(1), digest(1)).await?;
    acknowledge(&old, b).await?;
    assert!(acquire(user, id, "worker-b", 60).await.is_err());
    renew(&old, 60).await?;
    let key = id.get();
    db::query!("UPDATE upload_transfers SET lease_expires_at=clock_timestamp()-interval '1 second' WHERE id={key}")
        .update()
        .await?;
    assert!(renew(&old, 60).await.is_err());
    assert!(acknowledge(&old, a).await.is_err());
    let new = acquire(user, id, "worker-b", 60).await?;
    assert!(new.fence() > old.fence());
    assert_eq!(new.generation(), old.generation());
    assert!(acknowledge(&new, a).await.is_err());
    assert!(claim(&new, PartIndex::new(1), digest(1)).await.is_err());
    let retry = claim(&new, PartIndex::new(0), digest(0)).await?;
    assert!(retry.attempt() > a.attempt());
    assert_eq!(acknowledge(&new, retry).await?.confirmed, bytes(8));
    assert!(commit_ingress(&old, bytes(12), bytes(12)).await.is_err());
    Ok(())
}

#[laravel::test]
async fn durable_owner_scope_and_cancellation_are_fail_closed(_app: Application) -> laravel::Result<()> {
    let (user, id, lease) = fixture(4, 1).await?;
    let other = i64::try_from(User::factory().create().await?.id).unwrap();
    assert!(read_progress(other, id).await.is_err());
    assert!(acquire(other, id, "wrong-user", 60).await.is_err());
    assert!(request_cancellation(other, id).await.is_err());
    request_cancellation(user, id).await?;
    assert!(commit_ingress(&lease, bytes(0), bytes(4)).await.is_err());
    assert!(acquire(user, id, "worker-b", 60).await.is_err());
    let key = id.get();
    assert_eq!(
        db::query!("SELECT state FROM upload_transfers WHERE id={key}")
            .scalar::<String>()
            .await?
            .as_deref(),
        Some("cancellation_requested")
    );
    Ok(())
}

#[laravel::test]
async fn durable_schema_rejects_bad_checkpoints_and_unverified_completion(_app: Application) -> laravel::Result<()> {
    let (_, id, _) = fixture(4, 1).await?;
    let key = id.get();
    let invalid = db::query!("UPDATE upload_transfers SET ingress_bytes=5 WHERE id={key}")
        .update()
        .await
        .unwrap_err();
    assert!(db::is_check_violation(&invalid));
    let invalid = db::query!("UPDATE upload_transfers SET confirmed_bytes=4 WHERE id={key}")
        .update()
        .await
        .unwrap_err();
    assert!(db::is_check_violation(&invalid));
    let invalid =
        db::query!("UPDATE upload_transfers SET ingress_bytes=4,confirmed_bytes=4,state='completed' WHERE id={key}")
            .update()
            .await
            .unwrap_err();
    assert!(db::is_check_violation(&invalid));
    let invalid = db::query!("UPDATE upload_transfers SET spool_state='cleaned' WHERE id={key}")
        .update()
        .await
        .unwrap_err();
    assert!(db::is_check_violation(&invalid));
    Ok(())
}

#[laravel::test]
async fn retry_checkpoint_persists_and_blocks_early_acquisition(_app: Application) -> laravel::Result<()> {
    let (user, id, lease) = fixture(8, 2).await?;
    commit_ingress(&lease, bytes(0), bytes(8)).await?;
    schedule_retry(&lease, RetryClass::Network, 60).await?;
    assert!(acquire(user, id, "worker-b", 60).await.is_err());
    assert!(renew(&lease, 60).await.is_err());
    let key = id.get();
    let row = db::query!("SELECT retry_count,retry_class,state FROM upload_transfers WHERE id={key}")
        .select_one()
        .await?
        .unwrap();
    assert_eq!(row.try_get::<i32>("retry_count")?, 1);
    assert_eq!(row.try_get::<String>("retry_class")?, "network");
    assert_eq!(row.try_get::<String>("state")?, "retry_waiting");
    db::query!("UPDATE upload_transfers SET retry_at=clock_timestamp()-interval '1 second' WHERE id={key}")
        .update()
        .await?;
    let new = acquire(user, id, "worker-b", 60).await?;
    assert!(new.fence() > lease.fence());
    assert_eq!(read_progress(user, id).await?.ingress, bytes(8));
    Ok(())
}

#[laravel::test]
async fn persisted_part_geometry_cannot_change_even_before_first_claim(_app: Application) -> laravel::Result<()> {
    let (user, id, lease) = fixture(16, 2).await?;
    let key = id.get();
    // Both alternatives satisfy the old arithmetic CHECK constraint.
    assert!(
        db::query!("UPDATE upload_transfers SET part_size=8,part_count=2 WHERE id={key}")
            .update()
            .await
            .is_err()
    );
    assert!(
        db::query!("UPDATE upload_transfers SET total_bytes=12,part_count=3 WHERE id={key}")
            .update()
            .await
            .is_err()
    );
    commit_ingress(&lease, bytes(0), bytes(16)).await?;
    let part = claim(&lease, PartIndex::new(0), digest(1)).await?;
    acknowledge(&lease, part).await?;
    assert!(
        db::query!("UPDATE upload_transfers SET total_bytes=20,part_count=5 WHERE id={key}")
            .update()
            .await
            .is_err()
    );
    db::query!("UPDATE upload_transfers SET window_width=1 WHERE id={key}")
        .update()
        .await?;
    let row = db::query!("SELECT part_size,part_count,total_bytes,window_width FROM upload_transfers WHERE id={key}")
        .select_one()
        .await?
        .unwrap();
    assert_eq!(row.try_get::<i64>("part_size")?, 4);
    assert_eq!(row.try_get::<i64>("part_count")?, 4);
    assert_eq!(row.try_get::<i64>("total_bytes")?, 16);
    assert_eq!(row.try_get::<i32>("window_width")?, 1);
    let second = claim(&lease, PartIndex::new(1), digest(2)).await?;
    assert_eq!(acknowledge(&lease, second).await?.confirmed, bytes(8));
    assert_eq!(read_progress(user, id).await?.total, bytes(16));
    Ok(())
}

#[laravel::test]
async fn generation_restart_retains_source_and_rejects_old_claims(_app: Application) -> laravel::Result<()> {
    let (user, id, lease) = fixture(8, 2).await?;
    commit_ingress(&lease, bytes(0), bytes(8)).await?;
    bind_provider_upload(&lease, "temporary-upload-a").await?;
    assert!(bind_provider_upload(&lease, "temporary-upload-b").await.is_err());
    let old = claim(&lease, PartIndex::new(0), digest(1)).await?;
    acknowledge(&lease, old).await?;
    assert!(restart_generation(&lease, "temporary-upload-a").await.is_err());
    let new_generation = restart_generation(&lease, "temporary-upload-b").await?;
    let restored = UploadId::from_db(id.get())?;
    let p = read_progress(user, restored).await?;
    assert_eq!(p.generation, new_generation);
    assert_eq!(p.ingress, bytes(8));
    assert_eq!(p.confirmed, bytes(0));
    let new = acquire(user, restored, "worker-b", 60).await?;
    assert!(acknowledge(&lease, old).await.is_err());
    assert!(acknowledge(&new, old).await.is_err());
    assert!(restart_generation(&new, "temporary-upload-a").await.is_err());
    assert!(claim(&new, PartIndex::new(0), digest(2)).await.is_err());
    let next = claim(&new, PartIndex::new(0), digest(1)).await?;
    assert_eq!(next.generation(), new_generation);
    assert_eq!(acknowledge(&new, next).await?.confirmed, bytes(4));
    Ok(())
}

#[laravel::test]
async fn acknowledgements_are_bound_to_the_exact_transfer(_app: Application) -> laravel::Result<()> {
    let (_, _, a) = fixture(4, 1).await?;
    let (user, id, b) = fixture(4, 1).await?;
    commit_ingress(&a, bytes(0), bytes(4)).await?;
    commit_ingress(&b, bytes(0), bytes(4)).await?;
    let a_claim = claim(&a, PartIndex::new(0), digest(1)).await?;
    let b_claim = claim(&b, PartIndex::new(0), digest(1)).await?;
    assert_eq!(a_claim.attempt(), b_claim.attempt());
    assert!(acknowledge(&b, a_claim).await.is_err());
    assert_eq!(read_progress(user, id).await?.confirmed, bytes(0));
    assert_eq!(acknowledge(&b, b_claim).await?.confirmed, bytes(4));
    Ok(())
}

async fn ready_fixture() -> laravel::Result<(i64, UploadId, UploadLease)> {
    let (user, id, lease) = fixture(4, 1).await?;
    commit_ingress(&lease, bytes(0), bytes(4)).await?;
    let part = claim(&lease, PartIndex::new(0), digest(1)).await?;
    acknowledge(&lease, part).await?;
    mark_parts_ready(&lease).await?;
    Ok((user, id, lease))
}

fn evidence<'a>(file: &'a str, size: u64, hash: u8) -> DestinationEvidence<'a> {
    DestinationEvidence {
        publication_key: "intent-a",
        destination: "destination-a",
        file_identifier: file,
        size: FileSize::new(size).unwrap(),
        digest: digest(hash),
    }
}

#[laravel::test]
async fn publication_requires_bound_intent_and_matching_verified_evidence(_app: Application) -> laravel::Result<()> {
    let (user, id, lease) = ready_fixture().await?;
    assert!(commit_verification(&lease, evidence("file-a", 4, 1)).await.is_err());
    assert!(request_spool_cleanup(user, id).await.is_err());
    begin_publication(&lease, "intent-a", "destination-a", digest(1)).await?;
    assert!(
        begin_publication(&lease, "intent-b", "destination-a", digest(1))
            .await
            .is_err()
    );
    assert!(request_cancellation(user, id).await.is_err());
    assert!(
        observe_publication(&lease, "intent-a", "other-destination", "file-a")
            .await
            .is_err()
    );
    observe_publication(&lease, "intent-a", "destination-a", "file-a").await?;
    assert!(commit_verification(&lease, evidence("file-b", 4, 1)).await.is_err());
    assert!(commit_verification(&lease, evidence("file-a", 3, 1)).await.is_err());
    assert!(commit_verification(&lease, evidence("file-a", 4, 2)).await.is_err());
    assert_eq!(read_finalization(user, id).await?.state, "verifying");
    commit_verification(&lease, evidence("file-a", 4, 1)).await?;
    let snapshot = read_finalization(user, id).await?;
    assert_eq!(snapshot.state, "completed");
    assert_eq!(snapshot.file_identifier.as_deref(), Some("file-a"));
    assert_eq!(snapshot.source_digest, Some(digest(1)));
    assert_eq!(snapshot.spool_state, "retained");
    assert!(renew(&lease, 60).await.is_err());
    Ok(())
}

#[laravel::test]
async fn expired_publication_requires_reconciliation_and_preserves_intent(_app: Application) -> laravel::Result<()> {
    let (user, id, lease) = ready_fixture().await?;
    begin_publication(&lease, "intent-a", "destination-a", digest(1)).await?;
    let key = id.get();
    db::query!("UPDATE upload_transfers SET lease_expires_at=clock_timestamp()-interval '1 second' WHERE id={key}")
        .update()
        .await?;
    let recovered = acquire_finalization(user, id, "recovery", 60).await?;
    assert_eq!(read_finalization(user, id).await?.state, "needs_review");
    assert!(
        observe_publication(&lease, "intent-a", "destination-a", "file-a")
            .await
            .is_err()
    );
    assert!(
        begin_publication(&recovered, "intent-a", "destination-a", digest(1))
            .await
            .is_err()
    );
    assert!(reconcile_absent(&recovered, "intent-b", "destination-a").await.is_err());
    reconcile_absent(&recovered, "intent-a", "destination-a").await?;
    assert!(request_cancellation(user, id).await.is_err());
    assert!(
        begin_publication(&recovered, "intent-b", "destination-a", digest(1))
            .await
            .is_err()
    );
    assert!(
        begin_publication(&recovered, "intent-a", "destination-b", digest(1))
            .await
            .is_err()
    );
    begin_publication(&recovered, "intent-a", "destination-a", digest(1)).await?;
    observe_publication(&recovered, "intent-a", "destination-a", "file-a").await?;
    publication_uncertain(&recovered).await?;
    assert!(reconcile_absent(&recovered, "intent-a", "destination-a").await.is_err());
    assert!(
        observe_publication(&recovered, "intent-a", "destination-a", "file-b")
            .await
            .is_err()
    );
    observe_publication(&recovered, "intent-a", "destination-a", "file-a").await?;
    commit_verification(&recovered, evidence("file-a", 4, 1)).await?;
    Ok(())
}

#[laravel::test]
async fn cleanup_requires_settled_terminal_state_and_current_cleanup_lease(_app: Application) -> laravel::Result<()> {
    let (user, id, lease) = fixture(4, 1).await?;
    assert!(request_spool_cleanup(user, id).await.is_err());
    request_cancellation(user, id).await?;
    assert!(settle_cancellation(&lease).await.is_err());
    assert!(request_spool_cleanup(user, id).await.is_err());
    let settlement = acquire_finalization(user, id, "settler", 60).await?;
    settle_cancellation(&settlement).await?;
    assert_eq!(read_finalization(user, id).await?.state, "cancelled");
    request_spool_cleanup(user, id).await?;
    let cleanup = acquire_cleanup(user, id, "cleanup-a", 60).await?;
    assert!(record_spool_cleaned(&settlement).await.is_err());
    assert!(acquire_cleanup(user, id, "cleanup-b", 60).await.is_err());
    let key = id.get();
    db::query!("UPDATE upload_transfers SET lease_expires_at=clock_timestamp()-interval '1 second' WHERE id={key}")
        .update()
        .await?;
    let recovered = acquire_cleanup(user, id, "cleanup-b", 60).await?;
    assert!(record_spool_cleaned(&cleanup).await.is_err());
    assert_eq!(read_finalization(user, id).await?.spool_state, "cleanup_pending");
    record_spool_cleaned(&recovered).await?;
    assert_eq!(read_finalization(user, id).await?.spool_state, "cleaned");
    assert!(acquire_cleanup(user, id, "cleanup-c", 60).await.is_err());
    Ok(())
}

#[laravel::test]
async fn parts_cannot_be_claimed_before_provider_upload_is_bound(_app: Application) -> laravel::Result<()> {
    let user = i64::try_from(User::factory().create().await?.id).unwrap();
    let id = create(user, FileSize::new(4)?, nz(4), nz(10), nz(1)).await?;
    let lease = acquire(user, id, "worker", 60).await?;
    commit_ingress(&lease, bytes(0), bytes(4)).await?;
    assert!(claim(&lease, PartIndex::new(0), digest(1)).await.is_err());
    bind_provider_upload(&lease, "provider-a").await?;
    assert!(claim(&lease, PartIndex::new(0), digest(1)).await.is_ok());
    Ok(())
}

#[laravel::test]
async fn retry_budget_is_shared_across_classes_fences_and_generations(_app: Application) -> laravel::Result<()> {
    let (user, id, mut lease) = fixture(8, 2).await?;
    commit_ingress(&lease, bytes(0), bytes(8)).await?;
    let key = id.get();
    let a = claim(&lease, PartIndex::new(0), digest(1)).await?;
    acknowledge(&lease, a).await?;
    for class in [
        RetryClass::Authentication,
        RetryClass::InvalidSession,
        RetryClass::DcMigration,
        RetryClass::ExpiredMultipart,
        RetryClass::Disk,
    ] {
        assert!(schedule_retry(&lease, class, 5).await.is_err());
    }
    assert_eq!(
        db::query!("SELECT retry_count FROM upload_transfers WHERE id={key}")
            .scalar::<i32>()
            .await?,
        Some(0)
    );
    for (i, class) in [
        RetryClass::Network,
        RetryClass::Proxy,
        RetryClass::TemporaryProvider,
        RetryClass::RateLimited,
        RetryClass::Network,
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(schedule_retry(&lease, class, 5).await?, RetrySchedule::Scheduled);
        // The mixed rate-limited fourth retry remains five seconds; the
        // fifth normal retry uses the cumulative durable exponent.
        let expected = [5_i64, 10, 20, 5, 80][i];
        let seconds = db::query!(
            "SELECT round(extract(epoch FROM (retry_at-updated_at)))::bigint FROM upload_transfers WHERE id={key}"
        )
        .scalar::<i64>()
        .await?;
        let actual = seconds.unwrap();
        if class == RetryClass::RateLimited {
            assert_eq!(actual, expected);
        } else {
            assert!((expected..=expected + ((expected + 3) / 4)).contains(&actual));
        }

        assert!(schedule_retry(&lease, class, 5).await.is_err());
        assert!(acquire(user, id, "early", 60).await.is_err());
        assert_eq!(
            db::query!("SELECT retry_count FROM upload_transfers WHERE id={key}")
                .scalar::<i32>()
                .await?,
            Some((i + 1) as i32)
        );
        db::query!("UPDATE upload_transfers SET retry_at=clock_timestamp()-interval '1 second' WHERE id={key}")
            .update()
            .await?;
        lease = acquire(user, id, &format!("worker-{i}"), 60).await?;
        if i == 1 {
            restart_generation(&lease, "temporary-upload-budget-b").await?;
            lease = acquire(user, id, "generation-two", 60).await?;
            assert_eq!(
                db::query!("SELECT retry_count FROM upload_transfers WHERE id={key}")
                    .scalar::<i32>()
                    .await?,
                Some(2)
            );
            assert_eq!(read_progress(user, id).await?.generation.get(), 2);
            let fresh = claim(&lease, PartIndex::new(0), digest(1)).await?;
            acknowledge(&lease, fresh).await?;
        }
    }
    assert_eq!(
        schedule_retry(&lease, RetryClass::Proxy, 5).await?,
        RetrySchedule::Exhausted
    );
    assert!(schedule_retry(&lease, RetryClass::TemporaryProvider, 5).await.is_err());
    let row=db::query!("SELECT retry_count,retry_class,state,retry_at IS NULL AS no_retry,lease_owner IS NULL AS released FROM upload_transfers WHERE id={key}").select_one().await?.unwrap();
    assert_eq!(row.try_get::<i32>("retry_count")?, UPLOAD_RETRY_LIMIT);
    assert_eq!(row.try_get::<String>("retry_class")?, "proxy");
    assert_eq!(row.try_get::<String>("state")?, "paused");
    assert!(row.try_get::<bool>("no_retry")? && row.try_get::<bool>("released")?);
    assert_eq!(read_progress(user, id).await?.confirmed, bytes(4));
    assert!(acquire(user, id, "exhausted", 60).await.is_err());
    Ok(())
}

#[laravel::test]
async fn jitter_deadlines_are_spread_and_not_resampled_by_stale_workers(_app: Application) -> laravel::Result<()> {
    use std::collections::BTreeSet;
    let mut delays = BTreeSet::new();
    for _ in 0..12 {
        let (user, id, lease) = fixture(8, 2).await?;
        let key = id.get();
        assert_eq!(
            schedule_retry(&lease, RetryClass::Network, 60).await?,
            RetrySchedule::Scheduled
        );
        let row=db::query!("SELECT retry_at::text AS deadline,round(extract(epoch FROM (retry_at-updated_at))*1000)::bigint AS delay_ms FROM upload_transfers WHERE id={key}").select_one().await?.unwrap();
        let delay = row.try_get::<i64>("delay_ms")?;
        assert!((59_990..=75_000).contains(&delay));
        delays.insert(delay);
        let deadline = row.try_get::<String>("deadline")?;
        assert!(schedule_retry(&lease, RetryClass::Network, 60).await.is_err());
        assert!(acquire(user, id, "other-worker", 60).await.is_err());
        assert_eq!(
            db::query!("SELECT retry_at::text FROM upload_transfers WHERE id={key}")
                .scalar::<String>()
                .await?,
            Some(deadline)
        );
        assert_eq!(
            db::query!("SELECT retry_count FROM upload_transfers WHERE id={key}")
                .scalar::<i32>()
                .await?,
            Some(1)
        );
    }
    assert!(delays.len() > 6);
    Ok(())
}
