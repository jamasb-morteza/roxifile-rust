use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query("DROP INDEX IF EXISTS telegram_sessions_authorized_account_idx")
        .statement()
        .await?;
    tx.query(
        "CREATE UNIQUE INDEX IF NOT EXISTS telegram_sessions_user_authorized_account_idx
         ON telegram_sessions (user_id, telegram_account_id)
         WHERE state = 'authorized'",
    )
    .statement()
    .await?;
    Ok(())
}
