use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query("ALTER TABLE telegram_sessions ADD COLUMN invalid_session_at TIMESTAMPTZ(6),
        ADD CONSTRAINT telegram_sessions_invalid_session_guard CHECK(invalid_session_at IS NULL OR state='invalidated' OR owner_token IS NOT NULL)").statement().await?;
    tx.query("ALTER TABLE upload_transfers DROP CONSTRAINT upload_transfers_retry_class_check,
        ADD CONSTRAINT upload_transfers_retry_class_check CHECK(retry_class IN ('network','proxy','rate_limited','temporary_provider','authentication','invalid_session'))").statement().await?;
    Ok(())
}
