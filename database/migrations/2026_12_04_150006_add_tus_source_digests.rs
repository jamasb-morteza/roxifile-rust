use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE upload_transfers ADD COLUMN ingress_integrity TEXT NOT NULL DEFAULT 'legacy'
            CHECK (ingress_integrity IN ('legacy','verified'))",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE TABLE upload_source_part_digests (
            transfer_id BIGINT NOT NULL REFERENCES upload_transfers(id) ON DELETE RESTRICT,
            part_index BIGINT NOT NULL CHECK (part_index BETWEEN 0 AND 4294967295),
            start_byte BIGINT NOT NULL CHECK (start_byte >= 0),
            end_byte BIGINT NOT NULL CHECK (end_byte > start_byte),
            digest BYTEA NOT NULL CHECK (octet_length(digest)=32),
            PRIMARY KEY (transfer_id,part_index)
        )",
    )
    .statement()
    .await?;
    Ok(())
}
