use crate::config::BillingConfig;
use crate::domains::media::actions::curators as actions;
use crate::domains::media::dto::curators::{CreateCuratorSupportInput, UpsertCuratorProfileInput};
use crate::models::User;
use laravel::{auth::Auth, config::Section, hash::Password, inertia, prelude::*};
use roxifile_core::billing::{BillingMarket, CurrencyCode, DistributionChannel, PaymentRail};
use serde::Serialize;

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

fn parse_market(raw: Option<&str>) -> laravel::Result<BillingMarket> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(BillingMarket::International),
        Some(v) => BillingMarket::parse(v).ok_or_else(|| laravel::abort_with(422, "Invalid billing market.")),
    }
}

fn parse_currency(raw: Option<&str>) -> laravel::Result<CurrencyCode> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(CurrencyCode::Usd),
        Some(v) => CurrencyCode::parse(v).ok_or_else(|| laravel::abort_with(422, "Invalid currency code.")),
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
pub struct CuratorListQuery {
    q: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpsertCuratorProfilePayload {
    #[validate(required, max_length(48))]
    handle: String,
    #[validate(required, max_length(120))]
    display_name: String,
    #[validate(max_length(500))]
    bio: Option<String>,
    accepts_fan_support: Option<bool>,
    default_market: Option<String>,
    support_currency: Option<String>,
    suggested_tip_minor: Option<i64>,
    subscriber_monthly_minor: Option<i64>,
    original_content_attested: Option<bool>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct CreateCuratorSupportPayload {
    #[validate(required, max_length(32))]
    support_kind: String,
    #[validate(required, max_length(24))]
    market: String,
    distribution_channel: Option<String>,
    #[validate(required, max_length(32))]
    payment_rail: String,
    amount_minor: Option<i64>,
    #[validate(max_length(280))]
    message: Option<String>,
    #[validate(required, max_length(128))]
    idempotency_key: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct AdminVerifyCuratorPayload {
    #[validate(required, max_length(24))]
    verification_status: String,
    #[validate(required, max_length(255))]
    reason: String,
    #[validate(required)]
    password: Password,
}

pub async fn list_verified(Query(q): Query<CuratorListQuery>) -> laravel::Result<Response> {
    let data = actions::list_verified_curators(q.q.as_deref()).await?;
    json(serde_json::json!({ "data": data }), StatusCode::OK)
}

pub async fn public_page(
    auth: Auth<User>,
    Params(handle): Params<String>,
    billing_cfg: Section<BillingConfig>,
) -> laravel::Result<inertia::Page> {
    let actor = auth.user().await?;
    let curator = actions::get_public_curator_page(actor.as_ref(), &handle, &billing_cfg).await?;
    Ok(inertia::render(
        "Public/Curator",
        inertia::props! {
            "curator" => curator,
            "app_download_url" => "/app",
        },
    ))
}

pub async fn my_profile(user: Authenticated<User>) -> laravel::Result<Response> {
    let studio = actions::get_my_curator_profile(&user).await?;
    json(studio, StatusCode::OK)
}

pub async fn upsert_profile(
    user: Authenticated<User>,
    Valid(input): Valid<UpsertCuratorProfilePayload>,
) -> laravel::Result<Response> {
    let profile = actions::upsert_curator_profile(
        &user,
        UpsertCuratorProfileInput {
            handle: input.handle,
            display_name: input.display_name,
            bio: input.bio,
            accepts_fan_support: input.accepts_fan_support.unwrap_or(false),
            default_market: parse_market(input.default_market.as_deref())?,
            support_currency: parse_currency(input.support_currency.as_deref())?,
            suggested_tip_minor: input.suggested_tip_minor.unwrap_or(0),
            subscriber_monthly_minor: input.subscriber_monthly_minor,
            original_content_attested: input.original_content_attested.unwrap_or(false),
        },
    )
    .await?;
    json(profile, StatusCode::OK)
}

pub async fn support_checkout(
    user: Authenticated<User>,
    Params(handle): Params<String>,
    billing_cfg: Section<BillingConfig>,
    form: laravel::validation::ValidRequest<CreateCuratorSupportPayload>,
) -> laravel::Result<Response> {
    let (input, request) = form.into_parts();
    let fallback = fallback_app_url(&request);
    let order = actions::create_curator_support_order(
        &user,
        &handle,
        CreateCuratorSupportInput {
            support_kind: input.support_kind,
            market: parse_market(Some(&input.market))?,
            distribution_channel: parse_channel(input.distribution_channel.as_deref(), DistributionChannel::WebDirect)?,
            payment_rail: parse_rail(&input.payment_rail)?,
            amount_minor: input.amount_minor,
            message: input.message,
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

pub async fn admin_verify(
    admin: Authenticated<User>,
    Params(id): Params<String>,
    Valid(input): Valid<AdminVerifyCuratorPayload>,
) -> laravel::Result<Response> {
    let updated = actions::admin_verify_curator(
        &admin,
        parse_id(&id)?,
        &input.verification_status,
        &input.reason,
        &input.password,
    )
    .await?;
    json(updated, StatusCode::OK)
}
