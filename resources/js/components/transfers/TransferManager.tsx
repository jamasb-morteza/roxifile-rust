import { automaticUploadDrive, isRecipientDrive, type UploadDriveLike } from './upload-drive-options';
import { toast } from '@ui-sdk/react/toast';
import DownloadConcurrencyDetails, { type DownloadObservation } from './DownloadConcurrencyDetails';
import ConcurrencyDetails, { type ConcurrencyObservation } from './ConcurrencyDetails';
import { useMeasuredDownloads, type BrowserDownload } from './useMeasuredDownloads';
import { Button, buttonVariants } from '@/components/ui/button';
import { Badge } from '@/components/ui/badge';
import { IconBadge } from '@/components/ui/icon-badge';
import { IconButton } from '@/components/ui/icon-button';
import { AppSelect } from '@/components/ui/select';
import {
    DropdownMenu,
    DropdownMenuTrigger,
    DropdownMenuContent,
    DropdownMenuItem,
} from '@/components/ui/dropdown-menu';
import {
    ArrowDownToLine,
    ArrowUpFromLine,
    ArrowLeftRight,
    Check,
    ChevronDown,
    ChevronUp,
    CircleCheck,
    Copy,
    HardDriveDownload,
    History,
    CloudOff,
    Plus,
    Upload,
    Settings2,
    Bell,
} from 'lucide-react';
import { memo, useEffect, useRef, useState, type ChangeEvent, type DragEvent } from 'react';
import { json, mutate, RequestError, type DownloadStatus, type Locale, type Page } from '../../lib/catalog-ui';
import { parseByteCount } from '../../lib/byte-units';
import { retryCountdown, type RetryObservation } from '../../lib/retry-countdown';
import { readDroppedFiles, type DropItem, type DroppedFile } from '../../lib/dropped-files';
import {
    blobSize,
    browserRequest,
    createUpload,
    CreationUncertain,
    progress,
    resourcePath,
    retryableUploadFailure,
    sourceFingerprint,
    terminateUpload,
    TusError,
    uploadBytes,
    withTransferLock,
} from '../../lib/tus-client';
import { TransferStagingController } from '../../lib/transfer-staging';
import type { TusRecoveryRecord } from '../../lib/tus-offline-recovery';
import { resumeProtectedUpload, type ProtectedResumeReceipt } from '../../lib/protected-tus-resume';
import { sha256OfflineFile } from '../../lib/offlineSha256';
import {
    encryptFileForVault,
    getProtectedTusReceipt,
    removeProtectedTusReceipt,
    saveProtectedIndexEntry,
} from '../../lib/protected-transfer';
import type { VaultContext } from '../../lib/roxif001-crypto';
import { getVaultKey } from '../../lib/vault-session';
import { RealtimeSubscriptionClient, readBrowserCsrfToken, readBrowserReverbConfig } from '../../lib/realtime';
import { UploadDialog } from './UploadDialog';
import CatalogIcon from '../file-manager/CatalogIcon';
import {
    inferTransferMime,
    sumBigIntRates,
    transferToneForState,
    type TransferStatusTone,
} from '../../lib/transfer-ui-helpers';

const button = buttonVariants({
    variant: 'outline',
    size: 'sm',
    className: 'h-auto min-h-8 max-w-full whitespace-normal text-start',
});
type TransferView = 'all' | 'uploads' | 'downloads' | 'history';
type Upload = {
    id: string;
    name: string;
    protected?: boolean;
    metadata_protected?: boolean;
    fingerprint: string | null;
    client_id: string | null;
    state: string;
    total_bytes: string;
    ingress_bytes: string;
    confirmed_bytes: string;
    verified: boolean;
    terminated: boolean;
    expired: boolean;
    configured_concurrency: number;
    concurrency?: ConcurrencyObservation | null;
    concurrency_age_seconds?: number | null;
    active_part_claims: number;
    retry_seconds: number | null;
    retry_remaining_ms: number | null;
    flood_remaining_ms: number | null;
    retry_class: string | null;
    manual_retry_token?: string | null;
    authentication_required?: boolean;
    invalid_session?: boolean;
    dc_migration_required?: boolean;
    directory: string | null;
};
type Download = {
    concurrency?: DownloadObservation | null;
    concurrency_age_seconds?: number | null;
    object_id: string;
    file_id: string | null;
    name: string;
    total_bytes: string;
    confirmed_bytes: string;
    state: string;
    retry_seconds: number | null;
    retry_remaining_ms: number | null;
    flood_remaining_ms: number | null;
    authentication_required?: boolean;
    invalid_session?: boolean;
    dc_migration_required?: boolean;
};
type HistoryEntry = {
    transfer_id: string;
    name: string;
    size_bytes: string;
    completed_at_unix: string;
};
type ManagedDriveOption = {
    id: string;
    label: string;
    destination_kind?: string;
    destination_title?: string | null;
};
type Snapshot = {
    owner: string;
    connections: string[];
    drives?: UploadDriveLike[];
    managed_drive?: ManagedDriveOption | null;
    managed_drives?: ManagedDriveOption[];
    uploads: Upload[];
    downloads: Download[];
    truncated: boolean;
};
type QueueItem = {
    key: string;
    batch: string;
    name: string;
    size: string;
    connection: string;
    driveId?: string | null;
    recipientId?: string | null;
    managedDriveId?: string | null;
    directory: string | null;
    folders: string[];
    fingerprint: string | null;
    path: string | null;
    encryptInBrowser?: boolean;
    protectedReceipt?: ProtectedResumeReceipt | null;
    state: 'queued' | 'paused' | 'reselect' | 'failed' | 'review';
    error?: string;
    retryable?: boolean;
};
type Active = { key: string; path: string | null; phase: string; retry?: number };
type Rate = { ingress: bigint; telegram: bigint; samples: number };
const terminal = new Set(['completed', 'cancelled', 'failed']);
const states: Record<string, [string, string]> = {
    queued: ['Queued', 'در صف'],
    transferring: ['Transferring', 'در حال انتقال'],
    paused: ['Paused', 'متوقف'],
    retry_waiting: ['Retry waiting', 'در انتظار تلاش مجدد'],
    ready_to_publish: ['Ready to publish', 'آماده انتشار'],
    publishing: ['Publishing', 'در حال انتشار'],
    verifying: ['Verifying destination', 'در حال اعتبارسنجی مقصد'],
    needs_review: ['Needs review', 'نیازمند بررسی'],
    cancellation_requested: ['Cancellation requested', 'درخواست لغو ثبت شد'],
    completed: ['Verified complete', 'تکمیل و تأیید شد'],
    cancelled: ['Cancelled', 'لغو شده'],
    failed: ['Failed', 'ناموفق'],
    ready: ['Cache verified; ready to download', 'کش تأیید شد؛ آماده دانلود'],
    removing: ['Removal pending', 'در انتظار حذف کش'],
    expired: ['Expired', 'منقضی شده'],
    fingerprint: ['Checking exact source', 'بررسی محتوای فایل'],
    encrypt: ['Encrypting in browser', 'در حال رمزنگاری در مرورگر'],
    create: ['Creating upload', 'ایجاد آپلود'],
    ingress: ['Uploading to RoxiFile', 'در حال آپلود به روکسی‌فایل'],
    offline: ['Waiting for network', 'در انتظار اتصال شبکه'],
    reselect: ['Reselect source', 'انتخاب دوباره فایل'],
    review: ['Creation uncertain; review before retry', 'ایجاد نامشخص؛ نیازمند بررسی'],
};
function bytes(n: bigint): string {
    let divisor = 1n,
        i = 0;
    const units = ['B', 'KiB', 'MiB', 'GiB', 'TiB', 'PiB', 'EiB'];
    while (i < units.length - 1 && n >= divisor * 1024n) {
        divisor *= 1024n;
        i++;
    }
    return (n / divisor).toString() + (i ? '.' + (((n % divisor) * 10n) / divisor).toString() : '') + ' ' + units[i];
}
const count = (n: string) => bytes(parseByteCount(n));
function formatUnixTime(seconds: string, locale: Locale) {
    const value = Number(seconds);
    if (!Number.isSafeInteger(value) || value < 0) return null;
    return new Intl.DateTimeFormat(locale === 'fa' ? 'fa-IR' : 'en', {
        dateStyle: 'medium',
        timeStyle: 'short',
    }).format(new Date(value * 1000));
}
function queueKey(owner: string) {
    return 'roxifile.transfer-queue.v1:' + owner;
}
function notificationSettingKey(owner: string) {
    return 'roxifile.transfer-notifications.v1:' + owner;
}
function restore(owner: string): QueueItem[] {
    try {
        const value: unknown = JSON.parse(sessionStorage.getItem(queueKey(owner)) ?? '[]');
        if (!Array.isArray(value)) return [];
        const result: QueueItem[] = [];
        for (const x of value.slice(0, 100)) {
            try {
                if (
                    !x ||
                    typeof x.key !== 'string' ||
                    typeof x.name !== 'string' ||
                    typeof x.connection !== 'string' ||
                    !Array.isArray(x.folders) ||
                    x.folders.length > 32 ||
                    !x.folders.every((p: unknown) => typeof p === 'string') ||
                    (x.directory !== null && typeof x.directory !== 'string') ||
                    (x.driveId !== undefined && x.driveId !== null && typeof x.driveId !== 'string') ||
                    (x.recipientId != null &&
                        (typeof x.recipientId !== 'string' ||
                            !/^[1-9]\d*$/.test(x.recipientId) ||
                            !x.driveId ||
                            !x.connection ||
                            x.managedDriveId)) ||
                    (x.managedDriveId !== undefined &&
                        x.managedDriveId !== null &&
                        typeof x.managedDriveId !== 'string')
                )
                    continue;
                parseByteCount(x.size);
                if (x.path !== null) resourcePath(x.path);
                if (x.fingerprint !== null && !/^[0-9a-f]{64}$/.test(x.fingerprint)) continue;
                if (x.path && !x.fingerprint) continue;
                result.push({
                    ...x,
                    batch: typeof x.batch === 'string' ? x.batch : x.key,
                    state:
                        x.state === 'review'
                            ? 'review'
                            : x.state === 'failed' && x.retryable !== true
                              ? 'failed'
                              : 'reselect',
                });
            } catch {
                /* malformed persisted metadata is not a trusted receipt */
            }
        }
        return result;
    } catch {
        return [];
    }
}
function message(error: unknown, locale: Locale): string {
    const fa = locale === 'fa';
    const labels: Record<number, [string, string]> = {
        401: ['Session expired; reload and sign in.', 'نشست منقضی شده؛ دوباره وارد شوید.'],
        403: ['Operation not authorized.', 'عملیات مجاز نیست.'],
        404: ['Transfer, folder, or connection unavailable.', 'انتقال، پوشه یا اتصال در دسترس نیست.'],
        409: [
            'Conflicting state or operation; refresh before retry.',
            'تداخل وضعیت یا عملیات؛ پیش از تلاش مجدد تازه‌سازی کنید.',
        ],
        410: ['Upload expired or terminated.', 'آپلود منقضی یا لغو شده است.'],
        412: ['TUS protocol version unsupported.', 'نسخه پروتکل TUS پشتیبانی نمی‌شود.'],
        413: ['File exceeds the server limit.', 'حجم فایل بیشتر از محدودیت سرور است.'],
        419: ['Session or CSRF token expired; reload.', 'نشست یا توکن CSRF منقضی شده؛ تازه‌سازی کنید.'],
        423: ['Another tab controls this transfer.', 'تب دیگری این انتقال را مدیریت می‌کند.'],
        429: [
            'Forwarding backlog or rate limit; wait before resuming.',
            'بافر ارسال یا محدودیت نرخ؛ پیش از ادامه صبر کنید.',
        ],
        460: ['Chunk checksum mismatch; verify the source and retry.', 'عدم تطابق چک‌سام بخش فایل؛ منبع را بررسی کنید.'],
        507: [
            'Insufficient spool quota or free disk capacity. Free capacity before retrying.',
            'سهمیه یا فضای ذخیره‌سازی کافی نیست. پیش از تلاش مجدد فضا آزاد کنید.',
        ],
    };
    if (error instanceof CreationUncertain)
        return fa
            ? 'نتیجه ایجاد مشخص نیست؛ ابتدا وضعیت سرور را بررسی کنید.'
            : 'Creation outcome unknown; reconcile with the server before retrying.';
    if (error instanceof TusError || error instanceof RequestError)
        return (
            (labels[error.status]?.[fa ? 1 : 0] ?? (fa ? 'درخواست ناموفق' : 'Request failed')) +
            ' (' +
            error.status +
            ')'
        );
    if (error instanceof TypeError)
        return fa
            ? 'ارتباط قطع شد؛ وضعیت سرور را بررسی کنید.'
            : 'Connection interrupted; check server status before retrying.';
    return error instanceof Error ? error.message : fa ? 'درخواست ناموفق' : 'Request failed';
}
// Keep the ticking state local to the label; avoid re-rendering every
// progress bar, queue item and file picker once a second.
function RetryWait({
    row,
    receivedAt,
    stale,
    locale,
}: {
    row: RetryObservation;
    receivedAt: number;
    stale: boolean;
    locale: Locale;
}) {
    const [now, setNow] = useState(receivedAt);
    useEffect(() => {
        if (stale) return;
        const tick = () => setNow(performance.now());
        tick();
        const timer = setInterval(tick, 250);
        return () => clearInterval(timer);
    }, [receivedAt, stale]);
    const wait = retryCountdown(row, receivedAt, Math.max(now, receivedAt), stale);
    if (!wait) return null;
    const fa = locale === 'fa';
    const seconds = new Intl.NumberFormat(fa ? 'fa-IR' : 'en', { useGrouping: false }).format(wait.seconds);
    const duration = seconds + (fa ? ' ثانیه' : 's');
    return (
        <span
            data-retry-countdown={wait.seconds}
            title={fa ? 'پایان انتظار به معنی شروع قطعی انتقال نیست.' : 'Wait expiry does not guarantee dispatch.'}
        >
            {' · '}
            {wait.seconds === 0
                ? fa
                    ? 'در انتظار تأیید وضعیت سرور'
                    : 'Awaiting server status'
                : (wait.flood
                      ? fa
                          ? 'انتظار مؤثر (محدودیت تلگرام): '
                          : 'Effective wait (Telegram FloodWait): '
                      : '') + duration}
            {!wait.automatic && (fa ? ' (توقف/بررسی همچنان لازم است)' : ' (review or pause still applies)')}
        </span>
    );
}

function stateLabel(state: string, locale: Locale) {
    return states[state]?.[locale === 'fa' ? 1 : 0] ?? state;
}
type ProgressStage = {
    label: string;
    bytes: string | null;
    rate?: bigint;
    unavailable?: string;
    zeroComplete?: boolean;
};

function transferCardToneClass(tone: TransferStatusTone): string {
    switch (tone) {
        case 'complete':
            return 'border-emerald-500/30 bg-card dark:border-emerald-400/35';
        case 'danger':
            return 'border-destructive/40 bg-card dark:border-red-400/45';
        case 'waiting':
            return 'border-amber-500/35 bg-card dark:border-amber-400/40';
        case 'active':
            return 'border-sky-500/30 bg-card dark:border-sky-400/35';
        default:
            return 'border-border/75 bg-card';
    }
}

function DualProgress({
    first,
    second,
    total,
    verified,
}: {
    first: ProgressStage;
    second: ProgressStage;
    total: string;
    verified: boolean;
}) {
    const size = parseByteCount(total);
    const percentage = (value: string | null, zeroComplete = verified) => {
        if (value === null) return null;
        const n = parseByteCount(value);
        return size === 0n ? (zeroComplete ? 100 : 0) : Number(((n > size ? size : n) * 10000n) / size) / 100;
    };
    const stages = [
        { ...first, key: 'first', color: 'bg-sky-500/40', percent: percentage(first.bytes, first.zeroComplete) },
        {
            ...second,
            key: 'second',
            color: verified ? 'bg-emerald-500' : 'bg-primary',
            percent: percentage(second.bytes, second.zeroComplete),
        },
    ] as const;
    return (
        <div className="space-y-2" data-dual-progress>
            <div className="grid min-w-0 grid-cols-1 gap-1.5 text-xs sm:grid-cols-2 sm:gap-2">
                {stages.map((stage) => (
                    <div
                        key={stage.key}
                        data-stage-label={stage.key}
                        className="min-w-0 space-y-0.5 rounded-lg border border-border/55 bg-muted/30 px-2.5 py-1.5"
                    >
                        <div className="flex flex-wrap items-center gap-x-1.5 gap-y-0.5">
                            <span className={'size-2 shrink-0 rounded-full ' + stage.color} aria-hidden="true" />
                            <span className="min-w-0 wrap-anywhere font-medium text-foreground/90">{stage.label}</span>
                            {stage.percent !== null && (
                                <span dir="ltr" className="ms-auto font-mono font-semibold tabular-nums">
                                    {Math.floor(stage.percent)}%
                                </span>
                            )}
                        </div>
                        {stage.bytes !== null && stage.percent !== null ? (
                            <>
                                <div
                                    dir="ltr"
                                    className="wrap-anywhere font-mono text-[11px] text-muted-foreground tabular-nums"
                                >
                                    {count(stage.bytes)} / {count(total)}
                                    {stage.rate !== undefined && stage.rate > 0n
                                        ? ' · ' + bytes(stage.rate) + '/s'
                                        : ''}
                                </div>
                                <progress
                                    className="sr-only"
                                    aria-label={stage.label}
                                    aria-valuetext={stage.bytes + ' / ' + total + ' B'}
                                    max={100}
                                    value={stage.percent}
                                />
                            </>
                        ) : (
                            <p className="wrap-anywhere text-[11px] text-muted-foreground">{stage.unavailable}</p>
                        )}
                    </div>
                ))}
            </div>
            <div
                data-dual-track
                aria-hidden="true"
                className="relative h-2 w-full overflow-hidden rounded-full bg-muted"
            >
                {stages.map(
                    (stage) =>
                        stage.percent !== null && (
                            <div
                                key={stage.key}
                                data-progress-stage={stage.key}
                                className={
                                    'absolute inset-y-0 start-0 rounded-full transition-[width] duration-300 ' +
                                    stage.color
                                }
                                style={{ width: stage.percent + '%' }}
                            />
                        ),
                )}
            </div>
        </div>
    );
}
export default memo(function TransferManager({
    directory,
    trash,
    locale,
}: {
    directory: string | null;
    trash: boolean;
    locale: Locale;
}) {
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const measured = useMeasuredDownloads();
    const [expanded, setExpanded] = useState(false);
    const [uploadComposerOpen, setUploadComposerOpen] = useState(false);
    const [view, setView] = useState<TransferView>('all');
    const [uploadFilter, setUploadFilter] = useState<'all' | 'active' | 'finished' | 'attention'>('all');
    const historyDetails = useRef<HTMLDetailsElement>(null);
    const [snapshot, setSnapshot] = useState<Snapshot | null>(null);
    const [receivedAt, setReceivedAt] = useState(0);
    const [rates, setRates] = useState<Record<string, Rate>>({});
    const [queue, setQueue] = useState<QueueItem[]>([]);
    const [active, setActive] = useState<Active | null>(null);
    const [connection, setConnection] = useState('');
    const [driveId, setDriveId] = useState('');
    const [manualDrive, setManualDrive] = useState<UploadDriveLike>();
    const [managedDriveId, setManagedDriveId] = useState('');
    const [encryptInBrowser, setEncryptInBrowser] = useState(false);
    const [destination, setDestination] = useState<{ id: string | null; name: string } | null>(null);
    const [picking, setPicking] = useState(false);
    const [error, setError] = useState('');
    const [stale, setStale] = useState(false);
    const [revision, setRevision] = useState(0);
    const [notices, setNotices] = useState<{ key: string; name: string; state: string }[]>([]);
    const [browserNotifications, setBrowserNotifications] = useState(false);
    const [notificationPermission, setNotificationPermission] = useState<NotificationPermission>('default');
    const [retryCache, setRetryCache] = useState<Download[]>([]);
    const [history, setHistory] = useState<Page<HistoryEntry>>({ data: [], next_cursor: null });
    const [historyLoaded, setHistoryLoaded] = useState(false);
    const [historyLoading, setHistoryLoading] = useState(false);
    const [historyError, setHistoryError] = useState('');
    const [copiedHistoryId, setCopiedHistoryId] = useState<string | null>(null);
    const copiedTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
    const [busyAction, setBusyAction] = useState<string | null>(null);
    const [stagedByTusUrl, setStagedByTusUrl] = useState<Record<string, TusRecoveryRecord>>({});
    const stagingRef = useRef<TransferStagingController | null>(null);
    if (!stagingRef.current) stagingRef.current = new TransferStagingController();
    const hydrationAttemptedRef = useRef(new Set<string>());
    const files = useRef(new Map<string, File>());
    const running = useRef<{ key: string; controller: AbortController; done: Promise<void> } | null>(null);
    const owner = useRef<string | null>(null);
    const historyOwner = useRef<string | null>(null);
    const browserNotificationsRef = useRef(false);
    const browserNotificationKeys = useRef<string[]>([]);
    const previous = useRef<{ snapshot: Snapshot; time: number; rates: Record<string, Rate> } | null>(null);
    const alive = useRef(true);
    const mutation = useRef(false);
    const manualDriveRef = useRef(manualDrive);
    manualDriveRef.current = manualDrive;
    const composerOpenRef = useRef(uploadComposerOpen);
    composerOpenRef.current = uploadComposerOpen;
    const managedDriveIdRef = useRef(managedDriveId);
    managedDriveIdRef.current = managedDriveId;
    const queueRef = useRef(queue);
    queueRef.current = queue;
    const target = destination?.id ?? (destination ? null : directory);
    const availableManagedDrives =
        snapshot?.managed_drives && snapshot.managed_drives.length > 0
            ? snapshot.managed_drives
            : snapshot?.managed_drive
              ? [snapshot.managed_drive]
              : [];
    const activeRecipient =
        manualDrive &&
        snapshot?.drives?.find(
            (d) =>
                d.id === manualDrive.id &&
                d.session_id === manualDrive.session_id &&
                d.destination_kind === manualDrive.destination_kind &&
                d.recipient_id &&
                d.recipient_id === manualDrive.recipient_id &&
                d.destination_title === manualDrive.destination_title,
        );
    const selectedConnection = manualDrive ? (activeRecipient?.session_id ?? '') : connection;
    const selectedDriveId = manualDrive ? (activeRecipient?.id ?? '') : driveId;
    const selectedManagedDrive = availableManagedDrives.find((d) => d.id === managedDriveId) ?? null;
    const notificationsSupported = typeof window !== 'undefined' && 'Notification' in window;
    async function toggleBrowserNotifications() {
        if (!snapshot?.owner || !notificationsSupported) return;
        const key = notificationSettingKey(snapshot.owner);
        if (browserNotificationsRef.current) {
            browserNotificationsRef.current = false;
            setBrowserNotifications(false);
            try {
                localStorage.removeItem(key);
            } catch {
                /* the current tab can still disable notices if storage is unavailable */
            }
            return;
        }
        let permission = Notification.permission;
        if (permission === 'default') permission = await Notification.requestPermission();
        setNotificationPermission(permission);
        if (permission !== 'granted') {
            setError(
                t('Browser notifications are blocked by browser settings.', 'اعلان‌های مرورگر در تنظیمات مسدود شده‌اند.'),
            );
            return;
        }
        browserNotificationsRef.current = true;
        setBrowserNotifications(true);
        try {
            localStorage.setItem(key, '1');
        } catch {
            /* notification permission is still valid for this page session */
        }
    }
    async function loadHistory(before?: string) {
        if (historyLoading || !snapshot?.owner) return;
        setHistoryLoading(true);
        setHistoryError('');
        const requestedOwner = snapshot.owner;
        const query = before ? '?before=' + encodeURIComponent(before) : '';
        try {
            const page = await json<Page<HistoryEntry>>('/transfers/history' + query);
            if (historyOwner.current !== requestedOwner) return;
            setHistory((current) => ({
                data: before ? [...current.data, ...page.data] : page.data,
                next_cursor: page.next_cursor,
            }));
            setHistoryLoaded(true);
        } catch (e) {
            if (historyOwner.current === requestedOwner) setHistoryError(message(e, locale));
        } finally {
            setHistoryLoading(false);
        }
    }
    function save(next: QueueItem[]) {
        queueRef.current = next;
        setQueue(next);
        if (owner.current) {
            try {
                sessionStorage.setItem(queueKey(owner.current), JSON.stringify(next));
            } catch {
                setError('Queue persistence unavailable in this browser.');
            }
        }
    }
    function change(key: string, patch: Partial<QueueItem>) {
        save(queueRef.current.map((item) => (item.key === key ? { ...item, ...patch } : item)));
    }
    function syncStagedIndex(scope: string | null) {
        const staging = stagingRef.current;
        if (!scope || !staging) {
            setStagedByTusUrl({});
            return;
        }
        const map: Record<string, TusRecoveryRecord> = {};
        for (const rec of staging.listRecoverable(scope)) {
            if (rec.tusUrl) map[rec.tusUrl] = rec;
        }
        setStagedByTusUrl(map);
    }
    function remove(key: string) {
        const existing = queueRef.current.find((item) => item.key === key);
        const scope = owner.current;
        files.current.delete(key);
        save(queueRef.current.filter((item) => item.key !== key));
        if (scope && stagingRef.current) {
            const target = existing?.path ?? key;
            void stagingRef.current.markCompletedOrCancelled(scope, target).then(() => {
                if (alive.current && owner.current === scope) syncStagedIndex(scope);
            });
        }
    }
    async function resumeStagedUpload(upload: Upload, record: TusRecoveryRecord) {
        const scope = owner.current;
        const staging = stagingRef.current;
        if (!scope || !staging) return;
        const path = '/tus/' + upload.id;
        const protectedReceipt = upload.protected ? getProtectedTusReceipt(scope, path) : null;
        if (!upload.fingerprint && !protectedReceipt) return;
        const existingBefore = queueRef.current.find((q) => q.path === path);
        if (existingBefore && !(existingBefore.state === 'reselect' && !files.current.has(existingBefore.key))) return;
        setBusyAction(`resume-staged:${upload.id}`);
        try {
            await staging.withRecoveryLock(scope, upload.id, async () => {
                const hydrated = await staging.hydrateStagedFile(scope, record);
                if (!hydrated) {
                    await staging.markCompletedOrCancelled(scope, path);
                    syncStagedIndex(scope);
                    setError(
                        t(
                            'Saved upload copy is unavailable. Reselect the original file to resume.',
                            'نسخه ذخیره‌شده آپلود در دسترس نیست. برای ادامه، فایل اصلی را دوباره انتخاب کنید.',
                        ),
                    );
                    return;
                }
                const expectedHash = protectedReceipt?.sha256 ?? upload.fingerprint;
                const hash = protectedReceipt
                    ? await sha256OfflineFile(hydrated, () => {})
                    : await sourceFingerprint(hydrated, new AbortController().signal);
                if (
                    owner.current !== scope ||
                    blobSize(hydrated).toString() !== upload.total_bytes ||
                    !expectedHash ||
                    hash !== expectedHash
                ) {
                    await staging.markCompletedOrCancelled(scope, path);
                    syncStagedIndex(scope);
                    setError(
                        t(
                            'Saved upload copy did not match the server upload. Reselect the original file.',
                            'نسخه ذخیره‌شده با آپلود سرور مطابقت ندارد. فایل اصلی را دوباره انتخاب کنید.',
                        ),
                    );
                    return;
                }
                const currentItem = queueRef.current.find((q) => q.path === path);
                if (currentItem) {
                    if (currentItem.state !== 'reselect' || files.current.has(currentItem.key)) return;
                    staging.updateRecord(scope, record.id, { state: 'uploading', tusUrl: path });
                    files.current.set(currentItem.key, hydrated);
                    change(currentItem.key, {
                        state: 'queued',
                        error: undefined,
                        ...(protectedReceipt ? { protectedReceipt } : {}),
                    });
                    syncStagedIndex(scope);
                    return;
                }
                if (queueRef.current.length >= 100) return;
                staging.updateRecord(scope, record.id, { state: 'uploading', tusUrl: path });
                files.current.set(record.id, hydrated);
                save([
                    ...queueRef.current,
                    {
                        key: record.id,
                        batch: record.id,
                        name: upload.name,
                        size: upload.total_bytes,
                        connection: '',
                        directory: upload.directory,
                        folders: [],
                        fingerprint: expectedHash,
                        path,
                        protectedReceipt,
                        state: 'queued',
                    },
                ]);
                syncStagedIndex(scope);
            });
        } catch (e) {
            if (alive.current) setError(message(e, locale));
        } finally {
            if (alive.current) setBusyAction(null);
        }
    }
    useEffect(() => {
        alive.current = true;
        return () => {
            alive.current = false;
            running.current?.controller.abort();
            files.current.clear();
        };
    }, []);
    useEffect(() => {
        let stopped = false,
            timer: ReturnType<typeof setTimeout>,
            request: AbortController | null = null,
            failures = 0;
        function schedule(ms: number) {
            clearTimeout(timer);
            if (!stopped) timer = setTimeout(() => void poll(), ms);
        }
        async function poll() {
            if (stopped) return;
            const hiddenNotificationsAllowed =
                notificationsSupported && browserNotificationsRef.current && Notification.permission === 'granted';
            if ((document.hidden && !hiddenNotificationsAllowed) || !navigator.onLine) {
                setStale(true);
                schedule(5000);
                return;
            }
            request?.abort();
            const controller = new AbortController();
            request = controller;
            try {
                const fetchSnapshot = () =>
                    json<Snapshot>('/transfers/status', {
                        redirect: 'error',
                        signal: AbortSignal.any([controller.signal, AbortSignal.timeout(15000)]),
                    });
                const next = navigator.locks
                    ? await navigator.locks.request('roxifile-transfer:status', { ifAvailable: true }, (lock) =>
                          lock ? fetchSnapshot() : null,
                      )
                    : await fetchSnapshot();
                if (stopped || controller.signal.aborted) return;
                if (!next) {
                    schedule(4000 + Math.random() * 2000);
                    return;
                }
                const ownerChanged = owner.current !== next.owner;
                measured.setOwner(next.owner);
                if (ownerChanged) {
                    running.current?.controller.abort();
                    files.current.clear();
                    previous.current = null;
                    owner.current = next.owner;
                    const restored = restore(next.owner);
                    queueRef.current = restored;
                    setQueue(restored);
                    setConnection('');
                    setDriveId('');
                    setManagedDriveId('');
                    setManualDrive(undefined);
                    setDestination(null);
                    setError('');
                    setNotices([]);
                    setRetryCache([]);
                    browserNotificationKeys.current = [];
                    browserNotificationsRef.current = false;
                    let enableNotifications = false;
                    try {
                        enableNotifications = localStorage.getItem(notificationSettingKey(next.owner)) === '1';
                    } catch {
                        /* default to disabled when preference storage is unavailable */
                    }
                    browserNotificationsRef.current = enableNotifications;
                    setBrowserNotifications(enableNotifications);
                    setNotificationPermission(notificationsSupported ? Notification.permission : 'default');
                    hydrationAttemptedRef.current.clear();
                    if (stagingRef.current) {
                        void stagingRef.current.sweepOrphans(next.owner).then(() => {
                            if (alive.current && owner.current === next.owner) syncStagedIndex(next.owner);
                        });
                    }
                    syncStagedIndex(next.owner);
                }
                const staging = stagingRef.current;
                if (staging) {
                    const recoverable = staging.listRecoverable(next.owner);
                    for (const u of next.uploads) {
                        const tusPath = '/tus/' + u.id;
                        if (
                            (u.state === 'completed' && u.verified) ||
                            u.state === 'cancelled' ||
                            u.terminated ||
                            u.expired
                        ) {
                            removeProtectedTusReceipt(next.owner, tusPath);
                            if (recoverable.some((r) => r.tusUrl === tusPath)) {
                                void staging.markCompletedOrCancelled(next.owner, tusPath).then(() => {
                                    if (alive.current && owner.current === next.owner) syncStagedIndex(next.owner);
                                });
                            }
                            continue;
                        }
                        const existingItem = queueRef.current.find((q) => q.path === tusPath);
                        const needsHydration =
                            !existingItem ||
                            (existingItem.state === 'reselect' && !files.current.has(existingItem.key));
                        const protectedReceipt = u.protected ? getProtectedTusReceipt(next.owner, tusPath) : null;
                        if (
                            navigator.onLine &&
                            (u.fingerprint || protectedReceipt) &&
                            u.ingress_bytes !== u.total_bytes &&
                            u.state !== 'paused' &&
                            needsHydration &&
                            !hydrationAttemptedRef.current.has(u.id)
                        ) {
                            const rec = recoverable.find((r) => r.tusUrl === tusPath && r.state === 'uploading');
                            if (rec) {
                                hydrationAttemptedRef.current.add(u.id);
                                void resumeStagedUpload(u, rec);
                            }
                        }
                    }
                    syncStagedIndex(next.owner);
                }
                const availableDrives = next.drives ?? [];
                const nextManagedDrives =
                    next.managed_drives && next.managed_drives.length > 0
                        ? next.managed_drives
                        : next.managed_drive
                          ? [next.managed_drive]
                          : [];
                const activeManagedId = ownerChanged ? '' : managedDriveIdRef.current;
                if (!activeManagedId && availableDrives.length > 0) {
                    setDriveId((currentDriveId) => {
                        const baseId = ownerChanged ? '' : currentDriveId;
                        const chosen = automaticUploadDrive(availableDrives, baseId);
                        setConnection(chosen?.session_id ?? '');
                        return chosen?.id ?? '';
                    });
                } else if (
                    availableDrives.length === 0 &&
                    next.connections.length === 0 &&
                    nextManagedDrives.length > 0 &&
                    !activeManagedId
                ) {
                    setManagedDriveId(nextManagedDrives[0].id);
                }
                const reconciled = queueRef.current.map((q) => {
                    if (q.state !== 'review' || running.current?.key === q.key || !q.fingerprint) return q;
                    const matches = next.uploads.filter(
                        (u) =>
                            u.client_id === q.key &&
                            u.fingerprint === q.fingerprint &&
                            u.total_bytes === q.size &&
                            u.directory === q.directory,
                    );
                    if (matches.length !== 1) return q;
                    const match = matches[0];
                    return {
                        ...q,
                        path: '/tus/' + match.id,
                        state: files.current.has(q.key) ? ('paused' as const) : ('reselect' as const),
                        error: undefined,
                    };
                });
                if (reconciled.some((q, i) => q !== queueRef.current[i])) save(reconciled);
                const now = performance.now();
                const old = previous.current;
                if (old) {
                    const byId = new Map(old.snapshot.uploads.map((u) => [u.id, u]));
                    const updates = next.uploads.flatMap((u) => {
                        const before = byId.get(u.id);
                        if (
                            !before ||
                            before.state === u.state ||
                            !['completed', 'failed', 'needs_review', 'cancelled', 'retry_waiting'].includes(u.state)
                        )
                            return [];
                        if (u.state === 'completed') {
                            if (!u.verified) return [];
                            window.dispatchEvent(
                                new CustomEvent('roxifile:catalog-published', { detail: { directory: u.directory } }),
                            );
                        }
                        return [{ key: u.id + ':' + u.state, name: u.name, state: u.state }];
                    });
                    if (
                        notificationsSupported &&
                        document.hidden &&
                        browserNotificationsRef.current &&
                        Notification.permission === 'granted'
                    ) {
                        for (const upload of next.uploads) {
                            const before = byId.get(upload.id);
                            if (!before || before.state === upload.state) continue;
                            const completed = upload.state === 'completed' && upload.verified;
                            const failed = upload.state === 'failed';
                            const retrying = upload.state === 'retry_waiting';
                            if (!completed && !failed && !retrying) continue;
                            const key = upload.id + ':' + upload.state;
                            if (browserNotificationKeys.current.includes(key)) continue;
                            browserNotificationKeys.current.push(key);
                            if (browserNotificationKeys.current.length > 100) browserNotificationKeys.current.shift();
                            try {
                                const notification = new Notification(
                                    completed
                                        ? t('Transfer complete', 'انتقال تکمیل شد')
                                        : failed
                                          ? t('Transfer failed', 'انتقال ناموفق بود')
                                          : t('Transfer retrying', 'تلاش مجدد انتقال'),
                                    {
                                        body: completed
                                            ? t('A transfer has been verified.', 'یک انتقال تأیید شد.')
                                            : failed
                                              ? t(
                                                    'A transfer failed and needs attention.',
                                                    'یک انتقال ناموفق بود و نیاز به بررسی دارد.',
                                                )
                                              : t(
                                                    'A transfer will be retried automatically.',
                                                    'تلاش مجدد برای انتقال به‌صورت خودکار انجام می‌شود.',
                                                ),
                                        tag: 'roxifile-transfer-' + key,
                                    },
                                );
                                notification.onclick = () => {
                                    window.focus();
                                    notification.close();
                                };
                            } catch {
                                /* in-app notices remain available if the browser rejects an OS notification */
                            }
                        }
                    }
                    const cacheById = new Map(old.snapshot.downloads.map((d) => [d.object_id, d]));
                    for (const d of next.downloads) {
                        const before = cacheById.get(d.object_id);
                        if (before && before.state !== d.state && ['ready', 'failed'].includes(d.state))
                            updates.push({ key: 'cache:' + d.object_id + ':' + d.state, name: d.name, state: d.state });
                    }
                    if (updates.length)
                        setNotices((current) =>
                            [...updates.filter((u) => !current.some((n) => n.key === u.key)), ...current].slice(0, 20),
                        );
                }

                const sample: Record<string, Rate> = {};
                if (old && now - old.time >= 1000 && now - old.time <= 30000) {
                    const elapsed = BigInt(Math.round(now - old.time));
                    const byId = new Map(old.snapshot.uploads.map((u) => [u.id, u]));
                    for (const upload of next.uploads) {
                        const before = byId.get(upload.id);
                        if (!before) continue;
                        const ingress = parseByteCount(upload.ingress_bytes) - parseByteCount(before.ingress_bytes);
                        const telegram =
                            parseByteCount(upload.confirmed_bytes) - parseByteCount(before.confirmed_bytes);
                        if (ingress >= 0n && telegram >= 0n) {
                            const a = (ingress * 1000n) / elapsed,
                                b = (telegram * 1000n) / elapsed;
                            const prior = old.rates[upload.id];
                            sample[upload.id] = {
                                ingress: a > 0n && prior ? (a + prior.ingress) / 2n : a,
                                telegram: b > 0n && prior ? (b + prior.telegram) / 2n : b,
                                samples: (prior?.samples ?? 0) + 1,
                            };
                        }
                    }
                }
                previous.current = { snapshot: next, time: now, rates: sample };
                setRates(sample);
                if (historyOwner.current !== next.owner) {
                    historyOwner.current = next.owner;
                    setHistory({ data: [], next_cursor: null });
                    setHistoryLoaded(false);
                    setHistoryError('');
                }
                setReceivedAt(now);
                setSnapshot(next);
                setStale(false);
                failures = 0;
                const busy =
                    next.uploads.some(
                        (u) => !terminal.has(u.state) && !u.expired && !['paused', 'needs_review'].includes(u.state),
                    ) || next.downloads.some((d) => ['queued', 'retry_waiting', 'removing'].includes(d.state));
                schedule((busy ? 3000 : expanded ? 10000 : 30000) + Math.random() * 1000);
            } catch (e) {
                if (!stopped && !controller.signal.aborted) {
                    if (e instanceof RequestError && [401, 403, 419].includes(e.status)) {
                        running.current?.controller.abort();
                        files.current.clear();
                        measured.setOwner(null);
                        owner.current = null;
                        queueRef.current = [];
                        setQueue([]);
                        setConnection('');
                        setDriveId('');
                        setManagedDriveId('');
                        setManualDrive(undefined);
                        setSnapshot(null);
                        historyOwner.current = null;
                        setHistory({ data: [], next_cursor: null });
                        setHistoryLoaded(false);
                        setHistoryError('');
                        setNotices([]);
                        setRetryCache([]);
                    }
                    setStale(true);
                    setRates({});
                    previous.current = null;
                    schedule(Math.min(60000, 3000 * 2 ** Math.min(failures++, 5)));
                }
            }
        }
        const wake = () => {
            setStale(true);
            clearTimeout(timer);
            request?.abort();
            void poll();
        };
        document.addEventListener('visibilitychange', wake);
        window.addEventListener('online', wake);
        window.addEventListener('offline', wake);
        window.addEventListener('roxifile:transfer-refresh', wake);
        void poll();
        return () => {
            stopped = true;
            clearTimeout(timer);
            request?.abort();
            document.removeEventListener('visibilitychange', wake);
            window.removeEventListener('online', wake);
            window.removeEventListener('offline', wake);
            window.removeEventListener('roxifile:transfer-refresh', wake);
        };
    }, [expanded, revision]);

    const snapshotOwner = snapshot?.owner ?? null;
    useEffect(() => {
        if (!snapshotOwner) return;
        const config = readBrowserReverbConfig();
        if (!config) return;
        const triggerRefresh = () => {
            window.dispatchEvent(new Event('roxifile:transfer-refresh'));
        };
        const client = new RealtimeSubscriptionClient({
            config,
            channelName: `private-users.${snapshotOwner}`,
            csrfToken: readBrowserCsrfToken,
            onEvent: (eventName) => {
                if (eventName === 'TransferUpdated') {
                    triggerRefresh();
                }
            },
            onSnapshotResync: triggerRefresh,
        });
        client.start();
        return () => client.stop();
    }, [snapshotOwner]);

    useEffect(() => {
        function openUpload() {
            if (trash) return;
            setError('');
            setDestination(null);
            setPicking(false);
            setManualDrive(undefined);
            setUploadComposerOpen(true);
        }
        window.addEventListener('roxifile:open-upload', openUpload);
        return () => window.removeEventListener('roxifile:open-upload', openUpload);
    }, [trash]);

    useEffect(() => {
        if (!expanded || view !== 'history') return;
        if (historyDetails.current) historyDetails.current.open = true;
        if (!historyLoaded && !historyLoading && snapshot?.owner && !stale) {
            void loadHistory();
        }
    }, [expanded, view, historyLoaded, historyLoading, snapshot?.owner, stale]);

    useEffect(
        () => () => {
            if (copiedTimerRef.current) clearTimeout(copiedTimerRef.current);
        },
        [],
    );

    async function copyTransferId(id: string) {
        try {
            await navigator.clipboard?.writeText(id);
            setCopiedHistoryId(id);
            if (copiedTimerRef.current) clearTimeout(copiedTimerRef.current);
            copiedTimerRef.current = setTimeout(() => {
                setCopiedHistoryId((current) => (current === id ? null : current));
            }, 1800);
        } catch {
            /* Clipboard access is optional; full ID stays on button title. */
        }
    }

    function add(selected: DroppedFile[], fromComposer = false): boolean {
        if (
            !snapshot ||
            stale ||
            trash ||
            (managedDriveId && !selectedManagedDrive) ||
            (manualDrive && (!fromComposer || !uploadComposerOpen || !activeRecipient || selectedManagedDrive)) ||
            (!selectedManagedDrive && !snapshot.connections.includes(selectedConnection))
        ) {
            setError(
                t('Select an available storage destination first.', 'ابتدا مقصد ذخیره‌سازی در دسترس را انتخاب کنید.'),
            );
            return false;
        }
        if (queueRef.current.length + selected.length > 100) {
            setError(t('Queue limit: 100 files.', 'حداکثر ۱۰۰ فایل در صف.'));
            return false;
        }
        const additions: QueueItem[] = [];
        const batch = crypto.randomUUID();
        for (const { file, folders } of selected) {
            const key = crypto.randomUUID();
            if (folders.length > 32 || folders.some((p) => !p || p === '.' || p === '..')) {
                setError('Invalid folder path');
                continue;
            }
            const isEncrypted = Boolean(fromComposer && encryptInBrowser);
            files.current.set(key, file);
            additions.push({
                key,
                batch,
                name: isEncrypted ? 'protected-upload.roxif' : file.name,
                size: blobSize(file).toString(),
                directory: target,
                folders,
                connection: selectedManagedDrive ? '' : selectedConnection,
                driveId: selectedDriveId || null,
                recipientId: activeRecipient?.recipient_id,
                managedDriveId: selectedManagedDrive ? managedDriveId : null,
                encryptInBrowser: isEncrypted,
                fingerprint: null,
                path: null,
                state: 'queued',
            });
        }
        if (!additions.length) return false;
        setError('');
        save([...queueRef.current, ...additions]);
        setView((current) => (current === 'all' ? 'all' : 'uploads'));
        setUploadFilter('all');
        setManualDrive(undefined);
        setEncryptInBrowser(false);
        setUploadComposerOpen(false);
        toast.success(
            additions.length === 1
                ? t('Upload started in Transfers below.', 'آپلود در نوار «انتقال‌ها» پایین صفحه شروع شد.')
                : t(
                      `${additions.length} uploads added to Transfers below.`,
                      `${additions.length} فایل به نوار «انتقال‌ها» پایین صفحه اضافه شد.`,
                  ),
        );
        return true;
    }

    const addRef = useRef(add);
    addRef.current = add;
    useEffect(() => {
        function handleExternalDrop(event: Event) {
            const detail = (event as CustomEvent<{ files?: DroppedFile[] }>).detail;
            if (trash || !detail?.files?.length) return;
            if (!addRef.current(detail.files)) {
                setUploadComposerOpen(true);
            }
        }
        window.addEventListener('roxifile:drop-files', handleExternalDrop);
        return () => window.removeEventListener('roxifile:drop-files', handleExternalDrop);
    }, [trash]);
    function select(event: ChangeEvent<HTMLInputElement>) {
        add(
            Array.from(event.target.files ?? []).map((file) => {
                const path = (file.webkitRelativePath ?? '').split('/').filter(Boolean);
                return { file, folders: path.length ? path.slice(0, -1) : [] };
            }),
            true,
        );
        event.target.value = '';
    }
    async function drop(event: DragEvent, fromComposer = false) {
        if (!event.dataTransfer.types.includes('Files')) return;
        event.preventDefault();
        event.stopPropagation();
        const dropOwner = owner.current;
        try {
            const selected = await readDroppedFiles(
                Array.from(event.dataTransfer.items).filter((item) => item.kind === 'file') as DropItem[],
            );
            if (!dropOwner || owner.current !== dropOwner) {
                setError(
                    t('Account changed before dropped files were queued.', 'پیش از افزودن فایل‌ها، حساب تغییر کرد.'),
                );
                return;
            }
            if (fromComposer && (manualDrive !== manualDriveRef.current || !composerOpenRef.current)) return;
            addRef.current(selected, fromComposer);
        } catch (e) {
            setError(e instanceof Error ? e.message : 'Could not read dropped files');
        }
    }
    async function resolveFolder(item: QueueItem, scope: string, signal: AbortSignal): Promise<string | null> {
        let parent = item.directory;
        for (const name of item.folders) {
            signal.throwIfAborted();
            // The folder batch is explicit. Never silently merge into a
            // pre-existing folder with the same name.
            const created = await mutate<{ id: string }>('/directories', 'POST', { name, parent_id: parent });
            const id = created.id;
            if (!alive.current || owner.current !== scope) throw new Error('Queue scope changed');
            save(
                queueRef.current.map((q) =>
                    q.batch === item.batch && q.directory === parent && q.folders[0] === name
                        ? { ...q, directory: id, folders: q.folders.slice(1) }
                        : q,
                ),
            );
            parent = id;
        }
        return parent;
    }
    async function run(item: QueueItem, file: File) {
        if (running.current || !owner.current || stale) return;
        const scope = owner.current;
        const controller = new AbortController();
        const signal = controller.signal;
        let settle!: () => void;
        const done = new Promise<void>((resolve) => {
            settle = resolve;
        });
        running.current = { key: item.key, controller, done };
        let path = item.path,
            creating = false,
            ingressStarted = false;
        setActive({ key: item.key, path, phase: 'fingerprint' });
        try {
            await withTransferLock(scope + ':queue', signal, async () => {
                let effectiveFile = file;
                if (item.encryptInBrowser && !path) {
                    const context: VaultContext = item.managedDriveId
                        ? { userId: Number(scope), connectionId: Number(item.managedDriveId), scope: 'managed_drive' }
                        : { userId: Number(scope), connectionId: Number(item.connection) };
                    const vaultKey = getVaultKey(context);
                    if (!vaultKey) {
                        throw new Error(
                            t(
                                'Unlock the Private Vault before uploading encrypted files.',
                                'پیش از آپلود فایل رمزنگاری‌شده، Vault خصوصی را باز کنید.',
                            ),
                        );
                    }
                    setActive({ key: item.key, path, phase: 'encrypt' });
                    const bundle = await encryptFileForVault(file, vaultKey, context);
                    signal.throwIfAborted();
                    if (owner.current !== scope) throw new Error('Account changed');
                    saveProtectedIndexEntry(scope, {
                        id: item.key,
                        scope: context.scope ?? 'connection',
                        connectionId: context.connectionId,
                        identity: bundle.identity,
                        sizeBytes: bundle.originalSize,
                        updatedAtUnix: Math.floor(Date.now() / 1000),
                        envelope: bundle.metadataEnvelope,
                    });
                    effectiveFile = bundle.encryptedFile;
                    const encryptedFingerprint = await sourceFingerprint(effectiveFile, signal);
                    files.current.set(item.key, effectiveFile);
                    change(item.key, {
                        name: effectiveFile.name,
                        size: blobSize(effectiveFile).toString(),
                        encryptInBrowser: false,
                        fingerprint: encryptedFingerprint,
                    });
                }
                const earlyReceipt = item.protectedReceipt ?? (path ? getProtectedTusReceipt(scope, path) : null);
                const hash = earlyReceipt
                    ? await sha256OfflineFile(effectiveFile, () => signal.throwIfAborted())
                    : await sourceFingerprint(effectiveFile, signal);
                const expectedSize = item.encryptInBrowser && !path ? blobSize(effectiveFile).toString() : item.size;
                const expectedItemFingerprint = item.encryptInBrowser && !path ? null : item.fingerprint;
                if (
                    blobSize(effectiveFile).toString() !== expectedSize ||
                    (expectedItemFingerprint && hash !== expectedItemFingerprint)
                )
                    throw new Error('Selected file does not match the original source');
                if (owner.current !== scope) throw new Error('Account changed');
                change(item.key, { fingerprint: hash });
                if (stagingRef.current && !signal.aborted) {
                    const staged = await stagingRef.current
                        .stageUploadFile(scope, item.key, effectiveFile, {
                            tusUrl: path ?? '',
                            sha256Prefix: hash.slice(0, 16),
                        })
                        .catch(() => null);
                    if (staged && alive.current && owner.current === scope) {
                        if (signal.aborted) {
                            stagingRef.current.updateRecord(scope, item.key, { state: 'paused' });
                            syncStagedIndex(scope);
                            signal.throwIfAborted();
                        }
                        syncStagedIndex(scope);
                    }
                }
                if (!path) {
                    if (
                        item.managedDriveId &&
                        !availableManagedDrives.some((drive) => drive.id === item.managedDriveId)
                    )
                        throw new Error('Managed Telegram Drive unavailable');
                    if (!item.managedDriveId && !snapshot?.connections.includes(item.connection))
                        throw new Error('Storage connection unavailable');
                    const folder = await resolveFolder(item, scope, signal);
                    signal.throwIfAborted();
                    // Persist uncertainty BEFORE a non-idempotent request.
                    creating = true;
                    change(item.key, { state: 'review', directory: folder, folders: [] });
                    setActive({ key: item.key, path, phase: 'create' });
                    path = await createUpload(
                        effectiveFile,
                        hash,
                        item.connection,
                        folder,
                        signal,
                        browserRequest,
                        item.key,
                        item.managedDriveId ? null : item.driveId,
                        item.managedDriveId,
                        item.recipientId,
                    );
                    creating = false;
                    change(item.key, { path, state: 'queued', error: undefined });
                    if (stagingRef.current) {
                        stagingRef.current.updateRecord(scope, item.key, {
                            tusUrl: path,
                            sha256Prefix: hash.slice(0, 16),
                            state: 'uploading',
                        });
                        syncStagedIndex(scope);
                    }
                }
                setActive({ key: item.key, path, phase: 'ingress' });
                ingressStarted = true;
                const activeReceipt = item.protectedReceipt ?? getProtectedTusReceipt(scope, path!);
                await withTransferLock(scope + ':' + path, signal, () =>
                    activeReceipt
                        ? resumeProtectedUpload(
                              activeReceipt,
                              effectiveFile,
                              signal,
                              () => {
                                  if (alive.current)
                                      setActive((a) =>
                                          a?.phase === 'retry_waiting' || a?.phase === 'offline'
                                              ? { key: item.key, path, phase: 'ingress' }
                                              : a,
                                      );
                              },
                              (ms) => {
                                  if (alive.current)
                                      setActive({
                                          key: item.key,
                                          path,
                                          phase: 'retry_waiting',
                                          retry: Math.ceil(ms / 1000),
                                      });
                              },
                              browserRequest,
                          )
                        : uploadBytes(
                              path!,
                              effectiveFile,
                              signal,
                              () => {
                                  if (alive.current)
                                      setActive((a) =>
                                          a?.phase === 'retry_waiting' || a?.phase === 'offline'
                                              ? { key: item.key, path, phase: 'ingress' }
                                              : a,
                                      );
                              },
                              (ms) => {
                                  if (alive.current)
                                      setActive({
                                          key: item.key,
                                          path,
                                          phase: 'retry_waiting',
                                          retry: Math.ceil(ms / 1000),
                                      });
                              },
                              browserRequest,
                              undefined,
                              hash,
                              {
                                  onOffline: () => {
                                      if (alive.current && owner.current === scope)
                                          setActive({ key: item.key, path, phase: 'offline' });
                                  },
                              },
                          ),
                );
                if (activeReceipt) removeProtectedTusReceipt(scope, path!);
                if (alive.current && owner.current === scope) remove(item.key);
            });
        } catch (e) {
            if (alive.current && owner.current === scope) {
                if (stagingRef.current) {
                    if (signal.aborted && !creating) {
                        stagingRef.current.updateRecord(scope, item.key, {
                            state: 'paused',
                            ...(path ? { tusUrl: path } : {}),
                        });
                    } else if (!creating && path) {
                        stagingRef.current.updateRecord(scope, item.key, {
                            state: 'paused',
                            tusUrl: path,
                        });
                    }
                    syncStagedIndex(scope);
                }
                change(item.key, {
                    path,
                    state:
                        creating && (e instanceof CreationUncertain || signal.aborted)
                            ? 'review'
                            : signal.aborted
                              ? 'paused'
                              : 'failed',
                    error: signal.aborted && !creating ? undefined : message(e, locale),
                    retryable: ingressStarted && retryableUploadFailure(e),
                });
            }
        } finally {
            running.current = null;
            settle();
            if (alive.current) {
                setActive(null);
                setRevision((n) => n + 1);
            }
        }
    }
    useEffect(() => {
        if (!snapshot || stale || active || running.current) return;
        const item = queue.find((q) => q.state === 'queued' && files.current.has(q.key));
        if (item) void run(item, files.current.get(item.key)!);
    }, [queue, active, snapshot, stale]);
    function reselect(item: QueueItem, file: File | undefined) {
        if (!file || item.state === 'review') return;
        if (
            blobSize(file).toString() !== item.size ||
            (!item.encryptInBrowser && !item.fingerprint && file.name !== item.name)
        ) {
            setError(t('Selected file does not match.', 'فایل انتخاب‌شده مطابقت ندارد.'));
            return;
        }
        files.current.set(item.key, file);
        change(item.key, { state: 'queued', error: undefined });
    }
    function resumeRemote(upload: Upload, file: File | undefined) {
        const scope = owner.current;
        const protectedReceipt = scope && upload.protected ? getProtectedTusReceipt(scope, '/tus/' + upload.id) : null;
        const expectedFingerprint = protectedReceipt?.sha256 ?? upload.fingerprint;
        if (!file || !expectedFingerprint || queueRef.current.length >= 100) return;
        if (queueRef.current.some((q) => q.path === '/tus/' + upload.id)) {
            setError('Upload already in this queue');
            return;
        }
        const key = crypto.randomUUID();
        files.current.set(key, file);
        save([
            ...queueRef.current,
            {
                key,
                batch: key,
                name: upload.name,
                size: upload.total_bytes,
                connection: '',
                directory: upload.directory,
                folders: [],
                fingerprint: expectedFingerprint,
                path: '/tus/' + upload.id,
                protectedReceipt,
                state: 'queued',
            },
        ]);
    }
    async function control(task: () => Promise<unknown>, actionKey?: string) {
        if (mutation.current || stale) return;
        mutation.current = true;
        if (actionKey) setBusyAction(actionKey);
        setError('');
        try {
            await task();
        } catch (e) {
            setError(message(e, locale));
        } finally {
            mutation.current = false;
            if (actionKey) setBusyAction(null);
            setRevision((n) => n + 1);
        }
    }
    async function retryRemote(upload: Upload) {
        if (
            !upload.manual_retry_token ||
            !confirm(
                t(
                    'Retry this verified checkpoint? Automatic retry budget will not reset.',
                    'تلاش مجدد از نقطهٔ تأییدشده؟ بودجهٔ تلاش خودکار بازنشانی نمی‌شود.',
                ),
            )
        )
            return;
        await control(
            () => mutate('/transfers/' + upload.id + '/retry', 'POST', { fence: upload.manual_retry_token }),
            `retry:${upload.id}`,
        );
    }
    async function cancelUpload(upload: Upload) {
        if (
            !confirm(
                t(
                    'Request cancellation? Remote settlement may still be pending.',
                    'درخواست لغو؟ تسویه عملیات تلگرام ممکن است هنوز انجام نشده باشد.',
                ),
            )
        )
            return;
        await control(async () => {
            const path = '/tus/' + upload.id;
            const item = queueRef.current.find((q) => q.path === path);
            const scope = owner.current;
            if (item && running.current?.key === item.key) {
                const run = running.current;
                run.controller.abort();
                await run.done;
            }
            if (!scope || scope !== owner.current) throw new Error('Account changed');
            const signal = new AbortController().signal;
            await withTransferLock(scope + ':' + path, signal, () => terminateUpload(path, signal));
            if (stagingRef.current) {
                await stagingRef.current.markCompletedOrCancelled(scope, path);
                if (alive.current && owner.current === scope) syncStagedIndex(scope);
            }
            if (item) remove(item.key);
        });
    }
    async function requestCacheRetry(download: Download) {
        if (
            !download.file_id ||
            !confirm(
                t(
                    'Remove the failed shared cache before preparing it again?',
                    'کش ناموفق مشترک برای آماده‌سازی مجدد حذف شود؟',
                ),
            )
        )
            return;
        await control(async () => {
            await mutate<DownloadStatus>(
                '/files/' + download.file_id + '/download-status?object=' + download.object_id,
                'PATCH',
                {
                    action: 'cancel',
                },
            );
            setRetryCache((old) => (old.some((d) => d.object_id === download.object_id) ? old : [...old, download]));
        });
    }
    async function prepareAgain(download: Download) {
        if (!download.file_id) return;
        await control(async () => {
            const path = '/files/' + download.file_id + '/download-status?object=' + download.object_id;
            const current = await json<DownloadStatus>(path);
            if (current.state !== 'missing')
                throw new Error(
                    t(
                        'Cache removal is not settled; try after it finishes.',
                        'حذف کش هنوز نهایی نشده است؛ بعداً تلاش کنید.',
                    ),
                );
            await mutate<DownloadStatus>(path, 'POST');
            setRetryCache((old) => old.filter((d) => d.object_id !== download.object_id));
            window.dispatchEvent(new Event('roxifile:transfer-refresh'));
        });
    }
    const uploads = snapshot?.uploads ?? [];
    const downloads = snapshot?.downloads ?? [];
    const browserRecords = measured.records.filter((record) => record.owner === snapshot?.owner);
    const browserByObject = new Map(browserRecords.map((record) => [record.object_id, record]));
    const browserBusy = browserRecords.some((record) => ['choosing', 'receiving', 'saving'].includes(record.state));
    const detachedDownloads = browserRecords.filter(
        (record) => !downloads.some((d) => d.object_id === record.object_id),
    );
    function browserState(record: BrowserDownload) {
        return {
            choosing: t('Choose destination', 'انتخاب محل ذخیره'),
            receiving: t('Receiving in browser', 'در حال دریافت در مرورگر'),
            saving: t('Saving file', 'در حال ذخیره فایل'),
            saved: t('Saved to device', 'روی دستگاه ذخیره شد'),
            failed: t(
                'Browser download failed; retry starts from zero.',
                'دانلود مرورگر ناموفق بود؛ تلاش مجدد از ابتدا شروع می‌شود.',
            ),
            cancelled: t('Browser download cancelled', 'دانلود مرورگر لغو شد'),
        }[record.state];
    }
    function browserProgress(record?: BrowserDownload): ProgressStage {
        return {
            label: t('RoxiFile → Browser', 'روکسی‌فایل به مرورگر'),
            bytes: record ? record.bytes.toString() : null,
            rate: record?.rate,
            zeroComplete: record?.state === 'saved',
            unavailable: t('Managed by browser · progress unavailable', 'مدیریت توسط مرورگر؛ پیشرفت در دسترس نیست'),
        };
    }
    function browserControls(record: BrowserDownload) {
        return (
            <div className="flex flex-wrap items-center gap-2 text-xs">
                <span role="status">{browserState(record)}</span>
                {['choosing', 'receiving'].includes(record.state) && (
                    <Button size="sm" variant="outline" onClick={() => measured.cancel(record.object_id)}>
                        {t('Cancel browser download', 'لغو دانلود مرورگر')}
                    </Button>
                )}
            </div>
        );
    }

    const grouped: { name: string; match: (upload: Upload) => boolean; failed?: boolean }[] = [
        {
            name: t('Active / verification', 'فعال / اعتبارسنجی'),
            match: (u: Upload) =>
                !terminal.has(u.state) &&
                !u.expired &&
                !['queued', 'paused', 'retry_waiting', 'needs_review'].includes(u.state),
        },
        { name: t('Queued', 'در صف'), match: (u: Upload) => u.state === 'queued' && !u.expired },
        {
            name: t('Paused / retry / review', 'متوقف / تلاش مجدد / بررسی'),
            match: (u: Upload) => ['paused', 'retry_waiting', 'needs_review'].includes(u.state) && !u.expired,
        },
        { name: t('Completed', 'تکمیل‌شده'), match: (u: Upload) => u.state === 'completed' },
        {
            name: t('Failed / expired', 'ناموفق / منقضی'),
            match: (u: Upload) => u.state === 'failed' || (u.expired && !terminal.has(u.state)),
            failed: true,
        },
        { name: t('Cancelled', 'لغو شده'), match: (u: Upload) => u.state === 'cancelled' },
    ];
    const showUploads = view === 'all' || view === 'uploads';
    const showDownloads = view === 'all' || view === 'downloads';
    const showHistory = view === 'all' || view === 'history';
    const activeUploads = uploads.filter((u) => !terminal.has(u.state) && !u.expired);
    const activeDownloads = downloads.filter((d) =>
        ['queued', 'retry_waiting', 'removing', 'paused'].includes(d.state),
    );
    const localOnly = queue.filter((q) => !q.path || !uploads.some((u) => '/tus/' + u.id === q.path));
    const attention =
        uploads.filter((u) => u.expired || ['failed', 'paused', 'needs_review', 'retry_waiting'].includes(u.state))
            .length + downloads.filter((d) => ['failed', 'paused', 'retry_waiting'].includes(d.state)).length;
    const visibleGroups = grouped.filter(
        (group, i) =>
            uploadFilter === 'all' ||
            (uploadFilter === 'active' && i <= 2) ||
            (uploadFilter === 'finished' && (i === 3 || i === 5)) ||
            (uploadFilter === 'attention' && (i === 2 || i === 4)),
    );
    function selectView(next: TransferView) {
        setView(next);
    }
    const eligible = uploads.filter(
        (u) => !u.expired && !['failed', 'cancelled', 'cancellation_requested'].includes(u.state),
    );
    const pending = queue.filter((q) => !q.path && q.state !== 'review');
    const total =
        eligible.reduce((n, u) => n + parseByteCount(u.total_bytes), 0n) +
        pending.reduce((n, q) => n + parseByteCount(q.size), 0n);
    const confirmed = eligible.reduce((n, u) => n + parseByteCount(u.confirmed_bytes), 0n);
    const allVerified =
        eligible.length > 0 && !pending.length && eligible.every((u) => u.state === 'completed' && u.verified);
    const aggregate = allVerified ? 100 : total === 0n ? 0 : Math.min(99, Number((confirmed * 100n) / total));
    const activeUploadCount = activeUploads.length + localOnly.length;
    const totalIngressRate = sumBigIntRates(activeUploads.map((u) => rates[u.id]?.ingress ?? 0n));
    const totalTelegramRate = sumBigIntRates(activeUploads.map((u) => rates[u.id]?.telegram ?? 0n));
    const aggregateRate = totalTelegramRate > 0n ? totalTelegramRate : totalIngressRate;
    const completedUploadCount = uploads.filter((u) => u.state === 'completed' && u.verified).length;
    const activeDownloadCount =
        activeDownloads.length +
        browserRecords.filter((record) => ['choosing', 'receiving', 'saving'].includes(record.state)).length;
    const hasAnyActiveOrRecent =
        uploads.length > 0 ||
        queue.length > 0 ||
        downloads.length > 0 ||
        detachedDownloads.length > 0 ||
        retryCache.length > 0;
    const fileInputClass =
        'mt-1 block w-full cursor-pointer text-xs text-muted-foreground file:me-2 file:cursor-pointer file:rounded-md file:border file:border-border file:bg-background file:px-2.5 file:py-1 file:text-xs file:font-medium file:text-foreground hover:file:bg-accent';
    return (
        <aside
            dir={locale === 'fa' ? 'rtl' : 'ltr'}
            lang={locale}
            aria-label={t('Transfer manager', 'مدیریت انتقال')}
            className="relative w-full border-t border-border/75 bg-card text-foreground"
            onDragOver={(e) => {
                if (e.dataTransfer.types.includes('Files')) e.preventDefault();
            }}
            onDrop={drop}
        >
            {activeUploadCount > 0 && aggregate > 0 && (
                <div
                    aria-hidden="true"
                    className="pointer-events-none absolute inset-x-0 top-0 h-[2px] overflow-hidden bg-muted/80"
                >
                    <div
                        className="h-full bg-gradient-to-r from-sky-500 to-primary transition-[width] duration-300"
                        style={{ width: aggregate + '%' }}
                    />
                </div>
            )}
            <button
                type="button"
                className="flex h-10 w-full min-w-0 items-center gap-2 px-3 text-start text-xs font-medium transition-colors hover:bg-muted/45 focus-visible:outline-2 focus-visible:outline-ring"
                aria-expanded={expanded}
                aria-controls="transfer-content"
                onClick={() => setExpanded(!expanded)}
            >
                <span className="relative flex size-5 shrink-0 items-center justify-center rounded-md bg-primary/10 text-primary">
                    <ArrowLeftRight className="size-3.5" aria-hidden="true" />
                    {(activeUploadCount > 0 || activeDownloadCount > 0) && (
                        <span
                            aria-hidden="true"
                            className="absolute -end-0.5 -top-0.5 size-2 rounded-full bg-sky-500 ring-2 ring-card animate-pulse motion-reduce:animate-none"
                        />
                    )}
                </span>
                <span className="font-semibold tracking-tight">{t('Transfers', 'انتقال‌ها')}</span>
                {activeUploadCount > 0 && (
                    <span
                        className="inline-flex items-center gap-1 rounded-full border border-sky-500/25 bg-sky-500/12 px-2 py-0.5 text-[11px] font-medium tabular-nums text-sky-700 dark:text-sky-300"
                        aria-label={t('Active uploads', 'آپلودهای فعال')}
                    >
                        <ArrowUpFromLine className="size-3" aria-hidden="true" />
                        {activeUploadCount}
                        <span className="opacity-85">· {aggregate}%</span>
                        {aggregateRate > 0n && (
                            <span dir="ltr" className="hidden opacity-85 sm:inline">
                                · {bytes(aggregateRate)}/s
                            </span>
                        )}
                    </span>
                )}
                {activeDownloadCount > 0 && (
                    <span
                        className="inline-flex items-center gap-1 rounded-full border border-emerald-500/25 bg-emerald-500/12 px-2 py-0.5 text-[11px] font-medium tabular-nums text-emerald-700 dark:text-emerald-300"
                        aria-label={t('Active downloads', 'دانلودهای فعال')}
                    >
                        <ArrowDownToLine className="size-3" aria-hidden="true" />
                        {activeDownloadCount}
                    </span>
                )}
                {attention > 0 && (
                    <span
                        className="inline-flex items-center gap-1 rounded-full border border-destructive/40 bg-destructive/10 px-2 py-0.5 text-[11px] font-medium tabular-nums text-danger-text"
                        title={t('Need attention', 'نیازمند بررسی')}
                    >
                        {attention}
                        <span className="sr-only"> {t('need attention', 'نیازمند بررسی')}</span>
                    </span>
                )}
                <span className="ms-auto flex shrink-0 items-center gap-2 text-muted-foreground">
                    {allVerified && activeUploadCount === 0 && activeDownloadCount === 0 && attention === 0 && (
                        <span className="hidden items-center gap-1 text-[11px] font-medium text-emerald-700 sm:inline-flex dark:text-emerald-300">
                            <CircleCheck className="size-3.5" aria-hidden="true" />
                            {t('All verified', 'همه تأیید شد')}
                        </span>
                    )}
                    {notices.length > 0 && (
                        <span
                            className="size-1.5 rounded-full bg-primary"
                            title={t('New transfer notifications', 'اعلان‌های جدید انتقال')}
                        />
                    )}
                    {stale && (
                        <CloudOff className="size-3.5" aria-label={t('Status unavailable', 'وضعیت در دسترس نیست')} />
                    )}
                    <ChevronUp
                        className={'size-3.5 transition-transform duration-200 ' + (expanded ? 'rotate-180' : '')}
                        aria-hidden="true"
                    />
                </span>
            </button>
            <div className="sr-only" aria-live="polite">
                {notices[0] ? notices[0].name + ': ' + stateLabel(notices[0].state, locale) : ''}
            </div>
            <div
                id="transfer-content"
                className="transfer-panel"
                data-open={expanded}
                inert={!expanded}
                aria-hidden={!expanded}
            >
                <div className="min-h-0 overflow-hidden">
                    <div className="max-h-[44dvh] min-w-0 overflow-auto border-t border-border/75 bg-muted/15">
                        <div className="sticky top-0 z-10 border-b border-border/65 bg-background px-3 py-2">
                            <div className="mx-auto flex w-full max-w-5xl items-center justify-between gap-2">
                                <nav
                                    aria-label={t('Transfer views', 'نماهای انتقال')}
                                    className="inline-flex items-center gap-0.5 rounded-xl border border-border/75 bg-muted/50 p-0.5 shadow-2xs"
                                >
                                    {(
                                        [
                                            ['all', t('All', 'همه'), ArrowLeftRight],
                                            ['uploads', t('Uploads', 'آپلودها'), ArrowUpFromLine],
                                            ['downloads', t('Downloads', 'دانلودها'), ArrowDownToLine],
                                            ['history', t('History', 'تاریخچه'), History],
                                        ] as const
                                    ).map(([id, label, Icon]) => (
                                        <Button
                                            key={id}
                                            type="button"
                                            size="sm"
                                            variant={view === id ? 'secondary' : 'ghost'}
                                            aria-label={label}
                                            aria-pressed={view === id}
                                            title={label}
                                            onClick={() => selectView(id)}
                                            className={
                                                'h-7 gap-1.5 rounded-lg px-2.5 text-xs max-sm:size-7 max-sm:px-0 ' +
                                                (view === id ? 'bg-background shadow-2xs' : '')
                                            }
                                        >
                                            <Icon className="size-3.5 shrink-0" aria-hidden="true" />
                                            <span className="hidden sm:inline">{label}</span>
                                        </Button>
                                    ))}
                                </nav>
                                <div className="flex items-center gap-1">
                                    {!trash && (
                                        <IconButton
                                            label={t('New upload', 'بارگذاری جدید')}
                                            icon={Plus}
                                            variant="outline"
                                            className="rounded-lg border-primary/25 bg-primary/[0.06] text-primary hover:bg-primary/12"
                                            onClick={() => {
                                                setError('');
                                                setUploadComposerOpen(true);
                                            }}
                                            aria-pressed={uploadComposerOpen}
                                        />
                                    )}
                                    {notificationsSupported && snapshot?.owner && (
                                        <DropdownMenu>
                                            <DropdownMenuTrigger
                                                render={<Button type="button" variant="ghost" size="icon" />}
                                                className="size-8 rounded-lg"
                                                aria-label={t('Transfer settings', 'تنظیمات انتقال')}
                                                title={t('Transfer settings', 'تنظیمات انتقال')}
                                            >
                                                <Settings2 aria-hidden="true" />
                                            </DropdownMenuTrigger>
                                            <DropdownMenuContent side="top" align="end">
                                                <DropdownMenuItem
                                                    disabled={notificationPermission === 'denied'}
                                                    onSelect={() => void toggleBrowserNotifications()}
                                                >
                                                    <Bell aria-hidden="true" />
                                                    {browserNotifications
                                                        ? t(
                                                              'Disable browser notifications',
                                                              'غیرفعال‌کردن اعلان‌های مرورگر',
                                                          )
                                                        : notificationPermission === 'denied'
                                                          ? t('Blocked by browser settings', 'مسدود در تنظیمات مرورگر')
                                                          : t(
                                                                'Enable browser notifications',
                                                                'فعال‌کردن اعلان‌های مرورگر',
                                                            )}
                                                </DropdownMenuItem>
                                            </DropdownMenuContent>
                                        </DropdownMenu>
                                    )}
                                </div>
                            </div>
                        </div>
                        <div className="mx-auto w-full max-w-5xl space-y-3 p-3">
                            {!snapshot && !stale && (
                                <p role="status" className="text-sm text-muted-foreground">
                                    {t('Loading transfer status…', 'در حال بارگذاری وضعیت انتقال…')}
                                </p>
                            )}
                            {stale && (
                                <p role="status" className="text-sm text-amber-700 dark:text-amber-300">
                                    {t('Status stale; reconnecting.', 'وضعیت قدیمی است؛ در حال اتصال مجدد.')}
                                </p>
                            )}
                            {error && (
                                <p role="alert" className="break-words text-sm text-danger-text">
                                    {error}
                                </p>
                            )}
                            {notices.length > 0 && (
                                <details
                                    data-transfer-notices
                                    className="group space-y-2 rounded-xl border border-border/75 bg-card px-3 py-2 text-xs shadow-2xs"
                                >
                                    <summary className="flex cursor-pointer list-none items-center justify-between gap-2 font-medium text-muted-foreground select-none hover:text-foreground [&::-webkit-details-marker]:hidden">
                                        <span>
                                            {t('Transfer notifications', 'اعلان انتقال‌ها')} · {notices.length}
                                        </span>
                                        <ChevronDown
                                            className="size-3.5 shrink-0 transition-transform duration-200 group-open:rotate-180"
                                            aria-hidden="true"
                                        />
                                    </summary>
                                    <div className="space-y-2 border-t border-border/60 pt-2">
                                        <div className="flex items-center justify-between gap-2">
                                            <h3 className="text-xs font-semibold">
                                                {t('Transfer notifications', 'اعلان انتقال‌ها')}
                                            </h3>
                                            <Button
                                                type="button"
                                                size="sm"
                                                variant="outline"
                                                className="h-7 px-2 text-xs"
                                                onClick={() => setNotices([])}
                                            >
                                                {t('Dismiss', 'بستن')}
                                            </Button>
                                        </div>
                                        {notices.map((n) => (
                                            <p key={n.key} className="break-all text-xs text-muted-foreground">
                                                {n.name}: {stateLabel(n.state, locale)}
                                            </p>
                                        ))}
                                    </div>
                                </details>
                            )}
                            <div hidden={!showUploads} className="space-y-3">
                                {queue.length > 0 && (
                                    <section className="space-y-2">
                                        <h3 className="text-xs font-medium text-muted-foreground">
                                            {t('Browser queue', 'صف مرورگر')}
                                        </h3>
                                        {queue.map((q) => (
                                            <div
                                                key={q.key}
                                                className={
                                                    'min-w-0 space-y-2.5 rounded-2xl border p-3.5 shadow-2xs ' +
                                                    transferCardToneClass(transferToneForState(q.state))
                                                }
                                            >
                                                <div className="flex flex-wrap items-start gap-2.5">
                                                    <CatalogIcon
                                                        kind="file"
                                                        mime={inferTransferMime(q.name)}
                                                        size="sm"
                                                        encrypted={Boolean(q.encryptInBrowser)}
                                                    />
                                                    <div className="min-w-0 flex-1 space-y-0.5">
                                                        <div className="flex flex-wrap items-center justify-between gap-2">
                                                            <p className="min-w-0 break-all text-sm font-medium">
                                                                {q.name}
                                                            </p>
                                                            <Badge
                                                                variant="outline"
                                                                className="shrink-0 font-mono tabular-nums"
                                                            >
                                                                {count(q.size)}
                                                            </Badge>
                                                        </div>
                                                        <p className="text-xs text-muted-foreground">
                                                            {active?.key === q.key
                                                                ? stateLabel(active.phase, locale) +
                                                                  (active.retry ? ' · ' + active.retry + 's' : '')
                                                                : stateLabel(q.state, locale)}{' '}
                                                            {q.error}
                                                        </p>
                                                    </div>
                                                </div>
                                                <div className="flex flex-wrap items-center gap-2">
                                                    {active?.key === q.key ? (
                                                        <Button
                                                            type="button"
                                                            size="sm"
                                                            variant="outline"
                                                            disabled={active.phase === 'create'}
                                                            onClick={() => running.current?.controller.abort()}
                                                        >
                                                            {t('Pause browser', 'توقف مرورگر')}
                                                        </Button>
                                                    ) : (
                                                        <>
                                                            {q.state === 'failed' &&
                                                                q.retryable &&
                                                                q.path !== null &&
                                                                uploads.some(
                                                                    (u) =>
                                                                        '/tus/' + u.id === q.path &&
                                                                        !terminal.has(u.state) &&
                                                                        !u.terminated &&
                                                                        !u.expired,
                                                                ) &&
                                                                files.current.has(q.key) && (
                                                                    <Button
                                                                        type="button"
                                                                        size="sm"
                                                                        variant="outline"
                                                                        onClick={() =>
                                                                            change(q.key, {
                                                                                state: 'queued',
                                                                                error: undefined,
                                                                                retryable: false,
                                                                            })
                                                                        }
                                                                    >
                                                                        {t('Retry upload', 'تلاش مجدد آپلود')}
                                                                    </Button>
                                                                )}
                                                            {q.state !== 'review' &&
                                                                q.state !== 'failed' &&
                                                                files.current.has(q.key) &&
                                                                q.state !== 'queued' && (
                                                                    <Button
                                                                        type="button"
                                                                        size="sm"
                                                                        variant="outline"
                                                                        onClick={() =>
                                                                            change(q.key, { state: 'queued' })
                                                                        }
                                                                    >
                                                                        {t('Resume', 'ادامه')}
                                                                    </Button>
                                                                )}
                                                            {q.state !== 'review' &&
                                                                (q.state !== 'failed' ||
                                                                    q.error ===
                                                                        'Selected file does not match the original source') && (
                                                                    <label className="block w-full text-xs text-muted-foreground">
                                                                        {t('Reselect exact source', 'انتخاب همان فایل')}
                                                                        <input
                                                                            type="file"
                                                                            onChange={(e) =>
                                                                                reselect(q, e.target.files?.[0])
                                                                            }
                                                                            className={fileInputClass}
                                                                        />
                                                                    </label>
                                                                )}
                                                            {q.state === 'queued' && (
                                                                <Button
                                                                    type="button"
                                                                    size="sm"
                                                                    variant="outline"
                                                                    onClick={() => change(q.key, { state: 'paused' })}
                                                                >
                                                                    {t('Pause queue item', 'توقف آیتم صف')}
                                                                </Button>
                                                            )}
                                                            <Button
                                                                type="button"
                                                                size="sm"
                                                                variant="outline"
                                                                onClick={() => {
                                                                    if (
                                                                        (!q.path && q.state !== 'review') ||
                                                                        confirm(
                                                                            t(
                                                                                'Remove only this local queue entry?',
                                                                                'فقط این آیتم محلی حذف شود؟',
                                                                            ),
                                                                        )
                                                                    )
                                                                        remove(q.key);
                                                                }}
                                                            >
                                                                {t('Remove local entry', 'حذف آیتم محلی')}
                                                            </Button>
                                                        </>
                                                    )}
                                                </div>
                                            </div>
                                        ))}
                                    </section>
                                )}
                                {activeUploadCount > 0 && (
                                    <div className="space-y-2 rounded-2xl border border-sky-500/25 bg-sky-500/[0.04] px-3.5 py-2.5 text-xs shadow-2xs">
                                        <div className="flex flex-wrap items-center justify-between gap-2">
                                            <span className="font-semibold text-foreground">
                                                {t('Overall upload progress', 'پیشرفت کلی آپلودها')}
                                            </span>
                                            <div className="flex flex-wrap items-center gap-1.5">
                                                {aggregateRate > 0n && (
                                                    <Badge
                                                        variant="outline"
                                                        dir="ltr"
                                                        className="font-mono text-[11px] tabular-nums"
                                                    >
                                                        {bytes(aggregateRate)}/s
                                                    </Badge>
                                                )}
                                                {completedUploadCount > 0 && (
                                                    <Badge
                                                        variant="secondary"
                                                        className="bg-emerald-500/12 text-[11px] tabular-nums text-emerald-700 dark:text-emerald-300"
                                                    >
                                                        {completedUploadCount} {t('verified', 'تأییدشده')}
                                                    </Badge>
                                                )}
                                                <span
                                                    dir="ltr"
                                                    className="font-mono font-semibold tabular-nums text-foreground"
                                                >
                                                    {aggregate}%
                                                </span>
                                            </div>
                                        </div>
                                        <div
                                            aria-hidden="true"
                                            className="h-2 w-full overflow-hidden rounded-full bg-muted"
                                        >
                                            <div
                                                className="h-full rounded-full bg-gradient-to-r from-sky-500 to-primary transition-[width] duration-300"
                                                style={{ width: aggregate + '%' }}
                                            />
                                        </div>
                                        <progress className="sr-only" max={100} value={aggregate} />
                                    </div>
                                )}
                                {uploads.length > 0 && (
                                    <div className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
                                        <span>{t('Upload status', 'وضعیت آپلود')}</span>
                                        <AppSelect
                                            data-upload-filter-select
                                            aria-label={t('Upload status', 'وضعیت آپلود')}
                                            size="sm"
                                            className="h-8 w-44 max-w-full text-xs text-foreground"
                                            value={uploadFilter}
                                            onValueChange={(next) => setUploadFilter(next as typeof uploadFilter)}
                                            options={[
                                                { value: 'all', label: t('All uploads', 'همه آپلودها') },
                                                {
                                                    value: 'active',
                                                    label: t('Active and waiting', 'فعال و در انتظار'),
                                                },
                                                {
                                                    value: 'finished',
                                                    label: t('Completed and cancelled', 'تکمیل و لغو شده'),
                                                },
                                                {
                                                    value: 'attention',
                                                    label: t('Needs attention', 'نیازمند بررسی'),
                                                },
                                            ]}
                                        />
                                    </div>
                                )}
                                {visibleGroups.map((group) => {
                                    const items = uploads.filter(group.match);
                                    return (
                                        items.length > 0 && (
                                            <section key={group.name} className="space-y-2">
                                                <div className="flex items-center gap-2 px-0.5">
                                                    <h3
                                                        className={
                                                            group.failed
                                                                ? 'text-xs font-semibold text-red-700 dark:text-red-300'
                                                                : 'text-xs font-semibold text-muted-foreground'
                                                        }
                                                    >
                                                        {group.name}
                                                    </h3>
                                                    <Badge
                                                        variant="secondary"
                                                        className="h-4.5 px-1.5 text-[10px] font-medium tabular-nums"
                                                    >
                                                        {items.length}
                                                    </Badge>
                                                </div>
                                                {items.map((u) => {
                                                    const done = u.state === 'completed' && u.verified;
                                                    const rate = rates[u.id];
                                                    const backlog =
                                                        parseByteCount(u.ingress_bytes) -
                                                        parseByteCount(u.confirmed_bytes);
                                                    const ingressRemaining =
                                                        parseByteCount(u.total_bytes) - parseByteCount(u.ingress_bytes);
                                                    const ingressEta =
                                                        rate &&
                                                        rate.samples >= 2 &&
                                                        rate.ingress > 0n &&
                                                        ingressRemaining > 0n
                                                            ? (ingressRemaining + rate.ingress - 1n) / rate.ingress
                                                            : null;
                                                    const eta =
                                                        rate &&
                                                        rate.samples >= 2 &&
                                                        rate.telegram > 0n &&
                                                        parseByteCount(u.ingress_bytes) ===
                                                            parseByteCount(u.total_bytes) &&
                                                        !done &&
                                                        backlog > 0n
                                                            ? (backlog + rate.telegram - 1n) / rate.telegram
                                                            : null;
                                                    const timingParts = [
                                                        ...(backlog > 0n && !done
                                                            ? [t('Backlog', 'بافر') + ': ' + bytes(backlog)]
                                                            : []),
                                                        ...(ingressEta !== null
                                                            ? [
                                                                  t('Ingress ETA', 'زمان تقریبی آپلود') +
                                                                      ': ' +
                                                                      ingressEta +
                                                                      's',
                                                              ]
                                                            : []),
                                                        ...(eta !== null
                                                            ? [
                                                                  t('Forwarding ETA', 'زمان تقریبی ارسال') +
                                                                      ': ' +
                                                                      eta +
                                                                      's',
                                                              ]
                                                            : []),
                                                    ];
                                                    const cardTone = transferCardToneClass(
                                                        transferToneForState(
                                                            u.state,
                                                            u.expired && !terminal.has(u.state),
                                                        ),
                                                    );
                                                    return (
                                                        <article
                                                            key={u.id}
                                                            className={
                                                                'min-w-0 space-y-2.5 rounded-2xl border p-3.5 shadow-2xs ' +
                                                                cardTone
                                                            }
                                                        >
                                                            <div className="flex items-start gap-2.5">
                                                                <CatalogIcon
                                                                    kind="file"
                                                                    mime={inferTransferMime(u.name)}
                                                                    size="sm"
                                                                    encrypted={Boolean(u.protected)}
                                                                />
                                                                <div className="min-w-0 flex-1 space-y-1">
                                                                    <p className="flex flex-wrap items-center justify-between gap-2 text-sm font-medium">
                                                                        <span className="min-w-0 wrap-anywhere">
                                                                            {u.name}
                                                                        </span>
                                                                        <Badge
                                                                            variant={done ? 'secondary' : 'outline'}
                                                                            className={
                                                                                'font-mono tabular-nums ' +
                                                                                (done
                                                                                    ? 'border-emerald-500/25 bg-emerald-500/12 text-emerald-700 dark:text-emerald-300'
                                                                                    : '')
                                                                            }
                                                                        >
                                                                            {progress(
                                                                                u.confirmed_bytes,
                                                                                u.total_bytes,
                                                                                done,
                                                                            )}
                                                                            %
                                                                        </Badge>
                                                                    </p>
                                                                    <p
                                                                        className={
                                                                            u.state === 'failed'
                                                                                ? 'text-xs font-medium text-red-700 dark:text-red-300'
                                                                                : 'text-xs text-muted-foreground'
                                                                        }
                                                                    >
                                                                        {u.protected ? (
                                                                            <Badge
                                                                                variant="outline"
                                                                                data-transfer-protection="protected"
                                                                                className="me-1.5 border-emerald-500/30 bg-emerald-500/10 text-[10px] text-emerald-700 dark:text-emerald-300"
                                                                            >
                                                                                {t(
                                                                                    'Protected (E2EE)',
                                                                                    'محافظت‌شده (E2EE)',
                                                                                )}
                                                                            </Badge>
                                                                        ) : (
                                                                            <Badge
                                                                                variant="outline"
                                                                                data-transfer-protection="standard"
                                                                                className="me-1.5 text-[10px] text-muted-foreground"
                                                                            >
                                                                                {t('Standard', 'معمولی')}
                                                                            </Badge>
                                                                        )}
                                                                        {stateLabel(
                                                                            u.expired && !terminal.has(u.state)
                                                                                ? 'expired'
                                                                                : u.state,
                                                                            locale,
                                                                        )}
                                                                        {u.state === 'cancelled'
                                                                            ? ' · ' +
                                                                              t(
                                                                                  'Telegram already confirmed ',
                                                                                  'تلگرام قبلاً تأیید کرده: ',
                                                                              ) +
                                                                              count(u.confirmed_bytes)
                                                                            : ''}
                                                                        {(u.state === 'retry_waiting' ||
                                                                            (u.flood_remaining_ms ?? 0) > 0) && (
                                                                            <RetryWait
                                                                                row={u}
                                                                                receivedAt={receivedAt}
                                                                                stale={stale}
                                                                                locale={locale}
                                                                            />
                                                                        )}
                                                                    </p>
                                                                </div>
                                                            </div>
                                                            <DualProgress
                                                                first={{
                                                                    label: t(
                                                                        'Browser → RoxiFile',
                                                                        'مرورگر به روکسی‌فایل',
                                                                    ),
                                                                    bytes: u.ingress_bytes,
                                                                    rate: rate?.ingress,
                                                                }}
                                                                second={{
                                                                    label: t(
                                                                        'RoxiFile → Telegram',
                                                                        'روکسی‌فایل به تلگرام',
                                                                    ),
                                                                    bytes: u.confirmed_bytes,
                                                                    rate: rate?.telegram,
                                                                }}
                                                                total={u.total_bytes}
                                                                verified={done}
                                                            />
                                                            {timingParts.length > 0 && (
                                                                <p className="text-xs text-muted-foreground tabular-nums">
                                                                    {timingParts.join(' · ')}
                                                                </p>
                                                            )}
                                                            {u.invalid_session && (
                                                                <p
                                                                    role="status"
                                                                    className="text-xs text-amber-700 dark:text-amber-300"
                                                                >
                                                                    {t(
                                                                        'Telegram session is invalid. Contact the operator; automatic requests are stopped.',
                                                                        'نشست تلگرام نامعتبر است. با اپراتور تماس بگیرید؛ درخواست‌های خودکار متوقف شده‌اند.',
                                                                    )}
                                                                </p>
                                                            )}
                                                            {u.authentication_required && !u.invalid_session && (
                                                                <p
                                                                    role="status"
                                                                    className="text-xs text-amber-700 dark:text-amber-300"
                                                                >
                                                                    {t(
                                                                        'Telegram authentication requires attention. Contact the operator; automatic requests are stopped.',
                                                                        'احراز هویت تلگرام نیازمند بررسی است. با اپراتور تماس بگیرید؛ درخواست‌های خودکار متوقف شده‌اند.',
                                                                    )}
                                                                </p>
                                                            )}
                                                            {u.dc_migration_required && (
                                                                <p
                                                                    role="status"
                                                                    className="text-xs text-amber-700 dark:text-amber-300"
                                                                >
                                                                    {t(
                                                                        'Telegram data center migration requires operator review. Automatic requests are stopped.',
                                                                        'تغییر دیتاسنتر تلگرام نیازمند بررسی اپراتور است. درخواست‌های خودکار متوقف شده‌اند.',
                                                                    )}
                                                                </p>
                                                            )}
                                                            <details className="group rounded-xl border border-border/60 bg-muted/25 px-3 py-2 text-xs">
                                                                <summary className="flex cursor-pointer list-none items-center gap-1.5 font-medium text-muted-foreground select-none hover:text-foreground [&::-webkit-details-marker]:hidden">
                                                                    <ChevronDown
                                                                        className="size-3.5 shrink-0 transition-transform duration-200 group-open:rotate-180"
                                                                        aria-hidden="true"
                                                                    />
                                                                    <span>
                                                                        {t('Transfer details', 'جزئیات فنی انتقال')}
                                                                    </span>
                                                                </summary>
                                                                <ConcurrencyDetails
                                                                    configured={u.configured_concurrency}
                                                                    claims={u.active_part_claims}
                                                                    observation={u.concurrency}
                                                                    age={u.concurrency_age_seconds}
                                                                    t={t}
                                                                />
                                                                <dl className="mt-2 grid grid-cols-[auto_minmax(0,1fr)] gap-x-3 gap-y-1 text-muted-foreground">
                                                                    <dt>{t('Transfer ID', 'شناسه انتقال')}</dt>
                                                                    <dd className="break-all font-mono" dir="ltr">
                                                                        {u.id}
                                                                    </dd>
                                                                    <dt>{t('Browser client ID', 'شناسه مرورگر')}</dt>
                                                                    <dd className="break-all font-mono" dir="ltr">
                                                                        {u.client_id ??
                                                                            t('Unavailable', 'در دسترس نیست')}
                                                                    </dd>
                                                                    <dt>{t('Source fingerprint', 'اثر انگشت منبع')}</dt>
                                                                    <dd className="break-all font-mono" dir="ltr">
                                                                        {u.fingerprint ??
                                                                            t('Unavailable', 'در دسترس نیست')}
                                                                    </dd>
                                                                    <dt>
                                                                        {t(
                                                                            'Destination directory ID',
                                                                            'شناسه پوشه مقصد',
                                                                        )}
                                                                    </dt>
                                                                    <dd className="break-all" dir="ltr">
                                                                        {u.directory ?? t('Root folder', 'پوشه اصلی')}
                                                                    </dd>
                                                                    {u.retry_class && (
                                                                        <>
                                                                            <dt>{t('Retry class', 'نوع تلاش مجدد')}</dt>
                                                                            <dd>{u.retry_class}</dd>
                                                                        </>
                                                                    )}
                                                                </dl>
                                                            </details>
                                                            {!terminal.has(u.state) && !u.terminated && !u.expired && (
                                                                <div className="flex flex-wrap items-center gap-2">
                                                                    {u.manual_retry_token && u.state === 'paused' && (
                                                                        <Button
                                                                            type="button"
                                                                            size="sm"
                                                                            variant="outline"
                                                                            loading={busyAction === `retry:${u.id}`}
                                                                            disabled={stale}
                                                                            onClick={() => void retryRemote(u)}
                                                                        >
                                                                            {t(
                                                                                'Retry Telegram transfer',
                                                                                'تلاش مجدد انتقال تلگرام',
                                                                            )}
                                                                        </Button>
                                                                    )}
                                                                    {(u.fingerprint ||
                                                                        (u.protected &&
                                                                            Boolean(
                                                                                owner.current &&
                                                                                getProtectedTusReceipt(
                                                                                    owner.current,
                                                                                    '/tus/' + u.id,
                                                                                ),
                                                                            ))) &&
                                                                        u.ingress_bytes !== u.total_bytes &&
                                                                        !queue.some(
                                                                            (q) => q.path === '/tus/' + u.id,
                                                                        ) && (
                                                                            <>
                                                                                {stagedByTusUrl['/tus/' + u.id] && (
                                                                                    <Button
                                                                                        type="button"
                                                                                        size="sm"
                                                                                        variant="secondary"
                                                                                        data-resume-staged-upload={u.id}
                                                                                        loading={
                                                                                            busyAction ===
                                                                                            `resume-staged:${u.id}`
                                                                                        }
                                                                                        disabled={stale}
                                                                                        onClick={() =>
                                                                                            void resumeStagedUpload(
                                                                                                u,
                                                                                                stagedByTusUrl[
                                                                                                    '/tus/' + u.id
                                                                                                ],
                                                                                            )
                                                                                        }
                                                                                    >
                                                                                        {t(
                                                                                            'Resume without reselecting',
                                                                                            'ادامه بدون انتخاب مجدد',
                                                                                        )}
                                                                                    </Button>
                                                                                )}
                                                                                <label className="block w-full text-xs text-muted-foreground">
                                                                                    {t(
                                                                                        'Resume with exact file',
                                                                                        'ادامه با همان فایل',
                                                                                    )}
                                                                                    <input
                                                                                        type="file"
                                                                                        disabled={stale}
                                                                                        onChange={(e) =>
                                                                                            resumeRemote(
                                                                                                u,
                                                                                                e.target.files?.[0],
                                                                                            )
                                                                                        }
                                                                                        className={fileInputClass}
                                                                                    />
                                                                                </label>
                                                                            </>
                                                                        )}
                                                                    <Button
                                                                        type="button"
                                                                        size="sm"
                                                                        variant="outline"
                                                                        disabled={stale}
                                                                        onClick={() => void cancelUpload(u)}
                                                                    >
                                                                        {t('Request cancellation', 'درخواست لغو')}
                                                                    </Button>
                                                                </div>
                                                            )}
                                                        </article>
                                                    );
                                                })}
                                            </section>
                                        )
                                    );
                                })}
                                {view === 'uploads' && snapshot && !uploads.length && !queue.length && (
                                    <div className="flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-dashed border-border/75 bg-card/80 px-4 py-4 text-xs">
                                        <div className="flex min-w-0 items-center gap-2.5">
                                            <IconBadge icon={ArrowUpFromLine} tone="sky" size="sm" />
                                            <div className="min-w-0 space-y-0.5">
                                                <p className="font-medium text-foreground">
                                                    {t('No uploads yet.', 'آپلودی در حال انجام نیست.')}
                                                </p>
                                                <p className="text-muted-foreground">
                                                    {t(
                                                        'Drop files here or pick files to start uploading.',
                                                        'فایل‌ها را اینجا رها کنید یا برای شروع آپلود انتخاب کنید.',
                                                    )}
                                                </p>
                                            </div>
                                        </div>
                                        {!trash && (
                                            <Button
                                                type="button"
                                                size="sm"
                                                variant="outline"
                                                className="h-8 gap-1.5 text-xs"
                                                onClick={() => {
                                                    setError('');
                                                    setUploadComposerOpen(true);
                                                }}
                                            >
                                                <Upload className="size-3.5" aria-hidden="true" />
                                                {t('Upload files', 'بارگذاری فایل')}
                                            </Button>
                                        )}
                                    </div>
                                )}
                            </div>
                            {view === 'all' && snapshot && !hasAnyActiveOrRecent && (
                                <div className="flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-dashed border-border/75 bg-card/80 px-4 py-5 text-xs">
                                    <div className="flex min-w-0 items-center gap-3">
                                        <IconBadge icon={ArrowLeftRight} tone="sky" size="sm" />
                                        <div className="min-w-0 space-y-0.5">
                                            <p className="text-sm font-medium text-foreground">
                                                {t('No active transfers', 'انتقالی در حال انجام نیست')}
                                            </p>
                                            <p className="text-muted-foreground">
                                                {t(
                                                    'Drop files here or start an upload — progress stays quietly in this bar.',
                                                    'فایل‌ها را اینجا رها کنید یا آپلود جدید بزنید — پیشرفت به‌آرامی در همین نوار نمایش داده می‌شود.',
                                                )}
                                            </p>
                                        </div>
                                    </div>
                                    {!trash && (
                                        <Button
                                            type="button"
                                            size="sm"
                                            variant="outline"
                                            className="h-8 gap-1.5 text-xs"
                                            onClick={() => {
                                                setError('');
                                                setUploadComposerOpen(true);
                                            }}
                                        >
                                            <Upload className="size-3.5" aria-hidden="true" />
                                            {t('Upload files', 'بارگذاری فایل')}
                                        </Button>
                                    )}
                                </div>
                            )}
                            <div hidden={!showHistory}>
                                <details
                                    ref={historyDetails}
                                    className="group rounded-xl border border-border/75 bg-card shadow-2xs"
                                    onToggle={(event) => {
                                        if (event.currentTarget.open && !historyLoaded && !historyLoading)
                                            void loadHistory();
                                    }}
                                >
                                    <summary className="flex cursor-pointer list-none items-center justify-between gap-2 rounded-xl px-3.5 py-2.5 text-xs font-medium text-foreground select-none hover:bg-muted/35 group-open:rounded-b-none [&::-webkit-details-marker]:hidden">
                                        <span className="inline-flex min-w-0 items-center gap-2">
                                            <IconBadge icon={History} tone="indigo" size="xs" />
                                            <span className="truncate">
                                                {t('Completed transfer history', 'تاریخچه انتقال‌های تکمیل‌شده')}
                                            </span>
                                            {historyLoaded && history.data.length > 0 && (
                                                <Badge
                                                    variant="secondary"
                                                    dir="ltr"
                                                    className="h-5 px-1.5 text-[11px] tabular-nums"
                                                >
                                                    {history.data.length}
                                                    {history.next_cursor ? '+' : ''}
                                                </Badge>
                                            )}
                                        </span>
                                        <ChevronDown
                                            className="size-3.5 shrink-0 text-muted-foreground transition-transform duration-200 group-open:rotate-180"
                                            aria-hidden="true"
                                        />
                                    </summary>
                                    <div className="border-t border-border/60">
                                        {historyError && (
                                            <p role="alert" className="px-3.5 py-2.5 text-xs text-danger-text">
                                                {historyError}
                                            </p>
                                        )}
                                        {!historyLoaded && !historyLoading && (historyError || view !== 'history') && (
                                            <div className="px-3.5 py-2.5">
                                                <Button
                                                    type="button"
                                                    size="sm"
                                                    variant="outline"
                                                    className="h-7 text-xs"
                                                    disabled={!snapshot?.owner || stale}
                                                    onClick={() => void loadHistory()}
                                                >
                                                    {t('Load history', 'بارگذاری تاریخچه')}
                                                </Button>
                                            </div>
                                        )}
                                        {historyLoading && !history.data.length && (
                                            <p role="status" className="px-3.5 py-3 text-xs text-muted-foreground">
                                                {t('Loading history…', 'در حال بارگذاری تاریخچه…')}
                                            </p>
                                        )}
                                        {historyLoaded && history.data.length === 0 && (
                                            <p className="px-3.5 py-3 text-xs text-muted-foreground">
                                                {t(
                                                    'No completed transfers yet.',
                                                    'هنوز انتقال تکمیل‌شده‌ای ثبت نشده است.',
                                                )}
                                            </p>
                                        )}
                                        {history.data.length > 0 && (
                                            <div className="divide-y divide-border/60">
                                                {history.data.map((entry) => {
                                                    const completedAt = formatUnixTime(entry.completed_at_unix, locale);
                                                    const copied = copiedHistoryId === entry.transfer_id;
                                                    return (
                                                        <article
                                                            key={entry.transfer_id}
                                                            className="flex items-center gap-3 px-3.5 py-2.5 transition-colors hover:bg-muted/30"
                                                        >
                                                            <span
                                                                className="flex size-7 shrink-0 items-center justify-center rounded-lg bg-emerald-500/12 text-emerald-600 dark:text-emerald-400"
                                                                aria-hidden="true"
                                                            >
                                                                <CircleCheck className="size-4" />
                                                            </span>
                                                            <div className="min-w-0 flex-1 space-y-0.5">
                                                                <p
                                                                    className="truncate text-sm font-medium text-foreground"
                                                                    title={entry.name}
                                                                >
                                                                    {entry.name}
                                                                </p>
                                                                <p className="truncate text-xs text-muted-foreground tabular-nums">
                                                                    <bdi dir="ltr">{count(entry.size_bytes)}</bdi> ·{' '}
                                                                    {completedAt ?? t('Completed', 'تکمیل‌شده')}
                                                                </p>
                                                            </div>
                                                            <div className="flex shrink-0 items-center gap-1.5">
                                                                <Badge
                                                                    variant="secondary"
                                                                    className="border-emerald-500/20 bg-emerald-500/10 text-[11px] font-medium text-emerald-700 dark:text-emerald-300"
                                                                >
                                                                    {t('Verified', 'تأییدشده')}
                                                                </Badge>
                                                                <Button
                                                                    type="button"
                                                                    size="icon"
                                                                    variant="ghost"
                                                                    className="size-7 text-muted-foreground hover:text-foreground"
                                                                    aria-label={t(
                                                                        'Copy transfer ID',
                                                                        'کپی شناسه انتقال',
                                                                    )}
                                                                    title={
                                                                        copied
                                                                            ? t('Copied', 'کپی شد')
                                                                            : entry.transfer_id
                                                                    }
                                                                    onClick={() =>
                                                                        void copyTransferId(entry.transfer_id)
                                                                    }
                                                                >
                                                                    {copied ? (
                                                                        <Check
                                                                            className="size-3.5 text-emerald-600 dark:text-emerald-400"
                                                                            aria-hidden="true"
                                                                        />
                                                                    ) : (
                                                                        <Copy className="size-3.5" aria-hidden="true" />
                                                                    )}
                                                                </Button>
                                                            </div>
                                                        </article>
                                                    );
                                                })}
                                            </div>
                                        )}
                                        {history.next_cursor && (
                                            <div className="flex justify-center border-t border-border/60 px-3.5 py-2.5">
                                                <Button
                                                    type="button"
                                                    size="sm"
                                                    variant="outline"
                                                    className="h-7 text-xs"
                                                    loading={historyLoading}
                                                    onClick={() => void loadHistory(history.next_cursor ?? undefined)}
                                                >
                                                    {t('Load older completions', 'بارگذاری تکمیل‌های قدیمی‌تر')}
                                                </Button>
                                            </div>
                                        )}
                                    </div>
                                </details>
                            </div>
                            <div hidden={!showDownloads} className="space-y-3">
                                {view === 'downloads' &&
                                    snapshot &&
                                    !downloads.length &&
                                    !retryCache.length &&
                                    !detachedDownloads.length && (
                                        <div className="flex items-center gap-3 rounded-2xl border border-dashed border-border/75 bg-card/80 px-4 py-4 text-xs">
                                            <IconBadge icon={HardDriveDownload} tone="emerald" size="sm" />
                                            <div className="min-w-0 space-y-0.5">
                                                <p className="font-medium text-foreground">
                                                    {t('No active downloads.', 'دانلود فعالی وجود ندارد.')}
                                                </p>
                                                <p className="text-muted-foreground">
                                                    {t(
                                                        'Downloaded files and prepared offline copies will appear here.',
                                                        'فایل‌های دانلودشده و آماده‌سازی‌شده اینجا نمایش داده می‌شوند.',
                                                    )}
                                                </p>
                                            </div>
                                        </div>
                                    )}
                                {downloads.length > 0 && (
                                    <section className="space-y-2">
                                        <h3 className="text-xs font-medium text-muted-foreground">
                                            {t('Shared download cache', 'کش مشترک دانلود')}
                                        </h3>
                                        {downloads.map((d) => (
                                            <article
                                                key={d.object_id}
                                                className={
                                                    'min-w-0 space-y-2.5 rounded-2xl border p-3.5 shadow-2xs ' +
                                                    transferCardToneClass(transferToneForState(d.state))
                                                }
                                            >
                                                <div className="flex items-start gap-2.5">
                                                    <CatalogIcon
                                                        kind="file"
                                                        mime={inferTransferMime(d.name)}
                                                        size="sm"
                                                    />
                                                    <div className="min-w-0 flex-1 space-y-0.5">
                                                        <p className="break-all text-sm font-medium">{d.name}</p>
                                                        <p className="text-xs text-muted-foreground">
                                                            {stateLabel(d.state, locale)}
                                                            {d.invalid_session &&
                                                                ' · ' +
                                                                    t(
                                                                        'Telegram session is invalid',
                                                                        'نشست تلگرام نامعتبر است',
                                                                    )}
                                                            {d.authentication_required &&
                                                                !d.invalid_session &&
                                                                ' · ' +
                                                                    t(
                                                                        'Telegram authentication requires attention',
                                                                        'احراز هویت تلگرام نیازمند بررسی است',
                                                                    )}
                                                            {d.dc_migration_required &&
                                                                ' · ' +
                                                                    t(
                                                                        'Telegram DC migration requires review',
                                                                        'تغییر دیتاسنتر تلگرام نیازمند بررسی است',
                                                                    )}
                                                            {(d.state === 'retry_waiting' ||
                                                                (d.flood_remaining_ms ?? 0) > 0) && (
                                                                <RetryWait
                                                                    row={d}
                                                                    receivedAt={receivedAt}
                                                                    stale={stale}
                                                                    locale={locale}
                                                                />
                                                            )}
                                                        </p>
                                                    </div>
                                                </div>
                                                <details className="group rounded-xl border border-border/60 bg-muted/25 px-3 py-2 text-xs text-muted-foreground">
                                                    <summary className="flex cursor-pointer list-none items-center gap-1.5 font-medium select-none hover:text-foreground [&::-webkit-details-marker]:hidden">
                                                        <ChevronDown
                                                            className="size-3.5 shrink-0 transition-transform duration-200 group-open:rotate-180"
                                                            aria-hidden="true"
                                                        />
                                                        <span>{t('Cache details', 'جزئیات کش')}</span>
                                                    </summary>
                                                    <p className="mt-2">
                                                        {t('Storage object', 'آبجکت ذخیره‌سازی')}{' '}
                                                        <bdi>#{d.object_id}</bdi>
                                                    </p>
                                                    <DownloadConcurrencyDetails
                                                        observation={d.concurrency}
                                                        age={d.concurrency_age_seconds}
                                                        t={t}
                                                    />
                                                </details>
                                                <DualProgress
                                                    first={{
                                                        label: t('Telegram → RoxiFile', 'تلگرام به روکسی‌فایل'),
                                                        bytes: d.confirmed_bytes,
                                                    }}
                                                    second={browserProgress(browserByObject.get(d.object_id))}
                                                    total={d.total_bytes}
                                                    verified={d.state === 'ready'}
                                                />
                                                {browserByObject.has(d.object_id) &&
                                                    browserControls(browserByObject.get(d.object_id)!)}
                                                {d.file_id && (
                                                    <div className="flex flex-wrap gap-2">
                                                        {d.state === 'failed' && (
                                                            <Button
                                                                type="button"
                                                                size="sm"
                                                                variant="outline"
                                                                disabled={stale}
                                                                onClick={() => void requestCacheRetry(d)}
                                                            >
                                                                {t('Recreate cache', 'بازسازی کش')}
                                                            </Button>
                                                        )}
                                                        {d.state === 'ready' && (
                                                            <>
                                                                {measured.supported && (
                                                                    <Button
                                                                        type="button"
                                                                        size="sm"
                                                                        disabled={
                                                                            stale ||
                                                                            browserBusy ||
                                                                            measured.locked ||
                                                                            !snapshot?.owner ||
                                                                            measured.authorizedOwner !== snapshot.owner
                                                                        }
                                                                        onClick={() => {
                                                                            if (!d.file_id || !snapshot?.owner || stale)
                                                                                return;
                                                                            void measured.start({
                                                                                owner: snapshot.owner,
                                                                                object_id: d.object_id,
                                                                                file_id: d.file_id,
                                                                                name: d.name,
                                                                                total_bytes: d.total_bytes,
                                                                            });
                                                                        }}
                                                                    >
                                                                        {browserByObject.has(d.object_id)
                                                                            ? t(
                                                                                  'Download again with progress',
                                                                                  'دانلود مجدد با پیشرفت',
                                                                              )
                                                                            : t(
                                                                                  'Download with progress',
                                                                                  'دانلود با پیشرفت',
                                                                              )}
                                                                    </Button>
                                                                )}
                                                                <a
                                                                    className={button}
                                                                    href={
                                                                        '/files/' +
                                                                        d.file_id +
                                                                        '/download?object=' +
                                                                        d.object_id
                                                                    }
                                                                    download={d.name}
                                                                >
                                                                    {t('Start browser download', 'شروع دانلود مرورگر')}
                                                                </a>
                                                            </>
                                                        )}
                                                        {(d.state === 'queued'
                                                            ? ['pause', 'cancel']
                                                            : d.state === 'paused'
                                                              ? d.invalid_session ||
                                                                d.authentication_required ||
                                                                d.dc_migration_required ||
                                                                (d.flood_remaining_ms ?? 0) > 0
                                                                  ? ['cancel']
                                                                  : ['resume', 'cancel']
                                                              : d.state === 'retry_waiting' && d.retry_seconds === 0
                                                                ? ['pause', 'cancel']
                                                                : d.state === 'failed'
                                                                  ? ['cancel']
                                                                  : d.state === 'ready'
                                                                    ? ['evict']
                                                                    : []
                                                        ).map((action) => (
                                                            <Button
                                                                type="button"
                                                                size="sm"
                                                                variant="outline"
                                                                key={action}
                                                                disabled={stale}
                                                                onClick={() => {
                                                                    if (
                                                                        ['cancel', 'evict'].includes(action) &&
                                                                        !confirm(
                                                                            t(
                                                                                'Remove shared local cache only?',
                                                                                'فقط کش محلی مشترک حذف شود؟',
                                                                            ),
                                                                        )
                                                                    )
                                                                        return;
                                                                    void control(() =>
                                                                        mutate(
                                                                            '/files/' +
                                                                                d.file_id +
                                                                                '/download-status?object=' +
                                                                                d.object_id,
                                                                            'PATCH',
                                                                            { action },
                                                                        ),
                                                                    );
                                                                }}
                                                            >
                                                                {
                                                                    {
                                                                        pause: t('Pause', 'توقف'),
                                                                        resume: t('Resume', 'ادامه'),
                                                                        cancel: t('Cancel cache', 'لغو کش'),
                                                                        evict: t('Evict cache', 'حذف کش'),
                                                                    }[action]
                                                                }
                                                            </Button>
                                                        ))}
                                                    </div>
                                                )}
                                            </article>
                                        ))}
                                        <p className="text-xs text-muted-foreground">
                                            {t(
                                                'Ready means cached, not saved by your browser.',
                                                'آماده یعنی کش شده، نه اینکه مرورگر فایل را ذخیره کرده باشد.',
                                            )}
                                        </p>
                                    </section>
                                )}
                                {detachedDownloads.length > 0 && (
                                    <section className="space-y-2">
                                        <h3 className="text-xs font-medium text-muted-foreground">
                                            {t('Browser downloads', 'دانلودهای مرورگر')}
                                        </h3>
                                        {detachedDownloads.map((record) => (
                                            <article
                                                key={record.object_id}
                                                className="min-w-0 space-y-2.5 rounded-xl border border-border/75 bg-card p-3 shadow-2xs"
                                            >
                                                <p className="wrap-anywhere text-sm font-medium">{record.name}</p>
                                                <DualProgress
                                                    first={{
                                                        label: t(
                                                            'Telegram → RoxiFile (at start)',
                                                            'تلگرام به روکسی‌فایل (هنگام شروع)',
                                                        ),
                                                        bytes: record.total_bytes,
                                                    }}
                                                    second={browserProgress(record)}
                                                    total={record.total_bytes}
                                                    verified
                                                />
                                                {browserControls(record)}
                                            </article>
                                        ))}
                                    </section>
                                )}
                                {retryCache.length > 0 && (
                                    <section className="space-y-2">
                                        <h3 className="text-xs font-medium text-muted-foreground">
                                            {t('Cache retries awaiting removal', 'تلاش مجدد کش پس از حذف')}
                                        </h3>
                                        {retryCache.map((d) => (
                                            <div
                                                key={d.object_id}
                                                className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-border/75 bg-card p-3 text-sm shadow-2xs"
                                            >
                                                <p className="min-w-0 wrap-anywhere font-medium">{d.name}</p>
                                                <div className="flex flex-wrap gap-2">
                                                    <Button
                                                        type="button"
                                                        size="sm"
                                                        variant="outline"
                                                        disabled={
                                                            stale ||
                                                            downloads.some((row) => row.object_id === d.object_id)
                                                        }
                                                        onClick={() => void prepareAgain(d)}
                                                    >
                                                        {t('Check and prepare again', 'بررسی و آماده‌سازی مجدد')}
                                                    </Button>
                                                    <Button
                                                        type="button"
                                                        size="sm"
                                                        variant="ghost"
                                                        onClick={() =>
                                                            setRetryCache((old) =>
                                                                old.filter((row) => row.object_id !== d.object_id),
                                                            )
                                                        }
                                                    >
                                                        {t('Dismiss', 'بستن')}
                                                    </Button>
                                                </div>
                                            </div>
                                        ))}
                                    </section>
                                )}
                            </div>
                            {snapshot?.truncated && (
                                <p className="text-xs text-muted-foreground">
                                    {t(
                                        'Showing bounded recent history and active transfers.',
                                        'نمایش محدود انتقال‌های فعال و تاریخچه اخیر.',
                                    )}
                                </p>
                            )}
                        </div>
                    </div>
                </div>
            </div>
            <UploadDialog
                open={uploadComposerOpen && !trash}
                onOpenChange={(next) => {
                    setUploadComposerOpen(next);
                    if (!next) {
                        setPicking(false);
                        setManualDrive(undefined);
                        setEncryptInBrowser(false);
                    }
                }}
                ownerId={snapshot?.owner ?? null}
                connections={snapshot?.connections ?? []}
                drives={snapshot?.drives ?? []}
                snapshotReady={Boolean(snapshot)}
                availableManagedDrives={availableManagedDrives}
                selectedManagedDrive={selectedManagedDrive}
                managedDriveId={managedDriveId}
                onManagedDriveChange={(nextId) => {
                    setManagedDriveId(nextId);
                    setManualDrive(undefined);
                    if (nextId) {
                        setConnection('');
                        setDriveId('');
                    } else {
                        const availableDrives = snapshot?.drives ?? [];
                        const chosen = automaticUploadDrive(availableDrives);
                        if (chosen) {
                            setDriveId(chosen.id);
                            setConnection(chosen.session_id);
                        }
                    }
                }}
                driveId={selectedDriveId}
                onDriveChange={(nextDriveId) => {
                    const picked = snapshot?.drives?.find((d) => d.id === nextDriveId);
                    if (picked && isRecipientDrive(picked.destination_kind)) {
                        setManualDrive(picked);
                        return;
                    }
                    setManualDrive(undefined);
                    setDriveId(nextDriveId);
                    setConnection(picked?.session_id ?? '');
                }}
                connection={selectedConnection}
                onConnectionChange={(id) => {
                    setManualDrive(undefined);
                    setDriveId('');
                    setConnection(id);
                }}
                destination={destination}
                directory={directory}
                picking={picking}
                onTogglePicking={() => setPicking((prev) => !prev)}
                onPickDestination={(id, name) => {
                    setDestination({ id, name });
                    setPicking(false);
                }}
                onResetDestination={() => setDestination(null)}
                encryptInBrowser={encryptInBrowser}
                onEncryptInBrowserChange={setEncryptInBrowser}
                stale={stale}
                error={error}
                locale={locale}
                onSelectFiles={select}
                onDropFiles={(event) => drop(event, true)}
            />
        </aside>
    );
});
