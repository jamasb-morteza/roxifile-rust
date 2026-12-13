use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query("ALTER TABLE mesh_qos_policy ADD COLUMN fleet_mib BIGINT NOT NULL DEFAULT 0 CHECK (fleet_mib = 0 OR fleet_mib BETWEEN 32 AND 16384)").statement().await?;
    Ok(())
}
