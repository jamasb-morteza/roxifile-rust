//! Media chats, Telegram music discovery sync, unified library, track tags, and listening statistics.
use crate::domains::media::actions::playlists;
use crate::domains::media::dto::library::{
    DiscoveredMessageTrack, ListeningEventSummary, ListeningStatsSummary, MediaChatSummary, RecordPlaybackInput,
    RegisterStorageTrackInput, SyncChatTracksInput, SyncChatTracksResult, SyncReporter, SyncStage, TrackListQuery,
    TrackListResponse, TrackSummary, UpdateTrackPreferenceInput, UpsertMediaChatInput, normalize_pagination,
    validate_fingerprint, validate_mime_type, validate_peer_kind, validate_rating, validate_sort, validate_tag_ids,
    validate_text_optional, validate_text_required,
};
use crate::domains::{
    catalog, identity,
    telegram::{
        discovery,
        discovery_service::{DiscoveryError, LiveDiscoveryBackend, ScannedMessagesPage, TelegramDiscoveryBackend},
    },
};
use crate::models::{DiscoveryTag, MediaChat, MediaTrack, MediaTrackPolicy, TelegramSession, User};
use crate::observability::cache::{
    get_or_load, invalidate_media_chats, invalidate_music_stats, invalidate_tags, media_chats_key, media_ttl,
    music_stats_key,
};
use laravel::auth::Authorizable;
use laravel::db;
use laravel::model::update;

fn map_chat(row: &laravel::db::Row) -> laravel::Result<MediaChatSummary> {
    Ok(MediaChatSummary {
        id: row.try_get::<i64>("id")?.to_string(),
        session_id: row.try_get::<Option<i64>>("session_id")?.map(|v| v.to_string()),
        peer_kind: row.try_get("peer_kind")?,
        external_chat_id: row.try_get("external_chat_id")?,
        title: row.try_get("title")?,
        username: row.try_get("username")?,
        last_synced_message_id: row.try_get("last_synced_message_id")?,
        history_complete: row.try_get::<Option<i32>>("history_through_id")?.is_some()
            && row.try_get::<Option<i32>>("history_before_id")?.is_none(),
        history_in_progress: row.try_get::<Option<i32>>("history_before_id")?.is_some(),
        synced_track_count: row.try_get("synced_track_count")?,
        last_synced_at_unix: row.try_get("last_synced_at_unix")?,
    })
}

pub(crate) fn map_track(row: &laravel::db::Row) -> laravel::Result<TrackSummary> {
    let tags_json: String = row.try_get("tags")?;
    let tags: Vec<String> = serde_json::from_str(&tags_json)?;
    Ok(TrackSummary {
        id: row.try_get::<i64>("id")?.to_string(),
        owner_user_id: row.try_get::<i64>("user_id")?.to_string(),
        source_kind: row.try_get("source_kind")?,
        file_id: row.try_get::<Option<i64>>("file_id")?.map(|v| v.to_string()),
        telegram_document_id: row
            .try_get::<Option<i64>>("telegram_document_id")?
            .map(|v| v.to_string()),
        media_chat_id: row.try_get::<Option<i64>>("media_chat_id")?.map(|v| v.to_string()),
        external_message_id: row.try_get("external_message_id")?,
        copied_from_track_id: row
            .try_get::<Option<i64>>("copied_from_track_id")?
            .map(|v| v.to_string()),
        track_identity: row.try_get("track_identity")?,
        title: row.try_get("title")?,
        artist: row.try_get("artist")?,
        album: row.try_get("album")?,
        genre: row.try_get("genre")?,
        duration_seconds: row.try_get("duration_seconds")?,
        size_bytes: row.try_get("size_bytes")?,
        mime_type: row.try_get("mime_type")?,
        cover_file_id: row.try_get::<Option<i64>>("cover_file_id")?.map(|v| v.to_string()),
        favorite: row.try_get("favorite")?,
        rating: row.try_get("rating")?,
        play_count: row.try_get("play_count")?,
        total_listened_seconds: row.try_get("total_listened_seconds")?,
        completed_count: row.try_get("completed_count")?,
        skip_count: row.try_get("skip_count")?,
        last_played_at_unix: row.try_get("last_played_at_unix")?,
        tags,
        has_lyrics: row.try_get::<Option<bool>>("has_lyrics")?.unwrap_or(false),
        has_dossier: row.try_get::<Option<bool>>("has_dossier")?.unwrap_or(false),
        is_public_showcase: row.try_get::<Option<bool>>("is_public_showcase")?.unwrap_or(false),
        comment_count: row.try_get::<Option<i64>>("comment_count")?.unwrap_or(0),
    })
}

pub(crate) async fn load_track_for_owner(owner: i64, track_id: i64) -> laravel::Result<TrackSummary> {
    let row = db::query!(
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
         WHERE t.user_id = {owner} AND t.id = {track_id}"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort_with(404, "Track unavailable."))?;

    map_track(&row)
}

pub async fn list_chats(user: &User) -> laravel::Result<Vec<MediaChatSummary>> {
    let owner = identity::owner(user)?;
    let user_id = user.id;
    get_or_load(&media_chats_key(owner), media_ttl(), || async move {
        let chats = MediaChat::query()
            .filter(MediaChat::user_id.eq(user_id))
            .order_by(MediaChat::id.desc())
            .get()
            .await?;

        Ok(chats
            .into_iter()
            .map(|c| MediaChatSummary {
                id: c.id.to_string(),
                session_id: c.session_id.map(|v| v.to_string()),
                peer_kind: c.peer_kind,
                external_chat_id: c.external_chat_id,
                title: c.title,
                username: c.username,
                last_synced_message_id: c.last_synced_message_id,
                history_complete: c.history_through_id.is_some() && c.history_before_id.is_none(),
                history_in_progress: c.history_before_id.is_some(),
                synced_track_count: c.synced_track_count,
                last_synced_at_unix: c.last_synced_at.map(|ts| ts.as_second().to_string()),
            })
            .collect())
    })
    .await
}

pub async fn upsert_chat(user: &User, input: UpsertMediaChatInput) -> laravel::Result<MediaChatSummary> {
    let owner = identity::owner(user)?;
    let peer_kind = validate_peer_kind(&input.peer_kind)?;
    let external_chat_id = validate_text_required(&input.external_chat_id, 128, "external chat identifier")?;
    let title = validate_text_required(&input.title, 255, "chat title")?;
    let username = match input.username.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        None => None,
        Some(raw) => Some(validate_text_required(raw, 128, "chat username")?),
    };
    let session_id = input.session_id;
    if let Some(sid) = session_id {
        if sid <= 0 {
            return Err(laravel::abort_with(422, "Invalid Telegram connection identifier."));
        }
        let owned = TelegramSession::query()
            .filter(TelegramSession::id.eq(sid) & TelegramSession::user_id.eq(user.id))
            .exists()
            .await?;
        if !owned {
            return Err(laravel::abort(404));
        }
    }

    let chat = db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        let row = db::query!(
            "INSERT INTO media_chats (user_id, session_id, peer_kind, external_chat_id, title, username)
             VALUES ({owner}, {session_id}, {peer_kind}, {external_chat_id}, {title}, {username})
             ON CONFLICT (user_id, peer_kind, external_chat_id) DO UPDATE
               SET title = EXCLUDED.title,
                   history_before_id = CASE WHEN EXCLUDED.session_id IS NOT NULL AND EXCLUDED.session_id IS DISTINCT FROM media_chats.session_id THEN NULL ELSE media_chats.history_before_id END,
                   history_peak_id = CASE WHEN EXCLUDED.session_id IS NOT NULL AND EXCLUDED.session_id IS DISTINCT FROM media_chats.session_id THEN NULL ELSE media_chats.history_peak_id END,
                   history_through_id = CASE WHEN EXCLUDED.session_id IS NOT NULL AND EXCLUDED.session_id IS DISTINCT FROM media_chats.session_id THEN NULL ELSE media_chats.history_through_id END,
                   session_id = COALESCE(EXCLUDED.session_id, media_chats.session_id),
                   username = COALESCE(EXCLUDED.username, media_chats.username),
                   updated_at = clock_timestamp()
             RETURNING id, session_id, peer_kind, external_chat_id, title, username, last_synced_message_id, synced_track_count, history_through_id, history_before_id,
                 extract(epoch from last_synced_at)::bigint::text AS last_synced_at_unix"
        )
        .insert_returning()
        .await?
        .ok_or_else(|| laravel::abort_with(500, "Media chat upsert failed."))?;

        map_chat(&row)
    })
    .await?;
    invalidate_media_chats(owner).await;
    Ok(chat)
}

pub async fn sync_chat_tracks(
    user: &User,
    chat_id: i64,
    input: SyncChatTracksInput,
) -> laravel::Result<SyncChatTracksResult> {
    persist_chat_tracks(user, chat_id, input, None, &[], false).await
}

async fn persist_chat_tracks(
    user: &User,
    chat_id: i64,
    input: SyncChatTracksInput,
    checkpoint: Option<HistoryCheckpoint>,
    skipped_message_ids: &[i64],
    attach_all_chat_tracks: bool,
) -> laravel::Result<SyncChatTracksResult> {
    let owner = identity::owner(user)?;
    if chat_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid media chat identifier."));
    }
    if input.tracks.len() > 500 {
        return Err(laravel::abort_with(422, "Sync batch exceeds 500 messages."));
    }
    if let Some(pid) = input.playlist_id {
        playlists::ensure_can_add_tracks(owner, pid).await?;
    }

    for item in &input.tracks {
        if item.external_message_id <= 0 {
            return Err(laravel::abort_with(422, "External message ID must be positive."));
        }
        if item.duration_seconds < 0 || item.size_bytes < 0 {
            return Err(laravel::abort_with(422, "Invalid track dimensions."));
        }
        validate_text_required(&item.title, 255, "track title")?;
        validate_text_optional(item.artist.as_deref(), 255, "artist")?;
        validate_text_optional(item.album.as_deref(), 255, "album")?;
        validate_text_optional(item.genre.as_deref(), 128, "genre")?;
        validate_fingerprint(item.fingerprint.as_deref())?;
        validate_mime_type(item.mime_type.as_deref())?;
    }

    let result = db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        let chat_row = db::query!(
            "SELECT id, session_id, peer_kind, external_chat_id, last_synced_message_id, history_through_id, history_before_id, history_peak_id
             FROM media_chats
             WHERE id = {chat_id} AND user_id = {owner}
             FOR UPDATE"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort_with(404, "Media chat unavailable."))?;

        let external_chat_id: String = chat_row.try_get("external_chat_id")?;
        let stored_session: Option<i64> = chat_row.try_get("session_id")?;
        let current = History::from_row(&chat_row)?;
        let (next_session_id, next) = if let Some(checkpoint) = checkpoint {
            if stored_session != checkpoint.expected_session || current != checkpoint.expected {
                return Err(laravel::abort_with(
                    409,
                    "Telegram sync progress changed. Refresh the source and try again.",
                ));
            }
            (Some(checkpoint.session_id), checkpoint.next)
        } else {
            (stored_session, current)
        };
        let History { through, before, peak } = next;
        let current_cursor: i64 = chat_row.try_get("last_synced_message_id")?;

        let mut next_cursor = current_cursor;
        let mut inserted = 0_i64;
        let mut relinked = 0_i64;
        let mut duplicates_skipped = 0_i64;
        let mut skipped_before_cursor = 0_i64;
        let mut page_identities: Vec<String> = Vec::new();
        let mut skipped_msg_ids: Vec<i64> = Vec::new();

        for item in &input.tracks {
            if !input.full_resync && item.external_message_id <= current_cursor {
                skipped_before_cursor += 1;
                if input.playlist_id.is_some() {
                    skipped_msg_ids.push(item.external_message_id);
                }
                continue;
            }
            if item.external_message_id > next_cursor {
                next_cursor = item.external_message_id;
            }

            let title = validate_text_required(&item.title, 255, "track title")?;
            let artist = validate_text_optional(item.artist.as_deref(), 255, "artist")?;
            let album = validate_text_optional(item.album.as_deref(), 255, "album")?;
            let genre = validate_text_optional(item.genre.as_deref(), 128, "genre")?;
            let mime_type = validate_mime_type(item.mime_type.as_deref())?;
            let fp = validate_fingerprint(item.fingerprint.as_deref())?;
            let track_identity = match fp {
                Some(hex) => format!("fingerprint:{hex}"),
                None => format!("chat:{external_chat_id}:{}", item.external_message_id),
            };
            if input.playlist_id.is_some() {
                page_identities.push(track_identity.clone());
            }
            let msg_id = item.external_message_id;
            let tg_doc_id = item.telegram_document_id;
            let duration = item.duration_seconds;
            let size = item.size_bytes;

            let outcome = db::query!(
                "WITH existing AS (
                    SELECT id FROM media_tracks WHERE user_id = {owner} AND track_identity = {track_identity}
                 ),
                 upserted AS (
                    INSERT INTO media_tracks (
                        user_id, source_kind, media_chat_id, external_message_id, telegram_document_id, track_identity,
                        title, artist, album, genre, duration_seconds, size_bytes, mime_type
                    )
                    VALUES (
                        {owner}, 'chat', {chat_id}, {msg_id}, {tg_doc_id}, {track_identity},
                        {title}, {artist}, {album}, {genre}, {duration}, {size}, {mime_type}
                    )
                    ON CONFLICT (user_id, track_identity) DO UPDATE
                      SET telegram_document_id = EXCLUDED.telegram_document_id,
                          updated_at = clock_timestamp()
                    WHERE EXCLUDED.telegram_document_id IS NOT NULL
                      AND media_tracks.source_kind = 'chat'
                      AND media_tracks.media_chat_id = EXCLUDED.media_chat_id
                      AND media_tracks.telegram_document_id IS DISTINCT FROM EXCLUDED.telegram_document_id
                    RETURNING id
                 )
                 SELECT EXISTS(SELECT 1 FROM upserted) AS changed, EXISTS(SELECT 1 FROM existing) AS existed"
            )
            .select_one()
            .await?;
            let (changed, existed) = match outcome {
                Some(row) => (row.try_get::<bool>("changed")?, row.try_get::<bool>("existed")?),
                None => (false, false),
            };
            match (changed, existed) {
                (true, false) => inserted += 1,
                (true, true) => relinked += 1,
                (false, _) => duplicates_skipped += 1,
            }
        }

        let updated_chat = db::query!(
            "UPDATE media_chats
             SET session_id = {next_session_id},
                 last_synced_message_id = GREATEST(last_synced_message_id, {next_cursor}),
                 history_through_id = {through}, history_before_id = {before}, history_peak_id = {peak},
                 synced_track_count = (SELECT count(*)::bigint FROM media_tracks WHERE user_id = {owner} AND media_chat_id = {chat_id}),
                 last_synced_at = clock_timestamp(),
                 updated_at = clock_timestamp()
             WHERE id = {chat_id} AND user_id = {owner}
             RETURNING id, session_id, peer_kind, external_chat_id, title, username, last_synced_message_id, synced_track_count, history_through_id, history_before_id,
                 extract(epoch from last_synced_at)::bigint::text AS last_synced_at_unix"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort_with(404, "Media chat unavailable."))?;

        let playlist_added = if let Some(pid) = input.playlist_id {
            if attach_all_chat_tracks {
                playlists::append_chat_tracks_locked(owner, pid, chat_id).await?
            } else {
                let mut all_skipped = skipped_message_ids.to_vec();
                all_skipped.extend(skipped_msg_ids);
                let identities_json = serde_json::to_string(&page_identities)?;
                let skipped_json = serde_json::to_string(&all_skipped)?;
                let id_rows = db::query!(
                    "SELECT id FROM media_tracks
                     WHERE user_id = {owner}
                       AND (
                           track_identity IN (SELECT value FROM jsonb_array_elements_text(CAST({identities_json} AS jsonb)))
                           OR (
                               media_chat_id = {chat_id}
                               AND external_message_id IN (SELECT value::bigint FROM jsonb_array_elements_text(CAST({skipped_json} AS jsonb)))
                           )
                       )
                     ORDER BY external_message_id DESC NULLS LAST, id DESC"
                )
                .select()
                .await?;
                let resolved_ids: Vec<i64> = id_rows
                    .iter()
                    .map(|r| r.try_get::<i64>("id"))
                    .collect::<laravel::Result<_>>()?;
                playlists::append_tracks_locked(owner, pid, &resolved_ids).await?
            }
        } else {
            0
        };

        Ok(SyncChatTracksResult {
            chat: map_chat(&updated_chat)?,
            inserted,
            relinked,
            duplicates_skipped,
            skipped_before_cursor,
            playlist_added,
        })
    })
    .await?;
    invalidate_media_chats(owner).await;
    Ok(result)
}

pub async fn sync_chat_live(
    user: &User,
    chat_id: i64,
    session_id_override: Option<i64>,
    full_resync: bool,
    limit: Option<usize>,
    playlist_id: Option<i64>,
) -> laravel::Result<SyncChatTracksResult> {
    sync_chat_live_reporting(
        user,
        chat_id,
        session_id_override,
        full_resync,
        limit,
        playlist_id,
        None,
    )
    .await
}

fn report(progress: Option<&SyncReporter>, stage: SyncStage) {
    if let Some(sender) = progress {
        let _ = sender.try_send(stage);
    }
}

pub(crate) async fn sync_chat_live_reporting(
    user: &User,
    chat_id: i64,
    session_id_override: Option<i64>,
    full_resync: bool,
    limit: Option<usize>,
    playlist_id: Option<i64>,
    progress: Option<&SyncReporter>,
) -> laravel::Result<SyncChatTracksResult> {
    let owner = identity::owner(user)?;
    if let Some(pid) = playlist_id {
        playlists::ensure_can_add_tracks(owner, pid).await?;
    }
    #[cfg(feature = "grammers-client")]
    {
        use crate::domains::telegram::services::session_broker::{self, Command};
        if let Some(result) = session_broker::request_reporting(
            owner,
            Command::Sync {
                chat: chat_id,
                session: session_id_override,
                full: full_resync,
                limit,
                playlist_id,
            },
            progress,
        )
        .await?
        {
            return Ok(result);
        }
    }
    let source = load_sync_source(user, chat_id, session_id_override, playlist_id).await?;
    report(progress, SyncStage::Connecting);
    #[cfg(feature = "grammers-client")]
    let backend = LiveDiscoveryBackend::connect_for(
        source.owner,
        source.session_id,
        crate::domains::telegram::services::session_manager::Work::Sync,
    )
    .await?;
    #[cfg(not(feature = "grammers-client"))]
    let backend = LiveDiscoveryBackend::connect(source.owner, source.session_id).await?;
    let result = source
        .sync_history(user, full_resync, limit, playlist_id, &backend, progress)
        .await;
    backend.shutdown().await?;
    result
}

pub async fn sync_chat_live_with_backend<B: TelegramDiscoveryBackend>(
    user: &User,
    chat_id: i64,
    session_id_override: Option<i64>,
    full_resync: bool,
    limit: Option<usize>,
    playlist_id: Option<i64>,
    backend: &B,
) -> laravel::Result<SyncChatTracksResult> {
    let source = load_sync_source(user, chat_id, session_id_override, playlist_id).await?;
    source
        .sync_history(user, full_resync, limit, playlist_id, backend, None)
        .await
}

struct SyncSource {
    owner: i64,
    chat_id: i64,
    expected_session: Option<i64>,
    session_id: i64,
    peer_kind: String,
    external_chat_id: String,
    username: Option<String>,
    expected_history: History,
    history: History,
}

async fn load_sync_source(
    user: &User,
    chat_id: i64,
    session_id_override: Option<i64>,
    playlist_id: Option<i64>,
) -> laravel::Result<SyncSource> {
    let owner = identity::owner(user)?;
    if chat_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid media chat identifier."));
    }
    if let Some(pid) = playlist_id {
        playlists::ensure_can_add_tracks(owner, pid).await?;
    }
    let row = db::query!(
        "SELECT session_id, peer_kind, external_chat_id, username, history_through_id, history_before_id, history_peak_id
         FROM media_chats
         WHERE id = {chat_id} AND user_id = {owner}"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort_with(404, "Media chat unavailable."))?;

    let stored_session: Option<i64> = row.try_get("session_id")?;
    let session_id = session_id_override
        .or(stored_session)
        .ok_or_else(|| laravel::abort_with(422, "Select an authorized Telegram connection to sync this chat."))?;
    discovery::ensure_authorized_session(owner, session_id).await?;
    let row_history = History::from_row(&row)?;
    Ok(SyncSource {
        owner,
        chat_id,
        expected_session: stored_session,
        session_id,
        peer_kind: row.try_get("peer_kind")?,
        external_chat_id: row.try_get("external_chat_id")?,
        username: row.try_get("username")?,
        expected_history: row_history,
        history: if stored_session == Some(session_id) {
            row_history
        } else {
            History::default()
        },
    })
}

// `through` covers a finished scan. While paging backwards, keep its old value
// until the saved window reaches it. Incoming posts cannot hide older pages.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct History {
    through: Option<i32>,
    before: Option<i32>,
    peak: Option<i32>,
}

struct HistoryCheckpoint {
    expected_session: Option<i64>,
    session_id: i64,
    expected: History,
    next: History,
}

impl History {
    fn from_row(row: &laravel::db::Row) -> laravel::Result<Self> {
        Ok(Self {
            through: row.try_get("history_through_id")?,
            before: row.try_get("history_before_id")?,
            peak: row.try_get("history_peak_id")?,
        })
    }

    fn advance(self, page: &ScannedMessagesPage) -> laravel::Result<Self> {
        let invalid = || laravel::abort_with(503, "Telegram history did not advance. Retry sync.");
        let boundary = self.through.unwrap_or(0);
        let mut peak = self.peak.unwrap_or(boundary);
        let mut oldest = i32::MAX;
        for message in &page.messages {
            if message.message_id <= 0 || self.before.is_some_and(|id| message.message_id >= id) {
                return Err(invalid());
            }
            peak = peak.max(message.message_id);
            oldest = oldest.min(message.message_id);
        }
        if !page.has_more || oldest <= boundary {
            return Ok(Self {
                through: Some(peak),
                ..Self::default()
            });
        }
        if page.messages.is_empty() || page.next_offset_id != Some(oldest) {
            return Err(invalid());
        }
        Ok(Self {
            through: self.through,
            before: Some(oldest),
            peak: Some(peak),
        })
    }
}

fn track_metadata(raw: &str) -> Option<String> {
    let clean: String = raw.trim().chars().filter(|c| !c.is_control()).take(255).collect();
    (!clean.is_empty()).then_some(clean)
}

impl SyncSource {
    async fn sync_history<B: TelegramDiscoveryBackend>(
        mut self,
        user: &User,
        full_resync: bool,
        limit: Option<usize>,
        playlist_id: Option<i64>,
        backend: &B,
        progress: Option<&SyncReporter>,
    ) -> laravel::Result<SyncChatTracksResult> {
        if limit.is_some_and(|count| count == 0 || count > i32::MAX as usize) {
            return Err(laravel::abort_with(422, "Invalid sync limit."));
        }
        let mut window = if full_resync {
            History::default()
        } else if limit.is_some() {
            // A bounded request always counts from the newest song, even mid-backfill.
            History {
                through: self.history.through,
                ..History::default()
            }
        } else {
            self.history
        };
        // Grammers fetches at most 100 results per RPC. Reserve one for has_more.
        const PAGE_SIZE: usize = 99;
        let mut catch_up = window.before.is_some();
        let (mut pages, mut scanned, mut inserted, mut relinked, mut duplicates, mut skipped, mut playlist_added) =
            (0, 0, 0, 0, 0, 0, 0);
        loop {
            if progress.is_some_and(SyncReporter::is_closed) {
                return Err(laravel::abort(499));
            }
            discovery::ensure_authorized_session(self.owner, self.session_id).await?;
            report(progress, SyncStage::Fetching);
            let page_size = limit.map_or(PAGE_SIZE, |n| (n - scanned).min(PAGE_SIZE));
            let page = self.fetch_audio(page_size, window.before, backend).await?;
            if page.messages.len() > page_size {
                return Err(laravel::abort_with(
                    503,
                    "Telegram history did not advance. Retry sync.",
                ));
            }
            let next = window.advance(&page)?;
            scanned += page.messages.len();
            // A partial latest-N slice proves nothing about the older gap.
            let saved = if limit.is_some() && next.before.is_some() {
                self.history
            } else {
                next
            };
            let final_all_history_page = limit.is_none() && next.before.is_none() && !catch_up;
            let mut result = self
                .store_audio(
                    user,
                    window.through.unwrap_or(0),
                    saved,
                    page,
                    playlist_id,
                    final_all_history_page,
                    progress,
                )
                .await?;
            self.expected_session = Some(self.session_id);
            self.expected_history = saved;
            self.history = saved;
            window = next;
            pages += 1;
            inserted += result.inserted;
            relinked += result.relinked;
            duplicates += result.duplicates_skipped;
            skipped += result.skipped_before_cursor;
            playlist_added += result.playlist_added;
            report(
                progress,
                SyncStage::PageSaved {
                    pages,
                    scanned,
                    inserted,
                    total_tracks: result.chat.synced_track_count,
                },
            );
            if window.before.is_none() || limit == Some(scanned) {
                if catch_up {
                    // A resumed scan may have been paused for days. Recheck the head once.
                    catch_up = false;
                    continue;
                }
                result.inserted = inserted;
                result.relinked = relinked;
                result.duplicates_skipped = duplicates;
                result.skipped_before_cursor = skipped;
                result.playlist_added = playlist_added;
                return Ok(result);
            }
        }
    }

    async fn fetch_audio<B: TelegramDiscoveryBackend>(
        &self,
        limit: usize,
        before: Option<i32>,
        backend: &B,
    ) -> laravel::Result<ScannedMessagesPage> {
        let result = backend
            .list_messages(&self.peer_kind, &self.external_chat_id, limit, before, Some("audio"))
            .await;
        if matches!(result, Err(DiscoveryError::NotFound))
            && !self.external_chat_id.starts_with('@')
            && let Some(name) = self
                .username
                .as_deref()
                .map(|s| s.trim().trim_start_matches('@'))
                .filter(|s| !s.is_empty())
        {
            return backend
                .list_messages(&self.peer_kind, &format!("@{name}"), limit, before, Some("audio"))
                .await
                .map_err(DiscoveryError::into_laravel_error);
        }
        result.map_err(DiscoveryError::into_laravel_error)
    }

    #[allow(clippy::too_many_arguments)]
    async fn store_audio(
        &self,
        user: &User,
        through: i32,
        next: History,
        mut scanned: ScannedMessagesPage,
        playlist_id: Option<i64>,
        attach_all_chat_tracks: bool,
        progress: Option<&SyncReporter>,
    ) -> laravel::Result<SyncChatTracksResult> {
        discovery::ensure_authorized_session(self.owner, self.session_id).await?;
        report(
            progress,
            SyncStage::Indexing {
                scanned: scanned.messages.len(),
            },
        );
        let mut skipped = 0;
        let mut skipped_message_ids = Vec::new();
        if through > 0 {
            scanned.messages.retain(|msg| {
                let past = msg.message_id <= through;
                if past && msg.document.is_some() {
                    skipped += 1;
                    if playlist_id.is_some() {
                        skipped_message_ids.push(i64::from(msg.message_id));
                    }
                }
                !past
            });
        }
        let page = discovery::index_message_page(
            self.owner,
            self.session_id,
            self.peer_kind.clone(),
            self.external_chat_id.clone(),
            scanned,
        )
        .await?;
        let tracks: Vec<_> = page
            .data
            .into_iter()
            .filter_map(|msg| {
                Some((
                    msg.message_id,
                    msg.indexed_document_id.and_then(|id| id.parse().ok()),
                    msg.document?,
                ))
            })
            .map(|(msg_id, doc_row_id, doc)| DiscoveredMessageTrack {
                external_message_id: i64::from(msg_id),
                telegram_document_id: doc_row_id,
                fingerprint: None,
                title: track_metadata(&doc.title)
                    .or_else(|| track_metadata(&doc.filename))
                    .unwrap_or_else(|| format!("Telegram {msg_id}")),
                artist: track_metadata(&doc.artist),
                album: track_metadata(&doc.album),
                genre: None,
                duration_seconds: doc.duration_seconds,
                size_bytes: doc.size_bytes,
                mime_type: validate_mime_type(Some(&doc.mime_type)).ok(),
            })
            .collect();

        report(progress, SyncStage::Saving { tracks: tracks.len() });
        let mut result = persist_chat_tracks(
            user,
            self.chat_id,
            SyncChatTracksInput {
                full_resync: true,
                playlist_id,
                tracks,
            },
            Some(HistoryCheckpoint {
                expected_session: self.expected_session,
                session_id: self.session_id,
                expected: self.expected_history,
                next,
            }),
            &skipped_message_ids,
            attach_all_chat_tracks,
        )
        .await?;
        result.skipped_before_cursor += skipped;
        Ok(result)
    }
}

pub async fn register_storage_track(user: &User, input: RegisterStorageTrackInput) -> laravel::Result<TrackSummary> {
    let owner = identity::owner(user)?;
    if input.file_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid file identifier."));
    }
    if input.duration_seconds < 0 {
        return Err(laravel::abort_with(422, "Invalid track duration."));
    }
    let title = validate_text_required(&input.title, 255, "track title")?;
    let artist = validate_text_optional(input.artist.as_deref(), 255, "artist")?;
    let album = validate_text_optional(input.album.as_deref(), 255, "album")?;
    let genre = validate_text_optional(input.genre.as_deref(), 128, "genre")?;
    let fp = validate_fingerprint(input.fingerprint.as_deref())?;

    let track = db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        let file_id = input.file_id;
        let row = db::query!(
            "SELECT f.id, f.directory_id, so.size_bytes, COALESCE(so.mime_type, 'audio/mpeg') AS mime_type,
                COALESCE(ut.protected_header IS NOT NULL OR ut.protected_metadata IS NOT NULL, false) AS is_protected
             FROM files f
             JOIN storage_objects so ON so.id = f.object_id AND so.user_id = f.user_id
             LEFT JOIN upload_transfers ut ON ut.id = so.id AND ut.user_id = so.user_id
             WHERE f.id = {file_id} AND f.user_id = {owner} AND f.deleted_at IS NULL"
        )
        .select_one()
        .await?;

        let Some(row) = row else {
            let protected_transfer = db::query!(
                "SELECT EXISTS(
                    SELECT 1 FROM upload_transfers
                    WHERE id = {file_id} AND user_id = {owner}
                      AND (protected_header IS NOT NULL OR protected_metadata IS NOT NULL)
                )"
            )
            .scalar::<bool>()
            .await?;
            if protected_transfer == Some(true) {
                return Err(laravel::abort_with(
                    422,
                    "Encrypted media cannot be indexed into the server music library.",
                ));
            }
            return Err(laravel::abort_with(404, "File unavailable."));
        };

        let dir_id: Option<i64> = row.try_get("directory_id")?;
        catalog::require_visible(owner, dir_id).await?;
        if row.try_get::<bool>("is_protected")? {
            return Err(laravel::abort_with(
                422,
                "Encrypted media cannot be indexed into the server music library.",
            ));
        }
        if let Some(cover_id) = input.cover_file_id {
            if cover_id <= 0 {
                return Err(laravel::abort_with(422, "Invalid cover file identifier."));
            }
            let cover_ok = db::query!(
                "SELECT EXISTS(SELECT 1 FROM files WHERE id = {cover_id} AND user_id = {owner} AND deleted_at IS NULL)"
            )
            .scalar::<bool>()
            .await?;
            if cover_ok != Some(true) {
                return Err(laravel::abort_with(404, "Cover file unavailable."));
            }
        }

        let size_bytes: i64 = row.try_get("size_bytes")?;
        let mime_type: String = row.try_get("mime_type")?;
        let track_identity = match fp {
            Some(hex) => format!("fingerprint:{hex}"),
            None => format!("storage:{file_id}"),
        };
        let duration = input.duration_seconds;
        let cover_id = input.cover_file_id;

        let id_row = db::query!(
            "INSERT INTO media_tracks (
                user_id, source_kind, file_id, track_identity,
                title, artist, album, genre, duration_seconds, size_bytes, mime_type, cover_file_id
             )
             VALUES (
                {owner}, 'storage', {file_id}, {track_identity},
                {title}, {artist}, {album}, {genre}, {duration}, {size_bytes}, {mime_type}, {cover_id}
             )
             ON CONFLICT (user_id, track_identity) DO UPDATE
               SET title = EXCLUDED.title,
                   artist = EXCLUDED.artist,
                   album = EXCLUDED.album,
                   genre = EXCLUDED.genre,
                   duration_seconds = EXCLUDED.duration_seconds,
                   cover_file_id = COALESCE(EXCLUDED.cover_file_id, media_tracks.cover_file_id),
                   updated_at = clock_timestamp()
             RETURNING id"
        )
        .insert_returning()
        .await?
        .ok_or_else(|| laravel::abort_with(500, "Track registration failed."))?;

        let track_id: i64 = id_row.try_get("id")?;
        load_track_for_owner(owner, track_id).await
    })
    .await?;
    invalidate_music_stats(owner).await;
    Ok(track)
}

pub async fn list_tracks(user: &User, query: TrackListQuery) -> laravel::Result<TrackListResponse> {
    let owner = identity::owner(user)?;
    let (page, per_page, offset) = normalize_pagination(query.page, query.per_page)?;
    let sort = validate_sort(query.sort.as_deref())?;
    let source_kind = match query.source_kind.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        None => None,
        Some(sk) => {
            if !matches!(sk, "storage" | "chat" | "copied") {
                return Err(laravel::abort_with(422, "Invalid track source kind."));
            }
            Some(sk.to_owned())
        }
    };
    let min_rating = query
        .min_rating
        .map(|r| validate_rating(Some(r)))
        .transpose()?
        .flatten();
    let q = query
        .q
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let artist = query
        .artist
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let album = query
        .album
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let genre = query
        .genre
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let tag = query
        .tag
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let favorite = query.favorite;

    let total = db::query!(
        "SELECT count(*)::bigint FROM media_tracks t
         WHERE t.user_id = {owner}
           AND ({source_kind}::text IS NULL OR t.source_kind = {source_kind}::text)
           AND ({favorite}::boolean IS NULL OR t.favorite = {favorite}::boolean)
           AND ({min_rating}::smallint IS NULL OR COALESCE(t.rating, 0) >= {min_rating}::smallint)
           AND ({artist}::text IS NULL OR roxi_search_normalize(t.artist) = roxi_search_normalize({artist}::text))
           AND ({album}::text IS NULL OR roxi_search_normalize(t.album) = roxi_search_normalize({album}::text))
           AND ({genre}::text IS NULL OR roxi_search_normalize(t.genre) = roxi_search_normalize({genre}::text))
           AND ({q}::text IS NULL OR strpos(roxi_search_normalize(t.title || ' ' || t.artist || ' ' || t.album || ' ' || t.genre), roxi_search_normalize({q}::text)) > 0)
           AND ({tag}::text IS NULL OR EXISTS (
               SELECT 1
               FROM discovery_tag_assignments dta
               JOIN discovery_tags dt ON dt.user_id = dta.user_id AND dt.id = dta.tag_id
               LEFT JOIN discovery_tag_aliases dta_alias ON dta_alias.user_id = dt.user_id AND dta_alias.tag_id = dt.id
               WHERE dta.user_id = t.user_id AND dta.target_kind = 'track' AND dta.target_id = t.id
                 AND (dt.normalized_name = roxi_search_normalize({tag}::text)
                      OR dta_alias.normalized_alias = roxi_search_normalize({tag}::text))
           ))"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0);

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
         WHERE t.user_id = {owner}
           AND ({source_kind}::text IS NULL OR t.source_kind = {source_kind}::text)
           AND ({favorite}::boolean IS NULL OR t.favorite = {favorite}::boolean)
           AND ({min_rating}::smallint IS NULL OR COALESCE(t.rating, 0) >= {min_rating}::smallint)
           AND ({artist}::text IS NULL OR roxi_search_normalize(t.artist) = roxi_search_normalize({artist}::text))
           AND ({album}::text IS NULL OR roxi_search_normalize(t.album) = roxi_search_normalize({album}::text))
           AND ({genre}::text IS NULL OR roxi_search_normalize(t.genre) = roxi_search_normalize({genre}::text))
           AND ({q}::text IS NULL OR strpos(roxi_search_normalize(t.title || ' ' || t.artist || ' ' || t.album || ' ' || t.genre), roxi_search_normalize({q}::text)) > 0)
           AND ({tag}::text IS NULL OR EXISTS (
               SELECT 1
               FROM discovery_tag_assignments dta
               JOIN discovery_tags dt ON dt.user_id = dta.user_id AND dt.id = dta.tag_id
               LEFT JOIN discovery_tag_aliases dta_alias ON dta_alias.user_id = dt.user_id AND dta_alias.tag_id = dt.id
               WHERE dta.user_id = t.user_id AND dta.target_kind = 'track' AND dta.target_id = t.id
                 AND (dt.normalized_name = roxi_search_normalize({tag}::text)
                      OR dta_alias.normalized_alias = roxi_search_normalize({tag}::text))
           ))
         ORDER BY
            CASE WHEN {sort} = 'title' THEN lower(t.title) END ASC,
            CASE WHEN {sort} = 'artist' THEN lower(t.artist) END ASC,
            CASE WHEN {sort} = 'plays' THEN t.play_count END DESC,
            CASE WHEN {sort} = 'rating' THEN COALESCE(t.rating, 0) END DESC,
            t.id DESC
         LIMIT {per_page} OFFSET {offset}"
    )
    .select()
    .await?;

    let data: Vec<TrackSummary> = rows.iter().map(map_track).collect::<laravel::Result<_>>()?;
    let has_more = offset.saturating_add(i64::try_from(data.len()).unwrap_or(0)) < total;
    Ok(TrackListResponse {
        data,
        total,
        page,
        per_page,
        has_more,
    })
}

pub async fn update_track_preferences(
    user: &User,
    track_id: i64,
    input: UpdateTrackPreferenceInput,
) -> laravel::Result<TrackSummary> {
    let owner = identity::owner(user)?;
    if track_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid track identifier."));
    }
    if input.favorite.is_none() && input.rating.is_none() {
        return Err(laravel::abort_with(422, "Provide favorite or rating."));
    }
    let set_rating = input.rating.is_some();
    let rating_val = match input.rating {
        None => None,
        Some(inner) => validate_rating(inner)?,
    };
    let fav_val = input.favorite;

    let track = db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        let Some(mut target) = MediaTrack::find(track_id).await? else {
            return Err(laravel::abort_with(404, "Track unavailable."));
        };
        if !user.can(MediaTrackPolicy::update, &target).await? {
            return Err(laravel::abort_with(404, "Track unavailable."));
        }
        let next_favorite = fav_val.unwrap_or(target.favorite);
        let next_rating = if set_rating { rating_val } else { target.rating };
        update!(target {
            favorite: next_favorite,
            rating: next_rating,
            updated_at: laravel::now(),
        })
        .await?;
        db::query!(
            "INSERT INTO media_track_showcase_reactions (track_id, user_id, liked, rating, updated_at)
             VALUES ({track_id}, {owner}, {next_favorite}, {next_rating}, clock_timestamp())
             ON CONFLICT (track_id, user_id) DO UPDATE SET
                liked = EXCLUDED.liked,
                rating = EXCLUDED.rating,
                updated_at = clock_timestamp()"
        )
        .insert()
        .await?;
        load_track_for_owner(owner, track_id).await
    })
    .await?;
    invalidate_music_stats(owner).await;
    Ok(track)
}

pub async fn assign_track_tags(user: &User, track_id: i64, tag_ids: Vec<i64>) -> laravel::Result<TrackSummary> {
    let owner = identity::owner(user)?;
    if track_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid track identifier."));
    }
    let unique_tags = validate_tag_ids(&tag_ids)?;

    let track = db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        let track_ok = MediaTrack::query()
            .filter(MediaTrack::user_id.eq(user.id) & MediaTrack::id.eq(track_id))
            .exists()
            .await?;
        if !track_ok {
            return Err(laravel::abort_with(404, "Track unavailable."));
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
                 VALUES ({owner}, {tag_id}, 'track', {track_id})
                 ON CONFLICT DO NOTHING"
            )
            .insert()
            .await?;
        }
        load_track_for_owner(owner, track_id).await
    })
    .await?;
    invalidate_tags(owner).await;
    invalidate_music_stats(owner).await;
    Ok(track)
}

pub async fn unassign_track_tags(user: &User, track_id: i64, tag_ids: Vec<i64>) -> laravel::Result<TrackSummary> {
    let owner = identity::owner(user)?;
    if track_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid track identifier."));
    }
    let unique_tags = validate_tag_ids(&tag_ids)?;

    let track = db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        let track_ok = MediaTrack::query()
            .filter(MediaTrack::user_id.eq(user.id) & MediaTrack::id.eq(track_id))
            .exists()
            .await?;
        if !track_ok {
            return Err(laravel::abort_with(404, "Track unavailable."));
        }

        let tags_json = serde_json::to_string(&unique_tags)?;
        db::query!(
            "DELETE FROM discovery_tag_assignments
             WHERE user_id = {owner} AND target_kind = 'track' AND target_id = {track_id}
               AND tag_id IN (SELECT value::bigint FROM jsonb_array_elements_text(CAST({tags_json} AS jsonb)))"
        )
        .delete()
        .await?;
        load_track_for_owner(owner, track_id).await
    })
    .await?;
    invalidate_tags(owner).await;
    invalidate_music_stats(owner).await;
    Ok(track)
}

pub(crate) async fn record_playback_for_owner_locked(
    owner_id: i64,
    listener_user_id: Option<i64>,
    track_id: i64,
    playlist_id: Option<i64>,
    shared_playback: bool,
    input: &RecordPlaybackInput,
) -> laravel::Result<TrackSummary> {
    if input.listened_seconds < 0 {
        return Err(laravel::abort_with(422, "Invalid listened duration."));
    }
    if input.completed && input.skipped {
        return Err(laravel::abort_with(
            422,
            "Playback cannot be both completed and skipped.",
        ));
    }

    let listened = i64::from(input.listened_seconds);
    let completed_inc = i64::from(input.completed);
    let skipped_inc = i64::from(input.skipped);

    let affected = db::query!(
        "UPDATE media_tracks
         SET play_count = play_count + 1,
             total_listened_seconds = total_listened_seconds + {listened},
             completed_count = completed_count + {completed_inc},
             skip_count = skip_count + {skipped_inc},
             last_played_at = clock_timestamp(),
             updated_at = clock_timestamp()
         WHERE user_id = {owner_id} AND id = {track_id}"
    )
    .update()
    .await?;
    if affected == 0 {
        return Err(laravel::abort_with(404, "Track unavailable."));
    }

    let listened_i32 = input.listened_seconds;
    let completed = input.completed;
    let skipped = input.skipped;
    db::query!(
        "INSERT INTO media_listening_events (
            owner_user_id, listener_user_id, track_id, playlist_id, shared_playback,
            listened_seconds, completed, skipped
         )
         VALUES (
            {owner_id}, {listener_user_id}, {track_id}, {playlist_id}, {shared_playback},
            {listened_i32}, {completed}, {skipped}
         )"
    )
    .insert()
    .await?;

    load_track_for_owner(owner_id, track_id).await
}

pub async fn record_playback(user: &User, track_id: i64, input: RecordPlaybackInput) -> laravel::Result<TrackSummary> {
    let owner = identity::owner(user)?;
    if track_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid track identifier."));
    }
    if input.listened_seconds < 0 {
        return Err(laravel::abort_with(422, "Invalid listened duration."));
    }
    if input.completed && input.skipped {
        return Err(laravel::abort_with(
            422,
            "Playback cannot be both completed and skipped.",
        ));
    }

    let track = db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        record_playback_for_owner_locked(owner, Some(owner), track_id, None, false, &input).await
    })
    .await?;
    invalidate_music_stats(owner).await;
    Ok(track)
}

pub async fn listening_stats(user: &User) -> laravel::Result<ListeningStatsSummary> {
    let owner = identity::owner(user)?;

    get_or_load(&music_stats_key(owner), media_ttl(), || async move {
        let agg = db::query!(
            "SELECT
                count(*)::bigint AS total_plays,
                COALESCE(sum(listened_seconds), 0)::bigint AS total_listened_seconds,
                count(DISTINCT track_id)::bigint AS unique_tracks_played,
                count(*) FILTER (WHERE shared_playback)::bigint AS shared_plays,
                COALESCE(sum(listened_seconds) FILTER (WHERE shared_playback), 0)::bigint AS shared_listened_seconds,
                count(*) FILTER (WHERE completed)::bigint AS completed_plays,
                count(*) FILTER (WHERE skipped)::bigint AS skipped_plays
             FROM media_listening_events
             WHERE owner_user_id = {owner}"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort_with(500, "Listening statistics query failed."))?;

        let total_plays: i64 = agg.try_get("total_plays")?;
        let completed_plays: i64 = agg.try_get("completed_plays")?;
        let completion_rate_pct = if total_plays > 0 {
            completed_plays.saturating_mul(100) / total_plays
        } else {
            0
        };

        let top_rows = db::query!(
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
             WHERE t.user_id = {owner} AND t.play_count > 0
             ORDER BY t.play_count DESC, t.total_listened_seconds DESC, t.id DESC
             LIMIT 10"
        )
        .select()
        .await?;
        let top_tracks = top_rows.iter().map(map_track).collect::<laravel::Result<Vec<_>>>()?;

        let event_rows = db::query!(
            "SELECT e.id, e.track_id, t.title AS track_title, e.playlist_id, e.listener_user_id,
                e.shared_playback, e.listened_seconds, e.completed, e.skipped,
                extract(epoch from e.played_at)::bigint::text AS played_at_unix
             FROM media_listening_events e
             JOIN media_tracks t ON t.id = e.track_id
             WHERE e.owner_user_id = {owner}
             ORDER BY e.played_at DESC, e.id DESC
             LIMIT 20"
        )
        .select()
        .await?;

        let mut recent_events = Vec::with_capacity(event_rows.len());
        for r in &event_rows {
            recent_events.push(ListeningEventSummary {
                id: r.try_get::<i64>("id")?.to_string(),
                track_id: r.try_get::<i64>("track_id")?.to_string(),
                track_title: r.try_get("track_title")?,
                playlist_id: r.try_get::<Option<i64>>("playlist_id")?.map(|v| v.to_string()),
                listener_user_id: r.try_get::<Option<i64>>("listener_user_id")?.map(|v| v.to_string()),
                shared_playback: r.try_get("shared_playback")?,
                listened_seconds: r.try_get("listened_seconds")?,
                completed: r.try_get("completed")?,
                skipped: r.try_get("skipped")?,
                played_at_unix: r.try_get("played_at_unix")?,
            });
        }

        Ok(ListeningStatsSummary {
            total_plays,
            total_listened_seconds: agg.try_get("total_listened_seconds")?,
            unique_tracks_played: agg.try_get("unique_tracks_played")?,
            shared_plays: agg.try_get("shared_plays")?,
            shared_listened_seconds: agg.try_get("shared_listened_seconds")?,
            completed_plays,
            skipped_plays: agg.try_get("skipped_plays")?,
            completion_rate_pct,
            top_tracks,
            recent_events,
        })
    })
    .await
}

fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (y as i32, m as u32, d as u32)
}

fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = i64::from(y) - i64::from(m <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let m = u64::from(m);
    let d = u64::from(d);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + (doe as i64) - 719_468
}

fn month_name(month: u32, is_fa: bool) -> &'static str {
    const EN: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    const FA: [&str; 12] = [
        "ژانویه",
        "فوریه",
        "مارس",
        "آوریل",
        "مه",
        "ژوئن",
        "ژوئیه",
        "اوت",
        "سپتامبر",
        "اکتبر",
        "نوامبر",
        "دسامبر",
    ];
    let idx = month.saturating_sub(1).min(11) as usize;
    if is_fa { FA[idx] } else { EN[idx] }
}

/// Computes privacy-preserving monthly or yearly Listening Wrapped metrics and an escaped SVG card.
/// Always ungated under ROXI-TRUST.14; strictly excludes ROXIF001/protected tracks.
pub async fn listening_wrapped(
    user: &User,
    period: roxifile_core::music::WrappedPeriodKind,
    year_opt: Option<i32>,
    month_opt: Option<u32>,
    locale: &str,
) -> laravel::Result<crate::domains::media::dto::library::ListeningWrappedSummary> {
    use crate::domains::media::dto::library::ListeningWrappedSummary;
    use roxifile_core::music::{WrappedCardData, WrappedPeriodKind, WrappedStatItem, render_wrapped_card_svg};

    let owner = identity::owner(user)?;
    let now_secs = laravel::now().timestamp().as_second();
    let (cur_year, cur_month, _) = civil_from_days(now_secs.div_euclid(86_400));

    let year = year_opt.unwrap_or(cur_year);
    if !(2020..=2100).contains(&year) {
        return Err(laravel::abort_with(422, "Year must be between 2020 and 2100."));
    }
    let month = match period {
        WrappedPeriodKind::Monthly => {
            let m = month_opt.unwrap_or(cur_month);
            if !(1..=12).contains(&m) {
                return Err(laravel::abort_with(422, "Month must be between 1 and 12."));
            }
            Some(m)
        }
        WrappedPeriodKind::Yearly => None,
    };

    let (start_unix, end_unix) = match month {
        Some(m) => {
            let (ny, nm) = if m == 12 { (year + 1, 1) } else { (year, m + 1) };
            (
                days_from_civil(year, m, 1) * 86_400,
                days_from_civil(ny, nm, 1) * 86_400,
            )
        }
        None => (
            days_from_civil(year, 1, 1) * 86_400,
            days_from_civil(year + 1, 1, 1) * 86_400,
        ),
    };

    let is_fa = locale.trim().to_ascii_lowercase().starts_with("fa");
    let period_label = match month {
        Some(m) => format!("{} {year}", month_name(m, is_fa)),
        None => year.to_string(),
    };

    let agg = db::query!(
        "SELECT
            count(*) FILTER (WHERE NOT is_prot)::bigint AS total_plays,
            COALESCE(sum(listened_seconds) FILTER (WHERE NOT is_prot), 0)::bigint AS total_listened_seconds,
            count(DISTINCT track_id) FILTER (WHERE NOT is_prot)::bigint AS unique_tracks,
            count(*) FILTER (WHERE NOT is_prot AND completed)::bigint AS completed_plays,
            count(*) FILTER (WHERE is_prot)::bigint AS excluded_protected_count
         FROM (
            SELECT e.track_id, e.listened_seconds, e.completed,
                (
                    lower(COALESCE(t.mime_type, '')) = 'application/x-roxifile-encrypted'
                    OR lower(t.title) LIKE '%.roxif'
                    OR (f.id IS NOT NULL AND (
                        u.protected_header IS NOT NULL
                        OR u.protected_metadata IS NOT NULL
                        OR lower(COALESCE(o.mime_type, '')) = 'application/x-roxifile-encrypted'
                        OR lower(f.name) LIKE '%.roxif'
                    ))
                ) AS is_prot
            FROM media_listening_events e
            JOIN media_tracks t ON t.id = e.track_id
            LEFT JOIN files f ON f.id = t.file_id AND f.user_id = t.user_id
            LEFT JOIN storage_objects o ON o.id = f.object_id AND o.user_id = f.user_id
            LEFT JOIN upload_transfers u ON u.id = o.id AND u.user_id = o.user_id
            WHERE e.owner_user_id = {owner}
              AND e.played_at >= to_timestamp({start_unix})
              AND e.played_at < to_timestamp({end_unix})
         ) scoped"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort_with(500, "Listening wrapped query failed."))?;

    let total_plays: i64 = agg.try_get("total_plays")?;
    let total_listened_seconds: i64 = agg.try_get("total_listened_seconds")?;
    let unique_tracks: i64 = agg.try_get("unique_tracks")?;
    let completed_plays: i64 = agg.try_get("completed_plays")?;
    let excluded_protected_count: i64 = agg.try_get("excluded_protected_count")?;
    let total_listened_minutes = total_listened_seconds / 60;
    let completion_rate_pct = if total_plays > 0 {
        completed_plays.saturating_mul(100) / total_plays
    } else {
        0
    };

    let peak_hour_utc: Option<u8> = db::query!(
        "SELECT extract(hour FROM e.played_at AT TIME ZONE 'UTC')::int AS hr
         FROM media_listening_events e
         JOIN media_tracks t ON t.id = e.track_id
         LEFT JOIN files f ON f.id = t.file_id AND f.user_id = t.user_id
         LEFT JOIN storage_objects o ON o.id = f.object_id AND o.user_id = f.user_id
         LEFT JOIN upload_transfers u ON u.id = o.id AND u.user_id = o.user_id
         WHERE e.owner_user_id = {owner}
           AND e.played_at >= to_timestamp({start_unix})
           AND e.played_at < to_timestamp({end_unix})
           AND lower(COALESCE(t.mime_type, '')) <> 'application/x-roxifile-encrypted'
           AND lower(t.title) NOT LIKE '%.roxif'
           AND (f.id IS NULL OR (
               u.protected_header IS NULL
               AND u.protected_metadata IS NULL
               AND lower(COALESCE(o.mime_type, '')) <> 'application/x-roxifile-encrypted'
               AND lower(f.name) NOT LIKE '%.roxif'
           ))
         GROUP BY hr
         ORDER BY count(*) DESC, hr ASC
         LIMIT 1"
    )
    .scalar::<i32>()
    .await?
    .and_then(|h| u8::try_from(h).ok())
    .filter(|h| *h < 24);

    let artist_rows = db::query!(
        "SELECT btrim(t.artist) AS label, count(*)::bigint AS plays
         FROM media_listening_events e
         JOIN media_tracks t ON t.id = e.track_id
         LEFT JOIN files f ON f.id = t.file_id AND f.user_id = t.user_id
         LEFT JOIN storage_objects o ON o.id = f.object_id AND o.user_id = f.user_id
         LEFT JOIN upload_transfers u ON u.id = o.id AND u.user_id = o.user_id
         WHERE e.owner_user_id = {owner}
           AND e.played_at >= to_timestamp({start_unix})
           AND e.played_at < to_timestamp({end_unix})
           AND length(btrim(t.artist)) > 0
           AND lower(COALESCE(t.mime_type, '')) <> 'application/x-roxifile-encrypted'
           AND lower(t.title) NOT LIKE '%.roxif'
           AND (f.id IS NULL OR (
               u.protected_header IS NULL
               AND u.protected_metadata IS NULL
               AND lower(COALESCE(o.mime_type, '')) <> 'application/x-roxifile-encrypted'
               AND lower(f.name) NOT LIKE '%.roxif'
           ))
         GROUP BY btrim(t.artist)
         ORDER BY plays DESC, label ASC
         LIMIT 5"
    )
    .select()
    .await?;
    let top_artists = artist_rows
        .into_iter()
        .map(|r| {
            Ok(WrappedStatItem {
                label: r.try_get("label")?,
                sublabel: None,
                plays: r.try_get("plays")?,
            })
        })
        .collect::<laravel::Result<Vec<_>>>()?;

    let genre_rows = db::query!(
        "SELECT btrim(t.genre) AS label, count(*)::bigint AS plays
         FROM media_listening_events e
         JOIN media_tracks t ON t.id = e.track_id
         LEFT JOIN files f ON f.id = t.file_id AND f.user_id = t.user_id
         LEFT JOIN storage_objects o ON o.id = f.object_id AND o.user_id = f.user_id
         LEFT JOIN upload_transfers u ON u.id = o.id AND u.user_id = o.user_id
         WHERE e.owner_user_id = {owner}
           AND e.played_at >= to_timestamp({start_unix})
           AND e.played_at < to_timestamp({end_unix})
           AND length(btrim(t.genre)) > 0
           AND lower(COALESCE(t.mime_type, '')) <> 'application/x-roxifile-encrypted'
           AND lower(t.title) NOT LIKE '%.roxif'
           AND (f.id IS NULL OR (
               u.protected_header IS NULL
               AND u.protected_metadata IS NULL
               AND lower(COALESCE(o.mime_type, '')) <> 'application/x-roxifile-encrypted'
               AND lower(f.name) NOT LIKE '%.roxif'
           ))
         GROUP BY btrim(t.genre)
         ORDER BY plays DESC, label ASC
         LIMIT 5"
    )
    .select()
    .await?;
    let top_genres = genre_rows
        .into_iter()
        .map(|r| {
            Ok(WrappedStatItem {
                label: r.try_get("label")?,
                sublabel: None,
                plays: r.try_get("plays")?,
            })
        })
        .collect::<laravel::Result<Vec<_>>>()?;

    let track_rows = db::query!(
        "SELECT t.title AS label, btrim(t.artist) AS sublabel, count(*)::bigint AS plays
         FROM media_listening_events e
         JOIN media_tracks t ON t.id = e.track_id
         LEFT JOIN files f ON f.id = t.file_id AND f.user_id = t.user_id
         LEFT JOIN storage_objects o ON o.id = f.object_id AND o.user_id = f.user_id
         LEFT JOIN upload_transfers u ON u.id = o.id AND u.user_id = o.user_id
         WHERE e.owner_user_id = {owner}
           AND e.played_at >= to_timestamp({start_unix})
           AND e.played_at < to_timestamp({end_unix})
           AND lower(COALESCE(t.mime_type, '')) <> 'application/x-roxifile-encrypted'
           AND lower(t.title) NOT LIKE '%.roxif'
           AND (f.id IS NULL OR (
               u.protected_header IS NULL
               AND u.protected_metadata IS NULL
               AND lower(COALESCE(o.mime_type, '')) <> 'application/x-roxifile-encrypted'
               AND lower(f.name) NOT LIKE '%.roxif'
           ))
         GROUP BY t.id, t.title, btrim(t.artist)
         ORDER BY plays DESC, t.title ASC
         LIMIT 5"
    )
    .select()
    .await?;
    let top_tracks = track_rows
        .into_iter()
        .map(|r| {
            let sub: String = r.try_get("sublabel")?;
            Ok(WrappedStatItem {
                label: r.try_get("label")?,
                sublabel: if sub.is_empty() { None } else { Some(sub) },
                plays: r.try_get("plays")?,
            })
        })
        .collect::<laravel::Result<Vec<_>>>()?;

    let card_svg = render_wrapped_card_svg(
        &WrappedCardData {
            period_kind: period,
            period_label: period_label.clone(),
            total_plays,
            total_listened_minutes,
            unique_tracks,
            completion_rate_pct,
            peak_hour_utc,
            top_artists: top_artists.clone(),
            top_genres: top_genres.clone(),
            top_tracks: top_tracks.clone(),
        },
        locale,
    );

    Ok(ListeningWrappedSummary {
        period_kind: period.as_str().to_owned(),
        year,
        month,
        period_label,
        total_plays,
        total_listened_seconds,
        total_listened_minutes,
        unique_tracks,
        completion_rate_pct,
        peak_hour_utc,
        excluded_protected_count,
        top_artists,
        top_genres,
        top_tracks,
        card_svg,
    })
}
