//! Hybrid Music Showcase («معرفی موسیقی»), track stories/liner notes, lyrics, timestamped comments & reactions.
use crate::domains::identity;
use crate::domains::media::dto::dossier::{
    MAX_BIO_BYTES, MAX_HEADLINE_CHARS, MAX_LYRICS_BYTES, MAX_STORY_BYTES, ShowcaseListQuery, ShowcaseListResponse,
    ShowcaseReactionInput, TrackCommentSummary, TrackCreditItem, TrackDossierDetailResponse, TrackDossierDraftResponse,
    TrackDossierSummary, UpsertTrackDossierInput, sanitize_multiline, sanitize_single_line, validate_comment_body,
    validate_credits, validate_fun_facts, validate_lyrics_format, validate_release_year, validate_showcase_sort,
    validate_timestamp_seconds,
};
use crate::domains::media::dto::library::{normalize_pagination, validate_rating};
use crate::models::{MediaTrackComment, User};
use crate::observability::cache::invalidate_music_stats;
use laravel::db;
use laravel::http::client::Client;
use laravel::time::ToSpan;

async fn is_protected_track(track_id: i64) -> laravel::Result<bool> {
    let protected = db::query!(
        "SELECT EXISTS (
            SELECT 1
            FROM media_tracks t
            LEFT JOIN files f ON f.id = t.file_id AND f.user_id = t.user_id
            LEFT JOIN storage_objects o ON o.id = f.object_id AND o.user_id = f.user_id
            LEFT JOIN upload_transfers u ON u.id = o.id AND u.user_id = o.user_id
            WHERE t.id = {track_id}
              AND (
                  lower(COALESCE(t.mime_type, '')) = 'application/x-roxifile-encrypted'
                  OR lower(t.title) LIKE '%.roxif'
                  OR (f.id IS NOT NULL AND (
                      u.protected_header IS NOT NULL
                      OR u.protected_metadata IS NOT NULL
                      OR lower(COALESCE(o.mime_type, '')) = 'application/x-roxifile-encrypted'
                      OR lower(f.name) LIKE '%.roxif'
                  ))
              )
        )"
    )
    .scalar::<bool>()
    .await?
    .unwrap_or(false);
    Ok(protected)
}

fn map_dossier_row(row: &laravel::db::Row, actor_id: i64) -> laravel::Result<TrackDossierSummary> {
    let track_owner_id: i64 = row.try_get("track_owner_id")?;
    let is_owner = track_owner_id == actor_id;
    let file_id: Option<i64> = row.try_get("file_id")?;
    let tg_doc_id: Option<i64> = row.try_get("telegram_document_id")?;
    let cover_file_id: Option<i64> = row.try_get("cover_file_id")?;

    let fun_facts_raw: String = row.try_get("fun_facts_json")?;
    let credits_raw: String = row.try_get("credits_json")?;
    let fun_facts: Vec<String> = serde_json::from_str(&fun_facts_raw).unwrap_or_default();
    let credits: Vec<TrackCreditItem> = serde_json::from_str(&credits_raw).unwrap_or_default();
    let lyrics: String = row.try_get("lyrics")?;
    let rating_count: i64 = row.try_get("rating_count")?;
    let rating_avg: Option<f64> = if rating_count > 0 {
        row.try_get("rating_average")?
    } else {
        None
    };

    Ok(TrackDossierSummary {
        track_id: row.try_get::<i64>("track_id")?.to_string(),
        title: row.try_get("title")?,
        artist: row.try_get("artist")?,
        album: row.try_get("album")?,
        genre: row.try_get("genre")?,
        duration_seconds: row.try_get("duration_seconds")?,
        // Never leak private file IDs or stream access to non-owners.
        cover_file_id: if is_owner {
            cover_file_id.map(|id| id.to_string())
        } else {
            None
        },
        is_owner,
        can_play: is_owner && (file_id.is_some() || tg_doc_id.is_some()),
        author_name: row.try_get("author_name")?,
        is_public_showcase: row.try_get("is_public_showcase")?,
        headline: row.try_get("headline")?,
        story: row.try_get("story")?,
        artist_bio: row.try_get("artist_bio")?,
        fun_facts,
        credits,
        release_year: row.try_get("release_year")?,
        mood: row.try_get("mood")?,
        instruments: row.try_get("instruments")?,
        has_lyrics: !lyrics.trim().is_empty(),
        lyrics,
        lyrics_format: row.try_get("lyrics_format")?,
        like_count: row.try_get("like_count")?,
        rating_average: rating_avg.map(|v| (v * 100.0).round() / 100.0),
        rating_count,
        actor_liked: row.try_get("actor_liked")?,
        actor_rating: row.try_get("actor_rating")?,
        comment_count: row.try_get("comment_count")?,
        published_at_unix: row.try_get("published_at_unix")?,
        updated_at_unix: row.try_get("updated_at_unix")?,
    })
}

async fn load_dossier_summary_for_actor(
    track_id: i64,
    actor_id: i64,
    require_owner: bool,
) -> laravel::Result<TrackDossierSummary> {
    let row = db::query!(
        "SELECT
            t.id AS track_id,
            t.user_id AS track_owner_id,
            t.file_id,
            t.telegram_document_id,
            t.cover_file_id,
            t.title,
            t.artist,
            t.album,
            t.genre,
            t.duration_seconds,
            u.name AS author_name,
            COALESCE(d.is_public_showcase, false) AS is_public_showcase,
            COALESCE(d.headline, '') AS headline,
            COALESCE(d.story, '') AS story,
            COALESCE(d.artist_bio, '') AS artist_bio,
            COALESCE(d.fun_facts_json, '[]'::jsonb)::text AS fun_facts_json,
            COALESCE(d.credits_json, '[]'::jsonb)::text AS credits_json,
            d.release_year,
            COALESCE(d.mood, '') AS mood,
            COALESCE(d.instruments, '') AS instruments,
            COALESCE(d.lyrics, '') AS lyrics,
            COALESCE(d.lyrics_format, 'plain') AS lyrics_format,
            extract(epoch from d.published_at)::bigint::text AS published_at_unix,
            extract(epoch from d.updated_at)::bigint::text AS updated_at_unix,
            (SELECT count(*)::bigint FROM media_track_showcase_reactions r WHERE r.track_id = t.id AND r.liked) AS like_count,
            (SELECT avg(r.rating)::double precision FROM media_track_showcase_reactions r WHERE r.track_id = t.id AND r.rating IS NOT NULL) AS rating_average,
            (SELECT count(*)::bigint FROM media_track_showcase_reactions r WHERE r.track_id = t.id AND r.rating IS NOT NULL) AS rating_count,
            COALESCE((SELECT r.liked FROM media_track_showcase_reactions r WHERE r.track_id = t.id AND r.user_id = {actor_id}), false) AS actor_liked,
            (SELECT r.rating FROM media_track_showcase_reactions r WHERE r.track_id = t.id AND r.user_id = {actor_id}) AS actor_rating,
            (SELECT count(*)::bigint FROM media_track_comments c WHERE c.track_id = t.id) AS comment_count
         FROM media_tracks t
         JOIN users u ON u.id = t.user_id
         LEFT JOIN media_track_dossiers d ON d.track_id = t.id
         WHERE t.id = {track_id}
           AND (
               t.user_id = {actor_id}
               OR (NOT {require_owner} AND COALESCE(d.is_public_showcase, false) = true)
           )"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort_with(404, "Track dossier unavailable."))?;

    map_dossier_row(&row, actor_id)
}

async fn load_comments_for_track(
    track_id: i64,
    actor_id: i64,
    actor_is_track_owner: bool,
) -> laravel::Result<Vec<TrackCommentSummary>> {
    let rows = db::query!(
        "SELECT
            c.id,
            c.track_id,
            c.user_id,
            u.name AS author_name,
            c.body,
            c.timestamp_seconds,
            extract(epoch from c.created_at)::bigint::text AS created_at_unix
         FROM media_track_comments c
         JOIN users u ON u.id = c.user_id
         WHERE c.track_id = {track_id}
         ORDER BY c.id DESC
         LIMIT 100"
    )
    .select()
    .await?;

    rows.into_iter()
        .map(|row| {
            let comment_user_id: i64 = row.try_get("user_id")?;
            let is_author = comment_user_id == actor_id;
            Ok(TrackCommentSummary {
                id: row.try_get::<i64>("id")?.to_string(),
                track_id: row.try_get::<i64>("track_id")?.to_string(),
                author_name: row.try_get("author_name")?,
                is_author,
                can_delete: is_author || actor_is_track_owner,
                body: row.try_get("body")?,
                timestamp_seconds: row.try_get("timestamp_seconds")?,
                created_at_unix: row.try_get("created_at_unix")?,
            })
        })
        .collect()
}

pub async fn get_track_dossier(user: &User, track_id: i64) -> laravel::Result<TrackDossierDetailResponse> {
    let actor = identity::owner(user)?;
    if track_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid track identifier."));
    }
    let dossier = load_dossier_summary_for_actor(track_id, actor, false).await?;
    let comments = load_comments_for_track(track_id, actor, dossier.is_owner).await?;
    Ok(TrackDossierDetailResponse { dossier, comments })
}

pub async fn upsert_track_dossier(
    user: &User,
    track_id: i64,
    input: UpsertTrackDossierInput,
) -> laravel::Result<TrackDossierDetailResponse> {
    let owner = identity::owner(user)?;
    if track_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid track identifier."));
    }
    let owns = db::query!("SELECT EXISTS (SELECT 1 FROM media_tracks WHERE id = {track_id} AND user_id = {owner})")
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
    if !owns {
        return Err(laravel::abort_with(404, "Track unavailable."));
    }
    if input.is_public_showcase && is_protected_track(track_id).await? {
        return Err(laravel::abort_with(
            422,
            "Protected (ROXIF001) tracks cannot be published to the public music showcase.",
        ));
    }

    let headline = sanitize_single_line(&input.headline, MAX_HEADLINE_CHARS, "headline")?;
    let story = sanitize_multiline(&input.story, MAX_STORY_BYTES, "story")?;
    let artist_bio = sanitize_multiline(&input.artist_bio, MAX_BIO_BYTES, "artist bio")?;
    let fun_facts = validate_fun_facts(&input.fun_facts)?;
    let credits = validate_credits(&input.credits)?;
    let release_year = validate_release_year(input.release_year)?;
    let mood = sanitize_single_line(&input.mood, 64, "mood")?;
    let instruments = sanitize_single_line(&input.instruments, 200, "instruments")?;
    let lyrics = sanitize_multiline(&input.lyrics, MAX_LYRICS_BYTES, "lyrics")?;
    let lyrics_format = validate_lyrics_format(&input.lyrics_format)?;
    let fun_facts_json = serde_json::to_string(&fun_facts)?;
    let credits_json = serde_json::to_string(&credits)?;
    let publish = input.is_public_showcase;

    db::query!(
        "INSERT INTO media_track_dossiers (
            track_id, user_id, is_public_showcase, headline, story, artist_bio,
            fun_facts_json, credits_json, release_year, mood, instruments,
            lyrics, lyrics_format, published_at, updated_at
         )
         VALUES (
            {track_id}, {owner}, {publish}, {headline}, {story}, {artist_bio},
            {fun_facts_json}::jsonb, {credits_json}::jsonb, {release_year}, {mood}, {instruments},
            {lyrics}, {lyrics_format},
            CASE WHEN {publish} THEN clock_timestamp() ELSE NULL END,
            clock_timestamp()
         )
         ON CONFLICT (track_id) DO UPDATE SET
            is_public_showcase = EXCLUDED.is_public_showcase,
            headline = EXCLUDED.headline,
            story = EXCLUDED.story,
            artist_bio = EXCLUDED.artist_bio,
            fun_facts_json = EXCLUDED.fun_facts_json,
            credits_json = EXCLUDED.credits_json,
            release_year = EXCLUDED.release_year,
            mood = EXCLUDED.mood,
            instruments = EXCLUDED.instruments,
            lyrics = EXCLUDED.lyrics,
            lyrics_format = EXCLUDED.lyrics_format,
            published_at = CASE
                WHEN EXCLUDED.is_public_showcase THEN COALESCE(media_track_dossiers.published_at, clock_timestamp())
                ELSE NULL
            END,
            updated_at = clock_timestamp()"
    )
    .insert()
    .await?;

    invalidate_music_stats(owner).await;
    get_track_dossier(user, track_id).await
}

struct TrackDraftMeta<'a> {
    title: &'a str,
    artist: &'a str,
    album: &'a str,
    genre: &'a str,
    duration_seconds: i32,
    locale: &'a str,
}

async fn try_ollama_dossier_draft(
    base_url: &str,
    chat_model: &str,
    meta: &TrackDraftMeta<'_>,
) -> Option<TrackDossierDraftResponse> {
    let parsed_base = url::Url::parse(base_url).ok()?;
    if !matches!(parsed_base.scheme(), "http" | "https") {
        return None;
    }
    let endpoint = format!("{}/api/generate", base_url.trim_end_matches('/'));
    let lang_label = if meta.locale == "fa" {
        "Persian (Farsi)"
    } else {
        "English"
    };
    let prompt = format!(
        "Write a concise editorial music guide card in {lang_label} for this track metadata.\n\
         Title: {}\nArtist: {}\nAlbum: {}\nGenre: {}\nDuration seconds: {}\n\
         Do not invent verifiable historical dates you are uncertain of; focus on listening notes, musical mood, \
         likely instrumentation, and helpful editorial framing. Respond strictly as JSON with keys: \
         headline (string), story (string), artist_bio (string), fun_facts (array of 3 short strings), \
         mood (string), instruments (string).",
        meta.title, meta.artist, meta.album, meta.genre, meta.duration_seconds
    );

    let mut client = Client::new().timeout(12.seconds());
    if matches!(
        parsed_base.host_str(),
        Some("127.0.0.1" | "localhost" | "::1" | "[::1]")
    ) {
        client = client.configure_transport(|transport| transport.no_proxy());
    }
    let resp = client
        .post(endpoint)
        .json(serde_json::json!({
            "model": chat_model,
            "prompt": prompt,
            "format": "json",
            "stream": false,
        }))
        .await
        .ok()?;
    if !resp.successful() || resp.bytes().len() > 512 * 1024 {
        return None;
    }
    let outer: serde_json::Value = serde_json::from_slice(resp.bytes()).ok()?;
    let inner_text = outer.get("response").and_then(|v| v.as_str())?;
    let parsed: serde_json::Value = serde_json::from_str(inner_text).ok()?;
    let headline = parsed
        .get("headline")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .chars()
        .take(MAX_HEADLINE_CHARS)
        .collect::<String>();
    let story = parsed
        .get("story")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_owned();
    let artist_bio = parsed
        .get("artist_bio")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_owned();
    let mood = parsed
        .get("mood")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .chars()
        .take(64)
        .collect::<String>();
    let instruments = parsed
        .get("instruments")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .chars()
        .take(200)
        .collect::<String>();
    let fun_facts = parsed
        .get("fun_facts")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(str::trim))
                .filter(|s| !s.is_empty())
                .take(6)
                .map(|s| s.chars().take(300).collect::<String>())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    if headline.is_empty() && story.is_empty() {
        return None;
    }
    Some(TrackDossierDraftResponse {
        source: "ollama".to_owned(),
        headline,
        story,
        artist_bio,
        fun_facts,
        mood,
        instruments,
    })
}

fn local_template_draft(
    title: &str,
    artist: &str,
    album: &str,
    genre: &str,
    duration_seconds: i32,
    locale: &str,
) -> TrackDossierDraftResponse {
    let mins = duration_seconds / 60;
    let secs = duration_seconds % 60;
    let duration_label = if duration_seconds > 0 {
        format!("{mins}:{secs:02}")
    } else {
        "—".to_owned()
    };

    if locale == "fa" {
        let artist_txt = if artist.trim().is_empty() {
            "هنرمند نامشخص"
        } else {
            artist.trim()
        };
        let album_txt = if album.trim().is_empty() {
            "تک‌آهنگ یا بدون نام آلبوم"
        } else {
            album.trim()
        };
        let genre_txt = if genre.trim().is_empty() {
            "موسیقی"
        } else {
            genre.trim()
        };
        TrackDossierDraftResponse {
            source: "local_template".to_owned(),
            headline: format!("نگاهی به «{title}» از {artist_txt}"),
            story: format!(
                "قطعهٔ «{title}» از {artist_txt} در فضای {genre_txt} (آلبوم: {album_txt}) قرار می‌گیرد. \
                 این پیش‌نویس آماده است تا داستان ساخت، حال‌وهوای شنیداری و خاطره‌ای که از این اثر دارید را به آن بیفزایید."
            ),
            artist_bio: format!(
                "{artist_txt} — می‌توانید سبک اصلی، مسیر هنری و همکاری‌های شاخص این هنرمند را اینجا ثبت کنید."
            ),
            fun_facts: vec![
                format!("مدت زمان ثبت‌شده برای این نسخه: {duration_label}."),
                format!("سبک ثبت‌شده در کتابخانه: {genre_txt}."),
                "نکته یا خاطرهٔ جالب پشت‌صحنهٔ ضبط یا ترانه را اینجا اضافه کنید.".to_owned(),
            ],
            mood: genre_txt.chars().take(64).collect(),
            instruments: String::new(),
        }
    } else {
        let artist_txt = if artist.trim().is_empty() {
            "Unknown artist"
        } else {
            artist.trim()
        };
        let album_txt = if album.trim().is_empty() {
            "Single / unattributed album"
        } else {
            album.trim()
        };
        let genre_txt = if genre.trim().is_empty() { "music" } else { genre.trim() };
        TrackDossierDraftResponse {
            source: "local_template".to_owned(),
            headline: format!("Inside \"{title}\" by {artist_txt}"),
            story: format!(
                "\"{title}\" by {artist_txt} sits in the {genre_txt} catalog (release: {album_txt}). \
                 Use this starter card to add the song's backstory, arrangement notes, and what makes it memorable."
            ),
            artist_bio: format!("{artist_txt} — add background, signature style, and notable collaborations here."),
            fun_facts: vec![
                format!("Recorded runtime in your library: {duration_label}."),
                format!("Catalog genre tag: {genre_txt}."),
                "Add a production detail, lyrical motif, or behind-the-scenes trivia note.".to_owned(),
            ],
            mood: genre_txt.chars().take(64).collect(),
            instruments: String::new(),
        }
    }
}

pub async fn draft_track_dossier(
    user: &User,
    track_id: i64,
    locale: &str,
) -> laravel::Result<TrackDossierDraftResponse> {
    let owner = identity::owner(user)?;
    if track_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid track identifier."));
    }
    let track = db::query!(
        "SELECT title, artist, album, genre, duration_seconds
         FROM media_tracks
         WHERE id = {track_id} AND user_id = {owner}"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort_with(404, "Track unavailable."))?;

    if is_protected_track(track_id).await? {
        return Err(laravel::abort_with(
            422,
            "Protected (ROXIF001) tracks cannot be sent to AI drafting.",
        ));
    }

    let pref_row = db::query!(
        "SELECT enabled, provider, base_url, chat_model
         FROM ai_user_preferences
         WHERE user_id = {owner}"
    )
    .select_one()
    .await?;
    let ai_pref_enabled = pref_row
        .as_ref()
        .and_then(|r| r.try_get::<bool>("enabled").ok())
        .unwrap_or(false);
    let consent_enabled = identity::is_purpose_granted_for_version(owner, "ai_processing", 1).await?;
    if !ai_pref_enabled && !consent_enabled {
        return Err(laravel::abort_with(
            403,
            "Enable AI processing in Consent Center or AI preferences before generating a music story draft.",
        ));
    }

    let title: String = track.try_get("title")?;
    let artist: String = track.try_get("artist")?;
    let album: String = track.try_get("album")?;
    let genre: String = track.try_get("genre")?;
    let duration_seconds: i32 = track.try_get("duration_seconds")?;
    let norm_locale = if locale.eq_ignore_ascii_case("fa") { "fa" } else { "en" };

    let draft_meta = TrackDraftMeta {
        title: &title,
        artist: &artist,
        album: &album,
        genre: &genre,
        duration_seconds,
        locale: norm_locale,
    };

    if let Some(pref) = pref_row {
        let provider: String = pref.try_get("provider").unwrap_or_default();
        let base_url: String = pref.try_get("base_url").unwrap_or_default();
        let chat_model: String = pref.try_get("chat_model").unwrap_or_default();
        if provider == "ollama"
            && !base_url.is_empty()
            && !chat_model.is_empty()
            && let Some(draft) = try_ollama_dossier_draft(&base_url, &chat_model, &draft_meta).await
        {
            return Ok(draft);
        }
    }

    Ok(local_template_draft(
        &title,
        &artist,
        &album,
        &genre,
        duration_seconds,
        norm_locale,
    ))
}

pub async fn list_showcase(user: &User, query: ShowcaseListQuery) -> laravel::Result<ShowcaseListResponse> {
    let actor = identity::owner(user)?;
    let (page, per_page, offset) = normalize_pagination(query.page, query.per_page.or(Some(18)))?;
    let sort = validate_showcase_sort(query.sort.as_deref())?;
    let q = query
        .q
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
    let mood = query
        .mood
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);

    let total = db::query!(
        "SELECT count(*)::bigint
         FROM media_track_dossiers d
         JOIN media_tracks t ON t.id = d.track_id
         WHERE d.is_public_showcase = true
           AND ({genre}::text IS NULL OR roxi_search_normalize(t.genre) = roxi_search_normalize({genre}::text))
           AND ({mood}::text IS NULL OR roxi_search_normalize(d.mood) = roxi_search_normalize({mood}::text))
           AND ({q}::text IS NULL OR strpos(
               roxi_search_normalize(t.title || ' ' || t.artist || ' ' || t.album || ' ' || d.headline || ' ' || d.story || ' ' || d.mood),
               roxi_search_normalize({q}::text)
           ) > 0)"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0);

    let rows = db::query!(
        "SELECT
            t.id AS track_id,
            t.user_id AS track_owner_id,
            t.file_id,
            t.telegram_document_id,
            t.cover_file_id,
            t.title,
            t.artist,
            t.album,
            t.genre,
            t.duration_seconds,
            u.name AS author_name,
            d.is_public_showcase,
            d.headline,
            d.story,
            d.artist_bio,
            d.fun_facts_json::text AS fun_facts_json,
            d.credits_json::text AS credits_json,
            d.release_year,
            d.mood,
            d.instruments,
            d.lyrics,
            d.lyrics_format,
            extract(epoch from d.published_at)::bigint::text AS published_at_unix,
            extract(epoch from d.updated_at)::bigint::text AS updated_at_unix,
            (SELECT count(*)::bigint FROM media_track_showcase_reactions r WHERE r.track_id = t.id AND r.liked) AS like_count,
            (SELECT avg(r.rating)::double precision FROM media_track_showcase_reactions r WHERE r.track_id = t.id AND r.rating IS NOT NULL) AS rating_average,
            (SELECT count(*)::bigint FROM media_track_showcase_reactions r WHERE r.track_id = t.id AND r.rating IS NOT NULL) AS rating_count,
            COALESCE((SELECT r.liked FROM media_track_showcase_reactions r WHERE r.track_id = t.id AND r.user_id = {actor}), false) AS actor_liked,
            (SELECT r.rating FROM media_track_showcase_reactions r WHERE r.track_id = t.id AND r.user_id = {actor}) AS actor_rating,
            (SELECT count(*)::bigint FROM media_track_comments c WHERE c.track_id = t.id) AS comment_count
         FROM media_track_dossiers d
         JOIN media_tracks t ON t.id = d.track_id
         JOIN users u ON u.id = t.user_id
         WHERE d.is_public_showcase = true
           AND ({genre}::text IS NULL OR roxi_search_normalize(t.genre) = roxi_search_normalize({genre}::text))
           AND ({mood}::text IS NULL OR roxi_search_normalize(d.mood) = roxi_search_normalize({mood}::text))
           AND ({q}::text IS NULL OR strpos(
               roxi_search_normalize(t.title || ' ' || t.artist || ' ' || t.album || ' ' || d.headline || ' ' || d.story || ' ' || d.mood),
               roxi_search_normalize({q}::text)
           ) > 0)
         ORDER BY
            CASE WHEN {sort} = 'most_liked' THEN (SELECT count(*)::bigint FROM media_track_showcase_reactions r WHERE r.track_id = t.id AND r.liked) END DESC,
            CASE WHEN {sort} = 'top_rated' THEN COALESCE((SELECT avg(r.rating)::double precision FROM media_track_showcase_reactions r WHERE r.track_id = t.id AND r.rating IS NOT NULL), 0) END DESC,
            d.published_at DESC NULLS LAST,
            t.id DESC
         LIMIT {per_page} OFFSET {offset}"
    )
    .select()
    .await?;

    let data = rows
        .iter()
        .map(|row| map_dossier_row(row, actor))
        .collect::<laravel::Result<Vec<_>>>()?;

    let genre_rows = db::query!(
        "SELECT DISTINCT btrim(t.genre) AS val
         FROM media_track_dossiers d
         JOIN media_tracks t ON t.id = d.track_id
         WHERE d.is_public_showcase = true AND length(btrim(t.genre)) > 0
         ORDER BY val ASC
         LIMIT 40"
    )
    .select()
    .await?;
    let genres = genre_rows
        .into_iter()
        .filter_map(|r| r.try_get::<String>("val").ok())
        .collect::<Vec<_>>();

    let mood_rows = db::query!(
        "SELECT DISTINCT btrim(d.mood) AS val
         FROM media_track_dossiers d
         WHERE d.is_public_showcase = true AND length(btrim(d.mood)) > 0
         ORDER BY val ASC
         LIMIT 40"
    )
    .select()
    .await?;
    let moods = mood_rows
        .into_iter()
        .filter_map(|r| r.try_get::<String>("val").ok())
        .collect::<Vec<_>>();

    let has_more = offset.saturating_add(i64::try_from(data.len()).unwrap_or(0)) < total;
    Ok(ShowcaseListResponse {
        data,
        total,
        page,
        per_page,
        has_more,
        genres,
        moods,
    })
}

pub async fn upsert_showcase_reaction(
    user: &User,
    track_id: i64,
    input: ShowcaseReactionInput,
) -> laravel::Result<TrackDossierSummary> {
    let actor = identity::owner(user)?;
    if track_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid track identifier."));
    }
    if input.liked.is_none() && input.rating.is_none() {
        return Err(laravel::abort_with(422, "Provide liked or rating."));
    }
    let set_liked = input.liked.is_some();
    let liked_val = input.liked.unwrap_or(false);
    let set_rating = input.rating.is_some();
    let rating_val = match input.rating {
        None => None,
        Some(inner) => validate_rating(inner)?,
    };

    let meta = db::query!(
        "SELECT t.user_id AS owner_id, COALESCE(d.is_public_showcase, false) AS is_public
         FROM media_tracks t
         LEFT JOIN media_track_dossiers d ON d.track_id = t.id
         WHERE t.id = {track_id}"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort_with(404, "Track unavailable."))?;

    let track_owner_id: i64 = meta.try_get("owner_id")?;
    let is_public: bool = meta.try_get("is_public")?;
    let is_owner = track_owner_id == actor;
    if !is_owner && !is_public {
        return Err(laravel::abort_with(404, "Track showcase unavailable."));
    }

    db::transaction(async |_| {
        db::query!(
            "INSERT INTO media_track_showcase_reactions (track_id, user_id, liked, rating, updated_at)
             VALUES (
                {track_id}, {actor},
                CASE WHEN {set_liked} THEN {liked_val} ELSE false END,
                CASE WHEN {set_rating} THEN {rating_val} ELSE NULL END,
                clock_timestamp()
             )
             ON CONFLICT (track_id, user_id) DO UPDATE SET
                liked = CASE WHEN {set_liked} THEN {liked_val} ELSE media_track_showcase_reactions.liked END,
                rating = CASE WHEN {set_rating} THEN {rating_val} ELSE media_track_showcase_reactions.rating END,
                updated_at = clock_timestamp()"
        )
        .insert()
        .await?;

        if is_owner {
            if set_liked {
                db::query!(
                    "UPDATE media_tracks SET favorite = {liked_val}, updated_at = clock_timestamp()
                     WHERE id = {track_id} AND user_id = {actor}"
                )
                .update()
                .await?;
            }
            if set_rating {
                db::query!(
                    "UPDATE media_tracks SET rating = {rating_val}, updated_at = clock_timestamp()
                     WHERE id = {track_id} AND user_id = {actor}"
                )
                .update()
                .await?;
            }
        }
        Ok::<_, laravel::Error>(())
    })
    .await?;

    if is_owner {
        invalidate_music_stats(actor).await;
    }
    load_dossier_summary_for_actor(track_id, actor, false).await
}

pub async fn create_track_comment(
    user: &User,
    track_id: i64,
    raw_body: &str,
    timestamp_seconds: Option<i32>,
) -> laravel::Result<TrackCommentSummary> {
    let actor = identity::owner(user)?;
    if track_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid track identifier."));
    }
    let body = validate_comment_body(raw_body)?;
    let ts = validate_timestamp_seconds(timestamp_seconds)?;

    let meta = db::query!(
        "SELECT t.user_id AS owner_id, COALESCE(d.is_public_showcase, false) AS is_public
         FROM media_tracks t
         LEFT JOIN media_track_dossiers d ON d.track_id = t.id
         WHERE t.id = {track_id}"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort_with(404, "Track unavailable."))?;

    let track_owner_id: i64 = meta.try_get("owner_id")?;
    let is_public: bool = meta.try_get("is_public")?;
    if track_owner_id != actor && !is_public {
        return Err(laravel::abort_with(404, "Track showcase unavailable."));
    }

    let row = db::query!(
        "INSERT INTO media_track_comments (track_id, user_id, body, timestamp_seconds)
         VALUES ({track_id}, {actor}, {body}, {ts})
         RETURNING id, extract(epoch from created_at)::bigint::text AS created_at_unix"
    )
    .insert_returning()
    .await?
    .ok_or_else(|| laravel::abort_with(500, "Failed to save comment."))?;

    Ok(TrackCommentSummary {
        id: row.try_get::<i64>("id")?.to_string(),
        track_id: track_id.to_string(),
        author_name: user.name.clone(),
        is_author: true,
        can_delete: true,
        body,
        timestamp_seconds: ts,
        created_at_unix: row.try_get("created_at_unix")?,
    })
}

pub async fn delete_track_comment(user: &User, track_id: i64, comment_id: i64) -> laravel::Result<()> {
    let actor = identity::owner(user)?;
    if track_id <= 0 || comment_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid identifier."));
    }
    let Some(comment) = MediaTrackComment::find(comment_id).await? else {
        return Err(laravel::abort_with(404, "Comment unavailable."));
    };
    if comment.track_id != track_id {
        return Err(laravel::abort_with(404, "Comment unavailable."));
    }
    let track_owner_id = db::query!("SELECT user_id FROM media_tracks WHERE id = {track_id}")
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort_with(404, "Track unavailable."))?;

    let comment_uid = i64::try_from(comment.user_id)?;
    if comment_uid != actor && track_owner_id != actor {
        return Err(laravel::abort_with(404, "Comment unavailable."));
    }

    db::query!("DELETE FROM media_track_comments WHERE id = {comment_id} AND track_id = {track_id}")
        .delete()
        .await?;
    Ok(())
}
