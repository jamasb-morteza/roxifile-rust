use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE telegram_sessions ADD CONSTRAINT telegram_sessions_id_owner_unique UNIQUE (id,user_id),
        ADD COLUMN proxy_failure_limit SMALLINT NOT NULL DEFAULT 3 CHECK (proxy_failure_limit BETWEEN 1 AND 10)",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE TABLE telegram_session_proxy_fallbacks (
        user_id BIGINT NOT NULL,
        session_id BIGINT NOT NULL,
        proxy_id BIGINT NOT NULL,
        position SMALLINT NOT NULL CHECK (position BETWEEN 1 AND 9),
        PRIMARY KEY (session_id, position),
        UNIQUE (session_id, proxy_id),
        FOREIGN KEY (session_id, user_id) REFERENCES telegram_sessions(id, user_id) ON DELETE CASCADE,
        FOREIGN KEY (proxy_id, user_id) REFERENCES telegram_proxies(id, user_id) ON DELETE RESTRICT
    )",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE INDEX telegram_session_proxy_fallback_proxy_idx ON telegram_session_proxy_fallbacks(proxy_id,user_id)",
    )
    .statement()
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
