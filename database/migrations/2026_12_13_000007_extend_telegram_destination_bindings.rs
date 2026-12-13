use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE telegram_upload_bindings
            ADD COLUMN destination_chat_id BIGINT,
            DROP CONSTRAINT telegram_upload_bindings_destination_check,
            ADD CONSTRAINT telegram_upload_bindings_destination_check
                CHECK (destination IN ('saved_messages', 'channel', 'group', 'chat_import', 's3_import')),
            ADD CONSTRAINT telegram_upload_bindings_destination_chat_check
                CHECK (
                    (destination IN ('channel', 'group') AND destination_chat_id IS NOT NULL AND destination_chat_id <> 0)
                    OR (destination NOT IN ('channel', 'group') AND destination_chat_id IS NULL)
                )",
    )
    .statement()
    .await?;

    Ok(())
}
