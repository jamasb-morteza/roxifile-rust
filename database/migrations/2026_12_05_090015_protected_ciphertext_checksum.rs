use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    // Existing size-only staging is not evidence of ciphertext identity.
    // Preserve it for cancellation/expiry, never silently certify it.
    tx.query("ALTER TABLE upload_transfers
        ADD COLUMN protected_verified_sha256 BYTEA,
        ADD COLUMN protected_checksum_verified_at TIMESTAMPTZ,
        ADD COLUMN protected_size_only_legacy BOOLEAN NOT NULL DEFAULT false").statement().await?;
    tx.query("UPDATE upload_transfers SET protected_size_only_legacy=true
        WHERE protected_header IS NOT NULL AND ingress_bytes=total_bytes").statement().await?;
    tx.query("ALTER TABLE upload_transfers ADD CONSTRAINT protected_checksum_receipt CHECK (
        (protected_header IS NULL AND NOT protected_size_only_legacy
            AND protected_verified_sha256 IS NULL AND protected_checksum_verified_at IS NULL)
        OR (protected_header IS NOT NULL AND (
            (ingress_bytes<total_bytes AND NOT protected_size_only_legacy
                AND protected_verified_sha256 IS NULL AND protected_checksum_verified_at IS NULL)
            OR (ingress_bytes=total_bytes AND protected_size_verified_at IS NOT NULL AND (
                (protected_size_only_legacy AND protected_verified_sha256 IS NULL AND protected_checksum_verified_at IS NULL)
                OR (NOT protected_size_only_legacy AND protected_verified_sha256 IS NOT NULL
                    AND octet_length(protected_verified_sha256)=32
                    AND protected_verified_sha256=expected_ciphertext_sha256
                    AND protected_checksum_verified_at IS NOT NULL))))))").statement().await?;
    Ok(())
}
