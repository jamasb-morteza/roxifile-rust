import { sha256OfflineFile } from './offlineSha256.ts';
import type { FileEntry } from './catalog-ui.ts';

const MiB = 1024 * 1024;
export const PIN_MAX_BYTES = 64 * MiB;
export const OWNER_BUDGET = 256 * MiB;
const MAX_ENTRIES = 128;
const ROOT = 'roxifile-offline-pins-v1';
export const OFFLINE_OWNER_KEY = 'roxifile.offline-owner.v1';
export const OFFLINE_OWNER_EVENT = 'roxifile:offline-owner-change';
const LOCK = 'roxifile:offline-pins:v1';
export const OFFLINE_EPOCH_KEY = 'roxifile.offline-epoch.v1';
const EPOCH = OFFLINE_EPOCH_KEY;
export type PinIdentity = { id: string; version: number; size: number; digest: string };
type Entry = { name: string; identity: PinIdentity; size: number };
export type PinStatus = { present: boolean; sizeMatches: boolean; used: number; versions: Entry[] };
const positive = (s: string) =>
    typeof s === 'string' &&
    /^[1-9][0-9]{0,18}$/.test(s) &&
    BigInt(s).toString() === s &&
    BigInt(s) <= 9223372036854775807n;
export function identity(file: Pick<FileEntry, 'id' | 'current_version' | 'size_bytes' | 'sha256'>): PinIdentity {
    const version = file.current_version;
    if (
        !positive(file.id) ||
        !Number.isInteger(version) ||
        version === undefined ||
        version < 1 ||
        version > 100 ||
        !positive(file.size_bytes) ||
        BigInt(file.size_bytes) > BigInt(PIN_MAX_BYTES) ||
        typeof file.sha256 !== 'string' ||
        file.sha256.length !== 64 ||
        !/^[a-f0-9]{64}$/.test(file.sha256)
    ) {
        throw new Error('Unsupported or invalid offline file identity.');
    }
    return { id: file.id, version, size: Number(file.size_bytes), digest: file.sha256 };
}
export function pinName(p: PinIdentity): string {
    identity({ id: p.id, current_version: p.version, size_bytes: String(p.size), sha256: p.digest });
    return 'f' + p.id + '-v' + p.version + '-' + p.size + '-' + p.digest + '.bin';
}
export function parsePinName(name: string): PinIdentity | null {
    const m = /^f([1-9][0-9]{0,18})-v([1-9][0-9]{0,2})-([1-9][0-9]{0,7})-([a-f0-9]{64})\.bin$/.exec(name);
    if (!m) return null;
    try {
        const p = identity({ id: m[1], current_version: Number(m[2]), size_bytes: m[3], sha256: m[4] });
        return pinName(p) === name ? p : null;
    } catch {
        return null;
    }
}
export function supported(): boolean {
    return (
        typeof navigator !== 'undefined' &&
        globalThis.isSecureContext === true &&
        typeof navigator.storage?.getDirectory === 'function' &&
        typeof navigator.storage.estimate === 'function' &&
        typeof navigator.locks?.request === 'function' &&
        typeof crypto?.subtle?.digest === 'function' &&
        typeof FileSystemFileHandle !== 'undefined' &&
        typeof FileSystemFileHandle.prototype.createWritable === 'function'
    );
}
export function clearOfflineOwner() {
    try {
        localStorage.setItem(EPOCH, crypto.randomUUID());
        localStorage.removeItem(OFFLINE_OWNER_KEY);
    } catch {
        /* storage unavailable */
    }
    window.dispatchEvent(new Event(OFFLINE_OWNER_EVENT));
}
function scope(owner: string) {
    if (!positive(owner) || localStorage.getItem(OFFLINE_OWNER_KEY) !== owner)
        throw new Error('Offline account scope changed. Sign in again.');
}
async function checkServer(owner: string, signal: AbortSignal) {
    signal.throwIfAborted();
    const res = await fetch('/files/offline-owner', {
        credentials: 'same-origin',
        cache: 'no-store',
        redirect: 'error',
        headers: { Accept: 'application/json' },
        signal,
    });
    if (!res.ok) throw new Error('Account verification unavailable.');
    const data: unknown = await res.json();
    if (!data || typeof data !== 'object' || !('owner' in data) || data.owner !== owner)
        throw new Error('Offline account scope changed.');
}
export async function activateOfflineOwner(owner: string, signal: AbortSignal) {
    if (!supported() || !positive(owner)) return false;
    const epoch = localStorage.getItem(EPOCH);
    await checkServer(owner, signal);
    signal.throwIfAborted();
    if (localStorage.getItem(EPOCH) !== epoch) return false;
    if (localStorage.getItem(OFFLINE_OWNER_KEY) !== owner) {
        localStorage.setItem(EPOCH, crypto.randomUUID());
        localStorage.setItem(OFFLINE_OWNER_KEY, owner);
        window.dispatchEvent(new Event(OFFLINE_OWNER_EVENT));
    }
    return true;
}
type IterableDirectory = FileSystemDirectoryHandle & { values(): AsyncIterableIterator<FileSystemHandle> };
async function directory(owner: string) {
    scope(owner);
    const root = await navigator.storage.getDirectory();
    const pins = await root.getDirectoryHandle(ROOT, { create: true });
    return (await pins.getDirectoryHandle('owner-' + owner, { create: true })) as IterableDirectory;
}
async function entries(dir: IterableDirectory): Promise<Entry[]> {
    const result: Entry[] = [];
    for await (const entry of dir.values()) {
        const p = parsePinName(entry.name);
        if (!p || entry.kind !== 'file' || result.length >= MAX_ENTRIES)
            throw new Error('Offline storage needs reconciliation.');
        const file = await (entry as FileSystemFileHandle).getFile();
        if (!Number.isSafeInteger(file.size) || file.size < 0) throw new Error('Offline storage needs reconciliation.');
        result.push({ name: entry.name, identity: p, size: file.size });
    }
    return result;
}
const isMissing = (e: unknown) => e instanceof DOMException && e.name === 'NotFoundError';
async function existing(dir: FileSystemDirectoryHandle, name: string) {
    try {
        return await (await dir.getFileHandle(name)).getFile();
    } catch (e) {
        if (isMissing(e)) return null;
        throw e;
    }
}
async function locked<T>(
    owner: string,
    signal: AbortSignal,
    run: (dir: IterableDirectory, check: () => void) => Promise<T>,
): Promise<T> {
    if (!supported()) throw new Error('OPFS and Web Locks are unavailable.');
    const check = () => {
        signal.throwIfAborted();
        scope(owner);
    };
    check();
    return navigator.locks.request(LOCK, { mode: 'exclusive', ifAvailable: true }, async (lock) => {
        if (!lock) throw new Error('Offline storage is busy in another tab.');
        check();
        const dir = await directory(owner);
        check();
        return run(dir, check);
    });
}
async function verified(file: Blob, p: PinIdentity, check: () => void, progress?: (bytes: number) => void) {
    if (file.size !== p.size || (await sha256OfflineFile(file, check, progress)) !== p.digest)
        throw new Error('Offline content verification failed.');
    check();
}
export async function status(owner: string, p: PinIdentity, signal: AbortSignal): Promise<PinStatus> {
    return locked(owner, signal, async (dir, check) => {
        if (navigator.onLine) await checkServer(owner, signal);
        const all = await entries(dir);
        check();
        const current = all.find((e) => e.name === pinName(p));
        return {
            present: !!current,
            sizeMatches: current?.size === p.size,
            used: all.reduce((sum, e) => sum + Math.max(e.size, e.identity.size), 0),
            versions: all.filter((e) => e.identity.id === p.id),
        };
    });
}
export async function pin(
    owner: string,
    p: PinIdentity,
    signal: AbortSignal,
    progress: (phase: 'download' | 'verify', bytes: number) => void,
    budgetBytes: number = OWNER_BUDGET,
) {
    const effectiveBudget =
        typeof budgetBytes === 'number' && Number.isFinite(budgetBytes)
            ? Math.min(4096 * MiB, Math.max(OWNER_BUDGET, Math.trunc(budgetBytes)))
            : OWNER_BUDGET;
    return locked(owner, signal, async (dir, check) => {
        await checkServer(owner, signal);
        check();
        const name = pinName(p);
        const all = await entries(dir);
        check();
        const old = await existing(dir, name);
        if (old) {
            await verified(old, p, check, (b) => progress('verify', b));
            await checkServer(owner, signal);
            check();
            return;
        }
        const used = all.reduce((sum, e) => sum + Math.max(e.size, e.identity.size), 0);
        if (all.length >= MAX_ENTRIES || used + p.size > effectiveBudget)
            throw new Error('Offline account budget exceeded.');
        const estimate = await navigator.storage.estimate();
        if (
            typeof estimate.quota !== 'number' ||
            typeof estimate.usage !== 'number' ||
            estimate.quota - estimate.usage < p.size + 16 * MiB
        )
            throw new Error('Insufficient browser storage.');
        check();
        const path = '/files/' + p.id + '/download?version=' + p.version;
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
            throw new Error('Verified download unavailable. Prepare server download and retry.');
        }
        check();
        const reader = response.body.getReader();
        let writer: FileSystemWritableFileStream | undefined;
        let created = false,
            complete = false;
        const cancel = () => {
            void reader.cancel().catch(() => {});
        };
        signal.addEventListener('abort', cancel, { once: true });
        try {
            const handle = await dir.getFileHandle(name, { create: true });
            created = true;
            check();
            writer = await handle.createWritable();
            let received = 0;
            while (true) {
                check();
                const next = await reader.read();
                check();
                if (next.done) break;
                received += next.value.byteLength;
                if (received > p.size) throw new Error('Download length changed.');
                await writer.write(next.value as Uint8Array<ArrayBuffer>);
                progress('download', received);
            }
            if (received !== p.size) throw new Error('Incomplete offline download.');
            check();
            await writer.close();
            writer = undefined;
            await verified(await handle.getFile(), p, check, (b) => progress('verify', b));
            // Revalidate online session AND current version before committing
            // the visible result. Other tabs cannot open the file during staging.
            await checkServer(owner, signal);
            check();
            const head = await fetch(path, {
                method: 'HEAD',
                credentials: 'same-origin',
                cache: 'no-store',
                redirect: 'error',
                signal,
            });
            if (head.status !== 200 || head.headers.get('Content-Length') !== String(p.size))
                throw new Error('Current version changed or unavailable.');
            check();
            complete = true;
        } finally {
            signal.removeEventListener('abort', cancel);
            await reader.cancel().catch(() => {});
            reader.releaseLock();
            await writer?.abort().catch(() => {});
            if (created && !complete) await dir.removeEntry(name);
        }
    });
}
// Unpin uses a canonical key derived from the exact selected generation, not
// an arbitrary path. It can remove a partial/corrupt copy without reading it.
export async function unpin(owner: string, p: PinIdentity, signal: AbortSignal) {
    return locked(owner, signal, async (dir, check) => {
        if (navigator.onLine) await checkServer(owner, signal);
        check();
        try {
            await dir.removeEntry(pinName(p));
        } catch (e) {
            if (!isMissing(e)) throw e;
        }
    });
}
export async function exportPin(owner: string, p: PinIdentity, signal: AbortSignal, progress: (bytes: number) => void) {
    return locked(owner, signal, async (dir, check) => {
        if (navigator.onLine) await checkServer(owner, signal);
        check();
        const file = await existing(dir, pinName(p));
        if (!file) throw new Error('Offline copy missing.');
        await verified(file, p, check, progress);
        if (navigator.onLine) await checkServer(owner, signal);
        check();
        return file.slice(0, file.size, 'application/octet-stream');
    });
}
