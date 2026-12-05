use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query("ALTER TABLE source_repairs ADD COLUMN abandoned_at TIMESTAMPTZ(6),
        ADD CONSTRAINT source_repairs_abandon_order CHECK(
            abandoned_at IS NULL OR (state='pending' AND abandoned_at>=started_at
                AND release_requested_at IS NULL AND released_at IS NULL))")
        .statement().await?;
    Ok(())
}
