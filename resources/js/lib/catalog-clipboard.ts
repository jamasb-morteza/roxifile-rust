export const CATALOG_CLIPBOARD_STORAGE_KEY = 'roxifile.catalog.clipboard';
export const CATALOG_CLIPBOARD_EVENT = 'roxifile:catalog-clipboard';

export type ClipboardMode = 'copy' | 'cut';

export type ClipboardItem = {
    kind: 'file' | 'directory';
    id: string;
    name: string;
};

export type CatalogClipboardState = {
    mode: ClipboardMode;
    items: ClipboardItem[];
    sourceDirectory: string | null;
    owner: string;
    stagedAt: number;
};

function notifyClipboardChange(): void {
    if (typeof window !== 'undefined' && typeof window.dispatchEvent === 'function') {
        window.dispatchEvent(new Event(CATALOG_CLIPBOARD_EVENT));
    }
}

export function stageCatalogClipboard(
    mode: ClipboardMode,
    items: readonly ClipboardItem[],
    sourceDirectory: string | null,
    owner: string,
    maxItems = 100,
): CatalogClipboardState | null {
    const limit = Math.max(1, Math.floor(maxItems));
    const seen = new Set<string>();
    const deduped: ClipboardItem[] = [];

    for (const item of items) {
        if (!item || (item.kind !== 'file' && item.kind !== 'directory') || !item.id) continue;
        const key = `${item.kind}:${item.id}`;
        if (seen.has(key)) continue;
        seen.add(key);
        deduped.push({ kind: item.kind, id: item.id, name: item.name });
        if (deduped.length >= limit) break;
    }

    if (deduped.length === 0) return null;

    return {
        mode,
        items: deduped,
        sourceDirectory,
        owner,
        stagedAt: Date.now(),
    };
}

export function saveCatalogClipboard(
    state: CatalogClipboardState | null,
    storage?: Pick<Storage, 'setItem' | 'removeItem'> | null,
): void {
    try {
        const target = storage === undefined ? (typeof window !== 'undefined' ? window.sessionStorage : null) : storage;
        if (!target) return;
        if (!state || state.items.length === 0) {
            target.removeItem(CATALOG_CLIPBOARD_STORAGE_KEY);
        } else {
            target.setItem(CATALOG_CLIPBOARD_STORAGE_KEY, JSON.stringify(state));
        }
        notifyClipboardChange();
    } catch {
        // Ignore private-browsing storage restrictions.
    }
}

function isValidClipboardItem(raw: unknown): raw is ClipboardItem {
    if (!raw || typeof raw !== 'object') return false;
    const item = raw as Record<string, unknown>;
    return (
        (item.kind === 'file' || item.kind === 'directory') &&
        typeof item.id === 'string' &&
        item.id.length > 0 &&
        typeof item.name === 'string'
    );
}

export function loadCatalogClipboard(
    owner: string,
    storage?: Pick<Storage, 'getItem' | 'removeItem'> | null,
): CatalogClipboardState | null {
    try {
        const target = storage === undefined ? (typeof window !== 'undefined' ? window.sessionStorage : null) : storage;
        if (!target) return null;
        const raw = target.getItem(CATALOG_CLIPBOARD_STORAGE_KEY);
        if (!raw) return null;

        const parsed: unknown = JSON.parse(raw);
        if (!parsed || typeof parsed !== 'object') return null;
        const data = parsed as Record<string, unknown>;
        if (data.mode !== 'copy' && data.mode !== 'cut') return null;
        if (!Array.isArray(data.items) || data.items.length === 0) return null;
        const items = data.items.filter(isValidClipboardItem);
        if (items.length === 0) return null;

        const storedOwner = typeof data.owner === 'string' ? data.owner : '';
        if (owner && storedOwner && storedOwner !== owner) {
            return null;
        }

        const sourceDirectory = typeof data.sourceDirectory === 'string' ? data.sourceDirectory : null;
        const stagedAt = typeof data.stagedAt === 'number' && Number.isFinite(data.stagedAt) ? data.stagedAt : 0;

        return {
            mode: data.mode,
            items,
            sourceDirectory,
            owner: storedOwner,
            stagedAt,
        };
    } catch {
        return null;
    }
}

export function clearCatalogClipboard(storage?: Pick<Storage, 'removeItem'> | null): void {
    try {
        const target = storage === undefined ? (typeof window !== 'undefined' ? window.sessionStorage : null) : storage;
        if (!target) return;
        target.removeItem(CATALOG_CLIPBOARD_STORAGE_KEY);
        notifyClipboardChange();
    } catch {
        // Ignore storage restrictions.
    }
}

export function canPasteClipboard(
    state: CatalogClipboardState | null,
    targetDirectory: string | null,
    opts: { trash: boolean; collection?: string | null; unavailable?: boolean },
): boolean {
    if (!state || state.items.length === 0) return false;
    if (opts.trash || opts.collection || opts.unavailable) return false;
    if (
        targetDirectory !== null &&
        state.items.some((item) => item.kind === 'directory' && item.id === targetDirectory)
    ) {
        return false;
    }
    if (state.mode === 'cut' && state.sourceDirectory === targetDirectory) {
        return false;
    }
    return true;
}

export function isClipboardCutItem(
    state: CatalogClipboardState | null,
    kind: 'file' | 'directory',
    id: string,
): boolean {
    return !!state && state.mode === 'cut' && state.items.some((item) => item.kind === kind && item.id === id);
}
