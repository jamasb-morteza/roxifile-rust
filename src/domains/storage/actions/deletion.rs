use laravel::db;

/// Final receipt only after existing durable cleanup paths release all quotas.
/// Retain object/transfer metadata and the deletion tombstone as evidence.
pub async fn record_reclaimed() -> laravel::Result<u64> {
    db::query!("WITH ready AS (
        SELECT r.object_id FROM storage_object_deletion_requests r JOIN upload_transfers t ON t.id=r.object_id AND t.user_id=r.user_id
        WHERE r.state='verified' AND t.state='completed' AND t.spool_state='cleaned'
        AND NOT EXISTS(SELECT 1 FROM download_cache c WHERE c.object_id=r.object_id) AND NOT EXISTS(SELECT 1 FROM source_repairs q WHERE q.object_id=r.object_id AND q.released_at IS NULL AND q.abandoned_at IS NULL)
        AND NOT EXISTS(SELECT 1 FROM files f WHERE f.object_id=r.object_id) AND NOT EXISTS(SELECT 1 FROM file_versions v WHERE v.object_id=r.object_id)
        ORDER BY r.verified_at,r.object_id LIMIT 32 FOR UPDATE OF r SKIP LOCKED
    ) UPDATE storage_object_deletion_requests r SET state='reclaimed',reclaimed_at=clock_timestamp() FROM ready WHERE r.object_id=ready.object_id AND r.state='verified'").update().await
}

#[cfg(feature = "grammers-client")]
pub(crate) async fn check_settlement_available(user_id: i64, object_id: i64, reconcile: bool) -> laravel::Result<()> {
    use crate::domains::telegram::registry::SessionError;
    let expected = if reconcile { "needs_review" } else { "pending" };
    if db::query!("SELECT EXISTS(SELECT 1 FROM storage_object_deletion_requests WHERE object_id={object_id} AND user_id={user_id} AND state={expected} AND (lease_expires_at IS NULL OR lease_expires_at<=clock_timestamp()))").scalar::<bool>().await?!=Some(true){
        return Err(SessionError::Unavailable.into());
    }
    Ok(())
}
