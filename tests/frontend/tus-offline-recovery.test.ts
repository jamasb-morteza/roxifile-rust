import assert from 'node:assert/strict';
import test from 'node:test';
import {
    OfflineCatalogStore,
    createMemoryDriver,
    type OfflineCatalogRecord,
    type OfflineStoragePreferences,
    type StorageLike,
} from '../../resources/js/lib/offline-storage-arch.ts';
import {
    MultiTabCoordinator,
    TusRecoveryStore,
    TusStagingManager,
    computeCancellableSha256,
    createInMemoryLockAdapter,
    createMemoryStageAdapter,
    handleLogoutOfflineStorage,
    isStageName,
    planSelectiveOfflineSync,
    validateNamespace,
    type OfflineNamespace,
} from '../../resources/js/lib/tus-offline-recovery.ts';

function memoryStorage(): StorageLike {
    const map = new Map<string, string>();
    return {
        getItem: (k) => map.get(k) ?? null,
        setItem: (k, v) => void map.set(k, v),
        removeItem: (k) => void map.delete(k),
    };
}

const nsOwnerA: OfflineNamespace = {
    instanceId: '11111111-1111-4111-8111-111111111111',
    ownerId: '101',
};
const nsOwnerB: OfflineNamespace = {
    instanceId: '11111111-1111-4111-8111-111111111111',
    ownerId: '202',
};

void test('validateNamespace enforces UUID installation + positive BIGINT owner scoping', () => {
    assert.equal(validateNamespace(nsOwnerA), '11111111-1111-4111-8111-111111111111-101');
    assert.throws(() => validateNamespace({ instanceId: 'bad-uuid', ownerId: '101' }));
    assert.throws(() => validateNamespace({ instanceId: nsOwnerA.instanceId, ownerId: '0' }));
});

void test('TusStagingManager supports in-place adoption without duplicating bytes and collects orphans', async () => {
    const adapter = createMemoryStageAdapter();
    const staging = new TusStagingManager(adapter);
    const nsKey = validateNamespace(nsOwnerA);

    const payload = new TextEncoder().encode('staged-tus-payload');
    const stagedA = await staging.stageBytes(nsOwnerA, payload);
    const stagedTemp = await staging.stageBytes(nsOwnerA, new Uint8Array([1, 2]));
    assert.equal(isStageName(stagedA.stageName), true);

    // Cross-namespace adoption is refused.
    assert.equal(
        await staging.adoptStage(nsOwnerB, stagedA.token, async () => {
            throw new Error('must not run');
        }),
        false,
    );

    // Same-namespace adoption preserves bytes even after dispose().
    let committedName = '';
    const adopted = await staging.adoptStage(nsOwnerA, stagedA.token, async (stageName) => {
        committedName = stageName;
    });
    assert.equal(adopted, true);
    assert.equal(committedName, stagedA.stageName);

    await stagedA.dispose();
    assert.deepEqual(await staging.readStage(nsOwnerA, stagedA.stageName), payload);

    // Unreferenced stage files are collected cleanly.
    const removed = await staging.collectUnreferencedStages(nsOwnerA, new Set([stagedA.stageName]));
    assert.deepEqual(removed, [stagedTemp.stageName]);
    assert.deepEqual(await adapter.list(nsKey), [stagedA.stageName]);
});

void test('MultiTabCoordinator serializes per-transfer locks and aborts active namespace operations', async () => {
    const coordinator = new MultiTabCoordinator(createInMemoryLockAdapter());
    const events: string[] = [];

    const first = coordinator.withTransferLock(nsOwnerA, 'tx-1', async () => {
        events.push('start-1');
        await new Promise((r) => setTimeout(r, 15));
        events.push('end-1');
        return 1;
    });
    const second = coordinator.withTransferLock(nsOwnerA, 'tx-1', async () => {
        events.push('start-2');
        events.push('end-2');
        return 2;
    });

    assert.deepEqual(await Promise.all([first, second]), [1, 2]);
    assert.deepEqual(events, ['start-1', 'end-1', 'start-2', 'end-2']);

    let observedAbort = false;
    const inflight = coordinator.withTransferLock(nsOwnerA, 'tx-2', async (signal) => {
        await new Promise<void>((resolve) => {
            signal.addEventListener('abort', () => {
                observedAbort = true;
                resolve();
            });
            coordinator.abortAllForNamespace(nsOwnerA);
        });
    });
    await inflight;
    assert.equal(observedAbort, true);
});

void test('computeCancellableSha256 matches WebCrypto SHA-256 and stops immediately on abort', async () => {
    const bytes = new Uint8Array(700 * 1024);
    bytes.fill(42);
    const progressMarks: number[] = [];

    const actual = await computeCancellableSha256(bytes, {
        chunkSize: 256 * 1024,
        onProgress: (done) => progressMarks.push(done),
    });
    const expectedDigest = new Uint8Array(await crypto.subtle.digest('SHA-256', bytes));
    const expectedHex = Array.from(expectedDigest, (b) => b.toString(16).padStart(2, '0')).join('');

    assert.equal(actual, expectedHex);
    assert.deepEqual(progressMarks, [256 * 1024, 512 * 1024, 700 * 1024]);

    const ac = new AbortController();
    await assert.rejects(
        () =>
            computeCancellableSha256(bytes, {
                chunkSize: 128 * 1024,
                signal: ac.signal,
                onProgress: () => ac.abort(),
            }),
        { name: 'AbortError' },
    );
});

void test('handleLogoutOfflineStorage honors retention policy and scopes erasure strictly to the logged-out account', async () => {
    const storage = memoryStorage();
    const adapter = createMemoryStageAdapter();
    const staging = new TusStagingManager(adapter);
    const recovery = new TusRecoveryStore(storage);
    const catalog = new OfflineCatalogStore(storage);
    const driver = createMemoryDriver('opfs');

    const stageA = await staging.stageBytes(nsOwnerA, new Uint8Array([1, 2, 3]));
    const stageOrphanA = await staging.stageBytes(nsOwnerA, new Uint8Array([9]));
    await staging.adoptStage(nsOwnerA, stageA.token, async () => {});
    recovery.upsert(nsOwnerA, {
        id: 'rec-a',
        instanceId: nsOwnerA.instanceId,
        ownerId: nsOwnerA.ownerId,
        tusUrl: '/tus/rec-a',
        stageName: stageA.stageName,
        fileName: 'a.bin',
        totalBytes: 3,
        committedOffset: 3,
        sha256Prefix: '0'.repeat(64),
        state: 'paused',
        updatedAtUnix: 100,
    });

    const stageB = await staging.stageBytes(nsOwnerB, new Uint8Array([4, 5, 6]));
    await staging.adoptStage(nsOwnerB, stageB.token, async () => {});
    recovery.upsert(nsOwnerB, {
        id: 'rec-b',
        instanceId: nsOwnerB.instanceId,
        ownerId: nsOwnerB.ownerId,
        tusUrl: '/tus/rec-b',
        stageName: stageB.stageName,
        fileName: 'b.bin',
        totalBytes: 3,
        committedOffset: 3,
        sha256Prefix: '1'.repeat(64),
        state: 'paused',
        updatedAtUnix: 100,
    });

    catalog.upsert(nsOwnerA.ownerId, {
        fileId: '10',
        version: 1,
        name: 'keep.txt',
        size: 3,
        sha256: 'a'.repeat(64),
        driver: 'opfs',
        storedPath: 'f10-v1.bin',
        pinnedAtUnix: 10,
        verifiedAtUnix: 10,
    });
    await driver.write(nsOwnerA.ownerId, 'f10-v1.bin', new Uint8Array([1, 2, 3]));
    catalog.upsert(nsOwnerB.ownerId, {
        fileId: '20',
        version: 1,
        name: 'foreign.txt',
        size: 3,
        sha256: 'b'.repeat(64),
        driver: 'opfs',
        storedPath: 'f20-v1.bin',
        pinnedAtUnix: 10,
        verifiedAtUnix: 10,
    });
    await driver.write(nsOwnerB.ownerId, 'f20-v1.bin', new Uint8Array([4, 5, 6]));

    // Retain=true clears only unreferenced temp stages for Owner A.
    const retainedRes = await handleLogoutOfflineStorage(nsOwnerA, {
        retain: true,
        staging,
        recoveryStore: recovery,
        catalogStore: catalog,
        driver,
    });
    assert.deepEqual(retainedRes, { removedStages: 1, erasedRecovery: false, erasedOfflineCopies: false });
    assert.equal(recovery.list(nsOwnerA).length, 1);
    assert.equal(catalog.list(nsOwnerA.ownerId).length, 1);
    void stageOrphanA;

    // Retain=false erases Owner A cleanly without touching Owner B.
    const erasedRes = await handleLogoutOfflineStorage(nsOwnerA, {
        retain: false,
        staging,
        recoveryStore: recovery,
        catalogStore: catalog,
        driver,
    });
    assert.deepEqual(erasedRes, { removedStages: 0, erasedRecovery: true, erasedOfflineCopies: true });
    assert.equal(recovery.list(nsOwnerA).length, 0);
    assert.equal(catalog.list(nsOwnerA.ownerId).length, 0);
    assert.deepEqual(await driver.list(nsOwnerA.ownerId), []);

    // Foreign Owner B remains untouched.
    assert.equal(recovery.list(nsOwnerB).length, 1);
    assert.equal(catalog.list(nsOwnerB.ownerId).length, 1);
    assert.deepEqual(await driver.list(nsOwnerB.ownerId), ['f20-v1.bin']);
});

void test('planSelectiveOfflineSync classifies synced, new download, version replacement, and budget skips', () => {
    const existing: OfflineCatalogRecord[] = [
        {
            fileId: '1',
            version: 1,
            name: 'synced.pdf',
            size: 1000,
            sha256: 'a'.repeat(64),
            driver: 'opfs',
            storedPath: 'f1-v1.bin',
            pinnedAtUnix: 1,
            verifiedAtUnix: 1,
        },
        {
            fileId: '2',
            version: 1,
            name: 'doc.txt',
            size: 1000,
            sha256: 'b'.repeat(64),
            driver: 'opfs',
            storedPath: 'f2-v1.bin',
            pinnedAtUnix: 1,
            verifiedAtUnix: 1,
        },
    ];
    const prefs: OfflineStoragePreferences = {
        preferredDriver: 'opfs',
        budgetBytes: 5000,
        maxEntries: 10,
        logoutRetention: 'keep',
    };

    const plan = planSelectiveOfflineSync(
        [
            { fileId: '1', version: 1, name: 'synced.pdf', size: 1000, sha256: 'a'.repeat(64) },
            { fileId: '2', version: 2, name: 'doc.txt', size: 1200, sha256: 'c'.repeat(64) },
            { fileId: '3', version: 1, name: 'fresh.png', size: 1500, sha256: 'd'.repeat(64) },
            { fileId: '4', version: 1, name: 'too-big.bin', size: 2000, sha256: 'e'.repeat(64) },
        ],
        existing,
        prefs,
    );

    assert.deepEqual(
        plan.alreadySynced.map((f) => f.fileId),
        ['1'],
    );
    assert.deepEqual(
        plan.toReplace.map((r) => [r.desired.fileId, r.previous.version, r.desired.version]),
        [['2', 1, 2]],
    );
    assert.deepEqual(
        plan.toDownload.map((f) => f.fileId),
        ['3'],
    );
    assert.deepEqual(
        plan.skippedBudget.map((s) => [s.file.fileId, s.reason]),
        [['4', 'account_budget']],
    );
});
