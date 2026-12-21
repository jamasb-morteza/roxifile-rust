import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import test from 'node:test';
import { OfflineMusicStore } from '../../resources/js/lib/media-player-engine.ts';
import { OfflineActionError, clearOfflineSessionOnLogout } from '../../resources/js/lib/offline-files.ts';
import {
    MUSIC_OFFLINE_BUDGET,
    MUSIC_TRACK_MAX_BYTES,
    downloadPlaylistForOffline,
    downloadTrackForOffline,
    formatOfflineMusicError,
    readVerifiedOfflineTrackBlob,
} from '../../resources/js/lib/offline-music.ts';
import {
    OfflineCatalogStore,
    createMemoryDriver,
    saveBrowserOfflinePreferences,
    type StorageLike,
} from '../../resources/js/lib/offline-storage-arch.ts';

function memoryStorage(): StorageLike {
    const map = new Map<string, string>();
    return {
        getItem: (k) => map.get(k) ?? null,
        setItem: (k, v) => void map.set(k, v),
        removeItem: (k) => void map.delete(k),
    };
}

function sha256Hex(bytes: Uint8Array): string {
    return createHash('sha256').update(bytes).digest('hex');
}

function byteStream(bytes: Uint8Array): ReadableStream<Uint8Array> {
    return new ReadableStream<Uint8Array>({
        start(controller) {
            controller.enqueue(bytes);
            controller.close();
        },
    });
}

void test('OfflineMusicStore persists optional metadata and merges playlistIds without altering blob bytes', async () => {
    const driver = createMemoryDriver('indexeddb', true);
    const store = new OfflineMusicStore(driver, '7');
    const audio = new Uint8Array([10, 20, 30, 40]);

    const saved = await store.downloadTrack(
        {
            trackId: '101',
            title: 'Nocturne',
            artist: 'Roxi Trio',
            album: 'Blue Hour',
            durationSeconds: 185,
            sourceUrl: '/files/14/preview',
            artwork: '/files/13/preview',
            sourceKind: 'storage',
            playlistIds: ['11'],
            expectedSha256: sha256Hex(audio),
            expectedSize: audio.byteLength,
            mimeType: 'audio/wav',
        },
        [audio],
    );

    assert.equal(saved.artist, 'Roxi Trio');
    assert.equal(saved.album, 'Blue Hour');
    assert.equal(saved.durationSeconds, 185);
    assert.equal(saved.sourceUrl, '/files/14/preview');
    assert.deepEqual(saved.playlistIds, ['11']);

    const merged = await store.mergePlaylistIds('101', ['11', '22']);
    assert.deepEqual(merged?.playlistIds, ['11', '22']);
    const verified = await store.readVerifiedTrack('101');
    assert.deepEqual(verified.bytes, audio);
    assert.deepEqual(verified.record.playlistIds, ['11', '22']);
});

void test('downloadTrackForOffline auto-prepares 503 storage tracks, verifies telegram streams, and rejects corruption/limits', async () => {
    const driver = createMemoryDriver('indexeddb', true);
    const wavBytes = new Uint8Array([0x52, 0x49, 0x46, 0x46, 1, 2, 3, 4]);
    const origFetch = globalThis.fetch;
    const origDocument = globalThis.document;
    const origWindow = globalThis.window;

    Object.defineProperty(globalThis, 'window', {
        value: { dispatchEvent() {} },
        configurable: true,
    });
    Object.defineProperty(globalThis, 'document', {
        value: {
            querySelector: (selector: string) =>
                selector === 'meta[name="csrf-token"]' ? { content: 'csrf-test-token' } : null,
        },
        configurable: true,
    });

    try {
        // 1. Storage track hitting 503 -> POST ready -> GET stream -> saved & verified.
        const calls: string[] = [];
        globalThis.fetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
            const url = typeof input === 'string' ? input : input instanceof URL ? input.toString() : input.url;
            const method = init?.method ?? 'GET';
            calls.push(`${method} ${url}`);
            if (method === 'HEAD' && url === '/files/14/preview') {
                return new Response(null, { status: 503 });
            }
            if (method === 'POST' && url === '/files/14/download-status') {
                return new Response(JSON.stringify({ state: 'ready', confirmed_bytes: '8', total_bytes: '8' }), {
                    status: 200,
                    headers: { 'Content-Type': 'application/json' },
                });
            }
            return new Response(byteStream(wavBytes), {
                status: 200,
                headers: { 'Content-Type': 'audio/wav', 'Content-Length': String(wavBytes.byteLength) },
            });
        }) as typeof fetch;

        const savedStorage = await downloadTrackForOffline(
            '7',
            {
                id: '501',
                title: 'Midnight Prelude',
                artist: 'Roxi Ensemble',
                duration_seconds: 185,
                size_bytes: wavBytes.byteLength,
                mime_type: 'audio/wav',
                file_id: '14',
                telegram_document_id: null,
            },
            { driver, pollMs: 1, maxPolls: 2 },
        );
        assert.deepEqual(calls, ['HEAD /files/14/preview', 'POST /files/14/download-status', 'GET /files/14/preview']);
        assert.equal(savedStorage.sourceKind, 'storage');

        // 2. Telegram chat track -> GET stream -> readable via readVerifiedOfflineTrackBlob.
        const tgBytes = new Uint8Array([9, 8, 7, 6, 5]);
        globalThis.fetch = (async () =>
            new Response(byteStream(tgBytes), {
                status: 200,
                headers: { 'Content-Type': 'audio/mpeg', 'Content-Length': String(tgBytes.byteLength) },
            })) as typeof fetch;

        const savedChat = await downloadTrackForOffline(
            '7',
            {
                id: '502',
                title: 'Telegram Song',
                file_id: null,
                telegram_document_id: '999',
                size_bytes: tgBytes.byteLength,
            },
            { driver },
        );
        assert.equal(savedChat.sourceKind, 'chat');
        assert.equal(savedChat.sourceUrl, '/telegram/documents/999/stream');
        const readBack = await readVerifiedOfflineTrackBlob('7', '502', { driver });
        assert.ok(readBack);
        assert.deepEqual(new Uint8Array(await readBack.blob.arrayBuffer()), tgBytes);

        // 3. Corrupt stored bytes return null from readVerifiedOfflineTrackBlob.
        const corrupt = new Uint8Array(tgBytes.byteLength);
        await driver.write('7', 'music-502.bin', corrupt);
        assert.equal(await readVerifiedOfflineTrackBlob('7', '502', { driver }), null);

        // 4. Exceeding per-track 64 MiB limit throws file_too_large.
        await assert.rejects(
            downloadTrackForOffline(
                '7',
                {
                    id: '503',
                    title: 'Huge',
                    file_id: null,
                    telegram_document_id: '1000',
                    size_bytes: MUSIC_TRACK_MAX_BYTES + 1,
                },
                { driver },
            ),
            (err: unknown) => err instanceof OfflineActionError && err.code === 'file_too_large',
        );

        // 5. Exceeding 256 MiB budget throws budget_exceeded.
        await driver.write('7', 'music-502.bin', tgBytes);
        await driver.write(
            '7',
            'music-budget-fill.meta.json',
            new TextEncoder().encode(
                JSON.stringify({
                    trackId: 'budget-fill',
                    title: 'Filler',
                    sourceKind: 'chat',
                    playlistIds: [],
                    expectedSha256: 'a'.repeat(64),
                    sizeBytes: MUSIC_OFFLINE_BUDGET - 2,
                    mimeType: 'audio/mpeg',
                    cachedAtMs: 1,
                }),
            ),
        );
        await assert.rejects(
            downloadTrackForOffline(
                '7',
                {
                    id: '504',
                    title: 'Over budget',
                    file_id: null,
                    telegram_document_id: '1001',
                    size_bytes: 10,
                },
                { driver },
            ),
            (err: unknown) => err instanceof OfflineActionError && err.code === 'budget_exceeded',
        );

        assert.match(formatOfflineMusicError(new OfflineActionError('busy'), 'fa'), /مشغول/);
        assert.match(formatOfflineMusicError(new OfflineActionError('budget_exceeded'), 'en'), /256 MB/);
    } finally {
        globalThis.fetch = origFetch;
        if (origDocument === undefined) delete (globalThis as { document?: unknown }).document;
        else Object.defineProperty(globalThis, 'document', { value: origDocument, configurable: true });
        if (origWindow === undefined) delete (globalThis as { window?: unknown }).window;
        else Object.defineProperty(globalThis, 'window', { value: origWindow, configurable: true });
    }
});

void test('downloadPlaylistForOffline skips cached tracks (merging playlistId) and downloads missing sequentially', async () => {
    const driver = createMemoryDriver('indexeddb', true);
    const bytes = new Uint8Array([1, 2, 3, 4]);
    const origFetch = globalThis.fetch;
    const origWindow = globalThis.window;
    Object.defineProperty(globalThis, 'window', { value: { dispatchEvent() {} }, configurable: true });

    try {
        const fetchedUrls: string[] = [];
        globalThis.fetch = (async (input: RequestInfo | URL) => {
            const url = typeof input === 'string' ? input : input instanceof URL ? input.toString() : input.url;
            fetchedUrls.push(url);
            return new Response(byteStream(bytes), {
                status: 200,
                headers: { 'Content-Type': 'audio/mpeg', 'Content-Length': String(bytes.byteLength) },
            });
        }) as typeof fetch;

        const tracks = [
            { id: '1', title: 'Track One', file_id: null, telegram_document_id: '11', size_bytes: 4 },
            { id: '2', title: 'Track Two', file_id: null, telegram_document_id: '12', size_bytes: 4 },
        ];
        // Pre-cache Track One.
        await downloadTrackForOffline('7', tracks[0], { driver });
        fetchedUrls.length = 0;

        const progressEvents: number[] = [];
        const result = await downloadPlaylistForOffline('7', 'pl-99', tracks, {
            driver,
            onProgress: (p) => progressEvents.push(p.completed),
        });

        assert.deepEqual(result, { downloaded: 1, skipped: 1, failed: 0 });
        assert.deepEqual(fetchedUrls, ['/telegram/documents/12/stream']);
        assert.ok(progressEvents.includes(2));

        const t1 = await readVerifiedOfflineTrackBlob('7', '1', { driver });
        assert.deepEqual(t1?.record.playlistIds, ['pl-99']);
    } finally {
        globalThis.fetch = origFetch;
        if (origWindow === undefined) delete (globalThis as { window?: unknown }).window;
        else Object.defineProperty(globalThis, 'window', { value: origWindow, configurable: true });
    }
});

void test('clearOfflineSessionOnLogout erases offline music strictly for the signed-out owner', async () => {
    const storage = memoryStorage();
    const catalog = new OfflineCatalogStore(storage);
    const idb = createMemoryDriver('indexeddb', true);
    const musicDriver = createMemoryDriver('indexeddb', true);
    const audio = new Uint8Array([7, 8, 9]);

    const origWindow = globalThis.window;
    Object.defineProperty(globalThis, 'window', { value: { dispatchEvent() {} }, configurable: true });

    try {
        await new OfflineMusicStore(musicDriver, '42').downloadTrack(
            {
                trackId: 't1',
                title: 'Mine',
                sourceKind: 'chat',
                expectedSha256: sha256Hex(audio),
                expectedSize: audio.byteLength,
                mimeType: 'audio/mpeg',
            },
            [audio],
        );
        await new OfflineMusicStore(musicDriver, '99').downloadTrack(
            {
                trackId: 't2',
                title: 'Other',
                sourceKind: 'chat',
                expectedSha256: sha256Hex(audio),
                expectedSize: audio.byteLength,
                mimeType: 'audio/mpeg',
            },
            [audio],
        );

        saveBrowserOfflinePreferences({ logoutRetention: 'clear' }, null, storage);
        await clearOfflineSessionOnLogout('42', { storage, catalogStore: catalog, indexedDbDriver: idb, musicDriver });

        assert.equal((await musicDriver.list('42')).length, 0);
        assert.ok((await musicDriver.list('99')).length > 0);
    } finally {
        if (origWindow === undefined) delete (globalThis as { window?: unknown }).window;
        else Object.defineProperty(globalThis, 'window', { value: origWindow, configurable: true });
    }
});
