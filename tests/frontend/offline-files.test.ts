import assert from 'node:assert/strict';
import test from 'node:test';
import {
    OfflineActionError,
    clearOfflineSessionOnLogout,
    detectOfflinePreviewKind,
    ensureServerDownloadReady,
    formatOfflineError,
} from '../../resources/js/lib/offline-files.ts';
import {
    OfflineCatalogStore,
    createMemoryDriver,
    loadBrowserOfflinePreferences,
    saveBrowserOfflinePreferences,
    type StorageLike,
} from '../../resources/js/lib/offline-storage-arch.ts';

function memoryStorage(): StorageLike {
    const data = new Map<string, string>();
    return {
        getItem: (k) => data.get(k) ?? null,
        setItem: (k, v) => void data.set(k, v),
        removeItem: (k) => void data.delete(k),
    };
}

void test('browser offline preferences normalize defaults and persist device trust', () => {
    const storage = memoryStorage();
    assert.deepEqual(loadBrowserOfflinePreferences(null, storage), {
        preferredDriver: 'opfs',
        logoutRetention: 'keep',
        deviceTrustChosen: false,
        budgetBytes: 256 * 1024 * 1024,
    });
    const saved = saveBrowserOfflinePreferences(
        { preferredDriver: 'indexeddb', logoutRetention: 'clear', deviceTrustChosen: true },
        null,
        storage,
    );
    assert.deepEqual(saved, {
        preferredDriver: 'indexeddb',
        logoutRetention: 'clear',
        deviceTrustChosen: true,
        budgetBytes: 256 * 1024 * 1024,
    });
    assert.deepEqual(loadBrowserOfflinePreferences(null, storage), saved);
});

void test('detectOfflinePreviewKind allows safe media/text and rejects HTML or oversized items', () => {
    assert.equal(detectOfflinePreviewKind('image/png', 'png', 1024), 'image');
    assert.equal(detectOfflinePreviewKind('application/pdf', 'pdf', 2048), 'pdf');
    assert.equal(detectOfflinePreviewKind('audio/mpeg', 'mp3', 10 * 1024 * 1024), 'audio');
    assert.equal(detectOfflinePreviewKind('application/mp4', 'mp4', 20 * 1024 * 1024), 'video');
    assert.equal(detectOfflinePreviewKind('text/plain', 'txt', 512), 'text');
    assert.equal(detectOfflinePreviewKind('text/html', 'html', 256), 'unsupported');
    assert.equal(detectOfflinePreviewKind('image/png', 'png', 40 * 1024 * 1024), 'unsupported');
    assert.equal(detectOfflinePreviewKind('text/plain', 'txt', 2 * 1024 * 1024), 'unsupported');
});

void test('clearOfflineSessionOnLogout respects keep vs clear strictly scoped to owner', async () => {
    const storage = memoryStorage();
    const catalog = new OfflineCatalogStore(storage);
    const idb = createMemoryDriver('indexeddb', true);

    catalog.upsert('42', {
        fileId: '1',
        version: 1,
        name: 'A.png',
        size: 3,
        sha256: 'a'.repeat(64),
        driver: 'indexeddb',
        storedPath: 'f1-v1-3-' + 'a'.repeat(64) + '.bin',
        pinnedAtUnix: 1,
        verifiedAtUnix: 1,
    });
    catalog.upsert('99', {
        fileId: '2',
        version: 1,
        name: 'B.png',
        size: 3,
        sha256: 'b'.repeat(64),
        driver: 'indexeddb',
        storedPath: 'f2-v1-3-' + 'b'.repeat(64) + '.bin',
        pinnedAtUnix: 1,
        verifiedAtUnix: 1,
    });
    await idb.write('42', 'f1-v1-3-' + 'a'.repeat(64) + '.bin', new Uint8Array([1, 2, 3]));
    await idb.write('99', 'f2-v1-3-' + 'b'.repeat(64) + '.bin', new Uint8Array([4, 5, 6]));

    const origWindow = globalThis.window;
    Object.defineProperty(globalThis, 'window', {
        value: { dispatchEvent() {} },
        configurable: true,
    });
    try {
        saveBrowserOfflinePreferences({ logoutRetention: 'keep' }, null, storage);
        const kept = await clearOfflineSessionOnLogout('42', { storage, catalogStore: catalog, indexedDbDriver: idb });
        assert.equal(kept.clearedCopies, false);
        assert.equal(catalog.list('42').length, 1);

        saveBrowserOfflinePreferences({ logoutRetention: 'clear' }, null, storage);
        const cleared = await clearOfflineSessionOnLogout('42', {
            storage,
            catalogStore: catalog,
            indexedDbDriver: idb,
        });
        assert.equal(cleared.clearedCopies, true);
        assert.equal(catalog.list('42').length, 0);
        assert.equal((await idb.list('42')).length, 0);
        assert.equal(catalog.list('99').length, 1);
        assert.equal((await idb.list('99')).length, 1);
    } finally {
        if (origWindow === undefined) {
            delete (globalThis as { window?: unknown }).window;
        } else {
            Object.defineProperty(globalThis, 'window', { value: origWindow, configurable: true });
        }
    }
});

void test('formatOfflineError produces clear localized actionable messages', () => {
    assert.match(formatOfflineError(new OfflineActionError('budget_exceeded'), 'en'), /Operation failed.*full/i);
    assert.match(formatOfflineError(new OfflineActionError('budget_exceeded'), 'fa'), /پر شده/);
    assert.match(formatOfflineError(new OfflineActionError('integrity_failed'), 'en'), /damaged/i);
    assert.match(formatOfflineError(new OfflineActionError('file_too_large'), 'fa'), /۶۴ مگابایت/);
});

void test('ensureServerDownloadReady handles 200, 503 auto-prepare, polling, failed, and 409', async () => {
    const pin = { id: '13', version: 1, size: 68, digest: 'a'.repeat(64) };
    const origFetch = globalThis.fetch;
    const origDocument = globalThis.document;

    Object.defineProperty(globalThis, 'document', {
        value: {
            querySelector: (selector: string) =>
                selector === 'meta[name="csrf-token"]' ? { content: 'csrf-test-token' } : null,
        },
        configurable: true,
    });

    const jsonRes = (status: number, body: unknown) =>
        new Response(JSON.stringify(body), {
            status,
            headers: { 'Content-Type': 'application/json' },
        });

    const requestUrl = (input: RequestInfo | URL) =>
        typeof input === 'string' ? input : input instanceof URL ? input.toString() : input.url;

    try {
        // 1. 200 with matching Content-Length skips POST.
        let calls: string[] = [];
        globalThis.fetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
            calls.push(`${init?.method ?? 'GET'} ${requestUrl(input)}`);
            return new Response(null, { status: 200, headers: { 'Content-Length': '68' } });
        }) as typeof fetch;
        await ensureServerDownloadReady(pin, new AbortController().signal, () => {}, { pollMs: 1, maxPolls: 3 });
        assert.deepEqual(calls, ['HEAD /files/13/download?version=1']);

        // 2. 503 -> POST ready resolves immediately without polling.
        calls = [];
        const phases: Array<[string, number]> = [];
        globalThis.fetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
            const method = init?.method ?? 'GET';
            calls.push(`${method} ${requestUrl(input)}`);
            if (method === 'HEAD') return new Response(null, { status: 503 });
            return jsonRes(200, { state: 'ready', confirmed_bytes: '68', total_bytes: '68' });
        }) as typeof fetch;
        await ensureServerDownloadReady(
            pin,
            new AbortController().signal,
            (phase, bytes) => phases.push([phase, bytes]),
            {
                pollMs: 500,
                maxPolls: 3,
            },
        );
        assert.deepEqual(calls, ['HEAD /files/13/download?version=1', 'POST /files/13/download-status?version=1']);
        assert.deepEqual(phases, [['prepare', 0]]);

        // 3. 503 -> POST queued -> GET ready polls and reports progress.
        calls = [];
        phases.length = 0;
        globalThis.fetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
            const method = init?.method ?? 'GET';
            calls.push(`${method} ${requestUrl(input)}`);
            if (method === 'HEAD') return new Response(null, { status: 503 });
            if (method === 'POST') return jsonRes(202, { state: 'queued', confirmed_bytes: '12', total_bytes: '68' });
            return jsonRes(200, { state: 'ready', confirmed_bytes: '68', total_bytes: '68' });
        }) as typeof fetch;
        await ensureServerDownloadReady(
            pin,
            new AbortController().signal,
            (phase, bytes) => phases.push([phase, bytes]),
            {
                pollMs: 1,
                maxPolls: 3,
            },
        );
        assert.deepEqual(calls, [
            'HEAD /files/13/download?version=1',
            'POST /files/13/download-status?version=1',
            'GET /files/13/download-status?version=1',
        ]);
        assert.deepEqual(phases, [
            ['prepare', 0],
            ['prepare', 12],
            ['prepare', 68],
        ]);

        // 4. 503 -> POST failed throws OfflineActionError('server_not_ready').
        globalThis.fetch = (async (_input: RequestInfo | URL, init?: RequestInit) => {
            if ((init?.method ?? 'GET') === 'HEAD') return new Response(null, { status: 503 });
            return jsonRes(200, { state: 'failed', confirmed_bytes: '0', total_bytes: '68' });
        }) as typeof fetch;
        await assert.rejects(
            ensureServerDownloadReady(pin, new AbortController().signal, () => {}, { pollMs: 1, maxPolls: 3 }),
            (err: unknown) => err instanceof OfflineActionError && err.code === 'server_not_ready',
        );

        // 5. 409 throws OfflineActionError('server_not_ready') without calling POST.
        calls = [];
        globalThis.fetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
            calls.push(`${init?.method ?? 'GET'} ${requestUrl(input)}`);
            return new Response(null, { status: 409 });
        }) as typeof fetch;
        await assert.rejects(
            ensureServerDownloadReady(pin, new AbortController().signal, () => {}, { pollMs: 1, maxPolls: 3 }),
            (err: unknown) => err instanceof OfflineActionError && err.code === 'server_not_ready',
        );
        assert.deepEqual(calls, ['HEAD /files/13/download?version=1']);
    } finally {
        globalThis.fetch = origFetch;
        if (origDocument === undefined) {
            delete (globalThis as { document?: unknown }).document;
        } else {
            Object.defineProperty(globalThis, 'document', { value: origDocument, configurable: true });
        }
    }
});
