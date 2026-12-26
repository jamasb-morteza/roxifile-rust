use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // Historical pauses carry no proof of a definitively retryable response.
    tx.schema()
        .alter("upload_transfers", |table| {
            table.big_integer("manual_retry_fence").nullable();
            table.check(
                "upload_transfers_check10",
                db::raw!(
                    "manual_retry_fence IS NULL OR (manual_retry_fence>0 AND manual_retry_fence<=fence)"
                ),
            );
        })
        .await?;

    Ok(())
}
