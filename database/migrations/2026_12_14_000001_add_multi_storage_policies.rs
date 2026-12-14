use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE s3_storage_connections
            ADD COLUMN quota_bytes BIGINT CHECK (quota_bytes IS NULL OR quota_bytes > 0)",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE TABLE storage_provider_preferences (
            user_id BIGINT PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
            default_provider VARCHAR(16) NOT NULL DEFAULT 'telegram' CHECK (default_provider IN ('telegram','s3','mesh')),
            default_telegram_session_id BIGINT REFERENCES telegram_sessions(id) ON DELETE SET NULL,
            default_s3_connection_id BIGINT REFERENCES s3_storage_connections(id) ON DELETE SET NULL,
            default_mesh_device_id BIGINT REFERENCES mesh_devices(id) ON DELETE SET NULL,
            default_mesh_root_id BIGINT REFERENCES mesh_shared_roots(id) ON DELETE SET NULL,
            updated_at TIMESTAMPTZ(6) NOT NULL DEFAULT clock_timestamp()
        )",
    )
    .statement()
    .await?;

    Ok(())
}
