use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query("CREATE TABLE telegram_proxies (
        id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
        user_id BIGINT NOT NULL REFERENCES users(id) ON DELETE RESTRICT,
        name TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 64),
        encrypted_route TEXT NOT NULL,
        revision BIGINT NOT NULL DEFAULT 1 CHECK (revision>0),
        enabled BOOLEAN NOT NULL DEFAULT true,
        scheduled BOOLEAN NOT NULL DEFAULT false,
        next_probe_at TIMESTAMPTZ(6) NOT NULL DEFAULT clock_timestamp(),
        probe_token UUID,
        UNIQUE(user_id,name), UNIQUE(id,user_id)
    )")
        .statement()
        .await?;

    tx.schema()
        .alter("telegram_sessions", |table| {
            table.big_integer("proxy_id").nullable();
            table
                .foreign(["proxy_id", "user_id"])
                .references("telegram_proxies", ["id", "user_id"])
                .name("telegram_session_proxy_owner_fk")
                .restrict_on_delete();
        })
        .await?;

    tx.query("CREATE TABLE telegram_proxy_probes (
        id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
        proxy_id BIGINT NOT NULL, user_id BIGINT NOT NULL,
        revision BIGINT NOT NULL, probe_token UUID NOT NULL, started_at TIMESTAMPTZ(6) NOT NULL,
        finished_at TIMESTAMPTZ(6) NOT NULL DEFAULT clock_timestamp(),
        duration_ms BIGINT NOT NULL CHECK(duration_ms>=0),
        layer TEXT NOT NULL CHECK(layer IN ('dns','tcp','socks5','dc2','mtproto')),
        outcome TEXT NOT NULL CHECK(outcome IN ('ok','failed','timeout','skipped','auth_rejected')),
        FOREIGN KEY(proxy_id,user_id) REFERENCES telegram_proxies(id,user_id) ON DELETE CASCADE
    )")
        .statement()
        .await?;

    tx.query("CREATE INDEX telegram_proxy_probe_history_idx ON telegram_proxy_probes(proxy_id,id DESC)")
        .statement()
        .await?;
    tx.query("CREATE INDEX telegram_proxy_probe_due_idx ON telegram_proxies(next_probe_at,id) WHERE enabled AND scheduled")
        .statement()
        .await?;

    Ok(())
}
