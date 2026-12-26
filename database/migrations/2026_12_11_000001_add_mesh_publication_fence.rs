use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("mesh_transfers", |table| {
            table
                .timestamp_tz("publication_authorized_at")
                .precision(6)
                .nullable();
        })
        .await?;

    tx.query("CREATE INDEX mesh_transfers_active_expiry_idx ON mesh_transfers(expires_at, id) WHERE status IN ('pending', 'in_progress')")
        .statement()
        .await?;

    Ok(())
}
