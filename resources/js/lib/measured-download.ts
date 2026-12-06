import { parseByteCount } from './byte-units.ts';

export type DownloadTarget = { owner: string; object_id: string; file_id: string; name: string; total_bytes: string };
export type SaveHandle = {
    createWritable(options?: { keepExistingData?: boolean; mode?: 'exclusive' }): Promise<WritableStream<Uint8Array>>;
};
type Picker = (options: { suggestedName: string }) => Promise<SaveHandle>;

export function savePicker(): Picker | undefined {
    if (typeof window === 'undefined' || !window.isSecureContext) return undefined;
    const picker = (window as Window & { showSaveFilePicker?: Picker }).showSaveFilePicker;
    return typeof picker === 'function' ? picker.bind(window) : undefined;
}

function id(value: string) {
    if (parseByteCount(value) === 0n) throw new RangeError('Invalid download identity');
    return value;
}

export function downloadPath(target: DownloadTarget) {
    id(target.owner);
    return '/files/' + id(target.file_id) + '/download?object=' + id(target.object_id);
}

export async function assertDownloadOwner(owner: string, signal: AbortSignal, request: typeof fetch = fetch) {
    signal.throwIfAborted();
    const response = await request('/files/offline-owner', {
        credentials: 'same-origin',
        cache: 'no-store',
        redirect: 'error',
        signal: AbortSignal.any([signal, AbortSignal.timeout(15000)]),
        headers: { Accept: 'application/json' },
    });
    if (!response.ok || (await response.json()).owner !== owner) throw new Error('Account verification failed');
    signal.throwIfAborted();
}

// Read at most one network chunk ahead of the destination writer. No Blob,
// ArrayBuffer of the full file, localStorage, or persistent file handle.
export async function receiveDownload(
    target: DownloadTarget,
    handle: SaveHandle,
    signal: AbortSignal,
    onBytes: (received: bigint) => void,
    beforeCommit: () => void,
    request: typeof fetch = fetch,
) {
    const path = downloadPath(target);
    const total = parseByteCount(target.total_bytes);
    await assertDownloadOwner(target.owner, signal, request);
    const response = await request(path, { credentials: 'same-origin', cache: 'no-store', redirect: 'error', signal });
    let reader: ReadableStreamDefaultReader<Uint8Array> | undefined;
    let writer: WritableStreamDefaultWriter<Uint8Array> | undefined;
    let committed = false;
    try {
        signal.throwIfAborted();
        const length = response.headers.get('Content-Length');
        if (
            response.status !== 200 ||
            !response.body ||
            response.headers.get('Content-Type')?.split(';')[0].trim() !== 'application/octet-stream' ||
            !/^attachment(?:;|$)/i.test(response.headers.get('Content-Disposition') ?? '') ||
            !['', 'identity'].includes((response.headers.get('Content-Encoding') ?? '').toLowerCase()) ||
            length === null ||
            parseByteCount(length) !== total
        ) {
            throw new Error('Unexpected download response');
        }
        reader = response.body.getReader();
        const stream = await handle.createWritable({ keepExistingData: false, mode: 'exclusive' });
        writer = stream.getWriter();
        let received = 0n;
        onBytes(received);
        while (true) {
            signal.throwIfAborted();
            const { done, value } = await reader.read();
            signal.throwIfAborted();
            if (done) break;
            received += BigInt(value.byteLength);
            if (received > total) throw new Error('Download exceeded expected length');
            await writer.write(value);
            signal.throwIfAborted();
            onBytes(received);
        }
        if (received !== total) throw new Error('Incomplete download');
        await assertDownloadOwner(target.owner, signal, request);
        signal.throwIfAborted();
        // Closing the file is the commit boundary; no cancellation claim after this.
        beforeCommit();
        await writer.close();
        committed = true;
    } finally {
        if (!committed) {
            // Cancel both ends even if one cleanup rejects; never close a partial file.
            await Promise.allSettled([reader ? reader.cancel() : response.body?.cancel(), writer?.abort()]);
        }
        reader?.releaseLock();
        writer?.releaseLock();
    }
}
