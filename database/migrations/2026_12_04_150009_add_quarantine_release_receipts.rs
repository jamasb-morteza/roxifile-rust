use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.query("ALTER TABLE source_repairs
        ADD COLUMN release_requested_at TIMESTAMPTZ(6),
        ADD COLUMN released_at TIMESTAMPTZ(6),
        ADD CONSTRAINT source_repairs_release_order CHECK(
            (release_requested_at IS NULL OR (state='completed' AND release_requested_at>=completed_at))
            AND (released_at IS NULL OR (release_requested_at IS NOT NULL AND released_at>=release_requested_at)))")
        .statement().await?;
    Ok(())
}
