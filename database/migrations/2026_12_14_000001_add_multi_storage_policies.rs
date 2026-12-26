use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("s3_storage_connections", |table| {
            table.big_integer("quota_bytes").nullable();
            table.check(
                "s3_storage_connections_quota_bytes_check",
                db::raw!("quota_bytes IS NULL OR quota_bytes > 0"),
            );
        })
        .await?;

    tx.schema()
        .create("storage_provider_preferences", |table| {
            table.big_integer("user_id").primary();
            table.string("default_provider").length(16).default("telegram");
            table.big_integer("default_telegram_session_id").nullable();
            table.big_integer("default_s3_connection_id").nullable();
            table.big_integer("default_mesh_device_id").nullable();
            table.big_integer("default_mesh_root_id").nullable();
            table
                .timestamp_tz("updated_at")
                .precision(6)
                .default(db::raw!("clock_timestamp()"));
            table.check(
                "storage_provider_preferences_default_provider_check",
                db::raw!("default_provider IN ('telegram','s3','mesh')"),
            );
            table
                .foreign("user_id")
                .references("users", "id")
                .name("storage_provider_preferences_user_id_fkey")
                .cascade_on_delete();
            table
                .foreign("default_telegram_session_id")
                .references("telegram_sessions", "id")
                .name("storage_provider_preferences_default_telegram_session_id_fkey")
                .null_on_delete();
            table
                .foreign("default_s3_connection_id")
                .references("s3_storage_connections", "id")
                .name("storage_provider_preferences_default_s3_connection_id_fkey")
                .null_on_delete();
            table
                .foreign("default_mesh_device_id")
                .references("mesh_devices", "id")
                .name("storage_provider_preferences_default_mesh_device_id_fkey")
                .null_on_delete();
            table
                .foreign("default_mesh_root_id")
                .references("mesh_shared_roots", "id")
                .name("storage_provider_preferences_default_mesh_root_id_fkey")
                .null_on_delete();
        })
        .await?;

    Ok(())
}
