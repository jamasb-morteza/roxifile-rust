use laravel::db::AnyTransaction;

pub async fn migrate(tx:&mut AnyTransaction<'_>)->laravel::Result<()>{
    tx.query("CREATE TABLE download_cache (
        object_id BIGINT PRIMARY KEY,
        user_id BIGINT NOT NULL,
        total_bytes BIGINT NOT NULL CHECK(total_bytes>0),
        confirmed_bytes BIGINT NOT NULL DEFAULT 0 CHECK(confirmed_bytes>=0 AND confirmed_bytes<=total_bytes),
        state TEXT NOT NULL DEFAULT 'queued' CHECK(state IN ('queued','retry_waiting','ready','failed')),
        fence BIGINT NOT NULL DEFAULT 0 CHECK(fence>=0),
        failures INTEGER NOT NULL DEFAULT 0 CHECK(failures BETWEEN 0 AND 5),
        retry_at TIMESTAMPTZ(6),
        updated_at TIMESTAMPTZ(6) NOT NULL DEFAULT clock_timestamp(),
        CHECK((state='retry_waiting')=(retry_at IS NOT NULL)),
        CHECK(state<>'ready' OR confirmed_bytes=total_bytes),
        FOREIGN KEY(object_id,user_id) REFERENCES storage_objects(id,user_id) ON DELETE RESTRICT
    )").statement().await?;
    tx.query("CREATE INDEX download_cache_work_idx ON download_cache(user_id,state,updated_at,object_id)").statement().await?;
    Ok(())
}
