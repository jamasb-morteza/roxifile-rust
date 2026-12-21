import assert from 'node:assert/strict';
import { test } from 'node:test';
import {
    MAX_AUTO_LOAD_DIALOGS,
    mergeUniqueDialogs,
    parseTrackCount,
    readSyncStream,
    resolveSyncSessionId,
    shouldAutoLoadMoreDialogs,
    syncTelegramChat,
} from '../../resources/js/components/music/telegram-sync.ts';
import { RequestError, errorLabel } from '../../resources/js/lib/catalog-ui.ts';

const frames = (...parts: string[]) =>
    new Response(
        new ReadableStream({
            start(controller) {
                for (const part of parts) controller.enqueue(new TextEncoder().encode(part));
                controller.close();
            },
        }),
    );

void test('sync handles fragmented progress and counts only the final committed result', async () => {
    const stages: unknown[] = [];
    const result = await readSyncStream(
        frames(
            '{"stage":"connec',
            'ting"}\n{"stage":"fetching"}\n{"stage":"indexing","scanned":',
            '7}\n{"stage":"saving","tracks":2}\n{"stage":"complete","result":{"inserted":1,"duplicates_skipped":1,"skipped_before_cursor":5}}\n',
        ),
        (frame) => stages.push(frame),
    );
    assert.deepEqual(stages, [
        { stage: 'connecting' },
        { stage: 'fetching' },
        { stage: 'indexing', scanned: 7 },
        { stage: 'saving', tracks: 2 },
    ]);
    assert.equal(result.inserted, 1);
});

void test('a missing terminal result or damaged frame never reports a successful sync', async () => {
    for (const body of ['{"stage":"saving","tracks":8}\n', 'bad\n', '{"stage":"complete","result":{}}\n']) {
        await assert.rejects(
            readSyncStream(frames(body), () => {}),
            (error) => error instanceof RequestError && error.status === 503,
        );
    }
});

void test('live sync errors preserve the status and give distinct Persian recovery advice', async () => {
    for (const [status, message, hint] of [
        [502, 'Could not connect to Telegram through the assigned proxy route.', 'سلامت پروکسی'],
        [503, 'Telegram worker stopped responding. Restart the Telegram supervisor.', 'tg-sync'],
        [504, 'Telegram did not respond in time over the assigned route.', 'پاسخ نداد'],
        [409, 'Telegram connection is currently busy in another process.', 'پردازش دیگری'],
    ] as const) {
        await assert.rejects(
            readSyncStream(frames(JSON.stringify({ stage: 'error', status, message }) + '\n'), () => {}),
            (error) =>
                error instanceof RequestError &&
                error.status === status &&
                errorLabel(error, 'fa').includes(hint) &&
                errorLabel(error, 'en') === message,
        );
    }
});

void test('latest track count accepts Persian, Arabic and Latin integers and rejects invalid limits', () => {
    for (const count of ['۱۶۵', '١٦٥', '165', ' 165 ']) assert.equal(parseTrackCount(count), 165);
    for (const count of ['', '۰', '0', '2.5', '-1', '1e3', '2147483648'])
        assert.equal(parseTrackCount(count), undefined);
});

void test('archive sync reports cumulative counts after each saved page', async () => {
    const totals: number[] = [];
    const result = await readSyncStream(
        frames(
            '{"stage":"page_saved","pages":1,"scanned":100,"inserted":50,"total_tracks":100}\n{"stage":"fetching"}\n',
            '{"stage":"page_saved","pages":2,"scanned":165,"inserted":115,"total_tracks":165}\n',
            '{"stage":"complete","result":{"inserted":115,"duplicates_skipped":50,"skipped_before_cursor":0,"playlist_added":115}}\n',
        ),
        (frame) => {
            if (frame.stage === 'page_saved') totals.push(frame.inserted);
        },
    );
    assert.deepEqual(totals, [50, 115]);
    assert.equal(result.inserted, 115);
    assert.equal(result.playlist_added, 115);
});

void test('syncTelegramChat serializes playlist_id with both all_history and bounded limit', async () => {
    const originalFetch = globalThis.fetch;
    const originalDocument = (globalThis as { document?: unknown }).document;
    const bodies: Array<Record<string, unknown>> = [];
    (globalThis as { document?: unknown }).document = {
        querySelector: () => ({ content: 'test-csrf' }),
    };
    globalThis.fetch = async (_url, init) => {
        bodies.push(JSON.parse(typeof init?.body === 'string' ? init.body : '{}'));
        return frames(
            '{"stage":"complete","result":{"inserted":1,"duplicates_skipped":0,"skipped_before_cursor":0,"playlist_added":1}}\n',
        );
    };
    try {
        const signal = new AbortController().signal;
        const first = await syncTelegramChat('10', '42', null, signal, () => {}, '77');
        const second = await syncTelegramChat('10', '42', 25, signal, () => {}, '77');
        const third = await syncTelegramChat('10', '42', null, signal, () => {});
        assert.equal(first.playlist_added, 1);
        assert.equal(second.playlist_added, 1);
        assert.equal(third.playlist_added, 1);
        assert.deepEqual(bodies, [
            { session_id: 42, progress: true, all_history: true, playlist_id: 77 },
            { session_id: 42, progress: true, limit: 25, playlist_id: 77 },
            { session_id: 42, progress: true, all_history: true },
        ]);
    } finally {
        globalThis.fetch = originalFetch;
        (globalThis as { document?: unknown }).document = originalDocument;
    }
});

void test('shouldAutoLoadMoreDialogs continues only during idle browse below the cap', () => {
    const base = {
        open: true,
        overviewLoaded: true,
        activeTab: 'browse',
        hasAccount: true,
        syncingBatch: false,
        loadingDialogs: false,
        autoLoadPaused: false,
        serverQuery: '',
        hasMore: true,
        loadedCount: 80,
    };
    assert.equal(shouldAutoLoadMoreDialogs(base), true);
    assert.equal(shouldAutoLoadMoreDialogs({ ...base, open: false }), false);
    assert.equal(shouldAutoLoadMoreDialogs({ ...base, activeTab: 'sources' }), false);
    assert.equal(shouldAutoLoadMoreDialogs({ ...base, syncingBatch: true }), false);
    assert.equal(shouldAutoLoadMoreDialogs({ ...base, loadingDialogs: true }), false);
    assert.equal(shouldAutoLoadMoreDialogs({ ...base, autoLoadPaused: true }), false);
    assert.equal(shouldAutoLoadMoreDialogs({ ...base, serverQuery: '@radio' }), false);
    assert.equal(shouldAutoLoadMoreDialogs({ ...base, hasMore: false }), false);
    assert.equal(shouldAutoLoadMoreDialogs({ ...base, loadedCount: 0 }), false);
    assert.equal(shouldAutoLoadMoreDialogs({ ...base, loadedCount: MAX_AUTO_LOAD_DIALOGS }), false);
});

void test('mergeUniqueDialogs appends only unseen dialogs and preserves order', () => {
    const a = { peer_kind: 'channel', external_chat_id: '1', title: 'Alpha' };
    const b = { peer_kind: 'channel', external_chat_id: '2', title: 'Beta' };
    const c = { peer_kind: 'chat', external_chat_id: '1', title: 'Alpha Group' };
    assert.deepEqual(mergeUniqueDialogs([a, b], [b, c]), [a, b, c]);
});

void test('resolveSyncSessionId keeps healthy connections, falls back when unavailable, and switches on demand', () => {
    const authorized = new Set(['42', '77']);

    assert.deepEqual(
        resolveSyncSessionId({
            sourceSessionId: '42',
            selectedConnectionId: '77',
            authorizedConnectionIds: authorized,
        }),
        { sessionId: '42', switched: false },
    );

    assert.deepEqual(
        resolveSyncSessionId({
            sourceSessionId: '99',
            selectedConnectionId: '42',
            authorizedConnectionIds: authorized,
        }),
        { sessionId: '42', switched: true },
    );

    assert.deepEqual(
        resolveSyncSessionId({
            sourceSessionId: null,
            selectedConnectionId: '42',
            authorizedConnectionIds: authorized,
        }),
        { sessionId: '42', switched: false },
    );

    assert.deepEqual(
        resolveSyncSessionId({
            sourceSessionId: '42',
            selectedConnectionId: '77',
            authorizedConnectionIds: authorized,
            preferSelected: true,
        }),
        { sessionId: '77', switched: true },
    );

    assert.deepEqual(
        resolveSyncSessionId({
            sourceSessionId: '77',
            selectedConnectionId: '77',
            authorizedConnectionIds: authorized,
            preferSelected: true,
        }),
        { sessionId: '77', switched: false },
    );

    assert.deepEqual(
        resolveSyncSessionId({
            sourceSessionId: '99',
            selectedConnectionId: '88',
            authorizedConnectionIds: authorized,
        }),
        { sessionId: null, switched: false },
    );

    assert.deepEqual(
        resolveSyncSessionId({
            sourceSessionId: '42',
            selectedConnectionId: '88',
            authorizedConnectionIds: authorized,
            preferSelected: true,
        }),
        { sessionId: null, switched: false },
    );
});
