use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query("CREATE TABLE telegram_proxy_probe_admission (
        singleton BOOLEAN PRIMARY KEY DEFAULT true CHECK(singleton)
    )").statement().await?;
    tx.query("INSERT INTO telegram_proxy_probe_admission(singleton) VALUES(true)").statement().await?;
    tx.query("CREATE TABLE telegram_proxy_probe_runs (
        token UUID PRIMARY KEY,
        proxy_id BIGINT NOT NULL,
        user_id BIGINT NOT NULL,
        revision BIGINT NOT NULL CHECK(revision>0),
        source TEXT NOT NULL CHECK(source IN ('manual','scheduled','legacy')),
        mode TEXT NOT NULL CHECK(mode IN ('basic','extended','legacy')),
        state TEXT NOT NULL CHECK(state IN ('running','completed','interrupted','superseded','configuration_error')),
        result TEXT CHECK(result IN ('reachable','unreachable','unknown')),
        failure_layer TEXT CHECK(failure_layer IN ('dns','tcp','socks5','dc2','mtproto')),
        failure_code TEXT CHECK(failure_code IN ('failed','timeout','auth_rejected')),
        started_at TIMESTAMPTZ(6) NOT NULL,
        deadline_at TIMESTAMPTZ(6) NOT NULL,
        finished_at TIMESTAMPTZ(6),
        duration_ms BIGINT CHECK(duration_ms>=0),
        FOREIGN KEY(proxy_id,user_id) REFERENCES telegram_proxies(id,user_id) ON DELETE CASCADE,
        CHECK((state='running')=(finished_at IS NULL)),
        CHECK((state='completed')=(result IS NOT NULL)),
        CHECK((failure_layer IS NULL)=(failure_code IS NULL)),
        CHECK(failure_code IS NULL OR (state='completed' AND result='unreachable'))
    )").statement().await?;
    tx.query("CREATE UNIQUE INDEX telegram_proxy_running_once_idx ON telegram_proxy_probe_runs(proxy_id) WHERE state='running'").statement().await?;
    tx.query("CREATE INDEX telegram_proxy_running_deadline_idx ON telegram_proxy_probe_runs(deadline_at) WHERE state='running'").statement().await?;
    tx.query("CREATE INDEX telegram_proxy_run_history_idx ON telegram_proxy_probe_runs(proxy_id,revision,started_at DESC,token DESC)").statement().await?;
    // Previous layer samples are evidence, not proof of an observed attempt
    // duration. Group existing tokens without inventing timing or source.
    tx.query("INSERT INTO telegram_proxy_probe_runs(token,proxy_id,user_id,revision,source,mode,state,result,started_at,deadline_at,finished_at)
        SELECT probe_token,proxy_id,user_id,revision,'legacy','legacy','completed',
        CASE WHEN bool_or(layer='mtproto' AND outcome='ok') THEN 'reachable'
            WHEN bool_or(layer IN ('dns','tcp','socks5','dc2','mtproto') AND outcome IN ('failed','timeout','auth_rejected')) THEN 'unreachable'
            ELSE 'unknown' END,
        min(started_at),max(finished_at),max(finished_at)
        FROM telegram_proxy_probes GROUP BY probe_token,proxy_id,user_id,revision").statement().await?;
    // Preserve an old worker's cooldown, but do not pretend its lost evidence
    // was a failed network probe. Deploy with old probe runners stopped.
    tx.query("UPDATE telegram_proxies SET probe_token=NULL WHERE probe_token IS NOT NULL").statement().await?;
    Ok(())
}
