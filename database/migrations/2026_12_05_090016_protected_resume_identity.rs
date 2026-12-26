use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("upload_transfers", |table| {
            table.binary("protected_committed_sha256").nullable();
            table.boolean("protected_resume_legacy").default(false);
        })
        .await?;

    // Only the prior full-file receipt is proof of the complete prefix.
    // Incomplete historical bytes cannot be certified by hashing them now.
    tx.query("UPDATE upload_transfers SET
        protected_committed_sha256=protected_verified_sha256,
        protected_resume_legacy=(protected_verified_sha256 IS NULL)
        WHERE protected_header IS NOT NULL AND ingress_bytes>0")
        .statement()
        .await?;

    tx.schema()
        .alter("upload_transfers", |table| {
            table.check(
                "protected_resume_receipt",
                db::raw!(
                    "(protected_header IS NULL AND protected_committed_sha256 IS NULL AND NOT protected_resume_legacy) \
                    OR (protected_header IS NOT NULL AND ( \
                        (ingress_bytes=0 AND protected_committed_sha256 IS NULL AND NOT protected_resume_legacy) \
                        OR (ingress_bytes>0 AND ( \
                            (protected_resume_legacy AND protected_committed_sha256 IS NULL AND protected_verified_sha256 IS NULL) \
                            OR (NOT protected_resume_legacy AND protected_committed_sha256 IS NOT NULL \
                                AND octet_length(protected_committed_sha256)=32 \
                                AND (ingress_bytes<total_bytes OR (protected_verified_sha256 IS NOT NULL \
                                    AND protected_committed_sha256=protected_verified_sha256)))))))"
                ),
            );
        })
        .await?;

    Ok(())
}
