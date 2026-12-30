use std::collections::{HashMap, HashSet};

use roxifile_core::music::taste_fingerprint;
use serde::{Deserialize, Serialize};

use crate::catalog::MobileCatalog;
use crate::error::{MobileCoreError, MobileResult};

const SEVEN_DAYS_SECS: i64 = 7 * 86_400;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecommendedTrack {
    pub item_id: String,
    pub name: String,
    pub artist: Option<String>,
    pub score_bp: i64,
    pub reason_code: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnDeviceMix {
    pub id: String,
    pub kind: String,
    pub title_en: String,
    pub title_fa: String,
    pub subtitle_en: String,
    pub subtitle_fa: String,
    pub tracks: Vec<RecommendedTrack>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PseudonymousTasteSignal {
    pub fingerprint_hex: String,
    pub play_weight: u32,
    pub completion_ratio_bp: u16,
}

pub(crate) fn time_bucket(hour_of_day: u8) -> usize {
    match hour_of_day {
        5..=11 => 0,  // morning
        12..=16 => 1, // afternoon
        17..=21 => 2, // evening
        _ => 3,       // night
    }
}

fn time_bucket_meta(bucket: usize) -> (&'static str, &'static str, &'static str, &'static str) {
    match bucket {
        0 => (
            "Morning Energy",
            "انرژی صبحگاهی",
            "Tracks you finish in the morning (on-device, 0 server bytes).",
            "آهنگ‌هایی که صبح‌ها تا پایان گوش می‌دهید (کاملاً محلی).",
        ),
        1 => (
            "Afternoon Focus",
            "تمرکز بعدازظهر",
            "Steady picks tuned for midday listening (on-device).",
            "پیشنهادهای متعادل برای گوش‌دادن در نیم‌روز (محلی).",
        ),
        2 => (
            "Evening Unwind",
            "آرامش عصرگاهی",
            "Evening favorites computed locally on your device.",
            "منتخب‌های عصرگاهی محاسبه‌شده روی دستگاه شما.",
        ),
        _ => (
            "Late Night Drift",
            "شب‌های آرام",
            "Late-night picks with zero data leaving your device.",
            "پیشنهادهای شبانه بدون ارسال هیچ داده‌ای به سرور.",
        ),
    }
}

pub fn compute_on_device_mixes(
    catalog: &MobileCatalog,
    current_hour: u8,
    now_unix: i64,
    limit_per_mix: usize,
) -> MobileResult<Vec<OnDeviceMix>> {
    if current_hour > 23 {
        return Err(MobileCoreError::InvalidInput(
            "current_hour must be between 0 and 23".to_owned(),
        ));
    }
    let limit = limit_per_mix.clamp(1, 50);
    let audio_items = catalog.list_non_protected_audio_items()?;
    if audio_items.is_empty() {
        return Ok(Vec::new());
    }

    let stats_map = catalog.load_audio_listening_stats()?;
    let tags_by_item = catalog.audio_tags()?;
    let mut artist_affinity: HashMap<String, f64> = HashMap::new();
    let mut tag_affinity: HashMap<String, f64> = HashMap::new();

    for item in &audio_items {
        let tags = tags_by_item.get(&item.id).map(Vec::as_slice).unwrap_or_default();
        let st = stats_map.get(&item.id);
        let completed = st.map_or(0, |s| s.completed_count);
        let early_skips = st.map_or(0, |s| s.early_skip_count);
        let weight = (if item.favorite { 3.0 } else { 0.0 })
            + f64::from(item.rating.unwrap_or(0)) * 0.7
            + (completed as f64) * 0.8
            - (early_skips as f64) * 0.9;
        if weight > 0.0 {
            if let Some(artist) = item.artist.as_deref().map(str::trim).filter(|a| !a.is_empty()) {
                *artist_affinity.entry(artist.to_ascii_lowercase()).or_insert(0.0) += weight;
            }
            for tag in tags {
                let norm = tag.trim().to_ascii_lowercase();
                if !norm.is_empty() {
                    *tag_affinity.entry(norm).or_insert(0.0) += weight;
                }
            }
        }
    }

    let bucket = time_bucket(current_hour);
    let mut roxi_scored = Vec::with_capacity(audio_items.len());
    let mut tod_scored = Vec::with_capacity(audio_items.len());
    let mut forgotten_scored = Vec::new();

    for item in &audio_items {
        let st = stats_map.get(&item.id);
        let completed = st.map_or(0, |s| s.completed_count);
        let early_skips = st.map_or(0, |s| s.early_skip_count);
        let last_played = st.and_then(|s| s.last_played_at_unix);
        let plays = item.play_count.max(completed);
        let denom = plays.saturating_add(early_skips).max(1) as f64;
        let completion_ratio = (completed as f64 / denom).clamp(0.0, 1.0);
        let skip_ratio = (early_skips as f64 / denom).clamp(0.0, 1.0);

        let a_aff = item
            .artist
            .as_deref()
            .map(|a| {
                artist_affinity
                    .get(&a.trim().to_ascii_lowercase())
                    .copied()
                    .unwrap_or(0.0)
            })
            .unwrap_or(0.0);
        let t_aff: f64 = tags_by_item
            .get(&item.id)
            .map(|tags| {
                tags.iter()
                    .map(|t| tag_affinity.get(&t.trim().to_ascii_lowercase()).copied().unwrap_or(0.0))
                    .sum()
            })
            .unwrap_or(0.0);

        let base_score = (if item.favorite { 3.0 } else { 0.0 })
            + f64::from(item.rating.unwrap_or(0)) * 0.7
            + completion_ratio * 2.0
            + (1.0 + plays as f64).ln() * 0.5
            - skip_ratio * 1.2
            + a_aff * 0.3
            + t_aff * 0.2;
        let base_bp = (base_score * 100.0).round() as i64;
        let reason = if item.favorite {
            "favorite"
        } else if completion_ratio >= 0.85 {
            "high_completion"
        } else if skip_ratio > 0.3 {
            "penalized_early_skip"
        } else if a_aff > 0.0 || t_aff > 0.0 {
            "affinity_match"
        } else {
            "library_pick"
        };
        roxi_scored.push(RecommendedTrack {
            item_id: item.id.clone(),
            name: item.name.clone(),
            artist: item.artist.clone(),
            score_bp: base_bp,
            reason_code: reason.to_owned(),
        });

        let bucket_hits = st.map_or(0, |s| s.hour_completed_counts[bucket]);
        let tod_score = (bucket_hits as f64) * 2.5 + a_aff * 0.25 + t_aff * 0.25 + base_score * 0.4;
        tod_scored.push(RecommendedTrack {
            item_id: item.id.clone(),
            name: item.name.clone(),
            artist: item.artist.clone(),
            score_bp: (tod_score * 100.0).round() as i64,
            reason_code: if bucket_hits > 0 {
                "time_bucket_match".to_owned()
            } else {
                "affinity_match".to_owned()
            },
        });

        let qualifies_forgotten = item.favorite || item.rating.is_some_and(|r| r >= 4) || completed >= 2;
        let is_stale = last_played.is_none_or(|ts| ts <= now_unix.saturating_sub(SEVEN_DAYS_SECS));
        if qualifies_forgotten && is_stale {
            forgotten_scored.push((
                base_bp,
                last_played.unwrap_or(0),
                RecommendedTrack {
                    item_id: item.id.clone(),
                    name: item.name.clone(),
                    artist: item.artist.clone(),
                    score_bp: base_bp,
                    reason_code: "forgotten_favorite".to_owned(),
                },
            ));
        }
    }

    roxi_scored.sort_by(|a, b| b.score_bp.cmp(&a.score_bp).then_with(|| a.item_id.cmp(&b.item_id)));
    roxi_scored.truncate(limit);

    tod_scored.sort_by(|a, b| b.score_bp.cmp(&a.score_bp).then_with(|| a.item_id.cmp(&b.item_id)));
    tod_scored.truncate(limit);

    forgotten_scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let forgotten_tracks: Vec<RecommendedTrack> = forgotten_scored.into_iter().take(limit).map(|(_, _, t)| t).collect();

    let (tod_en, tod_fa, tod_sub_en, tod_sub_fa) = time_bucket_meta(bucket);
    let mut mixes = vec![
        OnDeviceMix {
            id: "roxi_mix".to_owned(),
            kind: "roxi_mix".to_owned(),
            title_en: "Roxi Mix".to_owned(),
            title_fa: "میکس راکسی".to_owned(),
            subtitle_en: "Personalized from local favorites, ratings, completions & skips (0 server bytes).".to_owned(),
            subtitle_fa: "شخصی‌سازی‌شده از روی علاقه‌مندی‌ها، امتیازها، پخش کامل و ردکردن‌های محلی (۰ بایت سرور).".to_owned(),
            tracks: roxi_scored,
        },
        OnDeviceMix {
            id: format!("time_of_day_{bucket}"),
            kind: "time_of_day".to_owned(),
            title_en: tod_en.to_owned(),
            title_fa: tod_fa.to_owned(),
            subtitle_en: tod_sub_en.to_owned(),
            subtitle_fa: tod_sub_fa.to_owned(),
            tracks: tod_scored,
        },
    ];
    if !forgotten_tracks.is_empty() {
        mixes.push(OnDeviceMix {
            id: "forgotten_favorites".to_owned(),
            kind: "forgotten_favorites".to_owned(),
            title_en: "Forgotten Favorites".to_owned(),
            title_fa: "محبوب‌های فراموش‌شده".to_owned(),
            subtitle_en: "High-affinity tracks not played in the last 7 days (on-device).".to_owned(),
            subtitle_fa: "آهنگ‌های محبوبی که در ۷ روز اخیر پخش نشده‌اند (محلی).".to_owned(),
            tracks: forgotten_tracks,
        });
    }

    Ok(mixes)
}

pub fn build_pseudonymous_taste_signals(
    catalog: &MobileCatalog,
    max_signals: usize,
) -> MobileResult<Vec<PseudonymousTasteSignal>> {
    let cap = max_signals.clamp(1, 50);
    let stats = catalog.load_audio_listening_stats()?;
    let tags = catalog.audio_tags()?;
    let mut aggregated: HashMap<String, (u64, u64)> = HashMap::new();
    for item in catalog.list_non_protected_audio_items()? {
        let completed = stats.get(&item.id).map_or(0, |s| s.completed_count);
        let plays = item.play_count.max(completed);
        if plays == 0 {
            continue;
        }

        // Free-form tags can be personal notes. Only recognize music genres for cloud matching.
        let genres = tags
            .get(&item.id)
            .into_iter()
            .flatten()
            .map(|t| t.to_lowercase())
            .filter(|t| {
                matches!(
                    t.as_str(),
                    "ambient"
                        | "blues"
                        | "classical"
                        | "country"
                        | "dance"
                        | "electronic"
                        | "folk"
                        | "hip hop"
                        | "hip-hop"
                        | "house"
                        | "indie"
                        | "jazz"
                        | "metal"
                        | "pop"
                        | "punk"
                        | "rap"
                        | "reggae"
                        | "rock"
                        | "soul"
                        | "techno"
                        | "traditional"
                        | "پاپ"
                        | "راک"
                        | "رپ"
                        | "سنتی"
                        | "کلاسیک"
                        | "الکترونیک"
                        | "جاز"
                )
            });
        let artist = item.artist.as_deref().map(str::trim).filter(|a| {
            !a.is_empty()
                && a.len() <= 120
                && a.chars().any(char::is_alphabetic)
                && !a.chars().any(|c| c.is_control() || matches!(c, '@' | '/' | '\\' | ':'))
                && !a.to_lowercase().ends_with(".roxif")
                && a.chars().filter(char::is_ascii_digit).count() < 7
        });
        let keys: HashSet<_> = genres
            .map(|g| taste_fingerprint(&g))
            .chain(artist.map(taste_fingerprint))
            .collect();
        for key in keys {
            let entry = aggregated.entry(key).or_default();
            entry.0 = entry.0.saturating_add(plays);
            entry.1 = entry.1.saturating_add(completed);
        }
    }

    let mut out: Vec<_> = aggregated
        .into_iter()
        .map(|(fingerprint_hex, (plays, completed))| {
            let ratio = u128::from(completed.min(plays)) * 10_000 / u128::from(plays);
            PseudonymousTasteSignal {
                fingerprint_hex,
                play_weight: plays.min(10_000) as u32,
                completion_ratio_bp: ratio as u16,
            }
        })
        .collect();
    out.sort_by(|a, b| {
        b.play_weight
            .cmp(&a.play_weight)
            .then_with(|| a.fingerprint_hex.cmp(&b.fingerprint_hex))
    });
    out.truncate(cap);
    Ok(out)
}
