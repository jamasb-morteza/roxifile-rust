use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query("ALTER TABLE mesh_transfers ADD COLUMN priority VARCHAR(8) NOT NULL DEFAULT 'normal' CHECK (priority IN ('low','normal','high'))").statement().await?;
    tx.query("ALTER TABLE mesh_qos_policy ADD COLUMN adaptive_enabled BOOLEAN NOT NULL DEFAULT false")
        .statement()
        .await?;
    Ok(())
}
