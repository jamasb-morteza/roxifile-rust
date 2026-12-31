use crate::config::BillingConfig;
use crate::domains::identity;
use crate::domains::media::actions::curators as curator_actions;
use crate::domains::sharing::actions::creator_offers as actions;
use crate::domains::sharing::dto::creator_offers::{CreateCreatorOfferInput, CreateCreatorPurchaseInput};
use crate::models::User;
use laravel::{auth::Auth, config::Section, hash::Password, inertia, prelude::*, validation::ValidRequest};
use roxifile_core::billing::{BillingMarket, CurrencyCode, DistributionChannel, PaymentRail};
use serde::{Deserialize, Serialize};

fn json(value: impl Serialize, status: StatusCode) -> laravel::Result<Response> {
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

fn parse_market(raw: &str) -> laravel::Result<BillingMarket> {
    BillingMarket::parse(raw).ok_or_else(|| laravel::abort_with(422, "Invalid billing market."))
}

fn parse_currency(raw: &str) -> laravel::Result<CurrencyCode> {
    CurrencyCode::parse(raw).ok_or_else(|| laravel::abort_with(422, "Invalid currency code."))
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

#[laravel::input]
#[validate(authenticated)]
pub struct CreateCreatorOfferPayload {
    #[validate(required, min_value(1))]
    share_link_id: i64,
    #[validate(required, max_length(24))]
    offer_kind: String,
    #[validate(required, max_length(64))]
    slug: String,
    #[validate(required, max_length(160))]
    title: String,
    #[validate(max_length(1000))]
    description: Option<String>,
    #[validate(required, max_length(24))]
    market: String,
    #[validate(required, max_length(8))]
    currency: String,
    #[validate(required, min_value(1))]
    price_minor: i64,
    original_content_attested: bool,
}

#[laravel::input]
#[validate(authenticated)]
pub struct CreateCreatorPurchasePayload {
    #[validate(required, max_length(24))]
    market: String,
    distribution_channel: Option<String>,
    #[validate(required, max_length(32))]
    payment_rail: String,
    #[validate(required, max_length(128))]
    idempotency_key: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct AdminGrantCreatorPurchasePayload {
    #[validate(required, min_value(1))]
    buyer_user_id: i64,
    #[validate(required, max_length(255))]
    reason: String,
    #[validate(required)]
    password: Password,
}

#[derive(Debug, Deserialize)]
struct CreatorWebhookPayload {
    event_id: String,
    event_type: String,
    order_id: i64,
    provider_reference: Option<String>,
    amount_minor: i64,
    currency: String,
}

pub async fn index(user: Authenticated<User>) -> laravel::Result<Response> {
    let data = actions::list_my_creator_offers(&user).await?;
    json(serde_json::json!({ "data": data }), StatusCode::OK)
}

pub async fn store(
    user: Authenticated<User>,
    Valid(input): Valid<CreateCreatorOfferPayload>,
) -> laravel::Result<Response> {
    let offer = actions::create_creator_offer(
        &user,
        CreateCreatorOfferInput {
            share_link_id: input.share_link_id,
            offer_kind: input.offer_kind,
            slug: input.slug,
            title: input.title,
            description: input.description,
            market: parse_market(&input.market)?,
            currency: parse_currency(&input.currency)?,
            price_minor: input.price_minor,
            original_content_attested: input.original_content_attested,
        },
    )
    .await?;
    json(offer, StatusCode::CREATED)
}

pub async fn destroy(user: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    actions::deactivate_creator_offer(&user, parse_id(&id)?).await?;
    json(serde_json::json!({ "deactivated": true }), StatusCode::OK)
}

pub async fn public_pack_page(
    auth: Auth<User>,
    Params(slug): Params<String>,
    billing_cfg: Section<BillingConfig>,
) -> laravel::Result<inertia::Page> {
    let actor = auth.user().await?;
    let pack = actions::get_public_pack_preview(actor.as_ref(), &slug, &billing_cfg).await?;
    Ok(inertia::render(
        "Public/CreatorPack",
        inertia::props! {
            "pack" => pack,
            "app_download_url" => "/app",
        },
    ))
}

pub async fn checkout(
    user: Authenticated<User>,
    Params(id): Params<String>,
    billing_cfg: Section<BillingConfig>,
    form: ValidRequest<CreateCreatorPurchasePayload>,
) -> laravel::Result<Response> {
    let (input, request) = form.into_parts();
    let fallback = fallback_app_url(&request);
    let order = actions::create_creator_purchase_order(
        &user,
        parse_id(&id)?,
        CreateCreatorPurchaseInput {
            market: parse_market(&input.market)?,
            distribution_channel: parse_channel(input.distribution_channel.as_deref(), DistributionChannel::WebDirect)?,
            payment_rail: parse_rail(&input.payment_rail)?,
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
    json(order, status)
}

pub async fn admin_grant(
    admin: Authenticated<User>,
    Params(id): Params<String>,
    Valid(input): Valid<AdminGrantCreatorPurchasePayload>,
) -> laravel::Result<Response> {
    let purchase_id = actions::admin_grant_creator_purchase(
        &admin,
        parse_id(&id)?,
        input.buyer_user_id,
        &input.reason,
        &input.password,
    )
    .await?;
    json(
        serde_json::json!({ "purchase_id": purchase_id, "status": "completed" }),
        StatusCode::OK,
    )
}

/// Unified HMAC-SHA256 webhook for `creator_offer.paid` and `curator_support.paid`.
pub async fn creator_psp_webhook(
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
    identity::verify_signed_psp_webhook_request(rail, raw_body, signature, &billing_cfg)?;

    let payload: CreatorWebhookPayload =
        serde_json::from_slice(raw_body).map_err(|_| laravel::abort_with(422, "Invalid webhook JSON payload."))?;
    let event_id = identity::validate_billing_short_token(&payload.event_id, "event_id", 160)?;
    let event_type = identity::validate_billing_short_token(&payload.event_type, "event_type", 64)?;
    let payload_sha = identity::billing_sha256_hex(raw_body);

    let (already_processed, status) = match event_type.as_str() {
        "creator_offer.paid" => {
            actions::settle_creator_purchase_webhook(
                rail,
                &event_id,
                &event_type,
                payload.order_id,
                &payload.currency,
                payload.amount_minor,
                payload.provider_reference.as_deref(),
                &payload_sha,
            )
            .await?
        }
        "curator_support.paid" => {
            curator_actions::settle_curator_support_webhook(
                rail,
                &event_id,
                &event_type,
                payload.order_id,
                &payload.currency,
                payload.amount_minor,
                payload.provider_reference.as_deref(),
                &payload_sha,
            )
            .await?
        }
        _ => return Err(laravel::abort_with(422, "Unsupported creator webhook event type.")),
    };

    json(
        serde_json::json!({
            "accepted": true,
            "already_processed": already_processed,
            "order_id": payload.order_id.to_string(),
            "status": status,
        }),
        StatusCode::OK,
    )
}
