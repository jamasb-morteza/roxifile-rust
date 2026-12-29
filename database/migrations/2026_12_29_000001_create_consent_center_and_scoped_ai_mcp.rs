use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("consent_records", |table| {
            table.id();
            table.big_integer("user_id");
            table.string("purpose_key").length(64);
            table.integer("policy_version").default(1);
            table.string("state").length(16);
            table.jsonb("scope_json").default(db::raw!("'{{}}'::jsonb"));
            table.timestamp_tz("granted_at").precision(6).nullable();
            table.timestamp_tz("revoked_at").precision(6).nullable();
            table.big_integer("audit_event_id").nullable();
            table
                .timestamp_tz("created_at")
                .precision(6)
                .default(db::raw!("clock_timestamp()"));
            table
                .timestamp_tz("updated_at")
                .precision(6)
                .default(db::raw!("clock_timestamp()"));

            table.check(
                "consent_records_purpose_key_check",
                db::raw!(
                    "purpose_key IN ('music_taste_insights','selected_file_contributions','ai_processing','ai_model_training','mcp_external_tools')"
                ),
            );
            table.check(
                "consent_records_policy_version_check",
                db::raw!("policy_version >= 1"),
            );
            table.check(
                "consent_records_state_check",
                db::raw!("state IN ('granted','revoked')"),
            );
            table.check(
                "consent_records_scope_json_check",
                db::raw!("jsonb_typeof(scope_json) = 'object' AND octet_length(scope_json::text) <= 4096"),
            );
            table
                .foreign("user_id")
                .references("users", "id")
                .name("consent_records_user_id_fkey")
                .cascade_on_delete();
            table
                .foreign("audit_event_id")
                .references("account_security_audit_logs", "id")
                .name("consent_records_audit_event_id_fkey")
                .null_on_delete();
            table
                .unique(["user_id", "purpose_key", "policy_version"])
                .name("consent_records_user_purpose_version_uq");
            table
                .index(["user_id", "purpose_key", "id"])
                .name("consent_records_user_purpose_idx");
        })
        .await?;

    tx.schema()
        .create("music_taste_pseudonymous_signals", |table| {
            table.id();
            table.big_integer("user_id");
            table.string("pseudonym_hash").length(64);
            table.string("genre").length(64);
            table.string("artist_normalized").length(120);
            table.integer("play_weight");
            table.small_integer("completion_ratio_bp").default(0);
            table
                .timestamp_tz("created_at")
                .precision(6)
                .default(db::raw!("clock_timestamp()"));
            table
                .timestamp_tz("updated_at")
                .precision(6)
                .default(db::raw!("clock_timestamp()"));

            table.check(
                "music_taste_signals_pseudonym_check",
                db::raw!("pseudonym_hash ~ '^[0-9a-f]{{64}}$'"),
            );
            table.check(
                "music_taste_signals_play_weight_check",
                db::raw!("play_weight >= 1"),
            );
            table.check(
                "music_taste_signals_completion_check",
                db::raw!("completion_ratio_bp BETWEEN 0 AND 10000"),
            );
            table
                .foreign("user_id")
                .references("users", "id")
                .name("music_taste_signals_user_id_fkey")
                .cascade_on_delete();
            table
                .unique(["user_id", "genre", "artist_normalized"])
                .name("music_taste_signals_user_genre_artist_uq");
            table
                .index(["pseudonym_hash"])
                .name("music_taste_signals_pseudonym_idx");
        })
        .await?;

    tx.schema()
        .create("music_taste_aggregates", |table| {
            table.id();
            table.string("genre").length(64);
            table.string("artist_normalized").length(120);
            table.integer("contributor_count").default(0);
            table.big_integer("total_play_weight").default(0);
            table
                .timestamp_tz("updated_at")
                .precision(6)
                .default(db::raw!("clock_timestamp()"));

            table.check(
                "music_taste_aggregates_contributor_check",
                db::raw!("contributor_count >= 0"),
            );
            table.check(
                "music_taste_aggregates_weight_check",
                db::raw!("total_play_weight >= 0"),
            );
            table
                .unique(["genre", "artist_normalized"])
                .name("music_taste_aggregates_genre_artist_uq");
        })
        .await?;

    tx.schema()
        .create("voluntary_file_contributions", |table| {
            table.id();
            table.big_integer("user_id");
            table.big_integer("file_id");
            table.boolean("share_metadata_only").default(true);
            table.integer("points_awarded").default(10);
            table.integer("rating_sum").default(0);
            table.integer("rating_count").default(0);
            table.timestamp_tz("revoked_at").precision(6).nullable();
            table
                .timestamp_tz("created_at")
                .precision(6)
                .default(db::raw!("clock_timestamp()"));
            table
                .timestamp_tz("updated_at")
                .precision(6)
                .default(db::raw!("clock_timestamp()"));

            table.check(
                "voluntary_file_contributions_points_check",
                db::raw!("points_awarded >= 0"),
            );
            table.check(
                "voluntary_file_contributions_rating_sum_check",
                db::raw!("rating_sum >= 0"),
            );
            table.check(
                "voluntary_file_contributions_rating_count_check",
                db::raw!("rating_count >= 0"),
            );
            table
                .foreign("user_id")
                .references("users", "id")
                .name("voluntary_file_contributions_user_id_fkey")
                .cascade_on_delete();
            table
                .foreign("file_id")
                .references("files", "id")
                .name("voluntary_file_contributions_file_id_fkey")
                .cascade_on_delete();
            table
                .unique(["user_id", "file_id"])
                .name("voluntary_file_contributions_user_file_uq");
            table
                .index(["user_id", "id"])
                .name("voluntary_file_contributions_user_idx");
        })
        .await?;

    tx.schema()
        .alter("api_personal_tokens", |table| {
            table.string("access_mode").length(24).default("standard_api");
            table.jsonb("scoped_directory_ids").default(db::raw!("'[]'::jsonb"));
            table.boolean("allow_model_training").default(false);
            table.integer("max_uses").nullable();
            table.integer("use_count").default(0);

            table.check(
                "api_personal_tokens_access_mode_check",
                db::raw!(
                    "access_mode IN ('standard_api','ai_per_task','ai_folder_scoped','mcp_read','mcp_read_write')"
                ),
            );
            table.check(
                "api_personal_tokens_scoped_dirs_check",
                db::raw!("jsonb_typeof(scoped_directory_ids) = 'array'"),
            );
            table.check(
                "api_personal_tokens_uses_check",
                db::raw!("(max_uses IS NULL OR max_uses >= 1) AND use_count >= 0"),
            );
        })
        .await?;

    tx.schema()
        .create("ai_mcp_access_audit_logs", |table| {
            table.id();
            table.big_integer("user_id");
            table.big_integer("token_id").nullable();
            table.string("tool_name").length(64);
            table.string("access_mode").length(24);
            table.big_integer("directory_id").nullable();
            table.integer("returned_items_count").default(0);
            table.integer("excluded_protected_count").default(0);
            table.string("status").length(16);
            table.string("reason").length(120).nullable();
            table
                .timestamp_tz("created_at")
                .precision(6)
                .default(db::raw!("clock_timestamp()"));

            table.check(
                "ai_mcp_access_audit_logs_status_check",
                db::raw!("status IN ('allowed','denied')"),
            );
            table.check(
                "ai_mcp_access_audit_logs_counts_check",
                db::raw!("returned_items_count >= 0 AND excluded_protected_count >= 0"),
            );
            table
                .foreign("user_id")
                .references("users", "id")
                .name("ai_mcp_access_audit_logs_user_id_fkey")
                .cascade_on_delete();
            table
                .foreign("token_id")
                .references("api_personal_tokens", "id")
                .name("ai_mcp_access_audit_logs_token_id_fkey")
                .null_on_delete();
            table
                .index(["user_id", "id"])
                .name("ai_mcp_access_audit_logs_user_idx");
            table
                .index(["token_id", "id"])
                .name("ai_mcp_access_audit_logs_token_idx");
        })
        .await?;

    Ok(())
}
