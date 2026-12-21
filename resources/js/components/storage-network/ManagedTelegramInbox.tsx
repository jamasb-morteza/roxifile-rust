import { Inbox, RefreshCw, ShieldAlert } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { useAccountText } from '@/components/account/AccountFields';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { errorLabel, json, mutate } from '@/lib/catalog-ui';
import { storageSize } from '@/lib/storage-usage';
import { useLocale } from '@/lib/ui-preferences';

const endpoint = '/account/telegram-inbox';

type InboxDrive = {
    id: string;
    label: string;
    destination_kind: 'direct_user' | 'channel';
    destination_title: string | null;
    state: 'active' | 'permission_lost' | 'revoked';
    inbox_allowed: boolean;
    inbox_enabled: boolean;
    inbox_directory_id: string | null;
    inbox_cursor_message_id: number;
    inbox_last_drained_at_unix: string | null;
    inbox_last_error: string | null;
    pending_count: number;
    imported_count: number;
    missing_count: number;
};

type ReceiptState =
    | 'pending'
    | 'imported'
    | 'source_missing'
    | 'quota_exceeded'
    | 'skipped_oversize'
    | 'skipped_protected'
    | 'skipped_echo'
    | 'failed';

type InboxReceipt = {
    id: string;
    drive_id: string;
    peer_kind: 'direct_user' | 'channel';
    message_id: number;
    filename: string;
    mime_type: string;
    size_bytes: string;
    media_kind: string;
    is_protected_payload: boolean;
    state: ReceiptState;
    file_id: string | null;
    failure_reason: string | null;
    message_date_unix: string | null;
};

type InboxOverview = {
    inbox_allowed: boolean;
    drives: InboxDrive[];
    receipts: InboxReceipt[];
};

function formatBytes(raw: string): string {
    try {
        const value = BigInt(raw);
        return storageSize(value < 0n ? 0n : value);
    } catch {
        return raw;
    }
}

export function ManagedTelegramInbox() {
    const t = useAccountText();
    const locale = useLocale();
    const [overview, setOverview] = useState<InboxOverview>();
    const [busyId, setBusyId] = useState<string | null>(null);
    const [error, setError] = useState('');
    const [notice, setNotice] = useState('');
    const [refresh, setRefresh] = useState(0);
    const generation = useRef(0);

    useEffect(() => {
        if (busyId !== null) return;
        const controller = new AbortController();
        const request = generation.current;
        async function load() {
            try {
                const current = await json<InboxOverview>(endpoint, { signal: controller.signal });
                if (controller.signal.aborted || request !== generation.current) return;
                setOverview(current);
                setError('');
            } catch (err) {
                if (!controller.signal.aborted && request === generation.current) {
                    setError(errorLabel(err, locale));
                }
            }
        }
        void load();
        return () => controller.abort();
    }, [busyId, locale, refresh]);

    function stateLabel(state: ReceiptState): string {
        switch (state) {
            case 'imported':
                return t('Imported', 'واردشده');
            case 'pending':
                return t('Pending', 'در انتظار');
            case 'source_missing':
                return t('Source missing', 'منبع حذف‌شده');
            case 'quota_exceeded':
                return t('Quota exceeded', 'کمبود سهمیه');
            case 'skipped_oversize':
                return t('Oversize', 'حجم بیش‌ازحد');
            case 'skipped_protected':
                return t('Protected (excluded)', 'رمزنگاری‌شده (ردشده)');
            case 'skipped_echo':
                return t('Service echo', 'بازتاب سرویس');
            case 'failed':
                return t('Failed', 'ناموفق');
        }
    }

    function stateVariant(state: ReceiptState): 'default' | 'secondary' | 'outline' | 'destructive' {
        switch (state) {
            case 'imported':
                return 'secondary';
            case 'pending':
                return 'outline';
            case 'source_missing':
            case 'quota_exceeded':
            case 'failed':
                return 'destructive';
            default:
                return 'outline';
        }
    }

    async function toggleDrive(drive: InboxDrive) {
        if (busyId !== null) return;
        generation.current += 1;
        setBusyId(`drive-${drive.id}`);
        setError('');
        setNotice('');
        const nextEnabled = !drive.inbox_enabled;
        try {
            const updated = await mutate<InboxDrive>(`${endpoint}/drives/${drive.id}`, 'PATCH', {
                inbox_enabled: nextEnabled,
                inbox_directory_id: drive.inbox_directory_id,
            });
            setOverview((current) =>
                current
                    ? {
                          ...current,
                          drives: current.drives.map((item) => (item.id === updated.id ? updated : item)),
                      }
                    : current,
            );
            setNotice(
                nextEnabled
                    ? t('Telegram Inbox enabled for this drive.', 'صندوق ورودی تلگرام برای این درایو فعال شد.')
                    : t('Telegram Inbox paused for this drive.', 'صندوق ورودی تلگرام برای این درایو متوقف شد.'),
            );
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusyId(null);
            setRefresh((value) => value + 1);
        }
    }

    async function retryReceipt(receipt: InboxReceipt) {
        if (busyId !== null) return;
        generation.current += 1;
        setBusyId(`receipt-${receipt.id}`);
        setError('');
        setNotice('');
        try {
            const updated = await mutate<InboxReceipt>(`${endpoint}/receipts/${receipt.id}/retry`, 'POST');
            setOverview((current) =>
                current
                    ? {
                          ...current,
                          receipts: current.receipts.map((item) => (item.id === updated.id ? updated : item)),
                      }
                    : current,
            );
            setNotice(t('Queued for re-import.', 'در صف واردسازی مجدد قرار گرفت.'));
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusyId(null);
            setRefresh((value) => value + 1);
        }
    }

    if (!overview || (overview.drives.length === 0 && overview.receipts.length === 0)) {
        return null;
    }

    return (
        <section
            className="space-y-3 rounded-xl border border-border/75 bg-card p-4 shadow-xs"
            aria-labelledby="managed-telegram-inbox-title"
            data-managed-telegram-inbox
        >
            <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex items-center gap-2">
                    <Inbox className="size-4 text-muted-foreground" aria-hidden="true" />
                    <h2 className="text-sm font-semibold" id="managed-telegram-inbox-title">
                        {t('Telegram Inbox (Opt-in)', 'صندوق ورودی تلگرام (اختیاری)')}
                    </h2>
                </div>
                <Button
                    type="button"
                    size="sm"
                    variant="outline"
                    disabled={busyId !== null}
                    onClick={() => setRefresh((value) => value + 1)}
                >
                    <RefreshCw className="size-3.5" aria-hidden="true" />
                    {t('Refresh', 'بازخوانی')}
                </Button>
            </div>

            <p className="flex items-start gap-2 rounded-md border border-amber-500/30 bg-amber-500/10 p-2.5 text-xs text-foreground">
                <ShieldAlert className="mt-0.5 size-4 shrink-0 text-amber-600 dark:text-amber-400" aria-hidden="true" />
                <span>
                    {t(
                        'Files received via Telegram Inbox are visible in plaintext to the service account and are imported by reference without re-uploading. Client-encrypted (.roxif / ROXIF001) payloads are excluded from automatic indexing.',
                        'فایل‌های دریافت‌شده در صندوق ورودی تلگرام به صورت رمزنشده برای حساب سرویس قابل مشاهده هستند و بدون آپلود مجدد (با ارجاع) وارد فایل‌ها می‌شوند. فایل‌های رمزنگاری‌شده سمت کلاینت (‎.roxif / ROXIF001) به صورت خودکار فهرست نمی‌شوند.',
                    )}
                </span>
            </p>

            {notice && (
                <p role="status" className="text-xs text-foreground">
                    {notice}
                </p>
            )}
            {error && (
                <p role="alert" className="text-xs text-destructive">
                    {error}
                </p>
            )}

            {overview.drives.length > 0 && (
                <ul className="space-y-2">
                    {overview.drives.map((drive) => (
                        <li
                            key={drive.id}
                            data-inbox-drive={drive.id}
                            className="flex flex-wrap items-center justify-between gap-2 rounded-md border bg-muted/20 p-3 text-sm"
                        >
                            <div className="min-w-0 space-y-0.5">
                                <div className="flex flex-wrap items-center gap-2">
                                    <span className="truncate font-medium">
                                        {drive.destination_title || drive.label}
                                    </span>
                                    <Badge variant="outline">
                                        {drive.destination_kind === 'channel'
                                            ? t('Channel', 'کانال')
                                            : t('Quick Drive', 'درایو سریع')}
                                    </Badge>
                                    {drive.inbox_enabled && (
                                        <Badge variant="secondary">{t('Inbox active', 'صندوق فعال')}</Badge>
                                    )}
                                </div>
                                <div className="flex flex-wrap gap-3 text-xs text-muted-foreground">
                                    <span>
                                        {t(
                                            `Cursor #${drive.inbox_cursor_message_id}`,
                                            `نشانگر #${drive.inbox_cursor_message_id}`,
                                        )}
                                    </span>
                                    <span>
                                        {t(`Imported: ${drive.imported_count}`, `واردشده: ${drive.imported_count}`)}
                                    </span>
                                    <span>
                                        {t(`Pending: ${drive.pending_count}`, `در انتظار: ${drive.pending_count}`)}
                                    </span>
                                    {drive.missing_count > 0 && (
                                        <span className="text-destructive">
                                            {t(
                                                `Source missing: ${drive.missing_count}`,
                                                `منبع حذف‌شده: ${drive.missing_count}`,
                                            )}
                                        </span>
                                    )}
                                </div>
                            </div>
                            <Button
                                type="button"
                                size="sm"
                                variant={drive.inbox_enabled ? 'outline' : 'default'}
                                disabled={
                                    busyId !== null ||
                                    (!drive.inbox_enabled && !drive.inbox_allowed) ||
                                    drive.state !== 'active'
                                }
                                onClick={() => void toggleDrive(drive)}
                            >
                                {drive.inbox_enabled
                                    ? t('Pause Inbox', 'توقف صندوق')
                                    : drive.inbox_allowed
                                      ? t('Enable Inbox', 'فعال‌سازی صندوق')
                                      : t('Unavailable', 'غیرفعال')}
                            </Button>
                        </li>
                    ))}
                </ul>
            )}

            {overview.receipts.length > 0 && (
                <div className="space-y-1.5">
                    <h3 className="text-xs font-medium text-muted-foreground">
                        {t('Recent Inbox receipts', 'رسیدهای اخیر صندوق ورودی')}
                    </h3>
                    <ul className="divide-y rounded-md border">
                        {overview.receipts.map((receipt) => (
                            <li
                                key={receipt.id}
                                data-inbox-receipt={receipt.id}
                                className="flex flex-wrap items-center justify-between gap-2 px-3 py-2 text-xs"
                            >
                                <div className="min-w-0 space-y-0.5">
                                    <div className="flex flex-wrap items-center gap-2">
                                        <span className="truncate font-medium">
                                            <bdi>{receipt.filename}</bdi>
                                        </span>
                                        <Badge variant={stateVariant(receipt.state)}>{stateLabel(receipt.state)}</Badge>
                                    </div>
                                    <div className="text-muted-foreground">
                                        <bdi>{formatBytes(receipt.size_bytes)}</bdi> ·{' '}
                                        {t(`Msg #${receipt.message_id}`, `پیام #${receipt.message_id}`)}
                                        {receipt.file_id
                                            ? ` · ${t(`File #${receipt.file_id}`, `فایل #${receipt.file_id}`)}`
                                            : ''}
                                        {receipt.state === 'source_missing'
                                            ? ` · ${t(
                                                  'Original Telegram message is no longer available.',
                                                  'پیام اصلی در تلگرام دیگر در دسترس نیست.',
                                              )}`
                                            : ''}
                                    </div>
                                </div>
                                {(receipt.state === 'quota_exceeded' || receipt.state === 'failed') && (
                                    <Button
                                        type="button"
                                        size="sm"
                                        variant="outline"
                                        disabled={busyId !== null}
                                        onClick={() => void retryReceipt(receipt)}
                                    >
                                        {t('Retry import', 'تلاش مجدد')}
                                    </Button>
                                )}
                            </li>
                        ))}
                    </ul>
                </div>
            )}
        </section>
    );
}
