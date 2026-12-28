use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("local_volume_objects", |table| {
            table.id();
            table.big_integer("user_id");
            table.string("volume_key").length(128);
            table.string("object_key").length(512);
            table.big_integer("file_id").nullable();
            table.big_integer("size_bytes");
            table.char("sha256_hex").length(64);
            table
                .string("mime_type")
                .length(255)
                .default("application/octet-stream");
            table
                .timestamp_tz("verified_at")
                .precision(6)
                .default(db::raw!("clock_timestamp()"));
            table
                .timestamp_tz("created_at")
                .precision(6)
                .default(db::raw!("clock_timestamp()"));

            table
                .unique(["user_id", "volume_key", "object_key"])
                .name("local_volume_objects_owner_key_unique");
            table.check("local_volume_objects_size_check", db::raw!("size_bytes >= 0"));
            table.check(
                "local_volume_objects_sha256_check",
                db::raw!("sha256_hex ~ '^[0-9a-f]{{64}}$'"),
            );
            table.check(
                "local_volume_objects_key_check",
                db::raw!("length(btrim(object_key)) > 0 AND position('..' in object_key) = 0 AND left(object_key, 1) <> '/'"),
            );
            table
                .foreign("user_id")
                .references("users", "id")
                .name("local_volume_objects_user_id_fkey")
                .cascade_on_delete();
            table
                .foreign("file_id")
                .references("files", "id")
                .name("local_volume_objects_file_id_fkey")
                .null_on_delete();
            table
                .index(["user_id", "id"])
                .name("local_volume_objects_owner_idx");
            table
                .index(["user_id", "file_id"])
                .name("local_volume_objects_file_idx");
        })
        .await
}
