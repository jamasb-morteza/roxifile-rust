use laravel::auth::policy;
use laravel::model::{BelongsTo, HasMany, model};
use laravel::time::Timestamp;

use crate::domains::identity::models::user::User;

#[model(table = "media_curator_profiles")]
pub struct MediaCuratorProfile {
    pub id: i64,
    pub user_id: u64,
    pub handle: String,
    pub display_name: String,
    #[default]
    pub bio: String,
    #[default]
    pub verification_status: String,
    pub verified_by_user_id: Option<u64>,
    pub verified_at: Option<Timestamp>,
    #[default]
    pub accepts_fan_support: bool,
    #[default]
    pub default_market: String,
    #[default]
    pub support_currency: String,
    #[default]
    pub suggested_tip_minor: i64,
    pub subscriber_monthly_minor: Option<i64>,
    pub original_content_attested_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to(foreign_key = "user_id")]
    pub user: BelongsTo<User>,
    #[has_many(foreign_key = "curator_profile_id")]
    pub supports: HasMany<MediaCuratorSupport>,
}

pub struct MediaCuratorProfilePolicy;

#[policy]
impl MediaCuratorProfilePolicy {
    pub fn view(user: &User, profile: &MediaCuratorProfile) -> bool {
        user.id == profile.user_id || profile.verification_status != "suspended"
    }

    pub fn update(user: &User, profile: &MediaCuratorProfile) -> bool {
        user.id == profile.user_id
    }
}

#[model(table = "media_curator_supports")]
pub struct MediaCuratorSupport {
    pub id: i64,
    pub curator_profile_id: i64,
    pub supporter_user_id: u64,
    pub support_kind: String,
    pub status: String,
    pub market: String,
    pub payment_rail: String,
    pub currency: String,
    pub gross_amount_minor: i64,
    pub platform_fee_bps: i32,
    pub platform_fee_minor: i64,
    pub creator_net_minor: i64,
    pub idempotency_key: String,
    #[default]
    pub message: String,
    pub provider_reference: Option<String>,
    pub expires_at: Option<Timestamp>,
    pub completed_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to(foreign_key = "curator_profile_id")]
    pub curator_profile: BelongsTo<MediaCuratorProfile>,
    #[belongs_to(foreign_key = "supporter_user_id")]
    pub supporter: BelongsTo<User>,
}
