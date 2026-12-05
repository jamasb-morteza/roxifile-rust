use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query("ALTER TABLE telegram_sessions ADD COLUMN authentication_required_at TIMESTAMPTZ(6)").statement().await?;
    tx.query("ALTER TABLE upload_transfers DROP CONSTRAINT upload_transfers_retry_class_check,
        ADD CONSTRAINT upload_transfers_retry_class_check CHECK(retry_class IN ('network','proxy','rate_limited','temporary_provider','authentication'))").statement().await?;
    Ok(())
}
