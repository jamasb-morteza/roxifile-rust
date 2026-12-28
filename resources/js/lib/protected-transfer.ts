import type { ProtectedCatalogItem } from './protected-metadata-search.ts';
import type { ProtectedResumeReceipt } from './protected-tus-resume.ts';
import {
    ROXIF001_MIME,
    decryptMetadata,
    encodeRoxif001HeaderBase64,
    encryptContents,
    encryptMetadata,
    type MetadataEnvelope,
    type VaultContext,
    type VaultScope,
} from './roxif001-crypto.ts';
import { browserRequest } from './tus-client.ts';

export const MAX_BROWSER_E2EE_UPLOAD_BYTES = 64 * 1024 * 1024;

const PROTECTED_INDEX_PREFIX = 'roxifile.protected-index.v1.';
const PROTECTED_RECEIPTS_PREFIX = 'roxifile.protected-tus-receipts.v1.';
const MAX_STORED_ENTRIES = 500;

export type ProtectedIndexEntry = {
    id: string;
    fileId?: string;
    scope: VaultScope;
    connectionId: number;
    identity: string;
    sizeBytes: number;
    updatedAtUnix: number;
    envelope: MetadataEnvelope;
};

export type StoredProtectedTusReceipt = ProtectedResumeReceipt & {
    stageId: string;
    updatedAtUnix: number;
};

export type EncryptedUploadBundle = {
    encryptedFile: File;
    header: Uint8Array<ArrayBuffer>;
    headerBase64: string;
    expectedSha256: string;
    metadataEnvelope: MetadataEnvelope;
    identity: string;
    originalName: string;
    originalSize: number;
};

export function isEncryptedCatalogEntry(file: { name: string; mime_type?: string | null }): boolean {
    return file.mime_type === ROXIF001_MIME || file.name.toLowerCase().endsWith('.roxif');
}

export function decryptedFilename(name: string): string {
    if (name.toLowerCase().endsWith('.roxif') && name.length > 6) {
        return name.slice(0, -6);
    }
    return `decrypted-${name}`;
}

function normalizeOwnerId(ownerId: string | number): string {
    const raw = String(ownerId);
    if (!/^[1-9][0-9]*$/.test(raw)) {
        throw new Error('Invalid owner identifier.');
    }
    return raw;
}

function defaultStorage(): Storage | null {
    try {
        return typeof globalThis !== 'undefined' && 'localStorage' in globalThis ? globalThis.localStorage : null;
    } catch {
        return null;
    }
}

export async function encryptFileForVault(
    file: File,
    vaultKey: CryptoKey,
    context: VaultContext,
    extraMeta?: { tags?: string[]; description?: string },
): Promise<EncryptedUploadBundle> {
    if (file.size > MAX_BROWSER_E2EE_UPLOAD_BYTES) {
        throw new Error('Browser encryption currently supports files up to 64 MiB.');
    }
    const plaintext = new Uint8Array(await file.arrayBuffer());
    const sealed = await encryptContents(plaintext, vaultKey, context);
    const headerBase64 = encodeRoxif001HeaderBase64(sealed.header);
    const identity = sealed.expectedSha256;
    const tags = (extraMeta?.tags ?? [])
        .map((tag) => tag.trim())
        .filter(Boolean)
        .slice(0, 20);
    const description = (extraMeta?.description ?? '').trim().slice(0, 500);
    const metadataEnvelope = await encryptMetadata(
        {
            name: file.name,
            mime: file.type || 'application/octet-stream',
            tags,
            description,
        },
        vaultKey,
        context,
        identity,
    );
    const encryptedName = `protected-${identity.slice(0, 16)}.roxif`;
    const encryptedFile = new File([sealed.ciphertext], encryptedName, {
        type: ROXIF001_MIME,
        lastModified: file.lastModified,
    });
    return {
        encryptedFile,
        header: sealed.header,
        headerBase64,
        expectedSha256: sealed.expectedSha256,
        metadataEnvelope,
        identity,
        originalName: file.name,
        originalSize: file.size,
    };
}

function readCsrfToken(): string {
    if (typeof document === 'undefined') return '';
    return document.querySelector<HTMLMetaElement>('meta[name="csrf-token"]')?.content ?? '';
}

export async function registerProtectedTusUpload(
    params: {
        length: number;
        connectionId: number;
        directoryId: string | null;
        filename: string;
        encryptionHeaderBase64: string;
        expectedSha256: string;
        protectedMetadata?: MetadataEnvelope;
        plaintextMime?: string;
    },
    request = browserRequest,
): Promise<ProtectedResumeReceipt> {
    if (!Number.isSafeInteger(params.length) || params.length < 80) {
        throw new Error('Invalid protected upload length.');
    }
    if (!Number.isSafeInteger(params.connectionId) || params.connectionId < 1) {
        throw new Error('Invalid storage connection identifier.');
    }
    if (!/^[0-9a-f]{64}$/.test(params.expectedSha256)) {
        throw new Error('Invalid expected ciphertext SHA-256.');
    }
    const headers = new Headers({
        'Tus-Resumable': '1.0.0',
        'Content-Type': 'application/json',
        Accept: 'application/json',
    });
    const csrf = readCsrfToken();
    if (csrf) headers.set('X-CSRF-TOKEN', csrf);

    const payload: Record<string, unknown> = {
        length: params.length,
        connection_id: params.connectionId,
        directory_id: params.directoryId ? Number(params.directoryId) : null,
        filename: params.filename,
        encryption_header: params.encryptionHeaderBase64,
        expected_sha256: params.expectedSha256,
    };
    if (params.protectedMetadata) {
        payload.protected_metadata = params.protectedMetadata;
    } else if (params.plaintextMime) {
        payload.plaintext_mime = params.plaintextMime;
    }

    const response = await request('/tus/register', {
        method: 'POST',
        headers,
        body: JSON.stringify(payload),
    });
    if (response.status !== 201) {
        const body = await response.text().catch(() => '');
        throw new Error(body || `Protected upload registration failed (${response.status}).`);
    }
    const location = response.headers.get('Location') ?? '';
    if (!/^\/tus\/[0-9a-f-]{36}$/i.test(location)) {
        throw new Error('Invalid protected upload Location header.');
    }
    return {
        path: location,
        length: String(params.length),
        sha256: params.expectedSha256,
    };
}

function isOpaqueMetadataEnvelope(value: unknown): value is MetadataEnvelope {
    if (!value || typeof value !== 'object') return false;
    const obj = value as Record<string, unknown>;
    return (
        obj.version === 1 &&
        typeof obj.salt === 'string' &&
        typeof obj.iv === 'string' &&
        typeof obj.ciphertext === 'string' &&
        !('name' in obj) &&
        !('tags' in obj) &&
        !('description' in obj)
    );
}

function isProtectedIndexEntry(value: unknown): value is ProtectedIndexEntry {
    if (!value || typeof value !== 'object') return false;
    const obj = value as Record<string, unknown>;
    return (
        typeof obj.id === 'string' &&
        (obj.scope === 'connection' || obj.scope === 'managed_drive') &&
        typeof obj.connectionId === 'number' &&
        Number.isSafeInteger(obj.connectionId) &&
        obj.connectionId > 0 &&
        typeof obj.identity === 'string' &&
        /^[0-9a-f]{64}$/.test(obj.identity) &&
        typeof obj.sizeBytes === 'number' &&
        Number.isFinite(obj.sizeBytes) &&
        obj.sizeBytes >= 0 &&
        typeof obj.updatedAtUnix === 'number' &&
        Number.isFinite(obj.updatedAtUnix) &&
        isOpaqueMetadataEnvelope(obj.envelope)
    );
}

export function listProtectedIndexEntries(
    ownerId: string | number,
    storage: Storage | null = defaultStorage(),
): ProtectedIndexEntry[] {
    if (!storage) return [];
    const key = PROTECTED_INDEX_PREFIX + normalizeOwnerId(ownerId);
    try {
        const raw = storage.getItem(key);
        if (!raw) return [];
        const parsed = JSON.parse(raw) as unknown;
        if (!Array.isArray(parsed)) return [];
        return parsed.filter(isProtectedIndexEntry);
    } catch {
        return [];
    }
}

export function saveProtectedIndexEntry(
    ownerId: string | number,
    entry: ProtectedIndexEntry,
    storage: Storage | null = defaultStorage(),
): void {
    if (!storage || !isProtectedIndexEntry(entry)) return;
    const key = PROTECTED_INDEX_PREFIX + normalizeOwnerId(ownerId);
    const current = listProtectedIndexEntries(ownerId, storage).filter((item) => item.identity !== entry.identity);
    const next = [entry, ...current].slice(0, MAX_STORED_ENTRIES);
    try {
        storage.setItem(key, JSON.stringify(next));
    } catch {
        /* Storage quota errors remain non-fatal for upload execution. */
    }
}

export function removeProtectedIndexEntry(
    ownerId: string | number,
    identity: string,
    storage: Storage | null = defaultStorage(),
): void {
    if (!storage) return;
    const key = PROTECTED_INDEX_PREFIX + normalizeOwnerId(ownerId);
    const next = listProtectedIndexEntries(ownerId, storage).filter((item) => item.identity !== identity);
    try {
        if (next.length === 0) storage.removeItem(key);
        else storage.setItem(key, JSON.stringify(next));
    } catch {
        /* Ignore storage errors. */
    }
}

export async function decryptProtectedIndex(
    ownerId: string | number,
    resolveVaultKey: (context: VaultContext) => CryptoKey | null,
    storage: Storage | null = defaultStorage(),
): Promise<{
    items: ProtectedCatalogItem[];
    lockedContexts: Array<{ scope: VaultScope; connectionId: number }>;
}> {
    const userId = Number(normalizeOwnerId(ownerId));
    const entries = listProtectedIndexEntries(ownerId, storage);
    const items: ProtectedCatalogItem[] = [];
    const lockedMap = new Map<string, { scope: VaultScope; connectionId: number }>();

    for (const entry of entries) {
        const context: VaultContext = {
            userId,
            connectionId: entry.connectionId,
            ...(entry.scope === 'managed_drive' ? { scope: 'managed_drive' as const } : {}),
        };
        const vaultKey = resolveVaultKey(context);
        if (!vaultKey) {
            lockedMap.set(`${entry.scope}:${entry.connectionId}`, {
                scope: entry.scope,
                connectionId: entry.connectionId,
            });
            continue;
        }
        try {
            const meta = await decryptMetadata(entry.envelope, vaultKey, context, entry.identity);
            items.push({
                id: entry.fileId ?? entry.id,
                kind: 'file',
                name: meta.name,
                original_name: meta.name,
                mime_type: meta.mime,
                size_bytes: entry.sizeBytes,
                created_at_unix: entry.updatedAtUnix,
                updated_at_unix: entry.updatedAtUnix,
                description: meta.description || null,
                tags: meta.tags,
                provider: entry.scope === 'managed_drive' ? 'telegram_managed' : 'telegram',
            });
        } catch {
            lockedMap.set(`${entry.scope}:${entry.connectionId}`, {
                scope: entry.scope,
                connectionId: entry.connectionId,
            });
        }
    }

    return { items, lockedContexts: Array.from(lockedMap.values()) };
}

function isStoredReceipt(value: unknown): value is StoredProtectedTusReceipt {
    if (!value || typeof value !== 'object') return false;
    const obj = value as Record<string, unknown>;
    return (
        typeof obj.path === 'string' &&
        /^\/tus\/[0-9a-f-]{36}$/i.test(obj.path) &&
        typeof obj.length === 'string' &&
        /^[1-9][0-9]*$/.test(obj.length) &&
        typeof obj.sha256 === 'string' &&
        /^[0-9a-f]{64}$/.test(obj.sha256) &&
        typeof obj.stageId === 'string' &&
        typeof obj.updatedAtUnix === 'number' &&
        Number.isFinite(obj.updatedAtUnix)
    );
}

export function listProtectedTusReceipts(
    ownerId: string | number,
    storage: Storage | null = defaultStorage(),
): StoredProtectedTusReceipt[] {
    if (!storage) return [];
    const key = PROTECTED_RECEIPTS_PREFIX + normalizeOwnerId(ownerId);
    try {
        const raw = storage.getItem(key);
        if (!raw) return [];
        const parsed = JSON.parse(raw) as unknown;
        if (!Array.isArray(parsed)) return [];
        return parsed.filter(isStoredReceipt);
    } catch {
        return [];
    }
}

export function saveProtectedTusReceipt(
    ownerId: string | number,
    receipt: StoredProtectedTusReceipt,
    storage: Storage | null = defaultStorage(),
): void {
    if (!storage || !isStoredReceipt(receipt)) return;
    const key = PROTECTED_RECEIPTS_PREFIX + normalizeOwnerId(ownerId);
    const next = [receipt, ...listProtectedTusReceipts(ownerId, storage).filter((r) => r.path !== receipt.path)].slice(
        0,
        100,
    );
    try {
        storage.setItem(key, JSON.stringify(next));
    } catch {
        /* Ignore storage quota errors. */
    }
}

export function getProtectedTusReceipt(
    ownerId: string | number,
    path: string,
    storage: Storage | null = defaultStorage(),
): StoredProtectedTusReceipt | null {
    return listProtectedTusReceipts(ownerId, storage).find((r) => r.path === path) ?? null;
}

export function removeProtectedTusReceipt(
    ownerId: string | number,
    path: string,
    storage: Storage | null = defaultStorage(),
): void {
    if (!storage) return;
    const key = PROTECTED_RECEIPTS_PREFIX + normalizeOwnerId(ownerId);
    const next = listProtectedTusReceipts(ownerId, storage).filter((r) => r.path !== path);
    try {
        if (next.length === 0) storage.removeItem(key);
        else storage.setItem(key, JSON.stringify(next));
    } catch {
        /* Ignore storage errors. */
    }
}
