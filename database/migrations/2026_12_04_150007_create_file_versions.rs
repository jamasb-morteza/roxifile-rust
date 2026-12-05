use laravel::db::AnyTransaction;

pub async fn migrate(tx:&mut AnyTransaction<'_>)->laravel::Result<()>{
    for sql in [
        "ALTER TABLE files ADD CONSTRAINT files_id_owner_unique UNIQUE(id,user_id), ADD COLUMN current_version INTEGER NOT NULL DEFAULT 1 CHECK(current_version BETWEEN 1 AND 100)",
        "CREATE TABLE file_versions (
            file_id BIGINT NOT NULL,user_id BIGINT NOT NULL,version_number INTEGER NOT NULL CHECK(version_number BETWEEN 1 AND 100),
            object_id BIGINT NOT NULL,created_at TIMESTAMPTZ(6) NOT NULL DEFAULT clock_timestamp(),
            PRIMARY KEY(file_id,version_number),UNIQUE(file_id,user_id,version_number,object_id),
            FOREIGN KEY(file_id,user_id) REFERENCES files(id,user_id) ON DELETE CASCADE,
            FOREIGN KEY(object_id,user_id) REFERENCES storage_objects(id,user_id) ON DELETE RESTRICT
        )",
        "INSERT INTO file_versions(file_id,user_id,version_number,object_id,created_at) SELECT id,user_id,1,object_id,created_at FROM files",
        "CREATE INDEX file_versions_object_owner_idx ON file_versions(object_id,user_id)",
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
    ]{tx.query(sql).statement().await?;}
    Ok(())
}
