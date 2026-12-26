use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("telegram_proxy_probes", |table| {
            table.drop_check("telegram_proxy_probes_layer_check");
            table.check(
                "telegram_proxy_probes_layer_check",
                db::raw!(
                    "layer IN ('dns','tcp','socks5','dc2','mtproto','telegram_api','telegram_web','google','cloudflare','cloudflare_ip','destination_dns','doh','gateway','tcp_retransmissions')"
                ),
            );
            table.small_integer("http_status").nullable();
            table.integer("answer_count").nullable();
            table.big_integer("out_segments").nullable();
            table.big_integer("retransmitted_segments").nullable();

            table.check(
                "telegram_proxy_probes_http_status_check",
                db::raw!("http_status BETWEEN 100 AND 599"),
            );
            table.check(
                "telegram_proxy_probes_answer_count_check",
                db::raw!("answer_count>=0"),
            );
            table.check(
                "telegram_proxy_probes_out_segments_check",
                db::raw!("out_segments>=0"),
            );
            table.check(
                "telegram_proxy_probes_retransmitted_segments_check",
                db::raw!("retransmitted_segments>=0"),
            );
            table.check(
                "proxy_http_evidence_layer",
                db::raw!(
                    "http_status IS NULL OR layer IN ('telegram_api','telegram_web','google','cloudflare','cloudflare_ip','doh')"
                ),
            );
            table.check(
                "proxy_dns_evidence_layer",
                db::raw!("answer_count IS NULL OR layer IN ('destination_dns','doh')"),
            );
            table.check(
                "proxy_tcp_evidence_layer",
                db::raw!(
                    "(out_segments IS NULL)=(retransmitted_segments IS NULL) AND (out_segments IS NULL OR layer='tcp_retransmissions')"
                ),
            );
        })
        .await?;

    Ok(())
}
