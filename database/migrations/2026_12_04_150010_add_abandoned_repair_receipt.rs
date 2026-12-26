use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("source_repairs", |table| {
            table.timestamp_tz("abandoned_at").precision(6).nullable();
            table.check(
                "source_repairs_abandon_order",
                db::raw!(
                    "abandoned_at IS NULL OR (state='pending' AND abandoned_at>=started_at \
                    AND release_requested_at IS NULL AND released_at IS NULL)"
                ),
            );
        })
        .await?;

    Ok(())
}
