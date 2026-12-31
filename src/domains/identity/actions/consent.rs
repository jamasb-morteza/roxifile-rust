use super::super::dto::api_tokens::{ResolvedApiToken, validate_token_name};
use super::super::dto::consent::{
    ALL_CONSENT_PURPOSES, AiMcpAuditLogItem, AiMcpPreview, AiMcpTokenSummary, CURRENT_POLICY_VERSION,
    ConsentCenterSummary, ConsentDirectoryOption, ConsentFileOption, ConsentPurposeStatus, ContributionsSummary,
    CreatedAiMcpToken, McpFileItem, McpListFilesResult, MusicTasteSignalSummary, MusicTasteStatus,
    PURPOSE_AI_MODEL_TRAINING, PURPOSE_AI_PROCESSING, PURPOSE_MCP_EXTERNAL_TOOLS, PURPOSE_MUSIC_TASTE_INSIGHTS,
    PURPOSE_SELECTED_FILE_CONTRIBUTIONS, VoluntaryContributionItem, validate_access_mode, validate_purpose_key,
    validate_scope_json, validate_scoped_directory_ids,
};
use super::super::dto::webhooks::hmac_sha256_hex;
use super::api_tokens::{generate_plain_token, hash_token};
use crate::models::{ApiPersonalToken, ApiPersonalTokenPolicy, User};
use laravel::auth::Authorizable;
use laravel::db;
use laravel::model::{create, update};
use laravel::time::{Dates, ToSpan};
use std::collections::BTreeMap;

const MUSIC_WITHDRAWAL_NOTE: &str = "Withdrawing deletes your personal pseudonymized music-taste rows immediately and blocks future syncs. Already-aggregated, non-identifiable genre/artist statistics remain separate from your identity.";

pub fn current_policy_version(purpose_key: &str) -> i32 {
    match purpose_key {
        PURPOSE_MUSIC_TASTE_INSIGHTS
        | PURPOSE_SELECTED_FILE_CONTRIBUTIONS
        | PURPOSE_AI_PROCESSING
        | PURPOSE_AI_MODEL_TRAINING
        | PURPOSE_MCP_EXTERNAL_TOOLS => CURRENT_POLICY_VERSION,
        _ => CURRENT_POLICY_VERSION,
    }
}

async fn insert_audit_event_tx(
    owner: i64,
    event_type: &str,
    summary: &str,
    metadata: serde_json::Value,
) -> laravel::Result<i64> {
    let metadata_json = serde_json::to_string(&metadata)?;
    db::query!(
        "INSERT INTO account_security_audit_logs (actor_user_id, target_user_id, event_type, summary, metadata)
         VALUES ({owner}, {owner}, {event_type}, {summary}, {metadata_json}::jsonb)
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::abort_with(500, "Failed to record consent audit event."))
}

async fn dispatch_audit_recorded(owner: i64, event_type: &str, summary: &str) {
    let _ = crate::events::SecurityAuditRecorded {
        actor_user_id: Some(owner),
        target_user_id: Some(owner),
        event_type: event_type.to_owned(),
        summary: summary.to_owned(),
    }
    .dispatch()
    .await;
}

pub async fn is_purpose_granted_for_version(owner: i64, purpose_key: &str, min_version: i32) -> laravel::Result<bool> {
    let state = db::query!(
        "SELECT state
         FROM consent_records
         WHERE user_id = {owner}
           AND purpose_key = {purpose_key}
           AND policy_version >= {min_version}
         ORDER BY policy_version DESC, id DESC
         LIMIT 1"
    )
    .scalar::<String>()
    .await?;
    Ok(state.as_deref() == Some("granted"))
}

async fn load_purpose_statuses(owner: i64) -> laravel::Result<Vec<ConsentPurposeStatus>> {
    let rows = db::query!(
        "SELECT DISTINCT ON (purpose_key)
                purpose_key, policy_version, state, scope_json,
                floor(extract(epoch FROM granted_at))::bigint AS granted_at_unix,
                floor(extract(epoch FROM revoked_at))::bigint AS revoked_at_unix
         FROM consent_records
         WHERE user_id = {owner}
         ORDER BY purpose_key, policy_version DESC, id DESC"
    )
    .select()
    .await?;

    let mut by_key: BTreeMap<String, ConsentPurposeStatus> = BTreeMap::new();
    for row in rows {
        let key: String = row.try_get("purpose_key")?;
        let current_ver = current_policy_version(&key);
        let accepted_ver: i32 = row.try_get("policy_version")?;
        let state: String = row.try_get("state")?;
        let is_latest_granted = state == "granted" && accepted_ver >= current_ver;
        let requires_reconsent = state == "granted" && accepted_ver < current_ver;
        by_key.insert(
            key.clone(),
            ConsentPurposeStatus {
                purpose_key: key,
                current_policy_version: current_ver,
                accepted_policy_version: Some(accepted_ver),
                state,
                granted: is_latest_granted,
                requires_reconsent,
                scope_json: row.try_get("scope_json")?,
                granted_at_unix: row.try_get::<Option<i64>>("granted_at_unix")?.map(|ts| ts.to_string()),
                revoked_at_unix: row.try_get::<Option<i64>>("revoked_at_unix")?.map(|ts| ts.to_string()),
            },
        );
    }

    Ok(ALL_CONSENT_PURPOSES
        .iter()
        .map(|key| {
            by_key.remove(*key).unwrap_or_else(|| ConsentPurposeStatus {
                purpose_key: (*key).to_owned(),
                current_policy_version: current_policy_version(key),
                accepted_policy_version: None,
                state: "revoked".to_owned(),
                granted: false,
                requires_reconsent: false,
                scope_json: serde_json::json!({}),
                granted_at_unix: None,
                revoked_at_unix: None,
            })
        })
        .collect())
}

async fn load_music_taste_status(owner: i64) -> laravel::Result<MusicTasteStatus> {
    let rows = db::query!(
        "SELECT genre, artist_normalized, play_weight, completion_ratio_bp,
                floor(extract(epoch FROM updated_at))::bigint AS updated_at_unix
         FROM music_taste_pseudonymous_signals
         WHERE user_id = {owner}
         ORDER BY play_weight DESC, id DESC
         LIMIT 50"
    )
    .select()
    .await?;
    let personal_signals = rows
        .into_iter()
        .map(|row| {
            Ok(MusicTasteSignalSummary {
                genre: row.try_get("genre")?,
                artist_normalized: row.try_get("artist_normalized")?,
                play_weight: row.try_get("play_weight")?,
                completion_ratio_bp: row.try_get("completion_ratio_bp")?,
                updated_at_unix: row.try_get::<i64>("updated_at_unix")?.to_string(),
            })
        })
        .collect::<laravel::Result<Vec<_>>>()?;

    let personal_signal_count = db::query!(
        "SELECT (SELECT count(*) FROM music_taste_pseudonymous_signals WHERE user_id = {owner})
                + (SELECT count(*) FROM mobile_music_taste_signals s
                   JOIN consent_records c ON c.id = s.consent_id WHERE c.user_id = {owner})"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0);
    let aggregate_bucket_count = db::query!("SELECT count(*)::bigint FROM music_taste_aggregates")
        .scalar::<i64>()
        .await?
        .unwrap_or(0);

    Ok(MusicTasteStatus {
        personal_signal_count: usize::try_from(personal_signal_count).unwrap_or(0),
        aggregate_bucket_count,
        personal_signals,
        withdrawal_note: MUSIC_WITHDRAWAL_NOTE.to_owned(),
    })
}

fn badges_for_contributions(active_count: usize, total_points: i64) -> Vec<String> {
    let mut badges = Vec::new();
    if active_count >= 1 {
        badges.push("first_contributor".to_owned());
    }
    if active_count >= 3 || total_points >= 50 {
        badges.push("helpful_curator".to_owned());
    }
    if active_count >= 10 || total_points >= 200 {
        badges.push("community_guide".to_owned());
    }
    badges
}

async fn load_contributions_summary(owner: i64) -> laravel::Result<ContributionsSummary> {
    let rows = db::query!(
        "SELECT c.id, c.file_id, f.name AS file_name, c.share_metadata_only,
                c.points_awarded, c.rating_sum, c.rating_count,
                floor(extract(epoch FROM c.created_at))::bigint AS created_at_unix
         FROM voluntary_file_contributions c
         JOIN files f ON f.id = c.file_id AND f.user_id = c.user_id
         WHERE c.user_id = {owner}
           AND c.revoked_at IS NULL
           AND f.deleted_at IS NULL
         ORDER BY c.id DESC
         LIMIT 100"
    )
    .select()
    .await?;

    let mut total_points: i64 = 0;
    let mut items = Vec::with_capacity(rows.len());
    for row in rows {
        let points_awarded: i32 = row.try_get("points_awarded")?;
        let rating_sum: i32 = row.try_get("rating_sum")?;
        let rating_count: i32 = row.try_get("rating_count")?;
        total_points += i64::from(points_awarded);
        let rating_average = (rating_count > 0).then(|| f64::from(rating_sum) / f64::from(rating_count));
        items.push(VoluntaryContributionItem {
            id: row.try_get::<i64>("id")?.to_string(),
            file_id: row.try_get::<i64>("file_id")?.to_string(),
            file_name: row.try_get("file_name")?,
            share_metadata_only: row.try_get("share_metadata_only")?,
            points_awarded,
            rating_average,
            rating_count,
            created_at_unix: row.try_get::<i64>("created_at_unix")?.to_string(),
        });
    }

    let active_contributions = items.len();
    let badges = badges_for_contributions(active_contributions, total_points);
    Ok(ContributionsSummary {
        total_points,
        active_contributions,
        badges,
        core_features_gated: false,
        items,
    })
}

fn map_ai_mcp_token(token: ApiPersonalToken) -> laravel::Result<AiMcpTokenSummary> {
    let scopes: Vec<String> = serde_json::from_value(token.scopes)?;
    let dirs: Vec<i64> = serde_json::from_value(token.scoped_directory_ids).unwrap_or_default();
    Ok(AiMcpTokenSummary {
        id: token.id.to_string(),
        name: token.name,
        token_prefix: token.token_prefix,
        access_mode: token.access_mode,
        scopes,
        scoped_directory_ids: dirs.into_iter().map(|id| id.to_string()).collect(),
        allow_model_training: token.allow_model_training,
        max_uses: token.max_uses,
        use_count: token.use_count,
        last_used_at_unix: token.last_used_at.map(|ts| ts.as_second().to_string()),
        expires_at_unix: token.expires_at.map(|ts| ts.as_second().to_string()),
        revoked_at_unix: token.revoked_at.map(|ts| ts.as_second().to_string()),
    })
}

async fn load_ai_mcp_tokens(user: &User) -> laravel::Result<Vec<AiMcpTokenSummary>> {
    let tokens = user
        .api_tokens()
        .filter(ApiPersonalToken::access_mode.ne("standard_api"))
        .order_by(ApiPersonalToken::id.desc())
        .get()
        .await?;
    tokens.into_iter().map(map_ai_mcp_token).collect()
}

async fn load_ai_mcp_audit_logs(owner: i64, limit: i64) -> laravel::Result<Vec<AiMcpAuditLogItem>> {
    let rows = db::query!(
        "SELECT id, token_id, tool_name, access_mode, directory_id,
                returned_items_count, excluded_protected_count, status, reason,
                floor(extract(epoch FROM created_at))::bigint AS created_at_unix
         FROM ai_mcp_access_audit_logs
         WHERE user_id = {owner}
         ORDER BY id DESC
         LIMIT {limit}"
    )
    .select()
    .await?;
    rows.into_iter()
        .map(|row| {
            Ok(AiMcpAuditLogItem {
                id: row.try_get::<i64>("id")?.to_string(),
                token_id: row.try_get::<Option<i64>>("token_id")?.map(|id| id.to_string()),
                tool_name: row.try_get("tool_name")?,
                access_mode: row.try_get("access_mode")?,
                directory_id: row.try_get::<Option<i64>>("directory_id")?.map(|id| id.to_string()),
                returned_items_count: row.try_get("returned_items_count")?,
                excluded_protected_count: row.try_get("excluded_protected_count")?,
                status: row.try_get("status")?,
                reason: row.try_get("reason")?,
                created_at_unix: row.try_get::<i64>("created_at_unix")?.to_string(),
            })
        })
        .collect()
}

async fn load_directory_options(owner: i64) -> laravel::Result<Vec<ConsentDirectoryOption>> {
    let rows = db::query!(
        "SELECT id, name
         FROM directories
         WHERE user_id = {owner} AND deleted_at IS NULL
         ORDER BY id ASC
         LIMIT 200"
    )
    .select()
    .await?;
    rows.into_iter()
        .map(|row| {
            Ok(ConsentDirectoryOption {
                id: row.try_get::<i64>("id")?.to_string(),
                name: row.try_get("name")?,
            })
        })
        .collect()
}

async fn load_candidate_files(owner: i64) -> laravel::Result<Vec<ConsentFileOption>> {
    let rows = db::query!(
        "SELECT f.id, f.name,
                (t.protected_header IS NOT NULL
                 OR t.protected_metadata IS NOT NULL
                 OR lower(f.name) LIKE '%.roxif'
                 OR lower(o.mime_type) = 'application/x-roxifile-encrypted') AS protected
         FROM files f
         JOIN storage_objects o ON o.id = f.object_id AND o.user_id = f.user_id
         JOIN upload_transfers t ON t.id = o.id AND t.user_id = o.user_id
         WHERE f.user_id = {owner} AND f.deleted_at IS NULL
         ORDER BY f.id DESC
         LIMIT 100"
    )
    .select()
    .await?;
    rows.into_iter()
        .map(|row| {
            Ok(ConsentFileOption {
                id: row.try_get::<i64>("id")?.to_string(),
                name: row.try_get("name")?,
                protected: row.try_get("protected")?,
            })
        })
        .collect()
}

pub(crate) async fn get_consent_center(user: &User) -> laravel::Result<ConsentCenterSummary> {
    let owner = i64::try_from(user.id)?;
    let purposes = load_purpose_statuses(owner).await?;
    let music_taste = load_music_taste_status(owner).await?;
    let contributions = load_contributions_summary(owner).await?;
    let ai_mcp_tokens = load_ai_mcp_tokens(user).await?;
    let ai_mcp_audit_logs = load_ai_mcp_audit_logs(owner, 50).await?;
    let directories = load_directory_options(owner).await?;
    let candidate_files = load_candidate_files(owner).await?;

    Ok(ConsentCenterSummary {
        core_features_gated: false,
        purposes,
        music_taste,
        contributions,
        ai_mcp_tokens,
        ai_mcp_audit_logs,
        directories,
        candidate_files,
    })
}

async fn apply_withdrawal_side_effects_tx(owner: i64, purpose_key: &str) -> laravel::Result<()> {
    match purpose_key {
        PURPOSE_MUSIC_TASTE_INSIGHTS => {
            db::query!(
                "DELETE FROM mobile_music_taste_signals s USING consent_records c
                 WHERE c.id = s.consent_id AND c.user_id = {owner} AND c.purpose_key = {purpose_key}"
            )
            .delete()
            .await?;
            db::query!("DELETE FROM music_taste_pseudonymous_signals WHERE user_id = {owner}")
                .delete()
                .await?;
        }
        PURPOSE_SELECTED_FILE_CONTRIBUTIONS => {
            db::query!(
                "UPDATE voluntary_file_contributions
                 SET revoked_at = clock_timestamp(), updated_at = clock_timestamp()
                 WHERE user_id = {owner} AND revoked_at IS NULL"
            )
            .update()
            .await?;
        }
        PURPOSE_AI_PROCESSING => {
            db::query!(
                "UPDATE api_personal_tokens
                 SET revoked_at = clock_timestamp()
                 WHERE user_id = {owner}
                   AND access_mode IN ('ai_per_task','ai_folder_scoped')
                   AND revoked_at IS NULL"
            )
            .update()
            .await?;
            db::query!(
                "UPDATE ai_user_preferences
                 SET enabled = false, auto_tag_enabled = false, updated_at = clock_timestamp()
                 WHERE user_id = {owner}"
            )
            .update()
            .await?;
        }
        PURPOSE_AI_MODEL_TRAINING => {
            db::query!(
                "UPDATE api_personal_tokens
                 SET allow_model_training = false
                 WHERE user_id = {owner} AND allow_model_training = true"
            )
            .update()
            .await?;
        }
        PURPOSE_MCP_EXTERNAL_TOOLS => {
            db::query!(
                "UPDATE api_personal_tokens
                 SET revoked_at = clock_timestamp()
                 WHERE user_id = {owner}
                   AND access_mode IN ('mcp_read','mcp_read_write')
                   AND revoked_at IS NULL"
            )
            .update()
            .await?;
        }
        _ => {}
    }
    Ok(())
}

pub(crate) async fn update_consent(
    user: &User,
    raw_purpose_key: &str,
    granted: bool,
    requested_policy_version: Option<i32>,
    scope_json: Option<serde_json::Value>,
) -> laravel::Result<ConsentPurposeStatus> {
    let purpose_key = validate_purpose_key(raw_purpose_key)?;
    let current_ver = current_policy_version(purpose_key);
    if let Some(version) = requested_policy_version
        && version != current_ver
    {
        return Err(laravel::abort_with(
            409,
            "Policy version is outdated; review the current version before granting consent.",
        ));
    }
    let scope = validate_scope_json(scope_json.unwrap_or_else(|| serde_json::json!({})))?;
    let scope_str = serde_json::to_string(&scope)?;
    let owner = i64::try_from(user.id)?;
    let state = if granted { "granted" } else { "revoked" };
    let event_type = if granted { "consent_granted" } else { "consent_revoked" };
    let summary = if granted {
        format!("Granted optional consent for {purpose_key} (v{current_ver}).")
    } else {
        format!("Revoked optional consent for {purpose_key} (v{current_ver}).")
    };

    db::transaction(async |_| {
        let audit_event_id = insert_audit_event_tx(
            owner,
            event_type,
            &summary,
            serde_json::json!({
                "purpose_key": purpose_key,
                "policy_version": current_ver,
                "state": state,
            }),
        )
        .await?;

        db::query!(
            "INSERT INTO consent_records (
                 user_id, purpose_key, policy_version, state, scope_json,
                 granted_at, revoked_at, audit_event_id, updated_at
             )
             VALUES (
                 {owner}, {purpose_key}, {current_ver}, {state}, {scope_str}::jsonb,
                 CASE WHEN {granted} THEN clock_timestamp() ELSE NULL END,
                 CASE WHEN {granted} THEN NULL ELSE clock_timestamp() END,
                 {audit_event_id}, clock_timestamp()
             )
             ON CONFLICT (user_id, purpose_key, policy_version) DO UPDATE SET
                 state = EXCLUDED.state,
                 scope_json = EXCLUDED.scope_json,
                 granted_at = CASE WHEN {granted} THEN clock_timestamp() ELSE consent_records.granted_at END,
                 revoked_at = CASE WHEN {granted} THEN NULL ELSE clock_timestamp() END,
                 audit_event_id = EXCLUDED.audit_event_id,
                 updated_at = clock_timestamp()"
        )
        .insert()
        .await?;

        if !granted {
            apply_withdrawal_side_effects_tx(owner, purpose_key).await?;
        }
        Ok::<_, laravel::Error>(())
    })
    .await?;

    dispatch_audit_recorded(owner, event_type, &summary).await;

    let statuses = load_purpose_statuses(owner).await?;
    statuses
        .into_iter()
        .find(|s| s.purpose_key == purpose_key)
        .ok_or_else(|| laravel::abort_with(500, "Failed to reload consent status."))
}

pub(crate) async fn revoke_all_consents(user: &User) -> laravel::Result<ConsentCenterSummary> {
    let owner = i64::try_from(user.id)?;
    let summary = "Revoked all optional consents and disabled linked sharing/tokens.";

    db::transaction(async |_| {
        let audit_event_id = insert_audit_event_tx(
            owner,
            "consent_all_revoked",
            summary,
            serde_json::json!({ "purposes": ALL_CONSENT_PURPOSES }),
        )
        .await?;

        for &purpose_key in &ALL_CONSENT_PURPOSES {
            let current_ver = current_policy_version(purpose_key);
            db::query!(
                "INSERT INTO consent_records (
                     user_id, purpose_key, policy_version, state, scope_json,
                     revoked_at, audit_event_id, updated_at
                 )
                 VALUES ({owner}, {purpose_key}, {current_ver}, 'revoked', '{{}}'::jsonb, clock_timestamp(), {audit_event_id}, clock_timestamp())
                 ON CONFLICT (user_id, purpose_key, policy_version) DO UPDATE SET
                     state = 'revoked',
                     revoked_at = clock_timestamp(),
                     audit_event_id = EXCLUDED.audit_event_id,
                     updated_at = clock_timestamp()"
            )
            .insert()
            .await?;
            apply_withdrawal_side_effects_tx(owner, purpose_key).await?;
        }

        // Also revoke any stale older-version granted records so nothing remains active.
        db::query!(
            "UPDATE consent_records
             SET state = 'revoked', revoked_at = clock_timestamp(), updated_at = clock_timestamp()
             WHERE user_id = {owner} AND state = 'granted'"
        )
        .update()
        .await?;

        Ok::<_, laravel::Error>(())
    })
    .await?;

    dispatch_audit_recorded(owner, "consent_all_revoked", summary).await;
    get_consent_center(user).await
}

fn pseudonym_hash_for_owner(owner: i64) -> String {
    let config = laravel::config();
    let app_key = config.app.key.as_deref().unwrap_or("");
    let secret = format!("roxifile-music-taste-v1:{app_key}");
    hmac_sha256_hex(&secret, &format!("user:{owner}"))
}

fn truncate_chars(raw: &str, max_chars: usize) -> String {
    raw.chars().take(max_chars).collect()
}

pub(crate) async fn sync_music_taste_signals(user: &User) -> laravel::Result<MusicTasteStatus> {
    let owner = i64::try_from(user.id)?;
    let min_ver = current_policy_version(PURPOSE_MUSIC_TASTE_INSIGHTS);
    if !is_purpose_granted_for_version(owner, PURPOSE_MUSIC_TASTE_INSIGHTS, min_ver).await? {
        return Err(laravel::abort_with(
            403,
            "Grant music taste insights consent before syncing signals.",
        ));
    }

    let pseudonym = pseudonym_hash_for_owner(owner);
    let rows = db::query!(
        "SELECT lower(btrim(COALESCE(mt.genre, ''))) AS genre,
                lower(btrim(COALESCE(mt.artist, ''))) AS artist_norm,
                sum(GREATEST(mt.play_count, 1))::bigint AS total_plays,
                sum(mt.completed_count)::bigint AS total_completed
         FROM media_tracks mt
         LEFT JOIN files f ON f.id = mt.file_id AND f.user_id = mt.user_id
         LEFT JOIN storage_objects o ON o.id = f.object_id AND o.user_id = f.user_id
         LEFT JOIN upload_transfers t ON t.id = o.id AND t.user_id = o.user_id
         WHERE mt.user_id = {owner}
           AND mt.source_kind <> 'protected'
           AND lower(COALESCE(mt.mime_type, '')) <> 'application/x-roxifile-encrypted'
           AND lower(mt.title) NOT LIKE '%.roxif'
           AND (mt.file_id IS NULL OR (f.id IS NOT NULL AND f.deleted_at IS NULL
                AND t.protected_header IS NULL AND t.protected_metadata IS NULL
                AND lower(f.name) NOT LIKE '%.roxif'
                AND lower(COALESCE(o.mime_type, '')) <> 'application/x-roxifile-encrypted'))
           AND (length(btrim(COALESCE(mt.genre, ''))) > 0 OR length(btrim(COALESCE(mt.artist, ''))) > 0)
         GROUP BY lower(btrim(COALESCE(mt.genre, ''))), lower(btrim(COALESCE(mt.artist, '')))
         ORDER BY total_plays DESC
         LIMIT 100"
    )
    .select()
    .await?;

    let mut signals: BTreeMap<(String, String), (i32, i16)> = BTreeMap::new();
    for row in rows {
        let raw_genre: String = row.try_get("genre")?;
        let raw_artist: String = row.try_get("artist_norm")?;
        let genre = if raw_genre.is_empty() {
            "unspecified".to_owned()
        } else {
            truncate_chars(&raw_genre, 64)
        };
        let artist = if raw_artist.is_empty() {
            "unspecified".to_owned()
        } else {
            truncate_chars(&raw_artist, 120)
        };
        let total_plays: i64 = row.try_get("total_plays")?;
        let total_completed: i64 = row.try_get("total_completed")?;
        let weight = i32::try_from(total_plays.clamp(1, i64::from(i32::MAX))).unwrap_or(1);
        let completion_bp = if total_plays > 0 {
            let ratio = (total_completed.clamp(0, total_plays) * 10_000) / total_plays;
            i16::try_from(ratio.clamp(0, 10_000)).unwrap_or(0)
        } else {
            0
        };
        signals.insert((genre, artist), (weight, completion_bp));
    }

    db::transaction(async |_| {
        lock_music_taste_consent(owner).await?;
        let existing_rows = db::query!(
            "SELECT genre, artist_normalized, play_weight
             FROM music_taste_pseudonymous_signals
             WHERE user_id = {owner}"
        )
        .select()
        .await?;
        let mut existing: BTreeMap<(String, String), i32> = BTreeMap::new();
        for row in existing_rows {
            existing.insert(
                (row.try_get("genre")?, row.try_get("artist_normalized")?),
                row.try_get("play_weight")?,
            );
        }

        for ((genre, artist), (weight, completion_bp)) in &signals {
            let prev = existing.remove(&(genre.clone(), artist.clone()));
            db::query!(
                "INSERT INTO music_taste_pseudonymous_signals (
                     user_id, pseudonym_hash, genre, artist_normalized, play_weight, completion_ratio_bp, updated_at
                 )
                 VALUES ({owner}, {pseudonym}, {genre}, {artist}, {weight}, {completion_bp}, clock_timestamp())
                 ON CONFLICT (user_id, genre, artist_normalized) DO UPDATE SET
                     pseudonym_hash = EXCLUDED.pseudonym_hash,
                     play_weight = EXCLUDED.play_weight,
                     completion_ratio_bp = EXCLUDED.completion_ratio_bp,
                     updated_at = clock_timestamp()"
            )
            .insert()
            .await?;

            match prev {
                None => {
                    let delta = i64::from(*weight);
                    db::query!(
                        "INSERT INTO music_taste_aggregates (genre, artist_normalized, contributor_count, total_play_weight, updated_at)
                         VALUES ({genre}, {artist}, 1, {delta}, clock_timestamp())
                         ON CONFLICT (genre, artist_normalized) DO UPDATE SET
                             contributor_count = music_taste_aggregates.contributor_count + 1,
                             total_play_weight = music_taste_aggregates.total_play_weight + EXCLUDED.total_play_weight,
                             updated_at = clock_timestamp()"
                    )
                    .insert()
                    .await?;
                }
                Some(old_weight) => {
                    let delta = i64::from(*weight) - i64::from(old_weight);
                    if delta != 0 {
                        db::query!(
                            "UPDATE music_taste_aggregates
                             SET total_play_weight = GREATEST(0, total_play_weight + {delta}),
                                 updated_at = clock_timestamp()
                             WHERE genre = {genre} AND artist_normalized = {artist}"
                        )
                        .update()
                        .await?;
                    }
                }
            }
        }

        for (stale_genre, stale_artist) in existing.into_keys() {
            db::query!(
                "DELETE FROM music_taste_pseudonymous_signals
                 WHERE user_id = {owner} AND genre = {stale_genre} AND artist_normalized = {stale_artist}"
            )
            .delete()
            .await?;
        }

        Ok::<_, laravel::Error>(())
    })
    .await?;

    load_music_taste_status(owner).await
}

pub(crate) async fn lock_music_taste_consent(owner: i64) -> laravel::Result<i64> {
    let purpose = PURPOSE_MUSIC_TASTE_INSIGHTS;
    let version = current_policy_version(purpose);
    db::query!(
        "SELECT id FROM consent_records
         WHERE user_id = {owner} AND purpose_key = {purpose} AND policy_version = {version}
           AND state = 'granted'
         FOR UPDATE"
    )
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::abort_with(403, "Grant music taste insights consent before syncing signals."))
}

pub(crate) async fn withdraw_music_taste_signals(user: &User) -> laravel::Result<MusicTasteStatus> {
    let _ = update_consent(user, PURPOSE_MUSIC_TASTE_INSIGHTS, false, None, None).await?;
    let owner = i64::try_from(user.id)?;
    load_music_taste_status(owner).await
}

pub(crate) async fn contribute_selected_file(
    user: &User,
    file_id: i64,
    share_metadata_only: bool,
) -> laravel::Result<ContributionsSummary> {
    if file_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid file identifier."));
    }
    let owner = i64::try_from(user.id)?;
    let min_ver = current_policy_version(PURPOSE_SELECTED_FILE_CONTRIBUTIONS);
    if !is_purpose_granted_for_version(owner, PURPOSE_SELECTED_FILE_CONTRIBUTIONS, min_ver).await? {
        return Err(laravel::abort_with(
            403,
            "Grant selected file contributions consent before contributing a file.",
        ));
    }

    let row = db::query!(
        "SELECT f.id, f.name, o.mime_type,
                (t.protected_header IS NOT NULL OR t.protected_metadata IS NOT NULL) AS has_protected_header
         FROM files f
         JOIN storage_objects o ON o.id = f.object_id AND o.user_id = f.user_id
         JOIN upload_transfers t ON t.id = o.id AND t.user_id = o.user_id
         WHERE f.id = {file_id} AND f.user_id = {owner} AND f.deleted_at IS NULL"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort_with(404, "File unavailable."))?;

    let name: String = row.try_get("name")?;
    let mime_type: String = row.try_get("mime_type")?;
    let has_protected_header: bool = row.try_get("has_protected_header")?;
    if has_protected_header
        || name.to_ascii_lowercase().ends_with(".roxif")
        || mime_type.eq_ignore_ascii_case("application/x-roxifile-encrypted")
    {
        return Err(laravel::abort_with(
            422,
            "Protected (ROXIF001) files cannot be contributed or shared with optional programs.",
        ));
    }

    let points: i32 = if share_metadata_only { 10 } else { 20 };
    db::query!(
        "INSERT INTO voluntary_file_contributions (user_id, file_id, share_metadata_only, points_awarded, revoked_at, updated_at)
         VALUES ({owner}, {file_id}, {share_metadata_only}, {points}, NULL, clock_timestamp())
         ON CONFLICT (user_id, file_id) DO UPDATE SET
             share_metadata_only = EXCLUDED.share_metadata_only,
             points_awarded = EXCLUDED.points_awarded,
             revoked_at = NULL,
             updated_at = clock_timestamp()"
    )
    .insert()
    .await?;

    load_contributions_summary(owner).await
}

pub(crate) async fn remove_file_contribution(user: &User, file_id: i64) -> laravel::Result<ContributionsSummary> {
    if file_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid file identifier."));
    }
    let owner = i64::try_from(user.id)?;
    let affected = db::query!(
        "UPDATE voluntary_file_contributions
         SET revoked_at = clock_timestamp(), updated_at = clock_timestamp()
         WHERE user_id = {owner} AND file_id = {file_id} AND revoked_at IS NULL"
    )
    .update()
    .await?;
    if affected == 0 {
        return Err(laravel::abort_with(404, "Contribution unavailable."));
    }
    load_contributions_summary(owner).await
}

async fn verify_owned_directories(owner: i64, dir_ids: &[i64]) -> laravel::Result<()> {
    if dir_ids.is_empty() {
        return Ok(());
    }
    let dirs_json = serde_json::to_string(dir_ids)?;
    let found = db::query!(
        "SELECT count(*)::bigint
         FROM directories
         WHERE user_id = {owner}
           AND deleted_at IS NULL
           AND id IN (SELECT value::bigint FROM jsonb_array_elements_text({dirs_json}::jsonb) AS value)"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0);
    if usize::try_from(found).unwrap_or(0) != dir_ids.len() {
        return Err(laravel::abort_with(
            404,
            "One or more selected folders are unavailable.",
        ));
    }
    Ok(())
}

async fn count_scope_files(owner: i64, dir_ids: &[i64]) -> laravel::Result<(i64, i64)> {
    let row = if dir_ids.is_empty() {
        db::query!(
            "SELECT
                 count(*) FILTER (
                     WHERE NOT (
                         t.protected_header IS NOT NULL
                         OR t.protected_metadata IS NOT NULL
                         OR lower(f.name) LIKE '%.roxif'
                         OR lower(o.mime_type) = 'application/x-roxifile-encrypted'
                     )
                 )::bigint AS standard_count,
                 count(*) FILTER (
                     WHERE t.protected_header IS NOT NULL
                        OR t.protected_metadata IS NOT NULL
                        OR lower(f.name) LIKE '%.roxif'
                        OR lower(o.mime_type) = 'application/x-roxifile-encrypted'
                 )::bigint AS protected_count
             FROM files f
             JOIN storage_objects o ON o.id = f.object_id AND o.user_id = f.user_id
             JOIN upload_transfers t ON t.id = o.id AND t.user_id = o.user_id
             WHERE f.user_id = {owner} AND f.deleted_at IS NULL"
        )
        .select_one()
        .await?
    } else {
        let dirs_json = serde_json::to_string(dir_ids)?;
        db::query!(
            "SELECT
                 count(*) FILTER (
                     WHERE NOT (
                         t.protected_header IS NOT NULL
                         OR t.protected_metadata IS NOT NULL
                         OR lower(f.name) LIKE '%.roxif'
                         OR lower(o.mime_type) = 'application/x-roxifile-encrypted'
                     )
                 )::bigint AS standard_count,
                 count(*) FILTER (
                     WHERE t.protected_header IS NOT NULL
                        OR t.protected_metadata IS NOT NULL
                        OR lower(f.name) LIKE '%.roxif'
                        OR lower(o.mime_type) = 'application/x-roxifile-encrypted'
                 )::bigint AS protected_count
             FROM files f
             JOIN storage_objects o ON o.id = f.object_id AND o.user_id = f.user_id
             JOIN upload_transfers t ON t.id = o.id AND t.user_id = o.user_id
             WHERE f.user_id = {owner}
               AND f.deleted_at IS NULL
               AND f.directory_id IN (SELECT value::bigint FROM jsonb_array_elements_text({dirs_json}::jsonb) AS value)"
        )
        .select_one()
        .await?
    };

    let Some(row) = row else {
        return Ok((0, 0));
    };
    Ok((
        row.try_get::<i64>("standard_count")?,
        row.try_get::<i64>("protected_count")?,
    ))
}

pub(crate) async fn preview_ai_mcp_access(
    user: &User,
    raw_access_mode: &str,
    raw_directory_ids: &[i64],
    request_model_training: bool,
) -> laravel::Result<AiMcpPreview> {
    let access_mode = validate_access_mode(raw_access_mode)?;
    let requires_dirs = access_mode != "ai_per_task";
    let dir_ids = validate_scoped_directory_ids(raw_directory_ids, requires_dirs)?;
    let owner = i64::try_from(user.id)?;
    verify_owned_directories(owner, &dir_ids).await?;
    let (standard_count, protected_count) = count_scope_files(owner, &dir_ids).await?;
    let training_consent = is_purpose_granted_for_version(
        owner,
        PURPOSE_AI_MODEL_TRAINING,
        current_policy_version(PURPOSE_AI_MODEL_TRAINING),
    )
    .await?;

    Ok(AiMcpPreview {
        access_mode: access_mode.to_owned(),
        scoped_directory_ids: dir_ids.into_iter().map(|id| id.to_string()).collect(),
        accessible_standard_files: standard_count,
        excluded_protected_files: protected_count,
        excludes_telegram_sessions: true,
        excludes_encryption_keys: true,
        model_training_enabled: request_model_training
            && training_consent
            && matches!(access_mode, "ai_per_task" | "ai_folder_scoped"),
    })
}

fn required_consent_for_mode(access_mode: &str) -> &'static str {
    match access_mode {
        "ai_per_task" | "ai_folder_scoped" => PURPOSE_AI_PROCESSING,
        _ => PURPOSE_MCP_EXTERNAL_TOOLS,
    }
}

fn scopes_for_access_mode(access_mode: &str) -> Vec<&'static str> {
    match access_mode {
        "ai_per_task" | "ai_folder_scoped" => vec!["ai:read"],
        "mcp_read" => vec!["mcp:read"],
        "mcp_read_write" => vec!["mcp:read", "mcp:write"],
        _ => Vec::new(),
    }
}

pub(crate) async fn create_ai_mcp_token(
    user: &User,
    name: &str,
    raw_access_mode: &str,
    raw_directory_ids: &[i64],
    allow_model_training: bool,
    expires_in_days: i64,
    requested_max_uses: Option<i32>,
) -> laravel::Result<CreatedAiMcpToken> {
    let valid_name = validate_token_name(name)?;
    let access_mode = validate_access_mode(raw_access_mode)?;
    let requires_dirs = access_mode != "ai_per_task";
    let dir_ids = validate_scoped_directory_ids(raw_directory_ids, requires_dirs)?;
    if !(1..=90).contains(&expires_in_days) {
        return Err(laravel::abort_with(
            422,
            "AI/MCP token expiration must be between 1 and 90 days.",
        ));
    }

    let owner = i64::try_from(user.id)?;
    let required_purpose = required_consent_for_mode(access_mode);
    if !is_purpose_granted_for_version(owner, required_purpose, current_policy_version(required_purpose)).await? {
        return Err(laravel::abort_with(
            403,
            "Grant the matching Consent Center permission before creating this token.",
        ));
    }
    super::billing::require_feature_gate(owner, roxifile_core::billing::GatedFeature::HostedAiAndMcp).await?;

    if allow_model_training {
        if !matches!(access_mode, "ai_per_task" | "ai_folder_scoped") {
            return Err(laravel::abort_with(
                422,
                "Model training opt-in applies only to AI processing tokens.",
            ));
        }
        if !is_purpose_granted_for_version(
            owner,
            PURPOSE_AI_MODEL_TRAINING,
            current_policy_version(PURPOSE_AI_MODEL_TRAINING),
        )
        .await?
        {
            return Err(laravel::abort_with(
                403,
                "Grant the separate AI model training consent before enabling model training.",
            ));
        }
    }

    verify_owned_directories(owner, &dir_ids).await?;

    let max_uses = match requested_max_uses {
        Some(n) if (1..=10_000).contains(&n) => Some(n),
        Some(_) => {
            return Err(laravel::abort_with(422, "max_uses must be between 1 and 10000."));
        }
        None if access_mode == "ai_per_task" => Some(1),
        None => None,
    };

    let expires_at = laravel::now().plus(expires_in_days.days()).timestamp();
    let plain_text_token = generate_plain_token()?;
    let token_prefix: String = plain_text_token.chars().take(12).collect();
    let token_hash = hash_token(&plain_text_token);
    let scopes_json = serde_json::to_value(scopes_for_access_mode(access_mode))?;
    let dirs_json = serde_json::to_value(&dir_ids)?;

    let token = create!(ApiPersonalToken {
        user,
        name: valid_name,
        token_prefix,
        token_hash,
        scopes: scopes_json,
        access_mode: access_mode.to_owned(),
        scoped_directory_ids: dirs_json,
        allow_model_training,
        max_uses,
        expires_at: Some(expires_at),
    })
    .await?;

    let _ = super::administrators::record_audit_event(
        Some(owner),
        Some(owner),
        "ai_mcp_token_created",
        &format!("Created scoped {access_mode} token."),
        serde_json::json!({
            "token_id": token.id,
            "access_mode": access_mode,
            "directory_count": dir_ids.len(),
            "allow_model_training": allow_model_training,
            "expires_in_days": expires_in_days,
            "max_uses": max_uses,
        }),
    )
    .await;

    Ok(CreatedAiMcpToken {
        token: map_ai_mcp_token(token)?,
        plain_text_token,
    })
}

pub(crate) async fn revoke_ai_mcp_token(user: &User, token_id: i64) -> laravel::Result<()> {
    if token_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid AI/MCP token identifier."));
    }
    let Some(mut token) = ApiPersonalToken::find(token_id).await? else {
        return Err(laravel::abort_with(404, "AI/MCP token unavailable."));
    };
    if !user.can(ApiPersonalTokenPolicy::delete, &token).await? || token.access_mode == "standard_api" {
        return Err(laravel::abort_with(404, "AI/MCP token unavailable."));
    }
    if token.revoked_at.is_none() {
        update!(token {
            revoked_at: laravel::now(),
        })
        .await?;
        let owner = i64::try_from(user.id)?;
        let _ = super::administrators::record_audit_event(
            Some(owner),
            Some(owner),
            "ai_mcp_token_revoked",
            "Revoked scoped AI/MCP token.",
            serde_json::json!({ "token_id": token_id, "access_mode": token.access_mode }),
        )
        .await;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn log_mcp_access(
    owner: i64,
    token_id: i64,
    tool_name: &str,
    access_mode: &str,
    directory_id: Option<i64>,
    returned_items_count: i32,
    excluded_protected_count: i32,
    status: &str,
    reason: Option<&str>,
) {
    let _ = db::query!(
        "INSERT INTO ai_mcp_access_audit_logs (
             user_id, token_id, tool_name, access_mode, directory_id,
             returned_items_count, excluded_protected_count, status, reason
         )
         VALUES (
             {owner}, {token_id}, {tool_name}, {access_mode}, {directory_id},
             {returned_items_count}, {excluded_protected_count}, {status}, {reason}
         )"
    )
    .insert()
    .await;
}

async fn consume_token_use(owner: i64, token_id: i64) -> laravel::Result<Option<Option<i32>>> {
    let row = db::query!(
        "UPDATE api_personal_tokens
         SET use_count = use_count + 1
         WHERE id = {token_id}
           AND user_id = {owner}
           AND revoked_at IS NULL
           AND (max_uses IS NULL OR use_count < max_uses)
         RETURNING use_count, max_uses"
    )
    .select_one()
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let use_count: i32 = row.try_get("use_count")?;
    let max_uses: Option<i32> = row.try_get("max_uses")?;
    Ok(Some(max_uses.map(|m| (m - use_count).max(0))))
}

pub(crate) async fn mcp_list_files(
    user: &User,
    token: &ResolvedApiToken,
    directory_id: Option<i64>,
) -> laravel::Result<McpListFilesResult> {
    let owner = i64::try_from(user.id)?;
    let tool = "mcp_list_files";

    if !matches!(
        token.access_mode.as_str(),
        "ai_per_task" | "ai_folder_scoped" | "mcp_read" | "mcp_read_write"
    ) || !(token.has_scope("ai:read") || token.has_scope("mcp:read"))
    {
        log_mcp_access(
            owner,
            token.id,
            tool,
            &token.access_mode,
            directory_id,
            0,
            0,
            "denied",
            Some("invalid_scope"),
        )
        .await;
        return Err(laravel::abort_with(403, "API token lacks required scope."));
    }

    let required_purpose = required_consent_for_mode(&token.access_mode);
    if !is_purpose_granted_for_version(owner, required_purpose, current_policy_version(required_purpose)).await? {
        log_mcp_access(
            owner,
            token.id,
            tool,
            &token.access_mode,
            directory_id,
            0,
            0,
            "denied",
            Some("consent_revoked"),
        )
        .await;
        return Err(laravel::abort_with(
            403,
            "Consent for this AI/MCP access mode is not currently active.",
        ));
    }
    if let Err(err) =
        super::billing::require_feature_gate(owner, roxifile_core::billing::GatedFeature::HostedAiAndMcp).await
    {
        log_mcp_access(
            owner,
            token.id,
            tool,
            &token.access_mode,
            directory_id,
            0,
            0,
            "denied",
            Some("billing_gate"),
        )
        .await;
        return Err(err);
    }

    let effective_dirs: Vec<i64> = match directory_id {
        Some(did) => {
            if did <= 0 {
                return Err(laravel::abort_with(422, "Invalid folder identifier."));
            }
            if !token.scoped_directory_ids.is_empty() && !token.scoped_directory_ids.contains(&did) {
                log_mcp_access(
                    owner,
                    token.id,
                    tool,
                    &token.access_mode,
                    Some(did),
                    0,
                    0,
                    "denied",
                    Some("directory_out_of_scope"),
                )
                .await;
                return Err(laravel::abort_with(403, "Folder is outside this token's scope."));
            }
            vec![did]
        }
        None => token.scoped_directory_ids.clone(),
    };

    let Some(remaining_uses) = consume_token_use(owner, token.id).await? else {
        log_mcp_access(
            owner,
            token.id,
            tool,
            &token.access_mode,
            directory_id,
            0,
            0,
            "denied",
            Some("max_uses_exceeded"),
        )
        .await;
        return Err(laravel::abort_with(403, "Token usage limit reached or token revoked."));
    };

    let (_, excluded_protected) = count_scope_files(owner, &effective_dirs).await?;
    let rows = if effective_dirs.is_empty() {
        db::query!(
            "SELECT f.id, f.name, f.directory_id, o.mime_type, o.size_bytes,
                    floor(extract(epoch FROM f.created_at))::bigint AS created_at_unix
             FROM files f
             JOIN storage_objects o ON o.id = f.object_id AND o.user_id = f.user_id
             JOIN upload_transfers t ON t.id = o.id AND t.user_id = o.user_id
             WHERE f.user_id = {owner}
               AND f.deleted_at IS NULL
               AND t.protected_header IS NULL
               AND t.protected_metadata IS NULL
               AND lower(f.name) NOT LIKE '%.roxif'
               AND lower(o.mime_type) <> 'application/x-roxifile-encrypted'
             ORDER BY f.id DESC
             LIMIT 100"
        )
        .select()
        .await?
    } else {
        let dirs_json = serde_json::to_string(&effective_dirs)?;
        db::query!(
            "SELECT f.id, f.name, f.directory_id, o.mime_type, o.size_bytes,
                    floor(extract(epoch FROM f.created_at))::bigint AS created_at_unix
             FROM files f
             JOIN storage_objects o ON o.id = f.object_id AND o.user_id = f.user_id
             JOIN upload_transfers t ON t.id = o.id AND t.user_id = o.user_id
             WHERE f.user_id = {owner}
               AND f.deleted_at IS NULL
               AND f.directory_id IN (SELECT value::bigint FROM jsonb_array_elements_text({dirs_json}::jsonb) AS value)
               AND t.protected_header IS NULL
               AND t.protected_metadata IS NULL
               AND lower(f.name) NOT LIKE '%.roxif'
               AND lower(o.mime_type) <> 'application/x-roxifile-encrypted'
             ORDER BY f.id DESC
             LIMIT 100"
        )
        .select()
        .await?
    };

    let files = rows
        .into_iter()
        .map(|row| {
            Ok(McpFileItem {
                id: row.try_get::<i64>("id")?.to_string(),
                name: row.try_get("name")?,
                directory_id: row.try_get::<Option<i64>>("directory_id")?.map(|id| id.to_string()),
                mime_type: row.try_get("mime_type")?,
                size_bytes: row.try_get::<i64>("size_bytes")?.to_string(),
                created_at_unix: row.try_get::<i64>("created_at_unix")?.to_string(),
            })
        })
        .collect::<laravel::Result<Vec<_>>>()?;

    let returned_count = i32::try_from(files.len()).unwrap_or(i32::MAX);
    let excluded_count = i32::try_from(excluded_protected.clamp(0, i64::from(i32::MAX))).unwrap_or(i32::MAX);
    log_mcp_access(
        owner,
        token.id,
        tool,
        &token.access_mode,
        directory_id,
        returned_count,
        excluded_count,
        "allowed",
        None,
    )
    .await;

    Ok(McpListFilesResult {
        files,
        excluded_protected_count: excluded_count,
        remaining_uses,
    })
}

pub(crate) async fn mcp_create_directory(
    user: &User,
    token: &ResolvedApiToken,
    parent_id: Option<i64>,
    name: &str,
) -> laravel::Result<i64> {
    let owner = i64::try_from(user.id)?;
    let tool = "mcp_create_directory";

    if token.access_mode != "mcp_read_write" || !token.has_scope("mcp:write") {
        log_mcp_access(
            owner,
            token.id,
            tool,
            &token.access_mode,
            parent_id,
            0,
            0,
            "denied",
            Some("read_only_token"),
        )
        .await;
        return Err(laravel::abort_with(403, "This MCP token is read-only."));
    }

    if !is_purpose_granted_for_version(
        owner,
        PURPOSE_MCP_EXTERNAL_TOOLS,
        current_policy_version(PURPOSE_MCP_EXTERNAL_TOOLS),
    )
    .await?
    {
        log_mcp_access(
            owner,
            token.id,
            tool,
            &token.access_mode,
            parent_id,
            0,
            0,
            "denied",
            Some("consent_revoked"),
        )
        .await;
        return Err(laravel::abort_with(
            403,
            "Consent for MCP external tools is not currently active.",
        ));
    }
    if let Err(err) =
        super::billing::require_feature_gate(owner, roxifile_core::billing::GatedFeature::HostedAiAndMcp).await
    {
        log_mcp_access(
            owner,
            token.id,
            tool,
            &token.access_mode,
            parent_id,
            0,
            0,
            "denied",
            Some("billing_gate"),
        )
        .await;
        return Err(err);
    }

    let Some(pid) = parent_id.filter(|&id| id > 0) else {
        log_mcp_access(
            owner,
            token.id,
            tool,
            &token.access_mode,
            parent_id,
            0,
            0,
            "denied",
            Some("directory_out_of_scope"),
        )
        .await;
        return Err(laravel::abort_with(
            403,
            "MCP directory creation requires a parent folder inside token scope.",
        ));
    };

    if !token.scoped_directory_ids.contains(&pid) {
        log_mcp_access(
            owner,
            token.id,
            tool,
            &token.access_mode,
            Some(pid),
            0,
            0,
            "denied",
            Some("directory_out_of_scope"),
        )
        .await;
        return Err(laravel::abort_with(403, "Folder is outside this token's scope."));
    }

    let exists = db::query!(
        "SELECT EXISTS (SELECT 1 FROM directories WHERE id = {pid} AND user_id = {owner} AND deleted_at IS NULL)"
    )
    .scalar::<bool>()
    .await?
    .unwrap_or(false);
    if !exists {
        return Err(laravel::abort_with(404, "Parent folder unavailable."));
    }

    if consume_token_use(owner, token.id).await?.is_none() {
        log_mcp_access(
            owner,
            token.id,
            tool,
            &token.access_mode,
            Some(pid),
            0,
            0,
            "denied",
            Some("max_uses_exceeded"),
        )
        .await;
        return Err(laravel::abort_with(403, "Token usage limit reached or token revoked."));
    }

    let created_id = crate::domains::catalog::create_directory(user, Some(pid), name).await?;
    log_mcp_access(
        owner,
        token.id,
        tool,
        &token.access_mode,
        Some(pid),
        1,
        0,
        "allowed",
        None,
    )
    .await;
    Ok(created_id)
}
