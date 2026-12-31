//! Verified Curator profiles, ROXI-16H audience analytics, fan support, and subscriber-only playlists.
use crate::config::BillingConfig;
use crate::domains::identity;
use crate::domains::media::dto::curators::{
    CreateCuratorSupportInput, CuratorAudienceAnalytics, CuratorEarningsSummary, CuratorProfileSummary,
    CuratorSupportOrderResponse, MyCuratorStudioResponse, PublicCuratorPageData, PublicCuratorPlaylistItem,
    UpsertCuratorProfileInput, VerifiedCuratorListItem,
};
use crate::models::{MediaCuratorProfile, User};
use laravel::db;
use laravel::hash::Password;
use roxifile_core::billing::{
    BillingMarket, CURATOR_SUPPORT_PLATFORM_FEE_BPS, CreatorMonetizationKind, CurrencyCode, DistributionChannel,
    PaymentRail, build_curator_deep_link, calculate_creator_fee_breakdown, channel_allows_external_web_checkout,
    format_minor_amount, is_rail_allowed, rail_requires_store_iap_receipt, validate_creator_price_minor,
    validate_curator_handle,
};
use serde_json::json;

fn validate_clean_text(raw: &str, max_chars: usize, label: &str, allow_empty: bool) -> laravel::Result<String> {
    let trimmed = raw.trim();
    if !allow_empty && trimmed.is_empty() {
        return Err(laravel::abort_with(422, format!("{label} is required.")));
    }
    if trimmed.chars().count() > max_chars || trimmed.chars().any(|c| c.is_control() && c != '\n') {
        return Err(laravel::abort_with(422, format!("Invalid {label}.")));
    }
    Ok(trimmed.to_owned())
}

fn map_profile_row(row: &laravel::db::Row) -> laravel::Result<CuratorProfileSummary> {
    let handle: String = row.try_get("handle")?;
    let currency_s: String = row.try_get("support_currency")?;
    let currency = CurrencyCode::parse(&currency_s).unwrap_or(CurrencyCode::Usd);
    let tip_minor: i64 = row.try_get("suggested_tip_minor")?;
    let sub_minor: Option<i64> = row.try_get("subscriber_monthly_minor")?;
    let attested_at: Option<i64> = row.try_get("attested_unix")?;
    let verified_at: Option<i64> = row.try_get("verified_unix")?;
    let deep_link_uri = build_curator_deep_link(&handle);
    Ok(CuratorProfileSummary {
        id: row.try_get::<i64>("id")?.to_string(),
        handle,
        display_name: row.try_get("display_name")?,
        bio: row.try_get("bio")?,
        verification_status: row.try_get("verification_status")?,
        accepts_fan_support: row.try_get("accepts_fan_support")?,
        default_market: row.try_get("default_market")?,
        support_currency: currency_s,
        suggested_tip_minor: tip_minor,
        formatted_suggested_tip: format_minor_amount(currency, tip_minor),
        subscriber_monthly_minor: sub_minor,
        formatted_subscriber_monthly: sub_minor.map(|m| format_minor_amount(currency, m)),
        original_content_attested: attested_at.is_some(),
        verified_at_unix: verified_at.map(|v| v.to_string()),
        deep_link_uri,
    })
}

pub async fn has_attested_curator_profile(owner_id: i64) -> laravel::Result<bool> {
    let ok = db::query!(
        "SELECT EXISTS (
            SELECT 1 FROM media_curator_profiles
            WHERE user_id = {owner_id}
              AND original_content_attested_at IS NOT NULL
              AND verification_status <> 'suspended'
        )"
    )
    .scalar::<bool>()
    .await?
    .unwrap_or(false);
    Ok(ok)
}

pub async fn has_active_curator_subscription(curator_user_id: i64, viewer_user_id: i64) -> laravel::Result<bool> {
    if curator_user_id == viewer_user_id {
        return Ok(true);
    }
    let ok = db::query!(
        "SELECT EXISTS (
            SELECT 1
            FROM media_curator_supports s
            JOIN media_curator_profiles p ON p.id = s.curator_profile_id
            WHERE p.user_id = {curator_user_id}
              AND s.supporter_user_id = {viewer_user_id}
              AND s.support_kind = 'monthly_subscription'
              AND s.status = 'active'
              AND (s.expires_at IS NULL OR s.expires_at > clock_timestamp())
        )"
    )
    .scalar::<bool>()
    .await?
    .unwrap_or(false);
    Ok(ok)
}

/// ROXI-16H audience analytics for a curator, strictly excluding ROXIF001/protected tracks.
pub async fn curator_audience_analytics(owner_id: i64) -> laravel::Result<CuratorAudienceAnalytics> {
    let playlist_row = db::query!(
        "SELECT
            count(*) FILTER (WHERE p.visibility = 'public' AND p.encrypted = false)::bigint AS public_playlists,
            COALESCE(sum((SELECT count(*)::bigint FROM media_playlist_follows f WHERE f.playlist_id = p.id)), 0)::bigint AS total_followers,
            COALESCE(sum((SELECT count(*)::bigint FROM media_playlist_likes l WHERE l.playlist_id = p.id)), 0)::bigint AS total_likes
         FROM media_playlists p
         WHERE p.owner_id = {owner_id}"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort_with(500, "Curator playlist analytics query failed."))?;

    let play_row = db::query!(
        "SELECT
            count(*)::bigint AS total_plays,
            count(*) FILTER (WHERE e.completed)::bigint AS completed_plays,
            count(*) FILTER (WHERE e.skipped)::bigint AS skipped_plays,
            COALESCE(sum(e.listened_seconds), 0)::bigint AS total_listened_seconds,
            count(DISTINCT COALESCE(e.listener_user_id, e.owner_user_id))::bigint AS unique_listeners
         FROM media_listening_events e
         JOIN media_tracks t ON t.id = e.track_id
         LEFT JOIN files f ON f.id = t.file_id AND f.user_id = t.user_id
         LEFT JOIN storage_objects o ON o.id = f.object_id AND o.user_id = f.user_id
         LEFT JOIN upload_transfers u ON u.id = o.id AND u.user_id = o.user_id
         WHERE e.owner_user_id = {owner_id}
           AND lower(COALESCE(t.mime_type, '')) <> 'application/x-roxifile-encrypted'
           AND lower(t.title) NOT LIKE '%.roxif'
           AND (f.id IS NULL OR (
               u.protected_header IS NULL
               AND u.protected_metadata IS NULL
               AND lower(COALESCE(o.mime_type, '')) <> 'application/x-roxifile-encrypted'
               AND lower(f.name) NOT LIKE '%.roxif'
           ))"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort_with(500, "Curator listening analytics query failed."))?;

    let earning_rows = db::query!(
        "SELECT
            s.currency,
            count(*) FILTER (WHERE s.support_kind = 'tip' AND s.status = 'completed')::bigint AS completed_tips,
            count(*) FILTER (
                WHERE s.support_kind = 'monthly_subscription'
                  AND s.status = 'active'
                  AND (s.expires_at IS NULL OR s.expires_at > clock_timestamp())
            )::bigint AS active_subscriptions,
            COALESCE(sum(s.gross_amount_minor) FILTER (WHERE s.status IN ('completed', 'active')), 0)::bigint AS gross_amount_minor,
            COALESCE(sum(s.platform_fee_minor) FILTER (WHERE s.status IN ('completed', 'active')), 0)::bigint AS platform_fee_minor,
            COALESCE(sum(s.creator_net_minor) FILTER (WHERE s.status IN ('completed', 'active')), 0)::bigint AS creator_net_minor
         FROM media_curator_supports s
         JOIN media_curator_profiles p ON p.id = s.curator_profile_id
         WHERE p.user_id = {owner_id}
         GROUP BY s.currency
         ORDER BY s.currency ASC"
    )
    .select()
    .await?;

    let mut active_subscribers: i64 = 0;
    let mut total_tips: i64 = 0;
    let mut earnings_by_currency = Vec::with_capacity(earning_rows.len());
    for row in earning_rows {
        let tips: i64 = row.try_get("completed_tips")?;
        let subs: i64 = row.try_get("active_subscriptions")?;
        total_tips = total_tips.saturating_add(tips);
        active_subscribers = active_subscribers.saturating_add(subs);
        earnings_by_currency.push(CuratorEarningsSummary {
            currency: row.try_get("currency")?,
            completed_tips: tips,
            active_subscriptions: subs,
            gross_amount_minor: row.try_get("gross_amount_minor")?,
            platform_fee_minor: row.try_get("platform_fee_minor")?,
            creator_net_minor: row.try_get("creator_net_minor")?,
        });
    }

    let listened_secs: i64 = play_row.try_get("total_listened_seconds")?;
    Ok(CuratorAudienceAnalytics {
        public_playlists: playlist_row.try_get("public_playlists")?,
        total_followers: playlist_row.try_get("total_followers")?,
        total_likes: playlist_row.try_get("total_likes")?,
        total_plays: play_row.try_get("total_plays")?,
        completed_plays: play_row.try_get("completed_plays")?,
        skipped_plays: play_row.try_get("skipped_plays")?,
        total_listened_minutes: listened_secs / 60,
        unique_listeners: play_row.try_get("unique_listeners")?,
        active_subscribers,
        total_tips,
        earnings_by_currency,
    })
}

pub async fn get_my_curator_profile(user: &User) -> laravel::Result<MyCuratorStudioResponse> {
    let owner = identity::owner(user)?;
    let row = db::query!(
        "SELECT id, handle, display_name, bio, verification_status, accepts_fan_support,
                default_market, support_currency, suggested_tip_minor, subscriber_monthly_minor,
                floor(extract(epoch FROM original_content_attested_at))::bigint AS attested_unix,
                floor(extract(epoch FROM verified_at))::bigint AS verified_unix
         FROM media_curator_profiles
         WHERE user_id = {owner}"
    )
    .select_one()
    .await?;

    let (profile, analytics) = match row {
        Some(r) => (
            Some(map_profile_row(&r)?),
            Some(curator_audience_analytics(owner).await?),
        ),
        None => (None, None),
    };
    Ok(MyCuratorStudioResponse {
        profile,
        analytics,
        platform_fee_bps: CURATOR_SUPPORT_PLATFORM_FEE_BPS,
    })
}

pub async fn upsert_curator_profile(
    user: &User,
    input: UpsertCuratorProfileInput,
) -> laravel::Result<CuratorProfileSummary> {
    let owner = identity::owner(user)?;
    let handle = validate_curator_handle(&input.handle).map_err(|msg| laravel::abort_with(422, msg))?;
    let display_name = validate_clean_text(&input.display_name, 120, "display name", false)?;
    let bio = validate_clean_text(input.bio.as_deref().unwrap_or(""), 500, "bio", true)?;

    if input.suggested_tip_minor < 0 {
        return Err(laravel::abort_with(422, "Suggested tip cannot be negative."));
    }
    if input.suggested_tip_minor > 0 {
        validate_creator_price_minor(input.support_currency, input.suggested_tip_minor)
            .map_err(|msg| laravel::abort_with(422, msg))?;
    }
    if let Some(sub_price) = input.subscriber_monthly_minor {
        validate_creator_price_minor(input.support_currency, sub_price).map_err(|msg| laravel::abort_with(422, msg))?;
    }

    let market_currency_ok = match input.default_market {
        BillingMarket::Iran => input.support_currency == CurrencyCode::Irr,
        BillingMarket::International => matches!(input.support_currency, CurrencyCode::Usd | CurrencyCode::Eur),
    };
    if !market_currency_ok {
        return Err(laravel::abort_with(
            422,
            "Currency does not match the selected billing market (Iran requires IRR; International requires USD or EUR).",
        ));
    }
    let market_s = input.default_market.as_str();
    let currency_s = input.support_currency.as_str();
    let tip_minor = input.suggested_tip_minor;
    let sub_minor = input.subscriber_monthly_minor;
    let accepts_support = input.accepts_fan_support;

    db::transaction(async |_| {
        let existing = db::query!(
            "SELECT id, verification_status, (original_content_attested_at IS NOT NULL) AS already_attested
             FROM media_curator_profiles
             WHERE user_id = {owner}
             FOR UPDATE"
        )
        .select_one()
        .await?;

        let handle_taken = db::query!(
            "SELECT EXISTS (
                SELECT 1 FROM media_curator_profiles
                WHERE handle = {handle} AND user_id <> {owner}
            )"
        )
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
        if handle_taken {
            return Err(laravel::abort_with(409, "That curator handle is already taken."));
        }

        let row = if let Some(ex) = existing {
            let id: i64 = ex.try_get("id")?;
            let status: String = ex.try_get("verification_status")?;
            let already_attested: bool = ex.try_get("already_attested")?;
            if status == "suspended" && accepts_support {
                return Err(laravel::abort_with(
                    403,
                    "Suspended curator profiles cannot enable fan support.",
                ));
            }
            if accepts_support && !already_attested && !input.original_content_attested {
                return Err(laravel::abort_with(
                    422,
                    "Attest that your playlists contain original or authorized content before enabling fan support.",
                ));
            }
            let stamp_attested = input.original_content_attested && !already_attested;
            db::query!(
                "UPDATE media_curator_profiles
                 SET handle = {handle},
                     display_name = {display_name},
                     bio = {bio},
                     accepts_fan_support = {accepts_support},
                     default_market = {market_s},
                     support_currency = {currency_s},
                     suggested_tip_minor = {tip_minor},
                     subscriber_monthly_minor = {sub_minor},
                     original_content_attested_at = CASE
                         WHEN {stamp_attested} THEN clock_timestamp()
                         ELSE original_content_attested_at
                     END,
                     updated_at = clock_timestamp()
                 WHERE id = {id}
                 RETURNING id, handle, display_name, bio, verification_status, accepts_fan_support,
                           default_market, support_currency, suggested_tip_minor, subscriber_monthly_minor,
                           floor(extract(epoch FROM original_content_attested_at))::bigint AS attested_unix,
                           floor(extract(epoch FROM verified_at))::bigint AS verified_unix"
            )
            .select_one()
            .await?
            .ok_or_else(|| laravel::abort_with(500, "Failed to update curator profile."))?
        } else {
            if accepts_support && !input.original_content_attested {
                return Err(laravel::abort_with(
                    422,
                    "Attest that your playlists contain original or authorized content before enabling fan support.",
                ));
            }
            let initial_status = if input.original_content_attested {
                "pending"
            } else {
                "unverified"
            };
            let attested = input.original_content_attested;
            db::query!(
                "INSERT INTO media_curator_profiles
                 (user_id, handle, display_name, bio, verification_status, accepts_fan_support, default_market, support_currency, suggested_tip_minor, subscriber_monthly_minor, original_content_attested_at)
                 VALUES (
                     {owner}, {handle}, {display_name}, {bio}, {initial_status}, {accepts_support}, {market_s}, {currency_s}, {tip_minor}, {sub_minor},
                     CASE WHEN {attested} THEN clock_timestamp() ELSE NULL END
                 )
                 RETURNING id, handle, display_name, bio, verification_status, accepts_fan_support,
                           default_market, support_currency, suggested_tip_minor, subscriber_monthly_minor,
                           floor(extract(epoch FROM original_content_attested_at))::bigint AS attested_unix,
                           floor(extract(epoch FROM verified_at))::bigint AS verified_unix"
            )
            .select_one()
            .await?
            .ok_or_else(|| laravel::abort_with(500, "Failed to create curator profile."))?
        };

        map_profile_row(&row)
    })
    .await
}

pub async fn list_verified_curators(q: Option<&str>) -> laravel::Result<Vec<VerifiedCuratorListItem>> {
    let clean_q = q
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| format!("%{}%", s.to_ascii_lowercase()));

    let rows = db::query!(
        "SELECT p.handle, p.display_name, p.bio, p.verification_status, p.accepts_fan_support,
                (SELECT count(*)::bigint FROM media_playlists pl WHERE pl.owner_id = p.user_id AND pl.visibility = 'public' AND pl.encrypted = false) AS public_playlist_count,
                (SELECT COALESCE(sum((SELECT count(*)::bigint FROM media_playlist_follows f WHERE f.playlist_id = pl.id)), 0)::bigint
                 FROM media_playlists pl WHERE pl.owner_id = p.user_id AND pl.visibility = 'public' AND pl.encrypted = false) AS follower_count
         FROM media_curator_profiles p
         WHERE p.verification_status = 'verified'
           AND ({clean_q}::text IS NULL OR lower(p.handle) LIKE {clean_q}::text OR lower(p.display_name) LIKE {clean_q}::text)
         ORDER BY follower_count DESC, p.id DESC
         LIMIT 50"
    )
    .select()
    .await?;

    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let handle: String = row.try_get("handle")?;
        let deep_link_uri = build_curator_deep_link(&handle);
        out.push(VerifiedCuratorListItem {
            handle,
            display_name: row.try_get("display_name")?,
            bio: row.try_get("bio")?,
            verification_status: row.try_get("verification_status")?,
            accepts_fan_support: row.try_get("accepts_fan_support")?,
            public_playlist_count: row.try_get("public_playlist_count")?,
            follower_count: row.try_get("follower_count")?,
            deep_link_uri,
        });
    }
    Ok(out)
}

pub async fn get_public_curator_page(
    actor: Option<&User>,
    raw_handle: &str,
    billing_cfg: &BillingConfig,
) -> laravel::Result<PublicCuratorPageData> {
    let handle = validate_curator_handle(raw_handle).map_err(|msg| laravel::abort_with(422, msg))?;
    let row = db::query!(
        "SELECT id, user_id, handle, display_name, bio, verification_status, accepts_fan_support,
                default_market, support_currency, suggested_tip_minor, subscriber_monthly_minor,
                floor(extract(epoch FROM original_content_attested_at))::bigint AS attested_unix,
                floor(extract(epoch FROM verified_at))::bigint AS verified_unix
         FROM media_curator_profiles
         WHERE handle = {handle} AND verification_status <> 'suspended'"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort_with(404, "Curator not found."))?;

    let curator_user_id: i64 = row.try_get("user_id")?;
    let profile_id: i64 = row.try_get("id")?;
    let profile = map_profile_row(&row)?;
    let market = BillingMarket::parse(&profile.default_market).unwrap_or(BillingMarket::International);
    let payment_gateway_configured = roxifile_core::billing::allowed_rails_for(market, DistributionChannel::WebDirect)
        .iter()
        .any(|rail| identity::rail_secret_configured(billing_cfg, *rail));

    let actor_id = actor.map(identity::owner).transpose()?;
    let viewer_is_owner = actor_id == Some(curator_user_id);
    let viewer_is_subscribed = match actor_id {
        Some(aid) => has_active_curator_subscription(curator_user_id, aid).await?,
        None => false,
    };

    let stats_row = db::query!(
        "SELECT
            COALESCE(sum((SELECT count(*)::bigint FROM media_playlist_follows f WHERE f.playlist_id = p.id)), 0)::bigint AS follower_count,
            COALESCE(sum((SELECT count(*)::bigint FROM media_playlist_likes l WHERE l.playlist_id = p.id)), 0)::bigint AS like_count
         FROM media_playlists p
         WHERE p.owner_id = {curator_user_id} AND p.visibility = 'public' AND p.encrypted = false"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort_with(500, "Curator stats query failed."))?;

    let subscriber_count = db::query!(
        "SELECT count(*)::bigint
         FROM media_curator_supports
         WHERE curator_profile_id = {profile_id}
           AND support_kind = 'monthly_subscription'
           AND status = 'active'
           AND (expires_at IS NULL OR expires_at > clock_timestamp())"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0);

    let playlist_rows = db::query!(
        "SELECT p.id, p.name, p.description, p.subscriber_only,
                (SELECT count(*)::bigint FROM media_playlist_tracks pt WHERE pt.playlist_id = p.id) AS track_count,
                (SELECT count(*)::bigint FROM media_playlist_follows f WHERE f.playlist_id = p.id) AS follower_count,
                (SELECT count(*)::bigint FROM media_playlist_likes l WHERE l.playlist_id = p.id) AS like_count
         FROM media_playlists p
         WHERE p.owner_id = {curator_user_id} AND p.visibility = 'public' AND p.encrypted = false
         ORDER BY p.id DESC
         LIMIT 50"
    )
    .select()
    .await?;

    let mut playlists = Vec::with_capacity(playlist_rows.len());
    for pr in playlist_rows {
        playlists.push(PublicCuratorPlaylistItem {
            id: pr.try_get::<i64>("id")?.to_string(),
            name: pr.try_get("name")?,
            description: pr.try_get("description")?,
            subscriber_only: pr.try_get("subscriber_only")?,
            track_count: pr.try_get("track_count")?,
            follower_count: pr.try_get("follower_count")?,
            like_count: pr.try_get("like_count")?,
        });
    }

    Ok(PublicCuratorPageData {
        profile,
        follower_count: stats_row.try_get("follower_count")?,
        like_count: stats_row.try_get("like_count")?,
        subscriber_count,
        viewer_is_owner,
        viewer_is_subscribed,
        platform_fee_bps: CURATOR_SUPPORT_PLATFORM_FEE_BPS,
        payment_gateway_configured,
        playlists,
    })
}

pub async fn create_curator_support_order(
    supporter: &User,
    raw_handle: &str,
    input: CreateCuratorSupportInput,
    billing_cfg: &BillingConfig,
    fallback_app_url: &str,
) -> laravel::Result<CuratorSupportOrderResponse> {
    let supporter_id = identity::owner(supporter)?;
    let handle = validate_curator_handle(raw_handle).map_err(|msg| laravel::abort_with(422, msg))?;
    let idem_key = identity::validate_billing_idempotency_key(&input.idempotency_key)?;
    let kind_norm = input.support_kind.trim().to_ascii_lowercase();
    let monetization_kind = match kind_norm.as_str() {
        "tip" => CreatorMonetizationKind::CuratorTip,
        "monthly_subscription" => CreatorMonetizationKind::CuratorSubscription,
        _ => return Err(laravel::abort_with(422, "Invalid support kind.")),
    };
    let message = validate_clean_text(input.message.as_deref().unwrap_or(""), 280, "message", true)?;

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

    let (order_id, status, currency, fee_breakdown, checkout_url, replay) = db::transaction(async |_| {
        db::query!("SELECT id FROM users WHERE id = {supporter_id} FOR UPDATE")
            .select_one()
            .await?
            .ok_or_else(|| laravel::abort_with(404, "Account not found."))?;

        let curator = db::query!(
            "SELECT id, user_id, verification_status, accepts_fan_support, default_market, support_currency, subscriber_monthly_minor
             FROM media_curator_profiles
             WHERE handle = {handle}"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort_with(404, "Curator not found."))?;

        let curator_profile_id: i64 = curator.try_get("id")?;
        let curator_user_id: i64 = curator.try_get("user_id")?;
        if curator_user_id == supporter_id {
            return Err(laravel::abort_with(422, "Cannot send fan support to yourself."));
        }
        let ver_status: String = curator.try_get("verification_status")?;
        let accepts: bool = curator.try_get("accepts_fan_support")?;
        if ver_status == "suspended" || !accepts {
            return Err(laravel::abort_with(
                403,
                "This curator is not currently accepting fan support.",
            ));
        }
        let curator_market: String = curator.try_get("default_market")?;
        if curator_market != input.market.as_str() {
            return Err(laravel::abort_with(
                422,
                "Selected billing market does not match this curator's configured market.",
            ));
        }
        let currency = CurrencyCode::parse(&curator.try_get::<String>("support_currency")?)
            .ok_or_else(|| laravel::abort_with(422, "Invalid curator support currency."))?;

        let gross_amount = match monetization_kind {
            CreatorMonetizationKind::CuratorTip => {
                let amount = input
                    .amount_minor
                    .ok_or_else(|| laravel::abort_with(422, "Tip amount is required."))?;
                validate_creator_price_minor(currency, amount).map_err(|msg| laravel::abort_with(422, msg))?;
                amount
            }
            CreatorMonetizationKind::CuratorSubscription => {
                let sub_price: i64 = curator
                    .try_get::<Option<i64>>("subscriber_monthly_minor")?
                    .ok_or_else(|| laravel::abort_with(422, "Curator does not offer monthly subscriptions."))?;
                if let Some(provided) = input.amount_minor
                    && provided != sub_price
                {
                    return Err(laravel::abort_with(
                        422,
                        "Subscription amount does not match curator monthly price.",
                    ));
                }
                validate_creator_price_minor(currency, sub_price).map_err(|msg| laravel::abort_with(422, msg))?;
                sub_price
            }
            _ => return Err(laravel::abort_with(422, "Invalid support kind.")),
        };

        if let Some(ex) = db::query!(
            "SELECT id, curator_profile_id, support_kind, status, market, payment_rail, currency,
                    gross_amount_minor, platform_fee_bps, platform_fee_minor, creator_net_minor
             FROM media_curator_supports
             WHERE supporter_user_id = {supporter_id} AND idempotency_key = {idem_key}"
        )
        .select_one()
        .await?
        {
            if ex.try_get::<i64>("curator_profile_id")? != curator_profile_id
                || ex.try_get::<String>("support_kind")? != kind_norm
                || ex.try_get::<String>("market")? != input.market.as_str()
                || ex.try_get::<String>("payment_rail")? != input.payment_rail.as_str()
                || ex.try_get::<i64>("gross_amount_minor")? != gross_amount
            {
                return Err(laravel::abort_with(
                    409,
                    "Idempotency key was already used with different support parameters.",
                ));
            }
            let breakdown = roxifile_core::billing::PlatformFeeBreakdown {
                gross_minor: ex.try_get("gross_amount_minor")?,
                fee_bps: ex.try_get("platform_fee_bps")?,
                platform_fee_minor: ex.try_get("platform_fee_minor")?,
                creator_net_minor: ex.try_get("creator_net_minor")?,
            };
            let ex_id: i64 = ex.try_get("id")?;
            let checkout_url = if channel_allows_external_web_checkout(input.distribution_channel)
                && !rail_requires_store_iap_receipt(input.payment_rail)
            {
                let base_url = billing_cfg
                    .checkout_base_url()
                    .unwrap_or_else(|| fallback_app_url.trim_end_matches('/').to_owned());
                Some(format!("{base_url}/curators/checkout/{}/{ex_id}", input.payment_rail.as_str()))
            } else {
                None
            };
            return Ok((
                ex_id,
                ex.try_get::<String>("status")?,
                currency,
                breakdown,
                checkout_url,
                true,
            ));
        }

        let breakdown = calculate_creator_fee_breakdown(monetization_kind, gross_amount);
        let market_s = input.market.as_str();
        let rail_s = input.payment_rail.as_str();
        let currency_s = currency.as_str();
        let gross_minor = breakdown.gross_minor;
        let fee_bps = breakdown.fee_bps;
        let fee_minor = breakdown.platform_fee_minor;
        let net_minor = breakdown.creator_net_minor;

        let new_id = db::query!(
            "INSERT INTO media_curator_supports
             (curator_profile_id, supporter_user_id, support_kind, status, market, payment_rail, currency,
              gross_amount_minor, platform_fee_bps, platform_fee_minor, creator_net_minor, idempotency_key, message)
             VALUES ({curator_profile_id}, {supporter_id}, {kind_norm}, 'pending', {market_s}, {rail_s}, {currency_s},
                     {gross_minor}, {fee_bps}, {fee_minor}, {net_minor}, {idem_key}, {message})
             RETURNING id"
        )
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort_with(500, "Failed to create curator support order."))?;

        let checkout_url = if channel_allows_external_web_checkout(input.distribution_channel)
            && !rail_requires_store_iap_receipt(input.payment_rail)
        {
            let base_url = billing_cfg
                .checkout_base_url()
                .unwrap_or_else(|| fallback_app_url.trim_end_matches('/').to_owned());
            Some(format!("{base_url}/curators/checkout/{rail_s}/{new_id}"))
        } else {
            None
        };

        identity::record_audit_event(
            Some(supporter_id),
            Some(curator_user_id),
            "curator_support_created",
            "Created fan support checkout order",
            json!({
                "support_id": new_id,
                "handle": handle,
                "support_kind": kind_norm,
                "gross_amount_minor": gross_minor,
                "platform_fee_minor": fee_minor,
                "creator_net_minor": net_minor,
                "currency": currency_s,
            }),
        )
        .await?;

        Ok::<_, laravel::Error>((new_id, "pending".to_owned(), currency, breakdown, checkout_url, false))
    })
    .await?;

    Ok(CuratorSupportOrderResponse {
        order_id: order_id.to_string(),
        curator_handle: handle,
        support_kind: kind_norm,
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
pub async fn settle_curator_support_webhook(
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
            "SELECT id, support_kind, status, payment_rail, currency, gross_amount_minor, supporter_user_id, curator_profile_id
             FROM media_curator_supports
             WHERE id = {order_id}
             FOR UPDATE"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort_with(404, "Curator support order not found."))?;

        let order_rail: String = row.try_get("payment_rail")?;
        let order_currency: String = row.try_get("currency")?;
        let order_amount: i64 = row.try_get("gross_amount_minor")?;
        if order_rail != rail_s || order_currency != upper_currency || order_amount != amount_minor {
            return Err(laravel::abort_with(
                422,
                "Webhook payment details do not match curator support order.",
            ));
        }

        let current_status: String = row.try_get("status")?;
        if current_status != "pending" {
            return Ok((false, current_status));
        }
        let kind: String = row.try_get("support_kind")?;
        let (next_status, is_sub) = if kind == "monthly_subscription" {
            ("active", true)
        } else {
            ("completed", false)
        };
        db::query!(
            "UPDATE media_curator_supports
             SET status = {next_status},
                 provider_reference = COALESCE({provider_reference}, provider_reference),
                 completed_at = clock_timestamp(),
                 expires_at = CASE WHEN {is_sub} THEN clock_timestamp() + interval '30 days' ELSE expires_at END,
                 updated_at = clock_timestamp()
             WHERE id = {order_id}"
        )
        .update()
        .await?;

        let supporter_id: i64 = row.try_get("supporter_user_id")?;
        let curator_owner_id = db::query!(
            "SELECT user_id FROM media_curator_profiles WHERE id = (SELECT curator_profile_id FROM media_curator_supports WHERE id = {order_id})"
        )
        .scalar::<i64>()
        .await?;
        identity::record_audit_event(
            Some(supporter_id),
            curator_owner_id,
            "curator_support_settled",
            "Verified PSP webhook settled curator fan support",
            json!({
                "support_id": order_id,
                "support_kind": kind,
                "status": next_status,
                "payment_rail": rail_s,
            }),
        )
        .await?;

        Ok((false, next_status.to_owned()))
    })
    .await
}

pub async fn admin_verify_curator(
    admin_actor: &User,
    profile_id: i64,
    next_status: &str,
    reason: &str,
    password: &Password,
) -> laravel::Result<CuratorProfileSummary> {
    if profile_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid curator profile identifier."));
    }
    let clean_status = next_status.trim().to_ascii_lowercase();
    if !matches!(
        clean_status.as_str(),
        "unverified" | "pending" | "verified" | "suspended"
    ) {
        return Err(laravel::abort_with(422, "Invalid curator verification status."));
    }
    let clean_reason = validate_clean_text(reason, 255, "reason", false)?;

    db::transaction(async |_| {
        let admin_id = identity::verify_admin_actor_with_password(admin_actor, password).await?;
        let profile = MediaCuratorProfile::find(profile_id)
            .await?
            .ok_or_else(|| laravel::abort_with(404, "Curator profile not found."))?;
        let target_owner = i64::try_from(profile.user_id)?;
        let disable_support = clean_status == "suspended";
        let stamp_verified = clean_status == "verified";

        let row = db::query!(
            "UPDATE media_curator_profiles
             SET verification_status = {clean_status},
                 verified_by_user_id = CASE WHEN {stamp_verified} THEN {admin_id} ELSE verified_by_user_id END,
                 verified_at = CASE WHEN {stamp_verified} THEN clock_timestamp() ELSE verified_at END,
                 accepts_fan_support = CASE WHEN {disable_support} THEN false ELSE accepts_fan_support END,
                 updated_at = clock_timestamp()
             WHERE id = {profile_id}
             RETURNING id, handle, display_name, bio, verification_status, accepts_fan_support,
                       default_market, support_currency, suggested_tip_minor, subscriber_monthly_minor,
                       floor(extract(epoch FROM original_content_attested_at))::bigint AS attested_unix,
                       floor(extract(epoch FROM verified_at))::bigint AS verified_unix"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort_with(500, "Failed to update curator verification status."))?;

        identity::record_audit_event(
            Some(admin_id),
            Some(target_owner),
            "administrator_curator_verification_updated",
            "Administrator updated curator verification status",
            json!({
                "profile_id": profile_id,
                "verification_status": clean_status,
                "reason": clean_reason,
            }),
        )
        .await?;

        map_profile_row(&row)
    })
    .await
}
