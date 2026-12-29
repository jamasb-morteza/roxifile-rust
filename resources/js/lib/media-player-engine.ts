import { Sha256 } from './offlineSha256.ts';
import { type OfflineStorageDriver, validateOwnerId } from './offline-storage-arch.ts';
import { type RepeatMode } from '../components/music/player-state.ts';

export const visualizerModes = ['wave', 'pulse', 'bars', 'mirror', 'dots', 'off'] as const;
export type VisualizerMode = (typeof visualizerModes)[number];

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

export type ResumableTrackSnapshot = {
    id: string;
    title: string;
    artist: string;
    album?: string;
    duration?: number | null;
    source: string;
    artwork?: string;
    playlistId?: string | null;
};

export type PlaybackResumeSnapshot = {
    ownerKey: string;
    trackId: string;
    positionSeconds: number;
    volume: number;
    repeat: RepeatMode;
    shuffle: boolean;
    crossfadeSeconds: number;
    updatedAtMs: number;
    track?: ResumableTrackSnapshot;
    tabId?: string;
    isPlaying?: boolean;
};

const SAFE_MEDIA_SOURCE_RE = /^\/(?:files\/\d+\/preview|telegram\/documents\/\d+\/stream)$/;

function parseResumableTrack(raw: unknown): ResumableTrackSnapshot | undefined {
    if (!raw || typeof raw !== 'object') return undefined;
    const item = raw as Record<string, unknown>;
    if (
        typeof item.id !== 'string' ||
        !item.id.trim() ||
        typeof item.title !== 'string' ||
        !item.title.trim() ||
        typeof item.artist !== 'string' ||
        typeof item.source !== 'string' ||
        !SAFE_MEDIA_SOURCE_RE.test(item.source)
    ) {
        return undefined;
    }
    const artwork =
        typeof item.artwork === 'string' && SAFE_MEDIA_SOURCE_RE.test(item.artwork) ? item.artwork : undefined;
    const duration =
        typeof item.duration === 'number' && Number.isFinite(item.duration) && item.duration >= 0
            ? item.duration
            : null;
    const playlistId =
        typeof item.playlistId === 'string' && /^\d+$/.test(item.playlistId) ? item.playlistId : undefined;
    return {
        id: item.id,
        title: item.title,
        artist: item.artist,
        album: typeof item.album === 'string' ? item.album : '',
        duration,
        source: item.source,
        ...(artwork ? { artwork } : {}),
        ...(playlistId ? { playlistId } : {}),
    };
}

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
    artist?: string;
    album?: string;
    durationSeconds?: number;
    sourceUrl?: string;
    artwork?: string;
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
    artist?: string;
    album?: string;
    durationSeconds?: number;
    sourceUrl?: string;
    artwork?: string;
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
        const track = parseResumableTrack(parsed.track);
        const tabId =
            typeof parsed.tabId === 'string' && parsed.tabId.trim() && parsed.tabId.length <= 64
                ? parsed.tabId
                : undefined;
        const isPlaying = typeof parsed.isPlaying === 'boolean' ? parsed.isPlaying : undefined;
        return {
            ownerKey,
            trackId: parsed.trackId,
            positionSeconds: parsed.positionSeconds,
            volume,
            repeat,
            shuffle: Boolean(parsed.shuffle),
            crossfadeSeconds,
            updatedAtMs: typeof parsed.updatedAtMs === 'number' ? parsed.updatedAtMs : 0,
            ...(track ? { track } : {}),
            ...(tabId ? { tabId } : {}),
            ...(isPlaying !== undefined ? { isPlaying } : {}),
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

function normalizeDocumentTitlePart(value: string | undefined | null): string {
    return (value ?? '').replace(/[\t\n\f\r ]+/g, ' ').trim();
}

export function isPlaybackFormattedTitle(title: string): boolean {
    return /^(?:▶|❚❚)\s/.test(normalizeDocumentTitlePart(title));
}

export function formatPlaybackDocumentTitle(
    baseTitle: string,
    track: { title: string; artist?: string } | null,
    playing: boolean,
): string {
    const base = normalizeDocumentTitlePart(baseTitle);
    if (!track) return base;
    const title = normalizeDocumentTitlePart(track.title);
    if (!title) return base;
    const artist = normalizeDocumentTitlePart(track.artist);
    const prefix = playing ? '▶ ' : '❚❚ ';
    const label = artist ? `${title} — ${artist}` : title;
    return base ? `${prefix}${label} · ${base}` : `${prefix}${label}`;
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
            parsed.mode && visualizerModes.includes(parsed.mode) ? parsed.mode : DEFAULT_VISUALIZER_PREFERENCES.mode;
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

// Reuse the caller's samples during live rendering. Values are normalized to [0, 1],
// with 0.5 as the centre of the signed waveform.
export function sampleVisualizerFrame(
    mode: VisualizerMode,
    timeDomain: Uint8Array,
    frequency: Uint8Array,
    targetPoints: number,
    samples: number[] = [],
): number[] {
    const points =
        mode === 'off' || !Number.isFinite(targetPoints) ? 0 : Math.max(0, Math.min(256, Math.floor(targetPoints)));
    samples.length = points;
    for (let i = 0; i < points; i++) {
        if (mode === 'bars' || mode === 'mirror') {
            // Logarithmic bins give bass and midrange space in a short strip.
            const at = mode === 'mirror' ? Math.abs(((i + 0.5) * 2) / points - 1) : i / points;
            const bin = Math.floor(Math.pow(frequency.length, at) - 1);
            samples[i] = (frequency[bin] ?? 0) / 255;
            continue;
        }
        const start = Math.floor((i * timeDomain.length) / points);
        const end = Math.max(start + 1, Math.floor(((i + 1) * timeDomain.length) / points));
        let sum = 0;
        for (let j = start; j < end; j++) {
            const amplitude = ((timeDomain[j] ?? 128) - 128) / 128;
            sum += mode === 'wave' ? amplitude : amplitude * amplitude;
        }
        const mean = sum / (end - start);
        samples[i] = mode === 'wave' ? (1 + Math.tanh(3.4 * mean)) / 2 : Math.min(1, Math.sqrt(mean) * 1.85);
    }
    return samples;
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
            ...(input.artist !== undefined ? { artist: input.artist } : {}),
            ...(input.album !== undefined ? { album: input.album } : {}),
            ...(input.durationSeconds !== undefined ? { durationSeconds: input.durationSeconds } : {}),
            ...(input.sourceUrl !== undefined ? { sourceUrl: input.sourceUrl } : {}),
            ...(input.artwork !== undefined ? { artwork: input.artwork } : {}),
        };
        await this.driver.write(this.owner, metaPath, new TextEncoder().encode(JSON.stringify(record)));
        return record;
    }

    async mergePlaylistIds(trackId: string, playlistIds: readonly string[]): Promise<OfflineTrackRecord | null> {
        let metaBytes: Uint8Array;
        try {
            metaBytes = await this.driver.read(this.owner, trackMetaPath(trackId));
        } catch {
            return null;
        }
        const record = JSON.parse(new TextDecoder().decode(metaBytes)) as OfflineTrackRecord;
        const merged = [...new Set([...(record.playlistIds ?? []), ...playlistIds])];
        if (merged.length === (record.playlistIds?.length ?? 0)) {
            return record;
        }
        const updated: OfflineTrackRecord = { ...record, playlistIds: merged };
        await this.driver.write(this.owner, trackMetaPath(trackId), new TextEncoder().encode(JSON.stringify(updated)));
        return updated;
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

export type LrcLine = {
    timeSeconds: number;
    text: string;
};

const LRC_TIMESTAMP_RE = /\[(\d{1,2}):(\d{2})(?:\.(\d{1,3}))?\]/g;

export function parseLrcLyrics(raw: string): LrcLine[] {
    if (!raw || !raw.trim()) return [];
    const out: LrcLine[] = [];
    for (const line of raw.split(/\r?\n/)) {
        const matches = [...line.matchAll(LRC_TIMESTAMP_RE)];
        if (matches.length === 0) continue;
        const text = line.replace(LRC_TIMESTAMP_RE, '').trim();
        if (!text) continue;
        for (const match of matches) {
            const mins = Number(match[1]);
            const secs = Number(match[2]);
            const fracRaw = match[3] ?? '0';
            const frac = Number(fracRaw) / Math.pow(10, fracRaw.length);
            if (!Number.isFinite(mins) || !Number.isFinite(secs) || secs >= 60) continue;
            out.push({ timeSeconds: mins * 60 + secs + frac, text });
        }
    }
    return out.sort((a, b) => a.timeSeconds - b.timeSeconds);
}

export function activeLrcLineIndex(lines: readonly LrcLine[], positionSeconds: number): number {
    if (!lines.length || !Number.isFinite(positionSeconds)) return -1;
    let active = -1;
    for (let i = 0; i < lines.length; i++) {
        if (lines[i].timeSeconds <= positionSeconds + 0.15) active = i;
        else break;
    }
    return active;
}

export const PLAYBACK_SPEEDS = [0.75, 1, 1.25, 1.5, 2] as const;
export const SLEEP_TIMER_OPTIONS = [0, 15, 30, 45, 60] as const;

export const equalizerPresetIds = ['flat', 'bass_boost', 'vocal', 'warm', 'acoustic', 'electronic'] as const;
export type EqualizerPresetId = (typeof equalizerPresetIds)[number];

export const EQUALIZER_BAND_FREQUENCIES = [60, 230, 910, 3600, 14000] as const;

export const EQUALIZER_PRESETS: Record<
    EqualizerPresetId,
    { labelEn: string; labelFa: string; gains: readonly [number, number, number, number, number] }
> = {
    flat: { labelEn: 'Flat', labelFa: 'متعادل', gains: [0, 0, 0, 0, 0] },
    bass_boost: { labelEn: 'Bass Boost', labelFa: 'باس قوی', gains: [6, 3.5, 0, 1, 2] },
    vocal: { labelEn: 'Vocal', labelFa: 'تمرکز صدا', gains: [-2, 1, 4.5, 3.5, -1] },
    warm: { labelEn: 'Warm', labelFa: 'گرم و نرم', gains: [3, 2, 0.5, -1.5, -2] },
    acoustic: { labelEn: 'Acoustic', labelFa: 'آکوستیک', gains: [2.5, 1.5, 1, 2.5, 3] },
    electronic: { labelEn: 'Electronic', labelFa: 'الکترونیک', gains: [5, 2, -1, 2.5, 4.5] },
};

function eqStorageKey(ownerKey: string): string {
    return `roxifile.music.eq.${ownerKey}`;
}

export function loadEqualizerPreset(storage: KeyValueStorage, ownerKey: string): EqualizerPresetId {
    const raw = storage.getItem(eqStorageKey(ownerKey));
    return raw && (equalizerPresetIds as readonly string[]).includes(raw) ? (raw as EqualizerPresetId) : 'flat';
}

export function saveEqualizerPreset(storage: KeyValueStorage, ownerKey: string, preset: EqualizerPresetId): void {
    storage.setItem(eqStorageKey(ownerKey), preset);
}

const AMBIENT_PALETTES = [
    { from: '#247384', via: '#a3cad7', accent: '#123e55' },
    { from: '#da7650', via: '#fec8a4', accent: '#86393f' },
    { from: '#7164b7', via: '#b8b6ec', accent: '#393669' },
    { from: '#3d937e', via: '#a2d6be', accent: '#194e51' },
    { from: '#ba5479', via: '#edafc5', accent: '#693359' },
    { from: '#c78639', via: '#f5d590', accent: '#764932' },
    { from: '#5277c2', via: '#adc9f8', accent: '#2c4277' },
] as const;

// Matches Artwork.tsx record sleeve hues so ambient stage backdrops harmonize with covers.
export function ambientArtworkPalette(seed: string): { from: string; via: string; accent: string } {
    let variant = 0;
    for (const letter of seed || 'roxifile') variant = (variant * 31 + letter.charCodeAt(0)) >>> 0;
    return AMBIENT_PALETTES[variant % AMBIENT_PALETTES.length];
}
