use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query("ALTER TABLE download_cache ADD COLUMN removal_requested BOOLEAN NOT NULL DEFAULT false").statement().await?;
    tx.query("CREATE INDEX download_cache_removal_idx ON download_cache(updated_at,object_id) WHERE removal_requested").statement().await?;
    Ok(())
}
