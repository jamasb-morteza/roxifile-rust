use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // Legacy last_synced_message_id only proves that the newest page was read.
    tx.schema()
        .alter("media_chats", |table| {
            table.integer("history_through_id").nullable();
            table.integer("history_before_id").nullable();
            table.integer("history_peak_id").nullable();

            table.check(
                "media_chats_history_through_id_check",
                db::raw!("history_through_id >= 0"),
            );
            table.check(
                "media_chats_history_window",
                db::raw!(
                    "(history_before_id IS NULL AND history_peak_id IS NULL) OR \
                    (history_before_id IS NOT NULL AND history_peak_id IS NOT NULL \
                     AND history_before_id > COALESCE(history_through_id, 0) \
                     AND history_peak_id >= history_before_id)"
                ),
            );
        })
        .await?;

    tx.query(
        "CREATE INDEX media_tracks_owner_chat_idx ON media_tracks (user_id, media_chat_id)
         WHERE media_chat_id IS NOT NULL",
    )
    .statement()
    .await?;

    Ok(())
}
