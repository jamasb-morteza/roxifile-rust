import test from 'node:test';
import assert from 'node:assert/strict';
import { receiveDownload, downloadPath, type SaveHandle } from '../../resources/js/lib/measured-download.ts';

const target = {
    owner: '9007199254740993',
    object_id: '9007199254740995',
    file_id: '7',
    name: 'fixture.bin',
    total_bytes: '6',
};
const headers = {
    'Content-Type': 'application/octet-stream',
    'Content-Disposition': 'attachment; filename="fixture.bin"',
    'Content-Length': '6',
};
function fixture(
    options: {
        status?: number;
        headers?: Record<string, string>;
        data?: number[][];
        owner?: string;
        commitOwner?: string;
        failWrite?: boolean;
        failClose?: boolean;
    } = {},
) {
    const written: number[] = [];
    let closed = 0,
        aborted = 0,
        checks = 0,
        opened = 0,
        downloads = 0;
    const handle: SaveHandle = {
        async createWritable() {
            opened++;
            return new WritableStream<Uint8Array>({
                write(chunk) {
                    if (options.failWrite) throw Error('disk full');
                    written.push(...chunk);
                },
                close() {
                    if (options.failClose) throw Error('commit failed');
                    closed++;
                },
                abort() {
                    aborted++;
                },
            });
        },
    };
    const request = (async (input: string | URL | Request, init?: RequestInit) => {
        init?.signal?.throwIfAborted();
        assert.equal(init?.credentials, 'same-origin');
        assert.equal(init?.redirect, 'error');
        if (input === '/files/offline-owner') {
            checks++;
            return Response.json({
                owner: checks === 1 ? (options.owner ?? target.owner) : (options.commitOwner ?? target.owner),
            });
        }
        assert.equal(input, downloadPath(target));
        downloads++;
        const chunks = (
            options.data ?? [
                [1, 2, 3],
                [4, 5, 6],
            ]
        ).slice();
        const body = new ReadableStream<Uint8Array>({
            pull(c) {
                const chunk = chunks.shift();
                if (chunk) c.enqueue(Uint8Array.from(chunk));
                else c.close();
            },
        });
        return new Response(body, { status: options.status ?? 200, headers: options.headers ?? headers });
    }) as typeof fetch;
    return { handle, request, written, stats: () => ({ closed, aborted, checks, opened, downloads }) };
}

void test('measured download writes incrementally, preserves exact object identity, and closes only after owner recheck', async () => {
    const f = fixture(),
        progress: bigint[] = [];
    await receiveDownload(
        target,
        f.handle,
        new AbortController().signal,
        (n) => progress.push(n),
        () => assert.equal(f.stats().closed, 0),
        f.request,
    );
    assert.deepEqual(progress, [0n, 3n, 6n]);
    assert.deepEqual(f.written, [1, 2, 3, 4, 5, 6]);
    assert.deepEqual(f.stats(), { closed: 1, aborted: 0, checks: 2, opened: 1, downloads: 1 });
    assert.equal(downloadPath(target), '/files/7/download?object=9007199254740995');
    assert.throws(() => downloadPath({ ...target, object_id: '1&x=2' }));
});
void test('invalid response never opens a destination writer', async () => {
    for (const options of [
        { status: 206 },
        { status: 403 },
        { headers: { ...headers, 'Content-Length': '7' } },
        { headers: { ...headers, 'Content-Type': 'text/html' } },
        { headers: { ...headers, 'Content-Encoding': 'gzip' } },
        { headers: { ...headers, 'Content-Disposition': 'inline' } },
    ]) {
        const f = fixture(options);
        await assert.rejects(
            receiveDownload(
                target,
                f.handle,
                new AbortController().signal,
                () => {},
                () => {},
                f.request,
            ),
        );
        assert.equal(f.stats().opened, 0);
    }
});
void test('short and oversized responses abort rather than commit partial content', async () => {
    for (const data of [
        [[1]],
        [
            [1, 2, 3],
            [4, 5, 6, 7],
        ],
    ]) {
        const f = fixture({ data });
        await assert.rejects(
            receiveDownload(
                target,
                f.handle,
                new AbortController().signal,
                () => {},
                () => {},
                f.request,
            ),
        );
        assert.equal(f.stats().aborted, 1);
        assert.equal(f.stats().closed, 0);
    }
});
void test('cancellation and account changes never commit a partial file', async () => {
    const controller = new AbortController(),
        f = fixture();
    await assert.rejects(
        receiveDownload(
            target,
            f.handle,
            controller.signal,
            (n) => {
                if (n === 3n) controller.abort();
            },
            () => {},
            f.request,
        ),
    );
    assert.deepEqual(f.written, [1, 2, 3]);
    assert.equal(f.stats().aborted, 1);
    assert.equal(f.stats().closed, 0);
    const wrong = fixture({ owner: '42' });
    await assert.rejects(
        receiveDownload(
            target,
            wrong.handle,
            new AbortController().signal,
            () => {},
            () => {},
            wrong.request,
        ),
    );
    assert.equal(wrong.stats().downloads, 0);
    const changed = fixture({ commitOwner: '42' });
    await assert.rejects(
        receiveDownload(
            target,
            changed.handle,
            new AbortController().signal,
            () => {},
            () => {},
            changed.request,
        ),
    );
    assert.equal(changed.stats().closed, 0);
    assert.equal(changed.stats().aborted, 1);
});
void test('disk and commit failures cannot report success; retry starts at zero', async () => {
    for (const options of [{ failWrite: true }, { failClose: true }]) {
        const f = fixture(options);
        await assert.rejects(
            receiveDownload(
                target,
                f.handle,
                new AbortController().signal,
                () => {},
                () => {},
                f.request,
            ),
        );
        assert.equal(f.stats().closed, 0);
    }
    const retry = fixture();
    await receiveDownload(
        target,
        retry.handle,
        new AbortController().signal,
        () => {},
        () => {},
        retry.request,
    );
    assert.deepEqual(retry.written, [1, 2, 3, 4, 5, 6]);
});
void test('empty download commits only after exact zero length and owner recheck', async () => {
    const f = fixture({ data: [], headers: { ...headers, 'Content-Length': '0' } });
    await receiveDownload(
        { ...target, total_bytes: '0' },
        f.handle,
        new AbortController().signal,
        () => {},
        () => {},
        f.request,
    );
    assert.equal(f.stats().closed, 1);
    assert.deepEqual(f.written, []);
});
