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
export type Page<T> = { data: T[]; next_cursor: string | null };
export type Crumb = Pick<Folder, 'id' | 'name'>;
export type DownloadStatus = {
    state: 'local' | 'missing' | 'queued' | 'retry_waiting' | 'paused' | 'removing' | 'ready' | 'failed';
    confirmed_bytes: string;
    total_bytes: string;
};
export type Locale = 'en' | 'fa';
export const button =
    'rounded-md border border-zinc-300 px-3 py-1.5 text-sm font-medium hover:bg-zinc-100 disabled:opacity-50 dark:border-zinc-700 dark:hover:bg-zinc-800 focus-visible:outline-2 focus-visible:outline-sky-500';
export const empty = <T>(): Page<T> => ({ data: [], next_cursor: null });
export function url(path: string, directory: string | null, trash = false, before?: string, globalTrash = false) {
    const query = new URLSearchParams();
    if (directory) query.set('directory', directory);
    if (trash) query.set('trash', '1');
    if (globalTrash) query.set('trash_scope', 'all');
    if (before) query.set('before', before);
    return query.size ? path + '?' + query.toString() : path;
}
export class RequestError extends Error {
    constructor(public readonly status: number) {
        super('HTTP ' + status);
    }
}
export async function json<T>(path: string, init?: RequestInit): Promise<T> {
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
        throw new RequestError(effectiveStatus);
    }
    if (response.status === 204) return undefined as T;
    return (await response.json()) as T;
}
export async function mutate<T>(path: string, method: 'POST' | 'PATCH' | 'DELETE', body?: unknown): Promise<T> {
    const token = document.querySelector<HTMLMetaElement>('meta[name="csrf-token"]')?.content;
    if (!token) throw new RequestError(419);
    return json<T>(path, {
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
    const fa = locale === 'fa';
    if (status === 409)
        return fa
            ? 'تداخل نام، مقصد نامعتبر یا وضعیت غیرمجاز. هیچ تغییر گروهی ناقصی ثبت نشد.'
            : 'Name conflict, invalid destination, or unavailable state. No partial bulk changes were saved.';
    if (status === 401 || status === 419)
        return fa ? 'نشست منقضی شده است. صفحه را دوباره بارگذاری کنید.' : 'Session expired. Reload the page.';
    if (status === 404)
        return fa
            ? 'آیتم یا مقصد در دسترس نیست. صفحه را تازه‌سازی کنید.'
            : 'Entry or destination unavailable. Refresh the page.';
    return fa
        ? 'عملیات انجام نشد' + (status ? ' (' + status + ')' : '') + '؛ قبل از تلاش دوباره وضعیت را بررسی کنید.'
        : 'Request failed' + (status ? ' (' + status + ')' : '') + '. Check the current state before retrying.';
}
