export const ROXIF001_MAGIC = 'ROXIF001';
export const ROXIF001_HEADER_SIZE = 64;
export const ROXIF001_CHUNK_SIZE = 1024 * 1024;
export const ROXIF001_MIME = 'application/x-roxifile-encrypted';
export const VAULT_PBKDF2_ITERATIONS = 600_000;
export const RECOVERY_KIT_MAX_BYTES = 16 * 1024;

export type VaultScope = 'connection' | 'managed_drive';

export type VaultContext = {
    userId: number;
    connectionId: number;
    scope?: VaultScope;
};

type KeyWrap = {
    iv: string;
    ciphertext: string;
};

export type VaultEnvelope = {
    version: 1;
    salt: string;
    iterations: 600_000;
    password: KeyWrap;
    recovery: KeyWrap;
};

export type RecoveryKit = VaultContext & {
    format: 'roxifile-recovery-v1';
    recoverySecret: string;
    envelope: VaultEnvelope;
};

export type ProtectedMetadata = {
    name: string;
    mime: string;
    tags: string[];
    description: string;
};

export type MetadataEnvelope = {
    version: 1;
    salt: string;
    iv: string;
    ciphertext: string;
};

export type SharedFileKeyScope = {
    instance: string;
    grantId: string;
    owner: VaultContext;
    fileId: number;
    recipientId: number;
    recipientFingerprint: string;
    header: string;
};

export type SharedFileKeyEnvelope = {
    version: 1;
    algorithm: 'RSA-OAEP-256';
    wrappedKey: string;
};

const encoder = new TextEncoder();
const decoder = new TextDecoder('utf-8', { fatal: true });
const magicBytes = encoder.encode(ROXIF001_MAGIC);

function toExactBufferSource(bytes: Uint8Array): Uint8Array<ArrayBuffer> {
    const out = new Uint8Array(bytes.byteLength);
    out.set(bytes);
    return out;
}

function toBase64(bytes: Uint8Array): string {
    let binary = '';
    const step = 0x8000;
    for (let i = 0; i < bytes.length; i += step) {
        binary += String.fromCharCode(...bytes.subarray(i, i + step));
    }
    return btoa(binary);
}

function fromBase64(encoded: string, expectedLength?: number): Uint8Array<ArrayBuffer> {
    const binary = atob(encoded);
    const bytes = new Uint8Array(binary.length);
    for (let i = 0; i < binary.length; i++) {
        bytes[i] = binary.charCodeAt(i);
    }
    if (expectedLength !== undefined && bytes.byteLength !== expectedLength) {
        throw new Error('Invalid vault cryptographic encoding.');
    }
    if (toBase64(bytes) !== encoded) {
        throw new Error('Non-canonical base64 vault encoding.');
    }
    return bytes;
}

function vaultScope(context: VaultContext): VaultScope {
    if (context.scope === undefined || context.scope === 'connection') {
        return 'connection';
    }
    if (context.scope === 'managed_drive') {
        return 'managed_drive';
    }
    throw new Error('Invalid vault scope.');
}

function contextLabel(context: VaultContext): string {
    if (
        !Number.isSafeInteger(context.userId) ||
        context.userId < 1 ||
        !Number.isSafeInteger(context.connectionId) ||
        context.connectionId < 1
    ) {
        throw new Error('Invalid vault identity.');
    }
    const prefix = vaultScope(context) === 'managed_drive' ? 'roxifile:managed-vault:1' : 'roxifile:vault:1';
    return `${prefix}:${context.userId}:${context.connectionId}`;
}

function metadataLabel(context: VaultContext, identity: string): string {
    if (!/^[a-zA-Z0-9_-]{1,128}$/.test(identity)) {
        throw new Error('Invalid protected file identity.');
    }
    return `${contextLabel(context)}:metadata:1:${identity}`;
}

function validateMetadata(value: ProtectedMetadata): void {
    if (
        !value ||
        typeof value.name !== 'string' ||
        value.name.length < 1 ||
        value.name.length > 255 ||
        value.name.includes('/') ||
        ['.', '..'].includes(value.name) ||
        typeof value.mime !== 'string' ||
        value.mime.length > 255 ||
        !/^[a-zA-Z0-9!#$&^_.+-]+\/[a-zA-Z0-9!#$&^_.+-]+$/.test(value.mime) ||
        typeof value.description !== 'string' ||
        value.description.length > 10_000 ||
        !Array.isArray(value.tags) ||
        value.tags.length > 100 ||
        value.tags.some((t) => typeof t !== 'string' || t.length > 255)
    ) {
        throw new Error('Invalid protected metadata.');
    }
}

export function encryptedSize(plaintextSize: number): number {
    if (
        !Number.isSafeInteger(plaintextSize) ||
        plaintextSize < 0 ||
        Math.ceil(plaintextSize / ROXIF001_CHUNK_SIZE) > 0xffff_ffff
    ) {
        throw new Error('Unsupported plaintext file size.');
    }
    const chunks = Math.max(1, Math.ceil(plaintextSize / ROXIF001_CHUNK_SIZE));
    return ROXIF001_HEADER_SIZE + plaintextSize + chunks * 16;
}

function buildHeader(plaintextSize: number, context: VaultContext): Uint8Array<ArrayBuffer> {
    encryptedSize(plaintextSize);
    contextLabel(context);
    const header = new Uint8Array(ROXIF001_HEADER_SIZE);
    header.set(magicBytes, 0);
    globalThis.crypto.getRandomValues(header.subarray(8, 40));
    const view = new DataView(header.buffer);
    view.setBigUint64(40, BigInt(plaintextSize));
    view.setBigUint64(48, BigInt(context.connectionId));
    view.setUint32(56, ROXIF001_CHUNK_SIZE);
    view.setUint32(60, 0);
    return header;
}

export function peekRoxif001Header(header: Uint8Array): {
    plaintextSize: number;
    connectionId: number;
    chunkSize: number;
} {
    if (header.byteLength !== ROXIF001_HEADER_SIZE) {
        throw new Error('Unsupported encrypted file header length.');
    }
    for (let i = 0; i < magicBytes.byteLength; i++) {
        if (header[i] !== magicBytes[i]) {
            throw new Error('Unsupported encrypted file format.');
        }
    }
    const exact = toExactBufferSource(header);
    const view = new DataView(exact.buffer);
    const sizeBig = view.getBigUint64(40);
    const connBig = view.getBigUint64(48);
    if (sizeBig > BigInt(Number.MAX_SAFE_INTEGER) || connBig > BigInt(Number.MAX_SAFE_INTEGER) || connBig < 1n) {
        throw new Error('Encrypted header metadata exceeds safe range.');
    }
    const plaintextSize = Number(sizeBig);
    encryptedSize(plaintextSize);
    if (view.getUint32(56) !== ROXIF001_CHUNK_SIZE || view.getUint32(60) !== 0) {
        throw new Error('Invalid encrypted file header metadata.');
    }
    return {
        plaintextSize,
        connectionId: Number(connBig),
        chunkSize: ROXIF001_CHUNK_SIZE,
    };
}

export function encodeRoxif001HeaderBase64(header: Uint8Array): string {
    if (header.byteLength !== ROXIF001_HEADER_SIZE) {
        throw new Error('Unsupported encrypted file header length.');
    }
    return toBase64(header);
}

export function buildEncryptedGrantScope(params: {
    instance: string;
    ownerId: number;
    connectionId: number;
    scope?: VaultScope;
    fileId: number;
    recipientId: number;
    recipientDeviceId: number;
    recipientFingerprint: string;
    header: string;
}): SharedFileKeyScope {
    if (!Number.isSafeInteger(params.recipientDeviceId) || params.recipientDeviceId < 1) {
        throw new Error('Invalid recipient device identifier.');
    }
    const scope: VaultScope = params.scope === 'managed_drive' ? 'managed_drive' : 'connection';
    const grantId =
        scope === 'managed_drive' ? `managed-device-${params.recipientDeviceId}` : `device-${params.recipientDeviceId}`;
    return {
        instance: params.instance,
        grantId,
        owner: {
            userId: params.ownerId,
            connectionId: params.connectionId,
            ...(scope === 'managed_drive' ? { scope: 'managed_drive' as const } : {}),
        },
        fileId: params.fileId,
        recipientId: params.recipientId,
        recipientFingerprint: params.recipientFingerprint,
        header: params.header,
    };
}

export function parseRoxif001Header(
    header: Uint8Array,
    context: VaultContext,
): { plaintextSize: number; salt: Uint8Array<ArrayBuffer>; chunkSize: number } {
    if (header.byteLength !== ROXIF001_HEADER_SIZE) {
        throw new Error('Unsupported encrypted file header length.');
    }
    for (let i = 0; i < magicBytes.byteLength; i++) {
        if (header[i] !== magicBytes[i]) {
            throw new Error('Unsupported encrypted file format.');
        }
    }
    const exact = toExactBufferSource(header);
    const view = new DataView(exact.buffer);
    const sizeBig = view.getBigUint64(40);
    if (sizeBig > BigInt(Number.MAX_SAFE_INTEGER)) {
        throw new Error('Encrypted plaintext size exceeds safe range.');
    }
    const plaintextSize = Number(sizeBig);
    encryptedSize(plaintextSize);
    if (
        view.getBigUint64(48) !== BigInt(context.connectionId) ||
        view.getUint32(56) !== ROXIF001_CHUNK_SIZE ||
        view.getUint32(60) !== 0
    ) {
        throw new Error('Invalid encrypted file header metadata.');
    }
    return {
        plaintextSize,
        salt: toExactBufferSource(exact.subarray(8, 40)),
        chunkSize: ROXIF001_CHUNK_SIZE,
    };
}

function chunkParams(header: Uint8Array<ArrayBuffer>, chunkIndex: number): AesGcmParams {
    const iv = new Uint8Array(12);
    new DataView(iv.buffer).setUint32(8, chunkIndex);
    const additionalData = new Uint8Array(ROXIF001_HEADER_SIZE + 4);
    additionalData.set(header, 0);
    new DataView(additionalData.buffer).setUint32(ROXIF001_HEADER_SIZE, chunkIndex);
    return { name: 'AES-GCM', iv, additionalData, tagLength: 128 };
}

async function deriveFileAesKey(
    vaultKey: CryptoKey,
    header: Uint8Array<ArrayBuffer>,
    context: VaultContext,
    extractable = false,
): Promise<CryptoKey> {
    return globalThis.crypto.subtle.deriveKey(
        {
            name: 'HKDF',
            hash: 'SHA-256',
            salt: toExactBufferSource(header.subarray(8, 40)),
            info: toExactBufferSource(encoder.encode(`${contextLabel(context)}:contents:1`)),
        },
        vaultKey,
        { name: 'AES-GCM', length: 256 },
        extractable,
        ['encrypt', 'decrypt'],
    );
}

async function deriveMetadataKey(
    vaultKey: CryptoKey,
    salt: Uint8Array<ArrayBuffer>,
    label: string,
): Promise<CryptoKey> {
    return globalThis.crypto.subtle.deriveKey(
        {
            name: 'HKDF',
            hash: 'SHA-256',
            salt,
            info: toExactBufferSource(encoder.encode(label)),
        },
        vaultKey,
        { name: 'AES-GCM', length: 256 },
        false,
        ['encrypt', 'decrypt'],
    );
}

async function passwordWrapKey(password: string, salt: Uint8Array<ArrayBuffer>): Promise<CryptoKey> {
    const base = await globalThis.crypto.subtle.importKey(
        'raw',
        toExactBufferSource(encoder.encode(password)),
        'PBKDF2',
        false,
        ['deriveKey'],
    );
    return globalThis.crypto.subtle.deriveKey(
        { name: 'PBKDF2', hash: 'SHA-256', salt, iterations: VAULT_PBKDF2_ITERATIONS },
        base,
        { name: 'AES-GCM', length: 256 },
        false,
        ['encrypt', 'decrypt'],
    );
}

async function wrapSecret(rawSecret: Uint8Array<ArrayBuffer>, wrappingKey: CryptoKey, label: string): Promise<KeyWrap> {
    const iv = toExactBufferSource(globalThis.crypto.getRandomValues(new Uint8Array(12)));
    const encrypted = new Uint8Array(
        await globalThis.crypto.subtle.encrypt(
            {
                name: 'AES-GCM',
                iv,
                additionalData: toExactBufferSource(encoder.encode(label)),
                tagLength: 128,
            },
            wrappingKey,
            rawSecret,
        ),
    );
    return { iv: toBase64(iv), ciphertext: toBase64(encrypted) };
}

export async function createVault(
    password: string,
    context: VaultContext,
): Promise<{ envelope: VaultEnvelope; key: CryptoKey; recoverySecret: string }> {
    const label = contextLabel(context);
    if (password.length < 12) {
        throw new Error('Use at least 12 characters for the vault password.');
    }
    const raw = toExactBufferSource(globalThis.crypto.getRandomValues(new Uint8Array(32)));
    const recovery = toExactBufferSource(globalThis.crypto.getRandomValues(new Uint8Array(32)));
    const salt = toExactBufferSource(globalThis.crypto.getRandomValues(new Uint8Array(16)));
    try {
        const recoveryKey = await globalThis.crypto.subtle.importKey('raw', recovery, 'AES-GCM', false, ['encrypt']);
        const key = await globalThis.crypto.subtle.importKey('raw', raw, 'HKDF', false, ['deriveKey']);
        return {
            key,
            recoverySecret: toBase64(recovery),
            envelope: {
                version: 1,
                salt: toBase64(salt),
                iterations: VAULT_PBKDF2_ITERATIONS,
                password: await wrapSecret(raw, await passwordWrapKey(password, salt), `${label}:password`),
                recovery: await wrapSecret(raw, recoveryKey, `${label}:recovery`),
            },
        };
    } finally {
        raw.fill(0);
        recovery.fill(0);
    }
}

async function unwrapVaultSecret(
    envelope: VaultEnvelope,
    credential: string,
    context: VaultContext,
    recovery = false,
): Promise<Uint8Array<ArrayBuffer>> {
    const label = contextLabel(context);
    if (envelope.version !== 1 || envelope.iterations !== VAULT_PBKDF2_ITERATIONS) {
        throw new Error('Unsupported vault format.');
    }
    const salt = fromBase64(envelope.salt, 16);
    let recoveryBytes: Uint8Array<ArrayBuffer> | undefined;
    try {
        if (recovery) recoveryBytes = fromBase64(credential.trim(), 32);
        const wrappingKey = recovery
            ? await globalThis.crypto.subtle.importKey('raw', recoveryBytes!, 'AES-GCM', false, ['decrypt'])
            : await passwordWrapKey(credential, salt);
        const wrapped = recovery ? envelope.recovery : envelope.password;
        const unwrapped = await globalThis.crypto.subtle.decrypt(
            {
                name: 'AES-GCM',
                iv: fromBase64(wrapped.iv, 12),
                tagLength: 128,
                additionalData: toExactBufferSource(encoder.encode(`${label}:${recovery ? 'recovery' : 'password'}`)),
            },
            wrappingKey,
            fromBase64(wrapped.ciphertext, 48),
        );
        return new Uint8Array(unwrapped);
    } catch {
        throw new Error('Could not unlock vault: invalid credential or corrupted envelope.');
    } finally {
        recoveryBytes?.fill(0);
    }
}

export async function unlockVault(
    envelope: VaultEnvelope,
    credential: string,
    context: VaultContext,
    recovery = false,
): Promise<CryptoKey> {
    const raw = await unwrapVaultSecret(envelope, credential, context, recovery);
    try {
        return await globalThis.crypto.subtle.importKey('raw', raw, 'HKDF', false, ['deriveKey']);
    } finally {
        raw.fill(0);
    }
}

export async function changeVaultPassword(
    envelope: VaultEnvelope,
    credential: string,
    newPassword: string,
    context: VaultContext,
    recovery = false,
): Promise<VaultEnvelope> {
    if (newPassword.length < 12) {
        throw new Error('Use at least 12 characters for the new vault password.');
    }
    const label = contextLabel(context);
    const raw = await unwrapVaultSecret(envelope, credential, context, recovery);
    const salt = toExactBufferSource(globalThis.crypto.getRandomValues(new Uint8Array(16)));
    try {
        return {
            ...envelope,
            salt: toBase64(salt),
            password: await wrapSecret(raw, await passwordWrapKey(newPassword, salt), `${label}:password`),
        };
    } finally {
        raw.fill(0);
    }
}

export async function createRecoveryKit(
    envelope: VaultEnvelope,
    credential: string,
    context: VaultContext,
    recovery = false,
): Promise<RecoveryKit> {
    const scope = vaultScope(context);
    const label = contextLabel(context);
    const raw = await unwrapVaultSecret(envelope, credential, context, recovery);
    const secret = toExactBufferSource(globalThis.crypto.getRandomValues(new Uint8Array(32)));
    try {
        const key = await globalThis.crypto.subtle.importKey('raw', secret, 'AES-GCM', false, ['encrypt']);
        return {
            format: 'roxifile-recovery-v1',
            userId: context.userId,
            connectionId: context.connectionId,
            ...(scope === 'managed_drive' ? { scope } : {}),
            recoverySecret: toBase64(secret),
            envelope: {
                ...envelope,
                recovery: await wrapSecret(raw, key, `${label}:recovery`),
            },
        };
    } finally {
        raw.fill(0);
        secret.fill(0);
    }
}

export function readRecoveryKit(contents: string, context: VaultContext): string {
    if (contents.length > RECOVERY_KIT_MAX_BYTES) {
        throw new Error('Recovery kit exceeds size limit.');
    }
    const parsed = JSON.parse(contents) as Partial<RecoveryKit>;
    const expectedScope = vaultScope(context);
    const kitScope = parsed?.scope ?? 'connection';
    if (
        !parsed ||
        parsed.format !== 'roxifile-recovery-v1' ||
        parsed.userId !== context.userId ||
        parsed.connectionId !== context.connectionId ||
        kitScope !== expectedScope ||
        typeof parsed.recoverySecret !== 'string'
    ) {
        throw new Error('Invalid recovery kit or context mismatch.');
    }
    fromBase64(parsed.recoverySecret, 32).fill(0);
    return parsed.recoverySecret;
}

export async function encryptContents(
    plaintext: Uint8Array,
    vaultKey: CryptoKey,
    context: VaultContext,
): Promise<{ header: Uint8Array<ArrayBuffer>; ciphertext: Uint8Array<ArrayBuffer>; expectedSha256: string }> {
    const header = buildHeader(plaintext.byteLength, context);
    const key = await deriveFileAesKey(vaultKey, header, context, false);
    const totalLength = encryptedSize(plaintext.byteLength);
    const out = new Uint8Array(totalLength);
    out.set(header, 0);

    const chunkCount = Math.max(1, Math.ceil(plaintext.byteLength / ROXIF001_CHUNK_SIZE));
    let outOffset = ROXIF001_HEADER_SIZE;
    for (let index = 0; index < chunkCount; index++) {
        const start = index * ROXIF001_CHUNK_SIZE;
        const end = Math.min(start + ROXIF001_CHUNK_SIZE, plaintext.byteLength);
        const slice = toExactBufferSource(plaintext.subarray(start, end));
        const sealedChunk = new Uint8Array(
            await globalThis.crypto.subtle.encrypt(chunkParams(header, index), key, slice),
        );
        out.set(sealedChunk, outOffset);
        outOffset += sealedChunk.byteLength;
    }

    const shaBuffer = await globalThis.crypto.subtle.digest('SHA-256', out);
    const expectedSha256 = Array.from(new Uint8Array(shaBuffer), (b) => b.toString(16).padStart(2, '0')).join('');
    return { header, ciphertext: out, expectedSha256 };
}

async function decryptWithFileKey(
    ciphertext: Uint8Array,
    header: Uint8Array<ArrayBuffer>,
    plaintextSize: number,
    aesKey: CryptoKey,
): Promise<Uint8Array<ArrayBuffer>> {
    if (ciphertext.byteLength !== encryptedSize(plaintextSize)) {
        throw new Error('Encrypted file is truncated or has invalid length.');
    }
    const result = new Uint8Array(plaintextSize);
    const chunkCount = Math.max(1, Math.ceil(plaintextSize / ROXIF001_CHUNK_SIZE));
    let inOffset = ROXIF001_HEADER_SIZE;
    let outOffset = 0;

    for (let index = 0; index < chunkCount; index++) {
        const expectedPlainLen = Math.min(ROXIF001_CHUNK_SIZE, plaintextSize - outOffset);
        const cipherChunkLen = expectedPlainLen + 16;
        const cipherSlice = toExactBufferSource(ciphertext.subarray(inOffset, inOffset + cipherChunkLen));
        const plainChunk = new Uint8Array(
            await globalThis.crypto.subtle.decrypt(chunkParams(header, index), aesKey, cipherSlice),
        );
        if (plainChunk.byteLength !== expectedPlainLen) {
            throw new Error('Decrypted chunk length mismatch.');
        }
        result.set(plainChunk, outOffset);
        inOffset += cipherChunkLen;
        outOffset += expectedPlainLen;
    }

    return result;
}

export async function decryptContents(
    ciphertext: Uint8Array,
    vaultKey: CryptoKey,
    context: VaultContext,
): Promise<Uint8Array<ArrayBuffer>> {
    if (ciphertext.byteLength < ROXIF001_HEADER_SIZE) {
        throw new Error('Encrypted file header missing.');
    }
    const header = toExactBufferSource(ciphertext.subarray(0, ROXIF001_HEADER_SIZE));
    const { plaintextSize } = parseRoxif001Header(header, context);
    const aesKey = await deriveFileAesKey(vaultKey, header, context, false);
    return decryptWithFileKey(ciphertext, header, plaintextSize, aesKey);
}

export async function encryptMetadata(
    value: ProtectedMetadata,
    vaultKey: CryptoKey,
    context: VaultContext,
    identity: string,
): Promise<MetadataEnvelope> {
    validateMetadata(value);
    const label = metadataLabel(context, identity);
    const salt = toExactBufferSource(globalThis.crypto.getRandomValues(new Uint8Array(32)));
    const iv = toExactBufferSource(globalThis.crypto.getRandomValues(new Uint8Array(12)));
    const derived = await deriveMetadataKey(vaultKey, salt, label);
    const plaintext = toExactBufferSource(encoder.encode(JSON.stringify(value)));
    if (plaintext.byteLength > 74_984) {
        plaintext.fill(0);
        throw new Error('Protected metadata is too large.');
    }
    try {
        const sealed = new Uint8Array(
            await globalThis.crypto.subtle.encrypt(
                {
                    name: 'AES-GCM',
                    iv,
                    additionalData: toExactBufferSource(encoder.encode(label)),
                    tagLength: 128,
                },
                derived,
                plaintext,
            ),
        );
        return {
            version: 1,
            salt: toBase64(salt),
            iv: toBase64(iv),
            ciphertext: toBase64(sealed),
        };
    } finally {
        plaintext.fill(0);
    }
}

export async function decryptMetadata(
    envelope: MetadataEnvelope,
    vaultKey: CryptoKey,
    context: VaultContext,
    identity: string,
): Promise<ProtectedMetadata> {
    if (envelope.version !== 1 || typeof envelope.ciphertext !== 'string' || envelope.ciphertext.length > 100_000) {
        throw new Error('Invalid protected metadata envelope.');
    }
    const label = metadataLabel(context, identity);
    const salt = fromBase64(envelope.salt, 32);
    const iv = fromBase64(envelope.iv, 12);
    const ciphertext = fromBase64(envelope.ciphertext);
    const derived = await deriveMetadataKey(vaultKey, salt, label);
    const plaintext = new Uint8Array(
        await globalThis.crypto.subtle.decrypt(
            {
                name: 'AES-GCM',
                iv,
                additionalData: toExactBufferSource(encoder.encode(label)),
                tagLength: 128,
            },
            derived,
            ciphertext,
        ),
    );
    try {
        const value = JSON.parse(decoder.decode(plaintext)) as ProtectedMetadata;
        validateMetadata(value);
        return value;
    } finally {
        plaintext.fill(0);
    }
}

export function assertShareDeviceKey(key: CryptoKey, expectedType: 'public' | 'private'): void {
    const alg = key.algorithm as RsaHashedKeyAlgorithm;
    const usage = expectedType === 'public' ? 'wrapKey' : 'unwrapKey';
    if (
        key.type !== expectedType ||
        key.extractable !== (expectedType === 'public') ||
        alg.name !== 'RSA-OAEP' ||
        alg.hash?.name !== 'SHA-256' ||
        alg.modulusLength !== 3072 ||
        !key.usages.includes(usage)
    ) {
        throw new Error('Invalid sharing device key.');
    }
}

export async function createSharingDeviceKey(): Promise<CryptoKeyPair> {
    return globalThis.crypto.subtle.generateKey(
        {
            name: 'RSA-OAEP',
            modulusLength: 3072,
            publicExponent: new Uint8Array([1, 0, 1]),
            hash: 'SHA-256',
        },
        false,
        ['wrapKey', 'unwrapKey'],
    );
}

export async function exportPublicKeySpkiBase64(publicKey: CryptoKey): Promise<string> {
    assertShareDeviceKey(publicKey, 'public');
    const spki = await globalThis.crypto.subtle.exportKey('spki', publicKey);
    return toBase64(new Uint8Array(spki));
}

export async function importPublicKeySpkiBase64(spkiBase64: string): Promise<CryptoKey> {
    const spki = fromBase64(spkiBase64);
    return globalThis.crypto.subtle.importKey('spki', spki, { name: 'RSA-OAEP', hash: 'SHA-256' }, true, ['wrapKey']);
}

export async function sharingDeviceFingerprint(publicKey: CryptoKey): Promise<string> {
    assertShareDeviceKey(publicKey, 'public');
    const spki = await globalThis.crypto.subtle.exportKey('spki', publicKey);
    const digest = new Uint8Array(await globalThis.crypto.subtle.digest('SHA-256', spki));
    return Array.from(digest, (b) => b.toString(16).padStart(2, '0')).join('');
}

export async function computeDeviceProofDigest(
    userId: string,
    fingerprint: string,
    challengeNonce: string,
): Promise<string> {
    if (!/^[1-9][0-9]*$/.test(userId) || !/^[0-9a-f]{64}$/.test(fingerprint) || challengeNonce.length === 0) {
        throw new Error('Invalid device proof inputs.');
    }
    const payload = encoder.encode(`roxifile:device-proof:v1:${userId}:${fingerprint}:${challengeNonce}`);
    const digest = new Uint8Array(await globalThis.crypto.subtle.digest('SHA-256', toExactBufferSource(payload)));
    return Array.from(digest, (b) => b.toString(16).padStart(2, '0')).join('');
}

function resolveSharedFileScope(scope: SharedFileKeyScope): {
    header: Uint8Array<ArrayBuffer>;
    plaintextSize: number;
    label: Uint8Array<ArrayBuffer>;
    context: VaultContext;
    fingerprint: string;
    encodedHeader: string;
} {
    const context: VaultContext = {
        userId: scope.owner.userId,
        connectionId: scope.owner.connectionId,
        ...(scope.owner.scope === 'managed_drive' ? { scope: 'managed_drive' as const } : {}),
    };
    const owner = contextLabel(context);
    if (
        typeof scope.instance !== 'string' ||
        !/^[a-zA-Z0-9_-]{1,128}$/.test(scope.instance) ||
        typeof scope.grantId !== 'string' ||
        !/^[a-zA-Z0-9_-]{1,128}$/.test(scope.grantId) ||
        !Number.isSafeInteger(scope.fileId) ||
        scope.fileId < 1 ||
        !Number.isSafeInteger(scope.recipientId) ||
        scope.recipientId < 1 ||
        scope.recipientId === context.userId ||
        !/^[0-9a-f]{64}$/.test(scope.recipientFingerprint) ||
        scope.header.length !== 88
    ) {
        throw new Error('Invalid encrypted share scope.');
    }
    const header = fromBase64(scope.header, ROXIF001_HEADER_SIZE);
    const { plaintextSize } = parseRoxif001Header(header, context);
    const label = toExactBufferSource(
        encoder.encode(
            JSON.stringify([
                'roxifile:sharing:file-key:experimental:1',
                scope.instance,
                scope.grantId,
                owner,
                scope.fileId,
                scope.recipientId,
                scope.recipientFingerprint,
                scope.header,
            ]),
        ),
    );
    return {
        header,
        plaintextSize,
        label,
        context,
        fingerprint: scope.recipientFingerprint,
        encodedHeader: scope.header,
    };
}

export async function wrapSharedFileKey(
    vaultKey: CryptoKey,
    recipientPublicKey: CryptoKey,
    scope: SharedFileKeyScope,
): Promise<SharedFileKeyEnvelope> {
    const { header, label, context, fingerprint } = resolveSharedFileScope(scope);
    if ((await sharingDeviceFingerprint(recipientPublicKey)) !== fingerprint) {
        throw new Error('Recipient device fingerprint does not match.');
    }
    const derived = await deriveFileAesKey(vaultKey, header, context, true);
    const wrapped = await globalThis.crypto.subtle.wrapKey('raw', derived, recipientPublicKey, {
        name: 'RSA-OAEP',
        label,
    });
    return {
        version: 1,
        algorithm: 'RSA-OAEP-256',
        wrappedKey: toBase64(new Uint8Array(wrapped)),
    };
}

export async function unwrapAndDecryptSharedFile(
    ciphertext: Uint8Array,
    recipientPrivateKey: CryptoKey,
    scope: SharedFileKeyScope,
    envelope: SharedFileKeyEnvelope,
): Promise<Uint8Array<ArrayBuffer>> {
    const { header, plaintextSize, label, encodedHeader } = resolveSharedFileScope(scope);
    assertShareDeviceKey(recipientPrivateKey, 'private');
    if (
        envelope.version !== 1 ||
        envelope.algorithm !== 'RSA-OAEP-256' ||
        typeof envelope.wrappedKey !== 'string' ||
        envelope.wrappedKey.length !== 512
    ) {
        throw new Error('Invalid encrypted share envelope.');
    }
    if (ciphertext.byteLength < ROXIF001_HEADER_SIZE) {
        throw new Error('Encrypted shared file header missing.');
    }
    const actualHeader = toExactBufferSource(ciphertext.subarray(0, ROXIF001_HEADER_SIZE));
    if (ciphertext.byteLength !== encryptedSize(plaintextSize) || toBase64(actualHeader) !== encodedHeader) {
        throw new Error('Encrypted shared file does not match envelope header.');
    }
    const wrapped = fromBase64(envelope.wrappedKey, 384);
    const fileAesKey = await globalThis.crypto.subtle.unwrapKey(
        'raw',
        wrapped,
        recipientPrivateKey,
        { name: 'RSA-OAEP', label },
        { name: 'AES-GCM', length: 256 },
        false,
        ['decrypt'],
    );
    return decryptWithFileKey(ciphertext, header, plaintextSize, fileAesKey);
}
