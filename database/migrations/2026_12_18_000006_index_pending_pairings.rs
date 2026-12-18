use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE INDEX managed_pairings_expiry ON managed_telegram_pairings (expires_at,id)
        WHERE state IN ('issued','observed')",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE INDEX managed_pairings_receiver ON managed_telegram_pairings (managed_account_id,expires_at)
        WHERE state IN ('issued','observed')",
    )
    .statement()
    .await?;
    Ok(())
}
