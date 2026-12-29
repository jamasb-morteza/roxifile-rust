use serde::{Deserialize, Serialize};

pub const MAX_FUN_FACTS: usize = 12;
pub const MAX_FUN_FACT_CHARS: usize = 320;
pub const MAX_CREDITS: usize = 20;
pub const MAX_CREDIT_ROLE_CHARS: usize = 48;
pub const MAX_CREDIT_NAME_CHARS: usize = 100;
pub const MAX_HEADLINE_CHARS: usize = 200;
pub const MAX_STORY_BYTES: usize = 16_384;
pub const MAX_BIO_BYTES: usize = 8_192;
pub const MAX_LYRICS_BYTES: usize = 32_768;
pub const MAX_COMMENT_BYTES: usize = 2_000;
pub const MAX_TIMESTAMP_SECONDS: i32 = 86_400;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TrackCreditItem {
    pub role: String,
    pub name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TrackDossierSummary {
    pub track_id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub genre: String,
    pub duration_seconds: i32,
    pub cover_file_id: Option<String>,
    pub is_owner: bool,
    pub can_play: bool,
    pub author_name: String,
    pub is_public_showcase: bool,
    pub headline: String,
    pub story: String,
    pub artist_bio: String,
    pub fun_facts: Vec<String>,
    pub credits: Vec<TrackCreditItem>,
    pub release_year: Option<i16>,
    pub mood: String,
    pub instruments: String,
    pub lyrics: String,
    pub lyrics_format: String,
    pub has_lyrics: bool,
    pub like_count: i64,
    pub rating_average: Option<f64>,
    pub rating_count: i64,
    pub actor_liked: bool,
    pub actor_rating: Option<i16>,
    pub comment_count: i64,
    pub published_at_unix: Option<String>,
    pub updated_at_unix: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TrackCommentSummary {
    pub id: String,
    pub track_id: String,
    pub author_name: String,
    pub is_author: bool,
    pub can_delete: bool,
    pub body: String,
    pub timestamp_seconds: Option<i32>,
    pub created_at_unix: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TrackDossierDetailResponse {
    pub dossier: TrackDossierSummary,
    pub comments: Vec<TrackCommentSummary>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct ShowcaseListQuery {
    pub q: Option<String>,
    pub genre: Option<String>,
    pub mood: Option<String>,
    pub sort: Option<String>,
    pub page: Option<i64>,
    pub per_page: Option<i64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ShowcaseListResponse {
    pub data: Vec<TrackDossierSummary>,
    pub total: i64,
    pub page: i64,
    pub per_page: i64,
    pub has_more: bool,
    pub genres: Vec<String>,
    pub moods: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct UpsertTrackDossierInput {
    pub is_public_showcase: bool,
    pub headline: String,
    pub story: String,
    pub artist_bio: String,
    pub fun_facts: Vec<String>,
    pub credits: Vec<TrackCreditItem>,
    pub release_year: Option<i16>,
    pub mood: String,
    pub instruments: String,
    pub lyrics: String,
    pub lyrics_format: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TrackDossierDraftResponse {
    pub source: String,
    pub headline: String,
    pub story: String,
    pub artist_bio: String,
    pub fun_facts: Vec<String>,
    pub mood: String,
    pub instruments: String,
}

#[derive(Clone, Debug)]
pub struct ShowcaseReactionInput {
    pub liked: Option<bool>,
    pub rating: Option<Option<i16>>,
}

pub fn sanitize_single_line(raw: &str, max_chars: usize, label: &str) -> laravel::Result<String> {
    let trimmed = raw.trim();
    if trimmed.chars().count() > max_chars || trimmed.chars().any(char::is_control) {
        return Err(laravel::abort_with(422, format!("Invalid {label}.")));
    }
    Ok(trimmed.to_owned())
}

pub fn sanitize_multiline(raw: &str, max_bytes: usize, label: &str) -> laravel::Result<String> {
    let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
    let trimmed = normalized.trim();
    if trimmed.len() > max_bytes || trimmed.chars().any(|ch| ch.is_control() && ch != '\n' && ch != '\t') {
        return Err(laravel::abort_with(422, format!("Invalid {label}.")));
    }
    Ok(trimmed.to_owned())
}

pub fn validate_fun_facts(raw: &[String]) -> laravel::Result<Vec<String>> {
    let mut out = Vec::with_capacity(raw.len().min(MAX_FUN_FACTS));
    for item in raw {
        let cleaned = sanitize_single_line(item, MAX_FUN_FACT_CHARS, "fun fact")?;
        if !cleaned.is_empty() {
            out.push(cleaned);
        }
    }
    if out.len() > MAX_FUN_FACTS {
        return Err(laravel::abort_with(422, "Provide at most 12 fun facts."));
    }
    Ok(out)
}

pub fn validate_credits(raw: &[TrackCreditItem]) -> laravel::Result<Vec<TrackCreditItem>> {
    let mut out = Vec::with_capacity(raw.len().min(MAX_CREDITS));
    for item in raw {
        let role = sanitize_single_line(&item.role, MAX_CREDIT_ROLE_CHARS, "credit role")?;
        let name = sanitize_single_line(&item.name, MAX_CREDIT_NAME_CHARS, "credit name")?;
        if role.is_empty() && name.is_empty() {
            continue;
        }
        if role.is_empty() || name.is_empty() {
            return Err(laravel::abort_with(422, "Each credit requires both a role and a name."));
        }
        out.push(TrackCreditItem { role, name });
    }
    if out.len() > MAX_CREDITS {
        return Err(laravel::abort_with(422, "Provide at most 20 credits."));
    }
    Ok(out)
}

pub fn validate_release_year(year: Option<i16>) -> laravel::Result<Option<i16>> {
    if let Some(y) = year
        && !(1850..=2100).contains(&y)
    {
        return Err(laravel::abort_with(422, "Release year must be between 1850 and 2100."));
    }
    Ok(year)
}

pub fn validate_lyrics_format(raw: &str) -> laravel::Result<String> {
    let norm = raw.trim().to_ascii_lowercase();
    match norm.as_str() {
        "" | "plain" => Ok("plain".to_owned()),
        "lrc" => Ok("lrc".to_owned()),
        _ => Err(laravel::abort_with(422, "Lyrics format must be plain or lrc.")),
    }
}

pub fn validate_comment_body(raw: &str) -> laravel::Result<String> {
    let cleaned = sanitize_multiline(raw, MAX_COMMENT_BYTES, "comment")?;
    if cleaned.is_empty() {
        return Err(laravel::abort_with(422, "Comment cannot be empty."));
    }
    Ok(cleaned)
}

pub fn validate_timestamp_seconds(ts: Option<i32>) -> laravel::Result<Option<i32>> {
    if let Some(val) = ts
        && !(0..=MAX_TIMESTAMP_SECONDS).contains(&val)
    {
        return Err(laravel::abort_with(
            422,
            "Timestamp must be between 0 and 86400 seconds.",
        ));
    }
    Ok(ts)
}

pub fn validate_showcase_sort(raw: Option<&str>) -> laravel::Result<&'static str> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        None | Some("recent") => Ok("recent"),
        Some("top_rated") => Ok("top_rated"),
        Some("most_liked") => Ok("most_liked"),
        Some(_) => Err(laravel::abort_with(422, "Invalid showcase sort mode.")),
    }
}
