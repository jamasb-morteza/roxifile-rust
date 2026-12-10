use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query("ALTER TABLE upload_transfers ADD COLUMN concurrency_observation jsonb,
        ADD COLUMN concurrency_observed_at timestamptz, ADD COLUMN concurrency_generation bigint,
        ADD COLUMN concurrency_fence bigint").statement().await?;
    Ok(())
}
