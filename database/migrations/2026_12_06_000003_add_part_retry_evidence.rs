use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    // No historical unacknowledged attempt is presumed safe to replay.
    // Deploy with forwarding workers drained; older binaries cannot enforce this contract.
    tx.query("ALTER TABLE upload_transfer_parts ADD COLUMN retry_evidence TEXT
        CHECK (retry_evidence IS NULL OR (acknowledged_at IS NULL AND retry_evidence IN
            ('network_before_dispatch','proxy_before_dispatch','temporary_provider','rate_limited')))").statement().await?;
    tx.query("CREATE INDEX upload_parts_unresolved_idx ON upload_transfer_parts (transfer_id,generation)
        WHERE acknowledged_at IS NULL AND retry_evidence IS NULL").statement().await?;
    tx.query("UPDATE upload_transfers t SET state='paused',fence=fence+1,manual_retry_fence=NULL,retry_at=NULL,updated_at=clock_timestamp()
        WHERE t.state IN ('queued','transferring','retry_waiting','paused') AND t.lease_owner IS NULL
        AND EXISTS(SELECT 1 FROM telegram_upload_bindings b WHERE b.transfer_id=t.id)
        AND EXISTS(SELECT 1 FROM upload_transfer_parts p WHERE p.transfer_id=t.id AND p.generation=t.generation AND p.acknowledged_at IS NULL)").statement().await?;
    Ok(())
}
