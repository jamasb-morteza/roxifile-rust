import { Inbox, RefreshCw, ShieldAlert, SlidersHorizontal } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { useAccountText } from '@/components/account/AccountFields';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { errorLabel, json, mutate } from '@/lib/catalog-ui';
import { storageSize } from '@/lib/storage-usage';
import { useLocale } from '@/lib/ui-preferences';

const endpoint = '/account/telegram-inbox';

type DuplicatePolicy = 'skip' | 'keep_both';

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
    inbox_import_documents: boolean;
    inbox_import_audio: boolean;
    inbox_import_video: boolean;
    inbox_import_photos: boolean;
    inbox_project_music: boolean;
    inbox_project_gallery: boolean;
    inbox_duplicate_policy: DuplicatePolicy;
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
    | 'skipped_duplicate'
    | 'skipped_rule'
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
    audio_title: string | null;
    audio_artist: string | null;
    audio_duration_seconds: number;
    state: ReceiptState;
    file_id: string | null;
    music_track_id: string | null;
    gallery_projected: boolean;
    duplicate_of_file_id: string | null;
    failure_reason: string | null;
    message_date_unix: string | null;
};

type InboxOverview = {
    inbox_allowed: boolean;
    drives: InboxDrive[];
    receipts: InboxReceipt[];
};

type DriveRulesPayload = Partial<
    Pick<
        InboxDrive,
        | 'inbox_enabled'
        | 'inbox_directory_id'
        | 'inbox_import_documents'
        | 'inbox_import_audio'
        | 'inbox_import_video'
        | 'inbox_import_photos'
        | 'inbox_project_music'
        | 'inbox_project_gallery'
        | 'inbox_duplicate_policy'
    >
>;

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
    const [openRulesId, setOpenRulesId] = useState<string | null>(null);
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
            case 'skipped_duplicate':
                return t('Duplicate skipped', 'تکراری (ردشده)');
            case 'skipped_rule':
                return t('Filtered by rule', 'فیلترشده با قانون');
            case 'failed':
                return t('Failed', 'ناموفق');
        }
    }

    function mediaKindLabel(kind: string): string {
        switch (kind) {
            case 'audio':
                return t('Audio', 'صوت');
            case 'photo':
                return t('Photo', 'تصویر');
            case 'video':
                return t('Video', 'ویدیو');
            default:
                return t('Document', 'سند');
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

    function canRetry(state: ReceiptState): boolean {
        return (
            state === 'quota_exceeded' ||
            state === 'failed' ||
            state === 'skipped_rule' ||
            state === 'skipped_duplicate'
        );
    }

    async function patchDrive(drive: InboxDrive, changes: DriveRulesPayload, statusMessage: string) {
        if (busyId !== null) return;
        generation.current += 1;
        setBusyId(`drive-${drive.id}`);
        setError('');
        setNotice('');
        try {
            const updated = await mutate<InboxDrive>(`${endpoint}/drives/${drive.id}`, 'PATCH', {
                inbox_enabled: drive.inbox_enabled,
                inbox_directory_id: drive.inbox_directory_id,
                ...changes,
            });
            setOverview((current) =>
                current
                    ? {
                          ...current,
                          drives: current.drives.map((item) => (item.id === updated.id ? updated : item)),
                      }
                    : current,
            );
            setNotice(statusMessage);
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusyId(null);
            setRefresh((value) => value + 1);
        }
    }

    async function toggleDrive(drive: InboxDrive) {
        const nextEnabled = !drive.inbox_enabled;
        await patchDrive(
            drive,
            { inbox_enabled: nextEnabled },
            nextEnabled
                ? t('Telegram Inbox enabled for this drive.', 'صندوق ورودی تلگرام برای این درایو فعال شد.')
                : t('Telegram Inbox paused for this drive.', 'صندوق ورودی تلگرام برای این درایو متوقف شد.'),
        );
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
                        'Files received via Telegram Inbox are visible in plaintext to the service account and are imported by reference without re-uploading. Client-encrypted (.roxif / ROXIF001) payloads are excluded from server search, Music, Gallery, and automatic indexing. Manage keys in ',
                        'فایل‌های دریافت‌شده در صندوق ورودی تلگرام به صورت رمزنشده برای حساب سرویس قابل مشاهده هستند و بدون آپلود مجدد (با ارجاع) وارد فایل‌ها می‌شوند. فایل‌های رمزنگاری‌شده سمت کلاینت (‎.roxif / ROXIF001) از جستجوی سرور، موزیک، گالری و فهرست‌سازی خودکار خارج هستند. مدیریت کلیدها در ',
                    )}
                    <a href="/account?section=vault" className="underline underline-offset-2">
                        {t('Private Vault', 'Vault رمزنگاری‌شده')}
                    </a>
                    {t('.', '.')}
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
                    {overview.drives.map((drive) => {
                        const rulesOpen = openRulesId === drive.id;
                        const driveDisabled = busyId !== null || drive.state !== 'active';
                        const classRules: Array<{
                            key:
                                | 'inbox_import_documents'
                                | 'inbox_import_audio'
                                | 'inbox_import_photos'
                                | 'inbox_import_video';
                            label: string;
                            enabled: boolean;
                        }> = [
                            {
                                key: 'inbox_import_documents',
                                label: t('Documents', 'اسناد'),
                                enabled: drive.inbox_import_documents,
                            },
                            {
                                key: 'inbox_import_audio',
                                label: t('Audio', 'صوت'),
                                enabled: drive.inbox_import_audio,
                            },
                            {
                                key: 'inbox_import_photos',
                                label: t('Photos', 'تصاویر'),
                                enabled: drive.inbox_import_photos,
                            },
                            {
                                key: 'inbox_import_video',
                                label: t('Video', 'ویدیو'),
                                enabled: drive.inbox_import_video,
                            },
                        ];

                        return (
                            <li
                                key={drive.id}
                                data-inbox-drive={drive.id}
                                className="space-y-2 rounded-md border bg-muted/20 p-3 text-sm"
                            >
                                <div className="flex flex-wrap items-center justify-between gap-2">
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
                                                {t(
                                                    `Imported: ${drive.imported_count}`,
                                                    `واردشده: ${drive.imported_count}`,
                                                )}
                                            </span>
                                            <span>
                                                {t(
                                                    `Pending: ${drive.pending_count}`,
                                                    `در انتظار: ${drive.pending_count}`,
                                                )}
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
                                    <div className="flex flex-wrap items-center gap-2">
                                        <Button
                                            type="button"
                                            size="sm"
                                            variant="ghost"
                                            data-inbox-rules-toggle={drive.id}
                                            aria-expanded={rulesOpen}
                                            aria-controls={`inbox-rules-${drive.id}`}
                                            disabled={driveDisabled}
                                            onClick={() => setOpenRulesId(rulesOpen ? null : drive.id)}
                                        >
                                            <SlidersHorizontal className="size-3.5" aria-hidden="true" />
                                            {t('Import rules', 'قوانین واردسازی')}
                                        </Button>
                                        <Button
                                            type="button"
                                            size="sm"
                                            variant={drive.inbox_enabled ? 'outline' : 'default'}
                                            disabled={driveDisabled || (!drive.inbox_enabled && !drive.inbox_allowed)}
                                            onClick={() => void toggleDrive(drive)}
                                        >
                                            {drive.inbox_enabled
                                                ? t('Pause Inbox', 'توقف صندوق')
                                                : drive.inbox_allowed
                                                  ? t('Enable Inbox', 'فعال‌سازی صندوق')
                                                  : t('Unavailable', 'غیرفعال')}
                                        </Button>
                                    </div>
                                </div>

                                {rulesOpen && (
                                    <div
                                        id={`inbox-rules-${drive.id}`}
                                        data-inbox-rules={drive.id}
                                        className="space-y-3 border-t border-border/60 pt-2.5 text-xs"
                                    >
                                        <div className="space-y-1.5">
                                            <p className="font-medium text-muted-foreground">
                                                {t('Allowed media types', 'انواع رسانه مجاز')}
                                            </p>
                                            <div className="flex flex-wrap gap-1.5">
                                                {classRules.map((rule) => (
                                                    <Button
                                                        key={rule.key}
                                                        type="button"
                                                        size="sm"
                                                        variant={rule.enabled ? 'secondary' : 'outline'}
                                                        aria-pressed={rule.enabled}
                                                        data-inbox-rule={rule.key}
                                                        disabled={driveDisabled}
                                                        onClick={() =>
                                                            void patchDrive(
                                                                drive,
                                                                { [rule.key]: !rule.enabled },
                                                                t('Import rules updated.', 'قوانین واردسازی ذخیره شد.'),
                                                            )
                                                        }
                                                    >
                                                        {rule.label}
                                                    </Button>
                                                ))}
                                            </div>
                                        </div>

                                        <div className="space-y-1.5">
                                            <p className="font-medium text-muted-foreground">
                                                {t('Library projections', 'افزودن خودکار به کتابخانه‌ها')}
                                            </p>
                                            <div className="flex flex-wrap gap-1.5">
                                                <Button
                                                    type="button"
                                                    size="sm"
                                                    variant={drive.inbox_project_music ? 'secondary' : 'outline'}
                                                    aria-pressed={drive.inbox_project_music}
                                                    data-inbox-rule="inbox_project_music"
                                                    disabled={driveDisabled}
                                                    onClick={() =>
                                                        void patchDrive(
                                                            drive,
                                                            { inbox_project_music: !drive.inbox_project_music },
                                                            t('Import rules updated.', 'قوانین واردسازی ذخیره شد.'),
                                                        )
                                                    }
                                                >
                                                    {t('Add audio to Music', 'افزودن صوت به موسیقی')}
                                                </Button>
                                                <Button
                                                    type="button"
                                                    size="sm"
                                                    variant={drive.inbox_project_gallery ? 'secondary' : 'outline'}
                                                    aria-pressed={drive.inbox_project_gallery}
                                                    data-inbox-rule="inbox_project_gallery"
                                                    disabled={driveDisabled}
                                                    onClick={() =>
                                                        void patchDrive(
                                                            drive,
                                                            { inbox_project_gallery: !drive.inbox_project_gallery },
                                                            t('Import rules updated.', 'قوانین واردسازی ذخیره شد.'),
                                                        )
                                                    }
                                                >
                                                    {t('Show photos & videos in Gallery', 'نمایش در گالری')}
                                                </Button>
                                            </div>
                                        </div>

                                        <div className="space-y-1.5">
                                            <p className="font-medium text-muted-foreground">
                                                {t('Duplicate files', 'مدیریت فایل‌های تکراری')}
                                            </p>
                                            <div className="flex flex-wrap gap-1.5">
                                                <Button
                                                    type="button"
                                                    size="sm"
                                                    variant={
                                                        drive.inbox_duplicate_policy === 'skip'
                                                            ? 'secondary'
                                                            : 'outline'
                                                    }
                                                    aria-pressed={drive.inbox_duplicate_policy === 'skip'}
                                                    data-inbox-duplicate-policy="skip"
                                                    disabled={driveDisabled}
                                                    onClick={() =>
                                                        void patchDrive(
                                                            drive,
                                                            { inbox_duplicate_policy: 'skip' },
                                                            t('Import rules updated.', 'قوانین واردسازی ذخیره شد.'),
                                                        )
                                                    }
                                                >
                                                    {t('Skip duplicates', 'رد کردن تکراری')}
                                                </Button>
                                                <Button
                                                    type="button"
                                                    size="sm"
                                                    variant={
                                                        drive.inbox_duplicate_policy === 'keep_both'
                                                            ? 'secondary'
                                                            : 'outline'
                                                    }
                                                    aria-pressed={drive.inbox_duplicate_policy === 'keep_both'}
                                                    data-inbox-duplicate-policy="keep_both"
                                                    disabled={driveDisabled}
                                                    onClick={() =>
                                                        void patchDrive(
                                                            drive,
                                                            { inbox_duplicate_policy: 'keep_both' },
                                                            t('Import rules updated.', 'قوانین واردسازی ذخیره شد.'),
                                                        )
                                                    }
                                                >
                                                    {t('Keep both', 'نگهداری هر دو')}
                                                </Button>
                                            </div>
                                        </div>
                                    </div>
                                )}
                            </li>
                        );
                    })}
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
                                    <div className="flex flex-wrap items-center gap-1.5">
                                        <span className="truncate font-medium">
                                            <bdi>{receipt.filename}</bdi>
                                        </span>
                                        <Badge variant="outline">{mediaKindLabel(receipt.media_kind)}</Badge>
                                        <Badge variant={stateVariant(receipt.state)}>{stateLabel(receipt.state)}</Badge>
                                        {receipt.music_track_id && (
                                            <Badge variant="secondary">{t('Music', 'موسیقی')}</Badge>
                                        )}
                                        {receipt.gallery_projected && (
                                            <Badge variant="secondary">{t('Gallery', 'گالری')}</Badge>
                                        )}
                                    </div>
                                    <div className="text-muted-foreground">
                                        <bdi dir="ltr">{formatBytes(receipt.size_bytes)}</bdi> ·{' '}
                                        {t(`Msg #${receipt.message_id}`, `پیام #${receipt.message_id}`)}
                                        {receipt.file_id
                                            ? ` · ${t(`File #${receipt.file_id}`, `فایل #${receipt.file_id}`)}`
                                            : ''}
                                        {receipt.state === 'skipped_duplicate' && receipt.duplicate_of_file_id
                                            ? ` · ${t(
                                                  `Existing file #${receipt.duplicate_of_file_id}`,
                                                  `فایل موجود #${receipt.duplicate_of_file_id}`,
                                              )}`
                                            : ''}
                                        {receipt.state === 'source_missing'
                                            ? ` · ${t(
                                                  'Original Telegram message is no longer available.',
                                                  'پیام اصلی در تلگرام دیگر در دسترس نیست.',
                                              )}`
                                            : ''}
                                    </div>
                                </div>
                                {canRetry(receipt.state) && (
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
