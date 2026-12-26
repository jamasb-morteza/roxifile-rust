use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("telegram_upload_bindings", |table| {
            table.big_integer("destination_chat_id").nullable();
            table.drop_check("telegram_upload_bindings_destination_check");
            table.check(
                "telegram_upload_bindings_destination_check",
                db::raw!("destination IN ('saved_messages', 'channel', 'group', 'chat_import', 's3_import')"),
            );
            table.check(
                "telegram_upload_bindings_destination_chat_check",
                db::raw!(
                    "(destination IN ('channel', 'group') AND destination_chat_id IS NOT NULL AND destination_chat_id <> 0) \
                    OR (destination NOT IN ('channel', 'group') AND destination_chat_id IS NULL)"
                ),
            );
        })
        .await?;

    Ok(())
}
