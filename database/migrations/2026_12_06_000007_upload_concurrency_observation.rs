use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("upload_transfers", |table| {
            table.jsonb("concurrency_observation").nullable();
        })
        .await?;
    tx.query("ALTER TABLE upload_transfers ADD COLUMN concurrency_observed_at timestamptz")
        .statement()
        .await?;
    tx.schema()
        .alter("upload_transfers", |table| {
            table.big_integer("concurrency_generation").nullable();
            table.big_integer("concurrency_fence").nullable();
        })
        .await?;

    Ok(())
}
