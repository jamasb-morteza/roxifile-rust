use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("mesh_shared_roots", |table| {
            table
                .timestamp_tz("capacity_reported_at")
                .precision(6)
                .nullable();
        })
        .await?;

    tx.schema()
        .alter("mesh_transfers", |table| {
            table.big_integer("reserved_bytes").nullable();
            table.string("reserved_volume").length(32).nullable();
            table.string("reserved_root_identity").length(255).nullable();
            table.timestamp_tz("reserved_at").precision(6).nullable();

            table.check(
                "mesh_transfers_reserved_bytes_check",
                db::raw!("reserved_bytes >= 0"),
            );
            table.check(
                "mesh_reservation_complete",
                db::raw!(
                    "(reserved_bytes IS NULL AND reserved_volume IS NULL AND reserved_root_identity IS NULL AND reserved_at IS NULL) \
                    OR (reserved_bytes IS NOT NULL AND reserved_volume IS NOT NULL AND reserved_root_identity IS NOT NULL AND reserved_at IS NOT NULL AND size_bytes IS NOT NULL AND size_bytes = reserved_bytes)"
                ),
            );
        })
        .await?;

    tx.query("CREATE INDEX mesh_transfer_reservation_volume_idx ON mesh_transfers(dest_device_id, reserved_volume, completed_at) WHERE reserved_bytes IS NOT NULL")
        .statement()
        .await?;
    tx.query("CREATE INDEX mesh_transfer_active_reservation_idx ON mesh_transfers(status, user_id, source_device_id, dest_device_id) WHERE reserved_bytes IS NOT NULL")
        .statement()
        .await?;

    Ok(())
}
