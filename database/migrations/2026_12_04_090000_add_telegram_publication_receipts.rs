use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("upload_transfers", |table| {
            table.integer("telegram_message_id").nullable();
            table.check(
                "upload_telegram_receipt_check",
                db::raw!(
                    "telegram_message_id IS NULL OR (telegram_message_id > 0 \
                    AND publication_key IS NOT NULL AND destination_key IS NOT NULL \
                    AND state IN ('publishing','verifying','needs_review','completed'))"
                ),
            );
        })
        .await?;

    // Existing verified/observed locators already contain a positive message ID.
    // Backfill only canonical, owner-bound Saved Messages locators.
    tx.query("UPDATE upload_transfers t
        SET telegram_message_id=split_part(t.file_identifier,':',4)::integer
        FROM telegram_upload_bindings b
        WHERE b.transfer_id=t.id AND b.user_id=t.user_id
        AND t.destination_key='telegram:saved_messages:' || b.account_id::text
        AND t.file_identifier ~ ('^telegram:saved_messages:' || b.account_id::text || ':[1-9][0-9]{0,9}:-?[0-9]+:' || b.dc_id::text || '$')
        AND CASE WHEN split_part(t.file_identifier,':',4) ~ '^[1-9][0-9]{0,9}$'
            THEN split_part(t.file_identifier,':',4)::bigint BETWEEN 1 AND 2147483647 ELSE false END
        AND t.state IN ('publishing','verifying','needs_review','completed')")
        .statement()
        .await?;

    tx.query("CREATE UNIQUE INDEX upload_telegram_receipt_destination_unique
        ON upload_transfers(destination_key,telegram_message_id)
        WHERE telegram_message_id IS NOT NULL")
        .statement()
        .await?;

    Ok(())
}
