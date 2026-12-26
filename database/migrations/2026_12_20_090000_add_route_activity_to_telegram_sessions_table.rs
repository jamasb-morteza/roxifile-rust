use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // Ephemeral observations only. Assignment and session ownership remain independent.
    tx.schema()
        .alter("telegram_sessions", |table| {
            table.text("route_mode").nullable();
            table.check(
                "telegram_sessions_route_mode_check",
                db::raw!("route_mode IN ('proxy','direct','external','idle')"),
            );
        })
        .await?;

    tx.query(
        "ALTER TABLE telegram_sessions
         ADD COLUMN active_proxy_ids BIGINT[] CHECK (cardinality(active_proxy_ids) <= 10)",
    )
    .statement()
    .await?;

    Ok(())
}
