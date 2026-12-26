use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("files", |table| {
            table.boolean("favorite").default(false);
        })
        .await?;

    tx.schema()
        .alter("storage_objects", |table| {
            table
                .index(["user_id", "sha256", "size_bytes"])
                .name("storage_objects_owner_digest_idx");
        })
        .await?;

    for sql in [
        "CREATE INDEX files_owner_favorites_idx ON files(user_id,id DESC) WHERE favorite AND deleted_at IS NULL",
        "CREATE FUNCTION roxi_guard_storage_identity() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
            IF (NEW.id,NEW.user_id,NEW.original_name,NEW.size_bytes,NEW.sha256,NEW.verified_at,NEW.mime_type,NEW.mime_source)
                IS DISTINCT FROM (OLD.id,OLD.user_id,OLD.original_name,OLD.size_bytes,OLD.sha256,OLD.verified_at,OLD.mime_type,OLD.mime_source)
            THEN RAISE EXCEPTION 'Immutable storage object identity' USING ERRCODE='23514'; END IF;
            RETURN NEW;
         END $$",
        "CREATE TRIGGER roxi_guard_storage_identity BEFORE UPDATE ON storage_objects FOR EACH ROW EXECUTE FUNCTION roxi_guard_storage_identity()",
        "CREATE FUNCTION roxi_guard_catalog_file_identity() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
            IF (NEW.id,NEW.user_id,NEW.object_id) IS DISTINCT FROM (OLD.id,OLD.user_id,OLD.object_id)
            THEN RAISE EXCEPTION 'Immutable catalog entry identity' USING ERRCODE='23514'; END IF;
            RETURN NEW;
         END $$",
        "CREATE TRIGGER roxi_guard_catalog_file_identity BEFORE UPDATE OF id,user_id,object_id ON files FOR EACH ROW EXECUTE FUNCTION roxi_guard_catalog_file_identity()",
        "CREATE FUNCTION roxi_guard_directory_identity() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
            IF (NEW.id,NEW.user_id) IS DISTINCT FROM (OLD.id,OLD.user_id)
            THEN RAISE EXCEPTION 'Immutable directory identity' USING ERRCODE='23514'; END IF;
            RETURN NEW;
         END $$",
        "CREATE TRIGGER roxi_guard_directory_identity BEFORE UPDATE OF id,user_id ON directories FOR EACH ROW EXECUTE FUNCTION roxi_guard_directory_identity()",
    ] {
        tx.query(sql).statement().await?;
    }

    Ok(())
}
