import { json, mutate, type DownloadStatus, type FileEntry, type Locale } from './catalog-ui.ts';
import {
    OFFLINE_EPOCH_KEY,
    OFFLINE_OWNER_EVENT,
    OFFLINE_OWNER_KEY,
    OWNER_BUDGET,
    PIN_MAX_BYTES,
    clearOfflineOwner,
    exportPin,
    identity,
    parsePinName,
    pin as opfsPin,
    pinName,
    supported as opfsSupported,
    unpin as opfsUnpin,
    type PinIdentity,
} from './offline-pins.ts';
import { sha256OfflineFile } from './offlineSha256.ts';
import {
    BROWSER_QUOTA_HEADROOM,
    DEFAULT_MAX_ENTRIES,
    OfflineCatalogStore,
    createIndexedDbDriver,
    detectBrowserStorageCapabilities,
    loadBrowserOfflinePreferences,
    migrateVerifiedCopy,
    summarizeDriverUsage,
    validateOwnerId,
    validateStoredPath,
    type BrowserOfflinePreferences,
    type BrowserStorageCapabilities,
    type DriverUsageSummary,
    type OfflineCatalogRecord,
    type OfflineDriverId,
    type OfflineStorageDriver,
    type StorageLike,
} from './offline-storage-arch.ts';
import {
    disconnectLocalFolder,
    getConnectedLocalFolder,
    getLocalOfflineDriver,
    type ConnectedLocalFolder,
    type LocalFolderHandleStore,
} from './offline-local-folder.ts';
import { clearTusStagingOnLogout } from './transfer-staging.ts';
import {
    planSelectiveOfflineSync,
    type DesiredOfflineFile,
    type LockAdapter,
    type StageStorageAdapter,
} from './tus-offline-recovery.ts';

export const OFFLINE_PINS_CHANGED_EVENT = 'roxifile:offline-pins-changed';
const OPFS_ROOT = 'roxifile-offline-pins-v1';
const AUTO_PREPARE_POLL_MS = 1500;
const AUTO_PREPARE_MAX_POLLS = 40;

export type OfflineErrorCode =
    | 'budget_exceeded'
    | 'file_too_large'
    | 'quota_low'
    | 'account_changed'
    | 'integrity_failed'
    | 'server_not_ready'
    | 'busy'
    | 'cancelled'
    | 'unknown';

export class OfflineActionError extends Error {
    readonly code: OfflineErrorCode;

    constructor(code: OfflineErrorCode, message?: string) {
        super(message ?? code);
        this.name = 'OfflineActionError';
        this.code = code;
    }
}

export type OfflineFileView = OfflineCatalogRecord & {
    status: 'present' | 'incomplete' | 'missing';
    actualSize: number;
};

export type OfflinePreviewKind = 'image' | 'pdf' | 'audio' | 'video' | 'text' | 'unsupported';

const SAFE_IMAGE_MIMES = new Set(['image/png', 'image/jpeg', 'image/gif', 'image/webp', 'image/avif']);
const SAFE_AUDIO_MIMES = new Set(['audio/mpeg', 'audio/flac', 'audio/wav', 'audio/ogg']);
const SAFE_TEXT_MIMES = new Set(['text/plain', 'application/octet-stream']);

export function detectOfflinePreviewKind(
    mimeType: string | undefined,
    extension: string | null | undefined,
    sizeBytes: number,
): OfflinePreviewKind {
    const mime = (mimeType ?? '').toLowerCase().split(';')[0].trim();
    const ext = (extension ?? '').toLowerCase().replace(/^\./, '');
    if (SAFE_IMAGE_MIMES.has(mime) && sizeBytes <= 32 * 1024 * 1024) return 'image';
    if (mime === 'application/pdf' && sizeBytes <= 32 * 1024 * 1024) return 'pdf';
    if (SAFE_AUDIO_MIMES.has(mime)) return 'audio';
    if (mime === 'application/mp4' || mime === 'video/mp4') return 'video';
    if (SAFE_TEXT_MIMES.has(mime) && sizeBytes <= 1024 * 1024) {
        if (mime === 'text/plain' || ['txt', 'md', 'json', 'csv', 'log', 'toml', 'yaml', 'yml'].includes(ext)) {
            return 'text';
        }
    }
    if (!mime && ['png', 'jpg', 'jpeg', 'gif', 'webp', 'avif'].includes(ext) && sizeBytes <= 32 * 1024 * 1024) {
        return 'image';
    }
    if (!mime && ext === 'pdf' && sizeBytes <= 32 * 1024 * 1024) return 'pdf';
    if (!mime && ['mp3', 'wav', 'ogg', 'flac'].includes(ext)) return 'audio';
    if (!mime && ext === 'mp4') return 'video';
    return 'unsupported';
}

function previewMimeFor(record: OfflineCatalogRecord, kind: OfflinePreviewKind): string {
    const raw = (record.mimeType ?? '').toLowerCase().split(';')[0].trim();
    if (kind === 'image' && SAFE_IMAGE_MIMES.has(raw)) return raw;
    if (kind === 'pdf') return 'application/pdf';
    if (kind === 'audio' && SAFE_AUDIO_MIMES.has(raw)) return raw;
    if (kind === 'video') return 'video/mp4';
    if (kind === 'text') return 'text/plain; charset=utf-8';
    return 'application/octet-stream';
}

export function formatOfflineError(err: unknown, locale: Locale): string {
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const code = classifyOfflineError(err);
    switch (code) {
        case 'budget_exceeded':
            return t(
                'Operation failed — offline space on this device is full. Remove older saved copies and try again.',
                'عملیات ناموفق بود؛ فضای آفلاین این دستگاه پر شده است. چند فایل قدیمی‌تر را حذف کنید و دوباره تلاش کنید.',
            );
        case 'file_too_large':
            return t(
                'Operation failed — this file is larger than the 64 MB offline limit.',
                'عملیات ناموفق بود؛ حجم این فایل بیشتر از سقف ۶۴ مگابایت آفلاین است.',
            );
        case 'quota_low':
            return t(
                'Operation failed — your browser does not have enough free storage space.',
                'عملیات ناموفق بود؛ فضای خالی مرورگر شما کافی نیست.',
            );
        case 'account_changed':
            return t(
                'Operation failed — your signed-in account changed. Refresh and sign in again.',
                'عملیات ناموفق بود؛ حساب کاربری تغییر کرده است. صفحه را تازه‌سازی کنید.',
            );
        case 'integrity_failed':
            return t(
                'Operation failed — this local copy looks damaged. Remove it and save again.',
                'عملیات ناموفق بود؛ این نسخه محلی آسیب دیده است. آن را حذف کرده و دوباره ذخیره کنید.',
            );
        case 'server_not_ready':
            return t(
                'Operation failed — the file is still being prepared on the server. Try again in a moment.',
                'عملیات ناموفق بود؛ فایل هنوز روی سرور در حال آماده‌سازی است. چند لحظه دیگر دوباره تلاش کنید.',
            );
        case 'busy':
            return t(
                'Operation failed — offline storage is busy in another tab.',
                'عملیات ناموفق بود؛ فضای آفلاین در تب دیگری در حال استفاده است.',
            );
        case 'cancelled':
            return t('Cancelled.', 'لغو شد.');
        default:
            return t(
                'Operation failed. Check your connection, available space, and try again.',
                'عملیات ناموفق بود؛ اتصال اینترنت و فضای خالی دستگاه را بررسی کنید و دوباره تلاش کنید.',
            );
    }
}

export function classifyOfflineError(err: unknown): OfflineErrorCode {
    if (err instanceof OfflineActionError) return err.code;
    if (err instanceof DOMException && err.name === 'AbortError') return 'cancelled';
    const msg = err instanceof Error ? err.message.toLowerCase() : '';
    if (msg.includes('abort') || msg.includes('cancel')) return 'cancelled';
    if (msg.includes('budget')) return 'budget_exceeded';
    if (msg.includes('unsupported or invalid offline file identity')) return 'file_too_large';
    if (msg.includes('insufficient browser storage')) return 'quota_low';
    if (msg.includes('account scope changed') || msg.includes('account verification')) return 'account_changed';
    if (msg.includes('verification failed') || msg.includes('incomplete offline') || msg.includes('size mismatch'))
        return 'integrity_failed';
    if (msg.includes('prepare server download') || msg.includes('verified download unavailable'))
        return 'server_not_ready';
    if (msg.includes('busy in another tab')) return 'busy';
    return 'unknown';
}

export function getConfiguredOfflineBudget(storage?: StorageLike): number {
    return loadBrowserOfflinePreferences(undefined, storage).budgetBytes;
}

export function isOfflineSupported(capabilities?: BrowserStorageCapabilities): boolean {
    if (opfsSupported()) return true;
    const caps = capabilities ?? detectBrowserStorageCapabilities();
    return caps.secureContext && caps.indexedDb && caps.webCrypto;
}

export function resolveEffectiveOfflineDriver(
    prefs?: BrowserOfflinePreferences,
    capabilities?: BrowserStorageCapabilities,
    options?: { localConnected?: boolean },
): OfflineDriverId | null {
    const caps = capabilities ?? detectBrowserStorageCapabilities();
    const resolvedPrefs = prefs ?? loadBrowserOfflinePreferences(caps);
    const hasOpfs = opfsSupported();
    const hasIdb = caps.secureContext && caps.indexedDb && caps.webCrypto;

    if (resolvedPrefs.preferredDriver === 'local' && options?.localConnected === true) return 'local';
    if (resolvedPrefs.preferredDriver === 'indexeddb' && hasIdb) return 'indexeddb';
    if (resolvedPrefs.preferredDriver === 'opfs' && hasOpfs) return 'opfs';
    if (hasOpfs) return 'opfs';
    if (hasIdb) return 'indexeddb';
    return null;
}

export function createOpfsPinDriver(): OfflineStorageDriver {
    const openOwnerDir = async (owner: string, create: boolean) => {
        const cleanOwner = validateOwnerId(owner);
        const root = await navigator.storage.getDirectory();
        const pins = await root.getDirectoryHandle(OPFS_ROOT, { create });
        return (await pins.getDirectoryHandle(`owner-${cleanOwner}`, { create })) as FileSystemDirectoryHandle & {
            values(): AsyncIterableIterator<FileSystemHandle>;
        };
    };
    return {
        id: 'opfs',
        available: () => opfsSupported(),
        async read(owner, path) {
            const cleanPath = validateStoredPath(path);
            if (!parsePinName(cleanPath)) throw new Error('Invalid offline pin path.');
            const dir = await openOwnerDir(owner, false);
            const handle = await dir.getFileHandle(cleanPath);
            return new Uint8Array(await (await handle.getFile()).arrayBuffer());
        },
        async write(owner, path, bytes) {
            const cleanPath = validateStoredPath(path);
            if (!parsePinName(cleanPath)) throw new Error('Invalid offline pin path.');
            const dir = await openOwnerDir(owner, true);
            const handle = await dir.getFileHandle(cleanPath, { create: true });
            const writable = await handle.createWritable();
            const exact = new Uint8Array(bytes.byteLength);
            exact.set(bytes);
            try {
                await writable.write(exact);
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
                    if (entry.kind === 'file' && parsePinName(entry.name)) names.push(entry.name);
                }
                return names.sort();
            } catch (err) {
                if (err instanceof DOMException && err.name === 'NotFoundError') return [];
                throw err;
            }
        },
        async remove(owner, path) {
            const cleanPath = validateStoredPath(path);
            if (!parsePinName(cleanPath)) throw new Error('Invalid offline pin path.');
            try {
                const dir = await openOwnerDir(owner, false);
                await dir.removeEntry(cleanPath);
            } catch (err) {
                if (!(err instanceof DOMException && err.name === 'NotFoundError')) throw err;
            }
        },
        async clear(owner) {
            const cleanOwner = validateOwnerId(owner);
            try {
                const root = await navigator.storage.getDirectory();
                const pins = await root.getDirectoryHandle(OPFS_ROOT, { create: false });
                await pins.removeEntry(`owner-${cleanOwner}`, { recursive: true });
            } catch (err) {
                if (!(err instanceof DOMException && err.name === 'NotFoundError')) throw err;
            }
        },
    };
}

async function resolveLocalDriverOption(
    owner: string,
    options?: {
        localDriver?: OfflineStorageDriver | null;
        handleStore?: LocalFolderHandleStore;
        storage?: StorageLike;
    },
): Promise<OfflineStorageDriver | null> {
    if (options?.localDriver !== undefined) return options.localDriver;
    return getLocalOfflineDriver(owner, { handleStore: options?.handleStore, storage: options?.storage });
}

async function listDriverEntries(owner: string, driver: OfflineStorageDriver): Promise<Map<string, number>> {
    const map = new Map<string, number>();
    if (!driver.available()) return map;
    try {
        const names = await driver.list(owner);
        for (const name of names) {
            const parsed = parsePinName(name);
            if (!parsed) continue;
            map.set(name, parsed.size);
        }
    } catch {
        // Ignore transient driver read errors during listing.
    }
    return map;
}

function emitPinsChanged() {
    if (typeof window !== 'undefined') {
        window.dispatchEvent(new Event(OFFLINE_PINS_CHANGED_EVENT));
    }
}

function assertLocalScope(owner: string) {
    validateOwnerId(owner);
    if (typeof localStorage === 'undefined' || localStorage.getItem(OFFLINE_OWNER_KEY) !== owner) {
        throw new OfflineActionError('account_changed', 'Offline account scope changed.');
    }
}

async function checkServerOwner(owner: string, signal: AbortSignal) {
    signal.throwIfAborted();
    const res = await fetch('/files/offline-owner', {
        credentials: 'same-origin',
        cache: 'no-store',
        redirect: 'error',
        headers: { Accept: 'application/json' },
        signal,
    });
    if (!res.ok) throw new OfflineActionError('account_changed', 'Account verification unavailable.');
    const data: unknown = await res.json();
    if (!data || typeof data !== 'object' || !('owner' in data) || data.owner !== owner) {
        throw new OfflineActionError('account_changed', 'Offline account scope changed.');
    }
}

async function waitDelay(ms: number, signal: AbortSignal): Promise<void> {
    if (signal.aborted) throw new OfflineActionError('cancelled', 'Cancelled.');
    await new Promise<void>((resolve, reject) => {
        const onAbort = () => {
            globalThis.clearTimeout(timer);
            reject(new OfflineActionError('cancelled', 'Cancelled.'));
        };
        const timer = globalThis.setTimeout(() => {
            signal.removeEventListener('abort', onAbort);
            resolve();
        }, ms);
        signal.addEventListener('abort', onAbort, { once: true });
    });
}

export async function activateOfflineOwnerUnified(owner: string, signal: AbortSignal): Promise<boolean> {
    if (!isOfflineSupported()) return false;
    try {
        validateOwnerId(owner);
    } catch {
        return false;
    }
    const epoch = localStorage.getItem(OFFLINE_EPOCH_KEY);
    await checkServerOwner(owner, signal);
    signal.throwIfAborted();
    if (localStorage.getItem(OFFLINE_EPOCH_KEY) !== epoch) return false;
    if (localStorage.getItem(OFFLINE_OWNER_KEY) !== owner) {
        localStorage.setItem(OFFLINE_EPOCH_KEY, crypto.randomUUID());
        localStorage.setItem(OFFLINE_OWNER_KEY, owner);
        window.dispatchEvent(new Event(OFFLINE_OWNER_EVENT));
    }
    return true;
}

export async function ensureServerDownloadReady(
    p: PinIdentity,
    signal: AbortSignal,
    onProgress: (phase: 'prepare' | 'download' | 'verify', bytes: number) => void,
    options?: {
        pollMs?: number;
        maxPolls?: number;
    },
): Promise<void> {
    const path = `/files/${p.id}/download?version=${p.version}`;
    const head = await fetch(path, {
        method: 'HEAD',
        credentials: 'same-origin',
        cache: 'no-store',
        redirect: 'error',
        signal,
    });
    if (head.status === 200 && head.headers.get('Content-Length') === String(p.size)) {
        return;
    }
    if (head.status === 409) {
        throw new OfflineActionError('server_not_ready', 'File version changed. Reload the file.');
    }
    if (head.status !== 503) {
        return;
    }

    onProgress('prepare', 0);
    const initial = await mutate<DownloadStatus>(
        `/files/${p.id}/download-status?version=${p.version}`,
        'POST',
        undefined,
        signal,
    );
    if (initial.state === 'ready' || initial.state === 'local') {
        return;
    }
    if (initial.state === 'failed') {
        throw new OfflineActionError('server_not_ready', 'Server failed to prepare download.');
    }
    onProgress('prepare', Number(initial.confirmed_bytes) || 0);

    const pollMs = options?.pollMs ?? AUTO_PREPARE_POLL_MS;
    const maxPolls = options?.maxPolls ?? AUTO_PREPARE_MAX_POLLS;
    for (let attempt = 0; attempt < maxPolls; attempt++) {
        await waitDelay(pollMs, signal);
        const status = await json<DownloadStatus>(`/files/${p.id}/download-status?version=${p.version}`, {
            signal,
            redirect: 'error',
        });
        onProgress('prepare', Number(status.confirmed_bytes) || 0);
        if (status.state === 'ready' || status.state === 'local') {
            return;
        }
        if (status.state === 'failed') {
            throw new OfflineActionError('server_not_ready', 'Server failed to prepare download.');
        }
    }
    throw new OfflineActionError('server_not_ready', 'Timed out waiting for server preparation.');
}

async function listOpfsEntries(owner: string): Promise<Map<string, number>> {
    const map = new Map<string, number>();
    if (!opfsSupported()) return map;
    try {
        const root = await navigator.storage.getDirectory();
        const pins = await root.getDirectoryHandle(OPFS_ROOT, { create: false });
        const dir = (await pins.getDirectoryHandle(`owner-${owner}`, {
            create: false,
        })) as FileSystemDirectoryHandle & {
            values(): AsyncIterableIterator<FileSystemHandle>;
        };
        for await (const entry of dir.values()) {
            if (entry.kind !== 'file' || !parsePinName(entry.name)) continue;
            const file = await (entry as FileSystemFileHandle).getFile();
            map.set(entry.name, file.size);
        }
    } catch (err) {
        if (!(err instanceof DOMException && err.name === 'NotFoundError')) {
            throw err;
        }
    }
    return map;
}

async function listIdbEntries(owner: string, driver: OfflineStorageDriver): Promise<Map<string, number>> {
    const map = new Map<string, number>();
    if (!driver.available()) return map;
    try {
        const names = await driver.list(owner);
        for (const name of names) {
            const parsed = parsePinName(name);
            if (!parsed) continue;
            map.set(name, parsed.size);
        }
    } catch {
        // Ignore transient IndexedDB read errors during listing.
    }
    return map;
}

function recordFromPin(ownerRecord: PinIdentity, driver: OfflineDriverId, storedPath: string): OfflineCatalogRecord {
    const now = Math.floor(Date.now() / 1000);
    return {
        fileId: ownerRecord.id,
        version: ownerRecord.version,
        name: `File #${ownerRecord.id}`,
        size: ownerRecord.size,
        sha256: ownerRecord.digest,
        driver,
        storedPath,
        pinnedAtUnix: now,
        verifiedAtUnix: now,
    };
}

export async function pinFileForOffline(
    owner: string,
    file: Pick<FileEntry, 'id' | 'name' | 'mime_type' | 'extension' | 'current_version' | 'size_bytes' | 'sha256'>,
    signal: AbortSignal,
    onProgress: (phase: 'prepare' | 'download' | 'verify', bytes: number) => void,
    options?: {
        driverOverride?: OfflineDriverId;
        catalogStore?: OfflineCatalogStore;
        indexedDbDriver?: OfflineStorageDriver;
        localDriver?: OfflineStorageDriver | null;
        handleStore?: LocalFolderHandleStore;
        storage?: StorageLike;
        budgetBytes?: number;
        pollMs?: number;
        maxPolls?: number;
    },
): Promise<OfflineCatalogRecord> {
    assertLocalScope(owner);
    let p: PinIdentity;
    try {
        p = identity(file);
    } catch {
        throw new OfflineActionError('file_too_large', 'Unsupported or invalid offline file identity.');
    }

    const localDriver = await resolveLocalDriverOption(owner, options);
    const prefs = loadBrowserOfflinePreferences(undefined, options?.storage);
    const budgetBytes = options?.budgetBytes ?? prefs.budgetBytes;
    const driver =
        options?.driverOverride ??
        resolveEffectiveOfflineDriver(prefs, undefined, { localConnected: Boolean(localDriver) });
    if (!driver) {
        throw new OfflineActionError('unknown', 'No browser offline storage driver is available.');
    }

    await ensureServerDownloadReady(p, signal, onProgress, {
        pollMs: options?.pollMs,
        maxPolls: options?.maxPolls,
    });

    const storedPath = pinName(p);
    const catalog = options?.catalogStore ?? new OfflineCatalogStore(options?.storage);

    if (driver === 'opfs') {
        try {
            await opfsPin(owner, p, signal, (phase, bytes) => onProgress(phase, bytes), budgetBytes);
        } catch (err) {
            throw new OfflineActionError(classifyOfflineError(err), err instanceof Error ? err.message : undefined);
        }
    } else {
        const targetDriver = driver === 'local' ? localDriver : (options?.indexedDbDriver ?? createIndexedDbDriver());
        if (!targetDriver) {
            throw new OfflineActionError('unknown', 'Selected local folder is not connected.');
        }
        await checkServerOwner(owner, signal);
        const existingRecords = catalog.list(owner);
        const already = existingRecords.find((r) => r.driver === driver && r.storedPath === storedPath);
        if (!already) {
            const usedBytes = existingRecords.reduce((sum, r) => sum + r.size, 0);
            if (existingRecords.length >= DEFAULT_MAX_ENTRIES || usedBytes + p.size > budgetBytes) {
                throw new OfflineActionError('budget_exceeded', 'Offline account budget exceeded.');
            }
            if (driver !== 'local' && typeof navigator.storage?.estimate === 'function') {
                const estimate = await navigator.storage.estimate();
                if (
                    typeof estimate.quota === 'number' &&
                    typeof estimate.usage === 'number' &&
                    estimate.quota - estimate.usage < p.size + BROWSER_QUOTA_HEADROOM
                ) {
                    throw new OfflineActionError('quota_low', 'Insufficient browser storage.');
                }
            }
            const path = `/files/${p.id}/download?version=${p.version}`;
            const response = await fetch(path, {
                credentials: 'same-origin',
                cache: 'no-store',
                redirect: 'error',
                signal,
                headers: { Accept: 'application/octet-stream' },
            });
            if (
                response.status !== 200 ||
                response.headers.get('Content-Length') !== String(p.size) ||
                response.headers.get('Content-Type')?.split(';')[0] !== 'application/octet-stream' ||
                !response.body
            ) {
                await response.body?.cancel().catch(() => {});
                throw new OfflineActionError('server_not_ready', 'Verified download unavailable.');
            }
            const reader = response.body.getReader();
            const merged = new Uint8Array(p.size);
            let received = 0;
            try {
                while (true) {
                    signal.throwIfAborted();
                    assertLocalScope(owner);
                    const next = await reader.read();
                    if (next.done) break;
                    if (received + next.value.byteLength > p.size) {
                        throw new OfflineActionError('integrity_failed', 'Download length changed.');
                    }
                    merged.set(next.value, received);
                    received += next.value.byteLength;
                    onProgress('download', received);
                }
                if (received !== p.size) {
                    throw new OfflineActionError('integrity_failed', 'Incomplete offline download.');
                }
            } finally {
                await reader.cancel().catch(() => {});
                reader.releaseLock();
            }
            const digest = await sha256OfflineFile(
                new Blob([merged]),
                () => {
                    signal.throwIfAborted();
                    assertLocalScope(owner);
                },
                (b) => onProgress('verify', b),
            );
            if (digest !== p.digest) {
                throw new OfflineActionError('integrity_failed', 'Offline content verification failed.');
            }
            await checkServerOwner(owner, signal);
            const head = await fetch(path, {
                method: 'HEAD',
                credentials: 'same-origin',
                cache: 'no-store',
                redirect: 'error',
                signal,
            });
            if (head.status !== 200 || head.headers.get('Content-Length') !== String(p.size)) {
                throw new OfflineActionError('server_not_ready', 'Current version changed or unavailable.');
            }
            await targetDriver.write(owner, storedPath, merged);
        }
    }

    const now = Math.floor(Date.now() / 1000);
    const record: OfflineCatalogRecord = {
        fileId: p.id,
        version: p.version,
        name: file.name,
        size: p.size,
        sha256: p.digest,
        driver,
        storedPath,
        pinnedAtUnix: now,
        verifiedAtUnix: now,
        mimeType: file.mime_type,
        extension: file.extension ?? null,
    };
    catalog.upsert(owner, record);
    emitPinsChanged();
    return record;
}

export async function listOfflineFiles(
    owner: string,
    signal: AbortSignal,
    options?: {
        catalogStore?: OfflineCatalogStore;
        indexedDbDriver?: OfflineStorageDriver;
        localDriver?: OfflineStorageDriver | null;
        handleStore?: LocalFolderHandleStore;
        storage?: StorageLike;
    },
): Promise<{
    files: OfflineFileView[];
    usedBytes: number;
    budgetBytes: number;
    activeDriver: OfflineDriverId | null;
}> {
    assertLocalScope(owner);
    if (typeof navigator !== 'undefined' && navigator.onLine) {
        await checkServerOwner(owner, signal);
    }

    const catalog = options?.catalogStore ?? new OfflineCatalogStore(options?.storage);
    const idb = options?.indexedDbDriver ?? createIndexedDbDriver();
    const localDriver = await resolveLocalDriverOption(owner, options);
    const [opfsEntries, idbEntries, localEntries] = await Promise.all([
        listOpfsEntries(owner),
        idb.available() ? listIdbEntries(owner, idb) : Promise.resolve(new Map<string, number>()),
        localDriver ? listDriverEntries(owner, localDriver) : Promise.resolve(new Map<string, number>()),
    ]);

    const views: OfflineFileView[] = [];
    const seen = new Set<string>();

    for (const rec of catalog.list(owner)) {
        const key = `${rec.driver}:${rec.storedPath}`;
        seen.add(key);
        const actualMap = rec.driver === 'opfs' ? opfsEntries : rec.driver === 'indexeddb' ? idbEntries : localEntries;
        const actualSize = actualMap.get(rec.storedPath);
        const status: OfflineFileView['status'] =
            actualSize === undefined ? 'missing' : actualSize === rec.size ? 'present' : 'incomplete';
        views.push({
            ...rec,
            status,
            actualSize: actualSize ?? 0,
        });
    }

    for (const [name, actualSize] of opfsEntries.entries()) {
        if (seen.has(`opfs:${name}`)) continue;
        const parsed = parsePinName(name);
        if (!parsed) continue;
        const rec = recordFromPin(parsed, 'opfs', name);
        views.push({
            ...rec,
            status: actualSize === parsed.size ? 'present' : 'incomplete',
            actualSize,
        });
    }

    for (const [name, actualSize] of idbEntries.entries()) {
        if (seen.has(`indexeddb:${name}`)) continue;
        const parsed = parsePinName(name);
        if (!parsed) continue;
        const rec = recordFromPin(parsed, 'indexeddb', name);
        views.push({
            ...rec,
            status: actualSize === parsed.size ? 'present' : 'incomplete',
            actualSize,
        });
    }

    for (const [name, actualSize] of localEntries.entries()) {
        if (seen.has(`local:${name}`)) continue;
        const parsed = parsePinName(name);
        if (!parsed) continue;
        const rec = recordFromPin(parsed, 'local', name);
        views.push({
            ...rec,
            status: actualSize === parsed.size ? 'present' : 'incomplete',
            actualSize,
        });
    }

    views.sort((a, b) => b.pinnedAtUnix - a.pinnedAtUnix || a.name.localeCompare(b.name));
    const usedBytes = views.reduce(
        (sum, item) => sum + (item.status === 'missing' ? 0 : Math.max(item.actualSize, item.size)),
        0,
    );
    const prefs = loadBrowserOfflinePreferences(undefined, options?.storage);

    return {
        files: views,
        usedBytes,
        budgetBytes: prefs.budgetBytes,
        activeDriver: resolveEffectiveOfflineDriver(prefs, undefined, { localConnected: Boolean(localDriver) }),
    };
}

export async function listOfflineFileIds(
    owner: string,
    catalogStore?: OfflineCatalogStore,
    indexedDbDriver?: OfflineStorageDriver,
    localDriver?: OfflineStorageDriver | null,
): Promise<Set<string>> {
    const ids = new Set<string>();
    try {
        assertLocalScope(owner);
        const catalog = catalogStore ?? new OfflineCatalogStore();
        for (const rec of catalog.list(owner)) {
            ids.add(rec.fileId);
        }
        const opfsEntries = await listOpfsEntries(owner);
        for (const name of opfsEntries.keys()) {
            const parsed = parsePinName(name);
            if (parsed) ids.add(parsed.id);
        }
        const idb = indexedDbDriver ?? createIndexedDbDriver();
        if (idb.available()) {
            const names = await idb.list(owner);
            for (const name of names) {
                const parsed = parsePinName(name);
                if (parsed) ids.add(parsed.id);
            }
        }
        const local = localDriver !== undefined ? localDriver : await getLocalOfflineDriver(owner);
        if (local) {
            const names = await local.list(owner);
            for (const name of names) {
                const parsed = parsePinName(name);
                if (parsed) ids.add(parsed.id);
            }
        }
    } catch {
        // Silent helper for badge decoration only.
    }
    return ids;
}

export async function readVerifiedOfflineFile(
    owner: string,
    record: Pick<
        OfflineCatalogRecord,
        | 'fileId'
        | 'version'
        | 'size'
        | 'sha256'
        | 'driver'
        | 'storedPath'
        | 'mimeType'
        | 'extension'
        | 'name'
        | 'pinnedAtUnix'
        | 'verifiedAtUnix'
    >,
    signal: AbortSignal,
    onProgress?: (bytes: number) => void,
    options?: {
        indexedDbDriver?: OfflineStorageDriver;
        localDriver?: OfflineStorageDriver | null;
        handleStore?: LocalFolderHandleStore;
        storage?: StorageLike;
    },
): Promise<{
    bytes: Uint8Array;
    previewBlob: Blob;
    downloadBlob: Blob;
    previewKind: OfflinePreviewKind;
}> {
    assertLocalScope(owner);
    const p: PinIdentity = {
        id: record.fileId,
        version: record.version,
        size: record.size,
        digest: record.sha256,
    };

    let bytes: Uint8Array;
    if (record.driver === 'opfs') {
        try {
            const blob = await exportPin(owner, p, signal, (b) => onProgress?.(b));
            bytes = new Uint8Array(await blob.arrayBuffer());
        } catch (err) {
            throw new OfflineActionError(classifyOfflineError(err), err instanceof Error ? err.message : undefined);
        }
    } else if (record.driver === 'indexeddb' || record.driver === 'local') {
        if (typeof navigator !== 'undefined' && navigator.onLine) {
            await checkServerOwner(owner, signal);
        }
        const driver =
            record.driver === 'local'
                ? await resolveLocalDriverOption(owner, options)
                : (options?.indexedDbDriver ?? createIndexedDbDriver());
        if (!driver) {
            throw new OfflineActionError('unknown', 'Selected local folder is not connected.');
        }
        bytes = await driver.read(owner, record.storedPath);
        if (bytes.byteLength !== p.size) {
            throw new OfflineActionError('integrity_failed', 'Offline content verification failed.');
        }
        const exact = new Uint8Array(bytes.byteLength);
        exact.set(bytes);
        const digest = await sha256OfflineFile(
            new Blob([exact]),
            () => {
                signal.throwIfAborted();
                assertLocalScope(owner);
            },
            (b) => onProgress?.(b),
        );
        if (digest !== p.digest) {
            throw new OfflineActionError('integrity_failed', 'Offline content verification failed.');
        }
        if (typeof navigator !== 'undefined' && navigator.onLine) {
            await checkServerOwner(owner, signal);
        }
    } else {
        throw new OfflineActionError('unknown', 'Unsupported offline driver.');
    }

    const exact = new Uint8Array(bytes.byteLength);
    exact.set(bytes);
    const previewKind = detectOfflinePreviewKind(record.mimeType, record.extension, record.size);
    const previewMime = previewMimeFor(record, previewKind);
    return {
        bytes: exact,
        previewBlob: new Blob([exact], { type: previewMime }),
        downloadBlob: new Blob([exact], { type: 'application/octet-stream' }),
        previewKind,
    };
}

export async function removeOfflineFile(
    owner: string,
    record: Pick<OfflineCatalogRecord, 'fileId' | 'version' | 'size' | 'sha256' | 'driver' | 'storedPath'>,
    signal: AbortSignal,
    options?: {
        catalogStore?: OfflineCatalogStore;
        indexedDbDriver?: OfflineStorageDriver;
        localDriver?: OfflineStorageDriver | null;
        handleStore?: LocalFolderHandleStore;
        storage?: StorageLike;
    },
): Promise<void> {
    assertLocalScope(owner);
    const p: PinIdentity = {
        id: record.fileId,
        version: record.version,
        size: record.size,
        digest: record.sha256,
    };

    if (record.driver === 'opfs') {
        try {
            await opfsUnpin(owner, p, signal);
        } catch (err) {
            throw new OfflineActionError(classifyOfflineError(err), err instanceof Error ? err.message : undefined);
        }
    } else if (record.driver === 'indexeddb' || record.driver === 'local') {
        if (typeof navigator !== 'undefined' && navigator.onLine) {
            await checkServerOwner(owner, signal);
        }
        const driver =
            record.driver === 'local'
                ? await resolveLocalDriverOption(owner, options)
                : (options?.indexedDbDriver ?? createIndexedDbDriver());
        if (driver) {
            await driver.remove(owner, record.storedPath);
        }
    }

    const catalog = options?.catalogStore ?? new OfflineCatalogStore(options?.storage);
    catalog.remove(owner, record.fileId, record.version);
    emitPinsChanged();
}

export async function reconcileAndCleanOfflineStorage(
    owner: string,
    signal: AbortSignal,
    options?: {
        catalogStore?: OfflineCatalogStore;
        indexedDbDriver?: OfflineStorageDriver;
        localDriver?: OfflineStorageDriver | null;
        handleStore?: LocalFolderHandleStore;
        storage?: StorageLike;
    },
): Promise<{ removedMissing: number; removedCorrupt: number; removedOrphans: number; verified: number }> {
    assertLocalScope(owner);
    if (typeof navigator !== 'undefined' && navigator.onLine) {
        await checkServerOwner(owner, signal);
    }
    const catalog = options?.catalogStore ?? new OfflineCatalogStore(options?.storage);
    const idb = options?.indexedDbDriver ?? createIndexedDbDriver();
    const localDriver = await resolveLocalDriverOption(owner, options);
    const records = catalog.list(owner);
    const trackedOpfs = new Set(records.filter((r) => r.driver === 'opfs').map((r) => r.storedPath));
    const trackedIdb = new Set(records.filter((r) => r.driver === 'indexeddb').map((r) => r.storedPath));
    const trackedLocal = new Set(records.filter((r) => r.driver === 'local').map((r) => r.storedPath));

    let removedMissing = 0;
    let removedCorrupt = 0;
    let removedOrphans = 0;
    let verified = 0;

    for (const rec of records) {
        if (rec.driver === 'local' && !localDriver) {
            // Preserve local metadata when the folder is disconnected or awaiting permission.
            continue;
        }
        try {
            await readVerifiedOfflineFile(owner, rec, signal, undefined, {
                indexedDbDriver: idb,
                localDriver,
            });
            verified += 1;
        } catch (err) {
            const code = classifyOfflineError(err);
            if (code === 'account_changed' || code === 'cancelled') throw err;
            await removeOfflineFile(owner, rec, signal, {
                catalogStore: catalog,
                indexedDbDriver: idb,
                localDriver,
            }).catch(() => {});
            catalog.remove(owner, rec.fileId, rec.version);
            if (code === 'integrity_failed') removedCorrupt += 1;
            else removedMissing += 1;
        }
    }

    if (opfsSupported()) {
        const opfsMap = await listOpfsEntries(owner);
        for (const name of opfsMap.keys()) {
            if (!trackedOpfs.has(name)) {
                const parsed = parsePinName(name);
                if (parsed) {
                    await opfsUnpin(owner, parsed, signal).catch(() => {});
                    removedOrphans += 1;
                }
            }
        }
    }

    if (idb.available()) {
        const idbNames = await idb.list(owner);
        for (const name of idbNames) {
            if (!trackedIdb.has(name)) {
                await idb.remove(owner, name).catch(() => {});
                removedOrphans += 1;
            }
        }
    }

    if (localDriver) {
        const localNames = await localDriver.list(owner).catch(() => []);
        for (const name of localNames) {
            if (!trackedLocal.has(name)) {
                await localDriver.remove(owner, name).catch(() => {});
                removedOrphans += 1;
            }
        }
    }

    emitPinsChanged();
    return { removedMissing, removedCorrupt, removedOrphans, verified };
}

export async function clearAllOfflineFiles(
    owner: string,
    signal: AbortSignal,
    options?: {
        catalogStore?: OfflineCatalogStore;
        indexedDbDriver?: OfflineStorageDriver;
        localDriver?: OfflineStorageDriver | null;
        handleStore?: LocalFolderHandleStore;
        storage?: StorageLike;
    },
): Promise<void> {
    assertLocalScope(owner);
    if (typeof navigator !== 'undefined' && navigator.onLine) {
        await checkServerOwner(owner, signal);
    }
    const catalog = options?.catalogStore ?? new OfflineCatalogStore(options?.storage);
    const idb = options?.indexedDbDriver ?? createIndexedDbDriver();
    const localDriver = await resolveLocalDriverOption(owner, options);

    if (opfsSupported()) {
        try {
            const root = await navigator.storage.getDirectory();
            const pins = await root.getDirectoryHandle(OPFS_ROOT, { create: false });
            await pins.removeEntry(`owner-${owner}`, { recursive: true });
        } catch (err) {
            if (!(err instanceof DOMException && err.name === 'NotFoundError')) throw err;
        }
    }

    if (idb.available()) {
        await idb.clear(owner);
    }

    if (localDriver) {
        await localDriver.clear(owner).catch(() => {});
    }

    catalog.clear(owner);
    emitPinsChanged();
}

export async function getOfflineStorageOverview(
    owner: string,
    signal: AbortSignal,
    options?: {
        catalogStore?: OfflineCatalogStore;
        indexedDbDriver?: OfflineStorageDriver;
        localDriver?: OfflineStorageDriver | null;
        handleStore?: LocalFolderHandleStore;
        storage?: StorageLike;
    },
): Promise<{
    usage: Record<OfflineDriverId, DriverUsageSummary>;
    totalCount: number;
    totalBytes: number;
    budgetBytes: number;
    connectedFolder: ConnectedLocalFolder | null;
}> {
    const listed = await listOfflineFiles(owner, signal, options);
    const usage = summarizeDriverUsage(listed.files);
    const connectedFolder = await getConnectedLocalFolder(owner, {
        handleStore: options?.handleStore,
        storage: options?.storage,
    });
    return {
        usage,
        totalCount: listed.files.length,
        totalBytes: listed.usedBytes,
        budgetBytes: listed.budgetBytes,
        connectedFolder,
    };
}

export async function migrateOfflineFilesDriver(
    owner: string,
    targetDriverId: OfflineDriverId,
    signal: AbortSignal,
    onProgress?: (progress: { completed: number; total: number; fileName: string }) => void,
    options?: {
        catalogStore?: OfflineCatalogStore;
        opfsDriver?: OfflineStorageDriver;
        indexedDbDriver?: OfflineStorageDriver;
        localDriver?: OfflineStorageDriver | null;
        handleStore?: LocalFolderHandleStore;
        storage?: StorageLike;
    },
): Promise<{ migrated: number; skipped: number; failed: number }> {
    assertLocalScope(owner);
    if (typeof navigator !== 'undefined' && navigator.onLine) {
        await checkServerOwner(owner, signal);
    }

    const catalog = options?.catalogStore ?? new OfflineCatalogStore(options?.storage);
    const opfsDriver = options?.opfsDriver ?? createOpfsPinDriver();
    const idbDriver = options?.indexedDbDriver ?? createIndexedDbDriver();
    const localDriver = await resolveLocalDriverOption(owner, options);

    const resolveDriver = (id: OfflineDriverId): OfflineStorageDriver | null => {
        if (id === 'opfs') return opfsDriver.available() ? opfsDriver : null;
        if (id === 'indexeddb') return idbDriver.available() ? idbDriver : null;
        return localDriver;
    };

    const targetDriver = resolveDriver(targetDriverId);
    if (!targetDriver) {
        throw new OfflineActionError('unknown', `Target offline driver "${targetDriverId}" is unavailable.`);
    }

    const records = catalog.list(owner);
    const candidates = records.filter((r) => r.driver !== targetDriverId);
    let migrated = 0;
    let skipped = records.length - candidates.length;
    let failed = 0;

    for (let i = 0; i < candidates.length; i++) {
        signal.throwIfAborted();
        const record = candidates[i];
        onProgress?.({ completed: i, total: candidates.length, fileName: record.name });
        const sourceDriver = resolveDriver(record.driver);
        if (!sourceDriver) {
            skipped += 1;
            continue;
        }
        try {
            const moved = await migrateVerifiedCopy(owner, record, sourceDriver, targetDriver);
            catalog.upsert(owner, moved);
            migrated += 1;
        } catch {
            // migrateVerifiedCopy preserves the source copy on any failure.
            failed += 1;
        }
    }

    onProgress?.({ completed: candidates.length, total: candidates.length, fileName: '' });
    emitPinsChanged();
    return { migrated, skipped, failed };
}

export type FolderSyncProgress = {
    completed: number;
    total: number;
    currentFileName: string;
    currentPercent: number;
};

export type FolderSyncResult = {
    downloaded: number;
    updated: number;
    alreadyUpToDate: number;
    skippedOversize: number;
    skippedBudget: number;
    failed: number;
};

export async function syncFolderForOffline(
    owner: string,
    remoteFiles: readonly Pick<
        FileEntry,
        'id' | 'name' | 'mime_type' | 'extension' | 'current_version' | 'size_bytes' | 'sha256'
    >[],
    signal: AbortSignal,
    onProgress?: (progress: FolderSyncProgress) => void,
    options?: {
        driverOverride?: OfflineDriverId;
        catalogStore?: OfflineCatalogStore;
        indexedDbDriver?: OfflineStorageDriver;
        localDriver?: OfflineStorageDriver | null;
        handleStore?: LocalFolderHandleStore;
        storage?: StorageLike;
        budgetBytes?: number;
        pollMs?: number;
        maxPolls?: number;
    },
): Promise<FolderSyncResult> {
    assertLocalScope(owner);
    const catalog = options?.catalogStore ?? new OfflineCatalogStore(options?.storage);
    const prefs = loadBrowserOfflinePreferences(undefined, options?.storage);
    const localDriver = await resolveLocalDriverOption(owner, options);
    const effectiveDriver =
        options?.driverOverride ??
        resolveEffectiveOfflineDriver(prefs, undefined, { localConnected: Boolean(localDriver) });
    if (!effectiveDriver) {
        throw new OfflineActionError('unknown', 'No browser offline storage driver is available.');
    }

    const eligible: DesiredOfflineFile[] = [];
    const byFileId = new Map<string, (typeof remoteFiles)[number]>();
    let skippedOversize = 0;
    for (const file of remoteFiles) {
        try {
            const p = identity(file);
            eligible.push({
                fileId: p.id,
                version: p.version,
                name: file.name,
                size: p.size,
                sha256: p.digest,
            });
            byFileId.set(p.id, file);
        } catch {
            skippedOversize += 1;
        }
    }

    const budgetBytes = options?.budgetBytes ?? prefs.budgetBytes;
    const plan = planSelectiveOfflineSync(eligible, catalog.list(owner), {
        preferredDriver: effectiveDriver,
        budgetBytes,
        maxEntries: DEFAULT_MAX_ENTRIES,
        logoutRetention: prefs.logoutRetention,
    });

    const queue: Array<{ desired: DesiredOfflineFile; previous?: OfflineCatalogRecord }> = [
        ...plan.toDownload.map((desired) => ({ desired })),
        ...plan.toReplace.map(({ desired, previous }) => ({ desired, previous })),
    ];

    let downloaded = 0;
    let updated = 0;
    let failed = 0;

    for (let i = 0; i < queue.length; i++) {
        signal.throwIfAborted();
        const entry = queue[i];
        const file = byFileId.get(entry.desired.fileId);
        if (!file) continue;
        onProgress?.({
            completed: i,
            total: queue.length,
            currentFileName: file.name,
            currentPercent: 0,
        });
        try {
            await pinFileForOffline(
                owner,
                file,
                signal,
                (_phase, bytes) => {
                    const pct =
                        entry.desired.size > 0 ? Math.min(100, Math.round((bytes * 100) / entry.desired.size)) : 0;
                    onProgress?.({
                        completed: i,
                        total: queue.length,
                        currentFileName: file.name,
                        currentPercent: pct,
                    });
                },
                {
                    ...options,
                    driverOverride: effectiveDriver,
                    localDriver,
                    budgetBytes,
                },
            );
            if (entry.previous) {
                await removeOfflineFile(owner, entry.previous, signal, {
                    catalogStore: catalog,
                    indexedDbDriver: options?.indexedDbDriver,
                    localDriver,
                    handleStore: options?.handleStore,
                    storage: options?.storage,
                }).catch(() => {});
                updated += 1;
            } else {
                downloaded += 1;
            }
        } catch (err) {
            const code = classifyOfflineError(err);
            if (code === 'cancelled' || code === 'account_changed') throw err;
            failed += 1;
        }
    }

    onProgress?.({ completed: queue.length, total: queue.length, currentFileName: '', currentPercent: 100 });
    return {
        downloaded,
        updated,
        alreadyUpToDate: plan.alreadySynced.length,
        skippedOversize,
        skippedBudget: plan.skippedBudget.length,
        failed,
    };
}

export async function clearOfflineSessionOnLogout(
    owner: string | null,
    options?: {
        storage?: StorageLike;
        catalogStore?: OfflineCatalogStore;
        indexedDbDriver?: OfflineStorageDriver;
        musicDriver?: OfflineStorageDriver;
        localDriver?: OfflineStorageDriver | null;
        handleStore?: LocalFolderHandleStore;
        stageAdapter?: StageStorageAdapter;
        lockAdapter?: LockAdapter;
        opfsCheck?: () => boolean;
    },
): Promise<{ clearedCopies: boolean }> {
    const prefs = loadBrowserOfflinePreferences(undefined, options?.storage);
    // Always invalidate the local owner marker synchronously before any async cleanup.
    clearOfflineOwner();
    if (!owner) {
        return { clearedCopies: false };
    }
    try {
        validateOwnerId(owner);
    } catch {
        return { clearedCopies: false };
    }

    await clearTusStagingOnLogout(owner, prefs.logoutRetention, {
        stageAdapter: options?.stageAdapter,
        storage: options?.storage,
        lockAdapter: options?.lockAdapter,
        opfsCheck: options?.opfsCheck,
    }).catch(() => {});

    if (prefs.logoutRetention !== 'clear') {
        return { clearedCopies: false };
    }

    const catalog = options?.catalogStore ?? new OfflineCatalogStore(options?.storage);
    catalog.clear(owner);

    if (opfsSupported()) {
        try {
            const root = await navigator.storage.getDirectory();
            const pins = await root.getDirectoryHandle(OPFS_ROOT, { create: false });
            await pins.removeEntry(`owner-${owner}`, { recursive: true });
        } catch {
            // Best-effort cleanup on sign-out.
        }
    }

    const idb = options?.indexedDbDriver ?? createIndexedDbDriver();
    if (idb.available()) {
        try {
            await idb.clear(owner);
        } catch {
            // Best-effort cleanup on sign-out.
        }
    }

    try {
        // Never prompt on logout: only clear if permission is already granted.
        const localDriver = await resolveLocalDriverOption(owner, options);
        if (localDriver) {
            await localDriver.clear(owner);
        }
        if (options?.handleStore || typeof globalThis.indexedDB !== 'undefined') {
            await disconnectLocalFolder(owner, {
                handleStore: options?.handleStore,
                storage: options?.storage,
            });
        }
    } catch {
        // Best-effort local folder cleanup on sign-out.
    }

    if (options?.musicDriver) {
        try {
            await options.musicDriver.clear(owner);
        } catch {
            // Best-effort cleanup on sign-out.
        }
    } else {
        if (opfsSupported()) {
            try {
                const root = await navigator.storage.getDirectory();
                const musicRoot = await root.getDirectoryHandle('roxifile-offline-music-v1', { create: false });
                await musicRoot.removeEntry(`owner-${owner}`, { recursive: true });
            } catch {
                // Best-effort cleanup on sign-out.
            }
        }
        const musicIdb = createIndexedDbDriver('roxifile-offline-music-v1');
        if (musicIdb.available()) {
            try {
                await musicIdb.clear(owner);
            } catch {
                // Best-effort cleanup on sign-out.
            }
        }
    }

    emitPinsChanged();
    return { clearedCopies: true };
}

export function friendlyDriverLabel(driver: OfflineDriverId | null, locale: Locale): string {
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    if (driver === 'opfs') return t('Private browser storage', 'حافظه اختصاصی مرورگر');
    if (driver === 'indexeddb') return t('Browser database storage', 'حافظه داخلی مرورگر');
    if (driver === 'local') return t('Selected computer folder', 'پوشه انتخاب‌شده روی کامپیوتر');
    return t('Browser storage', 'حافظه مرورگر');
}

export { PIN_MAX_BYTES, OWNER_BUDGET };
