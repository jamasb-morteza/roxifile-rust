use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    for sql in [
        "ALTER TABLE mesh_devices ADD COLUMN control_session_required BOOLEAN NOT NULL DEFAULT FALSE, ADD COLUMN control_session_hash TEXT, ADD COLUMN control_session_expires_at TIMESTAMPTZ(6)",
        "ALTER TABLE mesh_devices ADD CONSTRAINT mesh_control_session_valid CHECK ((control_session_hash IS NULL AND control_session_expires_at IS NULL) OR (control_session_required AND control_session_hash IS NOT NULL AND control_session_expires_at IS NOT NULL AND length(control_session_hash)=64 AND control_session_hash ~ '^[0-9a-f]+$'))",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}
