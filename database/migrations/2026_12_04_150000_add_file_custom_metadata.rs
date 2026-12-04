use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query("ALTER TABLE files ADD COLUMN custom_metadata JSONB NOT NULL DEFAULT '{}'::jsonb
        CHECK(jsonb_typeof(custom_metadata)='object' AND octet_length(custom_metadata::text)<=8192),
        ADD COLUMN metadata_revision BIGINT NOT NULL DEFAULT 0 CHECK(metadata_revision>=0)").statement().await?;
    Ok(())
}
