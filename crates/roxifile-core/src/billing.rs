use serde::{Deserialize, Serialize};

pub const GIB: i64 = 1024 * 1024 * 1024;
pub const FREE_SHARE_LINK_TTL_DAYS: i32 = 7;
pub const FREE_OFFLINE_CACHE_SOFT_CAP_MB: i64 = 2048;
pub const PLUS_PRO_BASE_S3_EDGE_BYTES: i64 = 10 * GIB;
pub const WORKSPACES_BASE_S3_EDGE_BYTES: i64 = 50 * GIB;
pub const WORKSPACES_MIN_SEATS: i32 = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanTier {
    Free,
    PlusPro,
    Workspaces,
}

impl PlanTier {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Free => "free",
            Self::PlusPro => "plus_pro",
            Self::Workspaces => "workspaces",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "free" => Some(Self::Free),
            "plus_pro" | "plus" | "pro" => Some(Self::PlusPro),
            "workspaces" | "workspace" | "team" | "teams" => Some(Self::Workspaces),
            _ => None,
        }
    }

    /// Maps a `user_plans.slug` (including legacy `"standard"`) to a canonical tier.
    pub fn from_plan_slug(slug: &str) -> Self {
        Self::parse(slug).unwrap_or(Self::Free)
    }

    /// Canonical `user_plans.slug` synchronized into PostgreSQL on subscription activation.
    pub fn user_plan_slug(&self) -> &'static str {
        match self {
            Self::Free => "free",
            Self::PlusPro => "pro",
            Self::Workspaces => "workspaces",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OfferKind {
    PlanSubscription,
    S3EdgePack,
    AiCreditPack,
}

impl OfferKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::PlanSubscription => "plan_subscription",
            Self::S3EdgePack => "s3_edge_pack",
            Self::AiCreditPack => "ai_credit_pack",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "plan_subscription" => Some(Self::PlanSubscription),
            "s3_edge_pack" => Some(Self::S3EdgePack),
            "ai_credit_pack" => Some(Self::AiCreditPack),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BillingPeriod {
    Monthly,
    Yearly,
    OneTime,
}

impl BillingPeriod {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Monthly => "monthly",
            Self::Yearly => "yearly",
            Self::OneTime => "one_time",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "monthly" => Some(Self::Monthly),
            "yearly" => Some(Self::Yearly),
            "one_time" => Some(Self::OneTime),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BillingMarket {
    Iran,
    International,
}

impl BillingMarket {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Iran => "iran",
            Self::International => "international",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "iran" | "ir" => Some(Self::Iran),
            "international" | "intl" | "global" => Some(Self::International),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CurrencyCode {
    #[serde(rename = "IRR")]
    Irr,
    #[serde(rename = "USD")]
    Usd,
    #[serde(rename = "EUR")]
    Eur,
}

impl CurrencyCode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Irr => "IRR",
            Self::Usd => "USD",
            Self::Eur => "EUR",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_uppercase().as_str() {
            "IRR" => Some(Self::Irr),
            "USD" => Some(Self::Usd),
            "EUR" => Some(Self::Eur),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DistributionChannel {
    WebDirect,
    AndroidDirectApk,
    GooglePlay,
    AppleAppStore,
}

impl DistributionChannel {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::WebDirect => "web_direct",
            Self::AndroidDirectApk => "android_direct_apk",
            Self::GooglePlay => "google_play",
            Self::AppleAppStore => "apple_app_store",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "web_direct" | "web" => Some(Self::WebDirect),
            "android_direct_apk" | "direct_apk" | "apk" => Some(Self::AndroidDirectApk),
            "google_play" | "play" => Some(Self::GooglePlay),
            "apple_app_store" | "app_store" | "ios" => Some(Self::AppleAppStore),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PaymentRail {
    Zarinpal,
    Idpay,
    StripeCheckout,
    PaddleWeb,
    GooglePlayBilling,
    AppleAppStoreIap,
    CafeBazaarIap,
    MyketIap,
    AdminGrant,
}

impl PaymentRail {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Zarinpal => "zarinpal",
            Self::Idpay => "idpay",
            Self::StripeCheckout => "stripe_checkout",
            Self::PaddleWeb => "paddle_web",
            Self::GooglePlayBilling => "google_play_billing",
            Self::AppleAppStoreIap => "apple_app_store_iap",
            Self::CafeBazaarIap => "cafe_bazaar_iap",
            Self::MyketIap => "myket_iap",
            Self::AdminGrant => "admin_grant",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "zarinpal" => Some(Self::Zarinpal),
            "idpay" => Some(Self::Idpay),
            "stripe_checkout" | "stripe" => Some(Self::StripeCheckout),
            "paddle_web" | "paddle" => Some(Self::PaddleWeb),
            "google_play_billing" | "google_play" => Some(Self::GooglePlayBilling),
            "apple_app_store_iap" | "apple_iap" => Some(Self::AppleAppStoreIap),
            "cafe_bazaar_iap" | "bazaar" => Some(Self::CafeBazaarIap),
            "myket_iap" | "myket" => Some(Self::MyketIap),
            "admin_grant" => Some(Self::AdminGrant),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubscriptionStatus {
    Active,
    Trialing,
    PastDue,
    GracePeriod,
    Canceled,
    Expired,
}

impl SubscriptionStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Trialing => "trialing",
            Self::PastDue => "past_due",
            Self::GracePeriod => "grace_period",
            Self::Canceled => "canceled",
            Self::Expired => "expired",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "active" => Some(Self::Active),
            "trialing" => Some(Self::Trialing),
            "past_due" => Some(Self::PastDue),
            "grace_period" => Some(Self::GracePeriod),
            "canceled" => Some(Self::Canceled),
            "expired" => Some(Self::Expired),
            _ => None,
        }
    }

    pub fn grants_access(&self) -> bool {
        matches!(self, Self::Active | Self::Trialing | Self::PastDue | Self::GracePeriod)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntitlementCapabilities {
    pub plan_tier: PlanTier,
    // ROXI-TRUST.14 invariants (never gated or degraded by privacy choices or paywalls).
    pub local_telegram_drives_unlimited: bool,
    pub local_roxif001_vault: bool,
    pub direct_lan_mesh_p2p: bool,
    pub on_device_music_player: bool,
    pub zero_privacy_penalty_guaranteed: bool,
    // Paid tier and add-on capabilities (foundation for ROXI-MOBILE.16).
    pub music_pro_features: bool,
    pub always_on_cloud_share_bridge: bool,
    pub custom_share_branding: bool,
    pub cross_device_sync: bool,
    pub managed_wan_mesh_relay: bool,
    pub workspaces_rbac_and_encrypted: bool,
    pub hosted_ai_and_mcp: bool,
    pub max_share_link_ttl_days: Option<i32>,
    pub offline_cache_soft_cap_mb: Option<i64>,
    pub workspace_seat_limit: i32,
    pub s3_edge_storage_bytes: i64,
    pub ai_credits_balance: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GatedFeature {
    MusicProFeatures,
    AlwaysOnShareBridge,
    CrossDeviceSync,
    ManagedWanMeshRelay,
    WorkspacesRbacAndEncrypted,
    HostedAiAndMcp,
}

impl GatedFeature {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::MusicProFeatures => "music_pro_features",
            Self::AlwaysOnShareBridge => "always_on_share_bridge",
            Self::CrossDeviceSync => "cross_device_sync",
            Self::ManagedWanMeshRelay => "managed_wan_mesh_relay",
            Self::WorkspacesRbacAndEncrypted => "workspaces_rbac_and_encrypted",
            Self::HostedAiAndMcp => "hosted_ai_and_mcp",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "music_pro_features" => Some(Self::MusicProFeatures),
            "always_on_share_bridge" => Some(Self::AlwaysOnShareBridge),
            "cross_device_sync" => Some(Self::CrossDeviceSync),
            "managed_wan_mesh_relay" => Some(Self::ManagedWanMeshRelay),
            "workspaces_rbac_and_encrypted" => Some(Self::WorkspacesRbacAndEncrypted),
            "hosted_ai_and_mcp" => Some(Self::HostedAiAndMcp),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeatureGateDecision {
    pub feature: GatedFeature,
    pub allowed: bool,
    pub enforced: bool,
    pub required_tier: PlanTier,
    pub reason_code: &'static str,
}

pub fn required_tier_for(feature: GatedFeature) -> PlanTier {
    match feature {
        GatedFeature::WorkspacesRbacAndEncrypted => PlanTier::Workspaces,
        GatedFeature::MusicProFeatures
        | GatedFeature::AlwaysOnShareBridge
        | GatedFeature::CrossDeviceSync
        | GatedFeature::ManagedWanMeshRelay
        | GatedFeature::HostedAiAndMcp => PlanTier::PlusPro,
    }
}

pub fn evaluate_feature_gate(
    caps: &EntitlementCapabilities,
    feature: GatedFeature,
    enforce_gates: bool,
) -> FeatureGateDecision {
    let required_tier = required_tier_for(feature);
    if !enforce_gates {
        return FeatureGateDecision {
            feature,
            allowed: true,
            enforced: false,
            required_tier,
            reason_code: "free_launch_mode",
        };
    }

    let (allowed, denial_code) = match feature {
        GatedFeature::MusicProFeatures => (caps.music_pro_features, "requires_plus_pro"),
        GatedFeature::AlwaysOnShareBridge => (caps.always_on_cloud_share_bridge, "requires_plus_pro"),
        GatedFeature::CrossDeviceSync => (caps.cross_device_sync, "requires_plus_pro"),
        GatedFeature::ManagedWanMeshRelay => (caps.managed_wan_mesh_relay, "requires_plus_pro"),
        GatedFeature::WorkspacesRbacAndEncrypted => (caps.workspaces_rbac_and_encrypted, "requires_workspaces"),
        GatedFeature::HostedAiAndMcp => (caps.hosted_ai_and_mcp, "requires_plus_pro_or_ai_credits"),
    };

    FeatureGateDecision {
        feature,
        allowed,
        enforced: true,
        required_tier,
        reason_code: if allowed { "allowed" } else { denial_code },
    }
}

pub fn evaluate_share_link_policy(
    caps: &EntitlementCapabilities,
    expires_in_seconds: Option<i64>,
    has_password: bool,
    max_downloads: Option<i32>,
    enforce_gates: bool,
) -> FeatureGateDecision {
    if !enforce_gates {
        return FeatureGateDecision {
            feature: GatedFeature::AlwaysOnShareBridge,
            allowed: true,
            enforced: false,
            required_tier: PlanTier::PlusPro,
            reason_code: "free_launch_mode",
        };
    }

    if caps.always_on_cloud_share_bridge {
        return FeatureGateDecision {
            feature: GatedFeature::AlwaysOnShareBridge,
            allowed: true,
            enforced: true,
            required_tier: PlanTier::PlusPro,
            reason_code: "allowed",
        };
    }

    if has_password || max_downloads.is_some() {
        return FeatureGateDecision {
            feature: GatedFeature::AlwaysOnShareBridge,
            allowed: false,
            enforced: true,
            required_tier: PlanTier::PlusPro,
            reason_code: "share_controls_require_plus_pro",
        };
    }

    let max_secs = i64::from(caps.max_share_link_ttl_days.unwrap_or(FREE_SHARE_LINK_TTL_DAYS)) * 86_400;
    if expires_in_seconds.is_none() || expires_in_seconds.is_some_and(|s| s > max_secs) {
        return FeatureGateDecision {
            feature: GatedFeature::AlwaysOnShareBridge,
            allowed: false,
            enforced: true,
            required_tier: PlanTier::PlusPro,
            reason_code: "share_ttl_exceeds_free_cap",
        };
    }

    FeatureGateDecision {
        feature: GatedFeature::AlwaysOnShareBridge,
        allowed: true,
        enforced: true,
        required_tier: PlanTier::Free,
        reason_code: "allowed",
    }
}

pub fn evaluate_workspace_seat_policy(
    caps: &EntitlementCapabilities,
    projected_seats: i32,
    encrypted: bool,
    enforce_gates: bool,
) -> FeatureGateDecision {
    if !enforce_gates {
        return FeatureGateDecision {
            feature: GatedFeature::WorkspacesRbacAndEncrypted,
            allowed: true,
            enforced: false,
            required_tier: if encrypted {
                PlanTier::Workspaces
            } else {
                PlanTier::PlusPro
            },
            reason_code: "free_launch_mode",
        };
    }

    if encrypted && !caps.workspaces_rbac_and_encrypted {
        return FeatureGateDecision {
            feature: GatedFeature::WorkspacesRbacAndEncrypted,
            allowed: false,
            enforced: true,
            required_tier: PlanTier::Workspaces,
            reason_code: "encrypted_workspace_requires_workspaces",
        };
    }

    if projected_seats > caps.workspace_seat_limit {
        return FeatureGateDecision {
            feature: GatedFeature::WorkspacesRbacAndEncrypted,
            allowed: false,
            enforced: true,
            required_tier: if projected_seats > 3 {
                PlanTier::Workspaces
            } else {
                PlanTier::PlusPro
            },
            reason_code: "workspace_seat_limit_exceeded",
        };
    }

    FeatureGateDecision {
        feature: GatedFeature::WorkspacesRbacAndEncrypted,
        allowed: true,
        enforced: true,
        required_tier: caps.plan_tier,
        reason_code: "allowed",
    }
}

pub fn resolve_entitlement_capabilities(
    tier: PlanTier,
    seat_count: i32,
    addon_s3_edge_bytes: i64,
    ai_credits_balance: i64,
) -> EntitlementCapabilities {
    let safe_addons = addon_s3_edge_bytes.max(0);
    let safe_credits = ai_credits_balance.max(0);
    let safe_seats = seat_count.max(1);

    let (base_edge_bytes, workspace_seat_limit, max_share_link_ttl_days, offline_cache_soft_cap_mb) = match tier {
        PlanTier::Free => (
            0,
            1,
            Some(FREE_SHARE_LINK_TTL_DAYS),
            Some(FREE_OFFLINE_CACHE_SOFT_CAP_MB),
        ),
        PlanTier::PlusPro => (PLUS_PRO_BASE_S3_EDGE_BYTES, safe_seats.max(3), None, None),
        PlanTier::Workspaces => (
            WORKSPACES_BASE_S3_EDGE_BYTES,
            safe_seats.max(WORKSPACES_MIN_SEATS),
            None,
            None,
        ),
    };

    let is_paid = tier != PlanTier::Free;
    EntitlementCapabilities {
        plan_tier: tier,
        local_telegram_drives_unlimited: true,
        local_roxif001_vault: true,
        direct_lan_mesh_p2p: true,
        on_device_music_player: true,
        zero_privacy_penalty_guaranteed: true,
        music_pro_features: is_paid,
        always_on_cloud_share_bridge: is_paid,
        custom_share_branding: is_paid,
        cross_device_sync: is_paid,
        managed_wan_mesh_relay: is_paid,
        workspaces_rbac_and_encrypted: tier == PlanTier::Workspaces,
        hosted_ai_and_mcp: is_paid || safe_credits > 0,
        max_share_link_ttl_days,
        offline_cache_soft_cap_mb,
        workspace_seat_limit,
        s3_edge_storage_bytes: base_edge_bytes.saturating_add(safe_addons),
        ai_credits_balance: safe_credits,
    }
}

pub fn allowed_rails_for(market: BillingMarket, channel: DistributionChannel) -> &'static [PaymentRail] {
    match channel {
        DistributionChannel::GooglePlay => &[PaymentRail::GooglePlayBilling],
        DistributionChannel::AppleAppStore => &[PaymentRail::AppleAppStoreIap],
        DistributionChannel::WebDirect => match market {
            BillingMarket::Iran => &[PaymentRail::Zarinpal, PaymentRail::Idpay],
            BillingMarket::International => &[PaymentRail::StripeCheckout, PaymentRail::PaddleWeb],
        },
        DistributionChannel::AndroidDirectApk => match market {
            BillingMarket::Iran => &[
                PaymentRail::Zarinpal,
                PaymentRail::Idpay,
                PaymentRail::CafeBazaarIap,
                PaymentRail::MyketIap,
            ],
            BillingMarket::International => &[PaymentRail::StripeCheckout, PaymentRail::PaddleWeb],
        },
    }
}

pub fn is_rail_allowed(market: BillingMarket, channel: DistributionChannel, rail: PaymentRail) -> bool {
    allowed_rails_for(market, channel).contains(&rail)
}

pub fn channel_allows_external_web_checkout(channel: DistributionChannel) -> bool {
    matches!(
        channel,
        DistributionChannel::WebDirect | DistributionChannel::AndroidDirectApk
    )
}

pub fn rail_requires_store_iap_receipt(rail: PaymentRail) -> bool {
    matches!(
        rail,
        PaymentRail::GooglePlayBilling
            | PaymentRail::AppleAppStoreIap
            | PaymentRail::CafeBazaarIap
            | PaymentRail::MyketIap
    )
}

pub fn rail_supports_psp_webhook(rail: PaymentRail) -> bool {
    matches!(
        rail,
        PaymentRail::Zarinpal | PaymentRail::Idpay | PaymentRail::StripeCheckout | PaymentRail::PaddleWeb
    )
}

pub fn irr_to_toman(irr_minor: i64) -> i64 {
    irr_minor / 10
}

fn format_with_commas(value: i64) -> String {
    let digits = value.unsigned_abs().to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (idx, ch) in digits.chars().rev().enumerate() {
        if idx > 0 && idx % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    let formatted: String = out.chars().rev().collect();
    if value < 0 { format!("-{formatted}") } else { formatted }
}

pub fn format_minor_amount(currency: CurrencyCode, amount_minor: i64) -> String {
    let safe = amount_minor.max(0);
    match currency {
        CurrencyCode::Irr => format!("{} Toman", format_with_commas(irr_to_toman(safe))),
        CurrencyCode::Usd => format!("${}.{:02}", format_with_commas(safe / 100), safe % 100),
        CurrencyCode::Eur => format!("EUR {}.{:02}", format_with_commas(safe / 100), safe % 100),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_free_pro_workspaces_and_preserves_trust_14_invariants() {
        let free = resolve_entitlement_capabilities(PlanTier::Free, 1, 0, 0);
        assert!(free.local_telegram_drives_unlimited);
        assert!(free.local_roxif001_vault);
        assert!(free.direct_lan_mesh_p2p);
        assert!(free.on_device_music_player);
        assert!(free.zero_privacy_penalty_guaranteed);
        assert!(!free.music_pro_features);
        assert!(!free.hosted_ai_and_mcp);
        assert_eq!(free.max_share_link_ttl_days, Some(7));
        assert_eq!(free.offline_cache_soft_cap_mb, Some(2048));
        assert_eq!(free.s3_edge_storage_bytes, 0);

        let free_with_credits = resolve_entitlement_capabilities(PlanTier::Free, 1, 50 * GIB, 500);
        assert!(free_with_credits.hosted_ai_and_mcp);
        assert_eq!(free_with_credits.s3_edge_storage_bytes, 50 * GIB);
        assert_eq!(free_with_credits.ai_credits_balance, 500);

        let pro = resolve_entitlement_capabilities(PlanTier::PlusPro, 1, 250 * GIB, 100);
        assert!(pro.music_pro_features);
        assert!(pro.always_on_cloud_share_bridge);
        assert!(!pro.workspaces_rbac_and_encrypted);
        assert_eq!(pro.max_share_link_ttl_days, None);
        assert_eq!(pro.s3_edge_storage_bytes, 260 * GIB);
        assert_eq!(pro.workspace_seat_limit, 3);

        let ws = resolve_entitlement_capabilities(PlanTier::Workspaces, 12, 0, 0);
        assert!(ws.workspaces_rbac_and_encrypted);
        assert_eq!(ws.workspace_seat_limit, 12);
        assert_eq!(ws.s3_edge_storage_bytes, 50 * GIB);
    }

    #[test]
    fn enforces_store_and_dual_market_rail_compliance() {
        assert_eq!(
            allowed_rails_for(BillingMarket::Iran, DistributionChannel::GooglePlay),
            &[PaymentRail::GooglePlayBilling]
        );
        assert_eq!(
            allowed_rails_for(BillingMarket::International, DistributionChannel::AppleAppStore),
            &[PaymentRail::AppleAppStoreIap]
        );
        assert!(!is_rail_allowed(
            BillingMarket::Iran,
            DistributionChannel::GooglePlay,
            PaymentRail::Zarinpal
        ));
        assert!(!is_rail_allowed(
            BillingMarket::International,
            DistributionChannel::AppleAppStore,
            PaymentRail::StripeCheckout
        ));
        assert!(!channel_allows_external_web_checkout(DistributionChannel::GooglePlay));
        assert!(!channel_allows_external_web_checkout(
            DistributionChannel::AppleAppStore
        ));
        assert!(channel_allows_external_web_checkout(DistributionChannel::WebDirect));
        assert!(channel_allows_external_web_checkout(
            DistributionChannel::AndroidDirectApk
        ));
        assert!(is_rail_allowed(
            BillingMarket::Iran,
            DistributionChannel::AndroidDirectApk,
            PaymentRail::CafeBazaarIap
        ));
        assert!(is_rail_allowed(
            BillingMarket::Iran,
            DistributionChannel::WebDirect,
            PaymentRail::Zarinpal
        ));
        assert!(is_rail_allowed(
            BillingMarket::International,
            DistributionChannel::WebDirect,
            PaymentRail::StripeCheckout
        ));
        assert!(!is_rail_allowed(
            BillingMarket::International,
            DistributionChannel::WebDirect,
            PaymentRail::Zarinpal
        ));
    }

    #[test]
    fn formats_integer_currencies_and_maps_slugs() {
        assert_eq!(irr_to_toman(1_990_000), 199_000);
        assert_eq!(format_minor_amount(CurrencyCode::Irr, 1_990_000), "199,000 Toman");
        assert_eq!(format_minor_amount(CurrencyCode::Usd, 499), "$4.99");
        assert_eq!(format_minor_amount(CurrencyCode::Eur, 1205), "EUR 12.05");
        assert_eq!(PlanTier::from_plan_slug("standard"), PlanTier::Free);
        assert_eq!(PlanTier::from_plan_slug("pro"), PlanTier::PlusPro);
        assert_eq!(PlanTier::from_plan_slug("plus_pro"), PlanTier::PlusPro);
        assert_eq!(PlanTier::from_plan_slug("workspaces"), PlanTier::Workspaces);
        assert_eq!(PlanTier::PlusPro.user_plan_slug(), "pro");
    }

    #[test]
    fn evaluates_feature_gates_free_launch_tiers_and_share_workspace_policies() {
        let free = resolve_entitlement_capabilities(PlanTier::Free, 1, 0, 0);
        let free_credits = resolve_entitlement_capabilities(PlanTier::Free, 1, 0, 2);
        let pro = resolve_entitlement_capabilities(PlanTier::PlusPro, 1, 0, 0);
        let ws = resolve_entitlement_capabilities(PlanTier::Workspaces, 6, 0, 0);

        let all_features = [
            GatedFeature::MusicProFeatures,
            GatedFeature::AlwaysOnShareBridge,
            GatedFeature::CrossDeviceSync,
            GatedFeature::ManagedWanMeshRelay,
            GatedFeature::WorkspacesRbacAndEncrypted,
            GatedFeature::HostedAiAndMcp,
        ];

        for feature in all_features {
            assert_eq!(GatedFeature::parse(feature.as_str()), Some(feature));
            let bypass = evaluate_feature_gate(&free, feature, false);
            assert!(bypass.allowed);
            assert!(!bypass.enforced);
            assert_eq!(bypass.reason_code, "free_launch_mode");

            let denied = evaluate_feature_gate(&free, feature, true);
            assert!(!denied.allowed);
            assert!(denied.enforced);
        }

        // Credits unlock HostedAiAndMcp on Free without upgrading tier.
        assert!(evaluate_feature_gate(&free_credits, GatedFeature::HostedAiAndMcp, true).allowed);
        assert!(!evaluate_feature_gate(&free_credits, GatedFeature::MusicProFeatures, true).allowed);

        // Plus/Pro unlocks everything except Workspaces RBAC / encrypted workspaces.
        for feature in all_features {
            let dec = evaluate_feature_gate(&pro, feature, true);
            assert_eq!(dec.allowed, feature != GatedFeature::WorkspacesRbacAndEncrypted);
        }
        assert!(evaluate_feature_gate(&ws, GatedFeature::WorkspacesRbacAndEncrypted, true).allowed);

        // Share link policy.
        assert!(evaluate_share_link_policy(&free, None, true, Some(5), false).allowed);
        assert!(evaluate_share_link_policy(&free, Some(7 * 86_400), false, None, true).allowed);
        assert_eq!(
            evaluate_share_link_policy(&free, Some(8 * 86_400), false, None, true).reason_code,
            "share_ttl_exceeds_free_cap"
        );
        assert_eq!(
            evaluate_share_link_policy(&free, None, false, None, true).reason_code,
            "share_ttl_exceeds_free_cap"
        );
        assert_eq!(
            evaluate_share_link_policy(&free, Some(3600), true, None, true).reason_code,
            "share_controls_require_plus_pro"
        );
        assert_eq!(
            evaluate_share_link_policy(&free, Some(3600), false, Some(10), true).reason_code,
            "share_controls_require_plus_pro"
        );
        assert!(evaluate_share_link_policy(&pro, None, true, Some(100), true).allowed);

        // Workspace policy.
        assert!(evaluate_workspace_seat_policy(&free, 10, true, false).allowed);
        assert!(evaluate_workspace_seat_policy(&free, 1, false, true).allowed);
        assert_eq!(
            evaluate_workspace_seat_policy(&free, 2, false, true).reason_code,
            "workspace_seat_limit_exceeded"
        );
        assert_eq!(
            evaluate_workspace_seat_policy(&pro, 2, true, true).reason_code,
            "encrypted_workspace_requires_workspaces"
        );
        assert!(evaluate_workspace_seat_policy(&pro, 3, false, true).allowed);
        assert_eq!(
            evaluate_workspace_seat_policy(&pro, 4, false, true).required_tier,
            PlanTier::Workspaces
        );
        assert!(evaluate_workspace_seat_policy(&ws, 6, true, true).allowed);

        // ROXI-TRUST.14 invariants remain unconditionally true.
        assert!(free.local_telegram_drives_unlimited);
        assert!(free.local_roxif001_vault);
        assert!(free.direct_lan_mesh_p2p);
        assert!(free.on_device_music_player);
        assert!(free.zero_privacy_penalty_guaranteed);
    }
}
