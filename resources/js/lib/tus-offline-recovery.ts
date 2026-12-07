import { Sha256 } from './offlineSha256.ts';
import {
    OfflineCatalogStore,
    evaluateBudgetAdmission,
    validateOwnerId,
    validateStoredPath,
    type OfflineCatalogRecord,
    type OfflineStorageDriver,
    type OfflineStoragePreferences,
    type StorageLike,
} from './offline-storage-arch.ts';

export type OfflineNamespace = {
    instanceId: string;
    ownerId: string;
};

export interface StageStorageAdapter {
    write(nsKey: string, name: string, bytes: Uint8Array): Promise<void>;
    read(nsKey: string, name: string): Promise<Uint8Array>;
    list(nsKey: string): Promise<string[]>;
    remove(nsKey: string, name: string): Promise<void>;
    clear(nsKey: string): Promise<void>;
}

export type TusRecoveryState = 'uploading' | 'paused' | 'retry_waiting' | 'completed' | 'cancelled';

export type TusRecoveryRecord = {
    id: string;
    instanceId: string;
    ownerId: string;
    tusUrl: string;
    stageName: string;
    fileName: string;
    totalBytes: number;
    committedOffset: number;
    sha256Prefix: string;
    state: TusRecoveryState;
    updatedAtUnix: number;
};

export interface LockAdapter {
    request<T>(name: string, fn: () => Promise<T>): Promise<T>;
}

export type DesiredOfflineFile = {
    fileId: string;
    version: number;
    name: string;
    size: number;
    sha256: string;
};

const UUID_V4_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i;
const STAGE_NAME_RE = /^stage-[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i;
const RECOVERY_KEY_PREFIX = 'roxifile.tus-recovery.v1.';

function copyBytes(bytes: Uint8Array): Uint8Array<ArrayBuffer> {
    const out = new Uint8Array(bytes.byteLength);
    out.set(bytes);
    return out;
}

export function validateNamespace(ns: OfflineNamespace): string {
    if (!ns || typeof ns.instanceId !== 'string' || !UUID_V4_RE.test(ns.instanceId)) {
        throw new Error('Invalid installation namespace identifier.');
    }
    const cleanOwner = validateOwnerId(ns.ownerId);
    return `${ns.instanceId.toLowerCase()}-${cleanOwner}`;
}

export function isStageName(name: string): boolean {
    return typeof name === 'string' && STAGE_NAME_RE.test(name);
}

export function createMemoryStageAdapter(): StageStorageAdapter {
    const buckets = new Map<string, Map<string, Uint8Array>>();
    const bucketFor = (nsKey: string) => {
        let bucket = buckets.get(nsKey);
        if (!bucket) {
            bucket = new Map();
            buckets.set(nsKey, bucket);
        }
        return bucket;
    };

    return {
        async write(nsKey, name, bytes) {
            validateStoredPath(name);
            bucketFor(nsKey).set(name, copyBytes(bytes));
        },
        async read(nsKey, name) {
            validateStoredPath(name);
            const data = bucketFor(nsKey).get(name);
            if (!data) throw new Error('Staged upload payload not found.');
            return copyBytes(data);
        },
        async list(nsKey) {
            return Array.from(bucketFor(nsKey).keys()).sort();
        },
        async remove(nsKey, name) {
            validateStoredPath(name);
            bucketFor(nsKey).delete(name);
        },
        async clear(nsKey) {
            buckets.delete(nsKey);
        },
    };
}

export function createOpfsStageAdapter(rootDirName = 'roxifile-tus-staging-v1'): StageStorageAdapter {
    const openScopeDir = async (nsKey: string, create: boolean): Promise<FileSystemDirectoryHandle> => {
        if (typeof navigator === 'undefined' || !navigator.storage?.getDirectory) {
            throw new Error('OPFS staging is unavailable.');
        }
        const root = await navigator.storage.getDirectory();
        const stagingRoot = await root.getDirectoryHandle(rootDirName, { create });
        return stagingRoot.getDirectoryHandle(nsKey, { create });
    };

    return {
        async write(nsKey, name, bytes) {
            const dir = await openScopeDir(nsKey, true);
            const handle = await dir.getFileHandle(validateStoredPath(name), { create: true });
            const writable = await handle.createWritable();
            try {
                await writable.write(copyBytes(bytes));
                await writable.close();
            } catch (err) {
                await writable.abort().catch(() => {});
                throw err;
            }
        },
        async read(nsKey, name) {
            const dir = await openScopeDir(nsKey, false);
            const handle = await dir.getFileHandle(validateStoredPath(name));
            const file = await handle.getFile();
            return new Uint8Array(await file.arrayBuffer());
        },
        async list(nsKey) {
            try {
                const dir = (await openScopeDir(nsKey, false)) as FileSystemDirectoryHandle & {
                    values?: () => AsyncIterableIterator<FileSystemHandle>;
                };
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
        async remove(nsKey, name) {
            try {
                const dir = await openScopeDir(nsKey, false);
                await dir.removeEntry(validateStoredPath(name));
            } catch (err) {
                if (err instanceof DOMException && err.name === 'NotFoundError') return;
                throw err;
            }
        },
        async clear(nsKey) {
            if (typeof navigator === 'undefined' || !navigator.storage?.getDirectory) return;
            const root = await navigator.storage.getDirectory();
            await root
                .getDirectoryHandle(rootDirName, { create: false })
                .then((parent) => parent.removeEntry(nsKey, { recursive: true }))
                .catch((err) => {
                    if (!(err instanceof DOMException && err.name === 'NotFoundError')) throw err;
                });
        },
    };
}

type StagedTokenEntry = {
    nsKey: string;
    stageName: string;
    markAdopted: () => void;
    isPromoted: () => boolean;
};

export class TusStagingManager {
    private readonly adapter: StageStorageAdapter;
    private readonly tokens = new WeakMap<object, StagedTokenEntry>();

    constructor(adapter: StageStorageAdapter) {
        this.adapter = adapter;
    }

    async stageBytes(
        ns: OfflineNamespace,
        bytes: Uint8Array,
    ): Promise<{ stageName: string; token: object; dispose: () => Promise<void> }> {
        const nsKey = validateNamespace(ns);
        const stageName = `stage-${globalThis.crypto.randomUUID()}`;
        await this.adapter.write(nsKey, stageName, bytes);

        let adopted = false;
        let disposed = false;
        const token = { stageName };

        this.tokens.set(token, {
            nsKey,
            stageName,
            markAdopted: () => {
                adopted = true;
            },
            isPromoted: () => adopted,
        });

        return {
            stageName,
            token,
            dispose: async () => {
                if (disposed) return;
                disposed = true;
                this.tokens.delete(token);
                if (!adopted) {
                    await this.adapter.remove(nsKey, stageName);
                }
            },
        };
    }

    async adoptStage(
        ns: OfflineNamespace,
        token: object,
        commit: (stageName: string) => Promise<void>,
    ): Promise<boolean> {
        const nsKey = validateNamespace(ns);
        const entry = this.tokens.get(token);
        if (!entry || entry.nsKey !== nsKey || entry.isPromoted()) {
            return false;
        }
        // Mark adopted prior to commit so an ambiguous transaction retains bytes safely.
        entry.markAdopted();
        await commit(entry.stageName);
        return true;
    }

    async readStage(ns: OfflineNamespace, stageName: string): Promise<Uint8Array> {
        const nsKey = validateNamespace(ns);
        if (!isStageName(stageName)) throw new Error('Invalid TUS staging reference.');
        return this.adapter.read(nsKey, stageName);
    }

    async collectUnreferencedStages(ns: OfflineNamespace, referencedNames: ReadonlySet<string>): Promise<string[]> {
        const nsKey = validateNamespace(ns);
        const existing = await this.adapter.list(nsKey);
        const removed: string[] = [];
        for (const name of existing) {
            if (isStageName(name) && !referencedNames.has(name)) {
                await this.adapter.remove(nsKey, name);
                removed.push(name);
            }
        }
        return removed;
    }

    async clearNamespace(ns: OfflineNamespace): Promise<void> {
        const nsKey = validateNamespace(ns);
        await this.adapter.clear(nsKey);
    }
}

export class TusRecoveryStore {
    private readonly storage: StorageLike;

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

    private storageKey(ns: OfflineNamespace): string {
        return `${RECOVERY_KEY_PREFIX}${validateNamespace(ns)}`;
    }

    list(ns: OfflineNamespace): TusRecoveryRecord[] {
        const raw = this.storage.getItem(this.storageKey(ns));
        if (!raw) return [];
        try {
            const parsed: unknown = JSON.parse(raw);
            if (!Array.isArray(parsed)) return [];
            return parsed.filter(
                (r): r is TusRecoveryRecord =>
                    Boolean(r) &&
                    typeof r === 'object' &&
                    (r as TusRecoveryRecord).ownerId === ns.ownerId &&
                    (r as TusRecoveryRecord).instanceId === ns.instanceId &&
                    isStageName((r as TusRecoveryRecord).stageName),
            );
        } catch {
            return [];
        }
    }

    upsert(ns: OfflineNamespace, record: TusRecoveryRecord): TusRecoveryRecord[] {
        validateNamespace(ns);
        if (record.ownerId !== ns.ownerId || record.instanceId !== ns.instanceId || !isStageName(record.stageName)) {
            throw new Error('Recovery record scope mismatch.');
        }
        const next = [...this.list(ns).filter((r) => r.id !== record.id), record];
        this.storage.setItem(this.storageKey(ns), JSON.stringify(next));
        return next;
    }

    remove(ns: OfflineNamespace, id: string): TusRecoveryRecord[] {
        const next = this.list(ns).filter((r) => r.id !== id);
        this.storage.setItem(this.storageKey(ns), JSON.stringify(next));
        return next;
    }

    referencedStageNames(ns: OfflineNamespace): Set<string> {
        return new Set(this.list(ns).map((r) => r.stageName));
    }

    clear(ns: OfflineNamespace): void {
        this.storage.removeItem(this.storageKey(ns));
    }
}

export function createInMemoryLockAdapter(): LockAdapter {
    const tails = new Map<string, Promise<void>>();
    return {
        async request<T>(name: string, fn: () => Promise<T>): Promise<T> {
            const prev = tails.get(name) ?? Promise.resolve();
            let release!: () => void;
            const gate = new Promise<void>((resolve) => {
                release = resolve;
            });
            tails.set(name, gate);
            await prev;
            try {
                return await fn();
            } finally {
                release();
                if (tails.get(name) === gate) {
                    tails.delete(name);
                }
            }
        },
    };
}

export function createBrowserLockAdapter(): LockAdapter {
    const fallback = createInMemoryLockAdapter();
    return {
        async request<T>(name: string, fn: () => Promise<T>): Promise<T> {
            if (typeof navigator !== 'undefined' && typeof navigator.locks?.request === 'function') {
                return navigator.locks.request(name, () => fn());
            }
            return fallback.request(name, fn);
        },
    };
}

export class MultiTabCoordinator {
    private readonly locks: LockAdapter;
    private readonly active = new Map<string, Set<AbortController>>();

    constructor(locks: LockAdapter = createBrowserLockAdapter()) {
        this.locks = locks;
    }

    async withTransferLock<T>(
        ns: OfflineNamespace,
        transferId: string,
        fn: (signal: AbortSignal) => Promise<T>,
    ): Promise<T> {
        const nsKey = validateNamespace(ns);
        const controller = new AbortController();
        let set = this.active.get(nsKey);
        if (!set) {
            set = new Set();
            this.active.set(nsKey, set);
        }
        set.add(controller);

        try {
            return await this.locks.request(`tus:${nsKey}:${transferId}`, () => fn(controller.signal));
        } finally {
            set.delete(controller);
            if (set.size === 0) this.active.delete(nsKey);
        }
    }

    abortAllForNamespace(ns: OfflineNamespace): number {
        const nsKey = validateNamespace(ns);
        const set = this.active.get(nsKey);
        if (!set) return 0;
        let count = 0;
        for (const controller of set) {
            if (!controller.signal.aborted) {
                controller.abort(new Error('Offline namespace session changed.'));
                count += 1;
            }
        }
        return count;
    }
}

export async function computeCancellableSha256(
    bytes: Uint8Array,
    options?: {
        chunkSize?: number;
        signal?: AbortSignal;
        onProgress?: (processedBytes: number, totalBytes: number) => void;
    },
): Promise<string> {
    const chunkSize = Math.max(1024, Math.trunc(options?.chunkSize ?? 256 * 1024));
    const signal = options?.signal;
    const assertNotAborted = () => {
        if (signal?.aborted) {
            const err = new Error('Checksum computation aborted.');
            err.name = 'AbortError';
            throw err;
        }
    };

    assertNotAborted();
    const hasher = new Sha256();
    const total = bytes.byteLength;
    for (let offset = 0; offset < total; offset += chunkSize) {
        assertNotAborted();
        const end = Math.min(offset + chunkSize, total);
        hasher.update(bytes.subarray(offset, end));
        options?.onProgress?.(end, total);
        await Promise.resolve();
        assertNotAborted();
    }
    if (total === 0) {
        options?.onProgress?.(0, 0);
    }
    return hasher.finish();
}

export async function handleLogoutOfflineStorage(
    ns: OfflineNamespace,
    deps: {
        retain: boolean;
        staging: TusStagingManager;
        recoveryStore: TusRecoveryStore;
        catalogStore?: OfflineCatalogStore;
        driver?: OfflineStorageDriver;
        coordinator?: MultiTabCoordinator;
    },
): Promise<{ removedStages: number; erasedRecovery: boolean; erasedOfflineCopies: boolean }> {
    validateNamespace(ns);
    deps.coordinator?.abortAllForNamespace(ns);

    const referenced = deps.recoveryStore.referencedStageNames(ns);
    const removed = await deps.staging.collectUnreferencedStages(ns, referenced);

    if (deps.retain) {
        return {
            removedStages: removed.length,
            erasedRecovery: false,
            erasedOfflineCopies: false,
        };
    }

    deps.recoveryStore.clear(ns);
    await deps.staging.clearNamespace(ns);

    let erasedOfflineCopies = false;
    if (deps.catalogStore) {
        deps.catalogStore.clear(ns.ownerId);
        erasedOfflineCopies = true;
    }
    if (deps.driver) {
        await deps.driver.clear(ns.ownerId);
        erasedOfflineCopies = true;
    }

    return {
        removedStages: removed.length,
        erasedRecovery: true,
        erasedOfflineCopies,
    };
}

export function planSelectiveOfflineSync(
    desired: readonly DesiredOfflineFile[],
    existing: readonly OfflineCatalogRecord[],
    prefs: OfflineStoragePreferences,
    browserEstimate?: { usage: number; quota: number } | null,
): {
    alreadySynced: DesiredOfflineFile[];
    toDownload: DesiredOfflineFile[];
    toReplace: Array<{ desired: DesiredOfflineFile; previous: OfflineCatalogRecord }>;
    skippedBudget: Array<{ file: DesiredOfflineFile; reason: string }>;
} {
    const existingById = new Map<string, OfflineCatalogRecord>();
    for (const rec of existing) {
        const current = existingById.get(rec.fileId);
        if (!current || rec.version > current.version) {
            existingById.set(rec.fileId, rec);
        }
    }

    const simulatedRecords = [...existing];
    const alreadySynced: DesiredOfflineFile[] = [];
    const toDownload: DesiredOfflineFile[] = [];
    const toReplace: Array<{ desired: DesiredOfflineFile; previous: OfflineCatalogRecord }> = [];
    const skippedBudget: Array<{ file: DesiredOfflineFile; reason: string }> = [];

    for (const item of desired) {
        const current = existingById.get(item.fileId);
        if (current && current.version === item.version && current.sha256 === item.sha256) {
            alreadySynced.push(item);
            continue;
        }

        const admission = evaluateBudgetAdmission(simulatedRecords, item.size, prefs, browserEstimate);
        if (!admission.allowed) {
            skippedBudget.push({ file: item, reason: admission.reason });
            continue;
        }

        simulatedRecords.push({
            fileId: item.fileId,
            version: item.version,
            name: item.name,
            size: item.size,
            sha256: item.sha256,
            driver: prefs.preferredDriver,
            storedPath: `f${item.fileId}-v${item.version}.bin`,
            pinnedAtUnix: 0,
            verifiedAtUnix: 0,
        });

        if (current) {
            toReplace.push({ desired: item, previous: current });
        } else {
            toDownload.push(item);
        }
    }

    return { alreadySynced, toDownload, toReplace, skippedBudget };
}
