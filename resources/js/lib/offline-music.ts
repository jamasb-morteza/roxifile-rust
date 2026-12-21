import { json, mutate, type DownloadStatus, type Locale } from './catalog-ui.ts';
import { OfflineMusicStore, type OfflineTrackProgress, type OfflineTrackRecord } from './media-player-engine.ts';
import {
    OfflineActionError,
    classifyOfflineError,
    getConfiguredOfflineBudget,
    isOfflineSupported,
    resolveEffectiveOfflineDriver,
} from './offline-files.ts';
import { supported as opfsSupported } from './offline-pins.ts';
import { Sha256 } from './offlineSha256.ts';
import {
    createIndexedDbDriver,
    validateOwnerId,
    validateStoredPath,
    type OfflineStorageDriver,
} from './offline-storage-arch.ts';

export const OFFLINE_MUSIC_CHANGED_EVENT = 'roxifile:offline-music-changed';
export const OFFLINE_MUSIC_ROOT = 'roxifile-offline-music-v1';
export const MUSIC_TRACK_MAX_BYTES = 64 * 1024 * 1024;
export const MUSIC_OFFLINE_BUDGET = 256 * 1024 * 1024;

const AUTO_PREPARE_POLL_MS = 1500;
const AUTO_PREPARE_MAX_POLLS = 40;

export type OfflineTrackSource = {
    id: string;
    title: string;
    artist?: string;
    album?: string;
    duration_seconds?: number;
    size_bytes?: number;
    mime_type?: string;
    source_kind?: string;
    file_id: string | null;
    telegram_document_id: string | null;
    cover_file_id?: string | null;
};

export type PlaylistDownloadProgress = {
    completed: number;
    total: number;
    currentTrackTitle: string;
    currentPercent: number;
};

type IterableDirectory = FileSystemDirectoryHandle & {
    values(): AsyncIterableIterator<FileSystemHandle>;
};

const isNotFound = (err: unknown) => err instanceof DOMException && err.name === 'NotFoundError';

function toExactBytes(bytes: Uint8Array): Uint8Array<ArrayBuffer> {
    const copy = new Uint8Array(bytes.byteLength);
    copy.set(bytes);
    return copy;
}

function emitMusicChanged() {
    if (typeof window !== 'undefined') {
        window.dispatchEvent(new Event(OFFLINE_MUSIC_CHANGED_EVENT));
    }
}

export function createOpfsMusicDriver(rootName = OFFLINE_MUSIC_ROOT): OfflineStorageDriver {
    const openOwnerDir = async (owner: string, create: boolean): Promise<IterableDirectory> => {
        const cleanOwner = validateOwnerId(owner);
        const root = await navigator.storage.getDirectory();
        const bucket = await root.getDirectoryHandle(rootName, { create });
        return (await bucket.getDirectoryHandle(`owner-${cleanOwner}`, { create })) as IterableDirectory;
    };

    return {
        id: 'opfs',
        available: () => opfsSupported(),
        async read(owner, path) {
            const dir = await openOwnerDir(owner, false);
            const handle = await dir.getFileHandle(validateStoredPath(path));
            const file = await handle.getFile();
            return new Uint8Array(await file.arrayBuffer());
        },
        async write(owner, path, bytes) {
            const dir = await openOwnerDir(owner, true);
            const handle = await dir.getFileHandle(validateStoredPath(path), { create: true });
            const writable = await handle.createWritable();
            try {
                await writable.write(toExactBytes(bytes));
                await writable.close();
            } catch (err) {
                await writable.abort().catch(() => {});
                throw err;
            }
        },
        async list(owner) {
            try {
                const dir = await openOwnerDir(owner, false);
                const names: string[] = [];
                for await (const entry of dir.values()) {
                    if (entry.kind === 'file') names.push(entry.name);
                }
                return names.sort();
            } catch (err) {
                if (isNotFound(err)) return [];
                throw err;
            }
        },
        async remove(owner, path) {
            try {
                const dir = await openOwnerDir(owner, false);
                await dir.removeEntry(validateStoredPath(path));
            } catch (err) {
                if (!isNotFound(err)) throw err;
            }
        },
        async clear(owner) {
            const cleanOwner = validateOwnerId(owner);
            try {
                const root = await navigator.storage.getDirectory();
                const bucket = await root.getDirectoryHandle(rootName, { create: false });
                await bucket.removeEntry(`owner-${cleanOwner}`, { recursive: true });
            } catch (err) {
                if (!isNotFound(err)) throw err;
            }
        },
    };
}

export function getMusicOfflineDriver(options?: { driver?: OfflineStorageDriver }): OfflineStorageDriver | null {
    if (options?.driver) return options.driver.available() ? options.driver : null;
    const preferred = resolveEffectiveOfflineDriver();
    if (preferred === 'opfs' && opfsSupported()) return createOpfsMusicDriver();
    const idb = createIndexedDbDriver(OFFLINE_MUSIC_ROOT);
    if (preferred === 'indexeddb' && idb.available()) return idb;
    if (opfsSupported()) return createOpfsMusicDriver();
    if (idb.available()) return idb;
    return null;
}

function candidateMusicDrivers(options?: { driver?: OfflineStorageDriver }): OfflineStorageDriver[] {
    if (options?.driver) return options.driver.available() ? [options.driver] : [];
    const list: OfflineStorageDriver[] = [];
    const primary = getMusicOfflineDriver();
    if (primary) list.push(primary);
    const opfs = createOpfsMusicDriver();
    if (opfs.available() && !list.some((d) => d.id === opfs.id)) list.push(opfs);
    const idb = createIndexedDbDriver(OFFLINE_MUSIC_ROOT);
    if (idb.available() && !list.some((d) => d.id === idb.id)) list.push(idb);
    return list;
}

export function isOfflineMusicSupported(): boolean {
    return isOfflineSupported();
}

export function musicSourceUrl(track: Pick<OfflineTrackSource, 'file_id' | 'telegram_document_id'>): string | null {
    if (track.file_id) return `/files/${track.file_id}/preview`;
    if (track.telegram_document_id) return `/telegram/documents/${track.telegram_document_id}/stream`;
    return null;
}

async function waitDelay(ms: number, signal?: AbortSignal): Promise<void> {
    if (signal?.aborted) throw new OfflineActionError('cancelled', 'Cancelled.');
    await new Promise<void>((resolve, reject) => {
        const onAbort = () => {
            globalThis.clearTimeout(timer);
            reject(new OfflineActionError('cancelled', 'Cancelled.'));
        };
        const timer = globalThis.setTimeout(() => {
            signal?.removeEventListener('abort', onAbort);
            resolve();
        }, ms);
        signal?.addEventListener('abort', onAbort, { once: true });
    });
}

async function ensureStorageAudioReady(
    fileId: string,
    signal: AbortSignal | undefined,
    pollMs: number,
    maxPolls: number,
): Promise<void> {
    const head = await fetch(`/files/${fileId}/preview`, {
        method: 'HEAD',
        credentials: 'same-origin',
        cache: 'no-store',
        redirect: 'error',
        signal,
    });
    if (head.status !== 503) return;

    const initial = await mutate<DownloadStatus>(`/files/${fileId}/download-status`, 'POST', undefined, signal);
    if (initial.state === 'ready' || initial.state === 'local') return;
    if (initial.state === 'failed') {
        throw new OfflineActionError('server_not_ready', 'Server failed to prepare audio.');
    }

    for (let attempt = 0; attempt < maxPolls; attempt++) {
        await waitDelay(pollMs, signal);
        const status = await json<DownloadStatus>(`/files/${fileId}/download-status`, {
            signal,
            redirect: 'error',
        });
        if (status.state === 'ready' || status.state === 'local') return;
        if (status.state === 'failed') {
            throw new OfflineActionError('server_not_ready', 'Server failed to prepare audio.');
        }
    }
    throw new OfflineActionError('server_not_ready', 'Timed out waiting for audio preparation.');
}

export async function listOfflineTracks(
    owner: string,
    options?: { driver?: OfflineStorageDriver },
): Promise<OfflineTrackRecord[]> {
    validateOwnerId(owner);
    const merged = new Map<string, OfflineTrackRecord>();
    for (const driver of candidateMusicDrivers(options)) {
        try {
            const store = new OfflineMusicStore(driver, owner);
            const records = await store.listCachedTracks();
            for (const rec of records) {
                const existing = merged.get(rec.trackId);
                if (!existing || rec.cachedAtMs > existing.cachedAtMs) {
                    merged.set(rec.trackId, rec);
                }
            }
        } catch {
            // Skip unavailable driver during listing.
        }
    }
    return [...merged.values()].sort((a, b) => b.cachedAtMs - a.cachedAtMs || a.title.localeCompare(b.title));
}

export async function listOfflineTrackIds(
    owner: string,
    options?: { driver?: OfflineStorageDriver },
): Promise<Set<string>> {
    const records = await listOfflineTracks(owner, options);
    return new Set(records.map((r) => r.trackId));
}

export async function summarizeOfflineMusic(
    owner: string,
    options?: { driver?: OfflineStorageDriver },
): Promise<{
    totalTracks: number;
    totalBytes: number;
    budgetBytes: number;
    storageTracks: number;
    chatTracks: number;
}> {
    const records = await listOfflineTracks(owner, options);
    let totalBytes = 0;
    let storageTracks = 0;
    let chatTracks = 0;
    for (const rec of records) {
        totalBytes += rec.sizeBytes;
        if (rec.sourceKind === 'chat') chatTracks += 1;
        else storageTracks += 1;
    }
    return {
        totalTracks: records.length,
        totalBytes,
        budgetBytes: getConfiguredOfflineBudget(),
        storageTracks,
        chatTracks,
    };
}

export async function downloadTrackForOffline(
    owner: string,
    track: OfflineTrackSource,
    options?: {
        signal?: AbortSignal;
        playlistId?: string;
        onProgress?: (progress: OfflineTrackProgress) => void;
        driver?: OfflineStorageDriver;
        pollMs?: number;
        maxPolls?: number;
        budgetBytes?: number;
    },
): Promise<OfflineTrackRecord> {
    validateOwnerId(owner);
    const driver = getMusicOfflineDriver(options);
    if (!driver) {
        throw new OfflineActionError('unknown', 'No browser offline storage driver is available.');
    }

    const store = new OfflineMusicStore(driver, owner);
    const existingList = await listOfflineTracks(owner, options);
    const already = existingList.find((r) => r.trackId === track.id);
    if (already) {
        if (options?.playlistId) {
            const updated = await store.mergePlaylistIds(track.id, [options.playlistId]);
            emitMusicChanged();
            return updated ?? already;
        }
        return already;
    }

    const budgetBytes = options?.budgetBytes ?? getConfiguredOfflineBudget();
    const declaredSize = typeof track.size_bytes === 'number' && track.size_bytes > 0 ? track.size_bytes : 0;
    if (declaredSize > MUSIC_TRACK_MAX_BYTES) {
        throw new OfflineActionError('file_too_large', 'Track exceeds the 64 MB offline limit.');
    }
    const existingBytes = existingList.reduce((sum, r) => sum + r.sizeBytes, 0);
    if (existingBytes + declaredSize > budgetBytes) {
        throw new OfflineActionError('budget_exceeded', 'Offline music budget exceeded.');
    }

    const sourceUrl = musicSourceUrl(track);
    if (!sourceUrl) {
        throw new OfflineActionError('server_not_ready', 'Track has no playable source.');
    }

    const signal = options?.signal;
    signal?.throwIfAborted();

    if (track.file_id) {
        await ensureStorageAudioReady(
            track.file_id,
            signal,
            options?.pollMs ?? AUTO_PREPARE_POLL_MS,
            options?.maxPolls ?? AUTO_PREPARE_MAX_POLLS,
        );
    }

    const res = await fetch(sourceUrl, {
        credentials: 'same-origin',
        cache: 'no-store',
        redirect: 'error',
        signal,
    });
    if (!res.ok || !res.body) {
        await res.body?.cancel().catch(() => {});
        if (res.status === 409 && res.headers.get('X-Roxi-Telegram-State') === 'busy') {
            throw new OfflineActionError('busy', 'Telegram connection is currently busy.');
        }
        throw new OfflineActionError('server_not_ready', 'Audio stream unavailable.');
    }

    const rawLength = res.headers.get('Content-Length');
    const contentLength = rawLength && /^[1-9][0-9]*$/.test(rawLength) ? Number(rawLength) : null;
    if (contentLength !== null && (!Number.isSafeInteger(contentLength) || contentLength > MUSIC_TRACK_MAX_BYTES)) {
        await res.body.cancel().catch(() => {});
        throw new OfflineActionError('file_too_large', 'Track exceeds the 64 MB offline limit.');
    }
    if (contentLength !== null && existingBytes + contentLength > budgetBytes) {
        await res.body.cancel().catch(() => {});
        throw new OfflineActionError('budget_exceeded', 'Offline music budget exceeded.');
    }

    const expectedTotal = contentLength ?? declaredSize;
    const reader = res.body.getReader();
    const hash = new Sha256();
    const chunks: Uint8Array[] = [];
    let receivedBytes = 0;

    try {
        while (true) {
            signal?.throwIfAborted();
            const next = await reader.read();
            if (next.done) break;
            const chunk = next.value;
            receivedBytes += chunk.byteLength;
            if (receivedBytes > MUSIC_TRACK_MAX_BYTES) {
                throw new OfflineActionError('file_too_large', 'Track exceeds the 64 MB offline limit.');
            }
            if (existingBytes + receivedBytes > budgetBytes) {
                throw new OfflineActionError('budget_exceeded', 'Offline music budget exceeded.');
            }
            hash.update(chunk);
            chunks.push(chunk);
            options?.onProgress?.({
                trackId: track.id,
                receivedBytes,
                totalBytes: expectedTotal,
                percent: expectedTotal > 0 ? Math.min(100, Math.round((receivedBytes * 100) / expectedTotal)) : 0,
            });
        }
    } finally {
        await reader.cancel().catch(() => {});
        reader.releaseLock();
    }

    if (receivedBytes <= 0 || (contentLength !== null && receivedBytes !== contentLength)) {
        throw new OfflineActionError('integrity_failed', 'Incomplete audio download.');
    }

    const digest = hash.finish();
    const responseMime = res.headers.get('Content-Type')?.split(';')[0].trim().toLowerCase();
    const mimeType =
        responseMime && responseMime.startsWith('audio/')
            ? responseMime
            : track.mime_type && track.mime_type.startsWith('audio/')
              ? track.mime_type
              : 'audio/mpeg';

    const record = await store.downloadTrack(
        {
            trackId: track.id,
            title: track.title || 'Untitled',
            sourceKind: track.file_id ? 'storage' : 'chat',
            playlistIds: options?.playlistId ? [options.playlistId] : [],
            expectedSha256: digest,
            expectedSize: receivedBytes,
            mimeType,
            sourceUrl,
            ...(track.artist ? { artist: track.artist } : {}),
            ...(track.album ? { album: track.album } : {}),
            ...(typeof track.duration_seconds === 'number' && Number.isFinite(track.duration_seconds)
                ? { durationSeconds: track.duration_seconds }
                : {}),
            ...(track.cover_file_id ? { artwork: `/files/${track.cover_file_id}/preview` } : {}),
        },
        chunks,
    );
    emitMusicChanged();
    return record;
}

export async function downloadPlaylistForOffline(
    owner: string,
    playlistId: string,
    tracks: readonly OfflineTrackSource[],
    options?: {
        signal?: AbortSignal;
        onProgress?: (progress: PlaylistDownloadProgress) => void;
        driver?: OfflineStorageDriver;
        pollMs?: number;
        maxPolls?: number;
    },
): Promise<{ downloaded: number; skipped: number; failed: number }> {
    validateOwnerId(owner);
    const total = tracks.length;
    let downloaded = 0;
    let skipped = 0;
    let failed = 0;

    for (let i = 0; i < total; i++) {
        options?.signal?.throwIfAborted();
        const track = tracks[i];
        if (!musicSourceUrl(track)) {
            skipped += 1;
            continue;
        }
        options?.onProgress?.({
            completed: i,
            total,
            currentTrackTitle: track.title,
            currentPercent: 0,
        });
        try {
            const existing = await listOfflineTracks(owner, options);
            const already = existing.find((r) => r.trackId === track.id);
            await downloadTrackForOffline(owner, track, {
                ...options,
                playlistId,
                onProgress: (p) =>
                    options?.onProgress?.({
                        completed: i,
                        total,
                        currentTrackTitle: track.title,
                        currentPercent: p.percent,
                    }),
            });
            if (already) skipped += 1;
            else downloaded += 1;
        } catch (err) {
            const code = classifyOfflineError(err);
            if (code === 'cancelled' || code === 'budget_exceeded') {
                throw err;
            }
            failed += 1;
        }
    }

    options?.onProgress?.({
        completed: total,
        total,
        currentTrackTitle: '',
        currentPercent: 100,
    });
    return { downloaded, skipped, failed };
}

export async function readVerifiedOfflineTrackBlob(
    owner: string,
    trackId: string,
    options?: { driver?: OfflineStorageDriver },
): Promise<{ blob: Blob; mimeType: string; record: OfflineTrackRecord } | null> {
    try {
        validateOwnerId(owner);
    } catch {
        return null;
    }
    for (const driver of candidateMusicDrivers(options)) {
        try {
            const store = new OfflineMusicStore(driver, owner);
            const { bytes, record } = await store.readVerifiedTrack(trackId);
            const mimeType = record.mimeType || 'audio/mpeg';
            return {
                blob: new Blob([toExactBytes(bytes)], { type: mimeType }),
                mimeType,
                record,
            };
        } catch {
            // Try next candidate driver or return null when absent/corrupt.
        }
    }
    return null;
}

export async function removeOfflineTrack(
    owner: string,
    trackId: string,
    options?: { driver?: OfflineStorageDriver },
): Promise<void> {
    validateOwnerId(owner);
    for (const driver of candidateMusicDrivers(options)) {
        try {
            const store = new OfflineMusicStore(driver, owner);
            await store.evictTrack(trackId);
        } catch {
            // Best effort removal across drivers.
        }
    }
    emitMusicChanged();
}

export async function clearAllOfflineTracks(owner: string, options?: { driver?: OfflineStorageDriver }): Promise<void> {
    validateOwnerId(owner);
    for (const driver of candidateMusicDrivers(options)) {
        try {
            await driver.clear(owner);
        } catch {
            // Best effort clear across drivers.
        }
    }
    emitMusicChanged();
}

export function formatOfflineMusicError(err: unknown, locale: Locale): string {
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const code = classifyOfflineError(err);
    switch (code) {
        case 'busy':
            return t('Telegram is busy. Try again shortly.', 'اتصال تلگرام مشغول است؛ کمی بعد دوباره تلاش کنید.');
        case 'budget_exceeded':
            return t(
                'Offline music space on this device is full (256 MB limit). Remove older tracks and try again.',
                'فضای آفلاین موسیقی این دستگاه پر شده است (سقف ۲۵۶ مگابایت). چند آهنگ قدیمی را حذف کنید.',
            );
        case 'file_too_large':
            return t(
                'This track is larger than the 64 MB offline limit.',
                'حجم این قطعه بیشتر از سقف ۶۴ مگابایت آفلاین است.',
            );
        case 'server_not_ready':
            return t(
                'This track is not ready to download right now. Try again shortly.',
                'این قطعه الان آمادهٔ دانلود نیست؛ کمی بعد دوباره تلاش کنید.',
            );
        case 'integrity_failed':
            return t(
                'The downloaded audio looks incomplete or damaged. Please try again.',
                'فایل صوتی دانلودشده ناقص یا آسیب‌دیده است؛ لطفاً دوباره تلاش کنید.',
            );
        case 'cancelled':
            return t('Cancelled.', 'لغو شد.');
        default:
            return t(
                'Could not save this track offline. Check your connection and available space.',
                'ذخیره آفلاین این قطعه انجام نشد. اتصال اینترنت و فضای خالی دستگاه را بررسی کنید.',
            );
    }
}
