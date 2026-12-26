use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("storage_cutover_receipts", |table| {
            table.big_integer("user_id");
            table.uuid("request_id");
            table.big_integer("file_id");
            table.integer("source_version");
            table.big_integer("destination_file_id");
            table.integer("destination_version");
            table.big_integer("source_object_id");
            table.big_integer("destination_object_id");
            table.integer("result_version");
            table
                .timestamp_tz("created_at")
                .default(db::raw!("clock_timestamp()"));

            table.primary(["user_id", "request_id"]);

            table.check("storage_cutover_receipts_file_id_check", db::raw!("file_id > 0"));
            table.check(
                "storage_cutover_receipts_source_version_check",
                db::raw!("source_version BETWEEN 1 AND 99"),
            );
            table.check(
                "storage_cutover_receipts_check",
                db::raw!("destination_file_id > 0 AND destination_file_id <> file_id"),
            );
            table.check(
                "storage_cutover_receipts_destination_version_check",
                db::raw!("destination_version BETWEEN 1 AND 100"),
            );
            table.check(
                "storage_cutover_receipts_source_object_id_check",
                db::raw!("source_object_id > 0"),
            );
            table.check(
                "storage_cutover_receipts_check1",
                db::raw!("destination_object_id > 0 AND destination_object_id <> source_object_id"),
            );
            table.check(
                "storage_cutover_receipts_check2",
                db::raw!("result_version = source_version + 1"),
            );

            table
                .foreign("user_id")
                .references("users", "id")
                .name("storage_cutover_receipts_user_id_fkey")
                .restrict_on_delete();
        })
        .await
}
