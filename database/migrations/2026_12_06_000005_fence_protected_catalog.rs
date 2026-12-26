use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // Until Phase 14 introduces a separate protected catalog contract,
    // a registered ciphertext transfer must never become an ordinary object.
    // A real FK, rather than a cross-table CHECK or SELECT-only trigger,
    // also fences concurrent changes to the parent registration.
    tx.schema()
        .alter("upload_transfers", |table| {
            table
                .boolean("ordinary_catalog_eligible")
                .nullable()
                .stored_as(db::raw!("protected_header IS NULL"));
            table
                .unique(["id", "user_id", "ordinary_catalog_eligible"])
                .name("upload_transfers_catalog_eligibility_unique");
        })
        .await?;

    tx.schema()
        .alter("storage_objects", |table| {
            table
                .boolean("ordinary_catalog_eligible")
                .nullable()
                .stored_as(db::raw!("true"));
            table
                .foreign(["id", "user_id", "ordinary_catalog_eligible"])
                .references("upload_transfers", ["id", "user_id", "ordinary_catalog_eligible"])
                .name("storage_objects_ordinary_transfer_fk")
                .restrict_on_update()
                .restrict_on_delete();
        })
        .await?;

    Ok(())
}
