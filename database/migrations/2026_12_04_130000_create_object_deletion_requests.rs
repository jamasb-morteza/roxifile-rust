use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query("CREATE TABLE storage_object_deletion_requests (
        object_id BIGINT PRIMARY KEY,
        user_id BIGINT NOT NULL,
        requested_at TIMESTAMPTZ(6) NOT NULL DEFAULT clock_timestamp(),
        FOREIGN KEY(object_id,user_id) REFERENCES storage_objects(id,user_id) ON DELETE RESTRICT
    )").statement().await?;
    // Only an explicit purge can create an intent. Serialize reference creation
    // and deletion-intent creation on the immutable object row.
    tx.query("CREATE FUNCTION roxi_guard_object_reference() RETURNS trigger LANGUAGE plpgsql AS $$
    BEGIN
        PERFORM id FROM storage_objects WHERE id=NEW.object_id AND user_id=NEW.user_id FOR UPDATE;
        IF EXISTS(SELECT 1 FROM storage_object_deletion_requests WHERE object_id=NEW.object_id AND user_id=NEW.user_id) THEN
            RAISE EXCEPTION 'Storage object retirement requested' USING ERRCODE='23514';
        END IF;
        RETURN NEW;
    END $$").statement().await?;
    tx.query("CREATE TRIGGER roxi_guard_object_reference BEFORE INSERT OR UPDATE OF object_id,user_id ON files
        FOR EACH ROW EXECUTE FUNCTION roxi_guard_object_reference()").statement().await?;
    tx.query("CREATE FUNCTION roxi_guard_deletion_request() RETURNS trigger LANGUAGE plpgsql AS $$
    BEGIN
        PERFORM id FROM storage_objects WHERE id=NEW.object_id AND user_id=NEW.user_id FOR UPDATE;
        IF EXISTS(SELECT 1 FROM files WHERE object_id=NEW.object_id AND user_id=NEW.user_id) THEN
            RAISE EXCEPTION 'Storage object still referenced' USING ERRCODE='23514';
        END IF;
        RETURN NEW;
    END $$").statement().await?;
    tx.query("CREATE TRIGGER roxi_guard_deletion_request BEFORE INSERT OR UPDATE OF object_id,user_id ON storage_object_deletion_requests
        FOR EACH ROW EXECUTE FUNCTION roxi_guard_deletion_request()").statement().await?;
    tx.query("CREATE TRIGGER roxi_guard_cache_reference BEFORE INSERT OR UPDATE OF object_id,user_id ON download_cache
        FOR EACH ROW EXECUTE FUNCTION roxi_guard_object_reference()").statement().await?;
    tx.query("CREATE INDEX upload_target_directory_lookup_idx ON upload_transfers(user_id,target_directory_id,id) WHERE target_directory_id IS NOT NULL").statement().await?;
    Ok(())
}
