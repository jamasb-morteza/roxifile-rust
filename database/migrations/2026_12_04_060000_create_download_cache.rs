use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("download_cache", |table| {
            table.big_integer("object_id").primary();
            table.big_integer("user_id");
            table.big_integer("total_bytes");
            table.big_integer("confirmed_bytes").default(0);
            table.text("state").default("queued");
            table.big_integer("fence").default(0);
            table.integer("failures").default(0);
            table.timestamp_tz("retry_at").nullable();
            table
                .timestamp_tz("updated_at")
                .default(db::raw!("clock_timestamp()"));

            table.check("download_cache_total_bytes_check", db::raw!("total_bytes > 0"));
            table.check(
                "download_cache_check",
                db::raw!("confirmed_bytes >= 0 AND confirmed_bytes <= total_bytes"),
            );
            table.check(
                "download_cache_state_check",
                db::raw!("state IN ('queued', 'retry_waiting', 'ready', 'failed')"),
            );
            table.check("download_cache_fence_check", db::raw!("fence >= 0"));
            table.check("download_cache_failures_check", db::raw!("failures BETWEEN 0 AND 5"));
            table.check(
                "download_cache_check1",
                db::raw!("(state = 'retry_waiting') = (retry_at IS NOT NULL)"),
            );
            table.check(
                "download_cache_check2",
                db::raw!("state <> 'ready' OR confirmed_bytes = total_bytes"),
            );

            table
                .foreign(["object_id", "user_id"])
                .references("storage_objects", ["id", "user_id"])
                .name("download_cache_object_id_user_id_fkey")
                .restrict_on_delete();

            table
                .index(["user_id", "state", "updated_at", "object_id"])
                .name("download_cache_work_idx");
        })
        .await
}
