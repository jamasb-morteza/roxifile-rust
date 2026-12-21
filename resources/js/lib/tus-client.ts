import { parseByteCount } from './byte-units.ts';

export const CHUNK_BYTES = 1024 * 1024;
const VERSION = '1.0.0';
const MAX_ATTEMPTS = 6;
const RESOURCE = /^\/tus\/[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
export class CreationUncertain extends Error {
    constructor() {
        super('Upload creation outcome unknown');
    }
}
export class TusError extends Error {
    readonly status: number;
    readonly delay: number;
    constructor(status: number, delay = 0) {
        super('TUS HTTP ' + status);
        this.status = status;
        this.delay = delay;
    }
}
export function resourcePath(value: string | null): string {
    if (!value || !RESOURCE.test(value)) throw new Error('Invalid upload resource');
    return value;
}
export function blobSize(file: Blob): bigint {
    if (!Number.isSafeInteger(file.size) || file.size < 0) throw new RangeError('Unsafe browser file size');
    return parseByteCount(String(file.size));
}
function b64(bytes: Uint8Array): string {
    return btoa(Array.from(bytes, (b) => String.fromCharCode(b)).join(''));
}
export function metadata(name: string, fingerprint: string, clientId?: string): string {
    return (
        'filename ' +
        b64(new TextEncoder().encode(name)) +
        ',roxifile-fingerprint ' +
        b64(new TextEncoder().encode(fingerprint)) +
        (clientId ? ',roxifile-client-id ' + b64(new TextEncoder().encode(clientId)) : '')
    );
}
function hex(bytes: Uint8Array): string {
    return Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('');
}
// Versioned chain over every fixed-size block. This is a source identity, not
// the provider's independent destination SHA-256 verification.
export async function sourceFingerprint(file: Blob, signal: AbortSignal): Promise<string> {
    const size = blobSize(file);
    let digest = new Uint8Array(
        await crypto.subtle.digest('SHA-256', new TextEncoder().encode('roxifile-source-v1:' + size)),
    );
    for (let offset = 0; offset < file.size; offset += CHUNK_BYTES) {
        signal.throwIfAborted();
        const block = await file.slice(offset, offset + CHUNK_BYTES).arrayBuffer();
        const blockDigest = new Uint8Array(await crypto.subtle.digest('SHA-256', block));
        const combined = new Uint8Array(64);
        combined.set(digest);
        combined.set(blockDigest, 32);
        digest = new Uint8Array(await crypto.subtle.digest('SHA-256', combined));
    }
    signal.throwIfAborted();
    return hex(digest);
}
export function retryDelay(attempt: number, retryAfter: number): number {
    return Math.max(Math.min(30_000, 500 * 2 ** attempt), retryAfter);
}
function delay(ms: number, signal: AbortSignal): Promise<void> {
    signal.throwIfAborted();
    return new Promise((resolve, reject) => {
        const abort = () => {
            clearTimeout(timer);
            reject(signal.reason);
        };
        const timer = setTimeout(() => {
            signal.removeEventListener('abort', abort);
            resolve();
        }, ms);
        signal.addEventListener('abort', abort, { once: true });
    });
}
type Requester = (path: string, init: RequestInit) => Promise<Response>;
export const browserRequest: Requester = async (path, init) => {
    const headers = new Headers(init.headers);
    headers.set('Tus-Resumable', VERSION);
    headers.set('Accept', 'application/json');
    if (init.method !== 'HEAD' && init.method !== 'OPTIONS') {
        const token = document.querySelector<HTMLMetaElement>('meta[name="csrf-token"]')?.content;
        if (!token) throw new TusError(419);
        headers.set('X-CSRF-TOKEN', token);
    }
    return fetch(path, {
        ...init,
        headers,
        credentials: 'same-origin',
        redirect: 'error',
        cache: 'no-store',
        signal: AbortSignal.any([init.signal ?? new AbortController().signal, AbortSignal.timeout(45_000)]),
    });
};
async function requireStatus(response: Response, expected: number): Promise<Response> {
    if (response.status !== expected) {
        const raw = response.headers.get('Retry-After');
        const seconds = raw && /^[0-9]+$/.test(raw) ? Number(raw) : 0;
        const effectiveStatus =
            response.status === 403 && response.headers.get('x-csrf-error') === 'token-mismatch'
                ? 419
                : response.status;
        throw new TusError(effectiveStatus, Number.isFinite(seconds) ? Math.min(seconds * 1000, 3_600_000) : 0);
    }
    if (response.headers.get('Tus-Resumable') !== VERSION) throw new Error('Invalid TUS version response');
    return response;
}
export async function createUpload(
    file: File,
    fingerprint: string,
    connection: string,
    directory: string | null,
    signal: AbortSignal,
    request = browserRequest,
    clientId?: string,
    driveId?: string | null,
    managedDriveId?: string | null,
    recipientId?: string | null,
): Promise<string> {
    const size = blobSize(file);
    if (
        !file.name ||
        file.name.trim() !== file.name ||
        ['.', '..'].includes(file.name) ||
        new TextEncoder().encode(file.name).length > 255 ||
        /[\p{Cc}\\/\u202a-\u202e\u2066-\u2069]/u.test(file.name)
    ) {
        throw new Error('Invalid catalog filename');
    }
    if (recipientId != null && (!driveId || !connection || managedDriveId || !/^[1-9]\d*$/.test(recipientId)))
        throw new Error('Invalid Telegram Drive recipient');
    const capabilities = await request('/tus', { method: 'OPTIONS', signal });
    if (!capabilities.ok || capabilities.headers.get('Tus-Version') !== VERSION) throw new Error('TUS unavailable');
    if (size > parseByteCount(capabilities.headers.get('Tus-Max-Size'))) throw new TusError(413);
    const headers: Record<string, string> = {
        'Upload-Length': size.toString(),
        'Upload-Metadata': metadata(file.name, fingerprint, clientId),
    };
    if (managedDriveId) {
        headers['Roxifile-Managed-Drive'] = managedDriveId;
    } else {
        headers['Roxifile-Telegram-Session'] = connection;
        if (driveId) headers['Roxifile-Telegram-Drive'] = driveId;
        if (recipientId) headers['Roxifile-Telegram-Recipient'] = recipientId;
    }
    if (directory) headers['Roxifile-Directory'] = directory;
    // POST has no idempotency guarantee: never automatically retry it.
    signal.throwIfAborted();
    try {
        const response = await requireStatus(await request('/tus', { method: 'POST', headers, signal }), 201);
        return resourcePath(response.headers.get('Location'));
    } catch (error) {
        // Explicit rejections are not ambiguous. Network errors, 5xx, and
        // malformed successful responses can conceal a committed reservation.
        if (
            error instanceof TusError &&
            [400, 401, 403, 404, 409, 410, 412, 413, 415, 419, 422, 429, 507].includes(error.status)
        )
            throw error;
        throw new CreationUncertain();
    }
}
export async function readOffset(
    path: string,
    size: bigint,
    signal: AbortSignal,
    request = browserRequest,
    fingerprint?: string,
): Promise<bigint> {
    const response = await requireStatus(await request(resourcePath(path), { method: 'HEAD', signal }), 200);
    if (fingerprint !== undefined) {
        const expected = 'roxifile-fingerprint ' + b64(new TextEncoder().encode(fingerprint));
        if (
            !response.headers
                .get('Upload-Metadata')
                ?.split(',')
                .some((entry) => entry.trim() === expected)
        ) {
            throw new Error('Server source identity mismatch');
        }
    }
    const offset = parseByteCount(response.headers.get('Upload-Offset'));
    if (parseByteCount(response.headers.get('Upload-Length')) !== size || offset > size)
        throw new Error('Upload source length mismatch');
    return offset;
}
function retryable(error: unknown): boolean {
    return error instanceof TusError
        ? [408, 409, 423, 429, 500, 502, 503, 504].includes(error.status)
        : error instanceof TypeError || (error instanceof DOMException && error.name === 'TimeoutError');
}
// Capacity failures need an explicit retry after space has been freed.
export function retryableUploadFailure(error: unknown): boolean {
    return retryable(error) || (error instanceof TusError && error.status === 507);
}
type NetworkState = { online: () => boolean; events: EventTarget };
type UploadNetworkOptions = { onOffline?: () => void; network?: NetworkState };

function browserNetwork(): NetworkState | undefined {
    return typeof window === 'undefined' ? undefined : { online: () => navigator.onLine, events: window };
}

async function waitForNetwork(network: NetworkState | undefined, signal: AbortSignal, onOffline?: () => void) {
    signal.throwIfAborted();
    if (!network || network.online()) return;
    onOffline?.();
    await new Promise<void>((resolve, reject) => {
        const cleanup = () => {
            network.events.removeEventListener('online', online);
            signal.removeEventListener('abort', abort);
        };
        const online = () => {
            if (!network.online()) return;
            cleanup();
            resolve();
        };
        const abort = () => {
            cleanup();
            reject(signal.reason);
        };
        network.events.addEventListener('online', online);
        signal.addEventListener('abort', abort, { once: true });
        if (signal.aborted) abort();
        else online();
    });
}

export async function uploadBytes(
    path: string,
    file: Blob,
    signal: AbortSignal,
    onOffset: (offset: bigint) => void,
    onRetry: (ms: number) => void,
    request = browserRequest,
    sleep = delay,
    fingerprint?: string,
    options: UploadNetworkOptions = {},
): Promise<void> {
    resourcePath(path);
    const size = blobSize(file);
    let failures = 0;
    let last = -1n;
    const network = options.network ?? browserNetwork();
    reconcile: while (true) {
        await waitForNetwork(network, signal, options.onOffline);
        signal.throwIfAborted();
        try {
            // A timeout or stale offset always re-enters through HEAD.
            const offset = await readOffset(path, size, signal, request, fingerprint);
            if (offset < last) throw new Error('Server committed offset moved backwards');
            if (offset > last) {
                last = offset;
                failures = 0;
            }
            onOffset(offset);
            if (offset === size) return;
            let cursor = offset;
            while (cursor < size) {
                signal.throwIfAborted();
                const end = cursor + BigInt(CHUNK_BYTES) < size ? cursor + BigInt(CHUNK_BYTES) : size;
                const body = file.slice(Number(cursor), Number(end));
                const checksum = new Uint8Array(await crypto.subtle.digest('SHA-256', await body.arrayBuffer()));
                signal.throwIfAborted();
                if (network && !network.online()) continue reconcile;
                const response = await requireStatus(
                    await request(path, {
                        method: 'PATCH',
                        signal,
                        body,
                        headers: {
                            'Content-Type': 'application/offset+octet-stream',
                            'Upload-Offset': cursor.toString(),
                            'Upload-Checksum': 'sha256 ' + b64(checksum),
                        },
                    }),
                    204,
                );
                const next = parseByteCount(response.headers.get('Upload-Offset'));
                if (next !== end) throw new Error('Unexpected committed offset');
                cursor = next;
                last = cursor;
                failures = 0;
                onOffset(cursor);
            }
            return;
        } catch (error) {
            signal.throwIfAborted();
            if (!retryable(error)) throw error;
            // Offline transport errors do not consume the online retry budget.
            // HTTP Retry-After still applies to explicit server responses.
            if (!(error instanceof TusError) && network && !network.online()) continue reconcile;
            if (failures >= MAX_ATTEMPTS) throw error;
            const ms = retryDelay(failures++, error instanceof TusError ? error.delay : 0);
            onRetry(ms);
            await sleep(ms, signal);
        }
    }
}
export async function terminateUpload(path: string, signal: AbortSignal, request = browserRequest): Promise<void> {
    await requireStatus(await request(resourcePath(path), { method: 'DELETE', signal }), 204);
}
export async function withTransferLock<T>(name: string, signal: AbortSignal, task: () => Promise<T>): Promise<T> {
    if (!navigator.locks) throw new Error('Browser transfer coordination unavailable');
    return navigator.locks.request('roxifile-transfer:' + name, { ifAvailable: true }, async (lock) => {
        signal.throwIfAborted();
        if (!lock) throw new TusError(423);
        return task();
    });
}
export function progress(bytes: string, total: string, verified: boolean): number {
    const n = parseByteCount(bytes),
        d = parseByteCount(total);
    if (n > d) throw new RangeError('Invalid progress');
    if (verified && n === d) return 100;
    return d === 0n ? 0 : Math.min(99, Number((n * 100n) / d));
}
