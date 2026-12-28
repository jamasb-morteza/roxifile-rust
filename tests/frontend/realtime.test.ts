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

void test('RealtimeSubscriptionClient heals lost events via revision gaps, reconnect catch-up, and reconcileNow (ROXI-24C.12)', async () => {
    const sockets: SocketLike[] = [];
    const received: Array<{ event: string; payload: unknown }> = [];
    let resyncs = 0;

    const client = new RealtimeSubscriptionClient({
        config: {
            appKey: 'roxi-key',
            host: 'localhost',
            port: 8080,
            scheme: 'http',
        },
        channelName: 'private-transfers.77',
        onEvent: (event, payload) => received.push({ event, payload }),
        onSnapshotResync: () => {
            resyncs += 1;
        },
        resyncIntervalMs: 60_000,
        csrfToken: () => 'csrf-test',
        socketFactory: () => {
            const ws: SocketLike = {
                readyState: 1,
                onopen: null,
                onmessage: null,
                onerror: null,
                onclose: null,
                send: () => {},
                close: () => {},
            };
            sockets.push(ws);
            return ws;
        },
        fetchImpl: async () => ({
            ok: true,
            status: 200,
            json: async () => ({ auth: 'roxi-key:hmac' }),
        }),
    });

    client.start();
    const ws = sockets[0];
    assert.ok(ws);

    // Initial subscribe does not trigger an extra catch-up resync.
    ws.onmessage?.({ data: JSON.stringify({ event: 'pusher_internal:subscription_succeeded', data: '{}' }) });
    assert.equal(resyncs, 0);

    // Consecutive revisions (2 -> 3) do not trigger gap resync.
    ws.onmessage?.({
        data: JSON.stringify({
            event: 'TransferUpdated',
            data: { transfer_id: 77, user_id: 1, stage: 'uploading', bytes: 100, revision: 2 },
        }),
    });
    ws.onmessage?.({
        data: JSON.stringify({
            event: 'TransferUpdated',
            data: { transfer_id: 77, user_id: 1, stage: 'uploading', bytes: 200, revision: 3 },
        }),
    });
    assert.equal(received.length, 2);
    assert.equal(resyncs, 0);

    // Revision gap (3 -> 6) delivers the latest frame AND triggers snapshot reconciliation.
    ws.onmessage?.({
        data: JSON.stringify({
            event: 'TransferUpdated',
            data: { transfer_id: 77, user_id: 1, stage: 'completed', bytes: 400, revision: 6 },
        }),
    });
    assert.equal(received.length, 3);
    assert.equal(resyncs, 1);

    // Disconnect enters fallback polling (resync #2), reconnect catch-up triggers resync #3.
    ws.onclose?.();
    assert.equal(client.currentMode(), 'fallback_polling');
    assert.equal(resyncs, 2);
    ws.onmessage?.({ data: JSON.stringify({ event: 'pusher_internal:subscription_succeeded', data: '{}' }) });
    assert.equal(client.currentMode(), 'connected');
    assert.equal(resyncs, 3);

    // Explicit reconcileNow fires when active and no-ops after stop().
    client.reconcileNow();
    assert.equal(resyncs, 4);
    client.stop();
    client.reconcileNow();
    assert.equal(resyncs, 4);
});

void test('RealtimeSubscriptionClient deduplicates WorkspaceActivityCreated and event_id payloads (ROXI-24C.13)', async () => {
    const sockets: SocketLike[] = [];
    const received: Array<{ event: string; payload: unknown }> = [];

    const client = new RealtimeSubscriptionClient({
        config: {
            appKey: 'roxi-key',
            host: 'localhost',
            port: 8080,
            scheme: 'http',
        },
        channelName: 'presence-workspaces.12',
        onEvent: (event, payload) => received.push({ event, payload }),
        onSnapshotResync: () => {},
        resyncIntervalMs: 60_000,
        socketFactory: () => {
            const ws: SocketLike = {
                readyState: 1,
                onopen: null,
                onmessage: null,
                onerror: null,
                onclose: null,
                send: () => {},
                close: () => {},
            };
            sockets.push(ws);
            return ws;
        },
    });

    client.start();
    const ws = sockets[0];
    assert.ok(ws);

    const activity = { workspace_id: 12, activity_id: 9001, actor_user_id: 7, action: 'file.added', summary: 'Added' };
    ws.onmessage?.({ data: JSON.stringify({ event: 'WorkspaceActivityCreated', data: activity }) });
    ws.onmessage?.({ data: JSON.stringify({ event: 'WorkspaceActivityCreated', data: activity }) });
    ws.onmessage?.({
        data: JSON.stringify({
            event: 'WorkspaceActivityCreated',
            data: { ...activity, activity_id: 9002 },
        }),
    });

    const storageEvent = { user_id: 7, provider: 'local', action: 'stored', resource_id: 5, event_id: 'evt-dup-1' };
    ws.onmessage?.({ data: JSON.stringify({ event: 'StorageNetworkUpdated', data: storageEvent }) });
    ws.onmessage?.({ data: JSON.stringify({ event: 'StorageNetworkUpdated', data: storageEvent }) });
    ws.onmessage?.({
        data: JSON.stringify({
            event: 'StorageNetworkUpdated',
            data: { ...storageEvent, event_id: 'evt-dup-2' },
        }),
    });

    assert.equal(received.length, 4);
    assert.equal(received[0].event, 'WorkspaceActivityCreated');
    assert.equal((received[1].payload as { activity_id: number }).activity_id, 9002);
    assert.equal((received[2].payload as { event_id: string }).event_id, 'evt-dup-1');
    assert.equal((received[3].payload as { event_id: string }).event_id, 'evt-dup-2');
    client.stop();
});
