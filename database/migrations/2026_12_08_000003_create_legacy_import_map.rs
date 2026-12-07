use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    // Makes the legacy importer idempotent: a legacy row is imported at most once.
    tx.query(
        "CREATE TABLE legacy_import_map (
            entity VARCHAR(32) NOT NULL CHECK (entity IN ('user','directory')),
            legacy_id BIGINT NOT NULL,
            new_id BIGINT NOT NULL,
            imported_at TIMESTAMPTZ(6) NOT NULL DEFAULT clock_timestamp(),
            PRIMARY KEY (entity, legacy_id),
            UNIQUE (entity, new_id)
        )",
    )
    .statement()
    .await?;
    Ok(())
}
