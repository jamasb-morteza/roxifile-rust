use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE TABLE mesh_qos_policy (
        id SMALLINT PRIMARY KEY CHECK (id = 1),
        revision BIGINT NOT NULL DEFAULT 1 CHECK (revision > 0),
        global_limit BIGINT NOT NULL DEFAULT 16 CHECK (global_limit BETWEEN 1 AND 256),
        account_limit BIGINT NOT NULL DEFAULT 4 CHECK (account_limit BETWEEN 1 AND global_limit),
        direction_limit BIGINT NOT NULL DEFAULT 1 CHECK (direction_limit BETWEEN 1 AND account_limit),
        peer_limit BIGINT NOT NULL DEFAULT 1 CHECK (peer_limit BETWEEN 1 AND account_limit),
        free_reserve_mib BIGINT NOT NULL DEFAULT 64 CHECK (free_reserve_mib BETWEEN 64 AND 1048576)
    )",
    )
    .statement()
    .await?;
    tx.query("INSERT INTO mesh_qos_policy (id) VALUES (1)")
        .statement()
        .await?;
    Ok(())
}
