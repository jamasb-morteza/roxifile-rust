import assert from 'node:assert/strict';
import test from 'node:test';
import {
    ROXIF001_CHUNK_SIZE,
    ROXIF001_HEADER_SIZE,
    changeVaultPassword,
    computeDeviceProofDigest,
    createRecoveryKit,
    createSharingDeviceKey,
    createVault,
    decryptContents,
    decryptMetadata,
    encryptContents,
    encryptMetadata,
    encryptedSize,
    exportPublicKeySpkiBase64,
    importPublicKeySpkiBase64,
    parseRoxif001Header,
    readRecoveryKit,
    sharingDeviceFingerprint,
    unlockVault,
    unwrapAndDecryptSharedFile,
    wrapSharedFileKey,
    type VaultContext,
} from '../../resources/js/lib/roxif001-crypto.ts';

const context: VaultContext = { userId: 42, connectionId: 7 };
const otherContext: VaultContext = { userId: 42, connectionId: 8 };

void test('encryptedSize computes exact ROXIF001 overhead for empty, sub-chunk, and multi-chunk files', () => {
    assert.equal(encryptedSize(0), 64 + 16);
    assert.equal(encryptedSize(100), 64 + 100 + 16);
    assert.equal(encryptedSize(ROXIF001_CHUNK_SIZE), 64 + ROXIF001_CHUNK_SIZE + 16);
    assert.equal(encryptedSize(ROXIF001_CHUNK_SIZE + 1), 64 + ROXIF001_CHUNK_SIZE + 1 + 32);
    assert.throws(() => encryptedSize(-1));
});

void test('vault creation, password unlock, recovery kit unlock, and password rotation succeed while wrong credentials fail', async () => {
    const created = await createVault('correct-horse-battery-staple', context);
    assert.equal(created.envelope.iterations, 600_000);

    const unlockedByPass = await unlockVault(created.envelope, 'correct-horse-battery-staple', context);
    assert.equal(unlockedByPass.extractable, false);

    await assert.rejects(() => unlockVault(created.envelope, 'wrong-password-1234', context));
    await assert.rejects(() => unlockVault(created.envelope, 'correct-horse-battery-staple', otherContext));

    const kit = await createRecoveryKit(created.envelope, 'correct-horse-battery-staple', context);
    const recoveredSecret = readRecoveryKit(JSON.stringify(kit), context);
    const unlockedByRecovery = await unlockVault(kit.envelope, recoveredSecret, context, true);
    assert.equal(unlockedByRecovery.algorithm.name, 'HKDF');

    const rotated = await changeVaultPassword(
        created.envelope,
        'correct-horse-battery-staple',
        'brand-new-strong-passphrase',
        context,
    );
    await assert.rejects(() => unlockVault(rotated, 'correct-horse-battery-staple', context));
    const unlockedNew = await unlockVault(rotated, 'brand-new-strong-passphrase', context);
    assert.equal(unlockedNew.algorithm.name, 'HKDF');
});

void test('ROXIF001 contents encryption handles 0-byte and multi-chunk payloads and rejects tampering', async () => {
    const { key } = await createVault('vault-passphrase-1234', context);
    const other = await createVault('vault-passphrase-other', context);

    // 0-byte plaintext round-trip.
    const emptySealed = await encryptContents(new Uint8Array(0), key, context);
    assert.equal(emptySealed.ciphertext.byteLength, encryptedSize(0));
    assert.deepEqual(await decryptContents(emptySealed.ciphertext, key, context), new Uint8Array(0));

    // Multi-chunk (>1 MiB) round-trip.
    const multiPlain = new Uint8Array(ROXIF001_CHUNK_SIZE + 4096);
    for (let i = 0; i < multiPlain.byteLength; i += 257) multiPlain[i] = i & 0xff;

    const multiSealed = await encryptContents(multiPlain, key, context);
    assert.equal(multiSealed.ciphertext.byteLength, encryptedSize(multiPlain.byteLength));
    const parsedHeader = parseRoxif001Header(multiSealed.header, context);
    assert.equal(parsedHeader.plaintextSize, multiPlain.byteLength);

    const decrypted = await decryptContents(multiSealed.ciphertext, key, context);
    assert.deepEqual(decrypted, multiPlain);

    // Corrupted ciphertext byte fails authentication.
    const badCipher = new Uint8Array(multiSealed.ciphertext);
    badCipher[ROXIF001_HEADER_SIZE + 100] ^= 0xff;
    await assert.rejects(() => decryptContents(badCipher, key, context));

    // Modified header fails authentication.
    const badHeader = new Uint8Array(multiSealed.ciphertext);
    badHeader[12] ^= 0x01;
    await assert.rejects(() => decryptContents(badHeader, key, context));

    // Truncated final chunk fails.
    const truncated = multiSealed.ciphertext.subarray(0, multiSealed.ciphertext.byteLength - 4);
    await assert.rejects(() => decryptContents(truncated, key, context));

    // Wrong vault key and wrong connection context fail.
    await assert.rejects(() => decryptContents(multiSealed.ciphertext, other.key, context));
    await assert.rejects(() => decryptContents(multiSealed.ciphertext, key, otherContext));
});

void test('metadata encryption produces compliant envelope shape and rejects identity or ciphertext tampering', async () => {
    const { key } = await createVault('metadata-passphrase-99', context);
    const sample = {
        name: 'passport-scan.pdf',
        mime: 'application/pdf',
        tags: ['identity', 'vault'],
        description: 'Sensitive travel document',
    };

    const envelope = await encryptMetadata(sample, key, context, 'opaque_id-1');
    assert.equal(envelope.version, 1);
    assert.equal(envelope.salt.length, 44);
    assert.equal(envelope.iv.length, 16);

    const decrypted = await decryptMetadata(envelope, key, context, 'opaque_id-1');
    assert.deepEqual(decrypted, sample);

    await assert.rejects(() => decryptMetadata(envelope, key, context, 'wrong_id'));
    await assert.rejects(() =>
        decryptMetadata(
            { ...envelope, ciphertext: 'AAAA' + envelope.ciphertext.slice(4) },
            key,
            context,
            'opaque_id-1',
        ),
    );
});

void test('RSA-OAEP device keys wrap per-file AES keys for verified recipient only', async () => {
    const { key } = await createVault('sharing-passphrase-123', context);
    const plain = new TextEncoder().encode('Confidential shared payload');
    const sealed = await encryptContents(plain, key, context);

    const aliceDevice = await createSharingDeviceKey();
    const bobDevice = await createSharingDeviceKey();
    assert.equal(aliceDevice.privateKey.extractable, false);

    const spkiB64 = await exportPublicKeySpkiBase64(aliceDevice.publicKey);
    const reimportedPub = await importPublicKeySpkiBase64(spkiB64);
    const fingerprint = await sharingDeviceFingerprint(reimportedPub);
    assert.match(fingerprint, /^[0-9a-f]{64}$/);
    assert.equal(await sharingDeviceFingerprint(aliceDevice.publicKey), fingerprint);

    let binary = '';
    for (const byte of sealed.header) binary += String.fromCharCode(byte);
    const encodedHeader = btoa(binary);

    const scope = {
        instance: 'inst-1',
        grantId: 'grant-99',
        owner: context,
        fileId: 500,
        recipientId: 99,
        recipientFingerprint: fingerprint,
        header: encodedHeader,
    };

    const envelope = await wrapSharedFileKey(key, reimportedPub, scope);
    const unwrappedPlain = await unwrapAndDecryptSharedFile(sealed.ciphertext, aliceDevice.privateKey, scope, envelope);
    assert.deepEqual(unwrappedPlain, plain);

    // Wrong recipient private key must fail unwrapping.
    await assert.rejects(() => unwrapAndDecryptSharedFile(sealed.ciphertext, bobDevice.privateKey, scope, envelope));
});

void test('computeDeviceProofDigest matches server proof-of-possession format', async () => {
    const fp = 'a'.repeat(64);
    const digest = await computeDeviceProofDigest('42', fp, 'nonce-xyz');
    assert.match(digest, /^[0-9a-f]{64}$/);
    const repeat = await computeDeviceProofDigest('42', fp, 'nonce-xyz');
    assert.equal(digest, repeat);
    const otherUser = await computeDeviceProofDigest('43', fp, 'nonce-xyz');
    assert.notEqual(digest, otherUser);
    await assert.rejects(() => computeDeviceProofDigest('0', fp, 'nonce-xyz'));
    await assert.rejects(() => computeDeviceProofDigest('42', 'bad', 'nonce-xyz'));
});
