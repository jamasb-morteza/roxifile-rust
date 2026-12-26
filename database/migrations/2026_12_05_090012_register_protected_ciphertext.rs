use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // Registration-only phase: a protected descriptor cannot enter the
    // ordinary plaintext ingress or worker pipeline, even via internal SQL.
    tx.schema()
        .alter("upload_transfers", |table| {
            table.binary("protected_header").nullable();
            table.binary("expected_ciphertext_sha256").nullable();
            table.text("protected_filename").nullable();
            table.jsonb("protected_metadata").nullable();
            table.text("protected_plaintext_mime").nullable();

            table.check(
                "protected_registration_shape",
                db::raw!(
                    "(protected_header IS NULL AND expected_ciphertext_sha256 IS NULL AND protected_filename IS NULL \
                        AND protected_metadata IS NULL AND protected_plaintext_mime IS NULL) \
                    OR (protected_header IS NOT NULL AND octet_length(protected_header)=64 \
                        AND expected_ciphertext_sha256 IS NOT NULL AND octet_length(expected_ciphertext_sha256)=32 \
                        AND protected_filename IS NOT NULL AND octet_length(protected_filename) BETWEEN 1 AND 255 \
                        AND (protected_metadata IS NULL OR (jsonb_typeof(protected_metadata)='object' AND protected_plaintext_mime IS NULL)) \
                        AND tus_enabled AND total_bytes>=80 AND tus_metadata='')"
                ),
            );
            table.check(
                "protected_registration_only",
                db::raw!(
                    "protected_header IS NULL OR (ingress_bytes=0 AND confirmed_bytes=0 \
                        AND (lease_owner IS NULL OR (state IN ('cancelled','failed') AND spool_state='cleanup_pending')) \
                        AND ingress_lease_owner IS NULL \
                        AND provider_upload_id IS NULL AND publication_key IS NULL \
                        AND state IN ('queued','cancellation_requested','cancelled','failed'))"
                ),
            );
        })
        .await?;

    Ok(())
}
