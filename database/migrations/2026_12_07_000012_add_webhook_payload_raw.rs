use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query("ALTER TABLE webhook_deliveries ADD COLUMN payload_raw TEXT")
        .statement()
        .await?;
    Ok(())
}
