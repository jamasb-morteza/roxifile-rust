use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("telegram_drives", |table| {
            table.big_integer("confirmed_sender_id").nullable();
            table.drop_check("telegram_drives_destination_kind_check");
            table.drop_check("telegram_drives_destination_binding_check");
            table.check(
                "telegram_drives_destination_binding_check",
                db::raw!(
                    "(destination_kind = 'saved_messages' AND destination_chat_id IS NULL AND confirmed_sender_id IS NULL) \
                    OR (destination_kind IN ('channel','group') AND destination_chat_id IS NOT NULL AND confirmed_sender_id IS NULL) \
                    OR (destination_kind IN ('private_chat','bot_chat') AND NOT is_default \
                        AND destination_chat_id IS NOT NULL AND destination_chat_id > 0 \
                        AND confirmed_sender_id IS NOT NULL AND confirmed_sender_id > 0 \
                        AND destination_chat_id <> confirmed_sender_id \
                        AND destination_title IS NOT NULL AND trim(destination_title) <> '')"
                ),
            );
        })
        .await?;

    tx.query(
        "CREATE UNIQUE INDEX telegram_drives_session_recipient_unique
         ON telegram_drives (session_id, destination_chat_id) WHERE confirmed_sender_id IS NOT NULL",
    )
    .statement()
    .await?;

    tx.schema()
        .alter("telegram_upload_bindings", |table| {
            table.drop_check("telegram_upload_bindings_destination_check");
            table.drop_check("telegram_upload_bindings_destination_chat_check");
            table.check(
                "telegram_upload_bindings_destination_chat_check",
                db::raw!(
                    "(destination IN ('channel','group') AND destination_chat_id IS NOT NULL AND destination_chat_id <> 0) \
                    OR (destination IN ('saved_messages','chat_import','s3_import') AND destination_chat_id IS NULL) \
                    OR (destination IN ('private_chat','bot_chat') AND destination_chat_id IS NOT NULL \
                        AND destination_chat_id > 0 AND destination_chat_id <> account_id)"
                ),
            );
        })
        .await?;

    Ok(())
}
