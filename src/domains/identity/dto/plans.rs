use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct UserPlanItem {
    pub id: String,
    pub slug: String,
    pub name: String,
    pub description: String,
    pub is_default: bool,
    pub max_telegram_connections: i32,
    pub max_drives_per_connection: i32,
    pub max_channel_drives: i32,
    pub max_bot_connections: i32,
    pub max_concurrent_uploads: i32,
    pub users_count: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct UserLimitOverrides {
    pub max_telegram_connections: Option<i32>,
    pub max_drives_per_connection: Option<i32>,
    pub max_channel_drives: Option<i32>,
    pub max_bot_connections: Option<i32>,
    pub max_concurrent_uploads: Option<i32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct EffectiveUserLimits {
    pub plan_id: Option<String>,
    pub plan_slug: String,
    pub plan_name: String,
    pub max_telegram_connections: i32,
    pub max_drives_per_connection: i32,
    pub max_channel_drives: i32,
    pub max_bot_connections: i32,
    pub max_concurrent_uploads: i32,
    pub has_overrides: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct UserLimitsUsage {
    pub active_telegram_connections: i64,
    pub active_bot_connections: i64,
    pub total_channel_drives: i64,
    pub active_concurrent_uploads: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct UserLimitsSummary {
    pub limits: EffectiveUserLimits,
    pub usage: UserLimitsUsage,
}

#[derive(Debug, Clone)]
pub struct CreatePlanDto {
    pub slug: String,
    pub name: String,
    pub description: String,
    pub max_telegram_connections: i32,
    pub max_drives_per_connection: i32,
    pub max_channel_drives: i32,
    pub max_bot_connections: i32,
    pub max_concurrent_uploads: i32,
}

#[derive(Debug, Clone)]
pub struct UpdatePlanDto {
    pub name: Option<String>,
    pub description: Option<String>,
    pub max_telegram_connections: Option<i32>,
    pub max_drives_per_connection: Option<i32>,
    pub max_channel_drives: Option<i32>,
    pub max_bot_connections: Option<i32>,
    pub max_concurrent_uploads: Option<i32>,
}

#[derive(Debug, Clone)]
pub struct AssignUserLimitsDto {
    pub plan_id: Option<i64>,
    pub max_telegram_connections: Option<i32>,
    pub max_drives_per_connection: Option<i32>,
    pub max_channel_drives: Option<i32>,
    pub max_bot_connections: Option<i32>,
    pub max_concurrent_uploads: Option<i32>,
}
