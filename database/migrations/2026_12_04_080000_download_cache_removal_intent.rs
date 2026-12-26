use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("download_cache", |table| {
            table.boolean("removal_requested").default(false);
        })
        .await?;

    tx.query("CREATE INDEX download_cache_removal_idx ON download_cache(updated_at,object_id) WHERE removal_requested")
        .statement()
        .await?;

    Ok(())
}
