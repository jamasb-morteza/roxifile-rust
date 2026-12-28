import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { test } from 'node:test';
import {
    filterProtectedItems,
    stripProtectedPredicatesForServer,
} from '../../resources/js/lib/protected-metadata-search.ts';
import {
    decryptProtectedIndex,
    decryptedFilename,
    encryptFileForVault,
    getProtectedTusReceipt,
    isEncryptedCatalogEntry,
    listProtectedIndexEntries,
    registerProtectedTusUpload,
    removeProtectedTusReceipt,
    saveProtectedIndexEntry,
    saveProtectedTusReceipt,
} from '../../resources/js/lib/protected-transfer.ts';
import { resumeProtectedUpload } from '../../resources/js/lib/protected-tus-resume.ts';
import { ROXIF001_MIME, createVault, unlockVault, type VaultContext } from '../../resources/js/lib/roxif001-crypto.ts';
import { CHUNK_BYTES } from '../../resources/js/lib/tus-client.ts';

function memoryStorage(): Storage {
    const map = new Map<string, string>();
    return {
        get length() {
            return map.size;
        },
        clear: () => map.clear(),
        getItem: (key) => map.get(key) ?? null,
        key: (index) => Array.from(map.keys())[index] ?? null,
        removeItem: (key) => {
            map.delete(key);
        },
        setItem: (key, value) => {
            map.set(key, String(value));
        },
    };
}

const sha256Hex = (data: Uint8Array) => createHash('sha256').update(data).digest('hex');

void test('encryptFileForVault, registerProtectedTusUpload, interrupted resumeProtectedUpload, and re-encrypt refusal', async () => {
    const context: VaultContext = { userId: 7, connectionId: 12 };
    const { key: vaultKey } = await createVault('vault-pass-1234', context);
    const raw = new Uint8Array(CHUNK_BYTES + 256);
    for (let i = 0; i < raw.length; i++) raw[i] = (i * 17 + 3) & 0xff;
    const plainFile = new File([raw], 'quarterly-report.pdf', { type: 'application/pdf' });

    const bundle = await encryptFileForVault(plainFile, vaultKey, context, {
        tags: ['finance', 'q4'],
        description: 'Confidential board pack',
    });
    assert.equal(isEncryptedCatalogEntry(bundle.encryptedFile), true);
    assert.equal(bundle.encryptedFile.type, ROXIF001_MIME);
    assert.equal(bundle.encryptedFile.name, `protected-${bundle.identity.slice(0, 16)}.roxif`);
    assert.equal(bundle.encryptedFile.name.includes('quarterly-report'), false);
    assert.equal(decryptedFilename('quarterly-report.pdf.roxif'), 'quarterly-report.pdf');
    assert.equal(bundle.headerBase64.length, 88);

    const tusPath = '/tus/11111111-2222-4333-8444-555555555555';
    const receipt = await registerProtectedTusUpload(
        {
            length: bundle.encryptedFile.size,
            connectionId: 12,
            directoryId: '9',
            filename: 'opaque_id_1',
            encryptionHeaderBase64: bundle.headerBase64,
            expectedSha256: bundle.expectedSha256,
            protectedMetadata: bundle.metadataEnvelope,
        },
        async (url, init) => {
            assert.equal(url, '/tus/register');
            assert.equal(init.method, 'POST');
            assert.equal(new Headers(init.headers).get('Tus-Resumable'), '1.0.0');
            assert.equal(typeof init.body, 'string');
            const parsed = JSON.parse(init.body as string) as Record<string, unknown>;
            assert.equal(parsed.connection_id, 12);
            assert.equal(parsed.directory_id, 9);
            assert.equal(parsed.expected_sha256, bundle.expectedSha256);
            assert.equal(parsed.encryption_header, bundle.headerBase64);
            assert.ok(parsed.protected_metadata);
            return new Response(null, { status: 201, headers: { Location: tusPath } });
        },
    );
    assert.deepEqual(receipt, {
        path: tusPath,
        length: String(bundle.encryptedFile.size),
        sha256: bundle.expectedSha256,
    });

    // Stateful protected TUS server simulating mid-upload abort after first PATCH.
    const serverBuf = new Uint8Array(bundle.encryptedFile.size);
    let serverOffset = 0;
    let patchCount = 0;
    const abortCtrl = new AbortController();

    const server = async (_url: string, init: RequestInit): Promise<Response> => {
        const headers = new Headers(init.headers);
        assert.equal(headers.get('Roxifile-Ciphertext-SHA256'), receipt.sha256);
        if (init.method === 'HEAD') {
            return new Response(null, {
                status: 200,
                headers: {
                    'Tus-Resumable': '1.0.0',
                    'Upload-Length': String(serverBuf.length),
                    'Upload-Offset': String(serverOffset),
                    'Roxifile-Committed-SHA256': sha256Hex(serverBuf.subarray(0, serverOffset)),
                    ...(serverOffset === serverBuf.length ? { 'Roxifile-Protected-Integrity': 'sha256-verified' } : {}),
                },
            });
        }
        if (init.method === 'PATCH') {
            const offset = Number(headers.get('Upload-Offset'));
            assert.equal(offset, serverOffset);
            assert.equal(headers.get('Roxifile-Committed-SHA256'), sha256Hex(serverBuf.subarray(0, serverOffset)));
            const chunk = new Uint8Array(await (init.body as Blob).arrayBuffer());
            serverBuf.set(chunk, serverOffset);
            serverOffset += chunk.length;
            patchCount += 1;
            if (patchCount === 1) abortCtrl.abort(new Error('network drop'));
            return new Response(null, {
                status: 204,
                headers: {
                    'Tus-Resumable': '1.0.0',
                    'Upload-Offset': String(serverOffset),
                    ...(serverOffset === serverBuf.length ? { 'Roxifile-Protected-Integrity': 'sha256-verified' } : {}),
                },
            });
        }
        return new Response(null, { status: 405 });
    };

    await assert.rejects(() =>
        resumeProtectedUpload(
            receipt,
            bundle.encryptedFile,
            abortCtrl.signal,
            () => {},
            () => {},
            server,
        ),
    );
    assert.ok(serverOffset > 0 && serverOffset < serverBuf.length);

    // Re-encrypting the same plaintext creates different salt/IV and MUST be refused before network I/O.
    const freshBundle = await encryptFileForVault(plainFile, vaultKey, context);
    await assert.rejects(
        () =>
            resumeProtectedUpload(
                receipt,
                freshBundle.encryptedFile,
                new AbortController().signal,
                () => {},
                () => {},
                server,
            ),
        /source identity mismatch/,
    );

    // Resuming with the original immutable ciphertext completes with exact SHA-256 verification.
    await resumeProtectedUpload(
        receipt,
        bundle.encryptedFile,
        new AbortController().signal,
        () => {},
        () => {},
        server,
    );
    assert.equal(serverOffset, bundle.encryptedFile.size);
    assert.equal(sha256Hex(serverBuf), bundle.expectedSha256);
});

void test('ProtectedIndexStore keeps zero plaintext in storage and feeds local filterProtectedItems after unlock', async () => {
    const storage = memoryStorage();
    const context: VaultContext = { userId: 7, connectionId: 12, scope: 'managed_drive' };
    const { envelope, key: vaultKey } = await createVault('vault-pass-5678', context);
    const secretFile = new File([new TextEncoder().encode('super secret payload')], 'payroll-2026.csv', {
        type: 'text/csv',
    });
    const bundle = await encryptFileForVault(secretFile, vaultKey, context, {
        tags: ['hr', 'confidential'],
        description: 'Annual salary sheet',
    });

    saveProtectedIndexEntry(
        '7',
        {
            id: 'entry-1',
            scope: 'managed_drive',
            connectionId: 12,
            identity: bundle.identity,
            sizeBytes: secretFile.size,
            updatedAtUnix: 1_765_000_000,
            envelope: bundle.metadataEnvelope,
        },
        storage,
    );

    const serialized = storage.getItem('roxifile.protected-index.v1.7') ?? '';
    assert.equal(serialized.includes('payroll-2026'), false);
    assert.equal(serialized.includes('confidential'), false);
    assert.equal(serialized.includes('Annual salary'), false);
    assert.equal(listProtectedIndexEntries('7', storage).length, 1);

    // Locked state reveals zero plaintext and lists the locked context.
    const locked = await decryptProtectedIndex('7', () => null, storage);
    assert.equal(locked.items.length, 0);
    assert.deepEqual(locked.lockedContexts, [{ scope: 'managed_drive', connectionId: 12 }]);

    // After re-unlocking with vault password, local search matches name, tag, and description.
    const reopenedKey = await unlockVault(envelope, 'vault-pass-5678', context);
    const unlocked = await decryptProtectedIndex(
        '7',
        (ctx) => (ctx.scope === 'managed_drive' && ctx.connectionId === 12 ? reopenedKey : null),
        storage,
    );
    assert.equal(unlocked.lockedContexts.length, 0);
    assert.equal(filterProtectedItems(unlocked.items, { q: 'payroll', tags: ['hr'] }).length, 1);
    assert.equal(filterProtectedItems(unlocked.items, { q: 'unrelated' }).length, 0);

    const stripped = stripProtectedPredicatesForServer({
        q: 'payroll',
        tags: ['hr'],
        description: 'Annual salary',
        sort: 'updated',
        direction: 'desc',
    });
    assert.equal('q' in stripped, false);
    assert.equal('tags' in stripped, false);
    assert.equal(stripped.sort, 'updated');

    // Receipt store roundtrip.
    const tusPath = '/tus/aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee';
    saveProtectedTusReceipt(
        '7',
        { path: tusPath, length: '1234', sha256: bundle.identity, stageId: 'stage-1', updatedAtUnix: 1_765_000_000 },
        storage,
    );
    assert.equal(getProtectedTusReceipt('7', tusPath, storage)?.stageId, 'stage-1');
    removeProtectedTusReceipt('7', tusPath, storage);
    assert.equal(getProtectedTusReceipt('7', tusPath, storage), null);
});
