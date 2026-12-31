use roxifile_core::billing::{BillingMarket, CurrencyCode, DistributionChannel, PaymentRail, PlatformFeeBreakdown};
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct CuratorEarningsSummary {
    pub currency: String,
    pub completed_tips: i64,
    pub active_subscriptions: i64,
    pub gross_amount_minor: i64,
    pub platform_fee_minor: i64,
    pub creator_net_minor: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct CuratorAudienceAnalytics {
    pub public_playlists: i64,
    pub total_followers: i64,
    pub total_likes: i64,
    pub total_plays: i64,
    pub completed_plays: i64,
    pub skipped_plays: i64,
    pub total_listened_minutes: i64,
    pub unique_listeners: i64,
    pub active_subscribers: i64,
    pub total_tips: i64,
    pub earnings_by_currency: Vec<CuratorEarningsSummary>,
}

#[derive(Clone, Debug, Serialize)]
pub struct CuratorProfileSummary {
    pub id: String,
    pub handle: String,
    pub display_name: String,
    pub bio: String,
    pub verification_status: String,
    pub accepts_fan_support: bool,
    pub default_market: String,
    pub support_currency: String,
    pub suggested_tip_minor: i64,
    pub formatted_suggested_tip: String,
    pub subscriber_monthly_minor: Option<i64>,
    pub formatted_subscriber_monthly: Option<String>,
    pub original_content_attested: bool,
    pub verified_at_unix: Option<String>,
    pub deep_link_uri: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct MyCuratorStudioResponse {
    pub profile: Option<CuratorProfileSummary>,
    pub analytics: Option<CuratorAudienceAnalytics>,
    pub platform_fee_bps: i32,
}

#[derive(Clone, Debug, Serialize)]
pub struct PublicCuratorPlaylistItem {
    pub id: String,
    pub name: String,
    pub description: String,
    pub subscriber_only: bool,
    pub track_count: i64,
    pub follower_count: i64,
    pub like_count: i64,
}

#[derive(Clone, Debug, Serialize)]
pub struct PublicCuratorPageData {
    pub profile: CuratorProfileSummary,
    pub follower_count: i64,
    pub like_count: i64,
    pub subscriber_count: i64,
    pub viewer_is_owner: bool,
    pub viewer_is_subscribed: bool,
    pub platform_fee_bps: i32,
    pub payment_gateway_configured: bool,
    pub playlists: Vec<PublicCuratorPlaylistItem>,
}

#[derive(Clone, Debug, Serialize)]
pub struct VerifiedCuratorListItem {
    pub handle: String,
    pub display_name: String,
    pub bio: String,
    pub verification_status: String,
    pub accepts_fan_support: bool,
    pub public_playlist_count: i64,
    pub follower_count: i64,
    pub deep_link_uri: Option<String>,
}

#[derive(Clone, Debug)]
pub struct UpsertCuratorProfileInput {
    pub handle: String,
    pub display_name: String,
    pub bio: Option<String>,
    pub accepts_fan_support: bool,
    pub default_market: BillingMarket,
    pub support_currency: CurrencyCode,
    pub suggested_tip_minor: i64,
    pub subscriber_monthly_minor: Option<i64>,
    pub original_content_attested: bool,
}

#[derive(Clone, Debug)]
pub struct CreateCuratorSupportInput {
    pub support_kind: String,
    pub market: BillingMarket,
    pub distribution_channel: DistributionChannel,
    pub payment_rail: PaymentRail,
    pub amount_minor: Option<i64>,
    pub message: Option<String>,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct CuratorSupportOrderResponse {
    pub order_id: String,
    pub curator_handle: String,
    pub support_kind: String,
    pub status: String,
    pub market: BillingMarket,
    pub payment_rail: PaymentRail,
    pub currency: CurrencyCode,
    pub fee_breakdown: PlatformFeeBreakdown,
    pub formatted_gross: String,
    pub checkout_url: Option<String>,
    pub payment_gateway_configured: bool,
    pub idempotent_replay: bool,
}
