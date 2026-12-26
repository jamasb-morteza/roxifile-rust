use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("storage_object_deletion_requests", |table| {
            table.text("state").default("pending");
            table.uuid("lease_token").nullable();
            table.timestamp_tz("lease_expires_at").precision(6).nullable();
            table.timestamp_tz("dispatched_at").precision(6).nullable();
            table.text("dispatched_locator").nullable();
            table.timestamp_tz("acknowledged_at").precision(6).nullable();
            table.timestamp_tz("verified_at").precision(6).nullable();
            table.timestamp_tz("reclaimed_at").precision(6).nullable();

            table.check(
                "storage_object_deletion_requests_state_check",
                db::raw!("state IN ('pending','needs_review','verified','reclaimed')"),
            );
            table.check(
                "deletion_lease_pair",
                db::raw!("(lease_token IS NULL)=(lease_expires_at IS NULL)"),
            );
            table.check(
                "deletion_dispatch_state",
                db::raw!("(state='pending')=(dispatched_at IS NULL)"),
            );
            table.check(
                "deletion_dispatch_locator",
                db::raw!("(dispatched_at IS NULL)=(dispatched_locator IS NULL)"),
            );
            table.check(
                "deletion_ack_requires_dispatch",
                db::raw!("acknowledged_at IS NULL OR dispatched_at IS NOT NULL"),
            );
            table.check(
                "deletion_verified_state",
                db::raw!("(state IN ('verified','reclaimed'))=(verified_at IS NOT NULL)"),
            );
            table.check(
                "deletion_reclaimed_state",
                db::raw!("(state='reclaimed')=(reclaimed_at IS NOT NULL)"),
            );
            table.check(
                "deletion_terminal_lease",
                db::raw!("state NOT IN ('verified','reclaimed') OR lease_token IS NULL"),
            );
        })
        .await?;

    tx.query("CREATE INDEX storage_object_deletion_cleanup_idx ON storage_object_deletion_requests(verified_at,object_id) WHERE state='verified'")
        .statement()
        .await?;

    Ok(())
}
