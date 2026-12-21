import {
    createLocalFilesystemDriver,
    validateOwnerId,
    type OfflineStorageDriver,
    type StorageLike,
} from './offline-storage-arch.ts';

export const LOCAL_FOLDER_DB_NAME = 'roxifile-offline-handles-v1';
const LOCAL_FOLDER_STORE = 'handles';
export const LOCAL_FOLDER_NAME_PREFIX = 'roxifile.local-folder-name.v1:';
const PINS_CHANGED_EVENT = 'roxifile:offline-pins-changed';

export type LocalFolderPermission = 'granted' | 'prompt' | 'denied';

export type PermissionCapableDirectoryHandle = FileSystemDirectoryHandle & {
    queryPermission?: (descriptor: { mode: 'read' | 'readwrite' }) => Promise<PermissionState>;
    requestPermission?: (descriptor: { mode: 'read' | 'readwrite' }) => Promise<PermissionState>;
};

export type ConnectedLocalFolder = {
    handle: PermissionCapableDirectoryHandle;
    name: string;
    permission: LocalFolderPermission;
};

export interface LocalFolderHandleStore {
    get(key: string): Promise<PermissionCapableDirectoryHandle | null>;
    set(key: string, handle: PermissionCapableDirectoryHandle): Promise<void>;
    delete(key: string): Promise<void>;
}

type DirectoryPickerFn = (options?: {
    id?: string;
    mode?: 'read' | 'readwrite';
}) => Promise<PermissionCapableDirectoryHandle>;

function emitChange() {
    if (typeof window !== 'undefined') {
        window.dispatchEvent(new Event(PINS_CHANGED_EVENT));
    }
}

function defaultStorage(storage?: StorageLike): StorageLike | undefined {
    return storage ?? (typeof globalThis.localStorage !== 'undefined' ? globalThis.localStorage : undefined);
}

function handleKey(owner: string): string {
    return `owner-${validateOwnerId(owner)}`;
}

function nameKey(owner: string): string {
    return `${LOCAL_FOLDER_NAME_PREFIX}${validateOwnerId(owner)}`;
}

function createIndexedDbHandleStore(dbName = LOCAL_FOLDER_DB_NAME): LocalFolderHandleStore {
    const openDb = (): Promise<IDBDatabase> =>
        new Promise((resolve, reject) => {
            if (globalThis.isSecureContext !== true || typeof globalThis.indexedDB === 'undefined') {
                reject(new Error('IndexedDB is unavailable for local folder handles.'));
                return;
            }
            const req = globalThis.indexedDB.open(dbName, 1);
            req.onupgradeneeded = () => {
                if (!req.result.objectStoreNames.contains(LOCAL_FOLDER_STORE)) {
                    req.result.createObjectStore(LOCAL_FOLDER_STORE);
                }
            };
            req.onsuccess = () => resolve(req.result);
            req.onerror = () => reject(req.error ?? new Error('Failed to open local folder handle store.'));
        });

    const withStore = async <T>(mode: IDBTransactionMode, fn: (store: IDBObjectStore) => IDBRequest<T>): Promise<T> => {
        const db = await openDb();
        try {
            return await new Promise<T>((resolve, reject) => {
                const tx = db.transaction(LOCAL_FOLDER_STORE, mode);
                const req = fn(tx.objectStore(LOCAL_FOLDER_STORE));
                req.onsuccess = () => resolve(req.result);
                req.onerror = () => reject(req.error ?? new Error('Local folder handle operation failed.'));
            });
        } finally {
            db.close();
        }
    };

    return {
        async get(key) {
            const raw = await withStore<unknown>('readonly', (s) => s.get(key));
            if (
                raw &&
                typeof raw === 'object' &&
                typeof (raw as FileSystemDirectoryHandle).getDirectoryHandle === 'function'
            ) {
                return raw as PermissionCapableDirectoryHandle;
            }
            return null;
        },
        async set(key, handle) {
            await withStore('readwrite', (s) => s.put(handle, key));
        },
        async delete(key) {
            await withStore('readwrite', (s) => s.delete(key));
        },
    };
}

export function isLocalFolderSupported(): boolean {
    return (
        globalThis.isSecureContext === true &&
        typeof window !== 'undefined' &&
        typeof (window as Window & { showDirectoryPicker?: unknown }).showDirectoryPicker === 'function'
    );
}

async function queryReadWritePermission(handle: PermissionCapableDirectoryHandle): Promise<LocalFolderPermission> {
    if (typeof handle.queryPermission !== 'function') return 'granted';
    try {
        const state = await handle.queryPermission({ mode: 'readwrite' });
        if (state === 'granted' || state === 'prompt' || state === 'denied') return state;
        return 'denied';
    } catch {
        return 'denied';
    }
}

export function getSavedLocalFolderName(owner: string, storage?: StorageLike): string | null {
    try {
        return defaultStorage(storage)?.getItem(nameKey(owner)) ?? null;
    } catch {
        return null;
    }
}

export async function pickAndConnectLocalFolder(
    owner: string,
    options?: {
        picker?: DirectoryPickerFn;
        handleStore?: LocalFolderHandleStore;
        storage?: StorageLike;
    },
): Promise<ConnectedLocalFolder> {
    const cleanOwner = validateOwnerId(owner);
    const picker =
        options?.picker ??
        (isLocalFolderSupported()
            ? (window as unknown as { showDirectoryPicker: DirectoryPickerFn }).showDirectoryPicker.bind(window)
            : null);
    if (!picker) {
        throw new Error('Local folder selection is not supported in this browser.');
    }

    const handle = await picker({ id: 'roxifile-offline', mode: 'readwrite' });
    let permission = await queryReadWritePermission(handle);
    if (permission !== 'granted' && typeof handle.requestPermission === 'function') {
        const requested = await handle.requestPermission({ mode: 'readwrite' });
        permission = requested === 'granted' || requested === 'prompt' || requested === 'denied' ? requested : 'denied';
    }
    if (permission !== 'granted') {
        throw new Error('Permission to access the selected folder was denied.');
    }

    const store = options?.handleStore ?? createIndexedDbHandleStore();
    await store.set(handleKey(cleanOwner), handle);

    const name = handle.name || 'Offline folder';
    try {
        defaultStorage(options?.storage)?.setItem(nameKey(cleanOwner), name);
    } catch {
        // Non-fatal UI label error.
    }
    emitChange();
    return { handle, name, permission };
}

export async function getConnectedLocalFolder(
    owner: string,
    options?: {
        handleStore?: LocalFolderHandleStore;
        storage?: StorageLike;
    },
): Promise<ConnectedLocalFolder | null> {
    let cleanOwner: string;
    try {
        cleanOwner = validateOwnerId(owner);
    } catch {
        return null;
    }
    const store = options?.handleStore ?? createIndexedDbHandleStore();
    try {
        const handle = await store.get(handleKey(cleanOwner));
        if (!handle) return null;
        const permission = await queryReadWritePermission(handle);
        const name = getSavedLocalFolderName(cleanOwner, options?.storage) || handle.name || 'Offline folder';
        return { handle, name, permission };
    } catch {
        return null;
    }
}

export async function reconnectLocalFolderPermission(
    owner: string,
    options?: {
        handleStore?: LocalFolderHandleStore;
        storage?: StorageLike;
    },
): Promise<ConnectedLocalFolder | null> {
    const connected = await getConnectedLocalFolder(owner, options);
    if (!connected) return null;
    if (connected.permission === 'granted') return connected;
    if (typeof connected.handle.requestPermission !== 'function') return connected;
    const requested = await connected.handle.requestPermission({ mode: 'readwrite' });
    const permission: LocalFolderPermission =
        requested === 'granted' || requested === 'prompt' || requested === 'denied' ? requested : 'denied';
    emitChange();
    return { ...connected, permission };
}

export async function disconnectLocalFolder(
    owner: string,
    options?: {
        handleStore?: LocalFolderHandleStore;
        storage?: StorageLike;
    },
): Promise<void> {
    const cleanOwner = validateOwnerId(owner);
    const store = options?.handleStore ?? createIndexedDbHandleStore();
    await store.delete(handleKey(cleanOwner)).catch(() => {});
    try {
        defaultStorage(options?.storage)?.removeItem(nameKey(cleanOwner));
    } catch {
        // Ignore storage errors on disconnect.
    }
    emitChange();
}

export async function getLocalOfflineDriver(
    owner: string,
    options?: {
        handleStore?: LocalFolderHandleStore;
        storage?: StorageLike;
    },
): Promise<OfflineStorageDriver | null> {
    const connected = await getConnectedLocalFolder(owner, options);
    if (!connected || connected.permission !== 'granted') return null;
    return createLocalFilesystemDriver(async (requestedOwner) => {
        if (validateOwnerId(requestedOwner) !== validateOwnerId(owner)) return null;
        const fresh = await getConnectedLocalFolder(requestedOwner, options);
        return fresh && fresh.permission === 'granted' ? fresh.handle : null;
    });
}
