use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("upload_transfers", |table| {
            table.drop_check("upload_transfers_retry_class_check");
            table.check(
                "upload_transfers_retry_class_check",
                db::raw!(
                    "retry_class IN ('network','proxy','rate_limited','temporary_provider','authentication','invalid_session','dc_migration','expired_multipart','disk')"
                ),
            );
        })
        .await?;

    Ok(())
}
