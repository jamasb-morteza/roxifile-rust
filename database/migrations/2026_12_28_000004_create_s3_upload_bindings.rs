use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("s3_upload_bindings", |table| {
            table.big_integer("transfer_id").primary();
            table.big_integer("user_id");
            table.big_integer("s3_connection_id");
            table.string("object_key").length(512);
            table
                .timestamp_tz("created_at")
                .precision(6)
                .default(db::raw!("clock_timestamp()"));
            table
                .timestamp_tz("updated_at")
                .precision(6)
                .default(db::raw!("clock_timestamp()"));

            table
                .foreign("transfer_id")
                .references("upload_transfers", "id")
                .name("s3_upload_bindings_transfer_id_fkey")
                .cascade_on_delete();
            table
                .foreign("user_id")
                .references("users", "id")
                .name("s3_upload_bindings_user_id_fkey")
                .cascade_on_delete();
            table
                .foreign("s3_connection_id")
                .references("s3_storage_connections", "id")
                .name("s3_upload_bindings_s3_connection_id_fkey")
                .cascade_on_delete();
            table
                .index(["user_id", "s3_connection_id"])
                .name("s3_upload_bindings_owner_conn_idx");
        })
        .await?;

    Ok(())
}
