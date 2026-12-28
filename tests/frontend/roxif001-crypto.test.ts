import assert from 'node:assert/strict';
import test from 'node:test';
import {
    ROXIF001_CHUNK_SIZE,
    ROXIF001_HEADER_SIZE,
    buildEncryptedGrantScope,
    changeVaultPassword,
    computeDeviceProofDigest,
    createRecoveryKit,
    createSharingDeviceKey,
    createVault,
    decryptContents,
    decryptMetadata,
    encodeRoxif001HeaderBase64,
    encryptContents,
    encryptMetadata,
    encryptedSize,
    exportPublicKeySpkiBase64,
    importPublicKeySpkiBase64,
    parseRoxif001Header,
    peekRoxif001Header,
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

void test('managed_drive vaults are cryptographically domain-separated from personal connections with the same IDs', async () => {
    const personal: VaultContext = { userId: 42, connectionId: 7 };
    const managed: VaultContext = { userId: 42, connectionId: 7, scope: 'managed_drive' };

    const personalCreated = await createVault('personal-strong-pass', personal);
    const managedCreated = await createVault('managed-strong-pass!', managed);

    // Unlocking works inside matching scope and fails across scope even with identical IDs.
    const managedKey = await unlockVault(managedCreated.envelope, 'managed-strong-pass!', managed);
    await assert.rejects(() => unlockVault(managedCreated.envelope, 'managed-strong-pass!', personal));
    await assert.rejects(() => unlockVault(personalCreated.envelope, 'personal-strong-pass', managed));

    // Recovery kits preserve scope and reject cross-scope usage.
    const personalKit = await createRecoveryKit(personalCreated.envelope, 'personal-strong-pass', personal);
    assert.equal(personalKit.scope, undefined);
    const managedKit = await createRecoveryKit(managedCreated.envelope, 'managed-strong-pass!', managed);
    assert.equal(managedKit.scope, 'managed_drive');

    const managedSecret = readRecoveryKit(JSON.stringify(managedKit), managed);
    assert.equal(managedSecret, managedKit.recoverySecret);
    assert.throws(() => readRecoveryKit(JSON.stringify(managedKit), personal));
    assert.throws(() => readRecoveryKit(JSON.stringify(personalKit), managed));
    await unlockVault(managedKit.envelope, managedSecret, managed, true);

    // Password change + recovery kit re-creation using the new password succeeds cleanly.
    const rotated = await changeVaultPassword(
        managedCreated.envelope,
        'managed-strong-pass!',
        'updated-managed-pass!',
        managed,
    );
    const rotatedKit = await createRecoveryKit(rotated, 'updated-managed-pass!', managed);
    await unlockVault(rotatedKit.envelope, 'updated-managed-pass!', managed);
    await unlockVault(rotatedKit.envelope, readRecoveryKit(JSON.stringify(rotatedKit), managed), managed, true);
    await assert.rejects(() => unlockVault(rotatedKit.envelope, 'managed-strong-pass!', managed));

    // Ciphertext sealed under managed scope decrypts under managed scope and fails under personal scope.
    const payload = new TextEncoder().encode('Managed drive secret payload');
    const sealed = await encryptContents(payload, managedKey, managed);
    assert.deepEqual(await decryptContents(sealed.ciphertext, managedKey, managed), payload);
    await assert.rejects(() => decryptContents(sealed.ciphertext, managedKey, personal));
    await assert.rejects(() => decryptContents(sealed.ciphertext, personalCreated.key, managed));
});

void test('peekRoxif001Header, encodeRoxif001HeaderBase64, and buildEncryptedGrantScope match personal and managed domains', async () => {
    const personalCtx: VaultContext = { userId: 10, connectionId: 25 };
    const managedCtx: VaultContext = { userId: 10, connectionId: 25, scope: 'managed_drive' };
    const { key: personalKey } = await createVault('personal-pass-123', personalCtx);
    const { key: managedKey } = await createVault('managed-pass-1234', managedCtx);
    const sealedPersonal = await encryptContents(new TextEncoder().encode('hello'), personalKey, personalCtx);
    const sealedManaged = await encryptContents(new TextEncoder().encode('world'), managedKey, managedCtx);

    assert.deepEqual(peekRoxif001Header(sealedPersonal.header), {
        plaintextSize: 5,
        connectionId: 25,
        chunkSize: ROXIF001_CHUNK_SIZE,
    });
    const encoded = encodeRoxif001HeaderBase64(sealedPersonal.header);
    assert.equal(encoded.length, 88);
    assert.throws(() => peekRoxif001Header(sealedPersonal.header.subarray(0, 32)));
    assert.throws(() => encodeRoxif001HeaderBase64(new Uint8Array(10)));

    const bob = await createSharingDeviceKey();
    const bobFp = await sharingDeviceFingerprint(bob.publicKey);
    const pScope = buildEncryptedGrantScope({
        instance: 'roxi-test',
        ownerId: 10,
        connectionId: 25,
        fileId: 77,
        recipientId: 99,
        recipientDeviceId: 5,
        recipientFingerprint: bobFp,
        header: encoded,
    });
    const mHeader = encodeRoxif001HeaderBase64(sealedManaged.header);
    const mScope = buildEncryptedGrantScope({
        instance: 'roxi-test',
        ownerId: 10,
        connectionId: 25,
        scope: 'managed_drive',
        fileId: 77,
        recipientId: 99,
        recipientDeviceId: 5,
        recipientFingerprint: bobFp,
        header: mHeader,
    });
    assert.equal(pScope.grantId, 'device-5');
    assert.equal(mScope.grantId, 'managed-device-5');
    const pEnv = await wrapSharedFileKey(personalKey, bob.publicKey, pScope);
    const mEnv = await wrapSharedFileKey(managedKey, bob.publicKey, mScope);
    assert.deepEqual(
        await unwrapAndDecryptSharedFile(sealedPersonal.ciphertext, bob.privateKey, pScope, pEnv),
        new TextEncoder().encode('hello'),
    );
    assert.deepEqual(
        await unwrapAndDecryptSharedFile(sealedManaged.ciphertext, bob.privateKey, mScope, mEnv),
        new TextEncoder().encode('world'),
    );
    await assert.rejects(() => unwrapAndDecryptSharedFile(sealedManaged.ciphertext, bob.privateKey, pScope, mEnv));
});
