use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    for sql in [
        "CREATE INDEX files_owner_trash_idx ON files(user_id,id DESC) WHERE deleted_at IS NOT NULL",
        "CREATE INDEX directories_owner_trash_idx ON directories(user_id,id DESC) WHERE deleted_at IS NOT NULL",
    ] {
        tx.query(sql).statement().await?;
    }
    Ok(())
}
