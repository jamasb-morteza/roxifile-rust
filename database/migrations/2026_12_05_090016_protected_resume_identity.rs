use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query("ALTER TABLE upload_transfers
        ADD COLUMN protected_committed_sha256 BYTEA,
        ADD COLUMN protected_resume_legacy BOOLEAN NOT NULL DEFAULT false").statement().await?;
    // Only the prior full-file receipt is proof of the complete prefix.
    // Incomplete historical bytes cannot be certified by hashing them now.
    tx.query("UPDATE upload_transfers SET
        protected_committed_sha256=protected_verified_sha256,
        protected_resume_legacy=(protected_verified_sha256 IS NULL)
        WHERE protected_header IS NOT NULL AND ingress_bytes>0").statement().await?;
    tx.query("ALTER TABLE upload_transfers ADD CONSTRAINT protected_resume_receipt CHECK (
        (protected_header IS NULL AND protected_committed_sha256 IS NULL AND NOT protected_resume_legacy)
        OR (protected_header IS NOT NULL AND (
            (ingress_bytes=0 AND protected_committed_sha256 IS NULL AND NOT protected_resume_legacy)
            OR (ingress_bytes>0 AND (
                (protected_resume_legacy AND protected_committed_sha256 IS NULL AND protected_verified_sha256 IS NULL)
                OR (NOT protected_resume_legacy AND protected_committed_sha256 IS NOT NULL
                    AND octet_length(protected_committed_sha256)=32
                    AND (ingress_bytes<total_bytes OR (protected_verified_sha256 IS NOT NULL
                        AND protected_committed_sha256=protected_verified_sha256))))))))").statement().await?;
    Ok(())
}
