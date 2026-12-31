//! Opt-in AI-assisted organization, content indexing, semantic search, auto-tagging, media recommendations, and TTS.
use crate::domains::catalog::actions::{BulkAction, BulkItem, ItemKind, bulk_edit, create_directory};
use crate::domains::discovery::actions::tags::{assign_tags, create_tag};
use crate::domains::discovery::dto::ai::{
    AiPreferences, AutoTagInput, AutoTagResult, IndexFilesInput, MediaRecommendationItem, MediaRecommendationsResult,
    ReindexSummary, SemanticSearchHit, SemanticSearchResult, SmartOrgApplyResult, SmartOrgPlanItem,
    SmartOrganizationPlanResult, TagSuggestionItem, TtsInput, TtsMetadata, TtsSynthesisOutput,
    UpdateAiPreferencesInput, sanitize_text_excerpt, validate_base_url, validate_model_name, validate_provider,
    validate_search_query, validate_tts_input,
};
use crate::domains::discovery::dto::tags::{BulkTagInput, CreateTagInput, TagTarget};
use crate::domains::discovery::services::ai as ai_service;
use crate::domains::identity;
use crate::models::{AiUserPreference, DiscoveryTag, UploadTransfer, UploadTransferState, User};
use laravel::cache;
use laravel::db;
use laravel::model::{create, update};
use laravel::time::ToSpan;
use std::collections::{BTreeMap, BTreeSet};

const TTS_RATE_LIMIT_PER_MINUTE: u32 = 10;

async fn load_preferences(user: &User) -> laravel::Result<AiPreferences> {
    let Some(row) = AiUserPreference::query()
        .filter(AiUserPreference::user_id.eq(user.id))
        .first()
        .await?
    else {
        return Ok(AiPreferences::default());
    };

    Ok(AiPreferences {
        enabled: row.enabled,
        provider: row.provider,
        base_url: row.base_url,
        embedding_model: row.embedding_model,
        chat_model: row.chat_model,
        auto_tag_enabled: row.auto_tag_enabled,
        encrypted_excluded: true,
    })
}

async fn require_ai_opt_in(user: &User) -> laravel::Result<AiPreferences> {
    let prefs = load_preferences(user).await?;
    if !prefs.enabled {
        return Err(laravel::abort_with(
            403,
            "Enable AI-assisted organization in preferences before running this operation.",
        ));
    }
    Ok(prefs)
}

pub async fn get_preferences(user: &User) -> laravel::Result<AiPreferences> {
    let _owner = identity::owner(user)?;
    load_preferences(user).await
}

pub async fn update_preferences(user: &User, input: UpdateAiPreferencesInput) -> laravel::Result<AiPreferences> {
    let _owner = identity::owner(user)?;
    let provider = validate_provider(&input.provider)?;
    let base_url = validate_base_url(&input.base_url)?;
    let embedding_model = validate_model_name(&input.embedding_model, "embedding model")?;
    let chat_model = validate_model_name(&input.chat_model, "chat model")?;

    if let Some(mut existing) = AiUserPreference::query()
        .filter(AiUserPreference::user_id.eq(user.id))
        .first()
        .await?
    {
        update!(existing {
            enabled: input.enabled,
            provider,
            base_url,
            embedding_model,
            chat_model,
            auto_tag_enabled: input.auto_tag_enabled,
            updated_at: laravel::now(),
        })
        .await?;
    } else {
        create!(AiUserPreference {
            user,
            enabled: input.enabled,
            provider,
            base_url,
            embedding_model,
            chat_model,
            auto_tag_enabled: input.auto_tag_enabled,
            updated_at: laravel::now(),
        })
        .await?;
    }

    load_preferences(user).await
}

struct IndexCandidate<'a> {
    owner: i64,
    file_id: i64,
    name: &'a str,
    original_name: Option<&'a str>,
    mime_type: Option<&'a str>,
    custom_metadata_text: &'a str,
    excerpt: &'a str,
}

async fn upsert_file_index(
    candidate: IndexCandidate<'_>,
    prefs: &AiPreferences,
) -> laravel::Result<(String, String, bool)> {
    let IndexCandidate {
        owner,
        file_id,
        name,
        original_name,
        mime_type,
        custom_metadata_text,
        excerpt,
    } = candidate;
    let combined_text = [
        name,
        original_name.unwrap_or(""),
        mime_type.unwrap_or(""),
        custom_metadata_text,
        excerpt,
    ]
    .into_iter()
    .map(str::trim)
    .filter(|s| !s.is_empty() && *s != "{}")
    .collect::<Vec<_>>()
    .join(" ");

    let keywords = ai_service::extract_keywords(name, original_name, mime_type, &combined_text);
    let computed = ai_service::compute_embedding(prefs, &combined_text).await;
    let dim = i32::try_from(computed.vector.len()).unwrap_or(0);
    let keywords_json = serde_json::to_string(&keywords)?;
    let embedding_json = serde_json::to_string(&computed.vector)?;

    db::query!(
        "INSERT INTO file_content_indexes (file_id, user_id, extracted_text, keywords, embedding, embedding_dim, provider, model_name, indexed_at)
         VALUES (
            {file_id},
            {owner},
            {combined_text},
            ARRAY(SELECT jsonb_array_elements_text(CAST({keywords_json} AS jsonb))),
            ARRAY(SELECT val::double precision FROM jsonb_array_elements_text(CAST({embedding_json} AS jsonb)) AS val),
            {dim},
            {computed.provider},
            {computed.model_name},
            clock_timestamp()
         )
         ON CONFLICT (file_id) DO UPDATE SET
            extracted_text = EXCLUDED.extracted_text,
            keywords = EXCLUDED.keywords,
            embedding = EXCLUDED.embedding,
            embedding_dim = EXCLUDED.embedding_dim,
            provider = EXCLUDED.provider,
            model_name = EXCLUDED.model_name,
            indexed_at = clock_timestamp()"
    )
    .insert()
    .await?;

    Ok((computed.provider, computed.model_name, computed.ollama_used))
}

async fn count_active_encrypted_files(user: &User) -> laravel::Result<usize> {
    let count = UploadTransfer::query()
        .filter(
            UploadTransfer::user_id.eq(user.id)
                & UploadTransfer::state.ne(UploadTransferState::Cancelled)
                & (UploadTransfer::protected_header.is_not_null() | UploadTransfer::protected_metadata.is_not_null()),
        )
        .count()
        .await?;
    Ok(usize::try_from(count).unwrap_or(0))
}

pub async fn index_files(user: &User, input: IndexFilesInput) -> laravel::Result<ReindexSummary> {
    let owner = identity::owner(user)?;
    let prefs = require_ai_opt_in(user).await?;
    let excerpt = sanitize_text_excerpt(input.text_excerpt.as_deref())?;
    identity::require_hosted_ai_or_consume_credit(owner, "ai_index").await?;

    if let Some(file_id) = input.file_id {
        if file_id <= 0 {
            return Err(laravel::abort_with(422, "Invalid file identifier."));
        }
        let row = db::query!(
            "SELECT f.id, f.name, o.original_name, o.mime_type, f.custom_metadata::text AS metadata_text,
                (f.deleted_at IS NOT NULL) AS trashed,
                (t.protected_header IS NOT NULL OR t.protected_metadata IS NOT NULL) AS is_protected
             FROM files f
             JOIN storage_objects o ON o.id = f.object_id AND o.user_id = f.user_id
             JOIN upload_transfers t ON t.id = o.id AND t.user_id = o.user_id
             WHERE f.user_id = {owner} AND f.id = {file_id}"
        )
        .select_one()
        .await?;

        let row = match row {
            Some(r) => r,
            None => {
                let is_protected_transfer = UploadTransfer::query()
                    .filter(
                        UploadTransfer::id.eq(file_id)
                            & UploadTransfer::user_id.eq(user.id)
                            & (UploadTransfer::protected_header.is_not_null()
                                | UploadTransfer::protected_metadata.is_not_null()),
                    )
                    .exists()
                    .await?;
                if is_protected_transfer {
                    return Err(laravel::abort_with(
                        403,
                        "Encrypted or protected files are excluded from AI indexing.",
                    ));
                }
                return Err(laravel::abort_with(404, "File unavailable."));
            }
        };

        if row.try_get::<bool>("trashed")? {
            return Err(laravel::abort_with(422, "Cannot index a trashed file."));
        }
        if row.try_get::<bool>("is_protected")? {
            return Err(laravel::abort_with(
                403,
                "Encrypted or protected files are excluded from AI indexing.",
            ));
        }

        let name: String = row.try_get("name")?;
        let original_name: Option<String> = row.try_get("original_name")?;
        let mime_type: Option<String> = row.try_get("mime_type")?;
        let metadata_text: String = row.try_get("metadata_text")?;
        let (provider_used, model_used, ollama_used) = upsert_file_index(
            IndexCandidate {
                owner,
                file_id,
                name: &name,
                original_name: original_name.as_deref(),
                mime_type: mime_type.as_deref(),
                custom_metadata_text: &metadata_text,
                excerpt: &excerpt,
            },
            &prefs,
        )
        .await?;

        return Ok(ReindexSummary {
            indexed_count: 1,
            skipped_encrypted: 0,
            provider_used,
            model_used,
            ollama_used,
            indexed_file_ids: vec![file_id.to_string()],
        });
    }

    let skipped_encrypted = count_active_encrypted_files(user).await?;
    let rows = db::query!(
        "SELECT f.id, f.name, o.original_name, o.mime_type, f.custom_metadata::text AS metadata_text
         FROM files f
         JOIN storage_objects o ON o.id = f.object_id AND o.user_id = f.user_id
         JOIN upload_transfers t ON t.id = o.id AND t.user_id = o.user_id
         WHERE f.user_id = {owner}
           AND f.deleted_at IS NULL
           AND t.protected_header IS NULL
           AND t.protected_metadata IS NULL
         ORDER BY f.updated_at DESC, f.id DESC
         LIMIT 200"
    )
    .select()
    .await?;

    let mut indexed_ids = Vec::with_capacity(rows.len());
    let mut provider_used = "local_lexical".to_owned();
    let mut model_used = "deterministic-v1".to_owned();
    let mut ollama_used = false;

    for row in rows {
        let fid: i64 = row.try_get("id")?;
        let name: String = row.try_get("name")?;
        let original_name: Option<String> = row.try_get("original_name")?;
        let mime_type: Option<String> = row.try_get("mime_type")?;
        let metadata_text: String = row.try_get("metadata_text")?;
        let (prov, model, used_ollama) = upsert_file_index(
            IndexCandidate {
                owner,
                file_id: fid,
                name: &name,
                original_name: original_name.as_deref(),
                mime_type: mime_type.as_deref(),
                custom_metadata_text: &metadata_text,
                excerpt: "",
            },
            &prefs,
        )
        .await?;
        provider_used = prov;
        model_used = model;
        ollama_used |= used_ollama;
        indexed_ids.push(fid.to_string());
    }

    Ok(ReindexSummary {
        indexed_count: indexed_ids.len(),
        skipped_encrypted,
        provider_used,
        model_used,
        ollama_used,
        indexed_file_ids: indexed_ids,
    })
}

pub async fn semantic_search(
    user: &User,
    raw_query: &str,
    limit: Option<i64>,
) -> laravel::Result<SemanticSearchResult> {
    let owner = identity::owner(user)?;
    let prefs = require_ai_opt_in(user).await?;
    let query = validate_search_query(raw_query)?;
    identity::require_hosted_ai_or_consume_credit(owner, "ai_semantic_search").await?;
    let take = usize::try_from(limit.unwrap_or(20).clamp(1, 50)).unwrap_or(20);

    let query_keywords: BTreeSet<String> = ai_service::extract_keywords(&query, None, None, "")
        .into_iter()
        .collect();
    let query_computed = ai_service::compute_embedding(&prefs, &query).await;
    let query_lexical = ai_service::lexical_embedding(&query);

    let rows = db::query!(
        "SELECT f.id, f.name, f.directory_id, f.custom_metadata::text AS metadata_text,
            o.original_name, o.mime_type, o.size_bytes,
            idx.extracted_text,
            COALESCE(to_jsonb(idx.keywords), '[]'::jsonb)::text AS keywords_json,
            COALESCE(to_jsonb(idx.embedding), '[]'::jsonb)::text AS embedding_json,
            idx.provider AS idx_provider
         FROM files f
         JOIN storage_objects o ON o.id = f.object_id AND o.user_id = f.user_id
         JOIN upload_transfers t ON t.id = o.id AND t.user_id = o.user_id
         LEFT JOIN file_content_indexes idx ON idx.file_id = f.id AND idx.user_id = f.user_id
         WHERE f.user_id = {owner}
           AND f.deleted_at IS NULL
           AND t.protected_header IS NULL
           AND t.protected_metadata IS NULL
         ORDER BY f.updated_at DESC, f.id DESC
         LIMIT 400"
    )
    .select()
    .await?;

    let mut hits = Vec::new();
    for row in rows {
        let file_id: i64 = row.try_get("id")?;
        let name: String = row.try_get("name")?;
        let original_name: Option<String> = row.try_get("original_name")?;
        let directory_id: Option<i64> = row.try_get("directory_id")?;
        let mime_type: Option<String> = row.try_get("mime_type")?;
        let size_bytes: i64 = row.try_get("size_bytes")?;
        let metadata_text: String = row.try_get("metadata_text")?;
        let extracted_text: Option<String> = row.try_get("extracted_text")?;
        let keywords: Vec<String> = serde_json::from_str(&row.try_get::<String>("keywords_json")?)?;
        let stored_vec: Vec<f64> = serde_json::from_str(&row.try_get::<String>("embedding_json")?)?;
        let idx_provider: Option<String> = row.try_get("idx_provider")?;

        let fallback_text = extracted_text.clone().unwrap_or_else(|| {
            format!(
                "{name} {} {} {metadata_text}",
                original_name.as_deref().unwrap_or(""),
                mime_type.as_deref().unwrap_or("")
            )
        });
        let doc_keywords = if keywords.is_empty() {
            ai_service::extract_keywords(&name, original_name.as_deref(), mime_type.as_deref(), &fallback_text)
        } else {
            keywords
        };

        let cos = if !stored_vec.is_empty() && stored_vec.len() == query_computed.vector.len() {
            ai_service::cosine_similarity(&query_computed.vector, &stored_vec)
        } else {
            ai_service::cosine_similarity(&query_lexical, &ai_service::lexical_embedding(&fallback_text))
        };

        let matched_keywords: Vec<String> = doc_keywords
            .iter()
            .filter(|k| query_keywords.contains(k.as_str()))
            .cloned()
            .collect();
        let kw_boost = if query_keywords.is_empty() {
            0.0
        } else {
            (matched_keywords.len() as f64 / query_keywords.len() as f64) * 0.25
        };
        let score = (cos.max(0.0) + kw_boost).min(1.0);

        if score >= 0.08 || !matched_keywords.is_empty() {
            hits.push(SemanticSearchHit {
                file_id: file_id.to_string(),
                name,
                original_name,
                directory_id: directory_id.map(|v| v.to_string()),
                mime_type,
                size_bytes,
                score: (score * 1000.0).round() / 1000.0,
                matched_keywords,
                provider: idx_provider.unwrap_or_else(|| "local_lexical".to_owned()),
            });
        }
    }

    hits.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.file_id.cmp(&b.file_id)));
    hits.truncate(take);

    Ok(SemanticSearchResult {
        query,
        provider_used: query_computed.provider,
        hits,
    })
}

pub async fn auto_tag_files(user: &User, input: AutoTagInput) -> laravel::Result<AutoTagResult> {
    let owner = identity::owner(user)?;
    let _prefs = require_ai_opt_in(user).await?;

    let mut filter_ids = Vec::new();
    for fid in &input.file_ids {
        if *fid <= 0 {
            return Err(laravel::abort_with(422, "Invalid file identifier."));
        }
        filter_ids.push(*fid);
    }
    if filter_ids.len() > 50 {
        return Err(laravel::abort_with(422, "At most 50 files can be auto-tagged at once."));
    }
    identity::require_hosted_ai_or_consume_credit(owner, "ai_auto_tag").await?;

    let mut skipped_encrypted = count_active_encrypted_files(user).await?;
    let rows = if filter_ids.is_empty() {
        db::query!(
            "SELECT f.id, f.name, o.original_name, o.mime_type, f.custom_metadata::text AS metadata_text,
                idx.extracted_text,
                COALESCE(to_jsonb(idx.keywords), '[]'::jsonb)::text AS keywords_json
             FROM files f
             JOIN storage_objects o ON o.id = f.object_id AND o.user_id = f.user_id
             JOIN upload_transfers t ON t.id = o.id AND t.user_id = o.user_id
             LEFT JOIN file_content_indexes idx ON idx.file_id = f.id AND idx.user_id = f.user_id
             WHERE f.user_id = {owner}
               AND f.deleted_at IS NULL
               AND t.protected_header IS NULL
               AND t.protected_metadata IS NULL
             ORDER BY f.updated_at DESC, f.id DESC
             LIMIT 50"
        )
        .select()
        .await?
    } else {
        let ids_json = serde_json::to_string(&filter_ids)?;
        let enc_in_selection = UploadTransfer::query()
            .filter(
                UploadTransfer::user_id.eq(user.id)
                    & UploadTransfer::id.is_in(filter_ids.iter().copied())
                    & (UploadTransfer::protected_header.is_not_null()
                        | UploadTransfer::protected_metadata.is_not_null()),
            )
            .count()
            .await?;
        skipped_encrypted = usize::try_from(enc_in_selection).unwrap_or(0);

        db::query!(
            "SELECT f.id, f.name, o.original_name, o.mime_type, f.custom_metadata::text AS metadata_text,
                idx.extracted_text,
                COALESCE(to_jsonb(idx.keywords), '[]'::jsonb)::text AS keywords_json
             FROM files f
             JOIN storage_objects o ON o.id = f.object_id AND o.user_id = f.user_id
             JOIN upload_transfers t ON t.id = o.id AND t.user_id = o.user_id
             LEFT JOIN file_content_indexes idx ON idx.file_id = f.id AND idx.user_id = f.user_id
             WHERE f.user_id = {owner}
               AND f.deleted_at IS NULL
               AND t.protected_header IS NULL
               AND t.protected_metadata IS NULL
               AND f.id IN (SELECT value::bigint FROM jsonb_array_elements_text(CAST({ids_json} AS jsonb)))
             ORDER BY f.id ASC"
        )
        .select()
        .await?
    };

    let mut suggestions = Vec::new();
    let mut tag_id_cache: BTreeMap<String, i64> = BTreeMap::new();
    if input.apply {
        let existing = DiscoveryTag::query()
            .filter(DiscoveryTag::user_id.eq(user.id))
            .get()
            .await?;
        for r in existing {
            tag_id_cache.insert(r.normalized_name, r.id);
        }
    }

    let mut applied_count = 0usize;
    for row in rows {
        let file_id: i64 = row.try_get("id")?;
        let name: String = row.try_get("name")?;
        let original_name: Option<String> = row.try_get("original_name")?;
        let mime_type: Option<String> = row.try_get("mime_type")?;
        let metadata_text: String = row.try_get("metadata_text")?;
        let extracted_text: Option<String> = row.try_get("extracted_text")?;
        let mut keywords: Vec<String> = serde_json::from_str(&row.try_get::<String>("keywords_json")?)?;
        if keywords.is_empty() {
            let excerpt = extracted_text.as_deref().unwrap_or(&metadata_text);
            keywords = ai_service::extract_keywords(&name, original_name.as_deref(), mime_type.as_deref(), excerpt);
        }

        let tag_pairs = ai_service::suggest_tags(&name, mime_type.as_deref(), &keywords);
        for (tag_name, confidence) in tag_pairs {
            let status = if input.apply { "applied" } else { "pending" };
            db::query!(
                "INSERT INTO file_ai_suggestions (user_id, file_id, kind, suggestion_value, confidence, status)
                 VALUES ({owner}, {file_id}, 'tag', {tag_name}, {confidence}, {status})
                 ON CONFLICT (user_id, file_id, kind, suggestion_value) DO UPDATE SET
                    confidence = EXCLUDED.confidence,
                    status = CASE WHEN EXCLUDED.status = 'applied' THEN 'applied' ELSE file_ai_suggestions.status END"
            )
            .insert()
            .await?;

            let mut was_applied = false;
            if input.apply {
                let norm_key = tag_name.to_ascii_lowercase();
                let tag_id = if let Some(&existing_id) = tag_id_cache.get(&norm_key) {
                    existing_id
                } else {
                    let created = create_tag(
                        user,
                        CreateTagInput {
                            name: tag_name.clone(),
                            parent_id: None,
                            category: Some("ai".to_owned()),
                            color: Some("violet".to_owned()),
                        },
                    )
                    .await?;
                    let parsed_id = created.id.parse::<i64>()?;
                    tag_id_cache.insert(norm_key, parsed_id);
                    parsed_id
                };
                let added = assign_tags(
                    user,
                    BulkTagInput {
                        tag_ids: vec![tag_id],
                        items: vec![TagTarget {
                            kind: "file".to_owned(),
                            id: file_id,
                        }],
                    },
                )
                .await?;
                if added > 0 {
                    applied_count += usize::try_from(added).unwrap_or(0);
                }
                was_applied = true;
            }

            suggestions.push(TagSuggestionItem {
                file_id: file_id.to_string(),
                file_name: name.clone(),
                tag: tag_name,
                confidence,
                applied: was_applied,
            });
        }
    }

    Ok(AutoTagResult {
        suggestions,
        applied_count,
        skipped_encrypted,
    })
}

pub async fn media_recommendations(user: &User, limit: Option<i64>) -> laravel::Result<MediaRecommendationsResult> {
    let owner = identity::owner(user)?;
    let _prefs = require_ai_opt_in(user).await?;
    let take = usize::try_from(limit.unwrap_or(10).clamp(1, 25)).unwrap_or(10);

    let rows = db::query!(
        "SELECT mt.id, mt.file_id, mt.title, mt.artist, mt.album, mt.genre,
            mt.favorite, mt.rating, mt.play_count, mt.completed_count, mt.skip_count,
            COALESCE((
                SELECT jsonb_agg(dt.name ORDER BY dt.name, dt.id)
                FROM discovery_tag_assignments dta
                JOIN discovery_tags dt ON dt.user_id = dta.user_id AND dt.id = dta.tag_id
                WHERE dta.user_id = mt.user_id AND dta.target_kind = 'track' AND dta.target_id = mt.id
            ), '[]'::jsonb)::text AS tags_json
         FROM media_tracks mt
         LEFT JOIN files f ON f.id = mt.file_id AND f.user_id = mt.user_id
         LEFT JOIN storage_objects o ON o.id = f.object_id AND o.user_id = f.user_id
         LEFT JOIN upload_transfers t ON t.id = o.id AND t.user_id = o.user_id
         WHERE mt.user_id = {owner}
           AND (mt.file_id IS NULL OR (f.deleted_at IS NULL AND t.protected_header IS NULL AND t.protected_metadata IS NULL))
         ORDER BY mt.id DESC
         LIMIT 300"
    )
    .select()
    .await?;

    struct TrackCandidate {
        id: i64,
        file_id: Option<i64>,
        title: String,
        artist: String,
        album: String,
        genre: String,
        favorite: bool,
        rating: Option<i16>,
        play_count: i64,
        completed_count: i64,
        skip_count: i64,
        tags: Vec<String>,
    }

    let mut tracks = Vec::with_capacity(rows.len());
    let mut genre_affinity: BTreeMap<String, f64> = BTreeMap::new();
    let mut artist_affinity: BTreeMap<String, f64> = BTreeMap::new();
    let mut tag_affinity: BTreeMap<String, f64> = BTreeMap::new();

    for row in rows {
        let tags: Vec<String> = serde_json::from_str(&row.try_get::<String>("tags_json")?)?;
        let candidate = TrackCandidate {
            id: row.try_get("id")?,
            file_id: row.try_get("file_id")?,
            title: row.try_get("title")?,
            artist: row.try_get("artist")?,
            album: row.try_get("album")?,
            genre: row.try_get("genre")?,
            favorite: row.try_get("favorite")?,
            rating: row.try_get("rating")?,
            play_count: row.try_get("play_count")?,
            completed_count: row.try_get("completed_count")?,
            skip_count: row.try_get("skip_count")?,
            tags,
        };

        let weight = (if candidate.favorite { 3.0 } else { 0.0 })
            + f64::from(candidate.rating.unwrap_or(0)) * 0.6
            + (candidate.completed_count as f64) * 0.4
            - (candidate.skip_count as f64) * 0.3;

        if weight > 0.0 {
            if !candidate.genre.trim().is_empty() {
                *genre_affinity
                    .entry(candidate.genre.trim().to_ascii_lowercase())
                    .or_insert(0.0) += weight;
            }
            if !candidate.artist.trim().is_empty() {
                *artist_affinity
                    .entry(candidate.artist.trim().to_ascii_lowercase())
                    .or_insert(0.0) += weight;
            }
            for tag in &candidate.tags {
                *tag_affinity.entry(tag.trim().to_ascii_lowercase()).or_insert(0.0) += weight;
            }
        }
        tracks.push(candidate);
    }

    let mut scored: Vec<MediaRecommendationItem> = tracks
        .into_iter()
        .map(|track| {
            let g_score = genre_affinity
                .get(&track.genre.trim().to_ascii_lowercase())
                .copied()
                .unwrap_or(0.0);
            let a_score = artist_affinity
                .get(&track.artist.trim().to_ascii_lowercase())
                .copied()
                .unwrap_or(0.0);
            let t_score: f64 = track
                .tags
                .iter()
                .map(|t| tag_affinity.get(&t.trim().to_ascii_lowercase()).copied().unwrap_or(0.0))
                .sum();

            let novelty_bonus = if track.play_count == 0 {
                0.32
            } else if track.play_count <= 2 {
                0.16
            } else {
                0.0
            };
            let favorite_bonus = if track.favorite { 0.20 } else { 0.0 };
            let rating_bonus = f64::from(track.rating.unwrap_or(0)) * 0.07;
            let affinity_score = ((g_score + a_score * 0.8 + t_score * 0.7) / 10.0).min(0.42);
            let skip_penalty = ((track.skip_count as f64) * 0.08).min(0.4);
            let raw_score = (0.15 + affinity_score + novelty_bonus + favorite_bonus + rating_bonus - skip_penalty)
                .clamp(0.05, 0.99);

            let reason = if affinity_score >= 0.25 && track.play_count <= 2 {
                "Matches your favorite genres/artists and has low play count"
            } else if track.favorite {
                "Favorite track in your personal library"
            } else if a_score > 0.0 {
                "Same artist as your top-rated tracks"
            } else {
                "Fresh discovery in your media library"
            };

            MediaRecommendationItem {
                track_id: track.id.to_string(),
                file_id: track.file_id.map(|v| v.to_string()),
                title: track.title,
                artist: track.artist,
                album: track.album,
                genre: track.genre,
                score: (raw_score * 1000.0).round() / 1000.0,
                reason: reason.to_owned(),
                tags: track.tags,
            }
        })
        .collect();

    scored.sort_by(|a, b| b.score.total_cmp(&a.score).then_with(|| a.track_id.cmp(&b.track_id)));
    scored.truncate(take);

    Ok(MediaRecommendationsResult { items: scored })
}

async fn compute_org_plan(
    user: &User,
    owner: i64,
    filter_file_ids: Option<&[i64]>,
) -> laravel::Result<(Vec<SmartOrgPlanItem>, usize)> {
    let skipped_encrypted = count_active_encrypted_files(user).await?;
    let rows = db::query!(
        "SELECT f.id, f.name, f.directory_id, o.mime_type, f.custom_metadata::text AS metadata_text,
            COALESCE(to_jsonb(idx.keywords), '[]'::jsonb)::text AS keywords_json
         FROM files f
         JOIN storage_objects o ON o.id = f.object_id AND o.user_id = f.user_id
         JOIN upload_transfers t ON t.id = o.id AND t.user_id = o.user_id
         LEFT JOIN file_content_indexes idx ON idx.file_id = f.id AND idx.user_id = f.user_id
         WHERE f.user_id = {owner}
           AND f.deleted_at IS NULL
           AND f.directory_id IS NULL
           AND t.protected_header IS NULL
           AND t.protected_metadata IS NULL
         ORDER BY f.id ASC
         LIMIT 100"
    )
    .select()
    .await?;

    let filter_set: Option<BTreeSet<i64>> = filter_file_ids.and_then(|ids| {
        if ids.is_empty() {
            None
        } else {
            Some(ids.iter().copied().collect())
        }
    });

    let mut items = Vec::new();
    for row in rows {
        let file_id: i64 = row.try_get("id")?;
        if let Some(ref allow) = filter_set
            && !allow.contains(&file_id)
        {
            continue;
        }
        let name: String = row.try_get("name")?;
        let current_directory_id: Option<i64> = row.try_get("directory_id")?;
        let mime_type: Option<String> = row.try_get("mime_type")?;
        let metadata_text: String = row.try_get("metadata_text")?;
        let mut keywords: Vec<String> = serde_json::from_str(&row.try_get::<String>("keywords_json")?)?;
        if keywords.is_empty() {
            keywords = ai_service::extract_keywords(&name, None, mime_type.as_deref(), &metadata_text);
        }

        if let Some((target_folder, confidence, reason)) =
            ai_service::suggest_folder(&name, mime_type.as_deref(), &keywords)
        {
            items.push(SmartOrgPlanItem {
                file_id: file_id.to_string(),
                file_name: name,
                current_directory_id: current_directory_id.map(|v| v.to_string()),
                target_folder,
                confidence,
                reason,
            });
        }
    }

    Ok((items, skipped_encrypted))
}

pub async fn smart_organization_plan(user: &User) -> laravel::Result<SmartOrganizationPlanResult> {
    let owner = identity::owner(user)?;
    let _prefs = require_ai_opt_in(user).await?;
    let (items, skipped_encrypted) = compute_org_plan(user, owner, None).await?;

    for item in &items {
        let fid = item.file_id.parse::<i64>()?;
        db::query!(
            "INSERT INTO file_ai_suggestions (user_id, file_id, kind, suggestion_value, confidence, status)
             VALUES ({owner}, {fid}, 'folder', {item.target_folder}, {item.confidence}, 'pending')
             ON CONFLICT (user_id, file_id, kind, suggestion_value) DO UPDATE SET
                confidence = EXCLUDED.confidence"
        )
        .insert()
        .await?;
    }

    Ok(SmartOrganizationPlanResult {
        items,
        skipped_encrypted,
    })
}

pub async fn apply_smart_organization(user: &User, file_ids: Vec<i64>) -> laravel::Result<SmartOrgApplyResult> {
    let owner = identity::owner(user)?;
    let _prefs = require_ai_opt_in(user).await?;
    for &fid in &file_ids {
        if fid <= 0 {
            return Err(laravel::abort_with(422, "Invalid file identifier."));
        }
    }
    identity::require_hosted_ai_or_consume_credit(owner, "ai_smart_org").await?;

    let (items, skipped_encrypted) = compute_org_plan(user, owner, Some(&file_ids)).await?;
    if items.is_empty() {
        return Ok(SmartOrgApplyResult {
            moved_count: 0,
            created_folders: Vec::new(),
            skipped_encrypted,
        });
    }

    let mut folder_groups: BTreeMap<String, Vec<i64>> = BTreeMap::new();
    for item in &items {
        let fid = item.file_id.parse::<i64>()?;
        folder_groups.entry(item.target_folder.clone()).or_default().push(fid);
    }

    let mut created_folders = Vec::new();
    let mut moved_count = 0usize;

    for (folder_name, fids) in folder_groups {
        let existing_id = db::query!(
            "SELECT id FROM directories
             WHERE user_id = {owner}
               AND parent_id IS NULL
               AND deleted_at IS NULL
               AND lower(name) = lower({folder_name})
             LIMIT 1"
        )
        .scalar::<i64>()
        .await?;

        let dir_id = match existing_id {
            Some(id) => id,
            None => {
                let id = create_directory(user, None, &folder_name).await?;
                created_folders.push(folder_name.clone());
                id
            }
        };

        let bulk_items: Vec<BulkItem> = fids
            .iter()
            .map(|&id| BulkItem {
                kind: ItemKind::File,
                id,
            })
            .collect();
        let moved = bulk_edit(user, &bulk_items, BulkAction::Move(Some(dir_id))).await?;
        moved_count += moved.len();

        for fid in fids {
            db::query!(
                "INSERT INTO file_ai_suggestions (user_id, file_id, kind, suggestion_value, confidence, status)
                 VALUES ({owner}, {fid}, 'folder', {folder_name}, 0.9, 'applied')
                 ON CONFLICT (user_id, file_id, kind, suggestion_value) DO UPDATE SET
                    status = 'applied'"
            )
            .insert()
            .await?;
        }
    }

    Ok(SmartOrgApplyResult {
        moved_count,
        created_folders,
        skipped_encrypted,
    })
}

pub async fn synthesize_tts(user: &User, input: TtsInput) -> laravel::Result<TtsSynthesisOutput> {
    let owner = identity::owner(user)?;
    let (text, voice, rate) = validate_tts_input(input)?;
    identity::require_hosted_ai_or_consume_credit(owner, "ai_tts").await?;

    let now_epoch = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let minute_bucket = now_epoch / 60;
    let rl_key = format!("roxi:v1:u{owner}:tts_rl:{minute_bucket}");
    let current = cache::get::<u32>(&rl_key).await.ok().flatten().unwrap_or(0);
    if current >= TTS_RATE_LIMIT_PER_MINUTE {
        return Err(laravel::abort_with(
            429,
            "Text-to-speech rate limit exceeded. Please wait before trying again.",
        ));
    }
    let _ = cache::put(&rl_key, &(current + 1), 65.seconds()).await;

    let wav_bytes = ai_service::synthesize_wav_pcm(&text, &voice, rate);
    let data_bytes = wav_bytes.len().saturating_sub(44);
    let duration_ms = ((data_bytes as u64) * 1000) / (16_000 * 2);

    Ok(TtsSynthesisOutput {
        metadata: TtsMetadata {
            format: "audio/wav".to_owned(),
            voice,
            rate,
            sample_rate_hz: 16_000,
            byte_length: wav_bytes.len(),
            duration_ms,
        },
        wav_bytes,
    })
}
