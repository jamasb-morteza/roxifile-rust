use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    for sql in [
        "ALTER TABLE mesh_shared_roots ADD COLUMN capacity_reported_at TIMESTAMPTZ(6)",
        "ALTER TABLE mesh_transfers ADD COLUMN reserved_bytes BIGINT CHECK (reserved_bytes >= 0),
            ADD COLUMN reserved_volume VARCHAR(32), ADD COLUMN reserved_root_identity VARCHAR(255),
            ADD COLUMN reserved_at TIMESTAMPTZ(6),
            ADD CONSTRAINT mesh_reservation_complete CHECK (
              (reserved_bytes IS NULL AND reserved_volume IS NULL AND reserved_root_identity IS NULL AND reserved_at IS NULL)
              OR (reserved_bytes IS NOT NULL AND reserved_volume IS NOT NULL AND reserved_root_identity IS NOT NULL AND reserved_at IS NOT NULL AND size_bytes IS NOT NULL AND size_bytes = reserved_bytes))",
        "CREATE INDEX mesh_transfer_reservation_volume_idx ON mesh_transfers(dest_device_id, reserved_volume, completed_at) WHERE reserved_bytes IS NOT NULL",
        "CREATE INDEX mesh_transfer_active_reservation_idx ON mesh_transfers(status, user_id, source_device_id, dest_device_id) WHERE reserved_bytes IS NOT NULL",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}
