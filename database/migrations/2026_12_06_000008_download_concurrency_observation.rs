use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("download_cache", |table| {
            table.jsonb("concurrency_observation").nullable();
        })
        .await?;
    tx.query("ALTER TABLE download_cache ADD COLUMN concurrency_observed_at timestamptz")
        .statement()
        .await?;
    tx.schema()
        .alter("download_cache", |table| {
            table.big_integer("concurrency_fence").nullable();
        })
        .await?;

    Ok(())
}
