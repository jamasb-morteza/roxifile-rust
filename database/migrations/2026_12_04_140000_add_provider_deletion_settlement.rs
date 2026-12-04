use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query("ALTER TABLE storage_object_deletion_requests
        ADD COLUMN state TEXT NOT NULL DEFAULT 'pending' CHECK(state IN ('pending','needs_review','verified','reclaimed')),
        ADD COLUMN lease_token UUID,
        ADD COLUMN lease_expires_at TIMESTAMPTZ(6),
        ADD COLUMN dispatched_at TIMESTAMPTZ(6),
        ADD COLUMN dispatched_locator TEXT,
        ADD COLUMN acknowledged_at TIMESTAMPTZ(6),
        ADD COLUMN verified_at TIMESTAMPTZ(6),
        ADD COLUMN reclaimed_at TIMESTAMPTZ(6),
        ADD CONSTRAINT deletion_lease_pair CHECK((lease_token IS NULL)=(lease_expires_at IS NULL)),
        ADD CONSTRAINT deletion_dispatch_state CHECK((state='pending')=(dispatched_at IS NULL)),
        ADD CONSTRAINT deletion_dispatch_locator CHECK((dispatched_at IS NULL)=(dispatched_locator IS NULL)),
        ADD CONSTRAINT deletion_ack_requires_dispatch CHECK(acknowledged_at IS NULL OR dispatched_at IS NOT NULL),
        ADD CONSTRAINT deletion_verified_state CHECK((state IN ('verified','reclaimed'))=(verified_at IS NOT NULL)),
        ADD CONSTRAINT deletion_reclaimed_state CHECK((state='reclaimed')=(reclaimed_at IS NOT NULL)),
        ADD CONSTRAINT deletion_terminal_lease CHECK(state NOT IN ('verified','reclaimed') OR lease_token IS NULL)").statement().await?;
    tx.query("CREATE INDEX storage_object_deletion_cleanup_idx ON storage_object_deletion_requests(verified_at,object_id) WHERE state='verified'").statement().await?;
    Ok(())
}
