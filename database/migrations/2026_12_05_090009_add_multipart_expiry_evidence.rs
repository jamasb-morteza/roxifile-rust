use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query("ALTER TABLE upload_provider_generations ADD COLUMN missing_part_index BIGINT,
        ADD COLUMN missing_part_observed_at TIMESTAMPTZ(6),
        ADD CONSTRAINT upload_generation_missing_part_check CHECK(
            (missing_part_index IS NULL AND missing_part_observed_at IS NULL)
            OR (missing_part_index IS NOT NULL AND missing_part_index BETWEEN 0 AND 4294967295 AND missing_part_observed_at IS NOT NULL))").statement().await?;
    tx.query("ALTER TABLE upload_transfers DROP CONSTRAINT upload_transfers_retry_class_check,
        ADD CONSTRAINT upload_transfers_retry_class_check CHECK(retry_class IN ('network','proxy','rate_limited','temporary_provider','authentication','invalid_session','dc_migration','expired_multipart'))").statement().await?;
    Ok(())
}
