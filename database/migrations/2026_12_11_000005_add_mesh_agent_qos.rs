use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE mesh_qos_policy
        ADD COLUMN upload_mib BIGINT NOT NULL DEFAULT 8 CHECK (upload_mib BETWEEN 1 AND 1024),
        ADD COLUMN download_mib BIGINT NOT NULL DEFAULT 8 CHECK (download_mib BETWEEN 1 AND 1024)",
    )
    .statement()
    .await?;
    tx.query(
        "ALTER TABLE mesh_devices ADD COLUMN qos_sample JSONB,
        ADD COLUMN qos_sampled_at TIMESTAMPTZ(6),
        ADD CONSTRAINT mesh_qos_sample_pair CHECK ((qos_sample IS NULL) = (qos_sampled_at IS NULL))",
    )
    .statement()
    .await?;
    Ok(())
}
