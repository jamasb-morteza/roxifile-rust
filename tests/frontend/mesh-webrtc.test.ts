import test from 'node:test';
import assert from 'node:assert/strict';
import {
    MeshRemoteFsClient,
    MeshWebRtcSession,
    reassembleVerifiedDownload,
    type DataChannelLike,
    type MeshSignalEnvelope,
    type PeerConnectionLike,
    type RemoteFsRequest,
    type WebRtcConnectionState,
} from '../../resources/js/lib/mesh-webrtc.ts';

void test('MeshWebRtcSession exchanges SDP/ICE via control plane and opens DataChannel', async () => {
    const sentSignals: Array<{ signal_kind: string; to_device_id: number }> = [];
    const inboxQueue: MeshSignalEnvelope[] = [];
    const stateHistory: WebRtcConnectionState[] = [];

    let capturedChannel: DataChannelLike | null = null;
    const addedCandidates: RTCIceCandidateInit[] = [];
    let remoteSdpApplied = '';

    const fakePcFactory = (): PeerConnectionLike => ({
        onicecandidate: null,
        createDataChannel: () => {
            capturedChannel = {
                readyState: 'connecting',
                binaryType: 'arraybuffer',
                onopen: null,
                onclose: null,
                onerror: null,
                onmessage: null,
                send: () => {},
                close: () => {
                    if (capturedChannel) capturedChannel.readyState = 'closed';
                },
            };
            return capturedChannel;
        },
        createOffer: async () => ({ type: 'offer', sdp: 'v=0-offer-sdp' }),
        setLocalDescription: async () => {
            inboxQueue.push(
                {
                    id: '10',
                    from_device_id: '7',
                    to_device_id: null,
                    transfer_id: null,
                    signal_kind: 'webrtc_answer',
                    payload: { type: 'answer', sdp: 'v=0-answer-sdp' },
                },
                {
                    id: '11',
                    from_device_id: '7',
                    to_device_id: null,
                    transfer_id: null,
                    signal_kind: 'webrtc_ice',
                    payload: { candidate: { candidate: 'candidate:1 1 udp 1 192.168.1.5 55000 typ host' } },
                },
            );
        },
        setRemoteDescription: async (desc) => {
            remoteSdpApplied = desc.sdp ?? '';
            if (capturedChannel) {
                capturedChannel.readyState = 'open';
                capturedChannel.onopen?.();
            }
        },
        addIceCandidate: async (cand) => {
            addedCandidates.push(cand);
        },
        close: () => {},
    });

    const session = new MeshWebRtcSession();
    const channel = await session.connectToDevice('7', {
        peerConnectionFactory: fakePcFactory,
        pollIntervalMs: 5,
        timeoutMs: 1000,
        onStateChange: (s) => stateHistory.push(s),
        sendSignal: async (req) => {
            sentSignals.push({ signal_kind: req.signal_kind, to_device_id: req.to_device_id });
        },
        pollSignals: async () => inboxQueue.splice(0, inboxQueue.length),
    });

    assert.equal(channel.readyState, 'open');
    assert.equal(remoteSdpApplied, 'v=0-answer-sdp');
    assert.equal(addedCandidates.length, 1);
    assert.equal(sentSignals[0]?.signal_kind, 'webrtc_offer');
    assert.deepEqual(stateHistory, ['signaling', 'connected']);
    session.close();
});

void test('reassembleVerifiedDownload confirms matching SHA-256 and rejects corrupted chunks', async () => {
    const encoder = new TextEncoder();
    const partA = encoder.encode('roxifile-p2p-');
    const partB = encoder.encode('zero-server-bandwidth');
    const { bytes, sha256 } = await reassembleVerifiedDownload([partA, partB]);
    assert.equal(new TextDecoder().decode(bytes), 'roxifile-p2p-zero-server-bandwidth');

    const verified = await reassembleVerifiedDownload([partA, partB], sha256);
    assert.equal(verified.sha256, sha256);

    await assert.rejects(
        () => reassembleVerifiedDownload([partA, encoder.encode('tampered')], sha256),
        /SHA-256 mismatch/,
    );
});

void test('MeshWebRtcSession fails closed on handshake timeout', async () => {
    const session = new MeshWebRtcSession();
    await assert.rejects(
        () =>
            session.connectToDevice('9', {
                timeoutMs: 30,
                pollIntervalMs: 10,
                peerConnectionFactory: () => ({
                    onicecandidate: null,
                    createDataChannel: () => ({
                        readyState: 'connecting',
                        binaryType: 'arraybuffer',
                        onopen: null,
                        onclose: null,
                        onerror: null,
                        onmessage: null,
                        send: () => {},
                        close: () => {},
                    }),
                    createOffer: async () => ({ type: 'offer', sdp: 'v=0' }),
                    setLocalDescription: async () => {},
                    setRemoteDescription: async () => {},
                    addIceCandidate: async () => {},
                    close: () => {},
                }),
                sendSignal: async () => {},
                pollSignals: async () => [],
            }),
        /Timed out/,
    );
    assert.equal(session.state, 'failed');
});

void test('MeshRemoteFsClient speaks RemoteFsRequest/Response and fails closed on errors and timeouts', async () => {
    const requests: RemoteFsRequest[] = [];
    const channel: DataChannelLike = {
        readyState: 'open',
        binaryType: 'arraybuffer',
        onopen: null,
        onclose: null,
        onerror: null,
        onmessage: null,
        send: (data) => {
            const raw = typeof data === 'string' ? data : new TextDecoder().decode(data as ArrayBuffer);
            const req = JSON.parse(raw) as RemoteFsRequest;
            requests.push(req);
            queueMicrotask(() => {
                if (req.op === 'list_dir') {
                    channel.onmessage?.({
                        data: JSON.stringify({
                            kind: 'entries',
                            entries: [
                                {
                                    name: 'notes.txt',
                                    relative_path: 'notes.txt',
                                    is_dir: false,
                                    size_bytes: 5,
                                    modified_unix: 1700000000,
                                },
                            ],
                        }),
                    });
                } else if (req.op === 'stat') {
                    channel.onmessage?.({
                        data: JSON.stringify({
                            kind: 'stat',
                            entry: {
                                name: 'notes.txt',
                                relative_path: 'notes.txt',
                                is_dir: false,
                                size_bytes: 5,
                                modified_unix: 1700000000,
                            },
                        }),
                    });
                } else if (req.op === 'read_range') {
                    channel.onmessage?.({
                        data: JSON.stringify({
                            kind: 'chunk',
                            offset: req.offset,
                            bytes: Array.from(new TextEncoder().encode('hello')),
                        }),
                    });
                } else if (req.op === 'delete_file') {
                    channel.onmessage?.({
                        data: JSON.stringify({ error: 'delete access denied for shared root' }),
                    });
                }
            });
        },
        close: () => {
            channel.readyState = 'closed';
        },
    };

    const client = new MeshRemoteFsClient(channel, 200);
    const entries = await client.listDir(3, null);
    assert.equal(entries.length, 1);
    assert.equal(entries[0]?.name, 'notes.txt');

    const meta = await client.stat(3, 'notes.txt');
    assert.equal(meta.size_bytes, 5);

    const bytes = await client.downloadFile(3, 'notes.txt', 5);
    assert.equal(new TextDecoder().decode(bytes), 'hello');

    await assert.rejects(() => client.deleteFile(3, 'notes.txt'), /delete access denied/);
    assert.deepEqual(
        requests.map((r) => r.op),
        ['list_dir', 'stat', 'read_range', 'delete_file'],
    );

    const silentChannel: DataChannelLike = {
        readyState: 'open',
        binaryType: 'arraybuffer',
        onopen: null,
        onclose: null,
        onerror: null,
        onmessage: null,
        send: () => {},
        close: () => {},
    };
    const timeoutClient = new MeshRemoteFsClient(silentChannel, 25);
    await assert.rejects(() => timeoutClient.listDir(3, null), /timed out/);
});
