use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // Existing size-only staging is not evidence of ciphertext identity.
    // Preserve it for cancellation/expiry, never silently certify it.
    tx.schema()
        .alter("upload_transfers", |table| {
            table.binary("protected_verified_sha256").nullable();
        })
        .await?;
    tx.query("ALTER TABLE upload_transfers ADD COLUMN protected_checksum_verified_at TIMESTAMPTZ")
        .statement()
        .await?;
    tx.schema()
        .alter("upload_transfers", |table| {
            table.boolean("protected_size_only_legacy").default(false);
        })
        .await?;

    tx.query("UPDATE upload_transfers SET protected_size_only_legacy=true
        WHERE protected_header IS NOT NULL AND ingress_bytes=total_bytes")
        .statement()
        .await?;

    tx.schema()
        .alter("upload_transfers", |table| {
            table.check(
                "protected_checksum_receipt",
                db::raw!(
                    "(protected_header IS NULL AND NOT protected_size_only_legacy \
                        AND protected_verified_sha256 IS NULL AND protected_checksum_verified_at IS NULL) \
                    OR (protected_header IS NOT NULL AND ( \
                        (ingress_bytes<total_bytes AND NOT protected_size_only_legacy \
                            AND protected_verified_sha256 IS NULL AND protected_checksum_verified_at IS NULL) \
                        OR (ingress_bytes=total_bytes AND protected_size_verified_at IS NOT NULL AND ( \
                            (protected_size_only_legacy AND protected_verified_sha256 IS NULL AND protected_checksum_verified_at IS NULL) \
                            OR (NOT protected_size_only_legacy AND protected_verified_sha256 IS NOT NULL \
                                AND octet_length(protected_verified_sha256)=32 \
                                AND protected_verified_sha256=expected_ciphertext_sha256 \
                                AND protected_checksum_verified_at IS NOT NULL)))))"
                ),
            );
        })
        .await?;

    Ok(())
}
