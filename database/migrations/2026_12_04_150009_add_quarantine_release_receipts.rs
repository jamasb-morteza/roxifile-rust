use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("source_repairs", |table| {
            table
                .timestamp_tz("release_requested_at")
                .precision(6)
                .nullable();
            table.timestamp_tz("released_at").precision(6).nullable();
            table.check(
                "source_repairs_release_order",
                db::raw!(
                    "(release_requested_at IS NULL OR (state='completed' AND release_requested_at>=completed_at)) \
                    AND (released_at IS NULL OR (release_requested_at IS NOT NULL AND released_at>=release_requested_at))"
                ),
            );
        })
        .await?;

    Ok(())
}
