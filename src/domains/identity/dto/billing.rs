use crate::domains::identity::dto::plans::EffectiveUserLimits;
use roxifile_core::billing::{
    BillingMarket, BillingPeriod, CurrencyCode, DistributionChannel, EntitlementCapabilities, OfferKind, PaymentRail,
    PlanTier, SubscriptionStatus,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize)]
pub struct RailAvailability {
    pub rail: PaymentRail,
    pub status: &'static str,
    pub requires_store_iap_receipt: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct CatalogOfferItem {
    pub sku: String,
    pub kind: OfferKind,
    pub plan_tier: Option<PlanTier>,
    pub billing_period: BillingPeriod,
    pub market: BillingMarket,
    pub currency: CurrencyCode,
    pub unit_amount_minor: i64,
    pub formatted_price: String,
    pub edge_storage_bytes: String,
    pub ai_credits_grant: i64,
    pub seats_included: i32,
}

#[derive(Debug, Clone, Serialize)]
pub struct BillingCatalogResponse {
    pub market: BillingMarket,
    pub distribution_channel: DistributionChannel,
    pub channel_allows_external_web_checkout: bool,
    pub allowed_rails: Vec<RailAvailability>,
    pub offers: Vec<CatalogOfferItem>,
    pub zero_privacy_penalty_note: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct ActiveSubscriptionSummary {
    pub id: String,
    pub plan_tier: PlanTier,
    pub status: SubscriptionStatus,
    pub market: BillingMarket,
    pub distribution_channel: DistributionChannel,
    pub payment_rail: PaymentRail,
    pub billing_period: BillingPeriod,
    pub seat_count: i32,
    pub current_period_start_unix: String,
    pub current_period_end_unix: Option<String>,
    pub cancel_at_period_end: bool,
    pub canceled_at_unix: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ActiveAddonSummary {
    pub id: String,
    pub addon_sku: String,
    pub addon_kind: String,
    pub edge_storage_bytes: String,
    pub status: String,
    pub starts_at_unix: String,
    pub expires_at_unix: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct EffectiveEntitlementsResponse {
    pub effective_tier: PlanTier,
    pub gates_enforced: bool,
    pub free_launch_mode: bool,
    pub limits: EffectiveUserLimits,
    pub capabilities: EntitlementCapabilities,
    pub subscription: Option<ActiveSubscriptionSummary>,
    pub active_addons: Vec<ActiveAddonSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BillingExportSummary {
    pub plan_tier: String,
    pub subscription_status: Option<String>,
    pub s3_edge_storage_bytes: String,
    pub ai_credits_balance: i64,
    pub active_addons_count: usize,
}

#[derive(Debug, Clone)]
pub struct CreateCheckoutDto {
    pub offer_sku: String,
    pub market: BillingMarket,
    pub distribution_channel: DistributionChannel,
    pub payment_rail: PaymentRail,
    pub seat_count: i32,
    pub idempotency_key: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CheckoutOrderResponse {
    pub order_id: String,
    pub offer_sku: String,
    pub status: String,
    pub market: BillingMarket,
    pub distribution_channel: DistributionChannel,
    pub payment_rail: PaymentRail,
    pub currency: CurrencyCode,
    pub amount_minor: i64,
    pub formatted_amount: String,
    pub seat_count: i32,
    pub checkout_url: Option<String>,
    pub expires_at_unix: Option<String>,
    pub idempotent_replay: bool,
}

#[derive(Debug, Clone)]
pub struct VerifyIapReceiptDto {
    pub offer_sku: String,
    pub market: BillingMarket,
    pub distribution_channel: DistributionChannel,
    pub payment_rail: PaymentRail,
    pub transaction_id: String,
    pub purchase_token: String,
    pub signature_hex: String,
    pub seat_count: i32,
}

#[derive(Debug, Clone, Serialize)]
pub struct IapVerificationResponse {
    pub order_id: String,
    pub status: String,
    pub idempotent_replay: bool,
    pub entitlements: EffectiveEntitlementsResponse,
}

#[derive(Debug, Clone)]
pub struct AdminGrantEntitlementDto {
    pub plan_tier: Option<PlanTier>,
    pub billing_period: BillingPeriod,
    pub seat_count: i32,
    pub duration_days: Option<i32>,
    pub edge_storage_bytes: Option<i64>,
    pub ai_credits_delta: Option<i64>,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct PspWebhookResult {
    pub accepted: bool,
    pub already_processed: bool,
    pub order_id: Option<String>,
    pub status: String,
}
