use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query("ALTER TABLE mesh_devices ADD COLUMN qos_session VARCHAR(64)")
        .statement()
        .await?;
    // Do not cascade delete a grant: a disconnected/revoked process may still hold it.
    tx.query(
        "CREATE TABLE mesh_bandwidth_leases (
        device_id BIGINT NOT NULL, user_id BIGINT NOT NULL,
        outgoing BOOLEAN NOT NULL, session_id VARCHAR(64) NOT NULL,
        rate_bps BIGINT NOT NULL CHECK (rate_bps BETWEEN 65536 AND 1073741824),
        expires_at TIMESTAMPTZ(6) NOT NULL,
        PRIMARY KEY (device_id, outgoing)
    )",
    )
    .statement()
    .await?;
    tx.query("CREATE INDEX mesh_bandwidth_leases_expiry_idx ON mesh_bandwidth_leases(expires_at)")
        .statement()
        .await?;
    Ok(())
}
