import assert from 'node:assert/strict';
import test from 'node:test';
import {
    formatMinorCurrency,
    isFeatureUnlocked,
    labelForRail,
    labelForTier,
    type BillingEntitlementsResponse,
} from '../../resources/js/lib/billing-helpers.ts';

void test('formatMinorCurrency formats integer IRR/Toman, USD, and EUR accurately', () => {
    assert.equal(formatMinorCurrency('IRR', 1_990_000, 'en'), '199,000 Toman');
    assert.equal(formatMinorCurrency('USD', 499, 'en'), '$4.99');
    assert.equal(formatMinorCurrency('EUR', 1205, 'en'), 'EUR 12.05');
    assert.equal(formatMinorCurrency('IRR', -500, 'en'), '0 Toman');
});

void test('labelForTier and labelForRail localize EN and FA cleanly', () => {
    assert.equal(labelForTier('free', 'en'), 'Free');
    assert.equal(labelForTier('plus_pro', 'fa'), 'پلاس / پرو');
    assert.equal(labelForTier('workspaces', 'en'), 'Workspaces');
    assert.equal(labelForRail('zarinpal', 'fa'), 'زرین‌پال');
    assert.equal(labelForRail('stripe_checkout', 'en'), 'Stripe');
});

void test('isFeatureUnlocked honors Free Launch Mode, tiers, and AI credits', () => {
    const baseCaps = {
        plan_tier: 'free' as const,
        local_telegram_drives_unlimited: true,
        local_roxif001_vault: true,
        direct_lan_mesh_p2p: true,
        on_device_music_player: true,
        zero_privacy_penalty_guaranteed: true,
        music_pro_features: false,
        always_on_cloud_share_bridge: false,
        custom_share_branding: false,
        cross_device_sync: false,
        managed_wan_mesh_relay: false,
        workspaces_rbac_and_encrypted: false,
        hosted_ai_and_mcp: false,
        max_share_link_ttl_days: 7,
        offline_cache_soft_cap_mb: 2048,
        workspace_seat_limit: 1,
        s3_edge_storage_bytes: 0,
        ai_credits_balance: 0,
    };
    const make = (overrides: Partial<BillingEntitlementsResponse>): BillingEntitlementsResponse => ({
        effective_tier: 'free',
        capabilities: baseCaps,
        subscription: null,
        active_addons: [],
        ...overrides,
    });

    const freeLaunch = make({ gates_enforced: false, free_launch_mode: true });
    assert.equal(isFeatureUnlocked(freeLaunch, 'music_pro_features'), true);
    assert.equal(isFeatureUnlocked(freeLaunch, 'workspaces_rbac_and_encrypted'), true);
    assert.equal(isFeatureUnlocked(freeLaunch, 'hosted_ai_and_mcp'), true);

    const freeEnforced = make({ gates_enforced: true, free_launch_mode: false });
    assert.equal(isFeatureUnlocked(freeEnforced, 'music_pro_features'), false);
    assert.equal(isFeatureUnlocked(freeEnforced, 'hosted_ai_and_mcp'), false);

    const freeWithCredits = make({
        gates_enforced: true,
        free_launch_mode: false,
        capabilities: { ...baseCaps, hosted_ai_and_mcp: true, ai_credits_balance: 2 },
    });
    assert.equal(isFeatureUnlocked(freeWithCredits, 'hosted_ai_and_mcp'), true);
    assert.equal(isFeatureUnlocked(freeWithCredits, 'cross_device_sync'), false);

    const proEnforced = make({
        effective_tier: 'plus_pro',
        gates_enforced: true,
        free_launch_mode: false,
        capabilities: {
            ...baseCaps,
            plan_tier: 'plus_pro',
            music_pro_features: true,
            always_on_cloud_share_bridge: true,
            cross_device_sync: true,
            managed_wan_mesh_relay: true,
            hosted_ai_and_mcp: true,
        },
    });
    assert.equal(isFeatureUnlocked(proEnforced, 'music_pro_features'), true);
    assert.equal(isFeatureUnlocked(proEnforced, 'workspaces_rbac_and_encrypted'), false);

    const wsEnforced = make({
        effective_tier: 'workspaces',
        gates_enforced: true,
        free_launch_mode: false,
        capabilities: { ...proEnforced.capabilities, plan_tier: 'workspaces', workspaces_rbac_and_encrypted: true },
    });
    assert.equal(isFeatureUnlocked(wsEnforced, 'workspaces_rbac_and_encrypted'), true);
});
