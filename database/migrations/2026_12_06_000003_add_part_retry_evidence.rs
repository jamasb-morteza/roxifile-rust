use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // No historical unacknowledged attempt is presumed safe to replay.
    // Deploy with forwarding workers drained; older binaries cannot enforce this contract.
    tx.schema()
        .alter("upload_transfer_parts", |table| {
            table.text("retry_evidence").nullable();
            table.check(
                "upload_transfer_parts_check1",
                db::raw!(
                    "retry_evidence IS NULL OR (acknowledged_at IS NULL AND retry_evidence IN \
                    ('network_before_dispatch','proxy_before_dispatch','temporary_provider','rate_limited'))"
                ),
            );
        })
        .await?;

    tx.query("CREATE INDEX upload_parts_unresolved_idx ON upload_transfer_parts (transfer_id,generation)
        WHERE acknowledged_at IS NULL AND retry_evidence IS NULL")
        .statement()
        .await?;

    tx.query("UPDATE upload_transfers t SET state='paused',fence=fence+1,manual_retry_fence=NULL,retry_at=NULL,updated_at=clock_timestamp()
        WHERE t.state IN ('queued','transferring','retry_waiting','paused') AND t.lease_owner IS NULL
        AND EXISTS(SELECT 1 FROM telegram_upload_bindings b WHERE b.transfer_id=t.id)
        AND EXISTS(SELECT 1 FROM upload_transfer_parts p WHERE p.transfer_id=t.id AND p.generation=t.generation AND p.acknowledged_at IS NULL)")
        .statement()
        .await?;

    Ok(())
}
