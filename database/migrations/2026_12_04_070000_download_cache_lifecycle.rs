use laravel::db::AnyTransaction;

pub async fn migrate(tx:&mut AnyTransaction<'_>)->laravel::Result<()>{
    tx.query("ALTER TABLE download_cache DROP CONSTRAINT download_cache_state_check,
        ADD CONSTRAINT download_cache_state_check CHECK(state IN ('queued','retry_waiting','paused','ready','failed')),
        ADD COLUMN last_access_at TIMESTAMPTZ(6) NOT NULL DEFAULT clock_timestamp()").statement().await?;
    tx.query("CREATE INDEX download_cache_lru_idx ON download_cache(last_access_at,object_id) WHERE state='ready'").statement().await?;
    Ok(())
}
