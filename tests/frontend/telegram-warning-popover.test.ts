import assert from 'node:assert/strict';
import test from 'node:test';
import {
    activeTelegramConnection,
    buildConnectionSteps,
    connectionNeedsAttention,
    pickWarningConnection,
    type WarningConnection,
} from '../../resources/js/components/telegram/telegram-warning-helpers.ts';

function makeConn(overrides: Partial<WarningConnection> = {}): WarningConnection {
    return {
        id: '42',
        kind: 'personal',
        label: 'Primary Drive',
        state: 'authorized',
        account_id: '12345',
        home_dc: 2,
        in_use: false,
        proxy_id: null,
        proxy_ids: [],
        authentication_required: false,
        dc_migration_required: false,
        circuit_state: 'closed',
        cooldown_remaining_ms: null,
        cooldown_reason: null,
        flood_remaining_ms: null,
        ...overrides,
    };
}

void test('connectionNeedsAttention detects all degraded Telegram states', () => {
    assert.equal(connectionNeedsAttention(makeConn()), false);
    assert.equal(connectionNeedsAttention(makeConn({ state: 'invalidated' })), true);
    assert.equal(connectionNeedsAttention(makeConn({ state: 'invalid_session' })), true);
    assert.equal(connectionNeedsAttention(makeConn({ state: 'pending' })), true);
    assert.equal(connectionNeedsAttention(makeConn({ authentication_required: true })), true);
    assert.equal(connectionNeedsAttention(makeConn({ dc_migration_required: true })), true);
    assert.equal(connectionNeedsAttention(makeConn({ circuit_state: 'open' })), true);
    assert.equal(connectionNeedsAttention(makeConn({ cooldown_remaining_ms: 5000 })), true);
    assert.equal(connectionNeedsAttention(makeConn({ flood_remaining_ms: 10000 })), true);
    assert.equal(connectionNeedsAttention(makeConn({ in_use: true }), 'busy'), true);
    assert.equal(connectionNeedsAttention(makeConn({ in_use: false }), 'busy'), false);
});

void test('pickWarningConnection prefers explicit target id then first degraded connection', () => {
    const healthy = makeConn({ id: '1' });
    const degraded = makeConn({ id: '2', authentication_required: true });
    assert.equal(pickWarningConnection([healthy, degraded], '1')?.id, '1');
    assert.equal(pickWarningConnection([healthy, degraded], '999')?.id, '2');
    assert.equal(pickWarningConnection([healthy]), null);
});

void test('buildConnectionSteps computes accurate steps and recovery actions', () => {
    const baseOpts = { directLoginAllowed: true, liveAuthEnabled: true, locale: 'fa' as const };

    const reauth = buildConnectionSteps(makeConn({ authentication_required: true }), baseOpts);
    assert.equal(reauth.primaryAction, 'reconnect');
    assert.equal(reauth.steps[1].status, 'error');
    assert.equal(reauth.steps[3].status, 'pending');

    const invalidated = buildConnectionSteps(makeConn({ state: 'invalidated' }), baseOpts);
    assert.equal(invalidated.primaryAction, 'reconnect');

    const invalidSession = buildConnectionSteps(makeConn({ state: 'invalid_session' }), baseOpts);
    assert.equal(invalidSession.primaryAction, 'reconnect');
    assert.equal(invalidSession.steps[1].status, 'error');

    const pendingReady = buildConnectionSteps(makeConn({ state: 'pending' }), baseOpts);
    assert.equal(pendingReady.primaryAction, 'sign_in');
    assert.equal(pendingReady.steps[2].status, 'active');

    const pendingNoProxy = buildConnectionSteps(makeConn({ state: 'pending', proxy_ids: [] }), {
        ...baseOpts,
        directLoginAllowed: false,
    });
    assert.equal(pendingNoProxy.primaryAction, 'configure_route');
    assert.equal(pendingNoProxy.steps[0].status, 'error');

    const migration = buildConnectionSteps(makeConn({ dc_migration_required: true }), baseOpts);
    assert.equal(migration.primaryAction, 'review_migration');
    assert.equal(migration.steps[0].status, 'warning');
    assert.equal(migration.steps[1].status, 'warning');

    const circuit = buildConnectionSteps(makeConn({ circuit_state: 'open', cooldown_remaining_ms: 4000 }), baseOpts);
    assert.equal(circuit.primaryAction, 'reset_circuit');

    const flood = buildConnectionSteps(makeConn({ flood_remaining_ms: 15000 }), baseOpts);
    assert.equal(flood.primaryAction, 'wait_flood');

    const busy = buildConnectionSteps(makeConn({ in_use: true }), { ...baseOpts, playbackState: 'busy' });
    assert.equal(busy.primaryAction, 'release_lock');

    const healthy = buildConnectionSteps(makeConn(), baseOpts);
    assert.equal(healthy.primaryAction, 'retry_playback');
    assert.equal(healthy.steps[0].status, 'done');
    assert.equal(healthy.steps[1].status, 'done');
    assert.equal(healthy.steps[2].status, 'done');
    assert.equal(healthy.steps[3].status, 'done');
});

void test('only another usable personal connection for the same Telegram ID is suggested', () => {
    const pending = makeConn({ state: 'pending' });
    const active = makeConn({ id: '77', label: 'Work' });
    const others = [
        makeConn(),
        makeConn({ id: '78', account_id: '12346' }),
        makeConn({ id: '79', kind: 'bot' }),
        makeConn({ id: '80', managed: true }),
        makeConn({ id: '81', authentication_required: true }),
        makeConn({ id: '82', dc_migration_required: true }),
        makeConn({ id: '83', state: 'pending' }),
    ];
    assert.equal(activeTelegramConnection(others, pending), undefined);
    assert.equal(activeTelegramConnection([...others, active], pending), active);
    assert.equal(activeTelegramConnection([active], { ...pending, managed: true }), undefined);
    assert.equal(activeTelegramConnection([active], { ...pending, account_id: null }), undefined);
});
