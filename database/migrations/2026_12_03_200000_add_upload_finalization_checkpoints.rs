use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("upload_provider_generations", |table| {
            table.big_integer("transfer_id");
            table.big_integer("generation");
            table.text("provider_upload_id");

            table.primary(["transfer_id", "generation"]);
            table
                .unique(["transfer_id", "provider_upload_id"])
                .name("upload_provider_generations_transfer_id_provider_upload_id_key");
            table.check(
                "upload_provider_generations_generation_check",
                db::raw!("generation > 0"),
            );
            table.check(
                "upload_provider_generations_provider_upload_id_check",
                db::raw!("length(provider_upload_id) BETWEEN 1 AND 256"),
            );
            table
                .foreign("transfer_id")
                .references("upload_transfers", "id")
                .name("upload_provider_generations_transfer_id_fkey")
                .restrict_on_delete();
        })
        .await?;

    tx.query("INSERT INTO upload_provider_generations (transfer_id,generation,provider_upload_id) SELECT id,generation,provider_upload_id FROM upload_transfers WHERE provider_upload_id IS NOT NULL")
        .statement()
        .await?;

    tx.schema()
        .alter("upload_transfers", |table| {
            table.text("publication_key").nullable();
            table.text("destination_key").nullable();
            table.binary("source_digest").nullable();
            table.binary("verified_digest").nullable();
            table.big_integer("verified_bytes").nullable();
            table.timestamp_tz("cancellation_settled_at").precision(6).nullable();
            table.timestamp_tz("cleanup_requested_at").precision(6).nullable();
            table.timestamp_tz("cleaned_at").precision(6).nullable();

            table
                .unique("publication_key")
                .name("upload_transfers_publication_key_key");
            table.check(
                "upload_publication_intent_check",
                db::raw!(
                    "(publication_key IS NULL AND destination_key IS NULL AND source_digest IS NULL) \
                    OR (publication_key IS NOT NULL AND destination_key IS NOT NULL AND source_digest IS NOT NULL \
                        AND length(publication_key) BETWEEN 1 AND 256 AND length(destination_key) BETWEEN 1 AND 512 \
                        AND octet_length(source_digest)=32)"
                ),
            );
            table.check(
                "upload_publication_required_check",
                db::raw!(
                    "state NOT IN ('publishing','verifying','needs_review','completed') OR publication_key IS NOT NULL"
                ),
            );
            table.check(
                "upload_observed_file_check",
                db::raw!(
                    "state NOT IN ('verifying','completed') OR (file_identifier IS NOT NULL AND length(file_identifier) BETWEEN 1 AND 512)"
                ),
            );
            table.check(
                "upload_verified_evidence_check",
                db::raw!(
                    "(destination_verified_at IS NULL AND verified_digest IS NULL AND verified_bytes IS NULL) \
                    OR (state='completed' AND destination_verified_at IS NOT NULL AND verified_digest IS NOT NULL \
                        AND verified_bytes IS NOT NULL AND verified_bytes=total_bytes AND verified_digest=source_digest)"
                ),
            );
            table.check(
                "upload_cancel_settlement_check",
                db::raw!("(state='cancelled') = (cancellation_settled_at IS NOT NULL)"),
            );
            table.check(
                "upload_cleanup_evidence_check",
                db::raw!(
                    "(spool_state='retained' AND cleanup_requested_at IS NULL AND cleaned_at IS NULL) \
                    OR (spool_state='cleanup_pending' AND cleanup_requested_at IS NOT NULL AND cleaned_at IS NULL) \
                    OR (spool_state='cleaned' AND cleanup_requested_at IS NOT NULL AND cleaned_at IS NOT NULL)"
                ),
            );
        })
        .await?;

    Ok(())
}
