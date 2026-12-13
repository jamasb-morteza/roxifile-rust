use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query("ALTER TABLE mesh_devices ADD COLUMN quic_protocol_version INTEGER NOT NULL DEFAULT 0 CHECK (quic_protocol_version IN (0, 3))").statement().await?;
    Ok(())
}
