use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for sql in [
        "ALTER TABLE source_repairs ADD COLUMN generation INTEGER NOT NULL DEFAULT 1 CHECK(generation BETWEEN 1 AND 1000)",
        "ALTER TABLE source_repairs DROP CONSTRAINT source_repairs_pkey, ADD PRIMARY KEY(object_id,target,generation)",
        "CREATE UNIQUE INDEX source_repairs_one_active_idx ON source_repairs(object_id,target) WHERE released_at IS NULL AND abandoned_at IS NULL",
    ] { tx.query(sql).statement().await?; }
    Ok(())
}
