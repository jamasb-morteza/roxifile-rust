import { Sha256 } from './offlineSha256.ts';
import { type OfflineStorageDriver, validateOwnerId } from './offline-storage-arch.ts';
import { type RepeatMode } from '../components/music/player-state.ts';

export type VisualizerMode = 'wave' | 'bars' | 'mirror' | 'off';

export type VisualizerPreferences = {
    mode: VisualizerMode;
    fftSize: 512 | 1024 | 2048;
    smoothing: number;
    reducedMotionFallback: boolean;
};

export const DEFAULT_VISUALIZER_PREFERENCES: VisualizerPreferences = {
    mode: 'wave',
    fftSize: 1024,
    smoothing: 0.75,
    reducedMotionFallback: true,
};

export interface KeyValueStorage {
    getItem(key: string): string | null;
    setItem(key: string, value: string): void;
    removeItem(key: string): void;
}

export type PlaybackResumeSnapshot = {
    ownerKey: string;
    trackId: string;
    positionSeconds: number;
    volume: number;
    repeat: RepeatMode;
    shuffle: boolean;
    crossfadeSeconds: number;
    updatedAtMs: number;
};

export type PlayerKeyboardAction = 'toggle' | 'seek-back' | 'seek-forward' | 'prev' | 'next' | 'mute' | 'focus-current';

export type KeyboardEventLike = {
    key: string;
    shiftKey?: boolean;
    ctrlKey?: boolean;
    metaKey?: boolean;
    altKey?: boolean;
    target?: {
        tagName?: string;
        isContentEditable?: boolean;
    } | null;
};

export type MediaSessionTrackMetadata = {
    title: string;
    artist?: string;
    album?: string;
    artworkUrl?: string;
};

export type MediaSessionLike = {
    metadata: unknown;
    playbackState?: 'none' | 'paused' | 'playing';
    setActionHandler?: (
        action: 'play' | 'pause' | 'previoustrack' | 'nexttrack' | 'seekto',
        handler: ((details?: { seekTime?: number }) => void) | null,
    ) => void;
};

export type MediaSessionHandlers = {
    onPlay?: () => void;
    onPause?: () => void;
    onPrevious?: () => void;
    onNext?: () => void;
    onSeekTo?: (seconds: number) => void;
};

export type OfflineTrackInput = {
    trackId: string;
    title: string;
    sourceKind: 'storage' | 'chat';
    playlistIds?: string[];
    expectedSha256: string;
    expectedSize: number;
    mimeType: string;
};

export type OfflineTrackRecord = {
    trackId: string;
    title: string;
    sourceKind: 'storage' | 'chat';
    playlistIds: string[];
    expectedSha256: string;
    sizeBytes: number;
    mimeType: string;
    cachedAtMs: number;
};

export type OfflineTrackProgress = {
    trackId: string;
    receivedBytes: number;
    totalBytes: number;
    percent: number;
};

export type OfflinePlaylistResolution = {
    playlistId: string;
    availableTrackIds: string[];
    missingTrackIds: string[];
    records: OfflineTrackRecord[];
};

const RESUME_KEY_PREFIX = 'roxifile.media-resume.v1:';
const VISUALIZER_KEY_PREFIX = 'roxifile.visualizer-prefs.v1:';

function clamp01(value: number): number {
    if (!Number.isFinite(value)) return 0;
    return Math.max(0, Math.min(1, value));
}

function safeOwnerKey(ownerKey: string): string {
    const trimmed = ownerKey.trim();
    if (!trimmed || !/^[A-Za-z0-9_.:-]{1,128}$/.test(trimmed)) {
        throw new Error('Invalid owner key.');
    }
    return trimmed;
}

export function resumeStorageKey(ownerKey: string): string {
    return RESUME_KEY_PREFIX + safeOwnerKey(ownerKey);
}

export function visualizerStorageKey(ownerKey: string): string {
    return VISUALIZER_KEY_PREFIX + safeOwnerKey(ownerKey);
}

export function loadPlaybackResume(storage: KeyValueStorage, ownerKey: string): PlaybackResumeSnapshot | null {
    const key = resumeStorageKey(ownerKey);
    const raw = storage.getItem(key);
    if (!raw) return null;
    try {
        const parsed = JSON.parse(raw) as Partial<PlaybackResumeSnapshot>;
        if (
            parsed.ownerKey !== ownerKey ||
            typeof parsed.trackId !== 'string' ||
            !parsed.trackId ||
            typeof parsed.positionSeconds !== 'number' ||
            !Number.isFinite(parsed.positionSeconds) ||
            parsed.positionSeconds < 0
        ) {
            return null;
        }
        const repeat: RepeatMode = parsed.repeat === 'one' || parsed.repeat === 'all' ? parsed.repeat : 'off';
        const volume = typeof parsed.volume === 'number' ? clamp01(parsed.volume) : 0.7;
        const crossfadeSeconds =
            typeof parsed.crossfadeSeconds === 'number' && Number.isFinite(parsed.crossfadeSeconds)
                ? Math.max(0, Math.min(12, parsed.crossfadeSeconds))
                : 0;
        return {
            ownerKey,
            trackId: parsed.trackId,
            positionSeconds: parsed.positionSeconds,
            volume,
            repeat,
            shuffle: Boolean(parsed.shuffle),
            crossfadeSeconds,
            updatedAtMs: typeof parsed.updatedAtMs === 'number' ? parsed.updatedAtMs : 0,
        };
    } catch {
        return null;
    }
}

export function savePlaybackResume(storage: KeyValueStorage, snapshot: PlaybackResumeSnapshot): void {
    const ownerKey = safeOwnerKey(snapshot.ownerKey);
    const normalized: PlaybackResumeSnapshot = {
        ...snapshot,
        ownerKey,
        positionSeconds: Number.isFinite(snapshot.positionSeconds) ? Math.max(0, snapshot.positionSeconds) : 0,
        volume: clamp01(snapshot.volume),
        crossfadeSeconds: Number.isFinite(snapshot.crossfadeSeconds)
            ? Math.max(0, Math.min(12, snapshot.crossfadeSeconds))
            : 0,
    };
    storage.setItem(resumeStorageKey(ownerKey), JSON.stringify(normalized));
}

export function clearPlaybackResume(storage: KeyValueStorage, ownerKey: string): void {
    storage.removeItem(resumeStorageKey(ownerKey));
}

export function parsePlaybackSyncEvent(
    eventKey: string | null,
    newValue: string | null,
    ownerKey: string,
): PlaybackResumeSnapshot | null {
    if (!eventKey || eventKey !== resumeStorageKey(ownerKey) || !newValue) return null;
    const tempMap = {
        getItem: (k: string) => (k === eventKey ? newValue : null),
        setItem: () => {},
        removeItem: () => {},
    };
    return loadPlaybackResume(tempMap, ownerKey);
}

/** Equal-power crossfade gain curve preserving perceived loudness between overlapping tracks. */
export function computeCrossfadeGains(
    elapsedSeconds: number,
    durationSeconds: number,
): { outgoing: number; incoming: number } {
    if (!Number.isFinite(durationSeconds) || durationSeconds <= 0) {
        return { outgoing: 0, incoming: 1 };
    }
    const t = clamp01(elapsedSeconds / durationSeconds);
    const angle = (t * Math.PI) / 2;
    return {
        outgoing: Math.cos(angle),
        incoming: Math.sin(angle),
    };
}

export function resolvePlayerKeyboardAction(event: KeyboardEventLike): PlayerKeyboardAction | null {
    if (event.ctrlKey || event.metaKey || event.altKey) return null;
    const tag = event.target?.tagName?.toUpperCase() ?? '';
    if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT' || event.target?.isContentEditable) {
        return null;
    }
    switch (event.key) {
        case ' ':
            return 'toggle';
        case 'ArrowLeft':
            return event.shiftKey ? 'prev' : 'seek-back';
        case 'ArrowRight':
            return event.shiftKey ? 'next' : 'seek-forward';
        case 'j':
        case 'J':
            return 'prev';
        case 'k':
        case 'K':
            return 'next';
        case 'm':
        case 'M':
            return 'mute';
        case 'f':
        case 'F':
            return 'focus-current';
        default:
            return null;
    }
}

export function syncMediaSession(
    mediaSession: MediaSessionLike | null | undefined,
    track: MediaSessionTrackMetadata | null,
    playing: boolean,
    handlers: MediaSessionHandlers = {},
): boolean {
    if (!mediaSession) return false;
    if (!track) {
        mediaSession.metadata = null;
        mediaSession.playbackState = 'none';
        return true;
    }
    const metaPayload = {
        title: track.title,
        artist: track.artist ?? '',
        album: track.album ?? '',
        artwork: track.artworkUrl ? [{ src: track.artworkUrl, sizes: '256x256', type: 'image/png' }] : [],
    };
    mediaSession.metadata = typeof MediaMetadata === 'function' ? new MediaMetadata(metaPayload) : metaPayload;
    mediaSession.playbackState = playing ? 'playing' : 'paused';

    if (typeof mediaSession.setActionHandler === 'function') {
        mediaSession.setActionHandler('play', handlers.onPlay ? () => handlers.onPlay?.() : null);
        mediaSession.setActionHandler('pause', handlers.onPause ? () => handlers.onPause?.() : null);
        mediaSession.setActionHandler('previoustrack', handlers.onPrevious ? () => handlers.onPrevious?.() : null);
        mediaSession.setActionHandler('nexttrack', handlers.onNext ? () => handlers.onNext?.() : null);
        mediaSession.setActionHandler(
            'seekto',
            handlers.onSeekTo
                ? (details) => {
                      if (typeof details?.seekTime === 'number' && Number.isFinite(details.seekTime)) {
                          handlers.onSeekTo?.(details.seekTime);
                      }
                  }
                : null,
        );
    }
    return true;
}

export function formatPlaybackDocumentTitle(
    baseTitle: string,
    track: { title: string; artist?: string } | null,
    playing: boolean,
): string {
    if (!track) return baseTitle;
    const prefix = playing ? '▶ ' : '❚❚ ';
    const artist = track.artist?.trim() ? ` — ${track.artist.trim()}` : '';
    return `${prefix}${track.title}${artist} · ${baseTitle}`;
}

export function buildPlaybackFaviconDataUrl(playing: boolean): string {
    const icon = playing
        ? '<polygon points="6,4 13,8 6,12" fill="#0ea5e9"/>'
        : '<rect x="5" y="4" width="2" height="8" fill="#64748b"/><rect x="9" y="4" width="2" height="8" fill="#64748b"/>';
    const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><rect width="16" height="16" rx="4" fill="#0f172a"/>${icon}</svg>`;
    return `data:image/svg+xml;utf8,${encodeURIComponent(svg)}`;
}

export function loadVisualizerPreferences(storage: KeyValueStorage, ownerKey: string): VisualizerPreferences {
    const raw = storage.getItem(visualizerStorageKey(ownerKey));
    if (!raw) return { ...DEFAULT_VISUALIZER_PREFERENCES };
    try {
        const parsed = JSON.parse(raw) as Partial<VisualizerPreferences>;
        const mode: VisualizerMode =
            parsed.mode === 'wave' || parsed.mode === 'bars' || parsed.mode === 'mirror' || parsed.mode === 'off'
                ? parsed.mode
                : DEFAULT_VISUALIZER_PREFERENCES.mode;
        const fftSize: 512 | 1024 | 2048 =
            parsed.fftSize === 512 || parsed.fftSize === 1024 || parsed.fftSize === 2048
                ? parsed.fftSize
                : DEFAULT_VISUALIZER_PREFERENCES.fftSize;
        const smoothing =
            typeof parsed.smoothing === 'number' && Number.isFinite(parsed.smoothing)
                ? Math.max(0.1, Math.min(0.95, parsed.smoothing))
                : DEFAULT_VISUALIZER_PREFERENCES.smoothing;
        return {
            mode,
            fftSize,
            smoothing,
            reducedMotionFallback:
                typeof parsed.reducedMotionFallback === 'boolean'
                    ? parsed.reducedMotionFallback
                    : DEFAULT_VISUALIZER_PREFERENCES.reducedMotionFallback,
        };
    } catch {
        return { ...DEFAULT_VISUALIZER_PREFERENCES };
    }
}

export function saveVisualizerPreferences(
    storage: KeyValueStorage,
    ownerKey: string,
    prefs: VisualizerPreferences,
): void {
    storage.setItem(visualizerStorageKey(ownerKey), JSON.stringify(prefs));
}

export function sampleVisualizerFrame(
    mode: VisualizerMode,
    timeDomain: Uint8Array,
    frequency: Uint8Array,
    targetPoints: number,
): number[] {
    if (mode === 'off' || targetPoints <= 0) return [];
    const points = Math.max(1, Math.min(256, Math.floor(targetPoints)));
    const source = mode === 'wave' ? timeDomain : frequency;
    if (source.length === 0) {
        return Array.from({ length: points }, () => (mode === 'wave' ? 0.5 : 0));
    }

    return Array.from({ length: points }, (_, i) => {
        const start = Math.floor((i * source.length) / points);
        const end = Math.max(start + 1, Math.floor(((i + 1) * source.length) / points));
        let sum = 0;
        for (let j = start; j < end; j++) {
            sum += source[j] ?? 0;
        }
        const avg = sum / ((end - start) * 255);
        return clamp01(avg);
    });
}

function normalizeSha256Hex(raw: string): string {
    const clean = raw.trim().toLowerCase();
    if (!/^[0-9a-f]{64}$/.test(clean)) {
        throw new Error('Invalid expected SHA-256 hex digest.');
    }
    return clean;
}

function trackBlobPath(trackId: string): string {
    const safe = trackId.trim();
    if (!/^[A-Za-z0-9_-]{1,64}$/.test(safe)) {
        throw new Error('Invalid track identifier.');
    }
    return `music-${safe}.bin`;
}

function trackMetaPath(trackId: string): string {
    const safe = trackId.trim();
    if (!/^[A-Za-z0-9_-]{1,64}$/.test(safe)) {
        throw new Error('Invalid track identifier.');
    }
    return `music-${safe}.meta.json`;
}

export class OfflineMusicStore {
    private readonly driver: OfflineStorageDriver;
    private readonly owner: string;

    constructor(driver: OfflineStorageDriver, ownerKey: string) {
        if (!driver.available()) {
            throw new Error(`Offline driver ${driver.id} is unavailable.`);
        }
        this.driver = driver;
        this.owner = validateOwnerId(ownerKey);
    }

    async downloadTrack(
        input: OfflineTrackInput,
        chunks: AsyncIterable<Uint8Array> | Iterable<Uint8Array>,
        onProgress?: (progress: OfflineTrackProgress) => void,
    ): Promise<OfflineTrackRecord> {
        const expectedSha256 = normalizeSha256Hex(input.expectedSha256);
        const expectedSize = Math.max(0, Math.floor(input.expectedSize));
        const blobPath = trackBlobPath(input.trackId);
        const metaPath = trackMetaPath(input.trackId);

        const hash = new Sha256();
        const collected: Uint8Array[] = [];
        let receivedBytes = 0;

        for await (const chunk of chunks) {
            receivedBytes += chunk.byteLength;
            if (receivedBytes > expectedSize && expectedSize > 0) {
                throw new Error('Downloaded track exceeded declared byte length.');
            }
            hash.update(chunk);
            collected.push(chunk);
            onProgress?.({
                trackId: input.trackId,
                receivedBytes,
                totalBytes: expectedSize,
                percent: expectedSize > 0 ? Math.min(100, Math.round((receivedBytes * 100) / expectedSize)) : 100,
            });
        }

        if (receivedBytes !== expectedSize) {
            throw new Error(`Track size mismatch: expected ${expectedSize}, got ${receivedBytes}.`);
        }

        const digest = hash.finish();
        if (digest !== expectedSha256) {
            throw new Error('Track SHA-256 verification failed.');
        }

        const merged = new Uint8Array(receivedBytes);
        let offset = 0;
        for (const chunk of collected) {
            merged.set(chunk, offset);
            offset += chunk.byteLength;
        }

        await this.driver.write(this.owner, blobPath, merged);
        const record: OfflineTrackRecord = {
            trackId: input.trackId,
            title: input.title,
            sourceKind: input.sourceKind,
            playlistIds: [...new Set(input.playlistIds ?? [])],
            expectedSha256,
            sizeBytes: receivedBytes,
            mimeType: input.mimeType,
            cachedAtMs: Date.now(),
        };
        await this.driver.write(this.owner, metaPath, new TextEncoder().encode(JSON.stringify(record)));
        return record;
    }

    async listCachedTracks(): Promise<OfflineTrackRecord[]> {
        const entries = await this.driver.list(this.owner);
        const records: OfflineTrackRecord[] = [];
        for (const entry of entries) {
            if (!entry.startsWith('music-') || !entry.endsWith('.meta.json')) continue;
            try {
                const bytes = await this.driver.read(this.owner, entry);
                const parsed = JSON.parse(new TextDecoder().decode(bytes)) as OfflineTrackRecord;
                if (typeof parsed.trackId === 'string' && typeof parsed.expectedSha256 === 'string') {
                    records.push(parsed);
                }
            } catch {
                // Corrupt metadata entries are excluded from playable offline tracks.
            }
        }
        return records.sort((a, b) => a.trackId.localeCompare(b.trackId));
    }

    async readVerifiedTrack(trackId: string): Promise<{ bytes: Uint8Array; record: OfflineTrackRecord }> {
        const metaBytes = await this.driver.read(this.owner, trackMetaPath(trackId));
        const record = JSON.parse(new TextDecoder().decode(metaBytes)) as OfflineTrackRecord;
        const bytes = await this.driver.read(this.owner, trackBlobPath(trackId));
        if (bytes.byteLength !== record.sizeBytes) {
            throw new Error('Cached audio file size mismatch.');
        }
        const hash = new Sha256();
        hash.update(bytes);
        if (hash.finish() !== record.expectedSha256) {
            throw new Error('Cached audio file SHA-256 verification failed.');
        }
        return { bytes, record };
    }

    async resolveOfflinePlaylist(
        playlistId: string,
        orderedTrackIds: readonly string[],
    ): Promise<OfflinePlaylistResolution> {
        const cached = await this.listCachedTracks();
        const byId = new Map(cached.map((r) => [r.trackId, r]));
        const availableTrackIds: string[] = [];
        const missingTrackIds: string[] = [];
        const records: OfflineTrackRecord[] = [];

        for (const tid of orderedTrackIds) {
            const rec = byId.get(tid);
            if (rec) {
                availableTrackIds.push(tid);
                records.push(rec);
            } else {
                missingTrackIds.push(tid);
            }
        }
        return { playlistId, availableTrackIds, missingTrackIds, records };
    }

    async evictTrack(trackId: string): Promise<void> {
        await this.driver.remove(this.owner, trackBlobPath(trackId));
        await this.driver.remove(this.owner, trackMetaPath(trackId));
    }

    async summarizeStorage(): Promise<{
        totalTracks: number;
        totalBytes: number;
        storageTracks: number;
        chatTracks: number;
    }> {
        const records = await this.listCachedTracks();
        let totalBytes = 0;
        let storageTracks = 0;
        let chatTracks = 0;
        for (const r of records) {
            totalBytes += r.sizeBytes;
            if (r.sourceKind === 'chat') chatTracks++;
            else storageTracks++;
        }
        return {
            totalTracks: records.length,
            totalBytes,
            storageTracks,
            chatTracks,
        };
    }
}
