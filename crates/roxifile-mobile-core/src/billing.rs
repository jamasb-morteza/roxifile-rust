use roxifile_core::billing::{
    BillingMarket, DistributionChannel, PaymentRail, PlanTier, allowed_rails_for, channel_allows_external_web_checkout,
    resolve_entitlement_capabilities,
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
            zero_privacy_penalty_guaranteed: caps.zero_privacy_penalty_guaranteed,
            updated_at_unix: now_unix,
        }
    }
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
