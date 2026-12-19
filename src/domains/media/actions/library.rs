//! Media chats, Telegram music discovery sync, unified library, track tags, and listening statistics.
use crate::domains::media::dto::library::{
    DiscoveredMessageTrack, ListeningEventSummary, ListeningStatsSummary, MediaChatSummary, RecordPlaybackInput,
    RegisterStorageTrackInput, SyncChatTracksInput, SyncChatTracksResult, TrackListQuery, TrackListResponse,
    TrackSummary, UpdateTrackPreferenceInput, UpsertMediaChatInput, normalize_pagination, validate_fingerprint,
    validate_mime_type, validate_peer_kind, validate_rating, validate_sort, validate_tag_ids, validate_text_optional,
    validate_text_required,
};
use crate::domains::{
    catalog, identity,
    telegram::{
        discovery,
        discovery_service::{DiscoveryError, LiveDiscoveryBackend, ScannedMessagesPage, TelegramDiscoveryBackend},
    },
};
use crate::models::User;
use crate::observability::cache::{
    get_or_load, invalidate_media_chats, invalidate_music_stats, invalidate_tags, media_chats_key, media_ttl,
    music_stats_key,
};
use laravel::db;

fn map_chat(row: &laravel::db::Row) -> laravel::Result<MediaChatSummary> {
    Ok(MediaChatSummary {
        id: row.try_get::<i64>("id")?.to_string(),
        session_id: row.try_get::<Option<i64>>("session_id")?.map(|v| v.to_string()),
        peer_kind: row.try_get("peer_kind")?,
        external_chat_id: row.try_get("external_chat_id")?,
        title: row.try_get("title")?,
        username: row.try_get("username")?,
        last_synced_message_id: row.try_get("last_synced_message_id")?,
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
            ), '[]'::jsonb)::text AS tags
         FROM media_tracks t
         WHERE t.user_id = {owner} AND t.id = {track_id}"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort_with(404, "Track unavailable."))?;

    map_track(&row)
}

pub async fn list_chats(user: &User) -> laravel::Result<Vec<MediaChatSummary>> {
    let owner = identity::owner(user)?;
    get_or_load(&media_chats_key(owner), media_ttl(), || async move {
        let rows = db::query!(
            "SELECT id, session_id, peer_kind, external_chat_id, title, username, last_synced_message_id, synced_track_count,
                extract(epoch from last_synced_at)::bigint::text AS last_synced_at_unix
             FROM media_chats
             WHERE user_id = {owner}
             ORDER BY id DESC"
        )
        .select()
        .await?;

        rows.iter().map(map_chat).collect()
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
        let owned = db::query!("SELECT EXISTS(SELECT 1 FROM telegram_sessions WHERE id = {sid} AND user_id = {owner})")
            .scalar::<bool>()
            .await?;
        if owned != Some(true) {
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
                   session_id = COALESCE(EXCLUDED.session_id, media_chats.session_id),
                   username = COALESCE(EXCLUDED.username, media_chats.username),
                   updated_at = clock_timestamp()
             RETURNING id, session_id, peer_kind, external_chat_id, title, username, last_synced_message_id, synced_track_count,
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
    let owner = identity::owner(user)?;
    if chat_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid media chat identifier."));
    }
    if input.tracks.len() > 500 {
        return Err(laravel::abort_with(422, "Sync batch exceeds 500 messages."));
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
            "SELECT id, peer_kind, external_chat_id, last_synced_message_id
             FROM media_chats
             WHERE id = {chat_id} AND user_id = {owner}
             FOR UPDATE"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort_with(404, "Media chat unavailable."))?;

        let external_chat_id: String = chat_row.try_get("external_chat_id")?;
        let current_cursor: i64 = chat_row.try_get("last_synced_message_id")?;

        let mut next_cursor = current_cursor;
        let mut inserted = 0_i64;
        let mut duplicates_skipped = 0_i64;
        let mut skipped_before_cursor = 0_i64;

        for item in &input.tracks {
            if !input.full_resync && item.external_message_id <= current_cursor {
                skipped_before_cursor += 1;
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
            let msg_id = item.external_message_id;
            let tg_doc_id = item.telegram_document_id;
            let duration = item.duration_seconds;
            let size = item.size_bytes;

            let res = db::query!(
                "INSERT INTO media_tracks (
                    user_id, source_kind, media_chat_id, external_message_id, telegram_document_id, track_identity,
                    title, artist, album, genre, duration_seconds, size_bytes, mime_type
                 )
                 VALUES (
                    {owner}, 'chat', {chat_id}, {msg_id}, {tg_doc_id}, {track_identity},
                    {title}, {artist}, {album}, {genre}, {duration}, {size}, {mime_type}
                 )
                 ON CONFLICT (user_id, track_identity) DO UPDATE
                   SET telegram_document_id = COALESCE(EXCLUDED.telegram_document_id, media_tracks.telegram_document_id),
                       updated_at = clock_timestamp()
                 WHERE media_tracks.telegram_document_id IS NULL AND EXCLUDED.telegram_document_id IS NOT NULL"
            )
            .insert()
            .await?;
            if res.rows_affected() == 0 {
                duplicates_skipped += 1;
            } else {
                inserted += 1;
            }
        }

        let updated_chat = db::query!(
            "UPDATE media_chats
             SET last_synced_message_id = GREATEST(last_synced_message_id, {next_cursor}),
                 synced_track_count = (SELECT count(*)::bigint FROM media_tracks WHERE user_id = {owner} AND media_chat_id = {chat_id}),
                 last_synced_at = clock_timestamp(),
                 updated_at = clock_timestamp()
             WHERE id = {chat_id} AND user_id = {owner}
             RETURNING id, session_id, peer_kind, external_chat_id, title, username, last_synced_message_id, synced_track_count,
                 extract(epoch from last_synced_at)::bigint::text AS last_synced_at_unix"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort_with(404, "Media chat unavailable."))?;

        Ok(SyncChatTracksResult {
            chat: map_chat(&updated_chat)?,
            inserted,
            duplicates_skipped,
            skipped_before_cursor,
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
) -> laravel::Result<SyncChatTracksResult> {
    #[cfg(feature = "grammers-client")]
    {
        use crate::domains::telegram::services::session_broker::{self, Command};
        if let Some(result) = session_broker::request(
            identity::owner(user)?,
            Command::Sync {
                chat: chat_id,
                session: session_id_override,
                full: full_resync,
                limit,
            },
        )
        .await?
        {
            return Ok(result);
        }
    }
    let source = load_sync_source(user, chat_id, session_id_override).await?;
    #[cfg(feature = "grammers-client")]
    let backend = LiveDiscoveryBackend::connect_for(
        source.owner,
        source.session_id,
        crate::domains::telegram::services::session_manager::Work::Sync,
    )
    .await?;
    #[cfg(not(feature = "grammers-client"))]
    let backend = LiveDiscoveryBackend::connect(source.owner, source.session_id).await?;
    let scanned = source.fetch_audio(limit, &backend).await;
    backend.shutdown().await?;
    source.store_audio(user, full_resync, scanned?).await
}

pub async fn sync_chat_live_with_backend<B: TelegramDiscoveryBackend>(
    user: &User,
    chat_id: i64,
    session_id_override: Option<i64>,
    full_resync: bool,
    limit: Option<usize>,
    backend: &B,
) -> laravel::Result<SyncChatTracksResult> {
    let source = load_sync_source(user, chat_id, session_id_override).await?;
    let scanned = source.fetch_audio(limit, backend).await?;
    source.store_audio(user, full_resync, scanned).await
}

struct SyncSource {
    owner: i64,
    chat_id: i64,
    session_id: i64,
    peer_kind: String,
    external_chat_id: String,
    username: Option<String>,
    cursor: i64,
}

async fn load_sync_source(user: &User, chat_id: i64, session_id_override: Option<i64>) -> laravel::Result<SyncSource> {
    let owner = identity::owner(user)?;
    if chat_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid media chat identifier."));
    }
    let row = db::query!(
        "SELECT session_id, peer_kind, external_chat_id, username, last_synced_message_id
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
    if stored_session != Some(session_id) {
        db::query!(
            "UPDATE media_chats SET session_id = {session_id}, updated_at = clock_timestamp()
             WHERE id = {chat_id} AND user_id = {owner}"
        )
        .update()
        .await?;
        invalidate_media_chats(owner).await;
    }
    Ok(SyncSource {
        owner,
        chat_id,
        session_id,
        peer_kind: row.try_get("peer_kind")?,
        external_chat_id: row.try_get("external_chat_id")?,
        username: row.try_get("username")?,
        cursor: row.try_get("last_synced_message_id")?,
    })
}

impl SyncSource {
    async fn fetch_audio<B: TelegramDiscoveryBackend>(
        &self,
        limit: Option<usize>,
        backend: &B,
    ) -> laravel::Result<ScannedMessagesPage> {
        let limit = limit.unwrap_or(50).clamp(1, 100);
        let result = backend
            .list_messages(&self.peer_kind, &self.external_chat_id, limit, None, Some("audio"))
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
                .list_messages(&self.peer_kind, &format!("@{name}"), limit, None, Some("audio"))
                .await
                .map_err(DiscoveryError::into_laravel_error);
        }
        result.map_err(DiscoveryError::into_laravel_error)
    }

    async fn store_audio(
        self,
        user: &User,
        full_resync: bool,
        mut scanned: ScannedMessagesPage,
    ) -> laravel::Result<SyncChatTracksResult> {
        discovery::ensure_authorized_session(self.owner, self.session_id).await?;
        let mut skipped = 0;
        if !full_resync {
            scanned.messages.retain(|msg| {
                let past = i64::from(msg.message_id) <= self.cursor;
                if past && msg.document.is_some() {
                    skipped += 1;
                }
                !past
            });
        }
        let page = discovery::index_message_page(
            self.owner,
            self.session_id,
            self.peer_kind,
            self.external_chat_id,
            scanned,
        )
        .await?;
        let tracks = page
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
                title: doc.title,
                artist: (!doc.artist.is_empty()).then_some(doc.artist),
                album: (!doc.album.is_empty()).then_some(doc.album),
                genre: None,
                duration_seconds: doc.duration_seconds,
                size_bytes: doc.size_bytes,
                mime_type: Some(doc.mime_type),
            })
            .collect();

        let mut result = sync_chat_tracks(user, self.chat_id, SyncChatTracksInput { full_resync, tracks }).await?;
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
            ), '[]'::jsonb)::text AS tags
         FROM media_tracks t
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
        let affected = db::query!(
            "UPDATE media_tracks
             SET favorite = COALESCE({fav_val}::boolean, favorite),
                 rating = CASE WHEN {set_rating} THEN {rating_val}::smallint ELSE rating END,
                 updated_at = clock_timestamp()
             WHERE user_id = {owner} AND id = {track_id}"
        )
        .update()
        .await?;
        if affected == 0 {
            return Err(laravel::abort_with(404, "Track unavailable."));
        }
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
        let track_ok =
            db::query!("SELECT EXISTS(SELECT 1 FROM media_tracks WHERE user_id = {owner} AND id = {track_id})")
                .scalar::<bool>()
                .await?;
        if track_ok != Some(true) {
            return Err(laravel::abort_with(404, "Track unavailable."));
        }

        let tags_json = serde_json::to_string(&unique_tags)?;
        let owned_tags = db::query!(
            "SELECT count(*)::bigint FROM discovery_tags
             WHERE user_id = {owner}
               AND id IN (SELECT value::bigint FROM jsonb_array_elements_text(CAST({tags_json} AS jsonb)))"
        )
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
        if owned_tags != i64::try_from(unique_tags.len()).unwrap_or(0) {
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
        let track_ok =
            db::query!("SELECT EXISTS(SELECT 1 FROM media_tracks WHERE user_id = {owner} AND id = {track_id})")
                .scalar::<bool>()
                .await?;
        if track_ok != Some(true) {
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
                ), '[]'::jsonb)::text AS tags
             FROM media_tracks t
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
