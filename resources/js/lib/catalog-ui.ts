import { extractFirstValidationError, localizeServerError } from './localized-errors.ts';

export type Folder = {
    id: string;
    name: string;
    parent_id: string | null;
    trashed: boolean;
    original_location?: string;
};
export type FileEntry = {
    id: string;
    name: string;
    original_name: string;
    size_bytes: string;
    mime_type: string;
    extension: string | null;
    sha256: string;
    directory_id: string | null;
    trashed: boolean;
    original_location?: string;
    favorite?: boolean;
    tags: string[];
    metadata_revision?: string;
    current_version?: number;
};
export type Page<T> = {
    data: T[];
    next_cursor: string | null;
    total?: number;
    page?: number;
    per_page?: number;
};
export const PAGE_SIZE_OPTIONS = [25, 50, 100, 200] as const;
export type PageSizeOption = (typeof PAGE_SIZE_OPTIONS)[number];
export const VIRTUALIZE_THRESHOLD = 100;

export function normalizePageSize(value: unknown, fallback: PageSizeOption = 50): PageSizeOption {
    const num = typeof value === 'number' ? value : Number(value);
    return (PAGE_SIZE_OPTIONS as readonly number[]).includes(num) ? (num as PageSizeOption) : fallback;
}

export function computePagination(total: number, page: number, perPage: number) {
    const safePerPage = Math.max(1, Math.floor(perPage));
    const safeTotal = Math.max(0, Math.floor(total));
    const totalPages = Math.max(1, Math.ceil(safeTotal / safePerPage));
    const currentPage = Math.min(totalPages, Math.max(1, Math.floor(page)));
    const start = safeTotal === 0 ? 0 : (currentPage - 1) * safePerPage + 1;
    const end = Math.min(safeTotal, currentPage * safePerPage);
    return {
        total: safeTotal,
        perPage: safePerPage,
        totalPages,
        currentPage,
        hasPrev: currentPage > 1,
        hasNext: currentPage < totalPages,
        start,
        end,
    };
}

export function parsePageInput(raw: string, totalPages: number): number | null {
    const trimmed = raw.trim();
    if (!/^\d+$/.test(trimmed)) return null;
    const parsed = Number(trimmed);
    const max = Math.max(1, Math.floor(totalPages));
    if (!Number.isSafeInteger(parsed) || parsed < 1 || parsed > max) return null;
    return parsed;
}

export function appendUniqueById<T extends { id: string }>(existing: readonly T[], incoming: readonly T[]): T[] {
    if (incoming.length === 0) return existing.slice();
    const seen = new Set(existing.map((item) => item.id));
    const merged = existing.slice();
    for (const item of incoming) {
        if (!seen.has(item.id)) {
            seen.add(item.id);
            merged.push(item);
        }
    }
    return merged;
}

export function buildPageWindow(currentPage: number, totalPages: number): Array<number | 'ellipsis'> {
    if (totalPages <= 1) return [];
    const safeCurrent = Math.min(totalPages, Math.max(1, Math.floor(currentPage)));
    const keep = new Set<number>([1, totalPages, safeCurrent]);
    if (safeCurrent - 1 >= 1) keep.add(safeCurrent - 1);
    if (safeCurrent + 1 <= totalPages) keep.add(safeCurrent + 1);
    const sorted = Array.from(keep).sort((a, b) => a - b);
    const out: Array<number | 'ellipsis'> = [];
    for (let i = 0; i < sorted.length; i++) {
        if (i > 0 && sorted[i] - sorted[i - 1] > 1) out.push('ellipsis');
        out.push(sorted[i]);
    }
    return out;
}

export type Crumb = Pick<Folder, 'id' | 'name'>;
export type DownloadStatus = {
    state: 'local' | 'missing' | 'queued' | 'retry_waiting' | 'paused' | 'removing' | 'ready' | 'failed';
    confirmed_bytes: string;
    total_bytes: string;
};
export type Locale = 'en' | 'fa';
export const button =
    'rounded-md border border-zinc-300 px-3 py-1.5 text-sm font-medium hover:bg-zinc-100 disabled:opacity-50 dark:border-zinc-700 dark:hover:bg-zinc-800 focus-visible:outline-2 focus-visible:outline-sky-500';
export const empty = <T>(): Page<T> => ({ data: [], next_cursor: null, total: 0 });
export function url(
    path: string,
    directory: string | null,
    trash = false,
    before?: string,
    globalTrash = false,
    perPage?: number,
    page?: number,
) {
    const query = new URLSearchParams();
    if (directory) query.set('directory', directory);
    if (trash) query.set('trash', '1');
    if (globalTrash) query.set('trash_scope', 'all');
    if (before) query.set('before', before);
    else if (page !== undefined && page > 1) query.set('page', String(page));
    if (perPage !== undefined && perPage !== 50) query.set('per_page', String(perPage));
    return query.size ? path + '?' + query.toString() : path;
}
export class RequestError extends Error {
    readonly status: number;
    readonly serverMessage: string | null;
    readonly validationErrors: Record<string, string> | null;
    readonly headers: Headers | null;
    constructor(
        status: number,
        serverMessage: string | null = null,
        validationErrors: Record<string, string> | null = null,
        headers: Headers | null = null,
    ) {
        super(serverMessage || 'HTTP ' + status);
        this.status = status;
        this.serverMessage = serverMessage;
        this.validationErrors = validationErrors;
        this.headers = headers;
    }
}
async function checkedResponse(path: string, init?: RequestInit): Promise<Response> {
    const headers = new Headers(init?.headers);
    if (!headers.has('Accept')) headers.set('Accept', 'application/json');
    const response = await fetch(path, {
        ...init,
        credentials: 'same-origin',
        headers,
    });
    if (!response.ok) {
        const effectiveStatus =
            response.status === 403 && response.headers.get('x-csrf-error') === 'token-mismatch'
                ? 419
                : response.status;
        let serverMessage: string | null = null;
        let validationErrors: Record<string, string> | null = null;
        const contentType = response.headers.get('content-type') ?? '';
        if (contentType.includes('application/json') && typeof response.json === 'function') {
            try {
                const payload: unknown = await response.json();
                const extracted = extractFirstValidationError(payload);
                serverMessage = extracted.message;
                validationErrors = extracted.errors;
            } catch {
                // Ignore malformed JSON error bodies.
            }
        }
        throw new RequestError(effectiveStatus, serverMessage, validationErrors, response.headers);
    }
    return response;
}

async function parseJson<T>(response: Response): Promise<T> {
    if (response.status === 204) return undefined as T;
    return (await response.json()) as T;
}
export async function json<T>(path: string, init?: RequestInit): Promise<T> {
    return parseJson<T>(await checkedResponse(path, init));
}
type MutationMethod = 'POST' | 'PUT' | 'PATCH' | 'DELETE';
export async function mutate<T>(
    path: string,
    method: MutationMethod,
    body?: unknown,
    signal?: AbortSignal,
): Promise<T> {
    return parseJson<T>(await mutationResponse(path, method, body, signal));
}
export async function mutationResponse(
    path: string,
    method: MutationMethod,
    body?: unknown,
    signal?: AbortSignal,
): Promise<Response> {
    const token = document.querySelector<HTMLMetaElement>('meta[name="csrf-token"]')?.content;
    if (!token) throw new RequestError(419);
    return checkedResponse(path, {
        signal,
        method,
        headers: {
            'X-CSRF-TOKEN': token,
            ...(body === undefined ? {} : { 'Content-Type': 'application/json' }),
        },
        ...(body === undefined ? {} : { body: JSON.stringify(body) }),
    });
}
export function errorLabel(error: unknown, locale: Locale): string {
    const status = error instanceof RequestError ? error.status : null;
    const serverMessage = error instanceof RequestError ? error.serverMessage : null;
    return localizeServerError(status, serverMessage, locale);
}
