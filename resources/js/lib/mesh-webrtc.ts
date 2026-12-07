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

    public getDataChannel(): DataChannelLike | null {
        return this.channel && this.channel.readyState === 'open' ? this.channel : null;
    }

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

export type ConfinedFileEntry = {
    name: string;
    relative_path: string;
    is_dir: boolean;
    size_bytes: number;
    modified_unix: number | null;
};

export type RemoteFsRequest =
    | { op: 'list_dir'; root_id: number; rel_path: string | null }
    | { op: 'stat'; root_id: number; rel_path: string }
    | { op: 'read_range'; root_id: number; rel_path: string; offset: number; len: number }
    | { op: 'delete_file'; root_id: number; rel_path: string };

export type RemoteFsResponse =
    | { kind: 'entries'; entries: ConfinedFileEntry[] }
    | { kind: 'stat'; entry: ConfinedFileEntry }
    | { kind: 'chunk'; offset: number; bytes: number[] }
    | { kind: 'deleted'; rel_path: string };

type PendingRemoteRequest = {
    resolve: (res: RemoteFsResponse) => void;
    reject: (err: Error) => void;
    timer: ReturnType<typeof setTimeout>;
};

const REMOTE_FS_CHUNK_BYTES = 64 * 1024;

/**
 * Typed RPC client over an open WebRTC `DataChannelLike` speaking the exact JSON schema of
 * `crates/roxifile-mesh-core/src/remote_fs.rs`. Requests are serialized FIFO so responses always
 * match without leaking plaintext state through the Control Plane.
 */
export class MeshRemoteFsClient {
    private queue: PendingRemoteRequest[] = [];
    private inFlight: Promise<unknown> = Promise.resolve();
    private readonly timeoutMs: number;
    private readonly channel: DataChannelLike;

    constructor(channel: DataChannelLike, timeoutMs = 15000) {
        this.channel = channel;
        this.timeoutMs = timeoutMs;
        this.channel.onmessage = (event) => {
            this.handleMessage(event.data);
        };
        this.channel.onclose = () => {
            this.failAll(new Error('WebRTC DataChannel closed.'));
        };
        this.channel.onerror = () => {
            this.failAll(new Error('WebRTC DataChannel error.'));
        };
    }

    private failAll(err: Error): void {
        while (this.queue.length > 0) {
            const item = this.queue.shift();
            if (!item) continue;
            clearTimeout(item.timer);
            item.reject(err);
        }
    }

    private handleMessage(raw: unknown): void {
        const pending = this.queue.shift();
        if (!pending) return;
        clearTimeout(pending.timer);
        try {
            const text =
                typeof raw === 'string'
                    ? raw
                    : raw instanceof ArrayBuffer
                      ? new TextDecoder().decode(raw)
                      : ArrayBuffer.isView(raw)
                        ? new TextDecoder().decode(raw)
                        : '';
            const parsed = JSON.parse(text) as Record<string, unknown>;
            if (typeof parsed.error === 'string' && parsed.error.length > 0) {
                pending.reject(new Error(parsed.error));
                return;
            }
            const candidate = (parsed.response ?? parsed.result ?? parsed) as RemoteFsResponse;
            if (!candidate || typeof candidate.kind !== 'string') {
                pending.reject(new Error('Invalid remote filesystem response.'));
                return;
            }
            pending.resolve(candidate);
        } catch (err) {
            pending.reject(err instanceof Error ? err : new Error('Failed to parse remote filesystem response.'));
        }
    }

    public request(req: RemoteFsRequest): Promise<RemoteFsResponse> {
        const run = this.inFlight.then(
            () =>
                new Promise<RemoteFsResponse>((resolve, reject) => {
                    if (this.channel.readyState !== 'open') {
                        reject(new Error('WebRTC DataChannel is not open.'));
                        return;
                    }
                    const timer = setTimeout(() => {
                        const idx = this.queue.findIndex((item) => item.timer === timer);
                        if (idx >= 0) this.queue.splice(idx, 1);
                        reject(new Error(`Remote filesystem request timed out (${req.op}).`));
                    }, this.timeoutMs);
                    this.queue.push({ resolve, reject, timer });
                    try {
                        this.channel.send(JSON.stringify(req));
                    } catch (err) {
                        const idx = this.queue.findIndex((item) => item.timer === timer);
                        if (idx >= 0) this.queue.splice(idx, 1);
                        clearTimeout(timer);
                        reject(err instanceof Error ? err : new Error('Failed to send DataChannel frame.'));
                    }
                }),
        );
        this.inFlight = run.catch(() => undefined);
        return run;
    }

    public async listDir(rootId: number, relPath: string | null): Promise<ConfinedFileEntry[]> {
        const res = await this.request({ op: 'list_dir', root_id: rootId, rel_path: relPath || null });
        if (res.kind !== 'entries') throw new Error(`Unexpected response kind: ${res.kind}`);
        return res.entries;
    }

    public async stat(rootId: number, relPath: string): Promise<ConfinedFileEntry> {
        const res = await this.request({ op: 'stat', root_id: rootId, rel_path: relPath });
        if (res.kind !== 'stat') throw new Error(`Unexpected response kind: ${res.kind}`);
        return res.entry;
    }

    public async readRange(rootId: number, relPath: string, offset: number, len: number): Promise<Uint8Array> {
        const res = await this.request({ op: 'read_range', root_id: rootId, rel_path: relPath, offset, len });
        if (res.kind !== 'chunk') throw new Error(`Unexpected response kind: ${res.kind}`);
        return Uint8Array.from(res.bytes);
    }

    public async downloadFile(
        rootId: number,
        relPath: string,
        totalBytes: number,
        onProgress?: (loaded: number, total: number) => void,
    ): Promise<Uint8Array> {
        const chunks: Uint8Array[] = [];
        let offset = 0;
        if (totalBytes === 0) {
            return new Uint8Array(0);
        }
        while (offset < totalBytes) {
            const len = Math.min(REMOTE_FS_CHUNK_BYTES, totalBytes - offset);
            const chunk = await this.readRange(rootId, relPath, offset, len);
            chunks.push(chunk);
            offset += chunk.byteLength;
            onProgress?.(offset, totalBytes);
            if (chunk.byteLength === 0) break;
        }
        const { bytes } = await reassembleVerifiedDownload(chunks);
        return bytes;
    }

    public async deleteFile(rootId: number, relPath: string): Promise<string> {
        const res = await this.request({ op: 'delete_file', root_id: rootId, rel_path: relPath });
        if (res.kind !== 'deleted') throw new Error(`Unexpected response kind: ${res.kind}`);
        return res.rel_path;
    }
}
