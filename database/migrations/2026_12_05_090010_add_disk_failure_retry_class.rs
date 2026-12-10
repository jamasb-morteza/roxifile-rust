use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query("ALTER TABLE upload_transfers DROP CONSTRAINT upload_transfers_retry_class_check,
        ADD CONSTRAINT upload_transfers_retry_class_check CHECK(retry_class IN ('network','proxy','rate_limited','temporary_provider','authentication','invalid_session','dc_migration','expired_multipart','disk'))").statement().await?;
    Ok(())
}
