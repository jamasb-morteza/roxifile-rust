const DB_NAME = 'roxifile-device-keys';
const STORE_NAME = 'keys';
const DB_VERSION = 1;

export function isDeviceKeyStoreSupported(): boolean {
    return (
        globalThis.isSecureContext === true &&
        typeof globalThis.indexedDB !== 'undefined' &&
        typeof globalThis.crypto?.subtle !== 'undefined'
    );
}

function keyName(ownerId: string, deviceId: string): string {
    return `${ownerId}:${deviceId}`;
}

function openDatabase(): Promise<IDBDatabase> {
    return new Promise((resolve, reject) => {
        if (typeof globalThis.indexedDB === 'undefined') {
            reject(new Error('IndexedDB unavailable'));
            return;
        }
        const request = globalThis.indexedDB.open(DB_NAME, DB_VERSION);
        request.onupgradeneeded = () => {
            const db = request.result;
            if (!db.objectStoreNames.contains(STORE_NAME)) {
                db.createObjectStore(STORE_NAME);
            }
        };
        request.onsuccess = () => resolve(request.result);
        request.onerror = () => reject(request.error ?? new Error('IndexedDB open failed'));
    });
}

export async function saveDeviceKeyPair(ownerId: string, deviceId: string, pair: CryptoKeyPair): Promise<void> {
    if (!isDeviceKeyStoreSupported()) return;
    const db = await openDatabase();
    try {
        await new Promise<void>((resolve, reject) => {
            const tx = db.transaction(STORE_NAME, 'readwrite');
            tx.objectStore(STORE_NAME).put(
                { publicKey: pair.publicKey, privateKey: pair.privateKey },
                keyName(ownerId, deviceId),
            );
            tx.oncomplete = () => resolve();
            tx.onerror = () => reject(tx.error ?? new Error('IndexedDB write failed'));
        });
    } finally {
        db.close();
    }
}

export async function loadDeviceKeyPair(ownerId: string, deviceId: string): Promise<CryptoKeyPair | null> {
    if (!isDeviceKeyStoreSupported()) return null;
    const db = await openDatabase();
    try {
        return await new Promise<CryptoKeyPair | null>((resolve, reject) => {
            const tx = db.transaction(STORE_NAME, 'readonly');
            const req = tx.objectStore(STORE_NAME).get(keyName(ownerId, deviceId));
            req.onsuccess = () => {
                const value = req.result as { publicKey?: CryptoKey; privateKey?: CryptoKey } | undefined;
                if (value?.publicKey && value?.privateKey) {
                    resolve({ publicKey: value.publicKey, privateKey: value.privateKey });
                } else {
                    resolve(null);
                }
            };
            req.onerror = () => reject(req.error ?? new Error('IndexedDB read failed'));
        });
    } finally {
        db.close();
    }
}

export async function deleteDeviceKeyPair(ownerId: string, deviceId: string): Promise<void> {
    if (!isDeviceKeyStoreSupported()) return;
    const db = await openDatabase();
    try {
        await new Promise<void>((resolve, reject) => {
            const tx = db.transaction(STORE_NAME, 'readwrite');
            tx.objectStore(STORE_NAME).delete(keyName(ownerId, deviceId));
            tx.oncomplete = () => resolve();
            tx.onerror = () => reject(tx.error ?? new Error('IndexedDB delete failed'));
        });
    } finally {
        db.close();
    }
}

export async function listStoredDeviceIds(ownerId: string): Promise<Set<string>> {
    if (!isDeviceKeyStoreSupported() || !ownerId) return new Set();
    const prefix = `${ownerId}:`;
    const db = await openDatabase();
    try {
        const keys = await new Promise<IDBValidKey[]>((resolve, reject) => {
            const tx = db.transaction(STORE_NAME, 'readonly');
            const req = tx.objectStore(STORE_NAME).getAllKeys();
            req.onsuccess = () => resolve(req.result);
            req.onerror = () => reject(req.error ?? new Error('IndexedDB key listing failed'));
        });
        const ids = new Set<string>();
        for (const k of keys) {
            if (typeof k === 'string' && k.startsWith(prefix)) {
                ids.add(k.slice(prefix.length));
            }
        }
        return ids;
    } catch {
        return new Set();
    } finally {
        db.close();
    }
}
