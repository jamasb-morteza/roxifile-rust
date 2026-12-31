use roxifile_core::billing::{BillingMarket, CurrencyCode, DistributionChannel, PaymentRail, PlatformFeeBreakdown};
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct PaywallPitchSummary {
    pub offer_id: String,
    pub slug: String,
    pub offer_kind: String,
    pub title: String,
    pub market: String,
    pub currency: String,
    pub price_minor: i64,
    pub formatted_price: String,
    pub platform_fee_bps: i32,
}

#[derive(Clone, Debug, Serialize)]
pub struct CreatorOfferSummary {
    pub id: String,
    pub share_link_id: String,
    pub offer_kind: String,
    pub slug: String,
    pub title: String,
    pub description: String,
    pub market: String,
    pub currency: String,
    pub price_minor: i64,
    pub formatted_price: String,
    pub platform_fee_bps: i32,
    pub active: bool,
    pub sales_count: i64,
    pub creator_net_minor: i64,
    pub formatted_creator_net: String,
    pub created_at_unix: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct PublicCreatorPackPreview {
    pub offer_id: String,
    pub slug: String,
    pub offer_kind: String,
    pub title: String,
    pub description: String,
    pub creator_name: String,
    pub market: String,
    pub currency: String,
    pub price_minor: i64,
    pub formatted_price: String,
    pub platform_fee_bps: i32,
    pub original_content_attested: bool,
    pub purchased: bool,
    pub is_owner: bool,
    pub share_token_ready: bool,
    pub payment_gateway_configured: bool,
}

#[derive(Clone, Debug)]
pub struct CreateCreatorOfferInput {
    pub share_link_id: i64,
    pub offer_kind: String,
    pub slug: String,
    pub title: String,
    pub description: Option<String>,
    pub market: BillingMarket,
    pub currency: CurrencyCode,
    pub price_minor: i64,
    pub original_content_attested: bool,
}

#[derive(Clone, Debug)]
pub struct CreateCreatorPurchaseInput {
    pub market: BillingMarket,
    pub distribution_channel: DistributionChannel,
    pub payment_rail: PaymentRail,
    pub idempotency_key: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct CreatorPurchaseOrderResponse {
    pub order_id: String,
    pub offer_id: String,
    pub slug: String,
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
