import { parseByteCount } from '../../lib/byte-units.ts';
import type { Locale } from '../../lib/catalog-ui.ts';

export type ToastPosition = { x: number; y: number };
export type ViewportSize = { width: number; height: number };
export type ToastSize = { width: number; height: number };

export const TOAST_POSITION_STORAGE_KEY = 'roxifile.transfer-toast-pos.v1';
export const TOAST_COMPACT_STORAGE_KEY = 'roxifile.transfer-toast-compact.v1';

export type ToastTone = 'uploading' | 'downloading' | 'attention' | 'complete' | 'idle';

export type ToastUploadLike = {
    id: string;
    name: string;
    state: string;
    total_bytes: string;
    ingress_bytes: string;
    confirmed_bytes: string;
    verified: boolean;
    expired: boolean;
    terminated?: boolean;
};

export type ToastQueueLike = {
    key: string;
    name: string;
    size: string;
    path: string | null;
    state: string;
};

export type ToastDownloadLike = {
    object_id: string;
    name: string;
    total_bytes: string;
    confirmed_bytes: string;
    state: string;
};

export type ToastBrowserDownloadLike = {
    object_id: string;
    name: string;
    total_bytes: string;
    bytes: bigint;
    state: string;
};

export type ToastRateLike = {
    ingress: bigint;
    telegram: bigint;
    samples: number;
};

const TERMINAL_STATES = new Set(['completed', 'cancelled', 'failed']);
const ATTENTION_UPLOAD_STATES = new Set(['failed', 'paused', 'needs_review', 'retry_waiting']);
const ATTENTION_DOWNLOAD_STATES = new Set(['failed', 'paused', 'retry_waiting']);
const ACTIVE_DOWNLOAD_STATES = new Set(['queued', 'retry_waiting', 'removing', 'paused']);
const BUSY_BROWSER_STATES = new Set(['choosing', 'receiving', 'saving']);

export function clampToastPosition(
    pos: ToastPosition,
    size: ToastSize,
    viewport: ViewportSize,
    margin = 12,
): ToastPosition {
    const safeWidth = Math.max(0, viewport.width);
    const safeHeight = Math.max(0, viewport.height);
    const maxX = Math.max(margin, safeWidth - size.width - margin);
    const maxY = Math.max(margin, safeHeight - size.height - margin);
    const x = Number.isFinite(pos.x) ? Math.min(maxX, Math.max(margin, Math.round(pos.x))) : margin;
    const y = Number.isFinite(pos.y) ? Math.min(maxY, Math.max(margin, Math.round(pos.y))) : margin;
    return { x, y };
}

export function nudgeToastPosition(
    pos: ToastPosition,
    key: string,
    step: number,
    size: ToastSize,
    viewport: ViewportSize,
    margin = 12,
): ToastPosition | null {
    const delta =
        key === 'ArrowLeft'
            ? { dx: -step, dy: 0 }
            : key === 'ArrowRight'
              ? { dx: step, dy: 0 }
              : key === 'ArrowUp'
                ? { dx: 0, dy: -step }
                : key === 'ArrowDown'
                  ? { dx: 0, dy: step }
                  : null;
    if (!delta) return null;
    return clampToastPosition({ x: pos.x + delta.dx, y: pos.y + delta.dy }, size, viewport, margin);
}

export function readStoredToastPosition(): ToastPosition | null {
    try {
        if (typeof localStorage === 'undefined') return null;
        const raw = localStorage.getItem(TOAST_POSITION_STORAGE_KEY);
        if (!raw) return null;
        const parsed: unknown = JSON.parse(raw);
        if (
            parsed &&
            typeof parsed === 'object' &&
            'x' in parsed &&
            'y' in parsed &&
            typeof parsed.x === 'number' &&
            typeof parsed.y === 'number' &&
            Number.isFinite(parsed.x) &&
            Number.isFinite(parsed.y)
        ) {
            return { x: parsed.x, y: parsed.y };
        }
        return null;
    } catch {
        return null;
    }
}

export function writeStoredToastPosition(pos: ToastPosition | null): void {
    try {
        if (typeof localStorage === 'undefined') return;
        if (!pos) localStorage.removeItem(TOAST_POSITION_STORAGE_KEY);
        else
            localStorage.setItem(
                TOAST_POSITION_STORAGE_KEY,
                JSON.stringify({ x: Math.round(pos.x), y: Math.round(pos.y) }),
            );
    } catch {
        /* ignore storage quota/privacy failures */
    }
}

export function readStoredToastCompact(): boolean {
    try {
        if (typeof localStorage === 'undefined') return false;
        return localStorage.getItem(TOAST_COMPACT_STORAGE_KEY) === '1';
    } catch {
        return false;
    }
}

export function writeStoredToastCompact(compact: boolean): void {
    try {
        if (typeof localStorage === 'undefined') return;
        if (compact) localStorage.setItem(TOAST_COMPACT_STORAGE_KEY, '1');
        else localStorage.removeItem(TOAST_COMPACT_STORAGE_KEY);
    } catch {
        /* ignore storage quota/privacy failures */
    }
}

function safeBytes(value: string): bigint {
    try {
        return parseByteCount(value);
    } catch {
        return 0n;
    }
}

export type TransferToastSummary = {
    tone: ToastTone;
    activeUploadCount: number;
    localOnlyCount: number;
    queuedCount: number;
    inFlightCount: number;
    totalBatchFiles: number;
    completedCount: number;
    attentionCount: number;
    activeDownloadCount: number;
    hasActivity: boolean;
    confirmedPercent: number;
    ingressPercent: number;
    aggregateRate: bigint;
    primaryName: string | null;
    isSingleFile: boolean;
    completionSignature: string;
};

export function computeTransferToastSummary({
    uploads,
    downloads,
    queue,
    browserRecords,
    rates,
    activeQueueKey,
}: {
    uploads: readonly ToastUploadLike[];
    downloads: readonly ToastDownloadLike[];
    queue: readonly ToastQueueLike[];
    browserRecords: readonly ToastBrowserDownloadLike[];
    rates: Readonly<Record<string, ToastRateLike>>;
    activeQueueKey: string | null;
}): TransferToastSummary {
    const activeUploads = uploads.filter((u) => !TERMINAL_STATES.has(u.state) && !u.expired);
    const localOnly = queue.filter((q) => !q.path || !uploads.some((u) => '/tus/' + u.id === q.path));
    const activeUploadCount = activeUploads.length + localOnly.length;

    const queuedUploads = activeUploads.filter((u) => u.state === 'queued').length;
    const queuedLocal = localOnly.filter((q) => q.state === 'queued' && q.key !== activeQueueKey).length;
    const queuedCount = queuedUploads + queuedLocal;
    const inFlightCount = Math.max(0, activeUploadCount - queuedCount);

    const activeCacheDownloads = downloads.filter((d) => ACTIVE_DOWNLOAD_STATES.has(d.state));
    const activeBrowserDownloads = browserRecords.filter((r) => BUSY_BROWSER_STATES.has(r.state));
    const activeDownloadCount = activeCacheDownloads.length + activeBrowserDownloads.length;

    const attentionCount =
        uploads.filter((u) => u.expired || ATTENTION_UPLOAD_STATES.has(u.state)).length +
        downloads.filter((d) => ATTENTION_DOWNLOAD_STATES.has(d.state)).length +
        localOnly.filter((q) => q.state === 'failed' || q.state === 'reselect' || q.state === 'review').length;

    const eligibleUploads = uploads.filter(
        (u) => !u.expired && !['failed', 'cancelled', 'cancellation_requested'].includes(u.state),
    );
    const pendingLocal = queue.filter((q) => !q.path && q.state !== 'review');
    const completedCount = eligibleUploads.filter((u) => u.state === 'completed' && u.verified).length;
    const totalBatchFiles = eligibleUploads.length + pendingLocal.length;

    const totalBytes =
        eligibleUploads.reduce((sum, u) => sum + safeBytes(u.total_bytes), 0n) +
        pendingLocal.reduce((sum, q) => sum + safeBytes(q.size), 0n);
    const confirmedBytes = eligibleUploads.reduce((sum, u) => sum + safeBytes(u.confirmed_bytes), 0n);
    const ingressBytes = eligibleUploads.reduce((sum, u) => sum + safeBytes(u.ingress_bytes), 0n);

    const allVerified =
        eligibleUploads.length > 0 &&
        pendingLocal.length === 0 &&
        eligibleUploads.every((u) => u.state === 'completed' && u.verified);

    let confirmedPercent = 0;
    let ingressPercent = 0;

    if (activeUploadCount > 0 || (allVerified && completedCount > 0)) {
        confirmedPercent = allVerified
            ? 100
            : totalBytes === 0n
              ? 0
              : Math.min(99, Number((confirmedBytes * 100n) / totalBytes));
        ingressPercent = allVerified
            ? 100
            : totalBytes === 0n
              ? 0
              : Math.min(100, Number((ingressBytes * 100n) / totalBytes));
    } else if (activeDownloadCount > 0) {
        const dlTotal =
            activeCacheDownloads.reduce((s, d) => s + safeBytes(d.total_bytes), 0n) +
            activeBrowserDownloads.reduce((s, r) => s + safeBytes(r.total_bytes), 0n);
        const dlDone =
            activeCacheDownloads.reduce((s, d) => s + safeBytes(d.confirmed_bytes), 0n) +
            activeBrowserDownloads.reduce((s, r) => s + r.bytes, 0n);
        confirmedPercent = dlTotal === 0n ? 0 : Math.min(99, Number((dlDone * 100n) / dlTotal));
        ingressPercent = confirmedPercent;
    }

    let ingressRate = 0n;
    let telegramRate = 0n;
    for (const u of activeUploads) {
        const r = rates[u.id];
        if (!r) continue;
        if (r.ingress > 0n) ingressRate += r.ingress;
        if (r.telegram > 0n) telegramRate += r.telegram;
    }
    const aggregateRate = telegramRate > 0n ? telegramRate : ingressRate;

    const currentLocal = localOnly.find((q) => q.key === activeQueueKey) ?? localOnly[0];
    const currentRemote =
        activeUploads.find((u) => !['queued', 'paused'].includes(u.state)) ??
        activeUploads[0] ??
        uploads.find((u) => u.expired || ATTENTION_UPLOAD_STATES.has(u.state));
    const currentDownload = activeBrowserDownloads[0] ?? activeCacheDownloads[0];
    const primaryName =
        currentLocal?.name ?? currentRemote?.name ?? currentDownload?.name ?? eligibleUploads[0]?.name ?? null;

    const hasActivity = activeUploadCount > 0 || activeDownloadCount > 0 || attentionCount > 0;
    const tone: ToastTone =
        attentionCount > 0 && inFlightCount === 0 && activeDownloadCount === 0
            ? 'attention'
            : activeUploadCount > 0
              ? 'uploading'
              : activeDownloadCount > 0
                ? 'downloading'
                : allVerified
                  ? 'complete'
                  : 'idle';

    const completionSignature = allVerified
        ? eligibleUploads
              .map((u) => u.id)
              .sort()
              .join(',')
        : '';

    const isSingleFile = activeUploadCount + activeDownloadCount === 1 && queuedCount === 0 && totalBatchFiles <= 1;

    return {
        tone,
        activeUploadCount,
        localOnlyCount: localOnly.length,
        queuedCount,
        inFlightCount,
        totalBatchFiles,
        completedCount,
        attentionCount,
        activeDownloadCount,
        hasActivity,
        confirmedPercent,
        ingressPercent: Math.max(ingressPercent, confirmedPercent),
        aggregateRate,
        primaryName,
        isSingleFile,
        completionSignature,
    };
}

export function formatPlayfulToastHeadline(summary: TransferToastSummary, locale: Locale): string {
    const fa = locale === 'fa';
    if (summary.tone === 'attention') {
        return fa
            ? summary.attentionCount > 1
                ? `${summary.attentionCount} مورد یه کوچولو گیر کرد!`
                : 'یه کوچولو گیر کرد — ببینیم!'
            : summary.attentionCount > 1
              ? `${summary.attentionCount} transfers need a quick peek`
              : 'Tiny hiccup — take a quick peek';
    }
    if (summary.tone === 'complete') {
        return fa
            ? summary.completedCount > 1
                ? `ایول! هر ${summary.completedCount} فایل امن رسید`
                : 'ایول! فایل با خیال راحت نشست'
            : summary.completedCount > 1
              ? `Boom! All ${summary.completedCount} files landed safely`
              : 'Boom! Uploaded and verified';
    }
    if (summary.tone === 'downloading') {
        return fa
            ? summary.activeDownloadCount > 1
                ? `در حال آوردن ${summary.activeDownloadCount} فایل…`
                : 'دارم فایلت رو میارم…'
            : summary.activeDownloadCount > 1
              ? `Grabbing ${summary.activeDownloadCount} files…`
              : 'Fetching your file…';
    }
    if (summary.tone === 'uploading') {
        if (summary.isSingleFile) {
            return summary.confirmedPercent >= 90
                ? fa
                    ? 'داریم مهر تأیید می‌زنیم…'
                    : 'Stamping the verified seal…'
                : fa
                  ? 'در حال پرواز به ابرها…'
                  : 'Taking flight to the cloud…';
        }
        return fa
            ? summary.queuedCount > 0
                ? `${summary.activeUploadCount} فایل (${summary.queuedCount} در صف)`
                : `در حال ارسال ${summary.activeUploadCount} فایل…`
            : summary.queuedCount > 0
              ? `${summary.activeUploadCount} files (${summary.queuedCount} queued)`
              : `Sending ${summary.activeUploadCount} files…`;
    }
    return fa ? 'انتقال‌ها' : 'Transfers';
}
