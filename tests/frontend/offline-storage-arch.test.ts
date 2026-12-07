import assert from 'node:assert/strict';
import test from 'node:test';
import {
    BROWSER_QUOTA_HEADROOM,
    MixedOfflineDriverRouter,
    OfflineCatalogStore,
    cleanupOrphanedFiles,
    createMemoryDriver,
    createRecoveryCode,
    detectBrowserStorageCapabilities,
    evaluateBudgetAdmission,
    loadStoragePreferences,
    migrateVerifiedCopy,
    openRecoveryManifest,
    parseRecoveryCode,
    reconcileOfflineCatalog,
    saveStoragePreferences,
    sealRecoveryManifest,
    sha256Bytes,
    summarizeDriverUsage,
    type OfflineCatalogRecord,
    type OfflineStorageDriver,
    type StorageLike,
} from '../../resources/js/lib/offline-storage-arch.ts';
import { OWNER_BUDGET, PIN_MAX_BYTES } from '../../resources/js/lib/offline-pins.ts';

function memoryStorage(): StorageLike {
    const map = new Map<string, string>();
    return {
        getItem: (k) => map.get(k) ?? null,
        setItem: (k, v) => void map.set(k, v),
        removeItem: (k) => void map.delete(k),
    };
}

void test('detectBrowserStorageCapabilities adapts across Chromium, Firefox, and insecure contexts', () => {
    const chromium = detectBrowserStorageCapabilities({
        isSecureContext: true,
        hasOpfs: true,
        hasCreateWritable: true,
        hasIndexedDb: true,
        hasShowDirectoryPicker: true,
        hasStorageEstimate: true,
        hasStoragePersist: true,
        hasWebLocks: true,
        hasWebCrypto: true,
    });
    assert.deepEqual(chromium.supportedDrivers, ['opfs', 'indexeddb', 'local']);
    assert.equal(chromium.recommendedDriver, 'opfs');

    const firefox = detectBrowserStorageCapabilities({
        isSecureContext: true,
        hasOpfs: true,
        hasCreateWritable: true,
        hasIndexedDb: true,
        hasShowDirectoryPicker: false,
        hasStorageEstimate: true,
        hasStoragePersist: true,
        hasWebLocks: true,
        hasWebCrypto: true,
    });
    assert.deepEqual(firefox.supportedDrivers, ['opfs', 'indexeddb']);
    assert.equal(firefox.fileSystemAccess, false);
    assert.equal(firefox.recommendedDriver, 'opfs');

    const insecure = detectBrowserStorageCapabilities({
        isSecureContext: false,
        hasOpfs: true,
        hasCreateWritable: true,
        hasIndexedDb: true,
        hasShowDirectoryPicker: true,
    });
    assert.deepEqual(insecure.supportedDrivers, []);
    assert.equal(insecure.recommendedDriver, null);
});

void test('OfflineCatalogStore isolates accounts, enforces BIGINT IDs, and summarizes mixed driver usage', async () => {
    const storage = memoryStorage();
    const catalog = new OfflineCatalogStore(storage);

    const recA: OfflineCatalogRecord = {
        fileId: '1001',
        version: 1,
        name: 'report.pdf',
        size: 1024,
        sha256: 'a'.repeat(64),
        driver: 'opfs',
        storedPath: 'f1001-v1.bin',
        pinnedAtUnix: 100,
        verifiedAtUnix: 100,
    };
    const recB: OfflineCatalogRecord = {
        fileId: '1002',
        version: 1,
        name: 'track.mp3',
        size: 4096,
        sha256: 'b'.repeat(64),
        driver: 'local',
        storedPath: 'f1002-v1.bin',
        pinnedAtUnix: 200,
        verifiedAtUnix: 200,
    };

    catalog.upsert('100', recA);
    catalog.upsert('100', recB);
    catalog.upsert('200', { ...recA, fileId: '9999', storedPath: 'f9999-v1.bin' });

    assert.equal(catalog.list('100').length, 2);
    assert.equal(catalog.list('200').length, 1);
    assert.throws(() => catalog.list('0'));
    assert.throws(() => catalog.list('../etc'));

    const usage = summarizeDriverUsage(catalog.list('100'));
    assert.deepEqual(usage.opfs, { count: 1, bytes: 1024 });
    assert.deepEqual(usage.local, { count: 1, bytes: 4096 });
    assert.deepEqual(usage.indexeddb, { count: 0, bytes: 0 });

    const opfs = createMemoryDriver('opfs');
    const local = createMemoryDriver('local');
    await opfs.write('100', 'f1001-v1.bin', new Uint8Array([1, 2, 3]));
    await local.write('100', 'f1002-v1.bin', new Uint8Array([4, 5, 6, 7]));

    const router = new MixedOfflineDriverRouter([opfs, local]);
    assert.deepEqual(Array.from(await router.readRecord('100', recA)), [1, 2, 3]);
    assert.deepEqual(Array.from(await router.readRecord('100', recB)), [4, 5, 6, 7]);
});

void test('preferences enforce driver availability and evaluateBudgetAdmission blocks overages', () => {
    const storage = memoryStorage();
    const caps = detectBrowserStorageCapabilities({
        isSecureContext: true,
        hasOpfs: true,
        hasCreateWritable: true,
        hasIndexedDb: true,
        hasShowDirectoryPicker: false,
    });

    assert.throws(() =>
        saveStoragePreferences(
            '55',
            { preferredDriver: 'local', budgetBytes: OWNER_BUDGET, maxEntries: 128, logoutRetention: 'clear' },
            caps,
            storage,
        ),
    );

    const saved = saveStoragePreferences(
        '55',
        { preferredDriver: 'indexeddb', budgetBytes: 999 * 1024 * 1024, maxEntries: 500, logoutRetention: 'clear' },
        caps,
        storage,
    );
    assert.equal(saved.budgetBytes, OWNER_BUDGET);
    assert.equal(saved.maxEntries, 128);
    assert.deepEqual(loadStoragePreferences('55', storage), saved);

    const existing: OfflineCatalogRecord[] = [
        {
            fileId: '1',
            version: 1,
            name: 'big.bin',
            size: 10 * 1024 * 1024,
            sha256: 'c'.repeat(64),
            driver: 'indexeddb',
            storedPath: 'f1-v1.bin',
            pinnedAtUnix: 1,
            verifiedAtUnix: 1,
        },
    ];
    assert.deepEqual(evaluateBudgetAdmission(existing, PIN_MAX_BYTES + 1, saved), {
        allowed: false,
        reason: 'file_too_large',
    });
    assert.deepEqual(evaluateBudgetAdmission(existing, 1024, { ...saved, maxEntries: 1 }), {
        allowed: false,
        reason: 'entry_limit',
    });
    assert.deepEqual(evaluateBudgetAdmission(existing, 2 * 1024 * 1024, { ...saved, budgetBytes: 11 * 1024 * 1024 }), {
        allowed: false,
        reason: 'account_budget',
    });
    assert.deepEqual(
        evaluateBudgetAdmission(existing, 4 * 1024 * 1024, saved, {
            usage: 90 * 1024 * 1024,
            quota: 94 * 1024 * 1024 + BROWSER_QUOTA_HEADROOM - 1,
        }),
        { allowed: false, reason: 'browser_quota' },
    );
    assert.deepEqual(evaluateBudgetAdmission(existing, 1024, saved), { allowed: true });
});

void test('reconcileOfflineCatalog detects missing, corrupted, and orphaned files and migrates verified copies safely', async () => {
    const opfs = createMemoryDriver('opfs');
    const local = createMemoryDriver('local');

    const goodBytes = new TextEncoder().encode('hello-roxifile');
    const goodSha = await sha256Bytes(goodBytes);
    const badSizeBytes = new TextEncoder().encode('short');
    const wrongDigestBytes = new TextEncoder().encode('hello-tampered');

    await opfs.write('77', 'good.bin', goodBytes);
    await opfs.write('77', 'bad-size.bin', badSizeBytes);
    await opfs.write('77', 'bad-digest.bin', wrongDigestBytes);
    await opfs.write('77', 'orphan-temp.bin', new Uint8Array([9, 9]));

    const records: OfflineCatalogRecord[] = [
        {
            fileId: '1',
            version: 1,
            name: 'good.txt',
            size: goodBytes.byteLength,
            sha256: goodSha,
            driver: 'opfs',
            storedPath: 'good.bin',
            pinnedAtUnix: 1,
            verifiedAtUnix: 1,
        },
        {
            fileId: '2',
            version: 1,
            name: 'missing.txt',
            size: 10,
            sha256: '0'.repeat(64),
            driver: 'opfs',
            storedPath: 'missing.bin',
            pinnedAtUnix: 1,
            verifiedAtUnix: 1,
        },
        {
            fileId: '3',
            version: 1,
            name: 'bad-size.txt',
            size: goodBytes.byteLength,
            sha256: goodSha,
            driver: 'opfs',
            storedPath: 'bad-size.bin',
            pinnedAtUnix: 1,
            verifiedAtUnix: 1,
        },
        {
            fileId: '4',
            version: 1,
            name: 'bad-digest.txt',
            size: wrongDigestBytes.byteLength,
            sha256: goodSha,
            driver: 'opfs',
            storedPath: 'bad-digest.bin',
            pinnedAtUnix: 1,
            verifiedAtUnix: 1,
        },
    ];

    const recon = await reconcileOfflineCatalog('77', records, opfs);
    assert.deepEqual(
        recon.verified.map((r) => r.fileId),
        ['1'],
    );
    assert.deepEqual(
        recon.missing.map((r) => r.fileId),
        ['2'],
    );
    assert.deepEqual(
        recon.corrupted.map((c) => [c.record.fileId, c.reason]),
        [
            ['3', 'size_mismatch'],
            ['4', 'digest_mismatch'],
        ],
    );
    assert.deepEqual(recon.orphans, ['orphan-temp.bin']);

    const cleanup = await cleanupOrphanedFiles('77', opfs, recon.orphans);
    assert.deepEqual(cleanup, { removed: ['orphan-temp.bin'], failed: [] });
    assert.equal((await opfs.list('77')).includes('orphan-temp.bin'), false);

    // Target failure rolls back target copy and leaves source intact.
    const failingLocal: OfflineStorageDriver = {
        ...local,
        async write() {
            throw new Error('Disk full');
        },
    };
    await assert.rejects(() => migrateVerifiedCopy('77', records[0], opfs, failingLocal), /Disk full/);
    assert.deepEqual(await opfs.read('77', 'good.bin'), goodBytes);

    // Successful verified migration moves data to target and removes source.
    const migrated = await migrateVerifiedCopy('77', records[0], opfs, local);
    assert.equal(migrated.driver, 'local');
    assert.deepEqual(await local.read('77', 'good.bin'), goodBytes);
    assert.equal((await opfs.list('77')).includes('good.bin'), false);
});

void test('sealRecoveryManifest and openRecoveryManifest bind owner, origin, directory, and ciphertext integrity', async () => {
    const dirUuid = crypto.randomUUID();
    const code = createRecoveryCode(dirUuid);
    const parsed = parseRecoveryCode(code);
    assert.equal(parsed.directory, dirUuid);

    const records: OfflineCatalogRecord[] = [
        {
            fileId: '501',
            version: 2,
            name: 'vault.bin',
            size: 128,
            sha256: 'd'.repeat(64),
            driver: 'local',
            storedPath: 'f501-v2.bin',
            pinnedAtUnix: 500,
            verifiedAtUnix: 500,
        },
    ];

    const origin = 'https://roxifile.example';
    const sealed = await sealRecoveryManifest('88', dirUuid, parsed, records, origin);
    const opened = await openRecoveryManifest('88', dirUuid, parsed, sealed, origin);
    assert.deepEqual(opened, records);

    await assert.rejects(() => openRecoveryManifest('89', dirUuid, parsed, sealed, origin));
    await assert.rejects(() => openRecoveryManifest('88', dirUuid, parsed, sealed, 'https://evil.example'));

    const tampered = new Uint8Array(sealed);
    tampered[tampered.byteLength - 1] ^= 0xff;
    await assert.rejects(() => openRecoveryManifest('88', dirUuid, parsed, tampered, origin));
});
