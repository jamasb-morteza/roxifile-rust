export type BillingMarket = 'iran' | 'international';
export type PlanTier = 'free' | 'plus_pro' | 'workspaces';
export type CurrencyCode = 'IRR' | 'USD' | 'EUR';

export interface BillingRailAvailability {
    rail: string;
    status: string;
    requires_store_iap_receipt: boolean;
}

export interface BillingCatalogOffer {
    sku: string;
    kind: 'plan_subscription' | 's3_edge_pack' | 'ai_credit_pack';
    plan_tier: PlanTier | null;
    billing_period: 'monthly' | 'yearly' | 'one_time';
    market: BillingMarket;
    currency: CurrencyCode;
    unit_amount_minor: number;
    formatted_price: string;
    edge_storage_bytes: string;
    ai_credits_grant: number;
    seats_included: number;
}

export interface BillingCatalogResponse {
    market: BillingMarket;
    distribution_channel: string;
    channel_allows_external_web_checkout: boolean;
    allowed_rails: BillingRailAvailability[];
    offers: BillingCatalogOffer[];
    zero_privacy_penalty_note: string;
}

export interface BillingEntitlementsResponse {
    effective_tier: PlanTier;
    gates_enforced?: boolean;
    free_launch_mode?: boolean;
    capabilities: {
        plan_tier: PlanTier;
        local_telegram_drives_unlimited: boolean;
        local_roxif001_vault: boolean;
        direct_lan_mesh_p2p: boolean;
        on_device_music_player: boolean;
        zero_privacy_penalty_guaranteed: boolean;
        music_pro_features: boolean;
        always_on_cloud_share_bridge: boolean;
        custom_share_branding: boolean;
        cross_device_sync: boolean;
        managed_wan_mesh_relay: boolean;
        workspaces_rbac_and_encrypted: boolean;
        hosted_ai_and_mcp: boolean;
        max_share_link_ttl_days: number | null;
        offline_cache_soft_cap_mb: number | null;
        workspace_seat_limit: number;
        s3_edge_storage_bytes: number;
        ai_credits_balance: number;
    };
    subscription: {
        id: string;
        plan_tier: PlanTier;
        status: string;
        market: BillingMarket;
        distribution_channel: string;
        payment_rail: string;
        billing_period: string;
        seat_count: number;
        current_period_start_unix: string;
        current_period_end_unix: string | null;
        cancel_at_period_end: boolean;
        canceled_at_unix: string | null;
    } | null;
    active_addons: Array<{
        id: string;
        addon_sku: string;
        addon_kind: string;
        edge_storage_bytes: string;
        status: string;
        starts_at_unix: string;
        expires_at_unix: string | null;
    }>;
}

export type GatedFeatureKey =
    | 'music_pro_features'
    | 'always_on_share_bridge'
    | 'cross_device_sync'
    | 'managed_wan_mesh_relay'
    | 'workspaces_rbac_and_encrypted'
    | 'hosted_ai_and_mcp';

export function isFeatureUnlocked(
    entitlements: BillingEntitlementsResponse | null | undefined,
    feature: GatedFeatureKey,
): boolean {
    if (!entitlements) return true;
    const enforced = entitlements.gates_enforced ?? !(entitlements.free_launch_mode ?? true);
    if (!enforced) return true;
    const caps = entitlements.capabilities;
    switch (feature) {
        case 'music_pro_features':
            return caps.music_pro_features;
        case 'always_on_share_bridge':
            return caps.always_on_cloud_share_bridge;
        case 'cross_device_sync':
            return caps.cross_device_sync;
        case 'managed_wan_mesh_relay':
            return caps.managed_wan_mesh_relay;
        case 'workspaces_rbac_and_encrypted':
            return caps.workspaces_rbac_and_encrypted;
        case 'hosted_ai_and_mcp':
            return caps.hosted_ai_and_mcp;
    }
}

export function formatMinorCurrency(currency: CurrencyCode, amountMinor: number, locale: 'en' | 'fa'): string {
    const safe = Math.max(0, Math.trunc(amountMinor));
    if (currency === 'IRR') {
        const toman = Math.trunc(safe / 10);
        const formatted = toman.toLocaleString(locale === 'fa' ? 'fa-IR' : 'en-US');
        return locale === 'fa' ? `${formatted} تومان` : `${formatted} Toman`;
    }
    const whole = Math.trunc(safe / 100).toLocaleString('en-US');
    const frac = String(safe % 100).padStart(2, '0');
    return currency === 'EUR' ? `EUR ${whole}.${frac}` : `$${whole}.${frac}`;
}

export function labelForTier(tier: PlanTier, locale: 'en' | 'fa'): string {
    if (tier === 'workspaces') return locale === 'fa' ? 'فضای کاری' : 'Workspaces';
    if (tier === 'plus_pro') return locale === 'fa' ? 'پلاس / پرو' : 'Plus / Pro';
    return locale === 'fa' ? 'رایگان' : 'Free';
}

export function labelForRail(rail: string, locale: 'en' | 'fa'): string {
    switch (rail) {
        case 'zarinpal':
            return locale === 'fa' ? 'زرین‌پال' : 'Zarinpal';
        case 'idpay':
            return locale === 'fa' ? 'آیدی‌پی' : 'IDPay';
        case 'stripe_checkout':
            return 'Stripe';
        case 'paddle_web':
            return 'Paddle';
        case 'cafe_bazaar_iap':
            return locale === 'fa' ? 'کافه‌بازار' : 'Cafe Bazaar';
        case 'myket_iap':
            return locale === 'fa' ? 'مایکت' : 'Myket';
        case 'google_play_billing':
            return 'Google Play';
        case 'apple_app_store_iap':
            return 'App Store';
        case 'admin_grant':
            return locale === 'fa' ? 'تخصیص مدیر' : 'Admin grant';
        default:
            return rail;
    }
}
