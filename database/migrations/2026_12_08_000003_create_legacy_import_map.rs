use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // Makes the legacy importer idempotent: a legacy row is imported at most once.
    tx.schema()
        .create("legacy_import_map", |table| {
            table.string("entity").length(32);
            table.big_integer("legacy_id");
            table.big_integer("new_id");
            table
                .timestamp_tz("imported_at")
                .default(db::raw!("clock_timestamp()"));

            table.primary(["entity", "legacy_id"]);
            table
                .unique(["entity", "new_id"])
                .name("legacy_import_map_entity_new_id_key");

            table.check(
                "legacy_import_map_entity_check",
                db::raw!("entity IN ('user', 'directory')"),
            );
        })
        .await
}
