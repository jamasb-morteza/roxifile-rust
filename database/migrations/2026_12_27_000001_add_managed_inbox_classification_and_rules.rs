use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("managed_telegram_drives", |table| {
            table.boolean("inbox_import_documents").default(true);
            table.boolean("inbox_import_audio").default(true);
            table.boolean("inbox_import_video").default(true);
            table.boolean("inbox_import_photos").default(true);
            table.boolean("inbox_project_music").default(true);
            table.boolean("inbox_project_gallery").default(true);
            table.text("inbox_duplicate_policy").default("skip");

            table.check(
                "managed_telegram_drives_inbox_duplicate_policy_check",
                db::raw!("inbox_duplicate_policy IN ('skip','keep_both')"),
            );
        })
        .await?;

    tx.schema()
        .alter("managed_telegram_inbox_receipts", |table| {
            table.text("audio_title").nullable();
            table.text("audio_artist").nullable();
            table.integer("audio_duration_seconds").default(0);
            table.big_integer("music_track_id").nullable();
            table.boolean("gallery_projected").default(false);
            table.big_integer("duplicate_of_file_id").nullable();

            table.check(
                "managed_telegram_inbox_receipts_audio_title_check",
                db::raw!("audio_title IS NULL OR char_length(audio_title) <= 255"),
            );
            table.check(
                "managed_telegram_inbox_receipts_audio_artist_check",
                db::raw!("audio_artist IS NULL OR char_length(audio_artist) <= 255"),
            );
            table.check(
                "managed_telegram_inbox_receipts_audio_duration_check",
                db::raw!("audio_duration_seconds >= 0"),
            );
            table.drop_check("managed_telegram_inbox_receipts_state_check");
            table.check(
                "managed_telegram_inbox_receipts_state_check",
                db::raw!(
                    "state IN ('pending','imported','source_missing','quota_exceeded','skipped_oversize','skipped_protected','skipped_echo','skipped_duplicate','skipped_rule','failed')"
                ),
            );
            table
                .foreign("music_track_id")
                .references("media_tracks", "id")
                .name("managed_inbox_receipts_music_track_id_fkey")
                .null_on_delete();
            table
                .foreign("duplicate_of_file_id")
                .references("files", "id")
                .name("managed_inbox_receipts_duplicate_of_file_id_fkey")
                .null_on_delete();
        })
        .await?;

    tx.query(
        "CREATE INDEX managed_inbox_receipts_drive_doc_idx
         ON managed_telegram_inbox_receipts (drive_id, user_id, document_id, id)
         WHERE document_id IS NOT NULL AND state = 'imported'",
    )
    .statement()
    .await?;

    tx.query(
        "UPDATE managed_telegram_inbox_receipts
         SET gallery_projected = TRUE
         WHERE state = 'imported'
           AND NOT is_protected_payload
           AND mime_type <> 'image/svg+xml'
           AND (media_kind IN ('photo', 'video') OR mime_type LIKE 'image/%' OR mime_type LIKE 'video/%')",
    )
    .statement()
    .await?;

    Ok(())
}
