use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("gallery_albums", |table| {
            table.id();
            table.big_integer("user_id");
            table.string("name").length(120);
            table.string("description").length(500).default("");
            table.big_integer("cover_file_id").nullable();
            table
                .timestamp_tz("created_at")
                .precision(6)
                .default(db::raw!("clock_timestamp()"));
            table
                .timestamp_tz("updated_at")
                .precision(6)
                .default(db::raw!("clock_timestamp()"));

            table
                .unique(["user_id", "name"])
                .name("gallery_albums_user_name_unique");
            table.check("gallery_albums_name_check", db::raw!("length(btrim(name)) > 0"));
            table
                .foreign("user_id")
                .references("users", "id")
                .name("gallery_albums_user_id_fkey")
                .cascade_on_delete();
            table
                .foreign("cover_file_id")
                .references("files", "id")
                .name("gallery_albums_cover_file_id_fkey")
                .null_on_delete();
            table.index(["user_id", "id"]).name("gallery_albums_owner_idx");
        })
        .await?;

    tx.schema()
        .create("gallery_album_items", |table| {
            table.big_integer("album_id");
            table.big_integer("file_id");
            table.integer("position").default(0);
            table
                .timestamp_tz("added_at")
                .precision(6)
                .default(db::raw!("clock_timestamp()"));

            table.primary(["album_id", "file_id"]);
            table.check("gallery_album_items_position_check", db::raw!("position >= 0"));
            table
                .foreign("album_id")
                .references("gallery_albums", "id")
                .name("gallery_album_items_album_id_fkey")
                .cascade_on_delete();
            table
                .foreign("file_id")
                .references("files", "id")
                .name("gallery_album_items_file_id_fkey")
                .cascade_on_delete();
            table
                .index(["album_id", "position", "file_id"])
                .name("gallery_album_items_order_idx");
            table.index(["file_id"]).name("gallery_album_items_file_idx");
        })
        .await?;

    tx.schema()
        .create("media_object_exif", |table| {
            table.big_integer("object_id").primary();
            table.big_integer("user_id");
            table.integer("width").nullable();
            table.integer("height").nullable();
            table.small_integer("orientation").nullable();
            table.timestamp_tz("taken_at").precision(6).nullable();
            table.string("camera_make").length(120).nullable();
            table.string("camera_model").length(120).nullable();
            table.string("lens_model").length(120).nullable();
            table.integer("iso").nullable();
            table.double("f_number").nullable();
            table.string("exposure_time").length(32).nullable();
            table.double("focal_length_mm").nullable();
            table.double("gps_latitude").nullable();
            table.double("gps_longitude").nullable();
            table
                .timestamp_tz("extracted_at")
                .precision(6)
                .default(db::raw!("clock_timestamp()"));

            table.check(
                "media_object_exif_dims_check",
                db::raw!(
                    "(width IS NULL OR (width > 0 AND width <= 65535)) AND (height IS NULL OR (height > 0 AND height <= 65535))"
                ),
            );
            table.check(
                "media_object_exif_orientation_check",
                db::raw!("orientation IS NULL OR (orientation BETWEEN 1 AND 8)"),
            );
            table.check(
                "media_object_exif_iso_check",
                db::raw!("iso IS NULL OR (iso > 0 AND iso <= 10000000)"),
            );
            table.check(
                "media_object_exif_gps_check",
                db::raw!(
                    "(gps_latitude IS NULL OR (gps_latitude >= -90.0 AND gps_latitude <= 90.0)) AND (gps_longitude IS NULL OR (gps_longitude >= -180.0 AND gps_longitude <= 180.0))"
                ),
            );
            table
                .foreign("object_id")
                .references("storage_objects", "id")
                .name("media_object_exif_object_id_fkey")
                .cascade_on_delete();
            table
                .foreign("user_id")
                .references("users", "id")
                .name("media_object_exif_user_id_fkey")
                .cascade_on_delete();
            table
                .index(["user_id", "taken_at"])
                .name("media_object_exif_owner_taken_idx");
        })
        .await
}
