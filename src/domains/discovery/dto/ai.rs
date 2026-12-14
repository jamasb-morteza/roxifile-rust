use serde::{Deserialize, Serialize};
use std::net::IpAddr;

pub const AI_PROVIDERS: [&str; 2] = ["ollama", "local_lexical"];
pub const MAX_BASE_URL_LEN: usize = 255;
pub const MAX_MODEL_NAME_LEN: usize = 128;
pub const MAX_TEXT_EXCERPT_CHARS: usize = 8192;
pub const MAX_TTS_TEXT_CHARS: usize = 2000;
pub const EMBEDDING_DIM: usize = 64;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AiPreferences {
    pub enabled: bool,
    pub provider: String,
    pub base_url: String,
    pub embedding_model: String,
    pub chat_model: String,
    pub auto_tag_enabled: bool,
    pub encrypted_excluded: bool,
}

impl Default for AiPreferences {
    fn default() -> Self {
        Self {
            enabled: false,
            provider: "ollama".to_owned(),
            base_url: "http://127.0.0.1:11434".to_owned(),
            embedding_model: "nomic-embed-text".to_owned(),
            chat_model: "llama3.2:3b".to_owned(),
            auto_tag_enabled: false,
            encrypted_excluded: true,
        }
    }
}

#[derive(Clone, Debug)]
pub struct UpdateAiPreferencesInput {
    pub enabled: bool,
    pub provider: String,
    pub base_url: String,
    pub embedding_model: String,
    pub chat_model: String,
    pub auto_tag_enabled: bool,
}

#[derive(Clone, Debug)]
pub struct IndexFilesInput {
    pub file_id: Option<i64>,
    pub text_excerpt: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ReindexSummary {
    pub indexed_count: usize,
    pub skipped_encrypted: usize,
    pub provider_used: String,
    pub model_used: String,
    pub ollama_used: bool,
    pub indexed_file_ids: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct SemanticSearchHit {
    pub file_id: String,
    pub name: String,
    pub original_name: Option<String>,
    pub directory_id: Option<String>,
    pub mime_type: Option<String>,
    pub size_bytes: i64,
    pub score: f64,
    pub matched_keywords: Vec<String>,
    pub provider: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct SemanticSearchResult {
    pub query: String,
    pub provider_used: String,
    pub hits: Vec<SemanticSearchHit>,
}

#[derive(Clone, Debug)]
pub struct AutoTagInput {
    pub file_ids: Vec<i64>,
    pub apply: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct TagSuggestionItem {
    pub file_id: String,
    pub file_name: String,
    pub tag: String,
    pub confidence: f64,
    pub applied: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct AutoTagResult {
    pub suggestions: Vec<TagSuggestionItem>,
    pub applied_count: usize,
    pub skipped_encrypted: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct MediaRecommendationItem {
    pub track_id: String,
    pub file_id: Option<String>,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub genre: String,
    pub score: f64,
    pub reason: String,
    pub tags: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct MediaRecommendationsResult {
    pub items: Vec<MediaRecommendationItem>,
}

#[derive(Clone, Debug, Serialize)]
pub struct SmartOrgPlanItem {
    pub file_id: String,
    pub file_name: String,
    pub current_directory_id: Option<String>,
    pub target_folder: String,
    pub confidence: f64,
    pub reason: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct SmartOrganizationPlanResult {
    pub items: Vec<SmartOrgPlanItem>,
    pub skipped_encrypted: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct SmartOrgApplyResult {
    pub moved_count: usize,
    pub created_folders: Vec<String>,
    pub skipped_encrypted: usize,
}

#[derive(Clone, Debug)]
pub struct TtsInput {
    pub text: String,
    pub voice: Option<String>,
    pub rate: Option<f32>,
}

#[derive(Clone, Debug, Serialize)]
pub struct TtsMetadata {
    pub format: String,
    pub voice: String,
    pub rate: f32,
    pub sample_rate_hz: u32,
    pub byte_length: usize,
    pub duration_ms: u64,
}

#[derive(Clone, Debug)]
pub struct TtsSynthesisOutput {
    pub wav_bytes: Vec<u8>,
    pub metadata: TtsMetadata,
}

pub fn validate_provider(raw: &str) -> laravel::Result<String> {
    let trimmed = raw.trim().to_ascii_lowercase();
    if !AI_PROVIDERS.contains(&trimmed.as_str()) {
        return Err(laravel::abort_with(422, "Unsupported AI provider."));
    }
    Ok(trimmed)
}

pub fn validate_base_url(raw: &str) -> laravel::Result<String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() || trimmed.len() > MAX_BASE_URL_LEN {
        return Err(laravel::abort_with(422, "Invalid AI service URL."));
    }
    let parsed = url::Url::parse(trimmed).map_err(|_| laravel::abort_with(422, "Invalid AI service URL."))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(laravel::abort_with(422, "AI service URL must use HTTP or HTTPS."));
    }
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(laravel::abort_with(422, "AI service URL cannot contain credentials."));
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| laravel::abort_with(422, "AI service URL requires a host."))?;
    if let Ok(ip) = host.trim_matches(|c| c == '[' || c == ']').parse::<IpAddr>() {
        let forbidden = match ip {
            IpAddr::V4(v4) => v4.is_link_local() || v4.is_unspecified() || v4.is_multicast(),
            IpAddr::V6(v6) => v6.is_unspecified() || v6.is_multicast() || v6.is_unicast_link_local(),
        };
        if forbidden {
            return Err(laravel::abort_with(422, "AI service host is blocked by policy."));
        }
    }
    Ok(trimmed.to_owned())
}

pub fn validate_model_name(raw: &str, label: &str) -> laravel::Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > MAX_MODEL_NAME_LEN
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | ':' | '-' | '/'))
    {
        return Err(laravel::abort_with(422, format!("Invalid {label}.")));
    }
    Ok(trimmed.to_owned())
}

pub fn sanitize_text_excerpt(raw: Option<&str>) -> laravel::Result<String> {
    let Some(text) = raw else {
        return Ok(String::new());
    };
    if text.chars().count() > MAX_TEXT_EXCERPT_CHARS {
        return Err(laravel::abort_with(422, "Content excerpt exceeds maximum length."));
    }
    if text
        .chars()
        .any(|c| c.is_control() && c != '\n' && c != '\t' && c != '\r')
    {
        return Err(laravel::abort_with(
            422,
            "Content excerpt contains invalid control characters.",
        ));
    }
    Ok(text.trim().to_owned())
}

pub fn validate_search_query(raw: &str) -> laravel::Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 256 || trimmed.chars().any(char::is_control) {
        return Err(laravel::abort_with(422, "Provide a valid semantic search query."));
    }
    Ok(trimmed.to_owned())
}

pub fn validate_tts_input(input: TtsInput) -> laravel::Result<(String, String, f32)> {
    let text = input.text.trim();
    if text.is_empty()
        || text.chars().count() > MAX_TTS_TEXT_CHARS
        || text
            .chars()
            .any(|c| c.is_control() && c != '\n' && c != '\t' && c != '\r')
    {
        return Err(laravel::abort_with(
            422,
            "TTS text must be between 1 and 2000 valid characters.",
        ));
    }
    let voice = match input.voice.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        None => "neutral".to_owned(),
        Some(v) if matches!(v, "neutral" | "warm" | "bright" | "deep") => v.to_owned(),
        Some(_) => return Err(laravel::abort_with(422, "Unsupported TTS voice.")),
    };
    let rate = input.rate.unwrap_or(1.0);
    if !rate.is_finite() || !(0.5..=2.0).contains(&rate) {
        return Err(laravel::abort_with(422, "TTS rate must be between 0.5 and 2.0."));
    }
    Ok((text.to_owned(), voice, rate))
}
