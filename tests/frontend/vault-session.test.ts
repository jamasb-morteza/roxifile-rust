import assert from 'node:assert/strict';
import { test } from 'node:test';
import { createVault, unlockVault } from '../../resources/js/lib/roxif001-crypto.ts';
import {
    getVaultKey,
    lockAllVaults,
    lockVault,
    rememberVaultKey,
    subscribeVaultLock,
} from '../../resources/js/lib/vault-session.ts';

void test('vault session keys are scoped per owner and connection and lock deterministically', async () => {
    const a = { userId: 1, connectionId: 7 };
    const b = { userId: 2, connectionId: 7 };
    const created = await createVault('correct horse battery', a);
    let notifications = 0;
    const unsubscribe = subscribeVaultLock(() => notifications++);

    rememberVaultKey(a, created.key);
    assert.equal(getVaultKey(a), created.key);
    assert.equal(getVaultKey(b), null);

    lockVault(a);
    assert.equal(getVaultKey(a), null);

    rememberVaultKey(a, created.key);
    lockAllVaults();
    assert.equal(getVaultKey(a), null);
    assert.equal(notifications, 4);
    unsubscribe();
});

void test('vault password and recovery secret both unlock; wrong credential and wrong connection fail', async () => {
    const context = { userId: 1, connectionId: 9 };
    const created = await createVault('correct horse battery', context);

    await unlockVault(created.envelope, 'correct horse battery', context);
    await unlockVault(created.envelope, created.recoverySecret, context, true);
    await assert.rejects(unlockVault(created.envelope, 'wrong password value', context));
    await assert.rejects(unlockVault(created.envelope, 'correct horse battery', { ...context, connectionId: 10 }));
});
