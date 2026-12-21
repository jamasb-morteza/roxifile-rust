use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // Ephemeral observations only. Assignment and session ownership remain independent.
    tx.query(
        "ALTER TABLE telegram_sessions
         ADD COLUMN route_mode TEXT CHECK (route_mode IN ('proxy','direct','external','idle')),
         ADD COLUMN active_proxy_ids BIGINT[] CHECK (cardinality(active_proxy_ids) <= 10)",
    )
    .statement()
    .await?;
    Ok(())
}
