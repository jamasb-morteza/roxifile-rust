use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("catalog_copy_receipts", |table| {
            table.big_integer("user_id");
            table.uuid("request_id");
            table.big_integer("source_file_id");
            table.big_integer("target_directory_id").nullable();
            table.text("target_name").nullable();
            table.big_integer("result_file_id");
            table
                .timestamp_tz("created_at")
                .default(db::raw!("clock_timestamp()"));

            table.primary(["user_id", "request_id"]);

            table.check(
                "catalog_copy_receipts_source_file_id_check",
                db::raw!("source_file_id > 0"),
            );
            table.check(
                "catalog_copy_receipts_target_directory_id_check",
                db::raw!("target_directory_id > 0"),
            );
            table.check(
                "catalog_copy_receipts_target_name_check",
                db::raw!("octet_length(target_name) BETWEEN 1 AND 255"),
            );
            table.check(
                "catalog_copy_receipts_result_file_id_check",
                db::raw!("result_file_id > 0"),
            );

            table
                .foreign("user_id")
                .references("users", "id")
                .name("catalog_copy_receipts_user_id_fkey")
                .restrict_on_delete();
        })
        .await
}
