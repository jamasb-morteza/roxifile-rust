use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    // Legacy last_synced_message_id only proves that the newest page was read.
    tx.query(
        "ALTER TABLE media_chats
         ADD COLUMN history_through_id INTEGER CHECK (history_through_id >= 0),
         ADD COLUMN history_before_id INTEGER,
         ADD COLUMN history_peak_id INTEGER,
         ADD CONSTRAINT media_chats_history_window CHECK (
             (history_before_id IS NULL AND history_peak_id IS NULL) OR
             (history_before_id IS NOT NULL AND history_peak_id IS NOT NULL
              AND history_before_id > COALESCE(history_through_id, 0)
              AND history_peak_id >= history_before_id)
         )",
    )
    .statement()
    .await?;
    tx.query(
        "CREATE INDEX media_tracks_owner_chat_idx ON media_tracks (user_id, media_chat_id)
         WHERE media_chat_id IS NOT NULL",
    )
    .statement()
    .await?;
    Ok(())
}
