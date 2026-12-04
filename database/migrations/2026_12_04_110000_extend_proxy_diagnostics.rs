use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query("ALTER TABLE telegram_proxy_probes DROP CONSTRAINT telegram_proxy_probes_layer_check,
        ADD CONSTRAINT telegram_proxy_probes_layer_check CHECK(layer IN ('dns','tcp','socks5','dc2','mtproto','telegram_api','telegram_web','google','cloudflare','cloudflare_ip','destination_dns','doh','gateway','tcp_retransmissions')),
        ADD COLUMN http_status SMALLINT CHECK(http_status BETWEEN 100 AND 599),
        ADD COLUMN answer_count INTEGER CHECK(answer_count>=0),
        ADD COLUMN out_segments BIGINT CHECK(out_segments>=0),
        ADD COLUMN retransmitted_segments BIGINT CHECK(retransmitted_segments>=0),
        ADD CONSTRAINT proxy_http_evidence_layer CHECK(http_status IS NULL OR layer IN ('telegram_api','telegram_web','google','cloudflare','cloudflare_ip','doh')),
        ADD CONSTRAINT proxy_dns_evidence_layer CHECK(answer_count IS NULL OR layer IN ('destination_dns','doh')),
        ADD CONSTRAINT proxy_tcp_evidence_layer CHECK((out_segments IS NULL)=(retransmitted_segments IS NULL) AND (out_segments IS NULL OR layer='tcp_retransmissions'))").statement().await?;
    Ok(())
}
