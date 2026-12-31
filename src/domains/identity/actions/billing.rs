use crate::config::BillingConfig;
use crate::domains::identity::actions::administrators::{is_administrator, record_audit_event};
use crate::domains::identity::actions::plans::effective_limits;
use crate::domains::identity::dto::billing::{
    ActiveAddonSummary, ActiveSubscriptionSummary, AdminGrantEntitlementDto, BillingCatalogResponse,
    BillingExportSummary, CatalogOfferItem, CheckoutOrderResponse, CreateCheckoutDto, EffectiveEntitlementsResponse,
    IapVerificationResponse, PspWebhookResult, RailAvailability, VerifyIapReceiptDto,
};
use crate::models::{BillingCatalogOffer, User, UserPlan};
use laravel::db;
use laravel::hash::Password;
use ring::hmac;
use roxifile_core::billing::{
    BillingMarket, BillingPeriod, CurrencyCode, DistributionChannel, FeatureGateDecision, GatedFeature, OfferKind,
    PaymentRail, PlanTier, SubscriptionStatus, allowed_rails_for, channel_allows_external_web_checkout,
    evaluate_feature_gate, evaluate_share_link_policy, evaluate_workspace_seat_policy, format_minor_amount,
    is_rail_allowed, rail_requires_store_iap_receipt, rail_supports_psp_webhook, resolve_entitlement_capabilities,
};
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};

const CHECKOUT_TTL_SECONDS: i64 = 1800;
const ZERO_PRIVACY_PENALTY_NOTE: &str = "Core local Telegram drives, on-device music playback, ROXIF001 Vault, and LAN Mesh P2P remain free without requiring consent or a subscription.";

#[derive(Debug, Deserialize)]
struct PspWebhookPayload {
    event_id: String,
    event_type: String,
    order_id: i64,
    provider_reference: Option<String>,
    amount_minor: i64,
    currency: String,
    external_subscription_id: Option<String>,
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

fn decode_hex(raw: &str) -> Option<Vec<u8>> {
    let trimmed = raw.trim();
    let hex = trimmed.strip_prefix("sha256=").unwrap_or(trimmed);
    if hex.is_empty() || !hex.len().is_multiple_of(2) || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut out = Vec::with_capacity(hex.len() / 2);
    for i in (0..hex.len()).step_by(2) {
        let byte = u8::from_str_radix(&hex[i..i + 2], 16).ok()?;
        out.push(byte);
    }
    Some(out)
}

fn verify_hmac_sha256(secret: &str, message: &[u8], signature_hex: &str) -> laravel::Result<()> {
    let Some(sig) = decode_hex(signature_hex) else {
        return Err(laravel::abort_with(401, "Invalid billing signature."));
    };
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes());
    hmac::verify(&key, message, &sig).map_err(|_| laravel::abort_with(401, "Invalid billing signature."))
}

pub fn rail_secret_configured(config: &BillingConfig, rail: PaymentRail) -> bool {
    config.is_rail_configured(rail)
}

pub fn verify_signed_psp_webhook_request(
    rail: PaymentRail,
    raw_body: &[u8],
    signature_hex: &str,
    config: &BillingConfig,
) -> laravel::Result<()> {
    if !rail_supports_psp_webhook(rail) {
        return Err(laravel::abort_with(422, "Payment rail does not accept PSP webhooks."));
    }
    let secret = config
        .webhook_secret_for(rail)
        .ok_or_else(|| laravel::abort_with(503, "Webhook verification secret is not configured."))?;
    verify_hmac_sha256(secret, raw_body, signature_hex)
}

pub async fn verify_admin_actor_with_password(actor: &User, password: &Password) -> laravel::Result<i64> {
    require_admin_password(actor, password).await
}

pub fn billing_sha256_hex(bytes: &[u8]) -> String {
    sha256_hex(bytes)
}

pub fn validate_billing_idempotency_key(raw: &str) -> laravel::Result<String> {
    validate_idempotency_key(raw)
}

pub fn validate_billing_short_token(raw: &str, label: &str, max_len: usize) -> laravel::Result<String> {
    validate_short_token(raw, label, max_len)
}

fn validate_idempotency_key(raw: &str) -> laravel::Result<String> {
    let clean = raw.trim();
    let valid = !clean.is_empty()
        && clean.len() <= 128
        && clean
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.' || b == b':');
    if !valid {
        return Err(laravel::abort_with(422, "Invalid idempotency key."));
    }
    Ok(clean.to_owned())
}

fn validate_short_token(raw: &str, label: &str, max_len: usize) -> laravel::Result<String> {
    let clean = raw.trim();
    if clean.is_empty() || clean.len() > max_len || clean.chars().any(char::is_control) {
        return Err(laravel::abort_with(422, format!("Invalid {label}.")));
    }
    Ok(clean.to_owned())
}

fn duration_days_for_period(period: BillingPeriod) -> Option<i32> {
    match period {
        BillingPeriod::Monthly => Some(30),
        BillingPeriod::Yearly => Some(365),
        BillingPeriod::OneTime => None,
    }
}

async fn require_admin_password(actor: &User, password: &Password) -> laravel::Result<i64> {
    let owner = i64::try_from(actor.id)?;
    if !is_administrator(actor).await? || !laravel::hash::check(password, &actor.password).await {
        return Err(laravel::abort(403));
    }
    let row = db::query!(
        "SELECT u.password FROM users u
         JOIN account_administrators a ON a.user_id = u.id
         WHERE u.id = {owner} AND u.email_verified_at IS NOT NULL
         FOR SHARE OF u, a"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort(403))?;
    if row.try_get::<String>("password")? != actor.password.as_str() {
        return Err(laravel::abort(403));
    }
    Ok(owner)
}

async fn sync_user_plan_for_tier(user_id: i64, tier: PlanTier) -> laravel::Result<()> {
    let slug = tier.user_plan_slug();
    if let Some(plan_id) = UserPlan::query()
        .filter(UserPlan::slug.eq(slug))
        .first()
        .await?
        .map(|p| p.id)
    {
        db::query!("UPDATE users SET plan_id = {plan_id} WHERE id = {user_id}")
            .update()
            .await?;
    }
    Ok(())
}

async fn latest_ai_credit_balance(user_id: i64) -> laravel::Result<i64> {
    let balance = db::query!(
        "SELECT balance_after FROM billing_ai_credit_ledger
         WHERE user_id = {user_id}
         ORDER BY id DESC
         LIMIT 1"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0);
    Ok(balance.max(0))
}

async fn append_ai_credit_entry(
    user_id: i64,
    order_id: Option<i64>,
    entry_kind: &str,
    delta_credits: i64,
    idempotency_key: &str,
    reason: &str,
) -> laravel::Result<i64> {
    if delta_credits == 0 {
        return latest_ai_credit_balance(user_id).await;
    }
    if let Some(existing_balance) = db::query!(
        "SELECT balance_after FROM billing_ai_credit_ledger
         WHERE user_id = {user_id} AND idempotency_key = {idempotency_key}"
    )
    .scalar::<i64>()
    .await?
    {
        return Ok(existing_balance);
    }
    let current = latest_ai_credit_balance(user_id).await?;
    let next = current.checked_add(delta_credits).unwrap_or(-1);
    if next < 0 {
        return Err(laravel::abort_with(402, "Insufficient AI credits balance."));
    }
    db::query!(
        "INSERT INTO billing_ai_credit_ledger
         (user_id, order_id, entry_kind, delta_credits, balance_after, idempotency_key, reason)
         VALUES ({user_id}, {order_id}, {entry_kind}, {delta_credits}, {next}, {idempotency_key}, {reason})"
    )
    .insert()
    .await?;
    Ok(next)
}

#[allow(clippy::too_many_arguments)]
async fn activate_subscription(
    user_id: i64,
    tier: PlanTier,
    market: BillingMarket,
    channel: DistributionChannel,
    rail: PaymentRail,
    period: BillingPeriod,
    seat_count: i32,
    duration_days: Option<i32>,
    external_subscription_id: Option<&str>,
) -> laravel::Result<i64> {
    let tier_s = tier.as_str();
    let market_s = market.as_str();
    let channel_s = channel.as_str();
    let rail_s = rail.as_str();
    let period_s = period.as_str();
    let safe_seats = seat_count.clamp(1, 500);

    // Expire any existing live subscription so the partial unique index stays satisfied.
    db::query!(
        "UPDATE billing_subscriptions
         SET status = 'expired', updated_at = clock_timestamp()
         WHERE user_id = {user_id}
           AND status IN ('active', 'trialing', 'past_due', 'grace_period')"
    )
    .update()
    .await?;

    let sub_id = if let Some(days) = duration_days {
        let clamped_days = days.clamp(1, 3650);
        db::query!(
            "INSERT INTO billing_subscriptions
             (user_id, plan_tier, status, market, distribution_channel, payment_rail, billing_period, seat_count, external_subscription_id, current_period_start, current_period_end)
             VALUES ({user_id}, {tier_s}, 'active', {market_s}, {channel_s}, {rail_s}, {period_s}, {safe_seats}, {external_subscription_id}, clock_timestamp(), clock_timestamp() + make_interval(days => {clamped_days}))
             RETURNING id"
        )
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort_with(500, "Failed to persist subscription."))?
    } else {
        db::query!(
            "INSERT INTO billing_subscriptions
             (user_id, plan_tier, status, market, distribution_channel, payment_rail, billing_period, seat_count, external_subscription_id, current_period_start, current_period_end)
             VALUES ({user_id}, {tier_s}, 'active', {market_s}, {channel_s}, {rail_s}, {period_s}, {safe_seats}, {external_subscription_id}, clock_timestamp(), NULL)
             RETURNING id"
        )
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort_with(500, "Failed to persist subscription."))?
    };

    sync_user_plan_for_tier(user_id, tier).await?;
    Ok(sub_id)
}

async fn grant_s3_edge_addon(
    user_id: i64,
    order_id: Option<i64>,
    addon_sku: &str,
    edge_storage_bytes: i64,
    duration_days: Option<i32>,
) -> laravel::Result<()> {
    if edge_storage_bytes <= 0 {
        return Ok(());
    }
    if let Some(days) = duration_days {
        let clamped_days = days.clamp(1, 3650);
        db::query!(
            "INSERT INTO billing_entitlement_addons
             (user_id, order_id, addon_sku, addon_kind, edge_storage_bytes, status, starts_at, expires_at)
             VALUES ({user_id}, {order_id}, {addon_sku}, 's3_edge_pack', {edge_storage_bytes}, 'active', clock_timestamp(), clock_timestamp() + make_interval(days => {clamped_days}))"
        )
        .insert()
        .await?;
    } else {
        db::query!(
            "INSERT INTO billing_entitlement_addons
             (user_id, order_id, addon_sku, addon_kind, edge_storage_bytes, status, starts_at, expires_at)
             VALUES ({user_id}, {order_id}, {addon_sku}, 's3_edge_pack', {edge_storage_bytes}, 'active', clock_timestamp(), NULL)"
        )
        .insert()
        .await?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn fulfill_offer_for_order(
    user_id: i64,
    order_id: i64,
    offer: &BillingCatalogOffer,
    market: BillingMarket,
    channel: DistributionChannel,
    rail: PaymentRail,
    seat_count: i32,
    external_subscription_id: Option<&str>,
) -> laravel::Result<()> {
    let kind = OfferKind::parse(&offer.kind).ok_or_else(|| laravel::abort_with(422, "Invalid offer kind."))?;
    let period =
        BillingPeriod::parse(&offer.billing_period).ok_or_else(|| laravel::abort_with(422, "Invalid period."))?;
    let duration_days = duration_days_for_period(period);

    match kind {
        OfferKind::PlanSubscription => {
            let tier = offer
                .plan_tier
                .as_deref()
                .and_then(PlanTier::parse)
                .ok_or_else(|| laravel::abort_with(422, "Offer is missing a valid plan tier."))?;
            let effective_seats = seat_count.max(offer.seats_included);
            activate_subscription(
                user_id,
                tier,
                market,
                channel,
                rail,
                period,
                effective_seats,
                duration_days,
                external_subscription_id,
            )
            .await?;
        }
        OfferKind::S3EdgePack => {
            grant_s3_edge_addon(
                user_id,
                Some(order_id),
                &offer.sku,
                offer.edge_storage_bytes,
                duration_days,
            )
            .await?;
        }
        OfferKind::AiCreditPack => {
            let idem = format!("order:{order_id}:ai_credits");
            let reason = format!("Purchased AI credit pack {}", offer.sku);
            append_ai_credit_entry(
                user_id,
                Some(order_id),
                "purchase",
                offer.ai_credits_grant,
                &idem,
                &reason,
            )
            .await?;
        }
    }
    Ok(())
}

pub async fn list_catalog_offers(
    market: BillingMarket,
    channel: DistributionChannel,
    config: &BillingConfig,
) -> laravel::Result<BillingCatalogResponse> {
    let market_s = market.as_str();
    let rows = BillingCatalogOffer::query()
        .filter(BillingCatalogOffer::market.eq(market_s) & BillingCatalogOffer::active.eq(true))
        .order_by(BillingCatalogOffer::id)
        .get()
        .await?;

    let allowed_rails = allowed_rails_for(market, channel)
        .iter()
        .copied()
        .map(|rail| RailAvailability {
            rail,
            status: if config.is_rail_configured(rail) {
                "configured"
            } else {
                "awaiting_psp_credentials"
            },
            requires_store_iap_receipt: rail_requires_store_iap_receipt(rail),
        })
        .collect();

    let mut offers = Vec::with_capacity(rows.len());
    for row in rows {
        let Some(kind) = OfferKind::parse(&row.kind) else {
            continue;
        };
        let Some(billing_period) = BillingPeriod::parse(&row.billing_period) else {
            continue;
        };
        let Some(row_market) = BillingMarket::parse(&row.market) else {
            continue;
        };
        let Some(currency) = CurrencyCode::parse(&row.currency) else {
            continue;
        };
        offers.push(CatalogOfferItem {
            sku: row.sku,
            kind,
            plan_tier: row.plan_tier.as_deref().and_then(PlanTier::parse),
            billing_period,
            market: row_market,
            currency,
            unit_amount_minor: row.unit_amount_minor,
            formatted_price: format_minor_amount(currency, row.unit_amount_minor),
            edge_storage_bytes: row.edge_storage_bytes.to_string(),
            ai_credits_grant: row.ai_credits_grant,
            seats_included: row.seats_included,
        });
    }

    Ok(BillingCatalogResponse {
        market,
        distribution_channel: channel,
        channel_allows_external_web_checkout: channel_allows_external_web_checkout(channel),
        allowed_rails,
        offers,
        zero_privacy_penalty_note: ZERO_PRIVACY_PENALTY_NOTE,
    })
}

pub async fn effective_entitlements(user_id: i64) -> laravel::Result<EffectiveEntitlementsResponse> {
    if user_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid user identifier."));
    }

    // Reconcile expired subscriptions and add-ons before projecting active state.
    let expired_rows = db::query!(
        "UPDATE billing_subscriptions
         SET status = 'expired', updated_at = clock_timestamp()
         WHERE user_id = {user_id}
           AND status IN ('active', 'trialing', 'past_due', 'grace_period')
           AND current_period_end IS NOT NULL
           AND current_period_end <= clock_timestamp()
         RETURNING id"
    )
    .select()
    .await?;
    if !expired_rows.is_empty() {
        db::query!("UPDATE users SET plan_id = NULL WHERE id = {user_id}")
            .update()
            .await?;
    }

    db::query!(
        "UPDATE billing_entitlement_addons
         SET status = 'expired', updated_at = clock_timestamp()
         WHERE user_id = {user_id}
           AND status = 'active'
           AND expires_at IS NOT NULL
           AND expires_at <= clock_timestamp()"
    )
    .update()
    .await?;

    let limits = effective_limits(user_id).await?;
    let plan_slug_tier = PlanTier::from_plan_slug(&limits.plan_slug);

    let sub_row = db::query!(
        "SELECT id, plan_tier, status, market, distribution_channel, payment_rail, billing_period, seat_count,
                floor(extract(epoch FROM current_period_start))::bigint AS start_unix,
                floor(extract(epoch FROM current_period_end))::bigint AS end_unix,
                cancel_at_period_end,
                floor(extract(epoch FROM canceled_at))::bigint AS canceled_unix
         FROM billing_subscriptions
         WHERE user_id = {user_id}
           AND status IN ('active', 'trialing', 'past_due', 'grace_period')
         ORDER BY id DESC
         LIMIT 1"
    )
    .select_one()
    .await?;

    let subscription = if let Some(row) = sub_row {
        let plan_tier = PlanTier::parse(&row.try_get::<String>("plan_tier")?).unwrap_or(PlanTier::Free);
        let status = SubscriptionStatus::parse(&row.try_get::<String>("status")?).unwrap_or(SubscriptionStatus::Active);
        let market = BillingMarket::parse(&row.try_get::<String>("market")?).unwrap_or(BillingMarket::International);
        let distribution_channel = DistributionChannel::parse(&row.try_get::<String>("distribution_channel")?)
            .unwrap_or(DistributionChannel::WebDirect);
        let payment_rail =
            PaymentRail::parse(&row.try_get::<String>("payment_rail")?).unwrap_or(PaymentRail::AdminGrant);
        let billing_period =
            BillingPeriod::parse(&row.try_get::<String>("billing_period")?).unwrap_or(BillingPeriod::Monthly);
        Some(ActiveSubscriptionSummary {
            id: row.try_get::<i64>("id")?.to_string(),
            plan_tier,
            status,
            market,
            distribution_channel,
            payment_rail,
            billing_period,
            seat_count: row.try_get("seat_count")?,
            current_period_start_unix: row.try_get::<i64>("start_unix")?.to_string(),
            current_period_end_unix: row.try_get::<Option<i64>>("end_unix")?.map(|v| v.to_string()),
            cancel_at_period_end: row.try_get("cancel_at_period_end")?,
            canceled_at_unix: row.try_get::<Option<i64>>("canceled_unix")?.map(|v| v.to_string()),
        })
    } else {
        None
    };

    let addon_rows = db::query!(
        "SELECT id, addon_sku, addon_kind, edge_storage_bytes, status,
                floor(extract(epoch FROM starts_at))::bigint AS starts_unix,
                floor(extract(epoch FROM expires_at))::bigint AS expires_unix
         FROM billing_entitlement_addons
         WHERE user_id = {user_id} AND status = 'active'
         ORDER BY id DESC
         LIMIT 50"
    )
    .select()
    .await?;

    let mut addon_edge_total: i64 = 0;
    let mut active_addons = Vec::with_capacity(addon_rows.len());
    for row in addon_rows {
        let bytes: i64 = row.try_get("edge_storage_bytes")?;
        addon_edge_total = addon_edge_total.saturating_add(bytes.max(0));
        active_addons.push(ActiveAddonSummary {
            id: row.try_get::<i64>("id")?.to_string(),
            addon_sku: row.try_get("addon_sku")?,
            addon_kind: row.try_get("addon_kind")?,
            edge_storage_bytes: bytes.to_string(),
            status: row.try_get("status")?,
            starts_at_unix: row.try_get::<i64>("starts_unix")?.to_string(),
            expires_at_unix: row.try_get::<Option<i64>>("expires_unix")?.map(|v| v.to_string()),
        });
    }

    let ai_credits_balance = latest_ai_credit_balance(user_id).await?;
    let sub_tier = subscription
        .as_ref()
        .filter(|s| s.status.grants_access())
        .map_or(PlanTier::Free, |s| s.plan_tier);
    let effective_tier = sub_tier.max(plan_slug_tier);
    let seat_count = subscription.as_ref().map_or(1, |s| s.seat_count);
    let capabilities =
        resolve_entitlement_capabilities(effective_tier, seat_count, addon_edge_total, ai_credits_balance);

    let gates_enforced = billing_gates_enforced();
    Ok(EffectiveEntitlementsResponse {
        effective_tier,
        gates_enforced,
        free_launch_mode: !gates_enforced,
        limits,
        capabilities,
        subscription,
        active_addons,
    })
}

pub fn billing_gates_enforced() -> bool {
    laravel::config().section::<BillingConfig>().enforce_gates
}

fn gate_error(decision: &FeatureGateDecision) -> laravel::Error {
    laravel::abort_with(
        402,
        format!(
            "Feature '{}' requires '{}' ({}). Core local drives, ROXIF001 Vault, LAN P2P, and privacy rights remain free.",
            decision.feature.as_str(),
            decision.required_tier.as_str(),
            decision.reason_code
        ),
    )
}

pub async fn require_feature_gate(user_id: i64, feature: GatedFeature) -> laravel::Result<FeatureGateDecision> {
    if !billing_gates_enforced() {
        let caps = resolve_entitlement_capabilities(PlanTier::Free, 1, 0, 0);
        return Ok(evaluate_feature_gate(&caps, feature, false));
    }
    let eff = effective_entitlements(user_id).await?;
    let decision = evaluate_feature_gate(&eff.capabilities, feature, true);
    if !decision.allowed {
        return Err(gate_error(&decision));
    }
    Ok(decision)
}

pub async fn require_share_link_entitlement(
    user_id: i64,
    expires_in_seconds: Option<i64>,
    has_password: bool,
    max_downloads: Option<i32>,
) -> laravel::Result<FeatureGateDecision> {
    if !billing_gates_enforced() {
        let caps = resolve_entitlement_capabilities(PlanTier::Free, 1, 0, 0);
        return Ok(evaluate_share_link_policy(
            &caps,
            expires_in_seconds,
            has_password,
            max_downloads,
            false,
        ));
    }
    let eff = effective_entitlements(user_id).await?;
    let decision = evaluate_share_link_policy(&eff.capabilities, expires_in_seconds, has_password, max_downloads, true);
    if !decision.allowed {
        return Err(gate_error(&decision));
    }
    Ok(decision)
}

pub async fn require_workspace_entitlement(
    user_id: i64,
    projected_seats: i32,
    encrypted: bool,
) -> laravel::Result<FeatureGateDecision> {
    if !billing_gates_enforced() {
        let caps = resolve_entitlement_capabilities(PlanTier::Free, 1, 0, 0);
        return Ok(evaluate_workspace_seat_policy(&caps, projected_seats, encrypted, false));
    }
    let eff = effective_entitlements(user_id).await?;
    let decision = evaluate_workspace_seat_policy(&eff.capabilities, projected_seats, encrypted, true);
    if !decision.allowed {
        return Err(gate_error(&decision));
    }
    Ok(decision)
}

/// Checks hosted AI entitlement outside any DB transaction; Free accounts with AI credits consume 1 credit.
pub async fn require_hosted_ai_or_consume_credit(user_id: i64, operation: &str) -> laravel::Result<()> {
    if !billing_gates_enforced() {
        return Ok(());
    }
    let eff = effective_entitlements(user_id).await?;
    if eff.effective_tier != PlanTier::Free {
        return Ok(());
    }
    if eff.capabilities.ai_credits_balance > 0 {
        let mut nonce = [0u8; 16];
        getrandom::fill(&mut nonce).map_err(|_| std::io::Error::other("randomness unavailable"))?;
        let mut hex = String::with_capacity(32);
        for b in nonce {
            use std::fmt::Write as _;
            let _ = write!(hex, "{b:02x}");
        }
        let idem = format!("ai-gate:{operation}:{hex}");
        consume_ai_credits(user_id, 1, &idem, operation).await?;
        return Ok(());
    }
    let decision = evaluate_feature_gate(&eff.capabilities, GatedFeature::HostedAiAndMcp, true);
    Err(gate_error(&decision))
}

pub async fn billing_export_summary(user_id: i64) -> laravel::Result<BillingExportSummary> {
    let eff = effective_entitlements(user_id).await?;
    Ok(BillingExportSummary {
        plan_tier: eff.effective_tier.as_str().to_owned(),
        subscription_status: eff.subscription.as_ref().map(|s| s.status.as_str().to_owned()),
        s3_edge_storage_bytes: eff.capabilities.s3_edge_storage_bytes.to_string(),
        ai_credits_balance: eff.capabilities.ai_credits_balance,
        active_addons_count: eff.active_addons.len(),
    })
}

pub async fn create_checkout_order(
    actor: &User,
    dto: CreateCheckoutDto,
    config: &BillingConfig,
    fallback_app_url: &str,
) -> laravel::Result<CheckoutOrderResponse> {
    let owner = i64::try_from(actor.id)?;
    let sku = validate_short_token(&dto.offer_sku, "offer SKU", 80)?;
    let idem_key = validate_idempotency_key(&dto.idempotency_key)?;
    if !(1..=500).contains(&dto.seat_count) {
        return Err(laravel::abort_with(422, "Seat count must be between 1 and 500."));
    }
    if !is_rail_allowed(dto.market, dto.distribution_channel, dto.payment_rail) {
        return Err(laravel::abort_with(
            422,
            "Selected payment rail is not permitted for this market and distribution channel.",
        ));
    }
    if !config.is_rail_configured(dto.payment_rail) {
        return Err(laravel::abort_with(
            503,
            "Selected payment gateway is not configured on this server.",
        ));
    }

    let offer = BillingCatalogOffer::query()
        .filter(BillingCatalogOffer::sku.eq(&sku) & BillingCatalogOffer::active.eq(true))
        .first()
        .await?
        .ok_or_else(|| laravel::abort_with(404, "Billing offer not found."))?;
    let offer_market =
        BillingMarket::parse(&offer.market).ok_or_else(|| laravel::abort_with(422, "Invalid offer market."))?;
    if offer_market != dto.market {
        return Err(laravel::abort_with(
            422,
            "Selected offer does not belong to the requested billing market.",
        ));
    }
    let currency =
        CurrencyCode::parse(&offer.currency).ok_or_else(|| laravel::abort_with(422, "Invalid offer currency."))?;
    let seat_count = dto.seat_count.max(offer.seats_included);
    let amount_minor = if offer.plan_tier.as_deref() == Some("workspaces") && seat_count > offer.seats_included {
        let extra = i64::from(seat_count - offer.seats_included);
        let per_extra = offer.unit_amount_minor / i64::from(offer.seats_included.max(1));
        offer.unit_amount_minor.saturating_add(per_extra.saturating_mul(extra))
    } else {
        offer.unit_amount_minor
    };

    let base_url = config
        .checkout_base_url()
        .unwrap_or_else(|| fallback_app_url.trim_end_matches('/').to_owned());

    let (order_id, status, checkout_url, expires_unix, replay) = db::transaction(async |_| {
        db::query!("SELECT id FROM users WHERE id = {owner} FOR UPDATE")
            .select_one()
            .await?
            .ok_or_else(|| laravel::abort_with(404, "Account not found."))?;

        if let Some(existing) = db::query!(
            "SELECT id, offer_sku, market, distribution_channel, payment_rail, seat_count, status, checkout_url,
                    floor(extract(epoch FROM expires_at))::bigint AS expires_unix
             FROM billing_checkout_orders
             WHERE user_id = {owner} AND idempotency_key = {idem_key}"
        )
        .select_one()
        .await?
        {
            let ex_sku: String = existing.try_get("offer_sku")?;
            let ex_market: String = existing.try_get("market")?;
            let ex_channel: String = existing.try_get("distribution_channel")?;
            let ex_rail: String = existing.try_get("payment_rail")?;
            let ex_seats: i32 = existing.try_get("seat_count")?;
            if ex_sku != sku
                || ex_market != dto.market.as_str()
                || ex_channel != dto.distribution_channel.as_str()
                || ex_rail != dto.payment_rail.as_str()
                || ex_seats != seat_count
            {
                return Err(laravel::abort_with(
                    409,
                    "Idempotency key was already used with different checkout parameters.",
                ));
            }
            return Ok((
                existing.try_get::<i64>("id")?,
                existing.try_get::<String>("status")?,
                existing.try_get::<Option<String>>("checkout_url")?,
                existing.try_get::<Option<i64>>("expires_unix")?,
                true,
            ));
        }

        let market_s = dto.market.as_str();
        let channel_s = dto.distribution_channel.as_str();
        let rail_s = dto.payment_rail.as_str();
        let currency_s = currency.as_str();

        let order_row = db::query!(
            "INSERT INTO billing_checkout_orders
             (user_id, offer_sku, idempotency_key, market, distribution_channel, payment_rail, currency, amount_minor, seat_count, status, expires_at)
             VALUES ({owner}, {sku}, {idem_key}, {market_s}, {channel_s}, {rail_s}, {currency_s}, {amount_minor}, {seat_count}, 'pending', clock_timestamp() + make_interval(secs => {CHECKOUT_TTL_SECONDS}))
             RETURNING id, floor(extract(epoch FROM expires_at))::bigint AS expires_unix"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort_with(500, "Failed to create checkout order."))?;

        let order_id: i64 = order_row.try_get("id")?;
        let expires_unix: Option<i64> = order_row.try_get("expires_unix")?;
        let checkout_url = if channel_allows_external_web_checkout(dto.distribution_channel)
            && !rail_requires_store_iap_receipt(dto.payment_rail)
        {
            let url = format!("{base_url}/billing/checkout/{rail_s}/{order_id}");
            db::query!("UPDATE billing_checkout_orders SET checkout_url = {url} WHERE id = {order_id}")
                .update()
                .await?;
            Some(url)
        } else {
            None
        };

        record_audit_event(
            Some(owner),
            Some(owner),
            "billing_checkout_created",
            "Created billing checkout order",
            json!({
                "order_id": order_id,
                "offer_sku": sku,
                "market": market_s,
                "channel": channel_s,
                "rail": rail_s,
                "amount_minor": amount_minor,
                "currency": currency_s,
            }),
        )
        .await?;

        Ok::<_, laravel::Error>((order_id, "pending".to_owned(), checkout_url, expires_unix, false))
    })
    .await?;

    Ok(CheckoutOrderResponse {
        order_id: order_id.to_string(),
        offer_sku: sku,
        status,
        market: dto.market,
        distribution_channel: dto.distribution_channel,
        payment_rail: dto.payment_rail,
        currency,
        amount_minor,
        formatted_amount: format_minor_amount(currency, amount_minor),
        seat_count,
        checkout_url,
        expires_at_unix: expires_unix.map(|v| v.to_string()),
        idempotent_replay: replay,
    })
}

pub async fn process_signed_psp_webhook(
    rail: PaymentRail,
    raw_body: &[u8],
    signature_hex: &str,
    config: &BillingConfig,
) -> laravel::Result<PspWebhookResult> {
    if !rail_supports_psp_webhook(rail) {
        return Err(laravel::abort_with(422, "Payment rail does not accept PSP webhooks."));
    }
    let secret = config
        .webhook_secret_for(rail)
        .ok_or_else(|| laravel::abort_with(503, "Webhook verification secret is not configured."))?;
    verify_hmac_sha256(secret, raw_body, signature_hex)?;

    let payload: PspWebhookPayload =
        serde_json::from_slice(raw_body).map_err(|_| laravel::abort_with(422, "Invalid webhook JSON payload."))?;
    let event_id = validate_short_token(&payload.event_id, "event_id", 160)?;
    let event_type = validate_short_token(&payload.event_type, "event_type", 64)?;
    let payload_sha = sha256_hex(raw_body);
    let rail_s = rail.as_str();

    db::transaction(async |_| {
        let inserted = db::query!(
            "INSERT INTO billing_webhook_events
             (payment_rail, external_event_id, event_type, payload_sha256, signature_verified)
             VALUES ({rail_s}, {event_id}, {event_type}, {payload_sha}, TRUE)
             ON CONFLICT (payment_rail, external_event_id) DO NOTHING
             RETURNING id"
        )
        .scalar::<i64>()
        .await?;
        if inserted.is_none() {
            return Ok(PspWebhookResult {
                accepted: true,
                already_processed: true,
                order_id: Some(payload.order_id.to_string()),
                status: "duplicate".to_owned(),
            });
        }

        let order_id_param = payload.order_id;
        let order_row = db::query!(
            "SELECT id, user_id, offer_sku, market, distribution_channel, payment_rail, currency, amount_minor, seat_count, status
             FROM billing_checkout_orders
             WHERE id = {order_id_param}
             FOR UPDATE"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort_with(404, "Checkout order not found."))?;

        let order_rail: String = order_row.try_get("payment_rail")?;
        let order_currency: String = order_row.try_get("currency")?;
        let order_amount: i64 = order_row.try_get("amount_minor")?;
        let order_status: String = order_row.try_get("status")?;
        if order_rail != rail_s
            || order_currency != payload.currency.trim().to_ascii_uppercase()
            || order_amount != payload.amount_minor
        {
            return Err(laravel::abort_with(
                422,
                "Webhook payment details do not match checkout order.",
            ));
        }

        let order_user_id: i64 = order_row.try_get("user_id")?;
        let offer_sku: String = order_row.try_get("offer_sku")?;
        let market_s: String = order_row.try_get("market")?;
        let channel_s: String = order_row.try_get("distribution_channel")?;
        let seat_count: i32 = order_row.try_get("seat_count")?;
        let order_id: i64 = order_row.try_get("id")?;

        let is_success = matches!(
            event_type.as_str(),
            "payment.succeeded" | "payment.completed" | "checkout.session.completed"
        );
        let is_failure = matches!(event_type.as_str(), "payment.failed" | "payment.expired");

        if is_success && order_status == "pending" {
            let offer = BillingCatalogOffer::query()
                .filter(BillingCatalogOffer::sku.eq(&offer_sku))
                .first()
                .await?
                .ok_or_else(|| laravel::abort_with(404, "Billing offer missing."))?;
            let market = BillingMarket::parse(&market_s).unwrap_or(BillingMarket::International);
            let channel = DistributionChannel::parse(&channel_s).unwrap_or(DistributionChannel::WebDirect);

            fulfill_offer_for_order(
                order_user_id,
                order_id,
                &offer,
                market,
                channel,
                rail,
                seat_count,
                payload.external_subscription_id.as_deref(),
            )
            .await?;

            let provider_ref = payload.provider_reference.as_deref();
            db::query!(
                "UPDATE billing_checkout_orders
                 SET status = 'completed',
                     provider_reference = COALESCE({provider_ref}, provider_reference),
                     completed_at = clock_timestamp(),
                     updated_at = clock_timestamp()
                 WHERE id = {order_id}"
            )
            .update()
            .await?;

            record_audit_event(
                None,
                Some(order_user_id),
                "billing_order_completed",
                "Verified PSP webhook completed checkout order",
                json!({
                    "order_id": order_id,
                    "offer_sku": offer_sku,
                    "payment_rail": rail_s,
                    "event_id": event_id,
                }),
            )
            .await?;

            return Ok(PspWebhookResult {
                accepted: true,
                already_processed: false,
                order_id: Some(order_id.to_string()),
                status: "completed".to_owned(),
            });
        }

        if is_failure && order_status == "pending" {
            let next_status = if event_type == "payment.expired" {
                "expired"
            } else {
                "failed"
            };
            db::query!(
                "UPDATE billing_checkout_orders
                 SET status = {next_status}, updated_at = clock_timestamp()
                 WHERE id = {order_id}"
            )
            .update()
            .await?;
            return Ok(PspWebhookResult {
                accepted: true,
                already_processed: false,
                order_id: Some(order_id.to_string()),
                status: next_status.to_owned(),
            });
        }

        Ok(PspWebhookResult {
            accepted: true,
            already_processed: false,
            order_id: Some(order_id.to_string()),
            status: order_status,
        })
    })
    .await
}

pub async fn verify_store_iap_receipt(
    actor: &User,
    dto: VerifyIapReceiptDto,
    config: &BillingConfig,
) -> laravel::Result<IapVerificationResponse> {
    let owner = i64::try_from(actor.id)?;
    let sku = validate_short_token(&dto.offer_sku, "offer SKU", 80)?;
    let tx_id = validate_short_token(&dto.transaction_id, "transaction_id", 160)?;
    let purchase_token = validate_short_token(&dto.purchase_token, "purchase_token", 1024)?;
    if !(1..=500).contains(&dto.seat_count) {
        return Err(laravel::abort_with(422, "Seat count must be between 1 and 500."));
    }
    if !rail_requires_store_iap_receipt(dto.payment_rail)
        || !is_rail_allowed(dto.market, dto.distribution_channel, dto.payment_rail)
    {
        return Err(laravel::abort_with(
            422,
            "Selected store IAP rail is not valid for this market and distribution channel.",
        ));
    }
    let secret = config
        .iap_verification_secret()
        .ok_or_else(|| laravel::abort_with(503, "Store IAP verification secret is not configured."))?;
    let rail_s = dto.payment_rail.as_str();
    let signed_payload = format!("{rail_s}|{sku}|{tx_id}|{purchase_token}");
    verify_hmac_sha256(secret, signed_payload.as_bytes(), &dto.signature_hex)?;

    let receipt_sha = sha256_hex(format!("{rail_s}|{tx_id}|{purchase_token}").as_bytes());
    let idem_key = format!("iap:{rail_s}:{tx_id}");

    let (order_id, status, replay) = db::transaction(async |_| {
        db::query!("SELECT id FROM users WHERE id = {owner} FOR UPDATE")
            .select_one()
            .await?
            .ok_or_else(|| laravel::abort_with(404, "Account not found."))?;

        if let Some(existing) = db::query!(
            "SELECT id, user_id, status FROM billing_checkout_orders
             WHERE payment_rail = {rail_s} AND receipt_sha256 = {receipt_sha}
             FOR UPDATE"
        )
        .select_one()
        .await?
        {
            let existing_owner: i64 = existing.try_get("user_id")?;
            if existing_owner != owner {
                return Err(laravel::abort_with(
                    409,
                    "This store receipt has already been redeemed by another account.",
                ));
            }
            return Ok((existing.try_get::<i64>("id")?, existing.try_get::<String>("status")?, true));
        }

        let offer = BillingCatalogOffer::query()
            .filter(BillingCatalogOffer::sku.eq(&sku) & BillingCatalogOffer::active.eq(true))
            .first()
            .await?
            .ok_or_else(|| laravel::abort_with(404, "Billing offer not found."))?;
        let offer_market =
            BillingMarket::parse(&offer.market).ok_or_else(|| laravel::abort_with(422, "Invalid offer market."))?;
        if offer_market != dto.market {
            return Err(laravel::abort_with(
                422,
                "Selected offer does not match the requested billing market.",
            ));
        }
        let seat_count = dto.seat_count.max(offer.seats_included);
        let market_s = dto.market.as_str();
        let channel_s = dto.distribution_channel.as_str();
        let currency_s = offer.currency.as_str();
        let amount_minor = offer.unit_amount_minor;

        let order_id = db::query!(
            "INSERT INTO billing_checkout_orders
             (user_id, offer_sku, idempotency_key, market, distribution_channel, payment_rail, currency, amount_minor, seat_count, status, provider_reference, receipt_sha256, completed_at)
             VALUES ({owner}, {sku}, {idem_key}, {market_s}, {channel_s}, {rail_s}, {currency_s}, {amount_minor}, {seat_count}, 'completed', {tx_id}, {receipt_sha}, clock_timestamp())
             RETURNING id"
        )
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort_with(500, "Failed to record IAP order."))?;

        fulfill_offer_for_order(
            owner,
            order_id,
            &offer,
            dto.market,
            dto.distribution_channel,
            dto.payment_rail,
            seat_count,
            Some(&tx_id),
        )
        .await?;

        record_audit_event(
            Some(owner),
            Some(owner),
            "billing_iap_verified",
            "Verified store IAP receipt and granted entitlement",
            json!({
                "order_id": order_id,
                "offer_sku": sku,
                "payment_rail": rail_s,
            }),
        )
        .await?;

        Ok::<_, laravel::Error>((order_id, "completed".to_owned(), false))
    })
    .await?;

    let entitlements = effective_entitlements(owner).await?;
    Ok(IapVerificationResponse {
        order_id: order_id.to_string(),
        status,
        idempotent_replay: replay,
        entitlements,
    })
}

pub async fn consume_ai_credits(
    user_id: i64,
    amount: i64,
    idempotency_key: &str,
    reason: &str,
) -> laravel::Result<i64> {
    if amount <= 0 {
        return Err(laravel::abort_with(422, "Credit consumption amount must be positive."));
    }
    let idem_key = validate_idempotency_key(idempotency_key)?;
    let clean_reason = validate_short_token(reason, "reason", 255)?;

    db::transaction(async |_| {
        db::query!("SELECT id FROM users WHERE id = {user_id} FOR UPDATE")
            .select_one()
            .await?
            .ok_or_else(|| laravel::abort_with(404, "Account not found."))?;
        append_ai_credit_entry(user_id, None, "consume", -amount, &idem_key, &clean_reason).await
    })
    .await
}

pub async fn cancel_subscription(actor: &User) -> laravel::Result<EffectiveEntitlementsResponse> {
    let owner = i64::try_from(actor.id)?;
    db::transaction(async |_| {
        let updated_id = db::query!(
            "UPDATE billing_subscriptions
             SET cancel_at_period_end = TRUE,
                 canceled_at = COALESCE(canceled_at, clock_timestamp()),
                 updated_at = clock_timestamp()
             WHERE user_id = {owner}
               AND status IN ('active', 'trialing', 'past_due', 'grace_period')
             RETURNING id"
        )
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort_with(404, "No active subscription found."))?;

        record_audit_event(
            Some(owner),
            Some(owner),
            "billing_subscription_canceled",
            "User scheduled subscription cancellation at period end",
            json!({ "subscription_id": updated_id }),
        )
        .await?;
        Ok::<_, laravel::Error>(())
    })
    .await?;

    effective_entitlements(owner).await
}

pub async fn admin_grant_entitlement(
    admin_actor: &User,
    target_user_id: i64,
    dto: AdminGrantEntitlementDto,
    password: &Password,
) -> laravel::Result<EffectiveEntitlementsResponse> {
    if target_user_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid user identifier."));
    }
    let clean_reason = validate_short_token(&dto.reason, "reason", 255)?;
    let has_grant = dto.plan_tier.is_some()
        || dto.edge_storage_bytes.is_some_and(|v| v > 0)
        || dto.ai_credits_delta.is_some_and(|v| v != 0);
    if !has_grant {
        return Err(laravel::abort_with(
            422,
            "Provide a plan tier, S3 Edge storage grant, or AI credit delta.",
        ));
    }

    db::transaction(async |_| {
        let admin_id = require_admin_password(admin_actor, password).await?;
        let target_exists = db::query!("SELECT id FROM users WHERE id = {target_user_id} FOR UPDATE")
            .select_one()
            .await?
            .is_some();
        if !target_exists {
            return Err(laravel::abort_with(404, "Target user not found."));
        }
        let target_is_admin =
            db::query!("SELECT EXISTS (SELECT 1 FROM account_administrators WHERE user_id = {target_user_id})")
                .scalar::<bool>()
                .await?
                .unwrap_or(false);
        if target_is_admin && target_user_id != admin_id {
            return Err(laravel::abort_with(
                403,
                "Cannot modify entitlements of a peer administrator.",
            ));
        }

        if let Some(tier) = dto.plan_tier {
            let days = dto
                .duration_days
                .or_else(|| duration_days_for_period(dto.billing_period));
            activate_subscription(
                target_user_id,
                tier,
                BillingMarket::International,
                DistributionChannel::WebDirect,
                PaymentRail::AdminGrant,
                dto.billing_period,
                dto.seat_count,
                days,
                None,
            )
            .await?;
        }

        if let Some(bytes) = dto.edge_storage_bytes
            && bytes > 0
        {
            grant_s3_edge_addon(target_user_id, None, "admin_s3_edge_grant", bytes, dto.duration_days).await?;
        }

        if let Some(delta) = dto.ai_credits_delta
            && delta != 0
        {
            let kind = if delta > 0 { "grant" } else { "adjustment" };
            let nonce = laravel::now().timestamp().as_nanosecond();
            let idem = format!("admin:{admin_id}:{target_user_id}:{nonce}");
            append_ai_credit_entry(target_user_id, None, kind, delta, &idem, &clean_reason).await?;
        }

        record_audit_event(
            Some(admin_id),
            Some(target_user_id),
            "administrator_entitlement_granted",
            "Administrator granted billing entitlement",
            json!({
                "plan_tier": dto.plan_tier.map(|t| t.as_str()),
                "edge_storage_bytes": dto.edge_storage_bytes,
                "ai_credits_delta": dto.ai_credits_delta,
                "reason": clean_reason,
            }),
        )
        .await?;
        Ok::<_, laravel::Error>(())
    })
    .await?;

    effective_entitlements(target_user_id).await
}
