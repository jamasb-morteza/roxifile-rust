use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("telegram_sessions", |table| {
            table
                .timestamp_tz("dc_migration_required_at")
                .precision(6)
                .nullable();
            table.integer("migration_target_dc").nullable();
            table.check(
                "telegram_sessions_migration_target_check",
                db::raw!(
                    "migration_target_dc IS NULL OR (migration_target_dc BETWEEN 1 AND 5 AND dc_migration_required_at IS NOT NULL)"
                ),
            );
        })
        .await?;

    tx.schema()
        .alter("upload_transfers", |table| {
            table.drop_check("upload_transfers_retry_class_check");
            table.check(
                "upload_transfers_retry_class_check",
                db::raw!(
                    "retry_class IN ('network','proxy','rate_limited','temporary_provider','authentication','invalid_session','dc_migration')"
                ),
            );
        })
        .await?;

    Ok(())
}
