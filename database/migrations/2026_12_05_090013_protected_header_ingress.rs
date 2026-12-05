use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    // Permit only incomplete, local ingress. Completion and forwarding
    // require the subsequent whole-ciphertext integrity gates.
    tx.query("ALTER TABLE upload_transfers
        DROP CONSTRAINT protected_registration_only,
        ADD CONSTRAINT protected_header_ingress_only CHECK (
            protected_header IS NULL OR (ingress_bytes<total_bytes
                AND ingress_bytes<=16777216 AND confirmed_bytes=0
                AND (lease_owner IS NULL OR (state IN ('cancelled','failed') AND spool_state='cleanup_pending'))
                AND provider_upload_id IS NULL AND publication_key IS NULL
                AND state IN ('queued','cancellation_requested','cancelled','failed')
                AND (ingress_lease_owner IS NULL OR state='queued')))").statement().await?;
    Ok(())
}
