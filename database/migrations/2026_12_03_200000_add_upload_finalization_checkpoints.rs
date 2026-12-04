use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query("CREATE TABLE upload_provider_generations (
        transfer_id BIGINT NOT NULL REFERENCES upload_transfers(id) ON DELETE RESTRICT,
        generation BIGINT NOT NULL CHECK (generation > 0),
        provider_upload_id TEXT NOT NULL CHECK (length(provider_upload_id) BETWEEN 1 AND 256),
        PRIMARY KEY (transfer_id,generation),
        UNIQUE (transfer_id,provider_upload_id)
    )").statement().await?;
    tx.query("INSERT INTO upload_provider_generations (transfer_id,generation,provider_upload_id) SELECT id,generation,provider_upload_id FROM upload_transfers WHERE provider_upload_id IS NOT NULL").statement().await?;
    tx.query("ALTER TABLE upload_transfers
        ADD COLUMN publication_key TEXT UNIQUE,
        ADD COLUMN destination_key TEXT,
        ADD COLUMN source_digest BYTEA,
        ADD COLUMN verified_digest BYTEA,
        ADD COLUMN verified_bytes BIGINT,
        ADD COLUMN cancellation_settled_at TIMESTAMPTZ(6),
        ADD COLUMN cleanup_requested_at TIMESTAMPTZ(6),
        ADD COLUMN cleaned_at TIMESTAMPTZ(6),
        ADD CONSTRAINT upload_publication_intent_check CHECK (
            (publication_key IS NULL AND destination_key IS NULL AND source_digest IS NULL)
            OR (publication_key IS NOT NULL AND destination_key IS NOT NULL AND source_digest IS NOT NULL
                AND length(publication_key) BETWEEN 1 AND 256 AND length(destination_key) BETWEEN 1 AND 512
                AND octet_length(source_digest)=32)),
        ADD CONSTRAINT upload_publication_required_check CHECK (
            state NOT IN ('publishing','verifying','needs_review','completed') OR publication_key IS NOT NULL),
        ADD CONSTRAINT upload_observed_file_check CHECK (
            state NOT IN ('verifying','completed') OR (file_identifier IS NOT NULL AND length(file_identifier) BETWEEN 1 AND 512)),
        ADD CONSTRAINT upload_verified_evidence_check CHECK (
            (destination_verified_at IS NULL AND verified_digest IS NULL AND verified_bytes IS NULL)
            OR (state='completed' AND destination_verified_at IS NOT NULL AND verified_digest IS NOT NULL
                AND verified_bytes IS NOT NULL AND verified_bytes=total_bytes AND verified_digest=source_digest)),
        ADD CONSTRAINT upload_cancel_settlement_check CHECK (
            (state='cancelled') = (cancellation_settled_at IS NOT NULL)),
        ADD CONSTRAINT upload_cleanup_evidence_check CHECK (
            (spool_state='retained' AND cleanup_requested_at IS NULL AND cleaned_at IS NULL)
            OR (spool_state='cleanup_pending' AND cleanup_requested_at IS NOT NULL AND cleaned_at IS NULL)
            OR (spool_state='cleaned' AND cleanup_requested_at IS NOT NULL AND cleaned_at IS NOT NULL))
    ").statement().await?;
    Ok(())
}
