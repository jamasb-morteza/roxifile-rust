import {
    MultiTabCoordinator,
    TusRecoveryStore,
    TusStagingManager,
    createBrowserLockAdapter,
    createOpfsStageAdapter,
    handleLogoutOfflineStorage,
    type LockAdapter,
    type OfflineNamespace,
    type StageStorageAdapter,
    type TusRecoveryRecord,
    type TusRecoveryState,
} from './tus-offline-recovery.ts';
import { supported as opfsSupported } from './offline-pins.ts';
import { type StorageLike } from './offline-storage-arch.ts';

export const TUS_STAGING_ROOT = 'roxifile-tus-staging-v1';
export const TUS_STAGE_MAX_BYTES = 64 * 1024 * 1024;
export const INSTALLATION_ID_KEY = 'roxifile.installation-id.v1';

const UUID_V4_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i;

function resolveStorage(storage?: StorageLike): StorageLike | undefined {
    return storage ?? (typeof globalThis.localStorage !== 'undefined' ? globalThis.localStorage : undefined);
}

export function getOrCreateInstallationId(storage?: StorageLike): string {
    const target = resolveStorage(storage);
    try {
        const existing = target?.getItem(INSTALLATION_ID_KEY);
        if (existing && UUID_V4_RE.test(existing)) return existing.toLowerCase();
    } catch {
        // Fall through to fresh installation id.
    }
    const created = globalThis.crypto.randomUUID().toLowerCase();
    try {
        target?.setItem(INSTALLATION_ID_KEY, created);
    } catch {
        // Private-mode storage unavailable; stay ephemeral for this session.
    }
    return created;
}

export class TransferStagingController {
    private readonly staging: TusStagingManager;
    private readonly recoveryStore: TusRecoveryStore;
    private readonly coordinator: MultiTabCoordinator;
    private readonly storage: StorageLike | undefined;
    private readonly isSupported: () => boolean;
    private readonly maxStageBytes: number;

    constructor(options?: {
        stageAdapter?: StageStorageAdapter;
        storage?: StorageLike;
        lockAdapter?: LockAdapter;
        opfsCheck?: () => boolean;
        maxStageBytes?: number;
    }) {
        this.storage = resolveStorage(options?.storage);
        this.staging = new TusStagingManager(options?.stageAdapter ?? createOpfsStageAdapter(TUS_STAGING_ROOT));
        this.recoveryStore = new TusRecoveryStore(this.storage);
        this.coordinator = new MultiTabCoordinator(options?.lockAdapter ?? createBrowserLockAdapter());
        this.isSupported = options?.opfsCheck ?? opfsSupported;
        this.maxStageBytes = options?.maxStageBytes ?? TUS_STAGE_MAX_BYTES;
    }

    namespaceFor(owner: string): OfflineNamespace {
        return {
            instanceId: getOrCreateInstallationId(this.storage),
            ownerId: owner,
        };
    }

    canStageSize(sizeBytes: number): boolean {
        return (
            this.isSupported() && Number.isSafeInteger(sizeBytes) && sizeBytes > 0 && sizeBytes <= this.maxStageBytes
        );
    }

    async stageUploadFile(
        owner: string,
        key: string,
        file: File,
        meta?: { tusUrl?: string; sha256Prefix?: string; committedOffset?: number },
    ): Promise<TusRecoveryRecord | null> {
        if (!this.canStageSize(file.size)) return null;
        const ns = this.namespaceFor(owner);

        // Reuse an existing stage for the same queue key to avoid redundant copies.
        const existing = this.recoveryStore.list(ns).find((r) => r.id === key);
        if (existing) {
            const next: TusRecoveryRecord = {
                ...existing,
                tusUrl: meta?.tusUrl ?? existing.tusUrl,
                sha256Prefix: meta?.sha256Prefix ?? existing.sha256Prefix,
                committedOffset: meta?.committedOffset ?? existing.committedOffset,
                state: 'uploading',
                updatedAtUnix: Math.floor(Date.now() / 1000),
            };
            this.recoveryStore.upsert(ns, next);
            return next;
        }

        const bytes = new Uint8Array(await file.arrayBuffer());
        const staged = await this.staging.stageBytes(ns, bytes);
        let record: TusRecoveryRecord | null = null;
        const adopted = await this.staging.adoptStage(ns, staged.token, async (stageName) => {
            record = {
                id: key,
                instanceId: ns.instanceId,
                ownerId: ns.ownerId,
                tusUrl: meta?.tusUrl ?? '',
                stageName,
                fileName: file.name,
                totalBytes: file.size,
                committedOffset: meta?.committedOffset ?? 0,
                sha256Prefix: meta?.sha256Prefix ?? '',
                state: 'uploading',
                updatedAtUnix: Math.floor(Date.now() / 1000),
            };
            this.recoveryStore.upsert(ns, record);
        });
        if (!adopted || !record) {
            await staged.dispose();
            return null;
        }
        return record;
    }

    updateRecord(
        owner: string,
        key: string,
        patch: Partial<Pick<TusRecoveryRecord, 'tusUrl' | 'sha256Prefix' | 'committedOffset' | 'state'>>,
    ): TusRecoveryRecord | null {
        const ns = this.namespaceFor(owner);
        const existing = this.recoveryStore.list(ns).find((r) => r.id === key);
        if (!existing) return null;
        const updated: TusRecoveryRecord = {
            ...existing,
            ...patch,
            updatedAtUnix: Math.floor(Date.now() / 1000),
        };
        this.recoveryStore.upsert(ns, updated);
        return updated;
    }

    setStateByTusUrl(owner: string, tusUrl: string, state: TusRecoveryState): void {
        if (!tusUrl) return;
        const ns = this.namespaceFor(owner);
        const matches = this.recoveryStore.list(ns).filter((r) => r.tusUrl === tusUrl);
        for (const rec of matches) {
            this.recoveryStore.upsert(ns, { ...rec, state, updatedAtUnix: Math.floor(Date.now() / 1000) });
        }
    }

    listRecoverable(owner: string): TusRecoveryRecord[] {
        if (!this.isSupported()) return [];
        try {
            return this.recoveryStore.list(this.namespaceFor(owner));
        } catch {
            return [];
        }
    }

    findByTusUrl(owner: string, tusUrl: string): TusRecoveryRecord | null {
        if (!tusUrl) return null;
        return this.listRecoverable(owner).find((r) => r.tusUrl === tusUrl) ?? null;
    }

    async hydrateStagedFile(owner: string, record: TusRecoveryRecord): Promise<File | null> {
        if (!this.isSupported()) return null;
        const ns = this.namespaceFor(owner);
        if (record.ownerId !== ns.ownerId || record.instanceId !== ns.instanceId) return null;
        try {
            const bytes = await this.staging.readStage(ns, record.stageName);
            if (bytes.byteLength !== record.totalBytes) {
                return null;
            }
            const exact = new Uint8Array(bytes.byteLength);
            exact.set(bytes);
            return new File([exact], record.fileName, { type: 'application/octet-stream' });
        } catch {
            return null;
        }
    }

    async markCompletedOrCancelled(owner: string, keyOrTusUrl: string): Promise<void> {
        if (!keyOrTusUrl) return;
        const ns = this.namespaceFor(owner);
        const matches = this.recoveryStore
            .list(ns)
            .filter((r) => r.id === keyOrTusUrl || (r.tusUrl !== '' && r.tusUrl === keyOrTusUrl));
        if (!matches.length) return;
        for (const rec of matches) {
            this.recoveryStore.remove(ns, rec.id);
        }
        if (this.isSupported()) {
            await this.staging
                .collectUnreferencedStages(ns, this.recoveryStore.referencedStageNames(ns))
                .catch(() => {});
        }
    }

    async sweepOrphans(owner: string): Promise<string[]> {
        if (!this.isSupported()) return [];
        try {
            const ns = this.namespaceFor(owner);
            return await this.staging.collectUnreferencedStages(ns, this.recoveryStore.referencedStageNames(ns));
        } catch {
            return [];
        }
    }

    async withRecoveryLock<T>(owner: string, transferId: string, fn: (signal: AbortSignal) => Promise<T>): Promise<T> {
        return this.coordinator.withTransferLock(this.namespaceFor(owner), transferId, fn);
    }

    async clearForLogout(
        owner: string,
        policy: 'keep' | 'clear',
    ): Promise<{ removedStages: number; erasedRecovery: boolean; erasedOfflineCopies: boolean }> {
        const ns = this.namespaceFor(owner);
        return handleLogoutOfflineStorage(ns, {
            retain: policy !== 'clear',
            staging: this.staging,
            recoveryStore: this.recoveryStore,
            coordinator: this.coordinator,
        });
    }
}

export async function clearTusStagingOnLogout(
    owner: string,
    policy: 'keep' | 'clear',
    options?: {
        stageAdapter?: StageStorageAdapter;
        storage?: StorageLike;
        lockAdapter?: LockAdapter;
        opfsCheck?: () => boolean;
    },
): Promise<{ removedStages: number; erasedRecovery: boolean; erasedOfflineCopies: boolean }> {
    const controller = new TransferStagingController(options);
    return controller.clearForLogout(owner, policy);
}
