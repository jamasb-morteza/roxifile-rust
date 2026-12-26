use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("files", |table| {
            table.unique(["id", "user_id"]).name("files_id_owner_unique");
            table.integer("current_version").default(1);
            table.check(
                "files_current_version_check",
                db::raw!("current_version BETWEEN 1 AND 100"),
            );
        })
        .await?;

    tx.schema()
        .create("file_versions", |table| {
            table.big_integer("file_id");
            table.big_integer("user_id");
            table.integer("version_number");
            table.big_integer("object_id");
            table
                .timestamp_tz("created_at")
                .precision(6)
                .default(db::raw!("clock_timestamp()"));

            table.primary(["file_id", "version_number"]);
            table
                .unique(["file_id", "user_id", "version_number", "object_id"])
                .name("file_versions_file_id_user_id_version_number_object_id_key");
            table.check(
                "file_versions_version_number_check",
                db::raw!("version_number BETWEEN 1 AND 100"),
            );
            table
                .foreign(["file_id", "user_id"])
                .references("files", ["id", "user_id"])
                .name("file_versions_file_id_user_id_fkey")
                .cascade_on_delete();
            table
                .foreign(["object_id", "user_id"])
                .references("storage_objects", ["id", "user_id"])
                .name("file_versions_object_id_user_id_fkey")
                .restrict_on_delete();
            table
                .index(["object_id", "user_id"])
                .name("file_versions_object_owner_idx");
        })
        .await?;

    for sql in [
        "INSERT INTO file_versions(file_id,user_id,version_number,object_id,created_at) SELECT id,user_id,1,object_id,created_at FROM files",
        "ALTER TABLE files ADD CONSTRAINT files_current_version_fk FOREIGN KEY(id,user_id,current_version,object_id)
            REFERENCES file_versions(file_id,user_id,version_number,object_id) DEFERRABLE INITIALLY DEFERRED",
        "CREATE TRIGGER roxi_guard_version_object BEFORE INSERT ON file_versions FOR EACH ROW EXECUTE FUNCTION roxi_guard_object_reference()",
        "CREATE FUNCTION roxi_guard_version_sequence() RETURNS trigger LANGUAGE plpgsql AS $$
         DECLARE current_number integer;
         BEGIN
            SELECT current_version INTO current_number FROM files WHERE id=NEW.file_id AND user_id=NEW.user_id FOR UPDATE;
            IF current_number IS NULL OR (NEW.version_number<>current_number+1 AND NOT (NEW.version_number=1 AND current_number=1))
            THEN RAISE EXCEPTION 'Invalid version sequence' USING ERRCODE='23514'; END IF;
            RETURN NEW;
         END $$",
        "CREATE TRIGGER roxi_guard_version_sequence BEFORE INSERT ON file_versions FOR EACH ROW EXECUTE FUNCTION roxi_guard_version_sequence()",
        "CREATE FUNCTION roxi_guard_committed_version() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
            IF EXISTS(SELECT 1 FROM files f WHERE f.id=NEW.file_id AND f.user_id=NEW.user_id AND f.current_version<NEW.version_number)
            THEN RAISE EXCEPTION 'Uncommitted file version' USING ERRCODE='23514'; END IF;
            RETURN NEW;
         END $$",
        "CREATE CONSTRAINT TRIGGER roxi_guard_committed_version AFTER INSERT ON file_versions DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION roxi_guard_committed_version()",
        "CREATE OR REPLACE FUNCTION roxi_guard_deletion_request() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
            PERFORM id FROM storage_objects WHERE id=NEW.object_id AND user_id=NEW.user_id FOR UPDATE;
            IF EXISTS(SELECT 1 FROM files WHERE object_id=NEW.object_id AND user_id=NEW.user_id)
                OR EXISTS(SELECT 1 FROM file_versions WHERE object_id=NEW.object_id AND user_id=NEW.user_id)
            THEN RAISE EXCEPTION 'Storage object still referenced' USING ERRCODE='23514'; END IF;
            RETURN NEW;
         END $$",
        "CREATE FUNCTION roxi_initial_file_version() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
            IF NEW.current_version<>1 THEN RAISE EXCEPTION 'Invalid initial version' USING ERRCODE='23514'; END IF;
            INSERT INTO file_versions(file_id,user_id,version_number,object_id,created_at) VALUES(NEW.id,NEW.user_id,1,NEW.object_id,NEW.created_at);
            RETURN NEW;
         END $$",
        "CREATE TRIGGER roxi_initial_file_version AFTER INSERT ON files FOR EACH ROW EXECUTE FUNCTION roxi_initial_file_version()",
        "CREATE OR REPLACE FUNCTION roxi_guard_catalog_file_identity() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
            IF (NEW.id,NEW.user_id) IS DISTINCT FROM (OLD.id,OLD.user_id)
            THEN RAISE EXCEPTION 'Immutable catalog entry identity' USING ERRCODE='23514'; END IF;
            IF (NEW.object_id,NEW.current_version) IS DISTINCT FROM (OLD.object_id,OLD.current_version) AND
               (NEW.current_version<>OLD.current_version+1 OR NOT EXISTS(
                    SELECT 1 FROM file_versions v WHERE v.file_id=NEW.id AND v.user_id=NEW.user_id AND v.version_number=NEW.current_version AND v.object_id=NEW.object_id))
            THEN RAISE EXCEPTION 'Version must advance to an immutable snapshot' USING ERRCODE='23514'; END IF;
            RETURN NEW;
         END $$",
        "DROP TRIGGER roxi_guard_catalog_file_identity ON files",
        "CREATE TRIGGER roxi_guard_catalog_file_identity BEFORE UPDATE OF id,user_id,object_id,current_version ON files FOR EACH ROW EXECUTE FUNCTION roxi_guard_catalog_file_identity()",
        "CREATE FUNCTION roxi_guard_version_immutability() RETURNS trigger LANGUAGE plpgsql AS $$
         BEGIN
            IF TG_OP='UPDATE' OR EXISTS(SELECT 1 FROM files WHERE id=OLD.file_id AND user_id=OLD.user_id)
            THEN RAISE EXCEPTION 'Immutable file version' USING ERRCODE='23514'; END IF;
            RETURN OLD;
         END $$",
        "CREATE TRIGGER roxi_guard_version_immutability BEFORE UPDATE OR DELETE ON file_versions FOR EACH ROW EXECUTE FUNCTION roxi_guard_version_immutability()",
    ] {
        tx.query(sql).statement().await?;
    }

    Ok(())
}
