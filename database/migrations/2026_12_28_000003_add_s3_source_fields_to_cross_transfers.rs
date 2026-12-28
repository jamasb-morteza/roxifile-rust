use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("storage_provider_transfers", |table| {
            table.big_integer("source_s3_connection_id").nullable();
            table.string("source_object_key").length(512).nullable();
            table.big_integer("destination_directory_id").nullable();

            table
                .foreign("source_s3_connection_id")
                .references("s3_storage_connections", "id")
                .name("storage_provider_transfers_source_s3_connection_id_fkey")
                .null_on_delete();
            table
                .foreign("destination_directory_id")
                .references("directories", "id")
                .name("storage_provider_transfers_destination_directory_id_fkey")
                .null_on_delete();
        })
        .await?;

    tx.query(
        "CREATE INDEX storage_provider_s3_work
         ON storage_provider_transfers (user_id, updated_at, id)
         WHERE source_kind = 's3' AND destination_kind = 'telegram' AND status IN ('pending', 'in_progress', 'verified')",
    )
    .statement()
    .await?;

    Ok(())
}
