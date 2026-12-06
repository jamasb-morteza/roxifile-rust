use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    // Per-owner durable policy/serialization row. No mutable usage counter:
    // the same transfer identity moves from reservation to verified object.
    tx.query("CREATE TABLE storage_quota_limits (
        user_id BIGINT PRIMARY KEY REFERENCES users(id) ON DELETE RESTRICT,
        limit_bytes BIGINT NOT NULL CHECK(limit_bytes>=0)
    )").statement().await?;
    tx.query("CREATE INDEX telegram_upload_bindings_owner_transfer_idx ON telegram_upload_bindings(user_id,transfer_id)").statement().await?;
    tx.query("CREATE VIEW storage_quota_charges AS
        SELECT b.user_id,b.transfer_id,b.session_id,t.total_bytes,
            CASE WHEN r.object_id IS NOT NULL THEN 'retirement_pending'
                 WHEN o.id IS NOT NULL AND t.state='completed' THEN 'verified'
                 ELSE 'reserved' END AS charge_kind
        FROM telegram_upload_bindings b
        JOIN upload_transfers t ON t.id=b.transfer_id AND t.user_id=b.user_id
        LEFT JOIN storage_objects o ON o.id=t.id AND o.user_id=t.user_id
        LEFT JOIN storage_object_deletion_requests r ON r.object_id=o.id AND r.user_id=o.user_id
        WHERE NOT (COALESCE(r.state='reclaimed',false))
          AND NOT (t.state='cancelled' AND t.spool_state='cleaned'
            AND t.publication_key IS NULL AND t.file_identifier IS NULL AND o.id IS NULL
            AND NOT EXISTS(SELECT 1 FROM upload_transfer_parts p WHERE p.transfer_id=t.id AND p.acknowledged_at IS NULL))").statement().await?;
    Ok(())
}
