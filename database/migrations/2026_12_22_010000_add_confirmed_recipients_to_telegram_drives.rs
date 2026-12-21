use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "ALTER TABLE telegram_drives
            ADD COLUMN confirmed_sender_id BIGINT,
            DROP CONSTRAINT telegram_drives_destination_kind_check,
            DROP CONSTRAINT telegram_drives_destination_binding_check,
            ADD CONSTRAINT telegram_drives_destination_binding_check CHECK (
                (destination_kind = 'saved_messages' AND destination_chat_id IS NULL AND confirmed_sender_id IS NULL)
                OR (destination_kind IN ('channel','group') AND destination_chat_id IS NOT NULL AND confirmed_sender_id IS NULL)
                OR (destination_kind IN ('private_chat','bot_chat') AND NOT is_default
                    AND destination_chat_id IS NOT NULL AND destination_chat_id > 0
                    AND confirmed_sender_id IS NOT NULL AND confirmed_sender_id > 0
                    AND destination_chat_id <> confirmed_sender_id
                    AND destination_title IS NOT NULL AND trim(destination_title) <> '')
            )",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE UNIQUE INDEX telegram_drives_session_recipient_unique
         ON telegram_drives (session_id, destination_chat_id) WHERE confirmed_sender_id IS NOT NULL",
    )
    .statement()
    .await?;

    tx.query(
        "ALTER TABLE telegram_upload_bindings
            DROP CONSTRAINT telegram_upload_bindings_destination_check,
            DROP CONSTRAINT telegram_upload_bindings_destination_chat_check,
            ADD CONSTRAINT telegram_upload_bindings_destination_chat_check CHECK (
                (destination IN ('channel','group') AND destination_chat_id IS NOT NULL AND destination_chat_id <> 0)
                OR (destination IN ('saved_messages','chat_import','s3_import') AND destination_chat_id IS NULL)
                OR (destination IN ('private_chat','bot_chat') AND destination_chat_id IS NOT NULL
                    AND destination_chat_id > 0 AND destination_chat_id <> account_id)
            )",
    )
    .statement()
    .await?;
    Ok(())
}
