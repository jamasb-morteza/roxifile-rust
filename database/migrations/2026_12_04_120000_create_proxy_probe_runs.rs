use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("telegram_proxy_probe_admission", |table| {
            table.boolean("singleton").primary().default(true);
            table.check(
                "telegram_proxy_probe_admission_singleton_check",
                db::raw!("singleton"),
            );
        })
        .await?;

    tx.query("INSERT INTO telegram_proxy_probe_admission(singleton) VALUES(true)")
        .statement()
        .await?;

    tx.schema()
        .create("telegram_proxy_probe_runs", |table| {
            table.uuid("token").primary();
            table.big_integer("proxy_id");
            table.big_integer("user_id");
            table.big_integer("revision");
            table.text("source");
            table.text("mode");
            table.text("state");
            table.text("result").nullable();
            table.text("failure_layer").nullable();
            table.text("failure_code").nullable();
            table.timestamp_tz("started_at").precision(6);
            table.timestamp_tz("deadline_at").precision(6);
            table.timestamp_tz("finished_at").precision(6).nullable();
            table.big_integer("duration_ms").nullable();

            table.check(
                "telegram_proxy_probe_runs_revision_check",
                db::raw!("revision>0"),
            );
            table.check(
                "telegram_proxy_probe_runs_source_check",
                db::raw!("source IN ('manual','scheduled','legacy')"),
            );
            table.check(
                "telegram_proxy_probe_runs_mode_check",
                db::raw!("mode IN ('basic','extended','legacy')"),
            );
            table.check(
                "telegram_proxy_probe_runs_state_check",
                db::raw!(
                    "state IN ('running','completed','interrupted','superseded','configuration_error')"
                ),
            );
            table.check(
                "telegram_proxy_probe_runs_result_check",
                db::raw!("result IN ('reachable','unreachable','unknown')"),
            );
            table.check(
                "telegram_proxy_probe_runs_failure_layer_check",
                db::raw!("failure_layer IN ('dns','tcp','socks5','dc2','mtproto')"),
            );
            table.check(
                "telegram_proxy_probe_runs_failure_code_check",
                db::raw!("failure_code IN ('failed','timeout','auth_rejected')"),
            );
            table.check(
                "telegram_proxy_probe_runs_duration_ms_check",
                db::raw!("duration_ms>=0"),
            );
            table.check(
                "telegram_proxy_probe_runs_check",
                db::raw!("(state='running')=(finished_at IS NULL)"),
            );
            table.check(
                "telegram_proxy_probe_runs_check1",
                db::raw!("(state='completed')=(result IS NOT NULL)"),
            );
            table.check(
                "telegram_proxy_probe_runs_check2",
                db::raw!("(failure_layer IS NULL)=(failure_code IS NULL)"),
            );
            table.check(
                "telegram_proxy_probe_runs_check3",
                db::raw!("failure_code IS NULL OR (state='completed' AND result='unreachable')"),
            );
            table
                .foreign(["proxy_id", "user_id"])
                .references("telegram_proxies", ["id", "user_id"])
                .name("telegram_proxy_probe_runs_proxy_id_user_id_fkey")
                .cascade_on_delete();
        })
        .await?;

    tx.query("CREATE UNIQUE INDEX telegram_proxy_running_once_idx ON telegram_proxy_probe_runs(proxy_id) WHERE state='running'")
        .statement()
        .await?;
    tx.query("CREATE INDEX telegram_proxy_running_deadline_idx ON telegram_proxy_probe_runs(deadline_at) WHERE state='running'")
        .statement()
        .await?;
    tx.query("CREATE INDEX telegram_proxy_run_history_idx ON telegram_proxy_probe_runs(proxy_id,revision,started_at DESC,token DESC)")
        .statement()
        .await?;

    // Previous layer samples are evidence, not proof of an observed attempt
    // duration. Group existing tokens without inventing timing or source.
    tx.query("INSERT INTO telegram_proxy_probe_runs(token,proxy_id,user_id,revision,source,mode,state,result,started_at,deadline_at,finished_at)
        SELECT probe_token,proxy_id,user_id,revision,'legacy','legacy','completed',
        CASE WHEN bool_or(layer='mtproto' AND outcome='ok') THEN 'reachable'
            WHEN bool_or(layer IN ('dns','tcp','socks5','dc2','mtproto') AND outcome IN ('failed','timeout','auth_rejected')) THEN 'unreachable'
            ELSE 'unknown' END,
        min(started_at),max(finished_at),max(finished_at)
        FROM telegram_proxy_probes GROUP BY probe_token,proxy_id,user_id,revision")
        .statement()
        .await?;

    // Preserve an old worker's cooldown, but do not pretend its lost evidence
    // was a failed network probe. Deploy with old probe runners stopped.
    tx.query("UPDATE telegram_proxies SET probe_token=NULL WHERE probe_token IS NOT NULL")
        .statement()
        .await?;

    Ok(())
}
