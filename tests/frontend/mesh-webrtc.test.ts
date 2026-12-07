import test from 'node:test';
import assert from 'node:assert/strict';
import {
    MeshWebRtcSession,
    reassembleVerifiedDownload,
    type DataChannelLike,
    type MeshSignalEnvelope,
    type PeerConnectionLike,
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
