export type WebRtcConnectionState = 'idle' | 'signaling' | 'connected' | 'failed' | 'closed';

export type MeshSignalEnvelope = {
    id: string;
    from_device_id: string | null;
    to_device_id: string | null;
    transfer_id: string | null;
    signal_kind: 'webrtc_offer' | 'webrtc_answer' | 'webrtc_ice' | 'iroh_addr' | 'lan_hint';
    payload: Record<string, unknown>;
};

export type SignalTransport = {
    sendSignal: (req: {
        to_device_id: number;
        transfer_id?: number;
        signal_kind: 'webrtc_offer' | 'webrtc_answer' | 'webrtc_ice';
        payload: Record<string, unknown>;
    }) => Promise<void>;
    pollSignals: () => Promise<MeshSignalEnvelope[]>;
};

export type ConnectDeviceOptions = SignalTransport & {
    transferId?: number;
    iceServers?: RTCIceServer[];
    timeoutMs?: number;
    pollIntervalMs?: number;
    peerConnectionFactory?: (config: RTCConfiguration) => PeerConnectionLike;
    onStateChange?: (state: WebRtcConnectionState) => void;
};

export type DataChannelLike = {
    readyState: string;
    binaryType: string;
    onopen: (() => void) | null;
    onclose: (() => void) | null;
    onerror: ((event: unknown) => void) | null;
    onmessage: ((event: { data: unknown }) => void) | null;
    send: (data: string | ArrayBuffer | ArrayBufferView) => void;
    close: () => void;
};

export type PeerConnectionLike = {
    onicecandidate: ((event: { candidate: RTCIceCandidateInit | null }) => void) | null;
    createDataChannel: (label: string, init?: RTCDataChannelInit) => DataChannelLike;
    createOffer: () => Promise<RTCSessionDescriptionInit>;
    setLocalDescription: (desc: RTCSessionDescriptionInit) => Promise<void>;
    setRemoteDescription: (desc: RTCSessionDescriptionInit) => Promise<void>;
    addIceCandidate: (candidate: RTCIceCandidateInit) => Promise<void>;
    close: () => void;
};

function defaultPeerFactory(config: RTCConfiguration): PeerConnectionLike {
    return new RTCPeerConnection(config) as unknown as PeerConnectionLike;
}

function sleep(ms: number): Promise<void> {
    return new Promise((resolve) => setTimeout(resolve, ms));
}

function bytesToLowerHex(bytes: Uint8Array): string {
    let out = '';
    for (const byte of bytes) {
        out += byte.toString(16).padStart(2, '0');
    }
    return out;
}

/**
 * Concatenates DataChannel chunks and verifies full SHA-256 integrity inside the browser
 * so direct WebRTC transfers never depend on the server as a payload relay.
 */
export async function reassembleVerifiedDownload(
    chunks: Uint8Array[],
    expectedSha256?: string | null,
): Promise<{ bytes: Uint8Array; sha256: string }> {
    const totalLength = chunks.reduce((sum, chunk) => sum + chunk.byteLength, 0);
    const merged = new Uint8Array(totalLength);
    let offset = 0;
    for (const chunk of chunks) {
        merged.set(chunk, offset);
        offset += chunk.byteLength;
    }

    const digestBuffer = await crypto.subtle.digest('SHA-256', merged.buffer);
    const actualSha256 = bytesToLowerHex(new Uint8Array(digestBuffer));
    const expected = expectedSha256?.trim().toLowerCase();
    if (expected && expected !== actualSha256) {
        throw new Error(`WebRTC payload SHA-256 mismatch: expected ${expected}, got ${actualSha256}`);
    }
    return { bytes: merged, sha256: actualSha256 };
}

/**
 * Establishes a zero-server-bandwidth WebRTC DataChannel to a paired RoxiFile device
 * using the Control Plane strictly for SDP/ICE signaling.
 */
export class MeshWebRtcSession {
    public state: WebRtcConnectionState = 'idle';
    private pc: PeerConnectionLike | null = null;
    private channel: DataChannelLike | null = null;
    private closed = false;

    public close(): void {
        this.closed = true;
        this.state = 'closed';
        this.channel?.close();
        this.pc?.close();
        this.channel = null;
        this.pc = null;
    }

    public async connectToDevice(deviceId: string, opts: ConnectDeviceOptions): Promise<DataChannelLike> {
        const numericDeviceId = Number(deviceId);
        if (!Number.isSafeInteger(numericDeviceId) || numericDeviceId <= 0) {
            throw new Error('Invalid mesh target device ID.');
        }

        const setState = (next: WebRtcConnectionState) => {
            this.state = next;
            opts.onStateChange?.(next);
        };

        this.closed = false;
        setState('signaling');

        const factory = opts.peerConnectionFactory ?? defaultPeerFactory;
        const pc = factory({
            iceServers: opts.iceServers ?? [{ urls: 'stun:stun.l.google.com:19302' }],
        });
        this.pc = pc;

        const channel = pc.createDataChannel('roxifile-mesh-dc/1', { ordered: true });
        channel.binaryType = 'arraybuffer';
        this.channel = channel;

        const channelOpened = new Promise<DataChannelLike>((resolve, reject) => {
            const timeoutMs = opts.timeoutMs ?? 12000;
            const timer = setTimeout(() => {
                setState('failed');
                reject(new Error('Timed out waiting for direct WebRTC peer connection.'));
            }, timeoutMs);

            if (channel.readyState === 'open') {
                clearTimeout(timer);
                setState('connected');
                resolve(channel);
                return;
            }

            channel.onopen = () => {
                clearTimeout(timer);
                setState('connected');
                resolve(channel);
            };
            channel.onerror = () => {
                clearTimeout(timer);
                setState('failed');
                reject(new Error('WebRTC DataChannel failed.'));
            };
            channel.onclose = () => {
                clearTimeout(timer);
                if (!this.closed && this.state !== 'connected') {
                    setState('failed');
                    reject(new Error('WebRTC DataChannel closed before opening.'));
                }
            };
        });

        pc.onicecandidate = (event) => {
            if (!event.candidate || this.closed) return;
            void opts
                .sendSignal({
                    to_device_id: numericDeviceId,
                    transfer_id: opts.transferId,
                    signal_kind: 'webrtc_ice',
                    payload: { candidate: event.candidate },
                })
                .catch(() => {
                    // Best-effort trickle ICE; primary connectivity resolves via channelOpened or timeout.
                });
        };

        const offer = await pc.createOffer();
        await pc.setLocalDescription(offer);
        await opts.sendSignal({
            to_device_id: numericDeviceId,
            transfer_id: opts.transferId,
            signal_kind: 'webrtc_offer',
            payload: { sdp: offer.sdp ?? '', type: offer.type },
        });

        const pollIntervalMs = opts.pollIntervalMs ?? 400;
        const deadline = Date.now() + (opts.timeoutMs ?? 12000);
        let remoteApplied = false;

        const pollLoop = (async () => {
            while (!this.closed && this.state === 'signaling' && Date.now() < deadline) {
                const signals = await opts.pollSignals();
                for (const sig of signals) {
                    if (sig.from_device_id !== deviceId) continue;
                    if (sig.signal_kind === 'webrtc_answer' && !remoteApplied) {
                        const sdp = typeof sig.payload.sdp === 'string' ? sig.payload.sdp : '';
                        await pc.setRemoteDescription({ type: 'answer', sdp });
                        remoteApplied = true;
                    } else if (sig.signal_kind === 'webrtc_ice' && sig.payload.candidate) {
                        await pc.addIceCandidate(sig.payload.candidate as RTCIceCandidateInit);
                    }
                }
                if (this.state !== 'signaling') break;
                await sleep(pollIntervalMs);
            }
        })();

        try {
            const opened = await channelOpened;
            await pollLoop.catch(() => undefined);
            return opened;
        } catch (err) {
            this.close();
            setState('failed');
            throw err;
        }
    }
}
