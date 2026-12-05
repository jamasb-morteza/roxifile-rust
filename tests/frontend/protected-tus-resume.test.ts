import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { test } from 'node:test';
import { resumeProtectedUpload } from '../../resources/js/lib/protected-tus-resume.ts';
import { CHUNK_BYTES } from '../../resources/js/lib/tus-client.ts';

const path = '/tus/01234567-89ab-cdef-0123-456789abcdef';
const signal = () => new AbortController().signal;
const bytes = new Uint8Array(CHUNK_BYTES + 81);
bytes.set(new TextEncoder().encode('ROXIF001'));
bytes.fill(5, 64);
const source = new Blob([bytes]);
const hash = (data: Uint8Array) => createHash('sha256').update(data).digest('hex');
const receipt = { path, length: String(bytes.length), sha256: hash(bytes) };
const head = (offset: number, digest = hash(bytes.subarray(0, offset)), verified = true) =>
    new Response(null, {
        status: 200,
        headers: {
            'Tus-Resumable': '1.0.0',
            'Upload-Length': String(bytes.length),
            'Upload-Offset': String(offset),
            'Roxifile-Committed-SHA256': digest,
            ...(offset === bytes.length && verified ? { 'Roxifile-Protected-Integrity': 'sha256-verified' } : {}),
        },
    });

void test('reselected ciphertext with identical size and header but different bytes is rejected before network', async () => {
    const other = bytes.slice();
    other[other.length - 1] ^= 1;
    let calls = 0;
    await assert.rejects(
        resumeProtectedUpload(
            receipt,
            new Blob([other]),
            signal(),
            () => {},
            () => {},
            async () => {
                calls++;
                return head(0);
            },
        ),
        /source identity mismatch/,
    );
    assert.equal(calls, 0);
});

void test('committed prefix mismatch rejects resume before PATCH', async () => {
    let calls = 0;
    await assert.rejects(
        resumeProtectedUpload(
            receipt,
            source,
            signal(),
            () => {},
            () => {},
            async (_p, init) => {
                calls++;
                assert.equal(init.method, 'HEAD');
                assert.equal(new Headers(init.headers).get('Roxifile-Ciphertext-SHA256'), receipt.sha256);
                return head(70, '0'.repeat(64));
            },
        ),
        /prefix mismatch/,
    );
    assert.equal(calls, 1);
});

void test('identical ciphertext resumes after a lost response and checks exact prefix on each request', async () => {
    let committed = 73,
        heads = 0,
        patches = 0;
    const offsets: bigint[] = [];
    await resumeProtectedUpload(
        receipt,
        source,
        signal(),
        (n) => offsets.push(n),
        () => {},
        async (p, init) => {
            assert.equal(p, path);
            const headers = new Headers(init.headers);
            assert.equal(headers.get('Roxifile-Ciphertext-SHA256'), receipt.sha256);
            if (init.method === 'HEAD') {
                heads++;
                return head(committed);
            }
            assert.equal(headers.get('Upload-Offset'), String(committed));
            assert.equal(headers.get('Roxifile-Committed-SHA256'), hash(bytes.subarray(0, committed)));
            const body = new Uint8Array(await (init.body as Blob).arrayBuffer());
            assert.deepEqual(body, bytes.subarray(committed, committed + body.length));
            assert.equal(
                headers.get('Upload-Checksum'),
                'sha256 ' + createHash('sha256').update(body).digest('base64'),
            );
            committed += body.length;
            if (++patches === 1) throw new TypeError('response lost after commit');
            return new Response(null, {
                status: 204,
                headers: {
                    'Tus-Resumable': '1.0.0',
                    'Upload-Offset': String(committed),
                    'Roxifile-Protected-Integrity': 'sha256-verified',
                },
            });
        },
        async () => {},
    );
    assert.equal(heads, 2);
    assert.equal(patches, 2);
    assert.equal(committed, bytes.length);
    assert.deepEqual(offsets, [73n, BigInt(73 + CHUNK_BYTES), BigInt(bytes.length)]);
});

void test('complete HEAD and final PATCH must carry the full verification receipt', async () => {
    await assert.rejects(
        resumeProtectedUpload(
            receipt,
            source,
            signal(),
            () => {},
            () => {},
            async () => head(bytes.length, receipt.sha256, false),
        ),
        /Missing complete/,
    );
    await assert.rejects(
        resumeProtectedUpload(
            receipt,
            source,
            signal(),
            () => {},
            () => {},
            async (_p, init) =>
                init.method === 'HEAD'
                    ? head(bytes.length - 1)
                    : new Response(null, {
                          status: 204,
                          headers: { 'Tus-Resumable': '1.0.0', 'Upload-Offset': String(bytes.length) },
                      }),
        ),
        /Missing complete/,
    );
});

void test('reconciliation never accepts a backwards offset', async () => {
    let heads = 0;
    await assert.rejects(
        resumeProtectedUpload(
            receipt,
            source,
            signal(),
            () => {},
            () => {},
            async (_p, init) => {
                if (init.method === 'HEAD') return head(++heads === 1 ? 73 : 72);
                throw new TypeError('lost connection');
            },
            async () => {},
        ),
        /offset changed/,
    );
});
