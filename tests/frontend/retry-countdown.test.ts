import assert from 'node:assert/strict';
import { test } from 'node:test';
import { retryCountdown, type RetryObservation } from '../../resources/js/lib/retry-countdown.ts';

const row = (patch: Partial<RetryObservation> = {}): RetryObservation => ({
    state: 'retry_waiting',
    retry_remaining_ms: 6250,
    flood_remaining_ms: null,
    ...patch,
});
void test('monotonic countdown honors millisecond jitter and never goes negative', () => {
    assert.equal(retryCountdown(row(), 100, 100, false)?.seconds, 7);
    assert.equal(retryCountdown(row(), 100, 350, false)?.seconds, 6);
    assert.equal(retryCountdown(row(), 100, 6350, false)?.seconds, 0);
    assert.equal(retryCountdown(row(), 100, 1e9, false)?.seconds, 0);
});
void test('latest observation replaces the deadline and longer session wait wins', () => {
    assert.deepEqual(retryCountdown(row({ flood_remaining_ms: 120000 }), 10, 1010, false), {
        seconds: 119,
        flood: true,
        automatic: true,
    });
    assert.equal(
        retryCountdown(row({ retry_remaining_ms: 0, flood_remaining_ms: 180000 }), 2000, 2000, false)?.seconds,
        180,
    );
    assert.equal(
        retryCountdown(row({ retry_remaining_ms: 10000, flood_remaining_ms: 2000 }), 0, 1000, false)?.seconds,
        9,
    );
});
void test('terminal, expired, invalid and stale observations cannot advertise retry', () => {
    for (const state of ['ready', 'completed', 'cancelled', 'failed', 'removing', 'cancellation_requested']) {
        assert.equal(retryCountdown(row({ state, flood_remaining_ms: 10000 }), 0, 0, false), null);
    }
    for (const flag of [
        'expired',
        'terminated',
        'authentication_required',
        'invalid_session',
        'dc_migration_required',
    ] as const) {
        assert.equal(retryCountdown(row({ [flag]: true }), 0, 0, false), null);
    }
    assert.equal(retryCountdown(row(), 0, 1, true), null);
    assert.equal(retryCountdown(row(), 10, 0, false), null);
    assert.equal(retryCountdown(row({ retry_remaining_ms: NaN }), 0, 0, false), null);
});
void test('queued and paused rows show provider wait without fabricating a retry', () => {
    assert.deepEqual(retryCountdown(row({ state: 'paused', flood_remaining_ms: 5000 }), 0, 1000, false), {
        seconds: 4,
        flood: true,
        automatic: false,
    });
    assert.equal(retryCountdown(row({ state: 'needs_review', flood_remaining_ms: 5000 }), 0, 5000, false), null);
    assert.equal(retryCountdown(row({ state: 'queued', flood_remaining_ms: 5000 }), 0, 1000, false)?.seconds, 4);
    assert.equal(retryCountdown(row({ state: 'queued' }), 0, 1000, false), null);
});
