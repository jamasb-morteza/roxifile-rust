//! Paywalled Share Links & Creator File Packs for attested original/authorized content.
use crate::config::BillingConfig;
use crate::domains::identity;
use crate::domains::sharing::dto::creator_offers::{
    CreateCreatorOfferInput, CreateCreatorPurchaseInput, CreatorOfferSummary, CreatorPurchaseOrderResponse,
    PaywallPitchSummary, PublicCreatorPackPreview,
};
use crate::models::{SharingCreatorOffer, SharingCreatorOfferPolicy, User};
use laravel::auth::Authorizable;
use laravel::db;
use laravel::hash::Password;
use roxifile_core::billing::{
    BillingMarket, CREATOR_PACK_PLATFORM_FEE_BPS, CreatorMonetizationKind, CurrencyCode, DistributionChannel,
    PaymentRail, calculate_creator_fee_breakdown, channel_allows_external_web_checkout, format_minor_amount,
    is_rail_allowed, rail_requires_store_iap_receipt, validate_creator_price_minor,
};
use serde_json::json;

fn validate_slug(raw: &str) -> laravel::Result<String> {
    let clean = raw.trim().to_ascii_lowercase();
    if !(3..=64).contains(&clean.len()) {
        return Err(laravel::abort_with(
            422,
            "Offer slug must be between 3 and 64 characters.",
        ));
    }
    let bytes = clean.as_bytes();
    if !bytes[0].is_ascii_alphanumeric() || !bytes[bytes.len() - 1].is_ascii_alphanumeric() {
        return Err(laravel::abort_with(
            422,
            "Offer slug must start and end with a letter or digit.",
        ));
    }
    if !bytes
        .iter()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
        || clean.contains("--")
    {
        return Err(laravel::abort_with(
            422,
            "Offer slug may contain only lowercase letters, digits, and single hyphens.",
        ));
    }
    Ok(clean)
}

fn validate_text(raw: &str, max_chars: usize, label: &str, allow_empty: bool) -> laravel::Result<String> {
    let trimmed = raw.trim();
    if !allow_empty && trimmed.is_empty() {
        return Err(laravel::abort_with(422, format!("{label} is required.")));
    }
    if trimmed.chars().count() > max_chars || trimmed.chars().any(|c| c.is_control() && c != '\n') {
        return Err(laravel::abort_with(422, format!("Invalid {label}.")));
    }
    Ok(trimmed.to_owned())
}

fn map_offer_row(row: &laravel::db::Row) -> laravel::Result<CreatorOfferSummary> {
    let currency_s: String = row.try_get("currency")?;
    let currency = CurrencyCode::parse(&currency_s).unwrap_or(CurrencyCode::Usd);
    let price_minor: i64 = row.try_get("price_minor")?;
    let creator_net_minor: i64 = row.try_get("creator_net_minor")?;
    Ok(CreatorOfferSummary {
        id: row.try_get::<i64>("id")?.to_string(),
        share_link_id: row.try_get::<i64>("share_link_id")?.to_string(),
        offer_kind: row.try_get("offer_kind")?,
        slug: row.try_get("slug")?,
        title: row.try_get("title")?,
        description: row.try_get("description")?,
        market: row.try_get("market")?,
        currency: currency_s,
        price_minor,
        formatted_price: format_minor_amount(currency, price_minor),
        platform_fee_bps: row.try_get("platform_fee_bps")?,
        active: row.try_get("active")?,
        sales_count: row.try_get("sales_count")?,
        creator_net_minor,
        formatted_creator_net: format_minor_amount(currency, creator_net_minor),
        created_at_unix: row.try_get::<i64>("created_unix")?.to_string(),
    })
}

pub async fn get_active_offer_for_share_link(share_link_id: i64) -> laravel::Result<Option<PaywallPitchSummary>> {
    let row = db::query!(
        "SELECT id, slug, offer_kind, title, market, currency, price_minor, platform_fee_bps
         FROM sharing_creator_offers
         WHERE share_link_id = {share_link_id} AND active = true"
    )
    .select_one()
    .await?;
    let Some(r) = row else {
        return Ok(None);
    };
    let currency_s: String = r.try_get("currency")?;
    let currency = CurrencyCode::parse(&currency_s).unwrap_or(CurrencyCode::Usd);
    let price_minor: i64 = r.try_get("price_minor")?;
    Ok(Some(PaywallPitchSummary {
        offer_id: r.try_get::<i64>("id")?.to_string(),
        slug: r.try_get("slug")?,
        offer_kind: r.try_get("offer_kind")?,
        title: r.try_get("title")?,
        market: r.try_get("market")?,
        currency: currency_s,
        price_minor,
        formatted_price: format_minor_amount(currency, price_minor),
        platform_fee_bps: r.try_get("platform_fee_bps")?,
    }))
}

pub async fn has_completed_offer_purchase(offer_id: i64, buyer_user_id: i64) -> laravel::Result<bool> {
    let ok = db::query!(
        "SELECT EXISTS (
            SELECT 1 FROM sharing_creator_purchases
            WHERE offer_id = {offer_id}
              AND buyer_user_id = {buyer_user_id}
              AND status = 'completed'
        )"
    )
    .scalar::<bool>()
    .await?
    .unwrap_or(false);
    Ok(ok)
}

pub async fn create_creator_offer(user: &User, input: CreateCreatorOfferInput) -> laravel::Result<CreatorOfferSummary> {
    let owner = identity::owner(user)?;
    if !input.original_content_attested {
        return Err(laravel::abort_with(
            422,
            "You must attest that this file or pack is your original or authorized content.",
        ));
    }
    let kind_norm = input.offer_kind.trim().to_ascii_lowercase();
    if !matches!(kind_norm.as_str(), "paywalled_share" | "creator_file_pack") {
        return Err(laravel::abort_with(422, "Invalid creator offer kind."));
    }
    let slug = validate_slug(&input.slug)?;
    let title = validate_text(&input.title, 160, "title", false)?;
    let description = validate_text(input.description.as_deref().unwrap_or(""), 1000, "description", true)?;
    validate_creator_price_minor(input.currency, input.price_minor).map_err(|msg| laravel::abort_with(422, msg))?;
    let market_currency_ok = match input.market {
        BillingMarket::Iran => input.currency == CurrencyCode::Irr,
        BillingMarket::International => matches!(input.currency, CurrencyCode::Usd | CurrencyCode::Eur),
    };
    if !market_currency_ok {
        return Err(laravel::abort_with(
            422,
            "Currency does not match the selected billing market (Iran requires IRR; International requires USD or EUR).",
        ));
    }

    let share_link_id = input.share_link_id;
    let market_s = input.market.as_str();
    let currency_s = input.currency.as_str();
    let price_minor = input.price_minor;
    let fee_bps = CREATOR_PACK_PLATFORM_FEE_BPS;

    db::transaction(async |_| {
        let link = db::query!(
            "SELECT id, owner_id, target_kind, target_id,
                    (revoked_at IS NOT NULL) AS revoked,
                    (expires_at IS NOT NULL AND expires_at <= clock_timestamp()) AS expired
             FROM sharing_links
             WHERE id = {share_link_id}
             FOR UPDATE"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort_with(404, "Share link not found."))?;

        if link.try_get::<i64>("owner_id")? != owner {
            return Err(laravel::abort_with(404, "Share link not found."));
        }
        if link.try_get::<bool>("revoked")? || link.try_get::<bool>("expired")? {
            return Err(laravel::abort_with(
                422,
                "Cannot attach a paid offer to a revoked or expired share link.",
            ));
        }

        let target_kind: String = link.try_get("target_kind")?;
        let target_id: i64 = link.try_get("target_id")?;
        let target_exists = if target_kind == "file" {
            db::query!(
                "SELECT EXISTS (SELECT 1 FROM files WHERE id = {target_id} AND user_id = {owner} AND deleted_at IS NULL)"
            )
            .scalar::<bool>()
            .await?
            .unwrap_or(false)
        } else {
            db::query!(
                "SELECT EXISTS (SELECT 1 FROM directories WHERE id = {target_id} AND user_id = {owner} AND deleted_at IS NULL)"
            )
            .scalar::<bool>()
            .await?
            .unwrap_or(false)
        };
        if !target_exists {
            return Err(laravel::abort_with(404, "Shared target no longer exists."));
        }
        let contains_protected = if target_kind == "file" {
            db::query!(
                "SELECT EXISTS (
                    SELECT 1
                    FROM files f
                    JOIN storage_objects o ON o.id = f.object_id AND o.user_id = f.user_id
                    JOIN upload_transfers t ON t.id = o.id AND t.user_id = o.user_id
                    WHERE f.id = {target_id} AND f.user_id = {owner}
                      AND (
                          t.protected_header IS NOT NULL
                          OR t.protected_metadata IS NOT NULL
                          OR lower(f.name) LIKE '%.roxif'
                          OR lower(COALESCE(o.mime_type, '')) = 'application/x-roxifile-encrypted'
                      )
                )"
            )
            .scalar::<bool>()
            .await?
            .unwrap_or(false)
        } else {
            db::query!(
                "WITH RECURSIVE tree AS (
                    SELECT id FROM directories WHERE id = {target_id} AND user_id = {owner} AND deleted_at IS NULL
                    UNION ALL
                    SELECT d.id FROM directories d JOIN tree tr ON d.parent_id = tr.id
                    WHERE d.user_id = {owner} AND d.deleted_at IS NULL
                 )
                 SELECT EXISTS (
                    SELECT 1
                    FROM files f
                    JOIN tree tr ON tr.id = f.directory_id
                    JOIN storage_objects o ON o.id = f.object_id AND o.user_id = f.user_id
                    JOIN upload_transfers t ON t.id = o.id AND t.user_id = o.user_id
                    WHERE f.user_id = {owner} AND f.deleted_at IS NULL
                      AND (
                          t.protected_header IS NOT NULL
                          OR t.protected_metadata IS NOT NULL
                          OR lower(f.name) LIKE '%.roxif'
                          OR lower(COALESCE(o.mime_type, '')) = 'application/x-roxifile-encrypted'
                      )
                 )"
            )
            .scalar::<bool>()
            .await?
            .unwrap_or(false)
        };
        if contains_protected {
            return Err(laravel::abort_with(
                422,
                "Protected ROXIF001 files cannot be sold in creator packs.",
            ));
        }

        let dup_link = db::query!(
            "SELECT EXISTS (SELECT 1 FROM sharing_creator_offers WHERE share_link_id = {share_link_id})"
        )
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
        if dup_link {
            return Err(laravel::abort_with(
                409,
                "A creator offer is already attached to this share link.",
            ));
        }
        let dup_slug = db::query!("SELECT EXISTS (SELECT 1 FROM sharing_creator_offers WHERE slug = {slug})")
            .scalar::<bool>()
            .await?
            .unwrap_or(false);
        if dup_slug {
            return Err(laravel::abort_with(409, "That offer slug is already in use."));
        }

        let row = db::query!(
            "INSERT INTO sharing_creator_offers
             (owner_id, share_link_id, offer_kind, slug, title, description, market, currency, price_minor, platform_fee_bps, original_content_attested, original_content_attested_at, active)
             VALUES ({owner}, {share_link_id}, {kind_norm}, {slug}, {title}, {description}, {market_s}, {currency_s}, {price_minor}, {fee_bps}, true, clock_timestamp(), true)
             RETURNING id, share_link_id, offer_kind, slug, title, description, market, currency, price_minor, platform_fee_bps, active,
                       0::bigint AS sales_count,
                       0::bigint AS creator_net_minor,
                       floor(extract(epoch FROM created_at))::bigint AS created_unix"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort_with(500, "Failed to create creator offer."))?;

        identity::record_audit_event(
            Some(owner),
            Some(owner),
            "creator_offer_created",
            "Created paywalled share link or creator file pack offer",
            json!({
                "offer_kind": kind_norm,
                "slug": slug,
                "share_link_id": share_link_id,
                "price_minor": price_minor,
                "currency": currency_s,
                "platform_fee_bps": fee_bps,
            }),
        )
        .await?;

        map_offer_row(&row)
    })
    .await
}

pub async fn list_my_creator_offers(user: &User) -> laravel::Result<Vec<CreatorOfferSummary>> {
    let owner = identity::owner(user)?;
    let rows = db::query!(
        "SELECT o.id, o.share_link_id, o.offer_kind, o.slug, o.title, o.description, o.market, o.currency,
                o.price_minor, o.platform_fee_bps, o.active,
                (SELECT count(*)::bigint FROM sharing_creator_purchases p WHERE p.offer_id = o.id AND p.status = 'completed') AS sales_count,
                (SELECT COALESCE(sum(p.creator_net_minor), 0)::bigint FROM sharing_creator_purchases p WHERE p.offer_id = o.id AND p.status = 'completed') AS creator_net_minor,
                floor(extract(epoch FROM o.created_at))::bigint AS created_unix
         FROM sharing_creator_offers o
         WHERE o.owner_id = {owner}
         ORDER BY o.id DESC
         LIMIT 100"
    )
    .select()
    .await?;

    rows.iter().map(map_offer_row).collect()
}

pub async fn deactivate_creator_offer(user: &User, offer_id: i64) -> laravel::Result<()> {
    let _owner = identity::owner(user)?;
    if offer_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid offer identifier."));
    }
    let offer = SharingCreatorOffer::find(offer_id)
        .await?
        .ok_or_else(|| laravel::abort_with(404, "Creator offer not found."))?;
    if !user.can(SharingCreatorOfferPolicy::delete, &offer).await? {
        return Err(laravel::abort_with(404, "Creator offer not found."));
    }
    db::query!(
        "UPDATE sharing_creator_offers SET active = false, updated_at = clock_timestamp() WHERE id = {offer_id}"
    )
    .update()
    .await?;
    Ok(())
}

pub async fn get_public_pack_preview(
    actor: Option<&User>,
    raw_slug: &str,
    billing_cfg: &BillingConfig,
) -> laravel::Result<PublicCreatorPackPreview> {
    let slug = validate_slug(raw_slug)?;
    // Join users solely for public display name — never expose seller email or raw file metadata pre-purchase.
    let row = db::query!(
        "SELECT o.id, o.owner_id, o.slug, o.offer_kind, o.title, o.description, o.market, o.currency,
                o.price_minor, o.platform_fee_bps, o.original_content_attested, u.name AS creator_name,
                (l.revoked_at IS NULL AND (l.expires_at IS NULL OR l.expires_at > clock_timestamp())) AS share_link_live
         FROM sharing_creator_offers o
         JOIN users u ON u.id = o.owner_id
         JOIN sharing_links l ON l.id = o.share_link_id
         WHERE o.slug = {slug} AND o.active = true"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort_with(404, "Creator pack not found."))?;

    let offer_id: i64 = row.try_get("id")?;
    let owner_id: i64 = row.try_get("owner_id")?;
    let currency_s: String = row.try_get("currency")?;
    let currency = CurrencyCode::parse(&currency_s).unwrap_or(CurrencyCode::Usd);
    let price_minor: i64 = row.try_get("price_minor")?;
    let market_s: String = row.try_get("market")?;
    let market = BillingMarket::parse(&market_s).unwrap_or(BillingMarket::International);
    let payment_gateway_configured = roxifile_core::billing::allowed_rails_for(market, DistributionChannel::WebDirect)
        .iter()
        .any(|rail| identity::rail_secret_configured(billing_cfg, *rail));

    let actor_id = actor.map(identity::owner).transpose()?;
    let is_owner = actor_id == Some(owner_id);
    let purchased = match actor_id {
        Some(aid) if aid != owner_id => has_completed_offer_purchase(offer_id, aid).await?,
        _ => false,
    };

    Ok(PublicCreatorPackPreview {
        offer_id: offer_id.to_string(),
        slug: row.try_get("slug")?,
        offer_kind: row.try_get("offer_kind")?,
        title: row.try_get("title")?,
        description: row.try_get("description")?,
        creator_name: row.try_get("creator_name")?,
        market: market_s,
        currency: currency_s,
        price_minor,
        formatted_price: format_minor_amount(currency, price_minor),
        platform_fee_bps: row.try_get("platform_fee_bps")?,
        original_content_attested: row.try_get("original_content_attested")?,
        purchased,
        is_owner,
        share_token_ready: row.try_get("share_link_live")?,
        payment_gateway_configured,
    })
}

pub async fn create_creator_purchase_order(
    buyer: &User,
    offer_id: i64,
    input: CreateCreatorPurchaseInput,
    billing_cfg: &BillingConfig,
    fallback_app_url: &str,
) -> laravel::Result<CreatorPurchaseOrderResponse> {
    let buyer_id = identity::owner(buyer)?;
    if offer_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid offer identifier."));
    }
    let idem_key = identity::validate_billing_idempotency_key(&input.idempotency_key)?;
    if !is_rail_allowed(input.market, input.distribution_channel, input.payment_rail) {
        return Err(laravel::abort_with(
            422,
            "Selected payment rail is not permitted for this market and channel.",
        ));
    }
    let gateway_configured = identity::rail_secret_configured(billing_cfg, input.payment_rail);
    if !gateway_configured {
        return Err(laravel::abort_with(
            503,
            "Selected payment gateway is not configured on this server.",
        ));
    }

    let (order_id, slug, status, currency, fee_breakdown, checkout_url, replay) = db::transaction(async |_| {
        db::query!("SELECT id FROM users WHERE id = {buyer_id} FOR UPDATE")
            .select_one()
            .await?
            .ok_or_else(|| laravel::abort_with(404, "Account not found."))?;

        let offer = db::query!(
            "SELECT id, owner_id, slug, offer_kind, market, currency, price_minor, active
             FROM sharing_creator_offers
             WHERE id = {offer_id}"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort_with(404, "Creator offer not found."))?;

        if !offer.try_get::<bool>("active")? {
            return Err(laravel::abort_with(410, "Creator offer is no longer active."));
        }
        let owner_id: i64 = offer.try_get("owner_id")?;
        if owner_id == buyer_id {
            return Err(laravel::abort_with(422, "Cannot purchase your own creator offer."));
        }
        let slug: String = offer.try_get("slug")?;
        let offer_market: String = offer.try_get("market")?;
        if offer_market != input.market.as_str() {
            return Err(laravel::abort_with(
                422,
                "Offer does not belong to the requested billing market.",
            ));
        }
        let currency = CurrencyCode::parse(&offer.try_get::<String>("currency")?)
            .ok_or_else(|| laravel::abort_with(422, "Invalid offer currency."))?;
        let price_minor: i64 = offer.try_get("price_minor")?;

        // Return existing completed purchase idempotently without double-charging.
        if let Some(done) = db::query!(
            "SELECT id, gross_amount_minor, platform_fee_bps, platform_fee_minor, creator_net_minor
             FROM sharing_creator_purchases
             WHERE offer_id = {offer_id} AND buyer_user_id = {buyer_id} AND status = 'completed'
             LIMIT 1"
        )
        .select_one()
        .await?
        {
            let breakdown = roxifile_core::billing::PlatformFeeBreakdown {
                gross_minor: done.try_get("gross_amount_minor")?,
                fee_bps: done.try_get("platform_fee_bps")?,
                platform_fee_minor: done.try_get("platform_fee_minor")?,
                creator_net_minor: done.try_get("creator_net_minor")?,
            };
            return Ok((
                done.try_get::<i64>("id")?,
                slug,
                "completed".to_owned(),
                currency,
                breakdown,
                None,
                true,
            ));
        }

        if let Some(ex) = db::query!(
            "SELECT id, offer_id, status, market, payment_rail,
                    gross_amount_minor, platform_fee_bps, platform_fee_minor, creator_net_minor
             FROM sharing_creator_purchases
             WHERE buyer_user_id = {buyer_id} AND idempotency_key = {idem_key}"
        )
        .select_one()
        .await?
        {
            if ex.try_get::<i64>("offer_id")? != offer_id
                || ex.try_get::<String>("market")? != input.market.as_str()
                || ex.try_get::<String>("payment_rail")? != input.payment_rail.as_str()
            {
                return Err(laravel::abort_with(
                    409,
                    "Idempotency key was already used with different purchase parameters.",
                ));
            }
            let ex_id: i64 = ex.try_get("id")?;
            let breakdown = roxifile_core::billing::PlatformFeeBreakdown {
                gross_minor: ex.try_get("gross_amount_minor")?,
                fee_bps: ex.try_get("platform_fee_bps")?,
                platform_fee_minor: ex.try_get("platform_fee_minor")?,
                creator_net_minor: ex.try_get("creator_net_minor")?,
            };
            let checkout_url = if channel_allows_external_web_checkout(input.distribution_channel)
                && !rail_requires_store_iap_receipt(input.payment_rail)
            {
                let base_url = billing_cfg
                    .checkout_base_url()
                    .unwrap_or_else(|| fallback_app_url.trim_end_matches('/').to_owned());
                Some(format!(
                    "{base_url}/packs/checkout/{}/{ex_id}",
                    input.payment_rail.as_str()
                ))
            } else {
                None
            };
            return Ok((
                ex_id,
                slug,
                ex.try_get::<String>("status")?,
                currency,
                breakdown,
                checkout_url,
                true,
            ));
        }

        let offer_kind: String = offer.try_get("offer_kind")?;
        let mk = CreatorMonetizationKind::parse(&offer_kind).unwrap_or(CreatorMonetizationKind::FilePack);
        let breakdown = calculate_creator_fee_breakdown(mk, price_minor);
        let market_s = input.market.as_str();
        let rail_s = input.payment_rail.as_str();
        let currency_s = currency.as_str();
        let gross_minor = breakdown.gross_minor;
        let fee_bps = breakdown.fee_bps;
        let fee_minor = breakdown.platform_fee_minor;
        let net_minor = breakdown.creator_net_minor;

        let new_id = db::query!(
            "INSERT INTO sharing_creator_purchases
             (offer_id, buyer_user_id, status, market, payment_rail, currency,
              gross_amount_minor, platform_fee_bps, platform_fee_minor, creator_net_minor, idempotency_key)
             VALUES ({offer_id}, {buyer_id}, 'pending', {market_s}, {rail_s}, {currency_s},
                     {gross_minor}, {fee_bps}, {fee_minor}, {net_minor}, {idem_key})
             RETURNING id"
        )
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort_with(500, "Failed to create creator purchase order."))?;

        let checkout_url = if channel_allows_external_web_checkout(input.distribution_channel)
            && !rail_requires_store_iap_receipt(input.payment_rail)
        {
            let base_url = billing_cfg
                .checkout_base_url()
                .unwrap_or_else(|| fallback_app_url.trim_end_matches('/').to_owned());
            Some(format!("{base_url}/packs/checkout/{rail_s}/{new_id}"))
        } else {
            None
        };

        identity::record_audit_event(
            Some(buyer_id),
            Some(owner_id),
            "creator_purchase_created",
            "Created creator pack purchase order",
            json!({
                "purchase_id": new_id,
                "offer_id": offer_id,
                "slug": slug,
                "gross_amount_minor": gross_minor,
                "platform_fee_minor": fee_minor,
                "creator_net_minor": net_minor,
                "currency": currency_s,
            }),
        )
        .await?;

        Ok::<_, laravel::Error>((
            new_id,
            slug,
            "pending".to_owned(),
            currency,
            breakdown,
            checkout_url,
            false,
        ))
    })
    .await?;

    Ok(CreatorPurchaseOrderResponse {
        order_id: order_id.to_string(),
        offer_id: offer_id.to_string(),
        slug,
        status,
        market: input.market,
        payment_rail: input.payment_rail,
        currency,
        formatted_gross: format_minor_amount(currency, fee_breakdown.gross_minor),
        fee_breakdown,
        checkout_url,
        payment_gateway_configured: gateway_configured,
        idempotent_replay: replay,
    })
}

#[allow(clippy::too_many_arguments)]
pub async fn settle_creator_purchase_webhook(
    rail: PaymentRail,
    event_id: &str,
    event_type: &str,
    order_id: i64,
    currency: &str,
    amount_minor: i64,
    provider_reference: Option<&str>,
    payload_sha: &str,
) -> laravel::Result<(bool, String)> {
    let rail_s = rail.as_str();
    let upper_currency = currency.trim().to_ascii_uppercase();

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
            return Ok((true, "duplicate".to_owned()));
        }

        let row = db::query!(
            "SELECT id, offer_id, buyer_user_id, status, payment_rail, currency, gross_amount_minor
             FROM sharing_creator_purchases
             WHERE id = {order_id}
             FOR UPDATE"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort_with(404, "Creator purchase order not found."))?;

        let order_rail: String = row.try_get("payment_rail")?;
        let order_currency: String = row.try_get("currency")?;
        let order_amount: i64 = row.try_get("gross_amount_minor")?;
        if order_rail != rail_s || order_currency != upper_currency || order_amount != amount_minor {
            return Err(laravel::abort_with(
                422,
                "Webhook payment details do not match creator purchase order.",
            ));
        }

        let current_status: String = row.try_get("status")?;
        if current_status != "pending" {
            return Ok((false, current_status));
        }
        let offer_id: i64 = row.try_get("offer_id")?;
        let buyer_id: i64 = row.try_get("buyer_user_id")?;
        let already_done = has_completed_offer_purchase(offer_id, buyer_id).await?;
        if already_done {
            db::query!(
                "UPDATE sharing_creator_purchases SET status = 'refunded', updated_at = clock_timestamp() WHERE id = {order_id}"
            )
            .update()
            .await?;
            return Ok((false, "already_purchased".to_owned()));
        }

        db::query!(
            "UPDATE sharing_creator_purchases
             SET status = 'completed',
                 provider_reference = COALESCE({provider_reference}, provider_reference),
                 completed_at = clock_timestamp(),
                 updated_at = clock_timestamp()
             WHERE id = {order_id}"
        )
        .update()
        .await?;

        let owner_id = db::query!("SELECT owner_id FROM sharing_creator_offers WHERE id = {offer_id}")
            .scalar::<i64>()
            .await?;
        identity::record_audit_event(
            Some(buyer_id),
            owner_id,
            "creator_purchase_settled",
            "Verified PSP webhook settled creator pack purchase",
            json!({
                "purchase_id": order_id,
                "offer_id": offer_id,
                "payment_rail": rail_s,
            }),
        )
        .await?;

        Ok((false, "completed".to_owned()))
    })
    .await
}

pub async fn admin_grant_creator_purchase(
    admin_actor: &User,
    offer_id: i64,
    buyer_user_id: i64,
    reason: &str,
    password: &Password,
) -> laravel::Result<String> {
    if offer_id <= 0 || buyer_user_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid offer or buyer identifier."));
    }
    let clean_reason = validate_text(reason, 255, "reason", false)?;

    db::transaction(async |_| {
        let admin_id = identity::verify_admin_actor_with_password(admin_actor, password).await?;
        let offer = db::query!(
            "SELECT id, owner_id, offer_kind, market, currency, price_minor
             FROM sharing_creator_offers WHERE id = {offer_id}"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort_with(404, "Creator offer not found."))?;
        let buyer_exists = db::query!("SELECT EXISTS (SELECT 1 FROM users WHERE id = {buyer_user_id})")
            .scalar::<bool>()
            .await?
            .unwrap_or(false);
        if !buyer_exists {
            return Err(laravel::abort_with(404, "Buyer account not found."));
        }
        if let Some(existing_id) = db::query!(
            "SELECT id FROM sharing_creator_purchases
             WHERE offer_id = {offer_id} AND buyer_user_id = {buyer_user_id} AND status = 'completed'
             LIMIT 1"
        )
        .scalar::<i64>()
        .await?
        {
            return Ok(existing_id.to_string());
        }

        let market_s: String = offer.try_get("market")?;
        let currency_s: String = offer.try_get("currency")?;
        let price_minor: i64 = offer.try_get("price_minor")?;
        let offer_kind: String = offer.try_get("offer_kind")?;
        let mk = CreatorMonetizationKind::parse(&offer_kind).unwrap_or(CreatorMonetizationKind::FilePack);
        let breakdown = calculate_creator_fee_breakdown(mk, price_minor);
        let idem = format!("admin-grant:{admin_id}:{offer_id}:{buyer_user_id}");
        let gross_minor = breakdown.gross_minor;
        let fee_bps = breakdown.fee_bps;
        let fee_minor = breakdown.platform_fee_minor;
        let net_minor = breakdown.creator_net_minor;

        let new_id = db::query!(
            "INSERT INTO sharing_creator_purchases
             (offer_id, buyer_user_id, status, market, payment_rail, currency,
              gross_amount_minor, platform_fee_bps, platform_fee_minor, creator_net_minor, idempotency_key, completed_at)
             VALUES ({offer_id}, {buyer_user_id}, 'completed', {market_s}, 'admin_grant', {currency_s},
                     {gross_minor}, {fee_bps}, {fee_minor}, {net_minor}, {idem}, clock_timestamp())
             RETURNING id"
        )
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort_with(500, "Failed to record admin grant purchase."))?;

        let owner_id: i64 = offer.try_get("owner_id")?;
        identity::record_audit_event(
            Some(admin_id),
            Some(owner_id),
            "administrator_creator_purchase_granted",
            "Administrator granted access to creator offer",
            json!({
                "purchase_id": new_id,
                "offer_id": offer_id,
                "buyer_user_id": buyer_user_id,
                "reason": clean_reason,
            }),
        )
        .await?;

        Ok(new_id.to_string())
    })
    .await
}
