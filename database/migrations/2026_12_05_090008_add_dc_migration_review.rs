use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query("ALTER TABLE telegram_sessions ADD COLUMN dc_migration_required_at TIMESTAMPTZ(6),
        ADD COLUMN migration_target_dc INTEGER,
        ADD CONSTRAINT telegram_sessions_migration_target_check CHECK(migration_target_dc IS NULL OR (migration_target_dc BETWEEN 1 AND 5 AND dc_migration_required_at IS NOT NULL))").statement().await?;
    tx.query("ALTER TABLE upload_transfers DROP CONSTRAINT upload_transfers_retry_class_check,
        ADD CONSTRAINT upload_transfers_retry_class_check CHECK(retry_class IN ('network','proxy','rate_limited','temporary_provider','authentication','invalid_session','dc_migration'))").statement().await?;
    Ok(())
}
