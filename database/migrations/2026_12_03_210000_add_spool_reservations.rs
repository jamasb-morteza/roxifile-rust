use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query("ALTER TABLE upload_transfers ADD COLUMN spool_key UUID UNIQUE,
        ADD CONSTRAINT upload_managed_spool_check CHECK (spool_key IS NULL OR total_bytes >= 0)").statement().await?;
    tx.query("CREATE TABLE upload_spool_budget (
        singleton BOOLEAN PRIMARY KEY CHECK (singleton),
        root_identity TEXT NOT NULL,
        global_limit BIGINT NOT NULL CHECK (global_limit > 0),
        user_limit BIGINT NOT NULL CHECK (user_limit > 0 AND user_limit <= global_limit)
    )").statement().await?;
    tx.query("CREATE INDEX upload_spool_reserved_idx ON upload_transfers (user_id) INCLUDE (total_bytes) WHERE spool_key IS NOT NULL AND spool_state <> 'cleaned'").statement().await?;
    Ok(())
}
