import { OWNER_BUDGET, PIN_MAX_BYTES } from './offline-pins.ts';

const MiB = 1024 * 1024;
export const BROWSER_QUOTA_HEADROOM = 16 * MiB;
export const DEFAULT_MAX_ENTRIES = 128;
export const RECOVERY_MANIFEST_LIMIT = 16 * MiB;
export const MIN_OFFLINE_BUDGET = 64 * MiB;
export const MAX_OFFLINE_BUDGET = 4096 * MiB;
export const OFFLINE_BUDGET_TIERS = [256 * MiB, 512 * MiB, 1024 * MiB, 2048 * MiB] as const;

export type OfflineDriverId = 'opfs' | 'indexeddb' | 'local';

export type BrowserCapabilityEnv = {
    isSecureContext?: boolean;
    hasOpfs?: boolean;
    hasCreateWritable?: boolean;
    hasIndexedDb?: boolean;
    hasShowDirectoryPicker?: boolean;
    hasStorageEstimate?: boolean;
    hasStoragePersist?: boolean;
    hasWebLocks?: boolean;
    hasWebCrypto?: boolean;
};

export type BrowserStorageCapabilities = {
    secureContext: boolean;
    opfs: boolean;
    indexedDb: boolean;
    fileSystemAccess: boolean;
    storageEstimate: boolean;
    storagePersist: boolean;
    webLocks: boolean;
    webCrypto: boolean;
    supportedDrivers: OfflineDriverId[];
    recommendedDriver: OfflineDriverId | null;
};

export interface OfflineStorageDriver {
    readonly id: OfflineDriverId;
    available(): boolean;
    read(owner: string, path: string): Promise<Uint8Array>;
    write(owner: string, path: string, bytes: Uint8Array): Promise<void>;
    list(owner: string): Promise<string[]>;
    remove(owner: string, path: string): Promise<void>;
    clear(owner: string): Promise<void>;
}

export type OfflineCatalogRecord = {
    fileId: string;
    version: number;
    name: string;
    size: number;
    sha256: string;
    driver: OfflineDriverId;
    storedPath: string;
    pinnedAtUnix: number;
    verifiedAtUnix: number;
    mimeType?: string;
    extension?: string | null;
};

export const BROWSER_OFFLINE_PREFS_KEY = 'roxifile.offline-prefs.browser.v1';

export type BrowserOfflinePreferences = {
    preferredDriver: OfflineDriverId;
    logoutRetention: 'keep' | 'clear';
    deviceTrustChosen: boolean;
    budgetBytes: number;
};

function clampBrowserBudget(value: unknown): number {
    if (typeof value !== 'number' || !Number.isFinite(value)) return OWNER_BUDGET;
    return Math.min(MAX_OFFLINE_BUDGET, Math.max(MIN_OFFLINE_BUDGET, Math.trunc(value)));
}

export function loadBrowserOfflinePreferences(
    capabilities?: BrowserStorageCapabilities | null,
    storage?: StorageLike,
): BrowserOfflinePreferences {
    const fallbackDriver: OfflineDriverId = capabilities?.recommendedDriver ?? 'opfs';
    const defaults: BrowserOfflinePreferences = {
        preferredDriver: fallbackDriver,
        logoutRetention: 'keep',
        deviceTrustChosen: false,
        budgetBytes: OWNER_BUDGET,
    };
    const target = storage ?? (typeof globalThis.localStorage !== 'undefined' ? globalThis.localStorage : undefined);
    if (!target) return defaults;
    try {
        const raw = target.getItem(BROWSER_OFFLINE_PREFS_KEY);
        if (!raw) return defaults;
        const parsed = JSON.parse(raw) as Partial<BrowserOfflinePreferences>;
        const preferredDriver: OfflineDriverId =
            parsed.preferredDriver === 'opfs' ||
            parsed.preferredDriver === 'indexeddb' ||
            parsed.preferredDriver === 'local'
                ? parsed.preferredDriver
                : fallbackDriver;
        const logoutRetention: 'keep' | 'clear' = parsed.logoutRetention === 'clear' ? 'clear' : 'keep';
        const deviceTrustChosen = parsed.deviceTrustChosen === true;
        const budgetBytes = clampBrowserBudget(parsed.budgetBytes);
        return { preferredDriver, logoutRetention, deviceTrustChosen, budgetBytes };
    } catch {
        return defaults;
    }
}

export function saveBrowserOfflinePreferences(
    prefs: Partial<BrowserOfflinePreferences>,
    capabilities?: BrowserStorageCapabilities | null,
    storage?: StorageLike,
): BrowserOfflinePreferences {
    const current = loadBrowserOfflinePreferences(capabilities, storage);
    const next: BrowserOfflinePreferences = {
        preferredDriver:
            prefs.preferredDriver === 'opfs' ||
            prefs.preferredDriver === 'indexeddb' ||
            prefs.preferredDriver === 'local'
                ? prefs.preferredDriver
                : current.preferredDriver,
        logoutRetention:
            prefs.logoutRetention === 'clear' || prefs.logoutRetention === 'keep'
                ? prefs.logoutRetention
                : current.logoutRetention,
        deviceTrustChosen:
            typeof prefs.deviceTrustChosen === 'boolean' ? prefs.deviceTrustChosen : current.deviceTrustChosen,
        budgetBytes: prefs.budgetBytes === undefined ? current.budgetBytes : clampBrowserBudget(prefs.budgetBytes),
    };
    const target = storage ?? (typeof globalThis.localStorage !== 'undefined' ? globalThis.localStorage : undefined);
    try {
        target?.setItem(BROWSER_OFFLINE_PREFS_KEY, JSON.stringify(next));
    } catch {
        // Ignore storage quota or private-mode errors.
    }
    return next;
}

export type OfflineStoragePreferences = {
    preferredDriver: OfflineDriverId;
    budgetBytes: number;
    maxEntries: number;
    logoutRetention: 'keep' | 'clear';
};

export type DriverUsageSummary = {
    count: number;
    bytes: number;
};

export type BudgetAdmissionResult =
    | { allowed: true }
    | { allowed: false; reason: 'file_too_large' | 'entry_limit' | 'account_budget' | 'browser_quota' };

export type CatalogReconciliationResult = {
    verified: OfflineCatalogRecord[];
    missing: OfflineCatalogRecord[];
    corrupted: Array<{
        record: OfflineCatalogRecord;
        reason: 'size_mismatch' | 'digest_mismatch' | 'read_error';
    }>;
    orphans: string[];
};

export type RecoveryBinding = {
    id: string;
    secret: string;
};

export type RecoveryCode = RecoveryBinding & {
    directory: string;
};

export interface StorageLike {
    getItem(key: string): string | null;
    setItem(key: string, value: string): void;
    removeItem(key: string): void;
}

type PermissionDirectoryHandle = FileSystemDirectoryHandle & {
    queryPermission?: (descriptor: { mode: 'read' | 'readwrite' }) => Promise<PermissionState>;
    values?: () => AsyncIterableIterator<FileSystemHandle>;
};

const UUID_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i;
const SAFE_PATH_RE = /^[A-Za-z0-9._-]{1,128}$/;
const HEX_64_RE = /^[0-9a-f]{64}$/;
const encoder = new TextEncoder();
const decoder = new TextDecoder();
const RECOVERY_MAGIC = encoder.encode('ROXIR002');

function toExactBufferSource(bytes: Uint8Array): Uint8Array<ArrayBuffer> {
    const copy = new Uint8Array(bytes.byteLength);
    copy.set(bytes);
    return copy;
}

export function validateOwnerId(owner: string): string {
    if (
        typeof owner !== 'string' ||
        !/^[1-9][0-9]{0,18}$/.test(owner) ||
        BigInt(owner).toString() !== owner ||
        BigInt(owner) > 9223372036854775807n
    ) {
        throw new Error('Invalid account scope identifier.');
    }
    return owner;
}

export function validateStoredPath(path: string): string {
    if (!SAFE_PATH_RE.test(path) || path === '.' || path === '..' || path.includes('..')) {
        throw new Error('Invalid offline storage path.');
    }
    return path;
}

export function detectBrowserStorageCapabilities(env?: Partial<BrowserCapabilityEnv>): BrowserStorageCapabilities {
    const nav = typeof navigator !== 'undefined' ? navigator : undefined;
    const win = typeof window !== 'undefined' ? (window as Window & { showDirectoryPicker?: unknown }) : undefined;

    const secureContext = env?.isSecureContext ?? globalThis.isSecureContext === true;
    const hasOpfs = env?.hasOpfs ?? typeof nav?.storage?.getDirectory === 'function';
    const hasCreateWritable =
        env?.hasCreateWritable ??
        (typeof FileSystemFileHandle !== 'undefined' &&
            typeof FileSystemFileHandle.prototype.createWritable === 'function');
    const hasIndexedDb = env?.hasIndexedDb ?? typeof globalThis.indexedDB !== 'undefined';
    const hasPicker = env?.hasShowDirectoryPicker ?? typeof win?.showDirectoryPicker === 'function';
    const storageEstimate = env?.hasStorageEstimate ?? typeof nav?.storage?.estimate === 'function';
    const storagePersist = env?.hasStoragePersist ?? typeof nav?.storage?.persist === 'function';
    const webLocks = env?.hasWebLocks ?? typeof nav?.locks?.request === 'function';
    const webCrypto = env?.hasWebCrypto ?? typeof globalThis.crypto?.subtle?.digest === 'function';

    const opfs = secureContext && hasOpfs && hasCreateWritable;
    const indexedDb = secureContext && hasIndexedDb;
    const fileSystemAccess = secureContext && hasPicker;

    const supportedDrivers: OfflineDriverId[] = [];
    if (opfs) supportedDrivers.push('opfs');
    if (indexedDb) supportedDrivers.push('indexeddb');
    if (fileSystemAccess) supportedDrivers.push('local');

    const recommendedDriver: OfflineDriverId | null = opfs
        ? 'opfs'
        : indexedDb
          ? 'indexeddb'
          : fileSystemAccess
            ? 'local'
            : null;

    return {
        secureContext,
        opfs,
        indexedDb,
        fileSystemAccess,
        storageEstimate,
        storagePersist,
        webLocks,
        webCrypto,
        supportedDrivers,
        recommendedDriver,
    };
}

export async function sha256Bytes(bytes: Uint8Array): Promise<string> {
    if (typeof globalThis.crypto?.subtle?.digest !== 'function') {
        throw new Error('WebCrypto SHA-256 is unavailable.');
    }
    const digest = await globalThis.crypto.subtle.digest('SHA-256', toExactBufferSource(bytes));
    return Array.from(new Uint8Array(digest), (b) => b.toString(16).padStart(2, '0')).join('');
}

export function createMemoryDriver(id: OfflineDriverId, isAvailable = true): OfflineStorageDriver {
    const store = new Map<string, Map<string, Uint8Array>>();
    const ownerBucket = (owner: string) => {
        const key = validateOwnerId(owner);
        let bucket = store.get(key);
        if (!bucket) {
            bucket = new Map();
            store.set(key, bucket);
        }
        return bucket;
    };

    return {
        id,
        available: () => isAvailable,
        async read(owner, path) {
            const p = validateStoredPath(path);
            const data = ownerBucket(owner).get(p);
            if (!data) throw new Error('Offline copy not found.');
            return toExactBufferSource(data);
        },
        async write(owner, path, bytes) {
            if (!isAvailable) throw new Error('Offline driver unavailable.');
            const p = validateStoredPath(path);
            ownerBucket(owner).set(p, toExactBufferSource(bytes));
        },
        async list(owner) {
            return Array.from(ownerBucket(owner).keys()).sort();
        },
        async remove(owner, path) {
            const p = validateStoredPath(path);
            ownerBucket(owner).delete(p);
        },
        async clear(owner) {
            store.delete(validateOwnerId(owner));
        },
    };
}

export function createIndexedDbDriver(dbName = 'roxifile-offline-blobs-v1'): OfflineStorageDriver {
    const STORE = 'blobs';

    const openDb = (): Promise<IDBDatabase> =>
        new Promise((resolve, reject) => {
            if (typeof globalThis.indexedDB === 'undefined') {
                reject(new Error('IndexedDB is unavailable.'));
                return;
            }
            const req = globalThis.indexedDB.open(dbName, 1);
            req.onupgradeneeded = () => {
                const db = req.result;
                if (!db.objectStoreNames.contains(STORE)) {
                    db.createObjectStore(STORE);
                }
            };
            req.onsuccess = () => resolve(req.result);
            req.onerror = () => reject(req.error ?? new Error('Failed to open IndexedDB.'));
        });

    const withStore = async <T>(mode: IDBTransactionMode, fn: (store: IDBObjectStore) => IDBRequest<T>): Promise<T> => {
        const db = await openDb();
        try {
            return await new Promise<T>((resolve, reject) => {
                const tx = db.transaction(STORE, mode);
                const req = fn(tx.objectStore(STORE));
                req.onsuccess = () => resolve(req.result);
                req.onerror = () => reject(req.error ?? new Error('IndexedDB request failed.'));
            });
        } finally {
            db.close();
        }
    };

    const blobKey = (owner: string, path: string) => `${validateOwnerId(owner)}/${validateStoredPath(path)}`;

    return {
        id: 'indexeddb',
        available: () => globalThis.isSecureContext === true && typeof globalThis.indexedDB !== 'undefined',
        async read(owner, path) {
            const raw = await withStore<unknown>('readonly', (s) => s.get(blobKey(owner, path)));
            if (!(raw instanceof ArrayBuffer) && !ArrayBuffer.isView(raw)) {
                throw new Error('Offline copy not found in IndexedDB.');
            }
            return raw instanceof ArrayBuffer
                ? new Uint8Array(raw)
                : toExactBufferSource(new Uint8Array(raw.buffer, raw.byteOffset, raw.byteLength));
        },
        async write(owner, path, bytes) {
            await withStore('readwrite', (s) => s.put(toExactBufferSource(bytes), blobKey(owner, path)));
        },
        async list(owner) {
            const prefix = `${validateOwnerId(owner)}/`;
            const keys = await withStore<IDBValidKey[]>('readonly', (s) => s.getAllKeys());
            return keys
                .filter((k): k is string => typeof k === 'string' && k.startsWith(prefix))
                .map((k) => k.slice(prefix.length))
                .sort();
        },
        async remove(owner, path) {
            await withStore('readwrite', (s) => s.delete(blobKey(owner, path)));
        },
        async clear(owner) {
            const paths = await this.list(owner);
            for (const path of paths) {
                await this.remove(owner, path);
            }
        },
    };
}

export function createLocalFilesystemDriver(
    getRootHandle: (owner: string) => Promise<FileSystemDirectoryHandle | null>,
): OfflineStorageDriver {
    const requireOwnerDir = async (owner: string, create: boolean): Promise<PermissionDirectoryHandle> => {
        const cleanOwner = validateOwnerId(owner);
        const root = (await getRootHandle(cleanOwner)) as PermissionDirectoryHandle | null;
        if (!root) {
            throw new Error('Local offline directory is not connected.');
        }
        if (typeof root.queryPermission === 'function') {
            const state = await root.queryPermission({ mode: 'readwrite' });
            if (state !== 'granted') {
                throw new Error('Permission to local offline directory was revoked.');
            }
        }
        return (await root.getDirectoryHandle(`owner-${cleanOwner}`, { create })) as PermissionDirectoryHandle;
    };

    return {
        id: 'local',
        available: () =>
            globalThis.isSecureContext === true &&
            typeof window !== 'undefined' &&
            typeof (window as Window & { showDirectoryPicker?: unknown }).showDirectoryPicker === 'function',
        async read(owner, path) {
            const dir = await requireOwnerDir(owner, false);
            const handle = await dir.getFileHandle(validateStoredPath(path));
            const file = await handle.getFile();
            return new Uint8Array(await file.arrayBuffer());
        },
        async write(owner, path, bytes) {
            const dir = await requireOwnerDir(owner, true);
            const handle = await dir.getFileHandle(validateStoredPath(path), { create: true });
            const writable = await handle.createWritable();
            try {
                await writable.write(toExactBufferSource(bytes));
                await writable.close();
            } catch (err) {
                await writable.abort().catch(() => {});
                throw err;
            }
        },
        async list(owner) {
            try {
                const dir = await requireOwnerDir(owner, false);
                if (typeof dir.values !== 'function') return [];
                const names: string[] = [];
                for await (const entry of dir.values()) {
                    if (entry.kind === 'file') names.push(entry.name);
                }
                return names.sort();
            } catch (err) {
                if (err instanceof DOMException && err.name === 'NotFoundError') return [];
                throw err;
            }
        },
        async remove(owner, path) {
            try {
                const dir = await requireOwnerDir(owner, false);
                await dir.removeEntry(validateStoredPath(path));
            } catch (err) {
                if (err instanceof DOMException && err.name === 'NotFoundError') return;
                throw err;
            }
        },
        async clear(owner) {
            const cleanOwner = validateOwnerId(owner);
            const root = await getRootHandle(cleanOwner);
            if (!root) return;
            await root.removeEntry(`owner-${cleanOwner}`, { recursive: true }).catch((err) => {
                if (!(err instanceof DOMException && err.name === 'NotFoundError')) throw err;
            });
        },
    };
}

export class MixedOfflineDriverRouter {
    private readonly drivers = new Map<OfflineDriverId, OfflineStorageDriver>();

    constructor(drivers: readonly OfflineStorageDriver[]) {
        for (const driver of drivers) {
            this.drivers.set(driver.id, driver);
        }
    }

    driverFor(id: OfflineDriverId): OfflineStorageDriver {
        const driver = this.drivers.get(id);
        if (!driver) {
            throw new Error(`Offline driver "${id}" is not registered.`);
        }
        return driver;
    }

    async readRecord(owner: string, record: OfflineCatalogRecord): Promise<Uint8Array> {
        return this.driverFor(record.driver).read(owner, record.storedPath);
    }

    async removeRecord(owner: string, record: OfflineCatalogRecord): Promise<void> {
        return this.driverFor(record.driver).remove(owner, record.storedPath);
    }
}

export class OfflineCatalogStore {
    private readonly storage: StorageLike;
    private static readonly prefix = 'roxifile.offline-catalog.v1.';

    constructor(storage?: StorageLike) {
        if (storage) {
            this.storage = storage;
        } else if (typeof globalThis.localStorage !== 'undefined') {
            this.storage = globalThis.localStorage;
        } else {
            const mem = new Map<string, string>();
            this.storage = {
                getItem: (k) => mem.get(k) ?? null,
                setItem: (k, v) => void mem.set(k, v),
                removeItem: (k) => void mem.delete(k),
            };
        }
    }

    private key(owner: string): string {
        return `${OfflineCatalogStore.prefix}${validateOwnerId(owner)}`;
    }

    list(owner: string): OfflineCatalogRecord[] {
        const raw = this.storage.getItem(this.key(owner));
        if (!raw) return [];
        try {
            const parsed: unknown = JSON.parse(raw);
            if (!Array.isArray(parsed)) return [];
            return parsed.filter(
                (r): r is OfflineCatalogRecord =>
                    Boolean(r) &&
                    typeof r === 'object' &&
                    typeof (r as OfflineCatalogRecord).fileId === 'string' &&
                    typeof (r as OfflineCatalogRecord).version === 'number' &&
                    typeof (r as OfflineCatalogRecord).storedPath === 'string',
            );
        } catch {
            return [];
        }
    }

    upsert(owner: string, record: OfflineCatalogRecord): OfflineCatalogRecord[] {
        validateStoredPath(record.storedPath);
        const existing = this.list(owner).filter((r) => !(r.fileId === record.fileId && r.version === record.version));
        const next = [...existing, record];
        this.storage.setItem(this.key(owner), JSON.stringify(next));
        return next;
    }

    remove(owner: string, fileId: string, version: number): OfflineCatalogRecord[] {
        const next = this.list(owner).filter((r) => !(r.fileId === fileId && r.version === version));
        this.storage.setItem(this.key(owner), JSON.stringify(next));
        return next;
    }

    clear(owner: string): void {
        this.storage.removeItem(this.key(owner));
    }
}

export function summarizeDriverUsage(
    records: readonly OfflineCatalogRecord[],
): Record<OfflineDriverId, DriverUsageSummary> {
    const usage: Record<OfflineDriverId, DriverUsageSummary> = {
        opfs: { count: 0, bytes: 0 },
        indexeddb: { count: 0, bytes: 0 },
        local: { count: 0, bytes: 0 },
    };
    for (const record of records) {
        const bucket = usage[record.driver];
        if (!bucket) continue;
        bucket.count += 1;
        if (Number.isSafeInteger(record.size) && record.size >= 0) {
            bucket.bytes += record.size;
        }
    }
    return usage;
}

const PREFS_KEY_PREFIX = 'roxifile.offline-prefs.v1.';

export function defaultStoragePreferences(capabilities?: BrowserStorageCapabilities): OfflineStoragePreferences {
    return {
        preferredDriver: capabilities?.recommendedDriver ?? 'opfs',
        budgetBytes: OWNER_BUDGET,
        maxEntries: DEFAULT_MAX_ENTRIES,
        logoutRetention: 'keep',
    };
}

export function loadStoragePreferences(owner: string, storage?: StorageLike): OfflineStoragePreferences {
    const key = `${PREFS_KEY_PREFIX}${validateOwnerId(owner)}`;
    const target = storage ?? (typeof globalThis.localStorage !== 'undefined' ? globalThis.localStorage : undefined);
    const defaults = defaultStoragePreferences();
    if (!target) return defaults;
    try {
        const raw = target.getItem(key);
        if (!raw) return defaults;
        const parsed = JSON.parse(raw) as Partial<OfflineStoragePreferences>;
        const driver =
            parsed.preferredDriver === 'opfs' ||
            parsed.preferredDriver === 'indexeddb' ||
            parsed.preferredDriver === 'local'
                ? parsed.preferredDriver
                : defaults.preferredDriver;
        const budgetBytes =
            typeof parsed.budgetBytes === 'number' && Number.isFinite(parsed.budgetBytes)
                ? Math.min(OWNER_BUDGET, Math.max(MiB, Math.trunc(parsed.budgetBytes)))
                : OWNER_BUDGET;
        const maxEntries =
            typeof parsed.maxEntries === 'number' && Number.isFinite(parsed.maxEntries)
                ? Math.min(DEFAULT_MAX_ENTRIES, Math.max(1, Math.trunc(parsed.maxEntries)))
                : DEFAULT_MAX_ENTRIES;
        const logoutRetention = parsed.logoutRetention === 'clear' ? 'clear' : 'keep';
        return { preferredDriver: driver, budgetBytes, maxEntries, logoutRetention };
    } catch {
        return defaults;
    }
}

export function saveStoragePreferences(
    owner: string,
    prefs: OfflineStoragePreferences,
    capabilities: BrowserStorageCapabilities,
    storage?: StorageLike,
): OfflineStoragePreferences {
    const key = `${PREFS_KEY_PREFIX}${validateOwnerId(owner)}`;
    if (!capabilities.supportedDrivers.includes(prefs.preferredDriver)) {
        throw new Error(`Storage driver "${prefs.preferredDriver}" is unavailable on this browser.`);
    }
    const normalized: OfflineStoragePreferences = {
        preferredDriver: prefs.preferredDriver,
        budgetBytes: Math.min(OWNER_BUDGET, Math.max(MiB, Math.trunc(prefs.budgetBytes))),
        maxEntries: Math.min(DEFAULT_MAX_ENTRIES, Math.max(1, Math.trunc(prefs.maxEntries))),
        logoutRetention: prefs.logoutRetention === 'clear' ? 'clear' : 'keep',
    };
    const target = storage ?? (typeof globalThis.localStorage !== 'undefined' ? globalThis.localStorage : undefined);
    target?.setItem(key, JSON.stringify(normalized));
    return normalized;
}

export function evaluateBudgetAdmission(
    existingRecords: readonly OfflineCatalogRecord[],
    nextFileBytes: number,
    prefs: OfflineStoragePreferences,
    browserEstimate?: { usage: number; quota: number } | null,
): BudgetAdmissionResult {
    if (!Number.isSafeInteger(nextFileBytes) || nextFileBytes < 0 || nextFileBytes > PIN_MAX_BYTES) {
        return { allowed: false, reason: 'file_too_large' };
    }
    if (existingRecords.length >= prefs.maxEntries) {
        return { allowed: false, reason: 'entry_limit' };
    }
    const usedBytes = existingRecords.reduce(
        (sum, r) => sum + (Number.isSafeInteger(r.size) && r.size >= 0 ? r.size : 0),
        0,
    );
    if (usedBytes + nextFileBytes > prefs.budgetBytes) {
        return { allowed: false, reason: 'account_budget' };
    }
    if (
        browserEstimate &&
        Number.isSafeInteger(browserEstimate.usage) &&
        Number.isSafeInteger(browserEstimate.quota) &&
        browserEstimate.quota - browserEstimate.usage - nextFileBytes < BROWSER_QUOTA_HEADROOM
    ) {
        return { allowed: false, reason: 'browser_quota' };
    }
    return { allowed: true };
}

export async function reconcileOfflineCatalog(
    owner: string,
    records: readonly OfflineCatalogRecord[],
    driver: OfflineStorageDriver,
    hashFn: (bytes: Uint8Array) => Promise<string> = sha256Bytes,
): Promise<CatalogReconciliationResult> {
    const cleanOwner = validateOwnerId(owner);
    const presentNames = new Set(await driver.list(cleanOwner));
    const trackedForDriver = records.filter((r) => r.driver === driver.id);
    const trackedPaths = new Set(trackedForDriver.map((r) => r.storedPath));

    const verified: OfflineCatalogRecord[] = [];
    const missing: OfflineCatalogRecord[] = [];
    const corrupted: CatalogReconciliationResult['corrupted'] = [];

    for (const record of trackedForDriver) {
        if (!presentNames.has(record.storedPath)) {
            missing.push(record);
            continue;
        }
        try {
            const bytes = await driver.read(cleanOwner, record.storedPath);
            if (bytes.byteLength !== record.size) {
                corrupted.push({ record, reason: 'size_mismatch' });
                continue;
            }
            const actualSha = await hashFn(bytes);
            if (actualSha !== record.sha256) {
                corrupted.push({ record, reason: 'digest_mismatch' });
                continue;
            }
            verified.push(record);
        } catch {
            corrupted.push({ record, reason: 'read_error' });
        }
    }

    const orphans = Array.from(presentNames)
        .filter((name) => !trackedPaths.has(name))
        .sort();
    return { verified, missing, corrupted, orphans };
}

export async function cleanupOrphanedFiles(
    owner: string,
    driver: OfflineStorageDriver,
    orphanPaths: readonly string[],
): Promise<{ removed: string[]; failed: string[] }> {
    const cleanOwner = validateOwnerId(owner);
    const removed: string[] = [];
    const failed: string[] = [];

    for (const rawPath of orphanPaths) {
        try {
            const cleanPath = validateStoredPath(rawPath);
            await driver.remove(cleanOwner, cleanPath);
            removed.push(cleanPath);
        } catch {
            failed.push(rawPath);
        }
    }
    return { removed, failed };
}

export async function migrateVerifiedCopy(
    owner: string,
    record: OfflineCatalogRecord,
    sourceDriver: OfflineStorageDriver,
    targetDriver: OfflineStorageDriver,
    hashFn: (bytes: Uint8Array) => Promise<string> = sha256Bytes,
): Promise<OfflineCatalogRecord> {
    const cleanOwner = validateOwnerId(owner);
    const cleanPath = validateStoredPath(record.storedPath);
    if (sourceDriver.id === targetDriver.id) {
        throw new Error('Source and target drivers must differ.');
    }

    const sourceBytes = await sourceDriver.read(cleanOwner, cleanPath);
    if (sourceBytes.byteLength !== record.size || (await hashFn(sourceBytes)) !== record.sha256) {
        throw new Error('Source offline copy failed integrity verification.');
    }

    try {
        await targetDriver.write(cleanOwner, cleanPath, sourceBytes);
        const targetBytes = await targetDriver.read(cleanOwner, cleanPath);
        if (targetBytes.byteLength !== record.size || (await hashFn(targetBytes)) !== record.sha256) {
            throw new Error('Migrated offline copy failed destination verification.');
        }
    } catch (err) {
        await targetDriver.remove(cleanOwner, cleanPath).catch(() => {});
        throw err;
    }

    await sourceDriver.remove(cleanOwner, cleanPath);
    return {
        ...record,
        driver: targetDriver.id,
        verifiedAtUnix: Math.floor(Date.now() / 1000),
    };
}

export function createRecoveryCode(directoryUuid: string): string {
    if (!UUID_RE.test(directoryUuid)) {
        throw new Error('Invalid recovery directory.');
    }
    const secretBytes = globalThis.crypto.getRandomValues(new Uint8Array(32));
    const secret = Array.from(secretBytes, (b) => b.toString(16).padStart(2, '0')).join('');
    return ['roxifile-recovery-v1', directoryUuid, globalThis.crypto.randomUUID(), secret].join('.');
}

export function parseRecoveryCode(code: string): RecoveryCode {
    const parts = code.trim().split('.');
    if (parts.length !== 4) throw new Error('Invalid offline recovery code.');
    const [version, directory, id, secret] = parts;
    if (
        version !== 'roxifile-recovery-v1' ||
        !UUID_RE.test(directory) ||
        !UUID_RE.test(id) ||
        !HEX_64_RE.test(secret)
    ) {
        throw new Error('Invalid offline recovery code.');
    }
    return { directory, id, secret };
}

function recoveryAssociatedData(
    owner: string,
    directoryUuid: string,
    binding: RecoveryBinding,
    origin: string,
): Uint8Array<ArrayBuffer> {
    validateOwnerId(owner);
    if (!origin || origin === 'null' || !UUID_RE.test(directoryUuid) || !UUID_RE.test(binding.id)) {
        throw new Error('Invalid offline recovery scope.');
    }
    return toExactBufferSource(
        encoder.encode(JSON.stringify(['roxifile-recovery-v2', origin, owner, directoryUuid, binding.id])),
    );
}

async function importRecoveryKey(secretHex: string): Promise<CryptoKey> {
    if (!HEX_64_RE.test(secretHex)) throw new Error('Invalid offline recovery secret.');
    const raw = new Uint8Array(32);
    for (let i = 0; i < 32; i++) {
        raw[i] = parseInt(secretHex.slice(i * 2, i * 2 + 2), 16);
    }
    return globalThis.crypto.subtle.importKey('raw', raw, 'AES-GCM', false, ['encrypt', 'decrypt']);
}

export async function sealRecoveryManifest(
    owner: string,
    directoryUuid: string,
    binding: RecoveryBinding,
    records: readonly OfflineCatalogRecord[],
    origin = typeof globalThis.location?.origin === 'string' ? globalThis.location.origin : '',
): Promise<Uint8Array> {
    const payload = toExactBufferSource(encoder.encode(JSON.stringify({ version: 2, records })));
    if (payload.byteLength > RECOVERY_MANIFEST_LIMIT) {
        throw new Error('Offline recovery manifest exceeds maximum size.');
    }
    const iv = toExactBufferSource(globalThis.crypto.getRandomValues(new Uint8Array(12)));
    const encrypted = new Uint8Array(
        await globalThis.crypto.subtle.encrypt(
            {
                name: 'AES-GCM',
                iv,
                additionalData: recoveryAssociatedData(owner, directoryUuid, binding, origin),
            },
            await importRecoveryKey(binding.secret),
            payload,
        ),
    );
    const combined = new Uint8Array(RECOVERY_MAGIC.byteLength + iv.byteLength + encrypted.byteLength);
    combined.set(RECOVERY_MAGIC, 0);
    combined.set(iv, RECOVERY_MAGIC.byteLength);
    combined.set(encrypted, RECOVERY_MAGIC.byteLength + iv.byteLength);
    return combined;
}

export async function openRecoveryManifest(
    owner: string,
    directoryUuid: string,
    binding: RecoveryBinding,
    sealedBytes: Uint8Array,
    origin = typeof globalThis.location?.origin === 'string' ? globalThis.location.origin : '',
): Promise<OfflineCatalogRecord[]> {
    const minLen = RECOVERY_MAGIC.byteLength + 12 + 16;
    if (sealedBytes.byteLength < minLen || sealedBytes.byteLength > RECOVERY_MANIFEST_LIMIT) {
        throw new Error('Invalid offline recovery manifest length.');
    }
    for (let i = 0; i < RECOVERY_MAGIC.byteLength; i++) {
        if (sealedBytes[i] !== RECOVERY_MAGIC[i]) {
            throw new Error('Unsupported offline recovery manifest format.');
        }
    }
    const iv = toExactBufferSource(sealedBytes.slice(RECOVERY_MAGIC.byteLength, RECOVERY_MAGIC.byteLength + 12));
    const ciphertext = toExactBufferSource(sealedBytes.slice(RECOVERY_MAGIC.byteLength + 12));

    const plaintext = await globalThis.crypto.subtle.decrypt(
        {
            name: 'AES-GCM',
            iv,
            additionalData: recoveryAssociatedData(owner, directoryUuid, binding, origin),
        },
        await importRecoveryKey(binding.secret),
        ciphertext,
    );

    const parsed = JSON.parse(decoder.decode(plaintext)) as { version?: number; records?: unknown };
    if (parsed.version !== 2 || !Array.isArray(parsed.records)) {
        throw new Error('Corrupted offline recovery manifest payload.');
    }
    return parsed.records as OfflineCatalogRecord[];
}
