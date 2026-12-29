use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("media_track_dossiers", |table| {
            table.big_integer("track_id").primary();
            table.big_integer("user_id");
            table.boolean("is_public_showcase").default(false);
            table.string("headline").length(200).default("");
            table.text("story").default("");
            table.text("artist_bio").default("");
            table.jsonb("fun_facts_json").default(db::raw!("'[]'::jsonb"));
            table.jsonb("credits_json").default(db::raw!("'[]'::jsonb"));
            table.small_integer("release_year").nullable();
            table.string("mood").length(64).default("");
            table.string("instruments").length(200).default("");
            table.text("lyrics").default("");
            table.string("lyrics_format").length(16).default("plain");
            table.timestamp_tz("published_at").precision(6).nullable();
            table
                .timestamp_tz("created_at")
                .precision(6)
                .default(db::raw!("clock_timestamp()"));
            table
                .timestamp_tz("updated_at")
                .precision(6)
                .default(db::raw!("clock_timestamp()"));

            table.check(
                "media_track_dossiers_story_len_check",
                db::raw!("octet_length(story) <= 16384"),
            );
            table.check(
                "media_track_dossiers_bio_len_check",
                db::raw!("octet_length(artist_bio) <= 8192"),
            );
            table.check(
                "media_track_dossiers_fun_facts_check",
                db::raw!("jsonb_typeof(fun_facts_json) = 'array' AND octet_length(fun_facts_json::text) <= 8192"),
            );
            table.check(
                "media_track_dossiers_credits_check",
                db::raw!("jsonb_typeof(credits_json) = 'array' AND octet_length(credits_json::text) <= 4096"),
            );
            table.check(
                "media_track_dossiers_year_check",
                db::raw!("release_year IS NULL OR release_year BETWEEN 1850 AND 2100"),
            );
            table.check(
                "media_track_dossiers_lyrics_len_check",
                db::raw!("octet_length(lyrics) <= 32768"),
            );
            table.check(
                "media_track_dossiers_lyrics_fmt_check",
                db::raw!("lyrics_format IN ('plain','lrc')"),
            );
            table
                .foreign("track_id")
                .references("media_tracks", "id")
                .name("media_track_dossiers_track_id_fkey")
                .cascade_on_delete();
            table
                .foreign("user_id")
                .references("users", "id")
                .name("media_track_dossiers_user_id_fkey")
                .cascade_on_delete();
            table
                .index(["is_public_showcase", "published_at"])
                .name("media_track_dossiers_showcase_idx");
            table
                .index(["user_id", "updated_at"])
                .name("media_track_dossiers_owner_idx");
        })
        .await?;

    tx.schema()
        .create("media_track_comments", |table| {
            table.id();
            table.big_integer("track_id");
            table.big_integer("user_id");
            table.text("body");
            table.integer("timestamp_seconds").nullable();
            table
                .timestamp_tz("created_at")
                .precision(6)
                .default(db::raw!("clock_timestamp()"));
            table
                .timestamp_tz("updated_at")
                .precision(6)
                .default(db::raw!("clock_timestamp()"));

            table.check(
                "media_track_comments_body_check",
                db::raw!("length(btrim(body)) > 0 AND octet_length(body) <= 2000"),
            );
            table.check(
                "media_track_comments_ts_check",
                db::raw!("timestamp_seconds IS NULL OR (timestamp_seconds >= 0 AND timestamp_seconds <= 86400)"),
            );
            table
                .foreign("track_id")
                .references("media_tracks", "id")
                .name("media_track_comments_track_id_fkey")
                .cascade_on_delete();
            table
                .foreign("user_id")
                .references("users", "id")
                .name("media_track_comments_user_id_fkey")
                .cascade_on_delete();
            table
                .index(["track_id", "id"])
                .name("media_track_comments_track_idx");
            table
                .index(["user_id", "id"])
                .name("media_track_comments_user_idx");
        })
        .await?;

    tx.schema()
        .create("media_track_showcase_reactions", |table| {
            table.id();
            table.big_integer("track_id");
            table.big_integer("user_id");
            table.boolean("liked").default(false);
            table.small_integer("rating").nullable();
            table
                .timestamp_tz("created_at")
                .precision(6)
                .default(db::raw!("clock_timestamp()"));
            table
                .timestamp_tz("updated_at")
                .precision(6)
                .default(db::raw!("clock_timestamp()"));

            table.check(
                "media_track_showcase_reactions_rating_check",
                db::raw!("rating IS NULL OR rating BETWEEN 1 AND 5"),
            );
            table
                .foreign("track_id")
                .references("media_tracks", "id")
                .name("media_track_showcase_reactions_track_id_fkey")
                .cascade_on_delete();
            table
                .foreign("user_id")
                .references("users", "id")
                .name("media_track_showcase_reactions_user_id_fkey")
                .cascade_on_delete();
            table
                .unique(["track_id", "user_id"])
                .name("media_track_showcase_reactions_track_user_uq");
            table
                .index(["track_id"])
                .name("media_track_showcase_reactions_track_idx");
        })
        .await?;

    Ok(())
}
