use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    for sql in [
        "ALTER TABLE mesh_devices ADD COLUMN lan_protocol_version INTEGER NOT NULL DEFAULT 0 CHECK (lan_protocol_version IN (0, 1))",
        "ALTER TABLE mesh_transfers ADD COLUMN lan_scoped BOOLEAN NOT NULL DEFAULT FALSE CHECK (NOT lan_scoped OR transport_mode = 'lan_direct')",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}
