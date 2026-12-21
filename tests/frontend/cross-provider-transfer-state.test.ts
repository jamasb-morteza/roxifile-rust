import assert from 'node:assert/strict';
import { test } from 'node:test';
import {
    operationForRoute,
    waitingMessage,
    type TransferRouteState,
} from '../../resources/js/components/storage-network/cross-provider-transfer-state.ts';

void test('Mesh routes always copy and cannot inherit Move or migration', () => {
    for (const route of ['telegram_to_mesh', 'mesh_to_telegram'] as const) {
        assert.equal(operationForRoute(route, 'move'), 'copy');
        assert.equal(operationForRoute(route, 'migrate'), 'copy');
        assert.equal(operationForRoute(route, 'copy'), 'copy');
    }
});

void test('Telegram account transfer is migrate and other routes preserve Copy or Move', () => {
    assert.equal(operationForRoute('telegram_migrate', 'copy'), 'migrate');
    assert.equal(operationForRoute('telegram_to_s3', 'move'), 'move');
    assert.equal(operationForRoute('s3_to_telegram', 'copy'), 'copy');
    assert.equal(operationForRoute('telegram_to_s3', 'migrate'), 'copy');
});

void test('waiting state explains the provider that currently owns the transfer', () => {
    const state = (status: string, source_kind: string, destination_kind: string): TransferRouteState => ({
        status,
        source_kind,
        destination_kind,
    });
    assert.equal(waitingMessage(state('in_progress', 'telegram', 'mesh')), 'mesh_destination');
    assert.equal(waitingMessage(state('in_progress', 'mesh', 'telegram')), 'mesh_source');
    assert.equal(waitingMessage(state('in_progress', 'telegram', 'telegram')), 'telegram_destination');
    assert.equal(
        waitingMessage({ ...state('in_progress', 'mesh', 'telegram'), bytes_transferred: '200', bytes_total: '200' }),
        'telegram_destination',
    );
    assert.equal(waitingMessage(state('pending', 'telegram', 'mesh')), null);
    assert.equal(waitingMessage(state('completed', 'telegram', 'mesh')), null);
});
