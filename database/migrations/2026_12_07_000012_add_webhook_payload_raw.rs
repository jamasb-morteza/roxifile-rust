use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query("ALTER TABLE webhook_deliveries ADD COLUMN payload_raw TEXT")
        .statement()
        .await?;
    Ok(())
}
