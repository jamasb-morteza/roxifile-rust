use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("telegram_proxy_probes", |table| {
            table.drop_check("telegram_proxy_probes_layer_check");
            table.check(
                "telegram_proxy_probes_layer_check",
                db::raw!(
                    "layer IN ('dns','tcp','socks5','http_connect','dc2','mtproto',\
                    'telegram_api','telegram_web','google','cloudflare','cloudflare_ip',\
                    'destination_dns','doh','gateway','tcp_retransmissions')"
                ),
            );
        })
        .await?;

    tx.schema()
        .alter("telegram_proxy_probe_runs", |table| {
            table.drop_check("telegram_proxy_probe_runs_failure_layer_check");
            table.check(
                "telegram_proxy_probe_runs_failure_layer_check",
                db::raw!("failure_layer IN ('dns','tcp','socks5','http_connect','dc2','mtproto')"),
            );
        })
        .await?;

    Ok(())
}
