use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("media_playback_sync_state", |table| {
            table.big_integer("user_id").primary();
            table.string("track_identity").length(255).nullable();
            table.big_integer("track_id").nullable();
            table.big_integer("playlist_id").nullable();
            table.big_integer("position_ms").default(0);
            table.jsonb("queue_identities_json").default(db::raw!("'[]'::jsonb"));
            table.string("device_label").length(120).default("");
            table.big_integer("revision").default(1);
            table
                .timestamp_tz("updated_at")
                .precision(6)
                .default(db::raw!("clock_timestamp()"));

            table.check("media_playback_sync_state_pos_check", db::raw!("position_ms >= 0"));
            table.check("media_playback_sync_state_rev_check", db::raw!("revision >= 1"));
            table.check(
                "media_playback_sync_state_queue_check",
                db::raw!("jsonb_typeof(queue_identities_json) = 'array' AND octet_length(queue_identities_json::text) <= 32768"),
            );
            table
                .foreign("user_id")
                .references("users", "id")
                .name("media_playback_sync_state_user_id_fkey")
                .cascade_on_delete();
            table
                .foreign("track_id")
                .references("media_tracks", "id")
                .name("media_playback_sync_state_track_id_fkey")
                .null_on_delete();
            table
                .foreign("playlist_id")
                .references("media_playlists", "id")
                .name("media_playback_sync_state_playlist_id_fkey")
                .null_on_delete();
        })
        .await?;

    Ok(())
}
