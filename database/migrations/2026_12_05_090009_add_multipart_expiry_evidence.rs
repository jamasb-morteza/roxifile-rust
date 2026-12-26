use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("upload_provider_generations", |table| {
            table.big_integer("missing_part_index").nullable();
            table
                .timestamp_tz("missing_part_observed_at")
                .precision(6)
                .nullable();
            table.check(
                "upload_generation_missing_part_check",
                db::raw!(
                    "(missing_part_index IS NULL AND missing_part_observed_at IS NULL) \
                    OR (missing_part_index IS NOT NULL AND missing_part_index BETWEEN 0 AND 4294967295 AND missing_part_observed_at IS NOT NULL)"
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
                    "retry_class IN ('network','proxy','rate_limited','temporary_provider','authentication','invalid_session','dc_migration','expired_multipart')"
                ),
            );
        })
        .await?;

    Ok(())
}
