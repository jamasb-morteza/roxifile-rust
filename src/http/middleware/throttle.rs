use crate::domains::identity::{EffectiveUserLimits, effective_limits};
use crate::models::User;
use laravel::http::{Next, middleware, middleware::Throttle};
use laravel::prelude::*;

pub const BUCKET_API_V1_EDGE: &str = "api-v1-edge";
pub const BUCKET_API_V1_PLAN: &str = "api-v1-plan";
pub const BUCKET_API_V1_MESH: &str = "api-v1-mesh";
pub const BUCKET_API_V1_TTS: &str = "api-v1-tts";
pub const BUCKET_CLIENT_DOWNLOADS: &str = "client-downloads";
pub const BUCKET_ADMIN_PLANS: &str = "admin-plans";

/// Derives the per-minute REST API v1 request quota from the user's effective
/// `UserPlan` and `UserLimitOverride` settings.
pub fn api_rate_limit_for_plan(limits: &EffectiveUserLimits) -> u32 {
    if limits.has_overrides {
        let scaled = u32::try_from(limits.max_concurrent_uploads.clamp(1, 1000))
            .unwrap_or(10)
            .saturating_mul(10);
        return scaled.clamp(10, 600);
    }
    match limits.plan_slug.as_str() {
        "free" => 30,
        "pro" => 120,
        "workspaces" => 240,
        "standard" => 60,
        _ => u32::try_from(limits.max_concurrent_uploads.clamp(1, 1000))
            .unwrap_or(10)
            .saturating_mul(6)
            .clamp(15, 600),
    }
}

pub fn client_downloads_throttle() -> Throttle {
    Throttle::per_minute(60).bucket(BUCKET_CLIENT_DOWNLOADS)
}

pub fn admin_plans_throttle() -> Throttle {
    Throttle::per_minute(10).bucket(BUCKET_ADMIN_PLANS)
}

#[middleware]
pub async fn throttle_api_by_plan(request: Request, next: Next) -> laravel::Result<Response> {
    let Some(user) = request.user::<User>().await? else {
        return Throttle::per_minute(60)
            .bucket(BUCKET_API_V1_PLAN)
            .handle(request, next)
            .await;
    };
    let owner = i64::try_from(user.id)?;
    let limits = effective_limits(owner).await?;
    let per_minute = api_rate_limit_for_plan(&limits);
    Throttle::per_minute(per_minute)
        .bucket(BUCKET_API_V1_PLAN)
        .by(format!("user:{}", user.id))
        .handle(request, next)
        .await
}
