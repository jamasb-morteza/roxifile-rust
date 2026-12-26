use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("telegram_sessions", |table| {
            table
                .unique(["id", "user_id"])
                .name("telegram_sessions_id_owner_unique");
            table.small_integer("proxy_failure_limit").default(3);
            table.check(
                "telegram_sessions_proxy_failure_limit_check",
                db::raw!("proxy_failure_limit BETWEEN 1 AND 10"),
            );
        })
        .await?;

    tx.schema()
        .create("telegram_session_proxy_fallbacks", |table| {
            table.big_integer("user_id");
            table.big_integer("session_id");
            table.big_integer("proxy_id");
            table.small_integer("position");

            table.primary(["session_id", "position"]);
            table
                .unique(["session_id", "proxy_id"])
                .name("telegram_session_proxy_fallbacks_session_id_proxy_id_key");
            table.check(
                "telegram_session_proxy_fallbacks_position_check",
                db::raw!("position BETWEEN 1 AND 9"),
            );
            table
                .foreign(["session_id", "user_id"])
                .references("telegram_sessions", ["id", "user_id"])
                .name("telegram_session_proxy_fallbacks_session_id_user_id_fkey")
                .cascade_on_delete();
            table
                .foreign(["proxy_id", "user_id"])
                .references("telegram_proxies", ["id", "user_id"])
                .name("telegram_session_proxy_fallbacks_proxy_id_user_id_fkey")
                .restrict_on_delete();
            table
                .index(["proxy_id", "user_id"])
                .name("telegram_session_proxy_fallback_proxy_idx");
        })
        .await?;

    tx.query(
        "CREATE VIEW telegram_session_proxy_routes AS
        SELECT s.id AS session_id,s.user_id,s.proxy_id,0::smallint AS position
        FROM telegram_sessions s WHERE s.proxy_id IS NOT NULL
        UNION ALL
        SELECT f.session_id,f.user_id,f.proxy_id,f.position
        FROM telegram_session_proxy_fallbacks f
        JOIN telegram_sessions s ON s.id=f.session_id AND s.user_id=f.user_id AND s.proxy_id IS NOT NULL",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE VIEW telegram_session_enabled_proxies AS
        SELECT r.session_id,r.user_id,r.proxy_id,r.position FROM telegram_session_proxy_routes r
        JOIN telegram_proxies p ON p.id=r.proxy_id AND p.user_id=r.user_id AND p.enabled",
    )
    .statement()
    .await?;

    Ok(())
}
