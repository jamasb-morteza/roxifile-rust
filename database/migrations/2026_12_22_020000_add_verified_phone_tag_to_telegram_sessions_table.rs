use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE telegram_sessions ADD COLUMN verified_phone_tag TEXT
         CHECK (verified_phone_tag IS NULL OR
                (kind='personal' AND telegram_account_id IS NOT NULL AND length(verified_phone_tag)=43))",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE INDEX telegram_sessions_verified_phone_idx ON telegram_sessions (verified_phone_tag)
         WHERE verified_phone_tag IS NOT NULL",
    )
    .statement()
    .await?;
    Ok(())
}
