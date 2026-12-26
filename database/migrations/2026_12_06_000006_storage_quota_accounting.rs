use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // Per-owner durable policy/serialization row. No mutable usage counter:
    // the same transfer identity moves from reservation to verified object.
    tx.schema()
        .create("storage_quota_limits", |table| {
            table.big_integer("user_id").primary();
            table.big_integer("limit_bytes");

            table.check(
                "storage_quota_limits_limit_bytes_check",
                db::raw!("limit_bytes>=0"),
            );
            table
                .foreign("user_id")
                .references("users", "id")
                .name("storage_quota_limits_user_id_fkey")
                .restrict_on_delete();
        })
        .await?;

    tx.schema()
        .alter("telegram_upload_bindings", |table| {
            table
                .index(["user_id", "transfer_id"])
                .name("telegram_upload_bindings_owner_transfer_idx");
        })
        .await?;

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
            AND NOT EXISTS(SELECT 1 FROM upload_transfer_parts p WHERE p.transfer_id=t.id AND p.acknowledged_at IS NULL))")
        .statement()
        .await?;

    Ok(())
}
