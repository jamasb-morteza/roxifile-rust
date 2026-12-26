import test from 'node:test';
import assert from 'node:assert/strict';
import {
    buildReverbSocketUrl,
    isNewerRevision,
    parseReverbConfig,
    RealtimeSubscriptionClient,
    type RealtimeMode,
    type SocketLike,
} from '../../resources/js/lib/realtime.ts';

void test('parseReverbConfig returns null when disabled and formats ws/wss URLs', () => {
    assert.equal(parseReverbConfig({}), null);
    assert.equal(parseReverbConfig({ VITE_REVERB_APP_KEY: 'key-only' }), null);

    const local = parseReverbConfig({
        VITE_REVERB_APP_KEY: 'roxi-key',
        VITE_REVERB_HOST: 'localhost',
        VITE_REVERB_PORT: '8080',
        VITE_REVERB_SCHEME: 'http',
    });
    assert.ok(local);
    assert.equal(buildReverbSocketUrl(local), 'ws://localhost/app/roxi-key?protocol=7&client=roxifile-web&version=1.0');

    const tls = parseReverbConfig({
        VITE_REVERB_APP_KEY: 'prod-key',
        VITE_REVERB_HOST: '127.0.0.1',
        VITE_REVERB_PORT: '8443',
        VITE_REVERB_SCHEME: 'https',
    });
    assert.ok(tls);
    assert.equal(
        buildReverbSocketUrl(tls),
        'wss://127.0.0.1:8443/app/prod-key?protocol=7&client=roxifile-web&version=1.0',
    );
});

void test('RealtimeSubscriptionClient falls back to authenticated snapshot resync when Reverb is unconfigured', () => {
    let resyncs = 0;
    const modes: RealtimeMode[] = [];
    const client = new RealtimeSubscriptionClient({
        config: null,
        channelName: 'private-users.1',
        onEvent: () => {},
        onSnapshotResync: () => {
            resyncs += 1;
        },
        onModeChange: (m) => modes.push(m),
        resyncIntervalMs: 60_000,
    });

    client.start();
    assert.equal(client.currentMode(), 'fallback_polling');
    assert.equal(resyncs, 1);
    assert.deepEqual(modes, ['fallback_polling']);
    client.stop();
    assert.equal(client.currentMode(), 'disconnected');
});

void test('RealtimeSubscriptionClient authorizes private channels, deduplicates stale transfer revisions, and resyncs on disconnect', async () => {
    const sentFrames: string[] = [];
    const sockets: SocketLike[] = [];
    const received: Array<{ event: string; payload: unknown }> = [];
    let resyncs = 0;
    let authCalled = false;

    const client = new RealtimeSubscriptionClient({
        config: {
            appKey: 'roxi-key',
            host: 'localhost',
            port: 8080,
            scheme: 'http',
        },
        channelName: 'private-transfers.42',
        onEvent: (event, payload) => received.push({ event, payload }),
        onSnapshotResync: () => {
            resyncs += 1;
        },
        resyncIntervalMs: 60_000,
        csrfToken: () => 'csrf-test-token',
        socketFactory: () => {
            const ws: SocketLike = {
                readyState: 1,
                onopen: null,
                onmessage: null,
                onerror: null,
                onclose: null,
                send: (data: string) => sentFrames.push(data),
                close: () => {},
            };
            sockets.push(ws);
            return ws;
        },
        fetchImpl: async (url, init) => {
            authCalled = true;
            assert.equal(url, '/broadcasting/auth');
            assert.equal(init?.method, 'POST');
            assert.equal(init?.headers?.['X-CSRF-TOKEN'], 'csrf-test-token');
            return {
                ok: true,
                status: 200,
                json: async () => ({ auth: 'roxi-key:signed-hmac' }),
            };
        },
    });

    client.start();
    const socketRef = sockets[0];
    assert.ok(socketRef);

    socketRef.onmessage?.({
        data: JSON.stringify({
            event: 'pusher:connection_established',
            data: JSON.stringify({ socket_id: '111.222' }),
        }),
    });
    await new Promise((r) => setTimeout(r, 10));

    assert.equal(authCalled, true);
    assert.equal(sentFrames.length, 1);
    const subFrame = JSON.parse(sentFrames[0]) as { event: string; data: { channel: string; auth: string } };
    assert.equal(subFrame.event, 'pusher:subscribe');
    assert.equal(subFrame.data.channel, 'private-transfers.42');
    assert.equal(subFrame.data.auth, 'roxi-key:signed-hmac');

    socketRef.onmessage?.({
        data: JSON.stringify({ event: 'pusher_internal:subscription_succeeded', data: '{}' }),
    });
    assert.equal(client.currentMode(), 'connected');

    assert.equal(isNewerRevision(undefined, 2), true);
    assert.equal(isNewerRevision(2, 2), false);
    assert.equal(isNewerRevision(2, 1), false);
    assert.equal(isNewerRevision(2, 3), true);

    socketRef.onmessage?.({
        data: JSON.stringify({
            event: 'TransferUpdated',
            channel: 'private-transfers.42',
            data: JSON.stringify({ transfer_id: 42, user_id: 7, stage: 'completed', bytes: 1024, revision: 5 }),
        }),
    });
    socketRef.onmessage?.({
        data: JSON.stringify({
            event: 'TransferUpdated',
            channel: 'private-transfers.42',
            data: JSON.stringify({ transfer_id: 42, user_id: 7, stage: 'verifying', bytes: 512, revision: 4 }),
        }),
    });

    assert.equal(received.length, 1);
    assert.equal(received[0].event, 'TransferUpdated');

    socketRef.onclose?.();
    assert.equal(client.currentMode(), 'fallback_polling');
    assert.equal(resyncs, 1);

    client.stop();
});
