use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // Existing sessions remain ordinary. Never infer a trusted policy from
    // an earlier client declaration.
    tx.schema()
        .alter("telegram_sessions", |table| {
            table.text("protected_upload_mode").nullable();
            table.check(
                "telegram_sessions_check4",
                db::raw!(
                    "protected_upload_mode IS NULL OR (protected_upload_mode IN ('contents','contents_and_metadata') AND kind='personal')"
                ),
            );
        })
        .await?;

    tx.query("CREATE FUNCTION roxi_protected_session_mode_immutable() RETURNS trigger LANGUAGE plpgsql AS $$
        BEGIN
            IF NEW.protected_upload_mode IS DISTINCT FROM OLD.protected_upload_mode THEN
                RAISE EXCEPTION 'Protected session upload mode is immutable';
            END IF;
            RETURN NEW;
        END; $$")
        .statement()
        .await?;

    tx.query("CREATE TRIGGER roxi_protected_session_mode_immutable BEFORE UPDATE OF protected_upload_mode
        ON telegram_sessions FOR EACH ROW EXECUTE FUNCTION roxi_protected_session_mode_immutable()")
        .statement()
        .await?;

    tx.query("ALTER TABLE upload_transfers ADD CONSTRAINT protected_metadata_envelope_shape CHECK (
        protected_metadata IS NULL OR COALESCE(
            protected_filename COLLATE \"C\" ~ '^[A-Za-z0-9_-]{1,128}$'
            AND protected_plaintext_mime IS NULL
            AND jsonb_typeof(protected_metadata)='object'
            AND protected_metadata ?& ARRAY['version','salt','iv','ciphertext']
            AND protected_metadata - ARRAY['version','salt','iv','ciphertext'] = '{}'::jsonb
            AND protected_metadata->'version' = '1'::jsonb
            AND jsonb_typeof(protected_metadata->'salt')='string'
            AND jsonb_typeof(protected_metadata->'iv')='string'
            AND jsonb_typeof(protected_metadata->'ciphertext')='string'
            AND protected_metadata->>'salt' COLLATE \"C\" ~ '^[A-Za-z0-9+/]{43}=$'
            AND protected_metadata->>'iv' COLLATE \"C\" ~ '^[A-Za-z0-9+/]{16}$'
            AND octet_length(protected_metadata->>'ciphertext') BETWEEN 24 AND 100000
            AND octet_length(protected_metadata->>'ciphertext') % 4=0
            AND protected_metadata->>'ciphertext' COLLATE \"C\" ~ '^[A-Za-z0-9+/]+={0,2}$', false))")
        .statement()
        .await?;

    tx.query("CREATE FUNCTION roxi_protected_metadata_immutable() RETURNS trigger LANGUAGE plpgsql AS $$
        BEGIN
            IF OLD.protected_header IS NOT NULL AND (
                NEW.protected_header IS NULL
                OR NEW.protected_filename IS DISTINCT FROM OLD.protected_filename
                OR NEW.protected_metadata IS DISTINCT FROM OLD.protected_metadata
                OR NEW.protected_plaintext_mime IS DISTINCT FROM OLD.protected_plaintext_mime
            ) THEN
                RAISE EXCEPTION 'Protected metadata descriptor is immutable';
            END IF;
            RETURN NEW;
        END; $$")
        .statement()
        .await?;

    tx.query("CREATE TRIGGER roxi_protected_metadata_immutable BEFORE UPDATE OF protected_header,protected_filename,protected_metadata,protected_plaintext_mime
        ON upload_transfers FOR EACH ROW EXECUTE FUNCTION roxi_protected_metadata_immutable()")
        .statement()
        .await?;

    Ok(())
}
