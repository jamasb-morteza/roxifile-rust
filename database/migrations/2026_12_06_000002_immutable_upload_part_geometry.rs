use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    // Concurrency and generation changes may never redefine a part's byte range.
    tx.query("CREATE FUNCTION roxi_upload_geometry_immutable() RETURNS trigger LANGUAGE plpgsql AS $$
        BEGIN
            IF (NEW.total_bytes, NEW.part_size, NEW.part_count)
                IS DISTINCT FROM (OLD.total_bytes, OLD.part_size, OLD.part_count) THEN
                RAISE EXCEPTION 'Upload part geometry is immutable';
            END IF;
            RETURN NEW;
        END; $$").statement().await?;
    tx.query("CREATE TRIGGER roxi_upload_geometry_immutable
        BEFORE UPDATE OF total_bytes,part_size,part_count ON upload_transfers
        FOR EACH ROW EXECUTE FUNCTION roxi_upload_geometry_immutable()").statement().await?;
    Ok(())
}
