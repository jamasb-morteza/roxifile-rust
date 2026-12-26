use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("storage_object_deletion_requests", |table| {
            table.big_integer("object_id").primary();
            table.big_integer("user_id");
            table
                .timestamp_tz("requested_at")
                .precision(6)
                .default(db::raw!("clock_timestamp()"));

            table
                .foreign(["object_id", "user_id"])
                .references("storage_objects", ["id", "user_id"])
                .name("storage_object_deletion_requests_object_id_user_id_fkey")
                .restrict_on_delete();
        })
        .await?;

    // Only an explicit purge can create an intent. Serialize reference creation
    // and deletion-intent creation on the immutable object row.
    tx.query("CREATE FUNCTION roxi_guard_object_reference() RETURNS trigger LANGUAGE plpgsql AS $$
    BEGIN
        PERFORM id FROM storage_objects WHERE id=NEW.object_id AND user_id=NEW.user_id FOR UPDATE;
        IF EXISTS(SELECT 1 FROM storage_object_deletion_requests WHERE object_id=NEW.object_id AND user_id=NEW.user_id) THEN
            RAISE EXCEPTION 'Storage object retirement requested' USING ERRCODE='23514';
        END IF;
        RETURN NEW;
    END $$")
        .statement()
        .await?;
    tx.query("CREATE TRIGGER roxi_guard_object_reference BEFORE INSERT OR UPDATE OF object_id,user_id ON files
        FOR EACH ROW EXECUTE FUNCTION roxi_guard_object_reference()")
        .statement()
        .await?;
    tx.query("CREATE FUNCTION roxi_guard_deletion_request() RETURNS trigger LANGUAGE plpgsql AS $$
    BEGIN
        PERFORM id FROM storage_objects WHERE id=NEW.object_id AND user_id=NEW.user_id FOR UPDATE;
        IF EXISTS(SELECT 1 FROM files WHERE object_id=NEW.object_id AND user_id=NEW.user_id) THEN
            RAISE EXCEPTION 'Storage object still referenced' USING ERRCODE='23514';
        END IF;
        RETURN NEW;
    END $$")
        .statement()
        .await?;
    tx.query("CREATE TRIGGER roxi_guard_deletion_request BEFORE INSERT OR UPDATE OF object_id,user_id ON storage_object_deletion_requests
        FOR EACH ROW EXECUTE FUNCTION roxi_guard_deletion_request()")
        .statement()
        .await?;
    tx.query("CREATE TRIGGER roxi_guard_cache_reference BEFORE INSERT OR UPDATE OF object_id,user_id ON download_cache
        FOR EACH ROW EXECUTE FUNCTION roxi_guard_object_reference()")
        .statement()
        .await?;
    tx.query("CREATE INDEX upload_target_directory_lookup_idx ON upload_transfers(user_id,target_directory_id,id) WHERE target_directory_id IS NOT NULL")
        .statement()
        .await?;

    Ok(())
}
