use laravel::db::AnyTransaction;
pub async fn migrate(tx:&mut AnyTransaction<'_>)->laravel::Result<()>{
    tx.query("CREATE TABLE source_repairs (
        object_id BIGINT NOT NULL,user_id BIGINT NOT NULL,target TEXT NOT NULL CHECK(target IN ('data','cache')),
        state TEXT NOT NULL DEFAULT 'pending' CHECK(state IN ('pending','completed')),
        damaged_bytes BIGINT NOT NULL CHECK(damaged_bytes BETWEEN 0 AND 67108864),
        damaged_digest BYTEA NOT NULL CHECK(octet_length(damaged_digest)=32),
        reserved_bytes BIGINT NOT NULL CHECK(reserved_bytes>=damaged_bytes AND reserved_bytes BETWEEN 1 AND 67108864),
        started_at TIMESTAMPTZ(6) NOT NULL DEFAULT clock_timestamp(),completed_at TIMESTAMPTZ(6),
        PRIMARY KEY(object_id,target),
        FOREIGN KEY(object_id,user_id) REFERENCES storage_objects(id,user_id) ON DELETE RESTRICT,
        CHECK((state='completed')=(completed_at IS NOT NULL))
    )").statement().await?;
    tx.query("CREATE INDEX source_repairs_owner_idx ON source_repairs(user_id,object_id)").statement().await?;
    Ok(())
}
