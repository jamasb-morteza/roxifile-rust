use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE telegram_proxy_probes
            DROP CONSTRAINT telegram_proxy_probes_layer_check,
            ADD CONSTRAINT telegram_proxy_probes_layer_check CHECK(layer IN (
                'dns','tcp','socks5','http_connect','dc2','mtproto',
                'telegram_api','telegram_web','google','cloudflare','cloudflare_ip',
                'destination_dns','doh','gateway','tcp_retransmissions'
            ))",
    )
    .statement()
    .await?;

    tx.query(
        "ALTER TABLE telegram_proxy_probe_runs
            DROP CONSTRAINT telegram_proxy_probe_runs_failure_layer_check,
            ADD CONSTRAINT telegram_proxy_probe_runs_failure_layer_check CHECK(failure_layer IN (
                'dns','tcp','socks5','http_connect','dc2','mtproto'
            ))",
    )
    .statement()
    .await?;

    Ok(())
}
