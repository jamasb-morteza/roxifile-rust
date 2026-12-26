use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // No old protected resource can have complete ingress under 090013.
    // Permit size-checked local completion, never provider dispatch.
    tx.query("ALTER TABLE upload_transfers ADD COLUMN protected_size_verified_at TIMESTAMPTZ")
        .statement()
        .await?;

    tx.schema()
        .alter("upload_transfers", |table| {
            table.drop_check("protected_header_ingress_only");
            table.check(
                "protected_size_ingress_only",
                db::raw!(
                    "(protected_header IS NULL AND protected_size_verified_at IS NULL) \
                    OR (protected_header IS NOT NULL \
                        AND (ingress_bytes=total_bytes)=(protected_size_verified_at IS NOT NULL) \
                        AND ingress_bytes<=16777216 AND confirmed_bytes=0 \
                        AND (lease_owner IS NULL OR (state IN ('cancelled','failed') AND spool_state='cleanup_pending')) \
                        AND provider_upload_id IS NULL AND publication_key IS NULL \
                        AND state IN ('queued','cancellation_requested','cancelled','failed') \
                        AND (ingress_lease_owner IS NULL OR state='queued'))"
                ),
            );
        })
        .await?;

    Ok(())
}
