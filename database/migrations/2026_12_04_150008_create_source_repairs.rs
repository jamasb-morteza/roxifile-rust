use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("source_repairs", |table| {
            table.big_integer("object_id");
            table.big_integer("user_id");
            table.text("target");
            table.text("state").default("pending");
            table.big_integer("damaged_bytes");
            table.binary("damaged_digest");
            table.big_integer("reserved_bytes");
            table
                .timestamp_tz("started_at")
                .default(db::raw!("clock_timestamp()"));
            table.timestamp_tz("completed_at").nullable();

            table.primary(["object_id", "target"]);

            table.check("source_repairs_target_check", db::raw!("target IN ('data', 'cache')"));
            table.check("source_repairs_state_check", db::raw!("state IN ('pending', 'completed')"));
            table.check(
                "source_repairs_damaged_bytes_check",
                db::raw!("damaged_bytes BETWEEN 0 AND 67108864"),
            );
            table.check(
                "source_repairs_damaged_digest_check",
                db::raw!("octet_length(damaged_digest) = 32"),
            );
            table.check(
                "source_repairs_check",
                db::raw!("reserved_bytes >= damaged_bytes AND reserved_bytes BETWEEN 1 AND 67108864"),
            );
            table.check(
                "source_repairs_check1",
                db::raw!("(state = 'completed') = (completed_at IS NOT NULL)"),
            );

            table
                .foreign(["object_id", "user_id"])
                .references("storage_objects", ["id", "user_id"])
                .name("source_repairs_object_id_user_id_fkey")
                .restrict_on_delete();

            table
                .index(["user_id", "object_id"])
                .name("source_repairs_owner_idx");
        })
        .await
}
