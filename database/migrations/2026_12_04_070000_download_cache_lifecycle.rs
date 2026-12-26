use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("download_cache", |table| {
            table.drop_check("download_cache_state_check");
            table.check(
                "download_cache_state_check",
                db::raw!("state IN ('queued','retry_waiting','paused','ready','failed')"),
            );
            table
                .timestamp_tz("last_access_at")
                .precision(6)
                .default(db::raw!("clock_timestamp()"));
        })
        .await?;

    tx.query("CREATE INDEX download_cache_lru_idx ON download_cache(last_access_at,object_id) WHERE state='ready'")
        .statement()
        .await?;

    Ok(())
}
