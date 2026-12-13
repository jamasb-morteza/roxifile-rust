use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    for sql in [
        "ALTER TABLE mesh_transfers ADD COLUMN publication_authorized_at TIMESTAMPTZ(6)",
        "CREATE INDEX mesh_transfers_active_expiry_idx ON mesh_transfers(expires_at, id) WHERE status IN ('pending', 'in_progress')",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}
