//! Playlists, folders, smart playlists, snapshots, collaboration, discovery, and shared playback.
use crate::domains::media::actions::library;
use crate::domains::media::dto::library::{RecordPlaybackInput, TrackSummary, validate_tag_ids};
use crate::domains::media::dto::playlists::{
    CreatePlaylistInput, MutatePlaylistTracksInput, PlaylistCollaboratorSummary, PlaylistDetail, PlaylistFolderSummary,
    PlaylistListQuery, PlaylistSnapshotSummary, PlaylistSummary, PlaylistTrackMeta, RestoreSnapshotResult,
    SmartPlaylistRules, ToggleStateResult, UpdatePlaylistInput, validate_collaborator_role, validate_folder_name,
    validate_playlist_description, validate_playlist_kind, validate_playlist_name, validate_smart_rules,
    validate_snapshot_label, validate_visibility,
};
use crate::domains::{catalog, identity};
use crate::models::{
    DiscoveryTag, File, MediaPlaylist, MediaPlaylistFolder, MediaPlaylistFolderPolicy, MediaPlaylistPolicy,
    ProtectionDevice, ProtectionDeviceStatus, User,
};
use laravel::auth::Authorizable;
use laravel::db;
use laravel::model::create;
use std::collections::{HashMap, HashSet};

async fn has_active_device(user_id: i64) -> laravel::Result<bool> {
    let Ok(uid) = u64::try_from(user_id) else {
        return Ok(false);
    };
    ProtectionDevice::query()
        .filter(ProtectionDevice::user_id.eq(uid) & ProtectionDevice::status.eq(ProtectionDeviceStatus::Active))
        .exists()
        .await
}

fn map_folder_model(folder: MediaPlaylistFolder) -> PlaylistFolderSummary {
    PlaylistFolderSummary {
        id: folder.id.to_string(),
        parent_id: folder.parent_id.map(|v| v.to_string()),
        name: folder.name,
    }
}

pub(super) fn map_playlist_summary(row: &laravel::db::Row) -> laravel::Result<PlaylistSummary> {
    let tags_json: String = row.try_get("tags")?;
    let tags: Vec<String> = serde_json::from_str(&tags_json)?;
    Ok(PlaylistSummary {
        id: row.try_get::<i64>("id")?.to_string(),
        owner_id: row.try_get::<i64>("owner_id")?.to_string(),
        folder_id: row.try_get::<Option<i64>>("folder_id")?.map(|v| v.to_string()),
        name: row.try_get("name")?,
        description: row.try_get("description")?,
        kind: row.try_get("kind")?,
        cover_file_id: row.try_get::<Option<i64>>("cover_file_id")?.map(|v| v.to_string()),
        visibility: row.try_get("visibility")?,
        collaborative: row.try_get("collaborative")?,
        allow_guest_playback: row.try_get("allow_guest_playback")?,
        allow_contributor_copy: row.try_get("allow_contributor_copy")?,
        encrypted: row.try_get("encrypted")?,
        subscriber_only: row.try_get::<bool>("subscriber_only").unwrap_or(false),
        follower_count: row.try_get("follower_count")?,
        like_count: row.try_get("like_count")?,
        track_count: row.try_get("track_count")?,
        tags,
    })
}

async fn load_playlist_summary(playlist_id: i64) -> laravel::Result<PlaylistSummary> {
    let row = db::query!(
        "SELECT p.id, p.owner_id, p.folder_id, p.name, p.description, p.kind, p.cover_file_id,
            p.visibility, p.collaborative, p.allow_guest_playback, p.allow_contributor_copy, p.encrypted, p.subscriber_only,
            (SELECT count(*)::bigint FROM media_playlist_follows f WHERE f.playlist_id = p.id) AS follower_count,
            (SELECT count(*)::bigint FROM media_playlist_likes l WHERE l.playlist_id = p.id) AS like_count,
            (SELECT count(*)::bigint FROM media_playlist_tracks pt WHERE pt.playlist_id = p.id) AS track_count,
            COALESCE((
                SELECT jsonb_agg(dt.name ORDER BY dt.name, dt.id)
                FROM discovery_tag_assignments dta
                JOIN discovery_tags dt ON dt.user_id = dta.user_id AND dt.id = dta.tag_id
                WHERE dta.user_id = p.owner_id AND dta.target_kind = 'playlist' AND dta.target_id = p.id
            ), '[]'::jsonb)::text AS tags
         FROM media_playlists p
         WHERE p.id = {playlist_id}"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort_with(404, "Playlist unavailable."))?;

    map_playlist_summary(&row)
}

async fn evaluate_smart_tracks(owner_id: i64, rules: &SmartPlaylistRules) -> laravel::Result<Vec<TrackSummary>> {
    let source_kind = rules.source_kind.as_deref();
    let favorite = rules.favorite;
    let min_rating = rules.min_rating;
    let artist = rules.artist.as_deref();
    let genre = rules.genre.as_deref();
    let tag = rules.tag.as_deref();

    let rows = db::query!(
        "SELECT t.id, t.user_id, t.source_kind, t.file_id, t.telegram_document_id, t.media_chat_id, t.external_message_id,
            t.copied_from_track_id, t.track_identity, t.title, t.artist, t.album, t.genre,
            t.duration_seconds, t.size_bytes, t.mime_type, t.cover_file_id, t.favorite, t.rating,
            t.play_count, t.total_listened_seconds, t.completed_count, t.skip_count,
            extract(epoch from t.last_played_at)::bigint::text AS last_played_at_unix,
            COALESCE((
                SELECT jsonb_agg(dt.name ORDER BY dt.name, dt.id)
                FROM discovery_tag_assignments dta
                JOIN discovery_tags dt ON dt.user_id = dta.user_id AND dt.id = dta.tag_id
                WHERE dta.user_id = t.user_id AND dta.target_kind = 'track' AND dta.target_id = t.id
            ), '[]'::jsonb)::text AS tags,
            COALESCE(length(btrim(d.lyrics)) > 0, false) AS has_lyrics,
            COALESCE(d.track_id IS NOT NULL AND (length(btrim(d.story)) > 0 OR length(btrim(d.headline)) > 0 OR length(btrim(d.artist_bio)) > 0 OR jsonb_array_length(d.fun_facts_json) > 0 OR jsonb_array_length(d.credits_json) > 0), false) AS has_dossier,
            COALESCE(d.is_public_showcase, false) AS is_public_showcase,
            (SELECT count(*)::bigint FROM media_track_comments mc WHERE mc.track_id = t.id) AS comment_count
         FROM media_tracks t
         LEFT JOIN media_track_dossiers d ON d.track_id = t.id
         WHERE t.user_id = {owner_id}
           AND ({source_kind}::text IS NULL OR t.source_kind = {source_kind}::text)
           AND ({favorite}::boolean IS NULL OR t.favorite = {favorite}::boolean)
           AND ({min_rating}::smallint IS NULL OR COALESCE(t.rating, 0) >= {min_rating}::smallint)
           AND ({artist}::text IS NULL OR roxi_search_normalize(t.artist) = roxi_search_normalize({artist}::text))
           AND ({genre}::text IS NULL OR roxi_search_normalize(t.genre) = roxi_search_normalize({genre}::text))
           AND ({tag}::text IS NULL OR EXISTS (
               SELECT 1
               FROM discovery_tag_assignments dta
               JOIN discovery_tags dt ON dt.user_id = dta.user_id AND dt.id = dta.tag_id
               LEFT JOIN discovery_tag_aliases dta_alias ON dta_alias.user_id = dt.user_id AND dta_alias.tag_id = dt.id
               WHERE dta.user_id = t.user_id AND dta.target_kind = 'track' AND dta.target_id = t.id
                 AND (dt.normalized_name = roxi_search_normalize({tag}::text)
                      OR dta_alias.normalized_alias = roxi_search_normalize({tag}::text))
           ))
         ORDER BY t.id DESC
         LIMIT 200"
    )
    .select()
    .await?;

    rows.iter().map(library::map_track).collect()
}

async fn load_manual_playlist_tracks_with_meta(
    playlist_id: i64,
) -> laravel::Result<(Vec<TrackSummary>, Vec<PlaylistTrackMeta>)> {
    let rows = db::query!(
        "SELECT t.id, t.user_id, t.source_kind, t.file_id, t.telegram_document_id, t.media_chat_id, t.external_message_id,
            t.copied_from_track_id, t.track_identity, t.title, t.artist, t.album, t.genre,
            t.duration_seconds, t.size_bytes, t.mime_type, t.cover_file_id, t.favorite, t.rating,
            t.play_count, t.total_listened_seconds, t.completed_count, t.skip_count,
            extract(epoch from t.last_played_at)::bigint::text AS last_played_at_unix,
            pt.added_by_user_id, pt.copy_authorized,
            COALESCE((
                SELECT jsonb_agg(dt.name ORDER BY dt.name, dt.id)
                FROM discovery_tag_assignments dta
                JOIN discovery_tags dt ON dt.user_id = dta.user_id AND dt.id = dta.tag_id
                WHERE dta.user_id = t.user_id AND dta.target_kind = 'track' AND dta.target_id = t.id
            ), '[]'::jsonb)::text AS tags,
            COALESCE(length(btrim(d.lyrics)) > 0, false) AS has_lyrics,
            COALESCE(d.track_id IS NOT NULL AND (length(btrim(d.story)) > 0 OR length(btrim(d.headline)) > 0 OR length(btrim(d.artist_bio)) > 0 OR jsonb_array_length(d.fun_facts_json) > 0 OR jsonb_array_length(d.credits_json) > 0), false) AS has_dossier,
            COALESCE(d.is_public_showcase, false) AS is_public_showcase,
            (SELECT count(*)::bigint FROM media_track_comments mc WHERE mc.track_id = t.id) AS comment_count
         FROM media_playlist_tracks pt
         JOIN media_tracks t ON t.id = pt.track_id
         LEFT JOIN media_track_dossiers d ON d.track_id = t.id
         WHERE pt.playlist_id = {playlist_id}
         ORDER BY pt.position ASC, pt.track_id ASC"
    )
    .select()
    .await?;

    let mut tracks = Vec::with_capacity(rows.len());
    let mut meta = Vec::with_capacity(rows.len());
    for row in &rows {
        let track = library::map_track(row)?;
        meta.push(PlaylistTrackMeta {
            track_id: track.id.clone(),
            added_by_user_id: row.try_get::<i64>("added_by_user_id")?.to_string(),
            copy_authorized: row.try_get("copy_authorized")?,
        });
        tracks.push(track);
    }
    Ok((tracks, meta))
}

async fn load_manual_playlist_tracks(playlist_id: i64) -> laravel::Result<Vec<TrackSummary>> {
    Ok(load_manual_playlist_tracks_with_meta(playlist_id).await?.0)
}

pub async fn create_folder(user: &User, name: &str, parent_id: Option<i64>) -> laravel::Result<PlaylistFolderSummary> {
    let owner = identity::owner(user)?;
    let valid_name = validate_folder_name(name)?;

    db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        if let Some(pid) = parent_id {
            if pid <= 0 {
                return Err(laravel::abort_with(422, "Invalid parent folder identifier."));
            }
            let exists = MediaPlaylistFolder::query()
                .filter(MediaPlaylistFolder::id.eq(pid) & MediaPlaylistFolder::user_id.eq(user.id))
                .exists()
                .await?;
            if !exists {
                return Err(laravel::abort_with(404, "Playlist folder unavailable."));
            }
        }

        let dup = MediaPlaylistFolder::query()
            .filter(MediaPlaylistFolder::user_id.eq(user.id) & MediaPlaylistFolder::name.eq(&valid_name))
            .exists()
            .await?;
        if dup {
            return Err(laravel::abort_with(409, "Playlist folder already exists."));
        }

        let folder = create!(MediaPlaylistFolder {
            user,
            parent_id,
            name: valid_name,
        })
        .await?;
        Ok(map_folder_model(folder))
    })
    .await
}

pub async fn list_folders(user: &User) -> laravel::Result<Vec<PlaylistFolderSummary>> {
    let _owner = identity::owner(user)?;
    let folders = MediaPlaylistFolder::query()
        .filter(MediaPlaylistFolder::user_id.eq(user.id))
        .order_by(MediaPlaylistFolder::name.asc())
        .order_by(MediaPlaylistFolder::id.asc())
        .get()
        .await?;
    Ok(folders.into_iter().map(map_folder_model).collect())
}

pub async fn delete_folder(user: &User, folder_id: i64) -> laravel::Result<()> {
    let owner = identity::owner(user)?;
    if folder_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid folder identifier."));
    }
    db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        let Some(folder) = MediaPlaylistFolder::find(folder_id).await? else {
            return Err(laravel::abort_with(404, "Playlist folder unavailable."));
        };
        if !user.can(MediaPlaylistFolderPolicy::delete, &folder).await? {
            return Err(laravel::abort_with(404, "Playlist folder unavailable."));
        }
        folder.delete().await?;
        Ok(())
    })
    .await
}

pub async fn create_playlist(user: &User, input: CreatePlaylistInput) -> laravel::Result<PlaylistSummary> {
    let owner = identity::owner(user)?;
    let name = validate_playlist_name(&input.name)?;
    let description = validate_playlist_description(input.description.as_deref())?;
    let kind = validate_playlist_kind(&input.kind)?;
    let visibility = validate_visibility(&input.visibility)?;
    let smart_rules = validate_smart_rules(&kind, input.smart_rules)?;

    if input.encrypted && (visibility == "public" || input.allow_guest_playback || input.subscriber_only) {
        return Err(laravel::abort_with(
            422,
            "Encrypted playlists cannot be public, subscriber-only, or permit guest playback.",
        ));
    }
    if input.collaborative && kind == "smart" {
        return Err(laravel::abort_with(422, "Smart playlists cannot be collaborative."));
    }
    if input.subscriber_only && !super::curators::has_attested_curator_profile(owner).await? {
        return Err(laravel::abort_with(
            422,
            "Create an attested curator profile before marking playlists as subscriber-only.",
        ));
    }
    if kind == "smart" || input.collaborative || input.encrypted {
        identity::require_feature_gate(owner, roxifile_core::billing::GatedFeature::MusicProFeatures).await?;
    }

    db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        if input.encrypted && !has_active_device(owner).await? {
            return Err(laravel::abort_with(
                422,
                "Verify an active protection device before creating an encrypted playlist.",
            ));
        }

        if let Some(fid) = input.folder_id {
            if fid <= 0 {
                return Err(laravel::abort_with(422, "Invalid folder identifier."));
            }
            let ok = MediaPlaylistFolder::query()
                .filter(MediaPlaylistFolder::id.eq(fid) & MediaPlaylistFolder::user_id.eq(user.id))
                .exists()
                .await?;
            if !ok {
                return Err(laravel::abort_with(404, "Playlist folder unavailable."));
            }
        }

        if let Some(cover_id) = input.cover_file_id {
            if cover_id <= 0 {
                return Err(laravel::abort_with(422, "Invalid cover file identifier."));
            }
            let ok = File::query()
                .filter(File::id.eq(cover_id) & File::user_id.eq(user.id) & File::active())
                .exists()
                .await?;
            if !ok {
                return Err(laravel::abort_with(404, "Cover file unavailable."));
            }
        }

        let rules_json = smart_rules.as_ref().map(serde_json::to_string).transpose()?;
        let folder_id = input.folder_id;
        let cover_file_id = input.cover_file_id;
        let collaborative = input.collaborative;
        let allow_guest = input.allow_guest_playback;
        let allow_copy = input.allow_contributor_copy;
        let encrypted = input.encrypted;
        let subscriber_only = input.subscriber_only;

        let id = db::query!(
            "INSERT INTO media_playlists (
                owner_id, folder_id, name, description, kind, smart_rules, cover_file_id,
                visibility, collaborative, allow_guest_playback, allow_contributor_copy, encrypted, subscriber_only
             )
             VALUES (
                {owner}, {folder_id}, {name}, {description}, {kind}, CAST({rules_json}::text AS jsonb), {cover_file_id},
                {visibility}, {collaborative}, {allow_guest}, {allow_copy}, {encrypted}, {subscriber_only}
             )
             RETURNING id"
        )
        .insert_returning()
        .await?
        .ok_or_else(|| laravel::abort_with(500, "Playlist creation failed."))?
        .try_get::<i64>("id")?;

        db::query!(
            "INSERT INTO media_playlist_members (playlist_id, user_id, role)
             VALUES ({id}, {owner}, 'owner')"
        )
        .insert()
        .await?;

        load_playlist_summary(id).await
    })
    .await
}

pub async fn list_playlists(user: &User, query: PlaylistListQuery) -> laravel::Result<Vec<PlaylistSummary>> {
    let owner = identity::owner(user)?;
    let q = query
        .q
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let kind = query
        .kind
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(validate_playlist_kind)
        .transpose()?;
    let folder_id = query.folder_id;
    let tag = query
        .tag
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);

    let rows = db::query!(
        "SELECT p.id, p.owner_id, p.folder_id, p.name, p.description, p.kind, p.cover_file_id,
            p.visibility, p.collaborative, p.allow_guest_playback, p.allow_contributor_copy, p.encrypted, p.subscriber_only,
            (SELECT count(*)::bigint FROM media_playlist_follows f WHERE f.playlist_id = p.id) AS follower_count,
            (SELECT count(*)::bigint FROM media_playlist_likes l WHERE l.playlist_id = p.id) AS like_count,
            (SELECT count(*)::bigint FROM media_playlist_tracks pt WHERE pt.playlist_id = p.id) AS track_count,
            COALESCE((
                SELECT jsonb_agg(dt.name ORDER BY dt.name, dt.id)
                FROM discovery_tag_assignments dta
                JOIN discovery_tags dt ON dt.user_id = dta.user_id AND dt.id = dta.tag_id
                WHERE dta.user_id = p.owner_id AND dta.target_kind = 'playlist' AND dta.target_id = p.id
            ), '[]'::jsonb)::text AS tags
         FROM media_playlists p
         WHERE EXISTS (SELECT 1 FROM media_playlist_members m WHERE m.playlist_id = p.id AND m.user_id = {owner})
           AND ({folder_id}::bigint IS NULL OR p.folder_id = {folder_id}::bigint)
           AND ({kind}::text IS NULL OR p.kind = {kind}::text)
           AND ({q}::text IS NULL OR strpos(roxi_search_normalize(p.name || ' ' || p.description), roxi_search_normalize({q}::text)) > 0)
           AND ({tag}::text IS NULL OR EXISTS (
               SELECT 1
               FROM discovery_tag_assignments dta
               JOIN discovery_tags dt ON dt.user_id = dta.user_id AND dt.id = dta.tag_id
               LEFT JOIN discovery_tag_aliases dta_alias ON dta_alias.user_id = dt.user_id AND dta_alias.tag_id = dt.id
               WHERE dta.user_id = p.owner_id AND dta.target_kind = 'playlist' AND dta.target_id = p.id
                 AND (dt.normalized_name = roxi_search_normalize({tag}::text)
                      OR dta_alias.normalized_alias = roxi_search_normalize({tag}::text))
           ))
         ORDER BY p.id DESC"
    )
    .select()
    .await?;

    rows.iter().map(map_playlist_summary).collect()
}

pub async fn discover_public_playlists(q: Option<&str>) -> laravel::Result<Vec<PlaylistSummary>> {
    let q = q.map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned);
    let rows = db::query!(
        "SELECT p.id, p.owner_id, p.folder_id, p.name, p.description, p.kind, p.cover_file_id,
            p.visibility, p.collaborative, p.allow_guest_playback, p.allow_contributor_copy, p.encrypted, p.subscriber_only,
            (SELECT count(*)::bigint FROM media_playlist_follows f WHERE f.playlist_id = p.id) AS follower_count,
            (SELECT count(*)::bigint FROM media_playlist_likes l WHERE l.playlist_id = p.id) AS like_count,
            (SELECT count(*)::bigint FROM media_playlist_tracks pt WHERE pt.playlist_id = p.id) AS track_count,
            COALESCE((
                SELECT jsonb_agg(dt.name ORDER BY dt.name, dt.id)
                FROM discovery_tag_assignments dta
                JOIN discovery_tags dt ON dt.user_id = dta.user_id AND dt.id = dta.tag_id
                WHERE dta.user_id = p.owner_id AND dta.target_kind = 'playlist' AND dta.target_id = p.id
            ), '[]'::jsonb)::text AS tags
         FROM media_playlists p
         WHERE p.visibility = 'public' AND p.encrypted = false
           AND ({q}::text IS NULL OR strpos(roxi_search_normalize(p.name || ' ' || p.description), roxi_search_normalize({q}::text)) > 0)
         ORDER BY follower_count DESC, like_count DESC, p.id DESC
         LIMIT 50"
    )
    .select()
    .await?;

    rows.iter().map(map_playlist_summary).collect()
}

pub async fn show_playlist(user: Option<&User>, playlist_id: i64) -> laravel::Result<PlaylistDetail> {
    if playlist_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid playlist identifier."));
    }
    let meta = db::query!(
        "SELECT id, owner_id, kind, smart_rules::text AS smart_rules_text,
            visibility, allow_guest_playback, encrypted, subscriber_only
         FROM media_playlists
         WHERE id = {playlist_id}"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort_with(404, "Playlist unavailable."))?;

    let owner_id: i64 = meta.try_get("owner_id")?;
    let kind: String = meta.try_get("kind")?;
    let visibility: String = meta.try_get("visibility")?;
    let allow_guest: bool = meta.try_get("allow_guest_playback")?;
    let encrypted: bool = meta.try_get("encrypted")?;
    let subscriber_only: bool = meta.try_get("subscriber_only")?;
    let rules_text: Option<String> = meta.try_get("smart_rules_text")?;
    let smart_rules: Option<SmartPlaylistRules> = rules_text.as_deref().map(serde_json::from_str).transpose()?;

    let actor_id = match user {
        Some(u) => Some(identity::owner(u)?),
        None => None,
    };

    let role: Option<String> = if let Some(aid) = actor_id {
        db::query!("SELECT role FROM media_playlist_members WHERE playlist_id = {playlist_id} AND user_id = {aid}")
            .scalar::<String>()
            .await?
    } else {
        None
    };

    if role.is_none() {
        if encrypted || visibility != "public" {
            return Err(laravel::abort_with(404, "Playlist unavailable."));
        }
        if subscriber_only {
            let subscribed = match actor_id {
                Some(aid) => super::curators::has_active_curator_subscription(owner_id, aid).await?,
                None => false,
            };
            if !subscribed {
                return Err(laravel::abort_with(
                    402,
                    "An active curator subscription is required to view this playlist.",
                ));
            }
        }
        if actor_id.is_none() && !allow_guest {
            return Err(laravel::abort_with(
                403,
                "Guest playback is disabled for this playlist.",
            ));
        }
    }

    if encrypted {
        let aid = actor_id.ok_or_else(|| laravel::abort_with(403, "Authentication required."))?;
        if !has_active_device(aid).await? {
            return Err(laravel::abort_with(
                403,
                "An active verified protection device is required for encrypted playlists.",
            ));
        }
    }

    let mut summary = load_playlist_summary(playlist_id).await?;
    let (tracks, track_meta) = if kind == "smart" {
        let rules = smart_rules
            .as_ref()
            .ok_or_else(|| laravel::abort_with(500, "Corrupt smart playlist rules."))?;
        let evaluated = evaluate_smart_tracks(owner_id, rules).await?;
        summary.track_count = i64::try_from(evaluated.len()).unwrap_or(0);
        (evaluated, Vec::new())
    } else {
        load_manual_playlist_tracks_with_meta(playlist_id).await?
    };

    let (followed_by_actor, liked_by_actor) = if let Some(aid) = actor_id {
        let f = db::query!(
            "SELECT EXISTS(SELECT 1 FROM media_playlist_follows WHERE playlist_id = {playlist_id} AND user_id = {aid})"
        )
        .scalar::<bool>()
        .await?
            == Some(true);
        let l = db::query!(
            "SELECT EXISTS(SELECT 1 FROM media_playlist_likes WHERE playlist_id = {playlist_id} AND user_id = {aid})"
        )
        .scalar::<bool>()
        .await?
            == Some(true);
        (f, l)
    } else {
        (false, false)
    };

    let collaborators = if role.is_some() {
        let rows = db::query!(
            "SELECT m.user_id, u.name, u.email, m.role
             FROM media_playlist_members m
             JOIN users u ON u.id = m.user_id
             WHERE m.playlist_id = {playlist_id}
             ORDER BY m.joined_at ASC, m.user_id ASC"
        )
        .select()
        .await?;
        rows.iter()
            .map(|r| {
                Ok(PlaylistCollaboratorSummary {
                    user_id: r.try_get::<i64>("user_id")?.to_string(),
                    name: r.try_get("name")?,
                    email: r.try_get("email")?,
                    role: r.try_get("role")?,
                })
            })
            .collect::<laravel::Result<Vec<_>>>()?
    } else {
        Vec::new()
    };

    let snap_rows = db::query!(
        "SELECT id, label, track_ids::text AS track_ids_text,
            extract(epoch from created_at)::bigint::text AS created_at_unix
         FROM media_playlist_snapshots
         WHERE playlist_id = {playlist_id}
         ORDER BY id DESC
         LIMIT 20"
    )
    .select()
    .await?;
    let mut snapshots = Vec::with_capacity(snap_rows.len());
    for r in &snap_rows {
        let raw_ids: Vec<i64> = serde_json::from_str(&r.try_get::<String>("track_ids_text")?)?;
        snapshots.push(PlaylistSnapshotSummary {
            id: r.try_get::<i64>("id")?.to_string(),
            label: r.try_get("label")?,
            track_ids: raw_ids.into_iter().map(|v| v.to_string()).collect(),
            created_at_unix: r.try_get("created_at_unix")?,
        });
    }

    Ok(PlaylistDetail {
        playlist: summary,
        role,
        followed_by_actor,
        liked_by_actor,
        smart_rules,
        tracks,
        track_meta,
        collaborators,
        snapshots,
    })
}

pub async fn update_playlist(
    user: &User,
    playlist_id: i64,
    input: UpdatePlaylistInput,
) -> laravel::Result<PlaylistSummary> {
    let actor = identity::owner(user)?;
    if playlist_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid playlist identifier."));
    }

    let touches_owner_settings = input.visibility.is_some()
        || input.collaborative.is_some()
        || input.allow_guest_playback.is_some()
        || input.allow_contributor_copy.is_some()
        || input.encrypted.is_some()
        || input.subscriber_only.is_some();

    db::transaction(async |_| {
        catalog::lock_owner(actor).await?;
        let prow = db::query!(
            "SELECT p.owner_id, p.folder_id, p.name, p.description, p.kind,
                p.smart_rules::text AS smart_rules_text, p.cover_file_id,
                p.visibility, p.collaborative, p.allow_guest_playback,
                p.allow_contributor_copy, p.encrypted, p.subscriber_only, m.role
             FROM media_playlists p
             JOIN media_playlist_members m ON m.playlist_id = p.id AND m.user_id = {actor}
             WHERE p.id = {playlist_id}
             FOR UPDATE OF p"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort_with(404, "Playlist unavailable."))?;

        let owner_id: i64 = prow.try_get("owner_id")?;
        let role: String = prow.try_get("role")?;
        if role != "owner" && role != "editor" {
            return Err(laravel::abort_with(
                403,
                "Only owners or editors can update this playlist.",
            ));
        }
        if touches_owner_settings && role != "owner" {
            return Err(laravel::abort_with(
                403,
                "Only playlist owners can change sharing or privacy settings.",
            ));
        }

        let kind: String = prow.try_get("kind")?;
        let current_folder: Option<i64> = prow.try_get("folder_id")?;
        let current_cover: Option<i64> = prow.try_get("cover_file_id")?;
        let current_name: String = prow.try_get("name")?;
        let current_desc: String = prow.try_get("description")?;
        let current_rules_text: Option<String> = prow.try_get("smart_rules_text")?;
        let current_visibility: String = prow.try_get("visibility")?;
        let current_collab: bool = prow.try_get("collaborative")?;
        let current_guest: bool = prow.try_get("allow_guest_playback")?;
        let current_copy: bool = prow.try_get("allow_contributor_copy")?;
        let current_encrypted: bool = prow.try_get("encrypted")?;
        let current_sub_only: bool = prow.try_get("subscriber_only")?;

        let name = match input.name {
            Some(ref raw) => validate_playlist_name(raw)?,
            None => current_name,
        };
        let description = match input.description {
            Some(ref opt) => validate_playlist_description(opt.as_deref())?,
            None => current_desc,
        };
        let folder_id = match input.folder_id {
            Some(Some(fid)) => {
                if fid <= 0 {
                    return Err(laravel::abort_with(422, "Invalid folder identifier."));
                }
                if role != "owner" && Some(fid) != current_folder {
                    return Err(laravel::abort_with(403, "Only playlist owners can move playlists between folders."));
                }
                if role == "owner" {
                    let ok = db::query!(
                        "SELECT EXISTS(SELECT 1 FROM media_playlist_folders WHERE id = {fid} AND user_id = {actor})"
                    )
                    .scalar::<bool>()
                    .await?;
                    if ok != Some(true) {
                        return Err(laravel::abort_with(404, "Playlist folder unavailable."));
                    }
                }
                Some(fid)
            }
            Some(None) => {
                if role != "owner" && current_folder.is_some() {
                    return Err(laravel::abort_with(403, "Only playlist owners can move playlists between folders."));
                }
                None
            }
            None => current_folder,
        };
        let cover_file_id = match input.cover_file_id {
            Some(Some(cid)) => {
                if cid <= 0 {
                    return Err(laravel::abort_with(422, "Invalid cover file identifier."));
                }
                if Some(cid) != current_cover {
                    if role != "owner" {
                        return Err(laravel::abort_with(403, "Only playlist owners can change cover artwork."));
                    }
                    let ok = db::query!(
                        "SELECT EXISTS(SELECT 1 FROM files WHERE id = {cid} AND user_id = {actor} AND deleted_at IS NULL)"
                    )
                    .scalar::<bool>()
                    .await?;
                    if ok != Some(true) {
                        return Err(laravel::abort_with(404, "Cover file unavailable."));
                    }
                }
                Some(cid)
            }
            Some(None) => {
                if role != "owner" && current_cover.is_some() {
                    return Err(laravel::abort_with(403, "Only playlist owners can change cover artwork."));
                }
                None
            }
            None => current_cover,
        };
        let rules_json = match input.smart_rules {
            Some(rules) => validate_smart_rules(&kind, Some(rules))?
                .as_ref()
                .map(serde_json::to_string)
                .transpose()?,
            None => current_rules_text,
        };
        let visibility = match input.visibility {
            Some(ref raw) => validate_visibility(raw)?,
            None => current_visibility,
        };
        let collaborative = input.collaborative.unwrap_or(current_collab);
        let allow_guest = input.allow_guest_playback.unwrap_or(current_guest);
        let allow_copy = input.allow_contributor_copy.unwrap_or(current_copy);
        let encrypted = input.encrypted.unwrap_or(current_encrypted);
        let subscriber_only = input.subscriber_only.unwrap_or(current_sub_only);

        if encrypted && (visibility == "public" || allow_guest || subscriber_only) {
            return Err(laravel::abort_with(
                422,
                "Encrypted playlists cannot be public, subscriber-only, or permit guest playback.",
            ));
        }
        if subscriber_only && !super::curators::has_attested_curator_profile(owner_id).await? {
            return Err(laravel::abort_with(
                422,
                "Create an attested curator profile before marking playlists as subscriber-only.",
            ));
        }
        if collaborative && kind == "smart" {
            return Err(laravel::abort_with(422, "Smart playlists cannot be collaborative."));
        }
        if encrypted && !has_active_device(owner_id).await? {
            return Err(laravel::abort_with(
                422,
                "Verify an active protection device before enabling playlist encryption.",
            ));
        }

        db::query!(
            "UPDATE media_playlists
             SET folder_id = {folder_id},
                 name = {name},
                 description = {description},
                 smart_rules = CAST({rules_json}::text AS jsonb),
                 cover_file_id = {cover_file_id},
                 visibility = {visibility},
                 collaborative = {collaborative},
                 allow_guest_playback = {allow_guest},
                 allow_contributor_copy = {allow_copy},
                 encrypted = {encrypted},
                 subscriber_only = {subscriber_only},
                 updated_at = clock_timestamp()
             WHERE id = {playlist_id}"
        )
        .update()
        .await?;

        load_playlist_summary(playlist_id).await
    })
    .await
}

pub async fn delete_playlist(user: &User, playlist_id: i64) -> laravel::Result<()> {
    let actor = identity::owner(user)?;
    if playlist_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid playlist identifier."));
    }
    db::transaction(async |_| {
        catalog::lock_owner(actor).await?;
        let playlist = MediaPlaylist::query()
            .filter(MediaPlaylist::id.eq(playlist_id))
            .lock_for_update()
            .first()
            .await?
            .ok_or_else(|| laravel::abort_with(404, "Playlist unavailable."))?;
        if !user.can(MediaPlaylistPolicy::delete, &playlist).await? {
            return Err(laravel::abort_with(403, "Only playlist owners can delete playlists."));
        }
        db::query!(
            "DELETE FROM discovery_tag_assignments
             WHERE user_id = {actor} AND target_kind = 'playlist' AND target_id = {playlist_id}"
        )
        .delete()
        .await?;
        playlist.delete().await?;
        Ok(())
    })
    .await
}

fn check_playlist_add_permission(kind: &str, collaborative: bool, role: &str) -> laravel::Result<()> {
    if kind == "smart" {
        return Err(laravel::abort_with(422, "Cannot manually edit smart playlist tracks."));
    }
    let allowed = role == "owner" || role == "editor" || (role == "contributor" && collaborative);
    if !allowed {
        return Err(laravel::abort_with(
            403,
            "Not permitted to add tracks to this playlist.",
        ));
    }
    Ok(())
}

pub(crate) async fn ensure_can_add_tracks(actor: i64, playlist_id: i64) -> laravel::Result<()> {
    if playlist_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid playlist identifier."));
    }
    let prow = db::query!(
        "SELECT p.kind, p.collaborative, m.role
         FROM media_playlists p
         JOIN media_playlist_members m ON m.playlist_id = p.id AND m.user_id = {actor}
         WHERE p.id = {playlist_id}"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort_with(404, "Playlist unavailable."))?;

    check_playlist_add_permission(
        &prow.try_get::<String>("kind")?,
        prow.try_get::<bool>("collaborative")?,
        &prow.try_get::<String>("role")?,
    )
}

pub(crate) async fn append_tracks_locked(actor: i64, playlist_id: i64, track_ids: &[i64]) -> laravel::Result<i64> {
    if playlist_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid playlist identifier."));
    }
    let prow = db::query!(
        "SELECT p.kind, p.collaborative, m.role
         FROM media_playlists p
         JOIN media_playlist_members m ON m.playlist_id = p.id AND m.user_id = {actor}
         WHERE p.id = {playlist_id}
         FOR UPDATE OF p"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort_with(404, "Playlist unavailable."))?;

    check_playlist_add_permission(
        &prow.try_get::<String>("kind")?,
        prow.try_get::<bool>("collaborative")?,
        &prow.try_get::<String>("role")?,
    )?;

    let mut unique_ids = Vec::with_capacity(track_ids.len());
    for &tid in track_ids {
        if tid > 0 && !unique_ids.contains(&tid) {
            unique_ids.push(tid);
        }
    }
    if unique_ids.is_empty() {
        return Ok(0);
    }

    let tracks_json = serde_json::to_string(&unique_ids)?;
    let res = db::query!(
        "WITH ordered AS (
            SELECT value::bigint AS track_id, ordinality
            FROM jsonb_array_elements_text(CAST({tracks_json} AS jsonb)) WITH ORDINALITY
        ),
        candidates AS (
            SELECT o.track_id,
                   row_number() OVER (ORDER BY o.ordinality ASC) - 1 AS offset_pos
            FROM ordered o
            JOIN media_tracks t ON t.id = o.track_id AND t.user_id = {actor}
            WHERE NOT EXISTS (
                SELECT 1 FROM media_playlist_tracks existing
                WHERE existing.playlist_id = {playlist_id} AND existing.track_id = o.track_id
            )
        ),
        base AS (
            SELECT COALESCE(max(position) + 1, 0)::integer AS start_pos
            FROM media_playlist_tracks
            WHERE playlist_id = {playlist_id}
        )
        INSERT INTO media_playlist_tracks (playlist_id, track_id, position, added_by_user_id, copy_authorized)
        SELECT {playlist_id}, c.track_id, (b.start_pos + c.offset_pos)::integer, {actor}, false
        FROM candidates c
        CROSS JOIN base b
        ON CONFLICT (playlist_id, track_id) DO NOTHING"
    )
    .insert()
    .await?;

    Ok(i64::try_from(res.rows_affected()).unwrap_or(0))
}

pub(crate) async fn append_chat_tracks_locked(actor: i64, playlist_id: i64, chat_id: i64) -> laravel::Result<i64> {
    if playlist_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid playlist identifier."));
    }
    let prow = db::query!(
        "SELECT p.kind, p.collaborative, m.role
         FROM media_playlists p
         JOIN media_playlist_members m ON m.playlist_id = p.id AND m.user_id = {actor}
         WHERE p.id = {playlist_id}
         FOR UPDATE OF p"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort_with(404, "Playlist unavailable."))?;

    check_playlist_add_permission(
        &prow.try_get::<String>("kind")?,
        prow.try_get::<bool>("collaborative")?,
        &prow.try_get::<String>("role")?,
    )?;

    let res = db::query!(
        "WITH candidates AS (
            SELECT t.id AS track_id,
                   row_number() OVER (ORDER BY t.external_message_id DESC NULLS LAST, t.id DESC) - 1 AS offset_pos
            FROM media_tracks t
            WHERE t.user_id = {actor}
              AND t.media_chat_id = {chat_id}
              AND NOT EXISTS (
                  SELECT 1 FROM media_playlist_tracks existing
                  WHERE existing.playlist_id = {playlist_id} AND existing.track_id = t.id
              )
        ),
        base AS (
            SELECT COALESCE(max(position) + 1, 0)::integer AS start_pos
            FROM media_playlist_tracks
            WHERE playlist_id = {playlist_id}
        )
        INSERT INTO media_playlist_tracks (playlist_id, track_id, position, added_by_user_id, copy_authorized)
        SELECT {playlist_id}, c.track_id, (b.start_pos + c.offset_pos)::integer, {actor}, false
        FROM candidates c
        CROSS JOIN base b
        ON CONFLICT (playlist_id, track_id) DO NOTHING"
    )
    .insert()
    .await?;

    Ok(i64::try_from(res.rows_affected()).unwrap_or(0))
}

pub async fn mutate_playlist_tracks(
    user: &User,
    playlist_id: i64,
    input: MutatePlaylistTracksInput,
) -> laravel::Result<Vec<TrackSummary>> {
    let actor = identity::owner(user)?;
    if playlist_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid playlist identifier."));
    }
    let op = input.op.trim().to_ascii_lowercase();
    if !matches!(op.as_str(), "add" | "remove" | "reorder") {
        return Err(laravel::abort_with(422, "Invalid track mutation operation."));
    }
    if input.track_ids.is_empty() || input.track_ids.len() > 200 {
        return Err(laravel::abort_with(422, "Provide between 1 and 200 track identifiers."));
    }
    let mut unique_tracks = Vec::with_capacity(input.track_ids.len());
    for &tid in &input.track_ids {
        if tid <= 0 {
            return Err(laravel::abort_with(422, "Invalid track identifier."));
        }
        if !unique_tracks.contains(&tid) {
            unique_tracks.push(tid);
        }
    }

    db::transaction(async |_| {
        catalog::lock_owner(actor).await?;
        let prow = db::query!(
            "SELECT p.kind, p.collaborative, m.role
             FROM media_playlists p
             JOIN media_playlist_members m ON m.playlist_id = p.id AND m.user_id = {actor}
             WHERE p.id = {playlist_id}
             FOR UPDATE OF p"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort_with(404, "Playlist unavailable."))?;

        let kind: String = prow.try_get("kind")?;
        let collaborative: bool = prow.try_get("collaborative")?;
        let role: String = prow.try_get("role")?;

        if kind == "smart" {
            return Err(laravel::abort_with(422, "Cannot manually edit smart playlist tracks."));
        }

        match op.as_str() {
            "add" => {
                let allowed = role == "owner" || role == "editor" || (role == "contributor" && collaborative);
                if !allowed {
                    return Err(laravel::abort_with(403, "Not permitted to add tracks to this playlist."));
                }
                let tracks_json = serde_json::to_string(&unique_tracks)?;
                let owned = db::query!(
                    "SELECT count(*)::bigint FROM media_tracks
                     WHERE user_id = {actor}
                       AND id IN (SELECT value::bigint FROM jsonb_array_elements_text(CAST({tracks_json} AS jsonb)))"
                )
                .scalar::<i64>()
                .await?
                .unwrap_or(0);
                if owned != i64::try_from(unique_tracks.len()).unwrap_or(0) {
                    return Err(laravel::abort_with(404, "Track unavailable."));
                }

                let mut next_pos = db::query!(
                    "SELECT COALESCE(max(position) + 1, 0)::integer FROM media_playlist_tracks WHERE playlist_id = {playlist_id}"
                )
                .scalar::<i32>()
                .await?
                .unwrap_or(0);

                let copy_auth = input.copy_authorized;
                for tid in unique_tracks {
                    let res = db::query!(
                        "INSERT INTO media_playlist_tracks (playlist_id, track_id, position, added_by_user_id, copy_authorized)
                         VALUES ({playlist_id}, {tid}, {next_pos}, {actor}, {copy_auth})
                         ON CONFLICT DO NOTHING"
                    )
                    .insert()
                    .await?;
                    if res.rows_affected() > 0 {
                        next_pos += 1;
                    }
                }
            }
            "remove" => {
                if role == "viewer" {
                    return Err(laravel::abort_with(403, "Viewers cannot remove tracks."));
                }
                for tid in unique_tracks {
                    if role == "contributor" {
                        let added_by = db::query!(
                            "SELECT added_by_user_id FROM media_playlist_tracks WHERE playlist_id = {playlist_id} AND track_id = {tid}"
                        )
                        .scalar::<i64>()
                        .await?;
                        if let Some(uid) = added_by
                            && uid != actor
                        {
                            return Err(laravel::abort_with(
                                403,
                                "Contributors may only remove tracks they added.",
                            ));
                        }
                    }
                    db::query!("DELETE FROM media_playlist_tracks WHERE playlist_id = {playlist_id} AND track_id = {tid}")
                        .delete()
                        .await?;
                }
            }
            "reorder" => {
                if role != "owner" && role != "editor" {
                    return Err(laravel::abort_with(403, "Only owners or editors can reorder tracks."));
                }
                for (idx, tid) in unique_tracks.into_iter().enumerate() {
                    let pos = i32::try_from(idx).unwrap_or(i32::MAX);
                    let updated = db::query!(
                        "UPDATE media_playlist_tracks
                         SET position = {pos}
                         WHERE playlist_id = {playlist_id} AND track_id = {tid}"
                    )
                    .update()
                    .await?;
                    if updated == 0 {
                        return Err(laravel::abort_with(422, "All reordered tracks must belong to the playlist."));
                    }
                }
            }
            _ => {}
        }

        load_manual_playlist_tracks(playlist_id).await
    })
    .await
}

pub async fn create_snapshot(user: &User, playlist_id: i64, label: &str) -> laravel::Result<PlaylistSnapshotSummary> {
    let actor = identity::owner(user)?;
    if playlist_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid playlist identifier."));
    }
    let valid_label = validate_snapshot_label(label)?;
    identity::require_feature_gate(actor, roxifile_core::billing::GatedFeature::MusicProFeatures).await?;

    db::transaction(async |_| {
        catalog::lock_owner(actor).await?;
        let prow = db::query!(
            "SELECT p.owner_id, p.kind, p.smart_rules::text AS smart_rules_text, m.role
             FROM media_playlists p
             JOIN media_playlist_members m ON m.playlist_id = p.id AND m.user_id = {actor}
             WHERE p.id = {playlist_id}"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort_with(404, "Playlist unavailable."))?;

        let role: String = prow.try_get("role")?;
        if role != "owner" && role != "editor" {
            return Err(laravel::abort_with(403, "Only owners or editors can save snapshots."));
        }

        let owner_id: i64 = prow.try_get("owner_id")?;
        let kind: String = prow.try_get("kind")?;
        let tracks = if kind == "smart" {
            let rules_text: String = prow.try_get("smart_rules_text")?;
            let rules: SmartPlaylistRules = serde_json::from_str(&rules_text)?;
            evaluate_smart_tracks(owner_id, &rules).await?
        } else {
            load_manual_playlist_tracks(playlist_id).await?
        };
        let track_ids: Vec<i64> = tracks.iter().filter_map(|t| t.id.parse::<i64>().ok()).collect();
        let ids_json = serde_json::to_string(&track_ids)?;

        let row = db::query!(
            "INSERT INTO media_playlist_snapshots (playlist_id, created_by_user_id, label, track_ids)
             VALUES ({playlist_id}, {actor}, {valid_label}, CAST({ids_json} AS jsonb))
             RETURNING id, label, extract(epoch from created_at)::bigint::text AS created_at_unix"
        )
        .insert_returning()
        .await?
        .ok_or_else(|| laravel::abort_with(500, "Snapshot creation failed."))?;

        Ok(PlaylistSnapshotSummary {
            id: row.try_get::<i64>("id")?.to_string(),
            label: row.try_get("label")?,
            track_ids: track_ids.into_iter().map(|v| v.to_string()).collect(),
            created_at_unix: row.try_get("created_at_unix")?,
        })
    })
    .await
}

pub async fn restore_snapshot(
    user: &User,
    playlist_id: i64,
    snapshot_id: i64,
) -> laravel::Result<RestoreSnapshotResult> {
    let actor = identity::owner(user)?;
    if playlist_id <= 0 || snapshot_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid identifier."));
    }
    identity::require_feature_gate(actor, roxifile_core::billing::GatedFeature::MusicProFeatures).await?;
    db::transaction(async |_| {
        catalog::lock_owner(actor).await?;
        let prow = db::query!(
            "SELECT p.kind, m.role
             FROM media_playlists p
             JOIN media_playlist_members m ON m.playlist_id = p.id AND m.user_id = {actor}
             WHERE p.id = {playlist_id}
             FOR UPDATE OF p"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort_with(404, "Playlist unavailable."))?;

        let role: String = prow.try_get("role")?;
        if role != "owner" && role != "editor" {
            return Err(laravel::abort_with(
                403,
                "Only owners or editors can restore snapshots.",
            ));
        }
        let kind: String = prow.try_get("kind")?;
        if kind != "manual" {
            return Err(laravel::abort_with(
                422,
                "Snapshots can only be restored on manual playlists.",
            ));
        }

        let ids_text = db::query!(
            "SELECT track_ids::text AS track_ids_text
             FROM media_playlist_snapshots
             WHERE id = {snapshot_id} AND playlist_id = {playlist_id}"
        )
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort_with(404, "Snapshot unavailable."))?;

        let raw_ids: Vec<i64> = serde_json::from_str(&ids_text)?;
        let mut unique_ids = Vec::with_capacity(raw_ids.len());
        let mut seen = HashSet::with_capacity(raw_ids.len());
        for tid in raw_ids {
            if tid > 0 && seen.insert(tid) {
                unique_ids.push(tid);
            }
        }

        let existing_rows = db::query!(
            "SELECT track_id, added_by_user_id, copy_authorized
             FROM media_playlist_tracks
             WHERE playlist_id = {playlist_id}"
        )
        .select()
        .await?;
        let mut existing_meta: HashMap<i64, (i64, bool)> = HashMap::with_capacity(existing_rows.len());
        for row in &existing_rows {
            existing_meta.insert(
                row.try_get::<i64>("track_id")?,
                (
                    row.try_get::<i64>("added_by_user_id")?,
                    row.try_get::<bool>("copy_authorized")?,
                ),
            );
        }

        let live_set: HashSet<i64> = if unique_ids.is_empty() {
            HashSet::new()
        } else {
            let ids_json = serde_json::to_string(&unique_ids)?;
            let live_rows = db::query!(
                "SELECT id FROM media_tracks
                 WHERE id IN (SELECT value::bigint FROM jsonb_array_elements_text(CAST({ids_json} AS jsonb)))"
            )
            .select()
            .await?;
            live_rows
                .iter()
                .map(|r| r.try_get::<i64>("id"))
                .collect::<Result<HashSet<i64>, _>>()?
        };

        db::query!("DELETE FROM media_playlist_tracks WHERE playlist_id = {playlist_id}")
            .delete()
            .await?;

        let mut restored_count = 0i64;
        for tid in unique_ids {
            if !live_set.contains(&tid) {
                continue;
            }
            let pos = i32::try_from(restored_count).unwrap_or(i32::MAX);
            let (added_by, copy_auth) = existing_meta.get(&tid).copied().unwrap_or((actor, false));
            db::query!(
                "INSERT INTO media_playlist_tracks (playlist_id, track_id, position, added_by_user_id, copy_authorized)
                 VALUES ({playlist_id}, {tid}, {pos}, {added_by}, {copy_auth})"
            )
            .insert()
            .await?;
            restored_count += 1;
        }

        let tracks = load_manual_playlist_tracks(playlist_id).await?;
        Ok(RestoreSnapshotResult { tracks, restored_count })
    })
    .await
}

pub async fn assign_playlist_tags(
    user: &User,
    playlist_id: i64,
    tag_ids: Vec<i64>,
) -> laravel::Result<PlaylistSummary> {
    let owner = identity::owner(user)?;
    if playlist_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid playlist identifier."));
    }
    let unique_tags = validate_tag_ids(&tag_ids)?;

    db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        let ok = MediaPlaylist::query()
            .filter(MediaPlaylist::id.eq(playlist_id) & MediaPlaylist::owner_id.eq(user.id))
            .exists()
            .await?;
        if !ok {
            return Err(laravel::abort_with(404, "Playlist unavailable."));
        }

        let owned_tags = DiscoveryTag::query()
            .filter(DiscoveryTag::user_id.eq(user.id) & DiscoveryTag::id.is_in(unique_tags.iter().copied()))
            .count()
            .await?;
        if usize::try_from(owned_tags).unwrap_or(0) != unique_tags.len() {
            return Err(laravel::abort_with(404, "Tag unavailable."));
        }

        for tag_id in unique_tags {
            db::query!(
                "INSERT INTO discovery_tag_assignments (user_id, tag_id, target_kind, target_id)
                 VALUES ({owner}, {tag_id}, 'playlist', {playlist_id})
                 ON CONFLICT DO NOTHING"
            )
            .insert()
            .await?;
        }
        load_playlist_summary(playlist_id).await
    })
    .await
}

pub async fn unassign_playlist_tags(
    user: &User,
    playlist_id: i64,
    tag_ids: Vec<i64>,
) -> laravel::Result<PlaylistSummary> {
    let owner = identity::owner(user)?;
    if playlist_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid playlist identifier."));
    }
    let unique_tags = validate_tag_ids(&tag_ids)?;

    db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        let ok = MediaPlaylist::query()
            .filter(MediaPlaylist::id.eq(playlist_id) & MediaPlaylist::owner_id.eq(user.id))
            .exists()
            .await?;
        if !ok {
            return Err(laravel::abort_with(404, "Playlist unavailable."));
        }
        let tags_json = serde_json::to_string(&unique_tags)?;
        db::query!(
            "DELETE FROM discovery_tag_assignments
             WHERE user_id = {owner} AND target_kind = 'playlist' AND target_id = {playlist_id}
               AND tag_id IN (SELECT value::bigint FROM jsonb_array_elements_text(CAST({tags_json} AS jsonb)))"
        )
        .delete()
        .await?;
        load_playlist_summary(playlist_id).await
    })
    .await
}

pub async fn upsert_collaborator(
    user: &User,
    playlist_id: i64,
    email: &str,
    role: &str,
) -> laravel::Result<PlaylistCollaboratorSummary> {
    let actor = identity::owner(user)?;
    if playlist_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid playlist identifier."));
    }
    let valid_role = validate_collaborator_role(role)?;
    let norm_email = email.trim().to_ascii_lowercase();
    if norm_email.is_empty() || !norm_email.contains('@') {
        return Err(laravel::abort_with(422, "Invalid collaborator email."));
    }
    identity::require_feature_gate(actor, roxifile_core::billing::GatedFeature::MusicProFeatures).await?;

    db::transaction(async |_| {
        catalog::lock_owner(actor).await?;
        let prow = db::query!("SELECT owner_id, encrypted FROM media_playlists WHERE id = {playlist_id} FOR UPDATE")
            .select_one()
            .await?
            .ok_or_else(|| laravel::abort_with(404, "Playlist unavailable."))?;
        let owner_id: i64 = prow.try_get("owner_id")?;
        if owner_id != actor {
            return Err(laravel::abort_with(
                403,
                "Only playlist owners can manage collaborators.",
            ));
        }
        let encrypted: bool = prow.try_get("encrypted")?;

        let urow = db::query!("SELECT id, name, email FROM users WHERE lower(email) = {norm_email} LIMIT 1")
            .select_one()
            .await?
            .ok_or_else(|| laravel::abort_with(404, "Collaborator account unavailable."))?;
        let target_id: i64 = urow.try_get("id")?;
        if target_id == owner_id {
            return Err(laravel::abort_with(422, "Playlist owner cannot be reassigned."));
        }
        if encrypted && !has_active_device(target_id).await? {
            return Err(laravel::abort_with(
                422,
                "Collaborator must have an active verified protection device for encrypted playlists.",
            ));
        }

        db::query!(
            "INSERT INTO media_playlist_members (playlist_id, user_id, role)
             VALUES ({playlist_id}, {target_id}, {valid_role})
             ON CONFLICT (playlist_id, user_id) DO UPDATE SET role = EXCLUDED.role"
        )
        .insert()
        .await?;

        Ok(PlaylistCollaboratorSummary {
            user_id: target_id.to_string(),
            name: urow.try_get("name")?,
            email: urow.try_get("email")?,
            role: valid_role,
        })
    })
    .await
}

pub async fn remove_collaborator(user: &User, playlist_id: i64, member_user_id: i64) -> laravel::Result<()> {
    let actor = identity::owner(user)?;
    if playlist_id <= 0 || member_user_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid identifier."));
    }
    db::transaction(async |_| {
        catalog::lock_owner(actor).await?;
        let owner_id = db::query!("SELECT owner_id FROM media_playlists WHERE id = {playlist_id}")
            .scalar::<i64>()
            .await?
            .ok_or_else(|| laravel::abort_with(404, "Playlist unavailable."))?;
        if owner_id != actor {
            return Err(laravel::abort_with(
                403,
                "Only playlist owners can remove collaborators.",
            ));
        }
        if member_user_id == owner_id {
            return Err(laravel::abort_with(422, "Cannot remove playlist owner."));
        }
        let deleted = db::query!(
            "DELETE FROM media_playlist_members WHERE playlist_id = {playlist_id} AND user_id = {member_user_id}"
        )
        .delete()
        .await?;
        if deleted == 0 {
            return Err(laravel::abort_with(404, "Collaborator unavailable."));
        }
        Ok(())
    })
    .await
}

async fn ensure_social_access(actor_id: i64, playlist_id: i64) -> laravel::Result<()> {
    let allowed = db::query!(
        "SELECT EXISTS(
            SELECT 1 FROM media_playlists p
            WHERE p.id = {playlist_id}
              AND (
                  (p.visibility = 'public' AND p.encrypted = false)
                  OR EXISTS(SELECT 1 FROM media_playlist_members m WHERE m.playlist_id = p.id AND m.user_id = {actor_id})
              )
        )"
    )
    .scalar::<bool>()
    .await?;
    if allowed != Some(true) {
        return Err(laravel::abort_with(404, "Playlist unavailable."));
    }
    Ok(())
}

pub async fn toggle_follow(user: &User, playlist_id: i64) -> laravel::Result<ToggleStateResult> {
    let actor = identity::owner(user)?;
    if playlist_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid playlist identifier."));
    }
    db::transaction(async |_| {
        catalog::lock_owner(actor).await?;
        ensure_social_access(actor, playlist_id).await?;
        let deleted =
            db::query!("DELETE FROM media_playlist_follows WHERE playlist_id = {playlist_id} AND user_id = {actor}")
                .delete()
                .await?;
        let active = if deleted == 0 {
            db::query!("INSERT INTO media_playlist_follows (playlist_id, user_id) VALUES ({playlist_id}, {actor})")
                .insert()
                .await?;
            true
        } else {
            false
        };
        let count = db::query!("SELECT count(*)::bigint FROM media_playlist_follows WHERE playlist_id = {playlist_id}")
            .scalar::<i64>()
            .await?
            .unwrap_or(0);
        Ok(ToggleStateResult { active, count })
    })
    .await
}

pub async fn toggle_like(user: &User, playlist_id: i64) -> laravel::Result<ToggleStateResult> {
    let actor = identity::owner(user)?;
    if playlist_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid playlist identifier."));
    }
    db::transaction(async |_| {
        catalog::lock_owner(actor).await?;
        ensure_social_access(actor, playlist_id).await?;
        let deleted =
            db::query!("DELETE FROM media_playlist_likes WHERE playlist_id = {playlist_id} AND user_id = {actor}")
                .delete()
                .await?;
        let active = if deleted == 0 {
            db::query!("INSERT INTO media_playlist_likes (playlist_id, user_id) VALUES ({playlist_id}, {actor})")
                .insert()
                .await?;
            true
        } else {
            false
        };
        let count = db::query!("SELECT count(*)::bigint FROM media_playlist_likes WHERE playlist_id = {playlist_id}")
            .scalar::<i64>()
            .await?
            .unwrap_or(0);
        Ok(ToggleStateResult { active, count })
    })
    .await
}

pub async fn copy_contributor_track(user: &User, playlist_id: i64, track_id: i64) -> laravel::Result<TrackSummary> {
    let actor = identity::owner(user)?;
    if playlist_id <= 0 || track_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid identifier."));
    }

    db::transaction(async |_| {
        catalog::lock_owner(actor).await?;
        let prow = db::query!(
            "SELECT p.allow_contributor_copy, p.encrypted, m.role
             FROM media_playlists p
             JOIN media_playlist_members m ON m.playlist_id = p.id AND m.user_id = {actor}
             WHERE p.id = {playlist_id}"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort_with(404, "Playlist unavailable."))?;

        let allow_copy: bool = prow.try_get("allow_contributor_copy")?;
        let encrypted: bool = prow.try_get("encrypted")?;
        if encrypted || !allow_copy {
            return Err(laravel::abort_with(403, "Track copying is not permitted on this playlist."));
        }

        let trow = db::query!(
            "SELECT pt.copy_authorized, t.title, t.artist, t.album, t.genre, t.duration_seconds, t.size_bytes, t.mime_type
             FROM media_playlist_tracks pt
             JOIN media_tracks t ON t.id = pt.track_id
             WHERE pt.playlist_id = {playlist_id} AND pt.track_id = {track_id}"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort_with(404, "Track unavailable in playlist."))?;

        if !trow.try_get::<bool>("copy_authorized")? {
            return Err(laravel::abort_with(
                403,
                "Contributor did not authorize copying this track.",
            ));
        }

        let identity_key = format!("copy:{playlist_id}:{track_id}");
        let title: String = trow.try_get("title")?;
        let artist: String = trow.try_get("artist")?;
        let album: String = trow.try_get("album")?;
        let genre: String = trow.try_get("genre")?;
        let duration: i32 = trow.try_get("duration_seconds")?;
        let size: i64 = trow.try_get("size_bytes")?;
        let mime_type: String = trow.try_get("mime_type")?;

        let copied_id = db::query!(
            "INSERT INTO media_tracks (
                user_id, source_kind, copied_from_track_id, track_identity,
                title, artist, album, genre, duration_seconds, size_bytes, mime_type
             )
             VALUES (
                {actor}, 'copied', {track_id}, {identity_key},
                {title}, {artist}, {album}, {genre}, {duration}, {size}, {mime_type}
             )
             ON CONFLICT (user_id, track_identity) DO UPDATE
               SET title = EXCLUDED.title,
                   artist = EXCLUDED.artist,
                   album = EXCLUDED.album,
                   genre = EXCLUDED.genre,
                   updated_at = clock_timestamp()
             RETURNING id"
        )
        .insert_returning()
        .await?
        .ok_or_else(|| laravel::abort_with(500, "Track copy failed."))?
        .try_get::<i64>("id")?;

        library::load_track_for_owner(actor, copied_id).await
    })
    .await
}

pub async fn record_playlist_playback(
    user: Option<&User>,
    playlist_id: i64,
    track_id: i64,
    input: RecordPlaybackInput,
) -> laravel::Result<TrackSummary> {
    if playlist_id <= 0 || track_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid identifier."));
    }
    let meta = db::query!(
        "SELECT owner_id, kind, smart_rules::text AS smart_rules_text, visibility, allow_guest_playback, encrypted
         FROM media_playlists WHERE id = {playlist_id}"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort_with(404, "Playlist unavailable."))?;

    let playlist_owner: i64 = meta.try_get("owner_id")?;
    let kind: String = meta.try_get("kind")?;
    let rules_text: Option<String> = meta.try_get("smart_rules_text")?;
    let visibility: String = meta.try_get("visibility")?;
    let allow_guest: bool = meta.try_get("allow_guest_playback")?;
    let encrypted: bool = meta.try_get("encrypted")?;

    let listener_id = match user {
        Some(u) => Some(identity::owner(u)?),
        None => None,
    };
    let is_member = if let Some(lid) = listener_id {
        db::query!(
            "SELECT EXISTS(SELECT 1 FROM media_playlist_members WHERE playlist_id = {playlist_id} AND user_id = {lid})"
        )
        .scalar::<bool>()
        .await?
            == Some(true)
    } else {
        false
    };

    if !is_member {
        if encrypted || visibility != "public" {
            return Err(laravel::abort_with(404, "Playlist unavailable."));
        }
        if listener_id.is_none() && !allow_guest {
            return Err(laravel::abort_with(
                403,
                "Guest playback is disabled for this playlist.",
            ));
        }
    }

    let track_owner = if kind == "smart" {
        let rules_json = rules_text.ok_or_else(|| laravel::abort_with(500, "Corrupt smart playlist rules."))?;
        let rules: SmartPlaylistRules = serde_json::from_str(&rules_json)?;
        let evaluated = evaluate_smart_tracks(playlist_owner, &rules).await?;
        let id_str = track_id.to_string();
        if evaluated.iter().any(|t| t.id == id_str) {
            playlist_owner
        } else {
            return Err(laravel::abort_with(404, "Track unavailable in playlist."));
        }
    } else {
        db::query!(
            "SELECT t.user_id FROM media_playlist_tracks pt
             JOIN media_tracks t ON t.id = pt.track_id
             WHERE pt.playlist_id = {playlist_id} AND pt.track_id = {track_id}"
        )
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort_with(404, "Track unavailable in playlist."))?
    };

    db::transaction(async |_| {
        catalog::lock_owner(track_owner).await?;
        library::record_playback_for_owner_locked(track_owner, listener_id, track_id, Some(playlist_id), true, &input)
            .await
    })
    .await
}

pub async fn get_public_playlist_page(
    actor: Option<&User>,
    playlist_id: i64,
) -> laravel::Result<crate::domains::media::dto::playlists::PublicPlaylistPageData> {
    use crate::domains::media::dto::playlists::{PublicPlaylistPageData, PublicPlaylistTrackPreview};

    if playlist_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid playlist identifier."));
    }

    // Join users ONLY for public display name — never query or serialize email or Telegram IDs.
    let meta = db::query!(
        "SELECT p.id, p.owner_id, p.name, p.description, p.allow_guest_playback, p.subscriber_only,
            u.name AS curator_name, cp.handle AS curator_handle,
            (SELECT count(*)::bigint FROM media_playlist_follows f WHERE f.playlist_id = p.id) AS follower_count,
            (SELECT count(*)::bigint FROM media_playlist_likes l WHERE l.playlist_id = p.id) AS like_count,
            COALESCE((
                SELECT jsonb_agg(dt.name ORDER BY dt.name, dt.id)
                FROM discovery_tag_assignments dta
                JOIN discovery_tags dt ON dt.user_id = dta.user_id AND dt.id = dta.tag_id
                WHERE dta.user_id = p.owner_id AND dta.target_kind = 'playlist' AND dta.target_id = p.id
            ), '[]'::jsonb)::text AS tags_json
         FROM media_playlists p
         JOIN users u ON u.id = p.owner_id
         LEFT JOIN media_curator_profiles cp ON cp.user_id = p.owner_id AND cp.verification_status <> 'suspended'
         WHERE p.id = {playlist_id} AND p.visibility = 'public' AND p.encrypted = false"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort_with(404, "Playlist unavailable."))?;

    let owner_id: i64 = meta.try_get("owner_id")?;
    let subscriber_only: bool = meta.try_get("subscriber_only")?;
    let tags_json: String = meta.try_get("tags_json")?;
    let tags: Vec<String> = serde_json::from_str(&tags_json).unwrap_or_default();

    let actor_id = actor.map(identity::owner).transpose()?;
    let subscriber_locked = if subscriber_only {
        match actor_id {
            Some(aid) if aid == owner_id => false,
            Some(aid) => {
                let is_member = db::query!(
                    "SELECT EXISTS (SELECT 1 FROM media_playlist_members WHERE playlist_id = {playlist_id} AND user_id = {aid})"
                )
                .scalar::<bool>()
                .await?
                .unwrap_or(false);
                if is_member {
                    false
                } else {
                    !super::curators::has_active_curator_subscription(owner_id, aid).await?
                }
            }
            None => true,
        }
    } else {
        false
    };

    let (tracks, track_count, total_duration_seconds) = if subscriber_locked {
        let cnt = db::query!("SELECT count(*)::bigint FROM media_playlist_tracks WHERE playlist_id = {playlist_id}")
            .scalar::<i64>()
            .await?
            .unwrap_or(0);
        (Vec::new(), cnt, 0)
    } else {
        let rows = db::query!(
            "SELECT t.title, t.artist, t.album, t.duration_seconds, pt.copy_authorized
             FROM media_playlist_tracks pt
             JOIN media_tracks t ON t.id = pt.track_id
             LEFT JOIN files f ON f.id = t.file_id AND f.user_id = t.user_id
             LEFT JOIN storage_objects o ON o.id = f.object_id AND o.user_id = f.user_id
             LEFT JOIN upload_transfers u ON u.id = o.id AND u.user_id = o.user_id
             WHERE pt.playlist_id = {playlist_id}
               AND lower(COALESCE(t.mime_type, '')) <> 'application/x-roxifile-encrypted'
               AND lower(t.title) NOT LIKE '%.roxif'
               AND (f.id IS NULL OR (
                   u.protected_header IS NULL
                   AND u.protected_metadata IS NULL
                   AND lower(COALESCE(o.mime_type, '')) <> 'application/x-roxifile-encrypted'
                   AND lower(f.name) NOT LIKE '%.roxif'
               ))
             ORDER BY pt.position ASC, pt.track_id ASC
             LIMIT 50"
        )
        .select()
        .await?;

        let mut total_dur: i64 = 0;
        let mut items = Vec::with_capacity(rows.len());
        for row in rows {
            let duration_seconds: Option<i32> = row.try_get("duration_seconds")?;
            if let Some(secs) = duration_seconds {
                total_dur = total_dur.saturating_add(i64::from(secs.max(0)));
            }
            items.push(PublicPlaylistTrackPreview {
                title: row.try_get("title")?,
                artist: row.try_get("artist")?,
                album: row.try_get("album")?,
                duration_seconds,
                copy_authorized: row.try_get("copy_authorized")?,
            });
        }
        let cnt = i64::try_from(items.len()).unwrap_or(0);
        (items, cnt, total_dur)
    };

    let deep_link_uri = roxifile_core::music::build_playlist_deep_link(playlist_id)
        .ok_or_else(|| laravel::abort_with(422, "Invalid playlist identifier."))?;

    Ok(PublicPlaylistPageData {
        id: meta.try_get::<i64>("id")?.to_string(),
        name: meta.try_get("name")?,
        description: meta.try_get("description")?,
        curator_name: meta.try_get("curator_name")?,
        curator_handle: meta.try_get("curator_handle")?,
        tags,
        track_count,
        total_duration_seconds,
        follower_count: meta.try_get("follower_count")?,
        like_count: meta.try_get("like_count")?,
        allow_guest_playback: meta.try_get("allow_guest_playback")?,
        subscriber_only,
        subscriber_locked,
        deep_link_uri,
        tracks,
    })
}
