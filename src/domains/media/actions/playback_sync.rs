//! Cross-device playback-resume state with optimistic revision fencing and ROXIF001 exclusion.
use crate::domains::media::dto::playback_sync::{PlaybackSyncStateSummary, UpsertPlaybackSyncStateInput};
use crate::domains::{catalog, identity};
use crate::models::User;
use laravel::db;

fn normalize_opt_field(raw: Option<&str>, max_chars: usize, label: &str) -> laravel::Result<Option<String>> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.chars().count() > max_chars || trimmed.chars().any(char::is_control) {
        return Err(laravel::abort_with(422, format!("Invalid {label}.")));
    }
    Ok(Some(trimmed.to_owned()))
}

fn normalize_queue(raw: Vec<String>) -> laravel::Result<Vec<String>> {
    if raw.len() > 200 {
        return Err(laravel::abort_with(422, "Playback queue exceeds 200 items."));
    }
    let mut out = Vec::with_capacity(raw.len());
    for entry in raw {
        let trimmed = entry.trim();
        if trimmed.is_empty() || trimmed.chars().count() > 255 || trimmed.chars().any(char::is_control) {
            return Err(laravel::abort_with(422, "Invalid playback queue entry."));
        }
        out.push(trimmed.to_owned());
    }
    let json = serde_json::to_string(&out)?;
    if json.len() > 32_768 {
        return Err(laravel::abort_with(422, "Playback queue payload is too large."));
    }
    Ok(out)
}

fn map_row(row: &laravel::db::Row) -> laravel::Result<PlaybackSyncStateSummary> {
    let queue_raw: String = row.try_get("queue_identities_json")?;
    let queue_identities: Vec<String> = serde_json::from_str(&queue_raw)?;
    Ok(PlaybackSyncStateSummary {
        track_identity: row.try_get("track_identity")?,
        track_id: row.try_get::<Option<i64>>("track_id")?.map(|v| v.to_string()),
        playlist_id: row.try_get::<Option<i64>>("playlist_id")?.map(|v| v.to_string()),
        position_ms: row.try_get("position_ms")?,
        queue_identities,
        device_label: row.try_get("device_label")?,
        revision: row.try_get("revision")?,
        updated_at_unix: row.try_get("updated_at_unix")?,
    })
}

pub async fn get_playback_sync_state(user: &User) -> laravel::Result<Option<PlaybackSyncStateSummary>> {
    let owner = identity::owner(user)?;
    let row = db::query!(
        "SELECT track_identity, track_id, playlist_id, position_ms,
            queue_identities_json::text AS queue_identities_json,
            device_label, revision,
            floor(extract(epoch FROM updated_at))::bigint AS updated_at_unix
         FROM media_playback_sync_state
         WHERE user_id = {owner}"
    )
    .select_one()
    .await?;

    row.as_ref().map(map_row).transpose()
}

pub async fn upsert_playback_sync_state(
    user: &User,
    input: UpsertPlaybackSyncStateInput,
) -> laravel::Result<PlaybackSyncStateSummary> {
    let owner = identity::owner(user)?;
    if input.position_ms < 0 {
        return Err(laravel::abort_with(422, "Playback position must be non-negative."));
    }
    if let Some(expected) = input.expected_revision
        && expected < 0
    {
        return Err(laravel::abort_with(422, "Expected revision must be non-negative."));
    }

    let track_identity = normalize_opt_field(input.track_identity.as_deref(), 255, "track identity")?;
    let device_label = normalize_opt_field(input.device_label.as_deref(), 120, "device label")?.unwrap_or_default();
    let queue_identities = normalize_queue(input.queue_identities)?;
    identity::require_feature_gate(owner, roxifile_core::billing::GatedFeature::CrossDeviceSync).await?;
    let queue_json = serde_json::to_string(&queue_identities)?;
    let track_id = input.track_id;
    let playlist_id = input.playlist_id;
    let position_ms = input.position_ms;
    let expected_revision = input.expected_revision;

    db::transaction(async |_| {
        catalog::lock_owner(owner).await?;

        if let Some(tid) = track_id {
            if tid <= 0 {
                return Err(laravel::abort_with(422, "Invalid track identifier."));
            }
            let track_row = db::query!(
                "SELECT (
                    lower(COALESCE(t.mime_type, '')) = 'application/x-roxifile-encrypted'
                    OR lower(t.title) LIKE '%.roxif'
                    OR (f.id IS NOT NULL AND (
                        u.protected_header IS NOT NULL
                        OR u.protected_metadata IS NOT NULL
                        OR lower(COALESCE(o.mime_type, '')) = 'application/x-roxifile-encrypted'
                        OR lower(f.name) LIKE '%.roxif'
                    ))
                ) AS is_protected
                 FROM media_tracks t
                 LEFT JOIN files f ON f.id = t.file_id AND f.user_id = t.user_id
                 LEFT JOIN storage_objects o ON o.id = f.object_id AND o.user_id = f.user_id
                 LEFT JOIN upload_transfers u ON u.id = o.id AND u.user_id = o.user_id
                 WHERE t.id = {tid} AND t.user_id = {owner}"
            )
            .select_one()
            .await?
            .ok_or_else(|| laravel::abort_with(404, "Track not found."))?;
            let is_protected: Option<bool> = track_row.try_get("is_protected")?;
            if is_protected == Some(true) {
                return Err(laravel::abort_with(
                    422,
                    "Protected tracks cannot be synced to server playback state.",
                ));
            }
        }

        if let Some(pid) = playlist_id {
            if pid <= 0 {
                return Err(laravel::abort_with(422, "Invalid playlist identifier."));
            }
            let allowed = db::query!(
                "SELECT EXISTS(
                    SELECT 1 FROM media_playlists p
                    WHERE p.id = {pid}
                      AND (
                          p.owner_id = {owner}
                          OR EXISTS(SELECT 1 FROM media_playlist_members m WHERE m.playlist_id = p.id AND m.user_id = {owner})
                          OR (p.visibility = 'public' AND p.encrypted = false)
                      )
                )"
            )
            .scalar::<bool>()
            .await?;
            if allowed != Some(true) {
                return Err(laravel::abort_with(404, "Playlist not found."));
            }
        }

        let current_revision = db::query!(
            "SELECT revision FROM media_playback_sync_state WHERE user_id = {owner} FOR UPDATE"
        )
        .scalar::<i64>()
        .await?
        .unwrap_or(0);

        if let Some(expected) = expected_revision
            && expected != current_revision
        {
            return Err(laravel::abort_with(
                409,
                format!("Playback sync revision conflict (current revision: {current_revision})."),
            ));
        }

        let next_revision = current_revision.saturating_add(1);
        let row = db::query!(
            "INSERT INTO media_playback_sync_state (
                user_id, track_identity, track_id, playlist_id, position_ms,
                queue_identities_json, device_label, revision, updated_at
             ) VALUES (
                {owner}, {track_identity}, {track_id}, {playlist_id}, {position_ms},
                {queue_json}::jsonb, {device_label}, {next_revision}, clock_timestamp()
             )
             ON CONFLICT (user_id) DO UPDATE SET
                track_identity = EXCLUDED.track_identity,
                track_id = EXCLUDED.track_id,
                playlist_id = EXCLUDED.playlist_id,
                position_ms = EXCLUDED.position_ms,
                queue_identities_json = EXCLUDED.queue_identities_json,
                device_label = EXCLUDED.device_label,
                revision = EXCLUDED.revision,
                updated_at = clock_timestamp()
             RETURNING track_identity, track_id, playlist_id, position_ms,
                queue_identities_json::text AS queue_identities_json,
                device_label, revision,
                floor(extract(epoch FROM updated_at))::bigint AS updated_at_unix"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort_with(500, "Failed to persist playback sync state."))?;

        map_row(&row)
    })
    .await
}
