use crate::config::BillingConfig;
use crate::domains::identity::{
    actions::billing as billing_actions,
    dto::billing::{AdminGrantEntitlementDto, CreateCheckoutDto, VerifyIapReceiptDto},
};
use crate::http::middleware::require_api_scope;
use crate::models::User;
use laravel::{config::Section, hash::Password, prelude::*, validation::ValidRequest};
use roxifile_core::billing::{BillingMarket, BillingPeriod, DistributionChannel, PaymentRail, PlanTier};
use serde::Serialize;

fn json_response(value: impl Serialize, status: StatusCode) -> laravel::Result<Response> {
    Ok(Response::new(serde_json::to_string(&value)?)
        .with_status(status)
        .with_header("Content-Type", "application/json")
        .with_header("Cache-Control", "private, no-store"))
}

fn parse_id(raw: &str) -> laravel::Result<i64> {
    raw.parse::<i64>()
        .ok()
        .filter(|id| *id > 0)
        .ok_or_else(|| laravel::abort_with(422, "Invalid identifier."))
}

fn parse_market(raw: Option<&str>) -> laravel::Result<BillingMarket> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(BillingMarket::International),
        Some(v) => BillingMarket::parse(v).ok_or_else(|| laravel::abort_with(422, "Invalid billing market.")),
    }
}

fn parse_channel(raw: Option<&str>, default: DistributionChannel) -> laravel::Result<DistributionChannel> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(default),
        Some(v) => {
            DistributionChannel::parse(v).ok_or_else(|| laravel::abort_with(422, "Invalid distribution channel."))
        }
    }
}

fn parse_rail(raw: &str) -> laravel::Result<PaymentRail> {
    PaymentRail::parse(raw).ok_or_else(|| laravel::abort_with(422, "Unsupported payment rail."))
}

fn fallback_app_url(request: &Request) -> String {
    let app_url = laravel::config().app.url.clone();
    let trimmed = app_url.trim();
    if !trimmed.is_empty() {
        return trimmed.to_owned();
    }
    let host = request.header("host").unwrap_or("localhost");
    format!("https://{host}")
}

#[laravel::query]
pub struct CatalogQuery {
    market: Option<String>,
    channel: Option<String>,
}

#[laravel::input]
#[validate(anyone)]
pub struct CreateCheckoutInput {
    #[validate(required, max_length(80))]
    offer_sku: String,
    #[validate(required, max_length(24))]
    market: String,
    #[validate(required, max_length(32))]
    distribution_channel: String,
    #[validate(required, max_length(32))]
    payment_rail: String,
    #[serde(default = "default_seat_count")]
    seat_count: i32,
    #[validate(required, max_length(128))]
    idempotency_key: String,
}

fn default_seat_count() -> i32 {
    1
}

#[laravel::input]
#[validate(anyone)]
pub struct VerifyIapInput {
    #[validate(required, max_length(80))]
    offer_sku: String,
    #[validate(required, max_length(24))]
    market: String,
    #[validate(required, max_length(32))]
    distribution_channel: String,
    #[validate(required, max_length(32))]
    payment_rail: String,
    #[validate(required, max_length(160))]
    transaction_id: String,
    #[validate(required, max_length(1024))]
    purchase_token: String,
    #[validate(required, max_length(160))]
    signature_hex: String,
    #[serde(default = "default_seat_count")]
    seat_count: i32,
}

#[laravel::input]
#[validate(authenticated)]
pub struct AdminGrantEntitlementInput {
    plan_tier: Option<String>,
    billing_period: Option<String>,
    #[serde(default = "default_seat_count")]
    seat_count: i32,
    duration_days: Option<i32>,
    edge_storage_bytes: Option<i64>,
    ai_credits_delta: Option<i64>,
    #[validate(required, max_length(255))]
    reason: String,
    #[validate(required)]
    password: Password,
}

pub async fn web_entitlements(actor: Authenticated<User>) -> laravel::Result<Response> {
    let eff = billing_actions::effective_entitlements(i64::try_from(actor.id)?).await?;
    json_response(eff, StatusCode::OK)
}

pub async fn web_catalog(
    billing_cfg: Section<BillingConfig>,
    Query(q): Query<CatalogQuery>,
) -> laravel::Result<Response> {
    let market = parse_market(q.market.as_deref())?;
    let channel = parse_channel(q.channel.as_deref(), DistributionChannel::WebDirect)?;
    let catalog = billing_actions::list_catalog_offers(market, channel, &billing_cfg).await?;
    json_response(catalog, StatusCode::OK)
}

pub async fn web_checkout(
    actor: Authenticated<User>,
    billing_cfg: Section<BillingConfig>,
    form: ValidRequest<CreateCheckoutInput>,
) -> laravel::Result<Response> {
    let (input, request) = form.into_parts();
    let fallback = fallback_app_url(&request);
    let order = billing_actions::create_checkout_order(
        &actor,
        CreateCheckoutDto {
            offer_sku: input.offer_sku,
            market: parse_market(Some(&input.market))?,
            distribution_channel: parse_channel(Some(&input.distribution_channel), DistributionChannel::WebDirect)?,
            payment_rail: parse_rail(&input.payment_rail)?,
            seat_count: input.seat_count,
            idempotency_key: input.idempotency_key,
        },
        &billing_cfg,
        &fallback,
    )
    .await?;
    let status = if order.idempotent_replay {
        StatusCode::OK
    } else {
        StatusCode::CREATED
    };
    json_response(order, status)
}

pub async fn web_cancel(actor: Authenticated<User>) -> laravel::Result<Response> {
    let eff = billing_actions::cancel_subscription(&actor).await?;
    json_response(eff, StatusCode::OK)
}

pub async fn api_entitlements(user: Authenticated<User>, request: Request) -> laravel::Result<Response> {
    require_api_scope(&request, "billing:read")?;
    let eff = billing_actions::effective_entitlements(i64::try_from(user.id)?).await?;
    json_response(eff, StatusCode::OK)
}

pub async fn api_catalog(
    billing_cfg: Section<BillingConfig>,
    Query(q): Query<CatalogQuery>,
    request: Request,
) -> laravel::Result<Response> {
    require_api_scope(&request, "billing:read")?;
    let market = parse_market(q.market.as_deref())?;
    let channel = parse_channel(q.channel.as_deref(), DistributionChannel::AndroidDirectApk)?;
    let catalog = billing_actions::list_catalog_offers(market, channel, &billing_cfg).await?;
    json_response(catalog, StatusCode::OK)
}

pub async fn api_checkout(
    user: Authenticated<User>,
    billing_cfg: Section<BillingConfig>,
    form: ValidRequest<CreateCheckoutInput>,
) -> laravel::Result<Response> {
    let (input, request) = form.into_parts();
    require_api_scope(&request, "billing:write")?;
    let fallback = fallback_app_url(&request);
    let order = billing_actions::create_checkout_order(
        &user,
        CreateCheckoutDto {
            offer_sku: input.offer_sku,
            market: parse_market(Some(&input.market))?,
            distribution_channel: parse_channel(
                Some(&input.distribution_channel),
                DistributionChannel::AndroidDirectApk,
            )?,
            payment_rail: parse_rail(&input.payment_rail)?,
            seat_count: input.seat_count,
            idempotency_key: input.idempotency_key,
        },
        &billing_cfg,
        &fallback,
    )
    .await?;
    let status = if order.idempotent_replay {
        StatusCode::OK
    } else {
        StatusCode::CREATED
    };
    json_response(order, status)
}

pub async fn api_verify_iap(
    user: Authenticated<User>,
    billing_cfg: Section<BillingConfig>,
    form: ValidRequest<VerifyIapInput>,
) -> laravel::Result<Response> {
    let (input, request) = form.into_parts();
    require_api_scope(&request, "billing:write")?;
    let result = billing_actions::verify_store_iap_receipt(
        &user,
        VerifyIapReceiptDto {
            offer_sku: input.offer_sku,
            market: parse_market(Some(&input.market))?,
            distribution_channel: parse_channel(Some(&input.distribution_channel), DistributionChannel::GooglePlay)?,
            payment_rail: parse_rail(&input.payment_rail)?,
            transaction_id: input.transaction_id,
            purchase_token: input.purchase_token,
            signature_hex: input.signature_hex,
            seat_count: input.seat_count,
        },
        &billing_cfg,
    )
    .await?;
    let status = if result.idempotent_replay {
        StatusCode::OK
    } else {
        StatusCode::CREATED
    };
    json_response(result, status)
}

pub async fn api_cancel(user: Authenticated<User>, request: Request) -> laravel::Result<Response> {
    require_api_scope(&request, "billing:write")?;
    let eff = billing_actions::cancel_subscription(&user).await?;
    json_response(eff, StatusCode::OK)
}

pub async fn psp_webhook(
    Params(rail_raw): Params<String>,
    billing_cfg: Section<BillingConfig>,
    request: Request,
) -> laravel::Result<Response> {
    let rail = parse_rail(&rail_raw)?;
    let signature = request
        .header("x-roxifile-billing-signature")
        .or_else(|| request.header("x-webhook-signature"))
        .unwrap_or("");
    let raw_body: &[u8] = request.content().map_or(&[], |v| v.as_ref());
    let result = billing_actions::process_signed_psp_webhook(rail, raw_body, signature, &billing_cfg).await?;
    json_response(result, StatusCode::OK)
}

pub async fn admin_grant(
    actor: Authenticated<User>,
    Params(id): Params<String>,
    Valid(form): Valid<AdminGrantEntitlementInput>,
) -> laravel::Result<Response> {
    let plan_tier = match form.plan_tier.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        None => None,
        Some(raw) => Some(PlanTier::parse(raw).ok_or_else(|| laravel::abort_with(422, "Invalid plan tier."))?),
    };
    let billing_period = match form.billing_period.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        None => BillingPeriod::Monthly,
        Some(raw) => BillingPeriod::parse(raw).ok_or_else(|| laravel::abort_with(422, "Invalid billing period."))?,
    };
    let eff = billing_actions::admin_grant_entitlement(
        &actor,
        parse_id(&id)?,
        AdminGrantEntitlementDto {
            plan_tier,
            billing_period,
            seat_count: form.seat_count,
            duration_days: form.duration_days,
            edge_storage_bytes: form.edge_storage_bytes,
            ai_credits_delta: form.ai_credits_delta,
            reason: form.reason,
        },
        &form.password,
    )
    .await?;
    json_response(eff, StatusCode::OK)
}
