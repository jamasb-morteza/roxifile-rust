use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    // Until Phase 14 introduces a separate protected catalog contract,
    // a registered ciphertext transfer must never become an ordinary object.
    // A real FK, rather than a cross-table CHECK or SELECT-only trigger,
    // also fences concurrent changes to the parent registration.
    tx.query("ALTER TABLE upload_transfers
        ADD COLUMN ordinary_catalog_eligible boolean GENERATED ALWAYS AS (protected_header IS NULL) STORED,
        ADD CONSTRAINT upload_transfers_catalog_eligibility_unique UNIQUE(id,user_id,ordinary_catalog_eligible)")
        .statement().await?;
    tx.query("ALTER TABLE storage_objects
        ADD COLUMN ordinary_catalog_eligible boolean GENERATED ALWAYS AS (true) STORED,
        ADD CONSTRAINT storage_objects_ordinary_transfer_fk
            FOREIGN KEY(id,user_id,ordinary_catalog_eligible)
            REFERENCES upload_transfers(id,user_id,ordinary_catalog_eligible) ON UPDATE RESTRICT ON DELETE RESTRICT")
        .statement().await?;
    Ok(())
}
