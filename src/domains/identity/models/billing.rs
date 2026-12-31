use laravel::model::model;
use laravel::time::Timestamp;

#[model(table = "billing_catalog_offers")]
pub struct BillingCatalogOffer {
    pub id: i64,
    pub sku: String,
    pub kind: String,
    pub plan_tier: Option<String>,
    pub billing_period: String,
    pub market: String,
    pub currency: String,
    pub unit_amount_minor: i64,
    #[default]
    pub edge_storage_bytes: i64,
    #[default]
    pub ai_credits_grant: i64,
    #[default]
    pub seats_included: i32,
    #[default]
    pub active: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[model(table = "billing_subscriptions")]
pub struct BillingSubscription {
    pub id: i64,
    pub user_id: i64,
    pub plan_tier: String,
    pub status: String,
    pub market: String,
    pub distribution_channel: String,
    pub payment_rail: String,
    pub billing_period: String,
    #[default]
    pub seat_count: i32,
    pub external_subscription_id: Option<String>,
    pub current_period_start: Timestamp,
    pub current_period_end: Option<Timestamp>,
    #[default]
    pub cancel_at_period_end: bool,
    pub canceled_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[model(table = "billing_checkout_orders")]
pub struct BillingCheckoutOrder {
    pub id: i64,
    pub user_id: i64,
    pub offer_sku: String,
    pub idempotency_key: String,
    pub market: String,
    pub distribution_channel: String,
    pub payment_rail: String,
    pub currency: String,
    pub amount_minor: i64,
    #[default]
    pub seat_count: i32,
    pub status: String,
    pub provider_reference: Option<String>,
    pub checkout_url: Option<String>,
    pub receipt_sha256: Option<String>,
    #[default]
    pub metadata_json: serde_json::Value,
    pub completed_at: Option<Timestamp>,
    pub expires_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[model(table = "billing_entitlement_addons")]
pub struct BillingEntitlementAddon {
    pub id: i64,
    pub user_id: i64,
    pub order_id: Option<i64>,
    pub addon_sku: String,
    pub addon_kind: String,
    pub edge_storage_bytes: i64,
    pub status: String,
    pub starts_at: Timestamp,
    pub expires_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[model(table = "billing_ai_credit_ledger")]
pub struct BillingAiCreditLedgerEntry {
    pub id: i64,
    pub user_id: i64,
    pub order_id: Option<i64>,
    pub entry_kind: String,
    pub delta_credits: i64,
    pub balance_after: i64,
    pub idempotency_key: String,
    pub reason: String,
    pub created_at: Timestamp,
}

#[model(table = "billing_webhook_events")]
pub struct BillingWebhookEvent {
    pub id: i64,
    pub payment_rail: String,
    pub external_event_id: String,
    pub event_type: String,
    pub payload_sha256: String,
    #[default]
    pub signature_verified: bool,
    pub processed_at: Timestamp,
    pub created_at: Timestamp,
}
