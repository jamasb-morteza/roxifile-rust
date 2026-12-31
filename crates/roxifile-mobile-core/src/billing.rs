use roxifile_core::billing::{
    BillingMarket, DistributionChannel, GatedFeature, PaymentRail, PlanTier, allowed_rails_for,
    channel_allows_external_web_checkout, evaluate_feature_gate, resolve_entitlement_capabilities,
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CachedBillingEntitlements {
    pub plan_tier: String,
    pub subscription_status: Option<String>,
    pub s3_edge_storage_bytes: u64,
    pub ai_credits_balance: u64,
    pub music_pro_features: bool,
    pub always_on_cloud_share_bridge: bool,
    pub cross_device_sync: bool,
    pub managed_wan_mesh_relay: bool,
    pub workspaces_rbac_and_encrypted: bool,
    pub hosted_ai_and_mcp: bool,
    pub gates_enforced: bool,
    pub zero_privacy_penalty_guaranteed: bool,
    pub updated_at_unix: i64,
}

impl CachedBillingEntitlements {
    pub fn standalone_free(now_unix: i64) -> Self {
        let caps = resolve_entitlement_capabilities(PlanTier::Free, 1, 0, 0);
        Self {
            plan_tier: caps.plan_tier.as_str().to_owned(),
            subscription_status: None,
            s3_edge_storage_bytes: 0,
            ai_credits_balance: 0,
            music_pro_features: caps.music_pro_features,
            always_on_cloud_share_bridge: caps.always_on_cloud_share_bridge,
            cross_device_sync: caps.cross_device_sync,
            managed_wan_mesh_relay: caps.managed_wan_mesh_relay,
            workspaces_rbac_and_encrypted: caps.workspaces_rbac_and_encrypted,
            hosted_ai_and_mcp: caps.hosted_ai_and_mcp,
            gates_enforced: false,
            zero_privacy_penalty_guaranteed: caps.zero_privacy_penalty_guaranteed,
            updated_at_unix: now_unix,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MobileFeatureGateDecision {
    pub feature: String,
    pub allowed: bool,
    pub enforced: bool,
    pub required_tier: String,
    pub reason_code: String,
}

pub fn evaluate_mobile_feature_gate(
    ent: &CachedBillingEntitlements,
    feature_raw: &str,
) -> Option<MobileFeatureGateDecision> {
    let feature = GatedFeature::parse(feature_raw)?;
    let tier = PlanTier::parse(&ent.plan_tier).unwrap_or(PlanTier::Free);
    let mut caps = resolve_entitlement_capabilities(
        tier,
        1,
        i64::try_from(ent.s3_edge_storage_bytes).unwrap_or(i64::MAX),
        i64::try_from(ent.ai_credits_balance).unwrap_or(i64::MAX),
    );
    caps.music_pro_features = caps.music_pro_features || ent.music_pro_features;
    caps.always_on_cloud_share_bridge = caps.always_on_cloud_share_bridge || ent.always_on_cloud_share_bridge;
    caps.cross_device_sync = caps.cross_device_sync || ent.cross_device_sync;
    caps.managed_wan_mesh_relay = caps.managed_wan_mesh_relay || ent.managed_wan_mesh_relay;
    caps.workspaces_rbac_and_encrypted = caps.workspaces_rbac_and_encrypted || ent.workspaces_rbac_and_encrypted;
    caps.hosted_ai_and_mcp = caps.hosted_ai_and_mcp || ent.hosted_ai_and_mcp;
    let dec = evaluate_feature_gate(&caps, feature, ent.gates_enforced);
    Some(MobileFeatureGateDecision {
        feature: dec.feature.as_str().to_owned(),
        allowed: dec.allowed,
        enforced: dec.enforced,
        required_tier: dec.required_tier.as_str().to_owned(),
        reason_code: dec.reason_code.to_owned(),
    })
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MobileBillingPolicy {
    pub market: String,
    pub distribution_channel: String,
    pub allows_external_web_checkout: bool,
    pub allowed_rails: Vec<String>,
    pub zero_privacy_penalty_guaranteed: bool,
}

pub fn resolve_mobile_billing_policy(market: &str, distribution_channel: &str) -> MobileBillingPolicy {
    let parsed_market = BillingMarket::parse(market).unwrap_or(BillingMarket::International);
    let parsed_channel =
        DistributionChannel::parse(distribution_channel).unwrap_or(DistributionChannel::AndroidDirectApk);
    let rails: Vec<String> = allowed_rails_for(parsed_market, parsed_channel)
        .iter()
        .map(PaymentRail::as_str)
        .map(str::to_owned)
        .collect();
    MobileBillingPolicy {
        market: parsed_market.as_str().to_owned(),
        distribution_channel: parsed_channel.as_str().to_owned(),
        allows_external_web_checkout: channel_allows_external_web_checkout(parsed_channel),
        allowed_rails: rails,
        zero_privacy_penalty_guaranteed: true,
    }
}
