//! Public discovery is independent of permission to use listening history.
use std::collections::{BTreeMap, HashMap, HashSet};

use crate::domains::identity::{self, PURPOSE_MUSIC_TASTE_INSIGHTS};
use crate::domains::media::actions::playlists::map_playlist_summary;
use crate::domains::media::dto::recommendations::{
    ClientTasteSignalInput, CuratorPlaylistRecommendation, MobileRecommendationsResponse, MobileTasteStatus,
    TasteClusterRecommendation,
};
use crate::models::User;
use laravel::db;
use roxifile_core::music::taste_fingerprint;

pub async fn get_three_layer_recommendations(
    user: &User,
    limit: Option<i64>,
) -> laravel::Result<MobileRecommendationsResponse> {
    let owner = identity::owner(user)?;
    let take = limit.unwrap_or(12).clamp(1, 30) as usize;
    let purpose = PURPOSE_MUSIC_TASTE_INSIGHTS;
    let version = identity::current_policy_version(purpose);
    let consent = db::query!(
        "SELECT id FROM consent_records
         WHERE user_id = {owner} AND purpose_key = {purpose} AND policy_version = {version} AND state = 'granted'"
    )
    .scalar::<i64>()
    .await?;
    let mut interests = HashSet::new();
    let mut related = HashMap::new();
    if let Some(consent_id) = consent {
        let rows = db::query!("SELECT fingerprint_hex FROM mobile_music_taste_signals WHERE consent_id = {consent_id}")
            .select()
            .await?;
        for row in rows {
            interests.insert(row.try_get::<String>("fingerprint_hex")?);
        }
        if !interests.is_empty() {
            related = related_interests(consent_id, version).await?;
        }
    }

    let mut clusters = BTreeMap::new();
    let mut curator_playlists = public_playlists().await?;
    for entry in &mut curator_playlists {
        let playlist = &entry.playlist;
        let mut matched = HashSet::new();
        let words = playlist
            .name
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| w.chars().count() >= 3);
        for label in playlist.tags.iter().map(String::as_str).chain(words) {
            if interests.is_empty() {
                break;
            }
            let key = taste_fingerprint(label);
            if !matched.insert(key.clone()) {
                continue;
            }
            if interests.contains(&key) {
                entry.match_score += 50;
                entry.matched_tags.push(label.to_owned());
            } else if let Some(count) = related.get(&key) {
                entry.match_score += 25;
                // Only return a label already present on a public playlist.
                clusters.entry(key).or_insert_with(|| TasteClusterRecommendation {
                    label: label.to_owned(),
                    contributor_count: *count,
                });
            }
        }
    }
    curator_playlists.sort_by_key(|item| std::cmp::Reverse(item.match_score));
    curator_playlists.truncate(take);
    let mut collaborative_clusters: Vec<_> = clusters.into_values().collect();
    collaborative_clusters.sort_by_key(|item| std::cmp::Reverse(item.contributor_count));
    collaborative_clusters.truncate(take);

    Ok(MobileRecommendationsResponse {
        taste_consent_granted: consent.is_some(),
        taste_signal_count: interests.len() as i64,
        collaborative_clusters,
        curator_playlists,
        privacy_notice: if consent.is_some() {
            "Music taste matching uses opt-in fingerprints. Withdraw to clear your personal signals."
        } else {
            "Music taste sharing is off. Local mixes and public playlists remain available."
        }
        .to_owned(),
    })
}

async fn related_interests(consent_id: i64, version: i32) -> laravel::Result<HashMap<String, i32>> {
    let purpose = PURPOSE_MUSIC_TASTE_INSIGHTS;
    // One active consent per account. Multiple matching interests cannot multiply its vote.
    let rows = db::query!(
        "WITH peers AS (
            SELECT DISTINCT other.consent_id
            FROM mobile_music_taste_signals mine
            JOIN mobile_music_taste_signals other ON other.fingerprint_hex = mine.fingerprint_hex
            JOIN consent_records c ON c.id = other.consent_id
            JOIN users u ON u.id = c.user_id AND u.suspended_at IS NULL
            WHERE mine.consent_id = {consent_id} AND other.consent_id <> mine.consent_id
              AND c.purpose_key = {purpose} AND c.policy_version = {version} AND c.state = 'granted'
        )
        SELECT s.fingerprint_hex, count(*)::integer AS contributors
        FROM peers JOIN mobile_music_taste_signals s ON s.consent_id = peers.consent_id
        WHERE NOT EXISTS (SELECT 1 FROM mobile_music_taste_signals m
                          WHERE m.consent_id = {consent_id} AND m.fingerprint_hex = s.fingerprint_hex)
        GROUP BY s.fingerprint_hex HAVING count(*) >= 3
        ORDER BY contributors DESC, sum(least(s.play_weight, 20) * (10000 + s.completion_ratio_bp)) DESC,
                 s.fingerprint_hex
        LIMIT 100"
    )
    .select()
    .await?;
    let mut related = HashMap::new();
    for row in rows {
        related.insert(row.try_get("fingerprint_hex")?, row.try_get("contributors")?);
    }
    Ok(related)
}

async fn public_playlists() -> laravel::Result<Vec<CuratorPlaylistRecommendation>> {
    let rows = db::query!(
        "SELECT p.id, p.owner_id, NULL::bigint AS folder_id, p.name, p.description, p.kind, NULL::bigint AS cover_file_id,
            p.visibility, p.collaborative, p.allow_guest_playback, p.allow_contributor_copy, p.encrypted, p.subscriber_only,
            u.name AS curator_name,
            (SELECT count(*) FROM media_playlist_follows f WHERE f.playlist_id = p.id) AS follower_count,
            (SELECT count(*) FROM media_playlist_likes l WHERE l.playlist_id = p.id) AS like_count,
            (SELECT count(*) FROM media_playlist_tracks pt WHERE pt.playlist_id = p.id) AS track_count,
            (SELECT count(*) FROM media_playlist_tracks pt WHERE pt.playlist_id = p.id
                AND pt.copy_authorized AND p.allow_contributor_copy) AS copy_authorized_tracks,
            COALESCE((
                SELECT jsonb_agg(dt.name ORDER BY dt.name, dt.id)
                FROM discovery_tag_assignments dta
                JOIN discovery_tags dt ON dt.user_id = dta.user_id AND dt.id = dta.tag_id
                WHERE dta.user_id = p.owner_id AND dta.target_kind = 'playlist' AND dta.target_id = p.id
            ), '[]'::jsonb)::text AS tags
         FROM media_playlists p
         JOIN users u ON u.id = p.owner_id AND u.suspended_at IS NULL AND u.email_verified_at IS NOT NULL
         WHERE p.visibility = 'public' AND p.encrypted = false
           AND NOT EXISTS (
               SELECT 1 FROM media_playlist_tracks pt
               JOIN media_tracks t ON t.id = pt.track_id
               LEFT JOIN files f ON f.id = t.file_id AND f.user_id = t.user_id
               LEFT JOIN storage_objects o ON o.id = f.object_id AND o.user_id = f.user_id
               LEFT JOIN upload_transfers ut ON ut.id = o.id AND ut.user_id = o.user_id
               WHERE pt.playlist_id = p.id AND (
                   t.source_kind = 'protected' OR lower(t.title) LIKE '%.roxif'
                   OR lower(t.mime_type) LIKE 'application/x-roxifile-encrypted%'
                   OR ut.protected_header IS NOT NULL OR ut.protected_metadata IS NOT NULL
                   OR lower(o.mime_type) LIKE 'application/x-roxifile-encrypted%' OR lower(f.name) LIKE '%.roxif'
                   OR (t.file_id IS NOT NULL AND (f.id IS NULL OR f.deleted_at IS NOT NULL))
               )
           )
         ORDER BY follower_count DESC, like_count DESC, p.id DESC
         LIMIT 50"
    ).select().await?;
    rows.iter()
        .map(|row| {
            let playlist = map_playlist_summary(row)?;
            let copy_authorized_tracks: i64 = row.try_get("copy_authorized_tracks")?;
            Ok(CuratorPlaylistRecommendation {
                match_score: playlist.follower_count * 10 + playlist.like_count * 5 + copy_authorized_tracks.min(10),
                playlist,
                curator_name: row.try_get("curator_name")?,
                matched_tags: Vec::new(),
                copy_authorized_tracks,
            })
        })
        .collect()
}

pub async fn submit_mobile_taste_signals(
    user: &User,
    signals: Vec<ClientTasteSignalInput>,
) -> laravel::Result<MobileTasteStatus> {
    let owner = identity::owner(user)?;
    if signals.is_empty() || signals.len() > 50 {
        return Err(laravel::abort_with(422, "Provide between 1 and 50 taste signals."));
    }
    let mut seen = HashSet::new();
    for signal in &signals {
        let key = &signal.fingerprint_hex;
        if key.len() != 64
            || !key.bytes().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
            || !seen.insert(key)
            || !(1..=10_000).contains(&signal.play_weight)
            || !(0..=10_000).contains(&signal.completion_ratio_bp)
        {
            return Err(laravel::abort_with(422, "Invalid or duplicate taste signal."));
        }
    }

    db::transaction(async |_| {
        let consent_id = identity::lock_music_taste_consent(owner).await?;
        db::query!("DELETE FROM mobile_music_taste_signals WHERE consent_id = {consent_id}")
            .delete()
            .await?;
        for signal in &signals {
            let key = &signal.fingerprint_hex;
            let weight = signal.play_weight;
            let completion = signal.completion_ratio_bp;
            db::query!(
                "INSERT INTO mobile_music_taste_signals (consent_id, fingerprint_hex, play_weight, completion_ratio_bp)
                 VALUES ({consent_id}, {key}, {weight}, {completion})"
            )
            .insert()
            .await?;
        }
        Ok(MobileTasteStatus {
            consent_granted: true,
            signal_count: signals.len(),
        })
    })
    .await
}

pub async fn withdraw_mobile_taste_signals(user: &User) -> laravel::Result<MobileTasteStatus> {
    identity::withdraw_music_taste_signals(user).await?;
    Ok(MobileTasteStatus {
        consent_granted: false,
        signal_count: 0,
    })
}
