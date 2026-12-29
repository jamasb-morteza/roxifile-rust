use serde::{Deserialize, Serialize};

pub const PURPOSE_MUSIC_TASTE_INSIGHTS: &str = "music_taste_insights";
pub const PURPOSE_SELECTED_FILE_CONTRIBUTIONS: &str = "selected_file_contributions";
pub const PURPOSE_AI_PROCESSING: &str = "ai_processing";
pub const PURPOSE_AI_MODEL_TRAINING: &str = "ai_model_training";
pub const PURPOSE_MCP_EXTERNAL_TOOLS: &str = "mcp_external_tools";

pub const CURRENT_POLICY_VERSION: i32 = 1;

pub const ALL_CONSENT_PURPOSES: [&str; 5] = [
    PURPOSE_MUSIC_TASTE_INSIGHTS,
    PURPOSE_SELECTED_FILE_CONTRIBUTIONS,
    PURPOSE_AI_PROCESSING,
    PURPOSE_AI_MODEL_TRAINING,
    PURPOSE_MCP_EXTERNAL_TOOLS,
];

pub const ALLOWED_AI_MCP_ACCESS_MODES: [&str; 4] = ["ai_per_task", "ai_folder_scoped", "mcp_read", "mcp_read_write"];

pub const MAX_SCOPED_DIRECTORIES: usize = 20;
pub const MAX_SCOPE_JSON_BYTES: usize = 4096;

pub fn validate_purpose_key(raw: &str) -> laravel::Result<&'static str> {
    let trimmed = raw.trim();
    ALL_CONSENT_PURPOSES
        .iter()
        .copied()
        .find(|p| *p == trimmed)
        .ok_or_else(|| laravel::abort_with(422, "Unknown consent purpose."))
}

pub fn validate_access_mode(raw: &str) -> laravel::Result<&'static str> {
    let trimmed = raw.trim();
    ALLOWED_AI_MCP_ACCESS_MODES
        .iter()
        .copied()
        .find(|m| *m == trimmed)
        .ok_or_else(|| laravel::abort_with(422, "Unsupported AI or MCP access mode."))
}

pub fn validate_scope_json(value: serde_json::Value) -> laravel::Result<serde_json::Value> {
    if !value.is_object() {
        return Err(laravel::abort_with(422, "Consent scope must be a JSON object."));
    }
    let encoded = serde_json::to_string(&value)?;
    if encoded.len() > MAX_SCOPE_JSON_BYTES {
        return Err(laravel::abort_with(422, "Consent scope exceeds 4096 bytes."));
    }
    Ok(value)
}

pub fn validate_scoped_directory_ids(raw: &[i64], required: bool) -> laravel::Result<Vec<i64>> {
    let mut out = Vec::with_capacity(raw.len());
    for &id in raw {
        if id <= 0 {
            return Err(laravel::abort_with(422, "Invalid scoped folder identifier."));
        }
        if !out.contains(&id) {
            out.push(id);
        }
    }
    if out.len() > MAX_SCOPED_DIRECTORIES {
        return Err(laravel::abort_with(422, "Select at most 20 folders per token."));
    }
    if required && out.is_empty() {
        return Err(laravel::abort_with(
            422,
            "Select at least one folder for folder-scoped or MCP tokens.",
        ));
    }
    Ok(out)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ConsentPurposeStatus {
    pub purpose_key: String,
    pub current_policy_version: i32,
    pub accepted_policy_version: Option<i32>,
    pub state: String,
    pub granted: bool,
    pub requires_reconsent: bool,
    pub scope_json: serde_json::Value,
    pub granted_at_unix: Option<String>,
    pub revoked_at_unix: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MusicTasteSignalSummary {
    pub genre: String,
    pub artist_normalized: String,
    pub play_weight: i32,
    pub completion_ratio_bp: i16,
    pub updated_at_unix: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MusicTasteStatus {
    pub personal_signal_count: usize,
    pub aggregate_bucket_count: i64,
    pub personal_signals: Vec<MusicTasteSignalSummary>,
    pub withdrawal_note: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VoluntaryContributionItem {
    pub id: String,
    pub file_id: String,
    pub file_name: String,
    pub share_metadata_only: bool,
    pub points_awarded: i32,
    pub rating_average: Option<f64>,
    pub rating_count: i32,
    pub created_at_unix: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ContributionsSummary {
    pub total_points: i64,
    pub active_contributions: usize,
    pub badges: Vec<String>,
    pub core_features_gated: bool,
    pub items: Vec<VoluntaryContributionItem>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AiMcpTokenSummary {
    pub id: String,
    pub name: String,
    pub token_prefix: String,
    pub access_mode: String,
    pub scopes: Vec<String>,
    pub scoped_directory_ids: Vec<String>,
    pub allow_model_training: bool,
    pub max_uses: Option<i32>,
    pub use_count: i32,
    pub last_used_at_unix: Option<String>,
    pub expires_at_unix: Option<String>,
    pub revoked_at_unix: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CreatedAiMcpToken {
    pub token: AiMcpTokenSummary,
    pub plain_text_token: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AiMcpPreview {
    pub access_mode: String,
    pub scoped_directory_ids: Vec<String>,
    pub accessible_standard_files: i64,
    pub excluded_protected_files: i64,
    pub excludes_telegram_sessions: bool,
    pub excludes_encryption_keys: bool,
    pub model_training_enabled: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AiMcpAuditLogItem {
    pub id: String,
    pub token_id: Option<String>,
    pub tool_name: String,
    pub access_mode: String,
    pub directory_id: Option<String>,
    pub returned_items_count: i32,
    pub excluded_protected_count: i32,
    pub status: String,
    pub reason: Option<String>,
    pub created_at_unix: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ConsentDirectoryOption {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ConsentFileOption {
    pub id: String,
    pub name: String,
    pub protected: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ConsentCenterSummary {
    pub core_features_gated: bool,
    pub purposes: Vec<ConsentPurposeStatus>,
    pub music_taste: MusicTasteStatus,
    pub contributions: ContributionsSummary,
    pub ai_mcp_tokens: Vec<AiMcpTokenSummary>,
    pub ai_mcp_audit_logs: Vec<AiMcpAuditLogItem>,
    pub directories: Vec<ConsentDirectoryOption>,
    pub candidate_files: Vec<ConsentFileOption>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct McpFileItem {
    pub id: String,
    pub name: String,
    pub directory_id: Option<String>,
    pub mime_type: String,
    pub size_bytes: String,
    pub created_at_unix: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct McpListFilesResult {
    pub files: Vec<McpFileItem>,
    pub excluded_protected_count: i32,
    pub remaining_uses: Option<i32>,
}
