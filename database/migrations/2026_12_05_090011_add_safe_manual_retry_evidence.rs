use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    // Historical pauses carry no proof of a definitively retryable response.
    tx.query("ALTER TABLE upload_transfers ADD COLUMN manual_retry_fence BIGINT
        CHECK (manual_retry_fence IS NULL OR (manual_retry_fence>0 AND manual_retry_fence<=fence))").statement().await?;
    Ok(())
}
