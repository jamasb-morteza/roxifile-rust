use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for sql in [
        // Opaque wrapped-key envelope only: the server never receives vault passwords,
        // recovery secrets or raw vault keys.
        "CREATE TABLE protection_vault_envelopes (
            user_id BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            connection_id BIGINT NOT NULL REFERENCES telegram_sessions(id) ON DELETE CASCADE,
            envelope_json TEXT NOT NULL CHECK (octet_length(envelope_json) <= 2048),
            created_at TIMESTAMPTZ(6) NOT NULL DEFAULT clock_timestamp(),
            updated_at TIMESTAMPTZ(6) NOT NULL DEFAULT clock_timestamp(),
            PRIMARY KEY (user_id, connection_id)
        )",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}
