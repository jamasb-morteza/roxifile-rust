import assert from 'node:assert/strict';
import { test } from 'node:test';
import {
    CHUNK_BYTES,
    createUpload,
    CreationUncertain,
    metadata,
    progress,
    readOffset,
    resourcePath,
    retryDelay,
    retryableUploadFailure,
    sourceFingerprint,
    terminateUpload,
    TusError,
    uploadBytes,
} from '../../resources/js/lib/tus-client.ts';

const path = '/tus/01234567-89ab-cdef-0123-456789abcdef';
const signal = () => new AbortController().signal;
const answer = (status: number, headers: Record<string, string> = {}) =>
    new Response(null, { status, headers: { 'Tus-Resumable': '1.0.0', ...headers } });
const head = (offset: bigint, size: bigint, hash?: string) =>
    answer(200, {
        'Upload-Offset': String(offset),
        'Upload-Length': String(size),
        ...(hash ? { 'Upload-Metadata': metadata('a', hash) } : {}),
    });
void test('fingerprint covers every bounded block and size', async () => {
    const a = new Blob([new Uint8Array(CHUNK_BYTES), new Uint8Array([1])]);
    const b = new Blob([new Uint8Array(CHUNK_BYTES), new Uint8Array([2])]);
    const digest = await sourceFingerprint(a, signal());
    assert.match(digest, /^[0-9a-f]{64}$/);
    assert.equal(digest, await sourceFingerprint(a, signal()));
    assert.notEqual(digest, await sourceFingerprint(b, signal()));
    assert.notEqual(digest, await sourceFingerprint(a.slice(0, CHUNK_BYTES), signal()));
});
void test('reconciles an ambiguous committed PATCH through HEAD, with bounded chunks', async () => {
    const file = new Blob([new Uint8Array(CHUNK_BYTES + 3)]);
    let committed = 0n,
        heads = 0,
        patches = 0;
    const offsets: bigint[] = [],
        delays: number[] = [];
    await uploadBytes(
        path,
        file,
        signal(),
        (n) => offsets.push(n),
        (n) => delays.push(n),
        async (_path, init) => {
            if (init.method === 'HEAD') {
                heads++;
                return head(committed, BigInt(file.size));
            }
            patches++;
            const body = init.body as Blob;
            assert.ok(body.size <= CHUNK_BYTES);
            assert.equal(new Headers(init.headers).get('Upload-Offset'), String(committed));
            const digest = new Uint8Array(await crypto.subtle.digest('SHA-256', await body.arrayBuffer()));
            assert.equal(
                new Headers(init.headers).get('Upload-Checksum'),
                'sha256 ' + Buffer.from(digest).toString('base64'),
            );
            committed += BigInt(body.size);
            if (patches === 1) throw new TypeError('connection reset after commit');
            return answer(204, { 'Upload-Offset': String(committed) });
        },
        async () => {},
    );
    assert.equal(heads, 2);
    assert.equal(patches, 2);
    assert.deepEqual(offsets, [0n, BigInt(CHUNK_BYTES), BigInt(file.size)]);
    assert.deepEqual(delays, [500]);
});
void test('409 and 429 use authoritative offsets and bounded retry', async () => {
    const file = new Blob(['abcd']);
    let attempts = 0;
    const delays: number[] = [];
    await uploadBytes(
        path,
        file,
        signal(),
        () => {},
        (ms) => delays.push(ms),
        async (_path, init) => {
            if (init.method === 'HEAD') return head(0n, 4n);
            if (++attempts === 1) return answer(409);
            if (attempts === 2) return answer(429, { 'Retry-After': '2' });
            return answer(204, { 'Upload-Offset': '4' });
        },
        async () => {},
    );
    assert.deepEqual(delays, [500, 2000]);
    assert.equal(retryDelay(100, 0), 30000);
    let errors = 0;
    await assert.rejects(
        uploadBytes(
            path,
            file,
            signal(),
            () => {},
            () => {},
            async (_p, init) => {
                if (init.method === 'HEAD') return head(0n, 4n);
                errors++;
                return answer(503);
            },
            async () => {},
        ),
        TusError,
    );
    assert.equal(errors, 7);
});
void test('manual retry includes capacity failures but excludes permanent failures', () => {
    for (const status of [408, 409, 423, 429, 500, 502, 503, 504, 507])
        assert.equal(retryableUploadFailure(new TusError(status)), true, String(status));
    for (const status of [400, 401, 403, 404, 410, 412, 413, 419, 422, 460])
        assert.equal(retryableUploadFailure(new TusError(status)), false, String(status));
    assert.equal(retryableUploadFailure(new Error('Server source identity mismatch')), false);
});

void test('wrong source identity and unsafe offsets fail closed', async () => {
    await assert.rejects(
        readOffset(path, 4n, signal(), async () => head(0n, 4n, 'wrong'), 'right'),
        /source identity/,
    );
    await assert.rejects(
        readOffset(path, 4n, signal(), async () => head(5n, 4n)),
        /length mismatch/,
    );
    await assert.rejects(
        readOffset(path, 4n, signal(), async () => head(0n, 5n)),
        /length mismatch/,
    );
    assert.throws(() => resourcePath('https://example.com' + path));
    assert.equal(progress('9007199254740993', '9007199254740993', false), 99);
    assert.equal(progress('9223372036854775807', '9223372036854775807', true), 100);
    assert.equal(progress('0', '0', true), 100);
});
void test('POST is not retried; storage and directory identity are passed unchanged', async () => {
    let calls = 0;
    await assert.rejects(
        createUpload(
            new File(['a'], 'فایل.txt'),
            'a'.repeat(64),
            '9007199254740993',
            '9007199254740994',
            signal(),
            async (_p, init) => {
                calls++;
                if (init.method === 'OPTIONS') return answer(200, { 'Tus-Version': '1.0.0', 'Tus-Max-Size': '4' });
                const h = new Headers(init.headers);
                assert.equal(h.get('Roxifile-Telegram-Session'), '9007199254740993');
                assert.equal(h.get('Roxifile-Directory'), '9007199254740994');
                throw new TypeError('ambiguous create');
            },
        ),
        CreationUncertain,
    );
    assert.equal(calls, 2);
});
void test('managed Quick Drive sends only managed destination header and directory', async () => {
    let calls = 0;
    await assert.rejects(
        createUpload(
            new File(['a'], 'file.txt'),
            'b'.repeat(64),
            '',
            '9007199254740994',
            signal(),
            async (_p, init) => {
                calls++;
                if (init.method === 'OPTIONS') return answer(200, { 'Tus-Version': '1.0.0', 'Tus-Max-Size': '4' });
                const h = new Headers(init.headers);
                assert.equal(h.get('Roxifile-Managed-Drive'), '9007199254740995');
                assert.equal(h.has('Roxifile-Telegram-Session'), false);
                assert.equal(h.has('Roxifile-Telegram-Drive'), false);
                assert.equal(h.get('Roxifile-Directory'), '9007199254740994');
                throw new TypeError('ambiguous create');
            },
            'client',
            'personal-drive-must-not-leak',
            '9007199254740995',
        ),
        CreationUncertain,
    );
    assert.equal(calls, 2);
});
void test('cancellation and interruption do not issue extra PATCH requests', async () => {
    const controller = new AbortController();
    let patches = 0;
    await assert.rejects(
        uploadBytes(
            path,
            new Blob(['a']),
            controller.signal,
            () => {},
            () => {},
            async (_p, init) => {
                if (init.method === 'HEAD') return head(0n, 1n);
                patches++;
                controller.abort();
                throw new TypeError('disconnected');
            },
            async () => {},
        ),
    );
    assert.equal(patches, 1);
    await terminateUpload(path, signal(), async (p, init) => {
        assert.equal(p, path);
        assert.equal(init.method, 'DELETE');
        return answer(204);
    });
});

void test('offline transport failures wait for reconnection and reconcile without consuming retry budget', async () => {
    const file = new Blob([new Uint8Array(CHUNK_BYTES + 3)]);
    let online = true;
    const events = new EventTarget();
    let committed = 0n;
    let offlineWaits = 0;
    let heads = 0;
    const patches: bigint[] = [];
    const retries: number[] = [];
    await uploadBytes(
        path,
        file,
        signal(),
        () => {},
        (ms) => retries.push(ms),
        async (_path, init) => {
            assert.equal(online, true, 'no requests while offline');
            if (init.method === 'HEAD') {
                heads++;
                return head(committed, BigInt(file.size));
            }
            patches.push(BigInt(new Headers(init.headers).get('Upload-Offset')!));
            if (patches.length === 1) {
                committed = BigInt(CHUNK_BYTES);
                online = false;
                throw new TypeError('connection lost after server commit');
            }
            committed += BigInt((init.body as Blob).size);
            return answer(204, { 'Upload-Offset': String(committed) });
        },
        async () => {
            throw new Error('offline must not consume backoff');
        },
        undefined,
        {
            network: { online: () => online, events },
            onOffline: () => {
                offlineWaits++;
                queueMicrotask(() => {
                    events.dispatchEvent(new Event('online'));
                    assert.equal(online, false);
                    online = true;
                    events.dispatchEvent(new Event('online'));
                });
            },
        },
    );
    assert.equal(offlineWaits, 1);
    assert.equal(heads, 2);
    assert.deepEqual(patches, [0n, BigInt(CHUNK_BYTES)]);
    assert.deepEqual(retries, []);
    assert.equal(committed, BigInt(file.size));
});

void test('offline wait is abortable without issuing requests', async () => {
    const controller = new AbortController();
    const events = new EventTarget();
    let calls = 0;
    await assert.rejects(
        uploadBytes(
            path,
            new Blob(['a']),
            controller.signal,
            () => {},
            () => {},
            async () => {
                calls++;
                throw new Error('unexpected request');
            },
            undefined,
            undefined,
            { network: { online: () => false, events }, onOffline: () => controller.abort() },
        ),
        { name: 'AbortError' },
    );
    events.dispatchEvent(new Event('online'));
    assert.equal(calls, 0);
});

void test('timeout re-enters HEAD and backwards committed offset fails closed', async () => {
    const file = new Blob([new Uint8Array(CHUNK_BYTES + 3)]);
    let heads = 0;
    let patches = 0;
    const offsets: bigint[] = [];
    await assert.rejects(
        uploadBytes(
            path,
            file,
            signal(),
            (n) => offsets.push(n),
            () => {},
            async (_p, init) => {
                if (init.method === 'HEAD') {
                    heads++;
                    return head(heads === 1 ? 0n : 1n, BigInt(file.size));
                }
                if (++patches === 1) return answer(204, { 'Upload-Offset': String(CHUNK_BYTES) });
                throw new DOMException('request timed out', 'TimeoutError');
            },
            async () => {},
        ),
        /moved backwards/,
    );
    assert.equal(heads, 2);
    assert.equal(patches, 2);
    assert.deepEqual(offsets, [0n, BigInt(CHUNK_BYTES)]);
});

void test('507 stops automatic PATCH retries and explicit retry resumes at authoritative offset', async () => {
    const file = new Blob(['abcd']);
    let capacity = false;
    let offset = 2n;
    let patches = 0;
    let heads = 0;
    const request = async (_path: string, init: RequestInit) => {
        if (init.method === 'HEAD') {
            heads++;
            return head(offset, 4n);
        }
        patches++;
        assert.equal(new Headers(init.headers).get('Upload-Offset'), '2');
        assert.equal(await (init.body as Blob).text(), 'cd');
        if (!capacity) return answer(507);
        offset = 4n;
        return answer(204, { 'Upload-Offset': '4' });
    };
    const run = () =>
        uploadBytes(
            path,
            file,
            signal(),
            () => {},
            () => {
                throw new Error('507 must not trigger automatic retry');
            },
            request,
        );
    await assert.rejects(run(), (e: unknown) => e instanceof TusError && e.status === 507 && retryableUploadFailure(e));
    assert.equal(patches, 1);
    assert.equal(offset, 2n);
    capacity = true;
    await run();
    assert.equal(heads, 2);
    assert.equal(patches, 2);
    assert.equal(offset, 4n);
});

void test('recipient header requires a manually selected personal drive and exact decimal identifier', async () => {
    const file = new File(['a'], 'example.txt');
    const create = (drive: string | null, managed: string | null, id: string) =>
        createUpload(
            file,
            'f'.repeat(64),
            '9',
            null,
            signal(),
            async (_url, init) => {
                if (init.method === 'OPTIONS') return answer(200, { 'Tus-Version': '1.0.0', 'Tus-Max-Size': '4' });
                const headers = new Headers(init.headers);
                assert.equal(headers.get('Roxifile-Telegram-Drive'), '22');
                assert.equal(headers.get('Roxifile-Telegram-Recipient'), '9007199254740993');
                return answer(201, { Location: path });
            },
            undefined,
            drive,
            managed,
            id,
        );
    assert.equal(await create('22', null, '9007199254740993'), path);
    await assert.rejects(create(null, null, '123'), /recipient/);
    await assert.rejects(create('22', '33', '123'), /recipient/);
    await assert.rejects(create('22', null, '-123'), /recipient/);
});
