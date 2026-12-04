use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE upload_transfers
            ADD COLUMN tus_enabled BOOLEAN NOT NULL DEFAULT FALSE,
            ADD COLUMN tus_id UUID NOT NULL DEFAULT gen_random_uuid(),
            ADD COLUMN tus_expires_at TIMESTAMPTZ(6),
            ADD COLUMN tus_metadata TEXT NOT NULL DEFAULT '',
            ADD COLUMN tus_terminated_at TIMESTAMPTZ(6),
            ADD COLUMN ingress_fence BIGINT NOT NULL DEFAULT 0 CHECK (ingress_fence >= 0),
            ADD COLUMN ingress_lease_owner VARCHAR(128),
            ADD COLUMN ingress_lease_expires_at TIMESTAMPTZ(6),
            ADD CONSTRAINT upload_transfers_tus_id_unique UNIQUE (tus_id),
            ADD CONSTRAINT upload_transfers_tus_expiry_check CHECK (tus_enabled = (tus_expires_at IS NOT NULL)),
            ADD CONSTRAINT upload_transfers_tus_metadata_check CHECK (tus_enabled OR (tus_metadata = '' AND tus_terminated_at IS NULL)),
            ADD CONSTRAINT upload_transfers_ingress_lease_pair_check CHECK ((ingress_lease_owner IS NULL) = (ingress_lease_expires_at IS NULL)),
            ADD CONSTRAINT upload_transfers_ingress_lease_fence_check CHECK (ingress_lease_owner IS NULL OR ingress_fence > 0)"
    )
    .statement()
    .await?;

    tx.query("CREATE INDEX upload_transfers_tus_owner_idx ON upload_transfers (user_id, tus_id) WHERE tus_enabled")
        .statement()
        .await?;
    tx.query("CREATE INDEX upload_transfers_ingress_lease_idx ON upload_transfers (ingress_lease_expires_at) WHERE ingress_lease_expires_at IS NOT NULL")
        .statement()
        .await?;

    Ok(())
}
