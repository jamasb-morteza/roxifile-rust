/**
 * Lightweight Reverb / Pusher-compatible realtime client with authenticated
 * `/broadcasting/auth` channel signing and automatic snapshot resync fallback.
 */

export interface ReverbConfig {
    appKey: string;
    host: string;
    port: number;
    scheme: 'http' | 'https';
    authEndpoint?: string;
}

export interface TransferUpdatedPayload {
    transfer_id: number;
    user_id: number;
    stage: string;
    bytes: number | null;
    revision: number;
}

export interface WorkspaceActivityCreatedPayload {
    workspace_id: number;
    activity_id: number;
    actor_user_id: number;
    action: string;
    summary: string;
}

export interface StorageNetworkUpdatedPayload {
    user_id: number;
    provider: string;
    action: string;
    resource_id: number;
}

export interface SocketLike {
    readyState: number;
    onopen: ((ev?: unknown) => void) | null;
    onmessage: ((ev: { data: string }) => void) | null;
    onerror: ((ev?: unknown) => void) | null;
    onclose: ((ev?: unknown) => void) | null;
    send(data: string): void;
    close(): void;
}

export type FetchLike = (
    input: string,
    init?: {
        method?: string;
        credentials?: RequestCredentials;
        headers?: Record<string, string>;
        body?: string;
    },
) => Promise<{ ok: boolean; status: number; json(): Promise<Record<string, unknown>> }>;

export type RealtimeMode = 'disconnected' | 'connected' | 'fallback_polling';

export interface RealtimeClientOptions {
    config: ReverbConfig | null;
    channelName: string;
    onEvent: (eventName: string, payload: unknown) => void;
    onSnapshotResync: () => Promise<void> | void;
    onModeChange?: (mode: RealtimeMode) => void;
    resyncIntervalMs?: number;
    socketFactory?: (url: string) => SocketLike;
    fetchImpl?: FetchLike;
    csrfToken?: () => string | null;
}

export function parseReverbConfig(env: Record<string, string | undefined>): ReverbConfig | null {
    const appKey = (env.VITE_REVERB_APP_KEY ?? '').trim();
    const host = (env.VITE_REVERB_HOST ?? '').trim();
    if (!appKey || !host) {
        return null;
    }
    const rawScheme = (env.VITE_REVERB_SCHEME ?? 'http').trim().toLowerCase();
    const scheme: 'http' | 'https' = rawScheme === 'https' ? 'https' : 'http';
    const rawPort = Number.parseInt((env.VITE_REVERB_PORT ?? '').trim(), 10);
    const port =
        Number.isFinite(rawPort) && rawPort > 0 && rawPort <= 65535 ? rawPort : scheme === 'https' ? 443 : 8080;
    return {
        appKey,
        host,
        port,
        scheme,
        authEndpoint: '/broadcasting/auth',
    };
}

export function readBrowserReverbConfig(): ReverbConfig | null {
    const env = (import.meta as unknown as { env?: Record<string, string | undefined> }).env ?? {};
    return parseReverbConfig(env);
}

export function readBrowserCsrfToken(): string | null {
    if (typeof document === 'undefined') {
        return null;
    }
    return document.querySelector<HTMLMetaElement>('meta[name="csrf-token"]')?.content ?? null;
}

export function buildReverbSocketUrl(config: ReverbConfig): string {
    const proto = config.scheme === 'https' ? 'wss' : 'ws';
    const defaultPort = config.scheme === 'https' ? 443 : 8080;
    const portPart = config.port === defaultPort ? '' : `:${config.port}`;
    return `${proto}://${config.host}${portPart}/app/${encodeURIComponent(config.appKey)}?protocol=7&client=roxifile-web&version=1.0`;
}

export function isNewerRevision(lastRevision: number | undefined, incomingRevision: number): boolean {
    return lastRevision === undefined || incomingRevision > lastRevision;
}

export class RealtimeSubscriptionClient {
    private readonly options: RealtimeClientOptions;
    private socket: SocketLike | null = null;
    private fallbackTimer: ReturnType<typeof setInterval> | null = null;
    private stopped = false;
    private mode: RealtimeMode = 'disconnected';
    private hasCompletedInitialSync = false;
    private readonly lastTransferRevision = new Map<number, number>();
    private readonly seenEventKeys = new Set<string>();
    private static readonly MAX_SEEN_EVENT_KEYS = 512;

    constructor(options: RealtimeClientOptions) {
        this.options = options;
    }

    public currentMode(): RealtimeMode {
        return this.mode;
    }

    public reconcileNow(): void {
        if (!this.stopped) {
            void this.options.onSnapshotResync();
        }
    }

    public start(): void {
        this.stopped = false;
        const { config } = this.options;
        if (!config) {
            this.enterFallbackResync();
            return;
        }
        const factory =
            this.options.socketFactory ??
            ((url: string) => {
                if (typeof WebSocket === 'undefined') {
                    throw new Error('WebSocket unavailable');
                }
                return new WebSocket(url) as unknown as SocketLike;
            });

        try {
            const ws = factory(buildReverbSocketUrl(config));
            this.socket = ws;
            ws.onmessage = (ev) => {
                void this.handleMessage(ev.data);
            };
            ws.onerror = () => {
                this.enterFallbackResync();
            };
            ws.onclose = () => {
                if (!this.stopped) {
                    this.enterFallbackResync();
                }
            };
        } catch {
            this.enterFallbackResync();
        }
    }

    public stop(): void {
        this.stopped = true;
        if (this.fallbackTimer !== null) {
            clearInterval(this.fallbackTimer);
            this.fallbackTimer = null;
        }
        if (this.socket) {
            try {
                this.socket.close();
            } catch {
                // Ignore close errors during teardown.
            }
            this.socket = null;
        }
        this.setMode('disconnected');
    }

    private setMode(next: RealtimeMode): void {
        if (this.mode !== next) {
            this.mode = next;
            this.options.onModeChange?.(next);
        }
    }

    private recordSeenEventKey(key: string): boolean {
        if (this.seenEventKeys.has(key)) {
            return false;
        }
        if (this.seenEventKeys.size >= RealtimeSubscriptionClient.MAX_SEEN_EVENT_KEYS) {
            const oldest = this.seenEventKeys.values().next().value;
            if (oldest !== undefined) {
                this.seenEventKeys.delete(oldest);
            }
        }
        this.seenEventKeys.add(key);
        return true;
    }

    private enterFallbackResync(): void {
        if (this.stopped) return;
        this.hasCompletedInitialSync = true;
        this.setMode('fallback_polling');
        void this.options.onSnapshotResync();
        if (this.fallbackTimer === null) {
            const interval = Math.max(2000, this.options.resyncIntervalMs ?? 15000);
            this.fallbackTimer = setInterval(() => {
                if (!this.stopped) {
                    void this.options.onSnapshotResync();
                }
            }, interval);
        }
    }

    private async handleMessage(raw: string): Promise<void> {
        let frame: { event?: string; channel?: string; data?: unknown };
        try {
            frame = JSON.parse(raw) as { event?: string; channel?: string; data?: unknown };
        } catch {
            return;
        }

        const eventName = frame.event ?? '';
        const data = typeof frame.data === 'string' ? safeJsonParse(frame.data) : frame.data;

        if (eventName === 'pusher:connection_established') {
            const socketId =
                typeof (data as { socket_id?: unknown })?.socket_id === 'string'
                    ? (data as { socket_id: string }).socket_id
                    : null;
            if (!socketId) {
                this.enterFallbackResync();
                return;
            }
            await this.subscribeChannel(socketId);
            return;
        }

        if (eventName === 'pusher_internal:subscription_succeeded') {
            if (this.fallbackTimer !== null) {
                clearInterval(this.fallbackTimer);
                this.fallbackTimer = null;
            }
            const needsCatchUp = this.hasCompletedInitialSync;
            this.hasCompletedInitialSync = true;
            this.setMode('connected');
            if (needsCatchUp) {
                void this.options.onSnapshotResync();
            }
            return;
        }

        if (eventName === 'pusher:ping') {
            this.socket?.send(JSON.stringify({ event: 'pusher:pong', data: {} }));
            return;
        }

        if (eventName.startsWith('pusher:') || eventName.startsWith('pusher_internal:')) {
            return;
        }

        if (eventName === 'TransferUpdated' && data && typeof data === 'object') {
            const payload = data as Partial<TransferUpdatedPayload>;
            if (typeof payload.transfer_id === 'number' && typeof payload.revision === 'number') {
                const prev = this.lastTransferRevision.get(payload.transfer_id);
                if (!isNewerRevision(prev, payload.revision)) {
                    return;
                }
                const sawGap = prev !== undefined && payload.revision > prev + 1;
                this.lastTransferRevision.set(payload.transfer_id, payload.revision);
                this.options.onEvent(eventName, data);
                if (sawGap) {
                    void this.options.onSnapshotResync();
                }
                return;
            }
        }

        if (eventName === 'WorkspaceActivityCreated' && data && typeof data === 'object') {
            const payload = data as Partial<WorkspaceActivityCreatedPayload>;
            if (typeof payload.activity_id === 'number' && Number.isFinite(payload.activity_id)) {
                const wsPart =
                    typeof payload.workspace_id === 'number' && Number.isFinite(payload.workspace_id)
                        ? String(payload.workspace_id)
                        : 'global';
                if (!this.recordSeenEventKey(`workspace_activity:${wsPart}:${payload.activity_id}`)) {
                    return;
                }
            }
        }

        if (data && typeof data === 'object' && 'event_id' in data) {
            const rawEventId = (data as { event_id?: unknown }).event_id;
            if (
                (typeof rawEventId === 'string' && rawEventId.length > 0) ||
                (typeof rawEventId === 'number' && Number.isFinite(rawEventId))
            ) {
                if (!this.recordSeenEventKey(`event_id:${eventName}:${String(rawEventId)}`)) {
                    return;
                }
            }
        }

        this.options.onEvent(eventName, data);
    }

    private async subscribeChannel(socketId: string): Promise<void> {
        const { channelName, config } = this.options;
        const needsAuth = channelName.startsWith('private-') || channelName.startsWith('presence-');
        if (!needsAuth) {
            this.socket?.send(
                JSON.stringify({
                    event: 'pusher:subscribe',
                    data: { channel: channelName },
                }),
            );
            return;
        }

        const fetchFn = this.options.fetchImpl ?? (globalThis.fetch as unknown as FetchLike | undefined);
        if (!fetchFn) {
            this.enterFallbackResync();
            return;
        }

        const headers: Record<string, string> = {
            'Content-Type': 'application/json',
            Accept: 'application/json',
        };
        const csrf = this.options.csrfToken?.();
        if (csrf) {
            headers['X-CSRF-TOKEN'] = csrf;
        }

        try {
            const resp = await fetchFn(config?.authEndpoint ?? '/broadcasting/auth', {
                method: 'POST',
                credentials: 'same-origin',
                headers,
                body: JSON.stringify({
                    socket_id: socketId,
                    channel_name: channelName,
                }),
            });
            if (!resp.ok) {
                this.enterFallbackResync();
                return;
            }
            const grant = await resp.json();
            const subscribeData: Record<string, unknown> = {
                channel: channelName,
                auth: grant.auth,
            };
            if (typeof grant.channel_data === 'string') {
                subscribeData.channel_data = grant.channel_data;
            }
            this.socket?.send(
                JSON.stringify({
                    event: 'pusher:subscribe',
                    data: subscribeData,
                }),
            );
        } catch {
            this.enterFallbackResync();
        }
    }
}

function safeJsonParse(raw: string): unknown {
    try {
        return JSON.parse(raw);
    } catch {
        return raw;
    }
}
