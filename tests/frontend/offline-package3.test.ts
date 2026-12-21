import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import test from 'node:test';
import {
    clearOfflineSessionOnLogout,
    migrateOfflineFilesDriver,
    syncFolderForOffline,
} from '../../resources/js/lib/offline-files.ts';
import {
    disconnectLocalFolder,
    getConnectedLocalFolder,
    getLocalOfflineDriver,
    pickAndConnectLocalFolder,
    reconnectLocalFolderPermission,
    type LocalFolderHandleStore,
    type PermissionCapableDirectoryHandle,
} from '../../resources/js/lib/offline-local-folder.ts';
import { OFFLINE_OWNER_KEY, OWNER_BUDGET, pinName } from '../../resources/js/lib/offline-pins.ts';
import { Sha256 } from '../../resources/js/lib/offlineSha256.ts';
import {
    MAX_OFFLINE_BUDGET,
    MIN_OFFLINE_BUDGET,
    OFFLINE_BUDGET_TIERS,
    OfflineCatalogStore,
    createMemoryDriver,
    loadBrowserOfflinePreferences,
    saveBrowserOfflinePreferences,
    type OfflineStorageDriver,
    type StorageLike,
} from '../../resources/js/lib/offline-storage-arch.ts';
import { TransferStagingController, TUS_STAGE_MAX_BYTES } from '../../resources/js/lib/transfer-staging.ts';
import { createInMemoryLockAdapter, createMemoryStageAdapter } from '../../resources/js/lib/tus-offline-recovery.ts';

function memoryStorage(): StorageLike {
    const map = new Map<string, string>();
    return {
        getItem: (k) => map.get(k) ?? null,
        setItem: (k, v) => void map.set(k, v),
        removeItem: (k) => void map.delete(k),
    };
}

function createFakeDirectoryHandle(name: string, initialPermission: PermissionState = 'granted') {
    let permission: PermissionState = initialPermission;
    const files = new Map<string, Uint8Array>();
    const subdirs = new Map<string, ReturnType<typeof createFakeDirectoryHandle>>();

    const makeFileHandle = (fileName: string) => ({
        kind: 'file' as const,
        name: fileName,
        async getFile() {
            const bytes = files.get(fileName);
            if (!bytes) throw new DOMException('Missing file', 'NotFoundError');
            return new File([Uint8Array.from(bytes)], fileName);
        },
        async createWritable() {
            const chunks: Uint8Array[] = [];
            return {
                async write(data: BufferSource | Blob | string) {
                    if (data instanceof Uint8Array) chunks.push(Uint8Array.from(data));
                    else if (ArrayBuffer.isView(data))
                        chunks.push(new Uint8Array(data.buffer, data.byteOffset, data.byteLength).slice());
                    else if (data instanceof ArrayBuffer) chunks.push(new Uint8Array(data).slice());
                    else if (data instanceof Blob) chunks.push(new Uint8Array(await data.arrayBuffer()));
                },
                async close() {
                    const total = chunks.reduce((sum, c) => sum + c.byteLength, 0);
                    const out = new Uint8Array(total);
                    let offset = 0;
                    for (const c of chunks) {
                        out.set(c, offset);
                        offset += c.byteLength;
                    }
                    files.set(fileName, out);
                },
                async abort() {},
            };
        },
    });

    const handle = {
        kind: 'directory' as const,
        name,
        setPermission(next: PermissionState) {
            permission = next;
        },
        async queryPermission() {
            return permission;
        },
        async requestPermission() {
            permission = 'granted';
            return permission;
        },
        async getDirectoryHandle(subName: string, opts?: { create?: boolean }) {
            let child = subdirs.get(subName);
            if (!child) {
                if (!opts?.create) throw new DOMException('Missing dir', 'NotFoundError');
                child = createFakeDirectoryHandle(subName, 'granted');
                subdirs.set(subName, child);
            }
            return child;
        },
        async getFileHandle(fileName: string, opts?: { create?: boolean }) {
            if (!files.has(fileName) && !opts?.create) {
                throw new DOMException('Missing file', 'NotFoundError');
            }
            return makeFileHandle(fileName);
        },
        async removeEntry(entryName: string) {
            if (subdirs.delete(entryName)) return;
            if (files.delete(entryName)) return;
            throw new DOMException('Missing entry', 'NotFoundError');
        },
        async *values() {
            for (const sub of subdirs.values()) yield sub;
            for (const key of files.keys()) yield makeFileHandle(key);
        },
    };
    return handle;
}

function memoryHandleStore(): LocalFolderHandleStore {
    const map = new Map<string, PermissionCapableDirectoryHandle>();
    return {
        async get(key) {
            return map.get(key) ?? null;
        },
        async set(key, handle) {
            map.set(key, handle);
        },
        async delete(key) {
            map.delete(key);
        },
    };
}

function shaHex(bytes: Uint8Array): string {
    return createHash('sha256').update(bytes).digest('hex');
}

void test('BrowserOfflinePreferences persists and clamps budgetBytes across tiers', () => {
    const storage = memoryStorage();
    assert.deepEqual(OFFLINE_BUDGET_TIERS, [
        256 * 1024 * 1024,
        512 * 1024 * 1024,
        1024 * 1024 * 1024,
        2048 * 1024 * 1024,
    ]);
    assert.equal(loadBrowserOfflinePreferences(null, storage).budgetBytes, OWNER_BUDGET);

    const saved = saveBrowserOfflinePreferences({ budgetBytes: 1024 * 1024 * 1024 }, null, storage);
    assert.equal(saved.budgetBytes, 1024 * 1024 * 1024);
    assert.equal(loadBrowserOfflinePreferences(null, storage).budgetBytes, 1024 * 1024 * 1024);

    assert.equal(saveBrowserOfflinePreferences({ budgetBytes: 1024 }, null, storage).budgetBytes, MIN_OFFLINE_BUDGET);
    assert.equal(
        saveBrowserOfflinePreferences({ budgetBytes: 99 * 1024 * 1024 * 1024 }, null, storage).budgetBytes,
        MAX_OFFLINE_BUDGET,
    );
});

void test('local folder handle lifecycle connects, degrades when permission revoked, reconnects, and disconnects', async () => {
    const storage = memoryStorage();
    const handleStore = memoryHandleStore();
    const fakeRoot = createFakeDirectoryHandle('RoxiOffline', 'granted');

    const origWindow = globalThis.window;
    const origSecure = globalThis.isSecureContext;
    Object.defineProperty(globalThis, 'window', {
        value: {
            dispatchEvent() {},
            showDirectoryPicker: async () => fakeRoot,
        },
        configurable: true,
    });
    Object.defineProperty(globalThis, 'isSecureContext', { value: true, configurable: true });

    try {
        const connected = await pickAndConnectLocalFolder('42', {
            picker: async () => fakeRoot as unknown as PermissionCapableDirectoryHandle,
            handleStore,
            storage,
        });
        assert.equal(connected.name, 'RoxiOffline');
        assert.equal(connected.permission, 'granted');

        const driver = await getLocalOfflineDriver('42', { handleStore, storage });
        assert.ok(driver);
        await driver.write('42', 'sample.bin', new Uint8Array([1, 2, 3, 4]));
        assert.deepEqual(Array.from(await driver.read('42', 'sample.bin')), [1, 2, 3, 4]);

        // Cross-account isolation: owner 99 has no connected folder.
        assert.equal(await getConnectedLocalFolder('99', { handleStore, storage }), null);
        assert.equal(await getLocalOfflineDriver('99', { handleStore, storage }), null);

        // Permission revoked -> driver degrades cleanly to null without throwing.
        fakeRoot.setPermission('prompt');
        assert.equal((await getConnectedLocalFolder('42', { handleStore, storage }))?.permission, 'prompt');
        assert.equal(await getLocalOfflineDriver('42', { handleStore, storage }), null);

        // Explicit reconnect restores access.
        const reconnected = await reconnectLocalFolderPermission('42', { handleStore, storage });
        assert.equal(reconnected?.permission, 'granted');
        assert.ok(await getLocalOfflineDriver('42', { handleStore, storage }));

        await disconnectLocalFolder('42', { handleStore, storage });
        assert.equal(await getConnectedLocalFolder('42', { handleStore, storage }), null);
    } finally {
        if (origWindow === undefined) delete (globalThis as { window?: unknown }).window;
        else Object.defineProperty(globalThis, 'window', { value: origWindow, configurable: true });
        Object.defineProperty(globalThis, 'isSecureContext', { value: origSecure, configurable: true });
    }
});

void test('migrateOfflineFilesDriver moves verified copies and preserves source when destination fails', async () => {
    const storage = memoryStorage();
    storage.setItem(OFFLINE_OWNER_KEY, '42');
    const catalog = new OfflineCatalogStore(storage);
    const opfs = createMemoryDriver('opfs', true);
    const idb = createMemoryDriver('indexeddb', true);
    const goodBytes = new TextEncoder().encode('verified-migration-payload');
    const goodSha = shaHex(goodBytes);
    const goodPath = pinName({ id: '7', version: 1, size: goodBytes.byteLength, digest: goodSha });
    const badBytes = new TextEncoder().encode('corrupted-source');
    const badPath = pinName({ id: '8', version: 1, size: badBytes.byteLength, digest: 'f'.repeat(64) });

    await opfs.write('42', goodPath, goodBytes);
    await opfs.write('42', badPath, badBytes);

    catalog.upsert('42', {
        fileId: '7',
        version: 1,
        name: 'good.txt',
        size: goodBytes.byteLength,
        sha256: goodSha,
        driver: 'opfs',
        storedPath: goodPath,
        pinnedAtUnix: 1,
        verifiedAtUnix: 1,
    });
    catalog.upsert('42', {
        fileId: '8',
        version: 1,
        name: 'bad.txt',
        size: badBytes.byteLength,
        sha256: 'f'.repeat(64),
        driver: 'opfs',
        storedPath: badPath,
        pinnedAtUnix: 2,
        verifiedAtUnix: 2,
    });

    const origLocal = globalThis.localStorage;
    const origWindow = globalThis.window;
    const origFetch = globalThis.fetch;
    Object.defineProperty(globalThis, 'localStorage', { value: storage, configurable: true });
    Object.defineProperty(globalThis, 'window', { value: { dispatchEvent() {} }, configurable: true });
    globalThis.fetch = (async () =>
        new Response(JSON.stringify({ owner: '42' }), {
            status: 200,
            headers: { 'Content-Type': 'application/json' },
        })) as typeof fetch;

    try {
        const res = await migrateOfflineFilesDriver('42', 'indexeddb', new AbortController().signal, undefined, {
            catalogStore: catalog,
            opfsDriver: opfs,
            indexedDbDriver: idb,
            localDriver: null,
            storage,
        });
        assert.deepEqual(res, { migrated: 1, skipped: 0, failed: 1 });
        assert.deepEqual(await idb.list('42'), [goodPath]);
        assert.deepEqual(await opfs.list('42'), [badPath]);
        assert.equal(catalog.list('42').find((r) => r.fileId === '7')?.driver, 'indexeddb');
        assert.equal(catalog.list('42').find((r) => r.fileId === '8')?.driver, 'opfs');
    } finally {
        globalThis.fetch = origFetch;
        if (origLocal === undefined) delete (globalThis as { localStorage?: unknown }).localStorage;
        else Object.defineProperty(globalThis, 'localStorage', { value: origLocal, configurable: true });
        if (origWindow === undefined) delete (globalThis as { window?: unknown }).window;
        else Object.defineProperty(globalThis, 'window', { value: origWindow, configurable: true });
    }
});

void test('syncFolderForOffline skips unchanged, downloads new, updates older version, and skips oversize/budget', async () => {
    const storage = memoryStorage();
    storage.setItem(OFFLINE_OWNER_KEY, '42');
    const catalog = new OfflineCatalogStore(storage);
    const idb = createMemoryDriver('indexeddb', true);
    const local = createMemoryDriver('local', true);

    const sameBytes = new TextEncoder().encode('unchanged-content');
    const sameSha = shaHex(sameBytes);
    const oldBytes = new TextEncoder().encode('version-1');
    const oldSha = shaHex(oldBytes);
    const newBytes = new TextEncoder().encode('version-2-newer');
    const newSha = shaHex(newBytes);
    const addedBytes = new TextEncoder().encode('brand-new-file');
    const addedSha = shaHex(addedBytes);

    const samePath = pinName({ id: '1', version: 1, size: sameBytes.byteLength, digest: sameSha });
    const oldPath = pinName({ id: '2', version: 1, size: oldBytes.byteLength, digest: oldSha });
    await local.write('42', samePath, sameBytes);
    await local.write('42', oldPath, oldBytes);

    catalog.upsert('42', {
        fileId: '1',
        version: 1,
        name: 'same.txt',
        size: sameBytes.byteLength,
        sha256: sameSha,
        driver: 'local',
        storedPath: samePath,
        pinnedAtUnix: 1,
        verifiedAtUnix: 1,
    });
    catalog.upsert('42', {
        fileId: '2',
        version: 1,
        name: 'doc.txt',
        size: oldBytes.byteLength,
        sha256: oldSha,
        driver: 'local',
        storedPath: oldPath,
        pinnedAtUnix: 1,
        verifiedAtUnix: 1,
    });

    const payloads = new Map<string, Uint8Array>([
        ['/files/2/download?version=2', newBytes],
        ['/files/3/download?version=1', addedBytes],
    ]);

    const origLocal = globalThis.localStorage;
    const origWindow = globalThis.window;
    const origFetch = globalThis.fetch;
    Object.defineProperty(globalThis, 'localStorage', { value: storage, configurable: true });
    Object.defineProperty(globalThis, 'window', { value: { dispatchEvent() {} }, configurable: true });
    globalThis.fetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
        const url = typeof input === 'string' ? input : input instanceof URL ? input.toString() : input.url;
        if (url === '/files/offline-owner') {
            return new Response(JSON.stringify({ owner: '42' }), {
                status: 200,
                headers: { 'Content-Type': 'application/json' },
            });
        }
        const bytes = payloads.get(url);
        if (bytes) {
            if (init?.method === 'HEAD') {
                return new Response(null, { status: 200, headers: { 'Content-Length': String(bytes.byteLength) } });
            }
            return new Response(Uint8Array.from(bytes), {
                status: 200,
                headers: {
                    'Content-Type': 'application/octet-stream',
                    'Content-Length': String(bytes.byteLength),
                },
            });
        }
        return new Response(null, { status: 404 });
    }) as typeof fetch;

    try {
        const result = await syncFolderForOffline(
            '42',
            [
                {
                    id: '1',
                    name: 'same.txt',
                    mime_type: 'text/plain',
                    extension: 'txt',
                    current_version: 1,
                    size_bytes: String(sameBytes.byteLength),
                    sha256: sameSha,
                },
                {
                    id: '2',
                    name: 'doc.txt',
                    mime_type: 'text/plain',
                    extension: 'txt',
                    current_version: 2,
                    size_bytes: String(newBytes.byteLength),
                    sha256: newSha,
                },
                {
                    id: '3',
                    name: 'added.txt',
                    mime_type: 'text/plain',
                    extension: 'txt',
                    current_version: 1,
                    size_bytes: String(addedBytes.byteLength),
                    sha256: addedSha,
                },
                {
                    id: '4',
                    name: 'huge.bin',
                    mime_type: 'application/octet-stream',
                    extension: 'bin',
                    current_version: 1,
                    size_bytes: String(70 * 1024 * 1024),
                    sha256: 'e'.repeat(64),
                },
            ],
            new AbortController().signal,
            undefined,
            {
                driverOverride: 'local',
                catalogStore: catalog,
                indexedDbDriver: idb,
                localDriver: local,
                storage,
                budgetBytes: 1024 * 1024,
            },
        );
        assert.deepEqual(result, {
            downloaded: 1,
            updated: 1,
            alreadyUpToDate: 1,
            skippedOversize: 1,
            skippedBudget: 0,
            failed: 0,
        });
        const remaining = await local.list('42');
        assert.equal(remaining.includes(oldPath), false, 'superseded v1 removed after v2 verification');
        assert.equal(remaining.includes(samePath), true);
        assert.equal(remaining.length, 3);
    } finally {
        globalThis.fetch = origFetch;
        if (origLocal === undefined) delete (globalThis as { localStorage?: unknown }).localStorage;
        else Object.defineProperty(globalThis, 'localStorage', { value: origLocal, configurable: true });
        if (origWindow === undefined) delete (globalThis as { window?: unknown }).window;
        else Object.defineProperty(globalThis, 'window', { value: origWindow, configurable: true });
    }
});

void test('TransferStagingController stages, bypasses >64 MiB, sweeps orphans, and enforces logout retention', async () => {
    const storage = memoryStorage();
    const stageAdapter = createMemoryStageAdapter();
    const locks = createInMemoryLockAdapter();
    const controller = new TransferStagingController({
        stageAdapter,
        storage,
        lockAdapter: locks,
        opfsCheck: () => true,
    });

    const payload = new Uint8Array(64 * 1024).fill(7);
    const file = new File([payload], 'staged.bin');
    const rec = await controller.stageUploadFile('42', 'q-1', file, {
        tusUrl: '/tus/abc',
        sha256Prefix: '1234567890abcdef',
    });
    assert.ok(rec);
    assert.equal(controller.listRecoverable('42').length, 1);

    // Oversize file skips staging cleanly.
    const hugeFake = { name: 'huge.bin', size: TUS_STAGE_MAX_BYTES + 1 } as File;
    assert.equal(await controller.stageUploadFile('42', 'q-huge', hugeFake), null);

    // Hydrated file matches exact bytes.
    const hydrated = await controller.hydrateStagedFile('42', rec);
    assert.ok(hydrated);
    assert.equal(hydrated.size, payload.byteLength);
    assert.deepEqual(Array.from(new Uint8Array(await hydrated.arrayBuffer()).slice(0, 8)), [7, 7, 7, 7, 7, 7, 7, 7]);

    // Orphan stage is swept without removing active stage.
    const ns = controller.namespaceFor('42');
    const orphanName = `stage-${globalThis.crypto.randomUUID()}`;
    await stageAdapter.write(`${ns.instanceId}-${ns.ownerId}`, orphanName, new Uint8Array([1, 2]));
    const swept = await controller.sweepOrphans('42');
    assert.deepEqual(swept, [orphanName]);
    assert.equal(controller.listRecoverable('42').length, 1);

    // Keep policy preserves stage across logout.
    const kept = await controller.clearForLogout('42', 'keep');
    assert.equal(kept.erasedRecovery, false);
    assert.equal(controller.listRecoverable('42').length, 1);

    // Clear policy integrated via clearOfflineSessionOnLogout erases stage + recovery record.
    saveBrowserOfflinePreferences({ logoutRetention: 'clear' }, null, storage);
    const origWindow = globalThis.window;
    Object.defineProperty(globalThis, 'window', { value: { dispatchEvent() {} }, configurable: true });
    try {
        const localDriver: OfflineStorageDriver = createMemoryDriver('local', true);
        await localDriver.write('42', 'f1-v1.bin', new Uint8Array([9]));
        await clearOfflineSessionOnLogout('42', {
            storage,
            stageAdapter,
            lockAdapter: locks,
            opfsCheck: () => true,
            localDriver,
        });
        assert.equal(controller.listRecoverable('42').length, 0);
        assert.deepEqual(await stageAdapter.list(`${ns.instanceId}-${ns.ownerId}`), []);
        assert.deepEqual(await localDriver.list('42'), []);
    } finally {
        if (origWindow === undefined) delete (globalThis as { window?: unknown }).window;
        else Object.defineProperty(globalThis, 'window', { value: origWindow, configurable: true });
    }
});

void test('ROXI-13E.03/.04 streaming SHA-256 verifies 100 MiB and 200 MiB with bounded 1 MiB chunk allocation', async () => {
    const chunk = new Uint8Array(1024 * 1024);
    for (let i = 0; i < chunk.byteLength; i++) chunk[i] = (i * 31 + 17) & 0xff;

    for (const mib of [100, 200]) {
        const rssBefore = process.memoryUsage().rss;
        const start = performance.now();
        const nodeHash = createHash('sha256');
        const streamHash = new Sha256();
        for (let i = 0; i < mib; i++) {
            nodeHash.update(chunk);
            streamHash.update(chunk);
        }
        const expected = nodeHash.digest('hex');
        const actual = streamHash.finish();
        const elapsedMs = Math.round(performance.now() - start);
        const rssDeltaMb = ((process.memoryUsage().rss - rssBefore) / (1024 * 1024)).toFixed(1);
        assert.equal(actual, expected, `${mib} MiB streaming digest mismatch`);
        console.log(`ROXI-13E Node ${mib} MiB stream SHA-256: ${elapsedMs}ms, RSS delta ${rssDeltaMb} MiB`);
    }
});
