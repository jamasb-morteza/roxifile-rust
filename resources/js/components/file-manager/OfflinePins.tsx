import { Link } from '@inertiajs/react';
import { Download, Eye, HardDriveDownload, RefreshCw, ShieldCheck, Trash2 } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { Button } from '@/components/ui/button';
import { ChoiceCard, ChoiceCardGroup } from '@/components/ui/choice-card';
import { Progress } from '@/components/ui/progress';
import { type FileEntry, type Locale } from '../../lib/catalog-ui';
import {
    OFFLINE_PINS_CHANGED_EVENT,
    OWNER_BUDGET,
    formatOfflineError,
    listOfflineFiles,
    pinFileForOffline,
    readVerifiedOfflineFile,
    removeOfflineFile,
    type OfflineFileView,
} from '../../lib/offline-files';
import { OFFLINE_OWNER_EVENT, OFFLINE_OWNER_KEY, identity, type PinIdentity } from '../../lib/offline-pins';
import {
    loadBrowserOfflinePreferences,
    saveBrowserOfflinePreferences,
    type OfflineCatalogRecord,
} from '../../lib/offline-storage-arch';
import { OfflineFilePreviewModal } from './OfflineFilePreviewModal';

function formatMb(bytes: number, locale: Locale): string {
    const value = (bytes / 1048576).toFixed(bytes >= 10 * 1048576 ? 0 : 1);
    return locale === 'fa' ? `${value} مگابایت` : `${value} MB`;
}

export default function OfflinePins({
    owner,
    file,
    locale,
    onBusy,
    onClose,
}: {
    owner: string;
    file: FileEntry;
    locale: Locale;
    onBusy: (v: boolean) => void;
    onClose: () => void;
}) {
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const [versions, setVersions] = useState<OfflineFileView[] | null>(null);
    const [usedBytes, setUsedBytes] = useState(0);
    const [budgetBytes, setBudgetBytes] = useState(OWNER_BUDGET);
    const [busyAction, setBusyAction] = useState<string | null>(null);
    const [notice, setNotice] = useState('');
    const [error, setError] = useState(false);
    const [progress, setProgress] = useState<{ phase: string; bytes: number; size: number } | null>(null);
    const [trustChosen, setTrustChosen] = useState(() => loadBrowserOfflinePreferences().deviceTrustChosen);
    const [retention, setRetention] = useState<'keep' | 'clear'>(() => loadBrowserOfflinePreferences().logoutRetention);
    const [previewRecord, setPreviewRecord] = useState<OfflineCatalogRecord | null>(null);
    const active = useRef<AbortController | null>(null);
    const live = useRef(true);

    let p: PinIdentity | null = null;
    try {
        p = identity(file);
    } catch {
        /* unsupported size or identity */
    }

    const reload = async (signal: AbortSignal) => {
        const result = await listOfflineFiles(owner, signal);
        if (!live.current || signal.aborted) return;
        setVersions(result.files.filter((item) => item.fileId === file.id));
        setUsedBytes(result.usedBytes);
        setBudgetBytes(result.budgetBytes);
    };

    useEffect(() => {
        live.current = true;
        const c = new AbortController();
        const invalidate = () => {
            try {
                if (localStorage.getItem(OFFLINE_OWNER_KEY) === owner) return;
            } catch {
                /* fail closed */
            }
            c.abort();
            active.current?.abort();
            setVersions(null);
            setNotice(t('Account scope changed.', 'حساب کاربری تغییر کرده است.'));
            setError(true);
        };
        const onChanged = () => {
            void reload(c.signal).catch(() => {});
        };
        window.addEventListener('storage', invalidate);
        window.addEventListener(OFFLINE_OWNER_EVENT, invalidate);
        window.addEventListener(OFFLINE_PINS_CHANGED_EVENT, onChanged);
        if (p) {
            void reload(c.signal).catch((err: unknown) => {
                if (!c.signal.aborted) {
                    setNotice(formatOfflineError(err, locale));
                    setError(true);
                }
            });
        }
        return () => {
            live.current = false;
            c.abort();
            active.current?.abort();
            window.removeEventListener('storage', invalidate);
            window.removeEventListener(OFFLINE_OWNER_EVENT, invalidate);
            window.removeEventListener(OFFLINE_PINS_CHANGED_EVENT, onChanged);
        };
        // This modal is mounted for a single immutable file snapshot.
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [owner, file.id, file.current_version, file.sha256, file.size_bytes]);

    const currentCopy = versions?.find((v) => p && v.version === p.version && v.sha256 === p.digest);
    const olderCopies = versions?.filter((v) => p && (v.version !== p.version || v.sha256 !== p.digest)) ?? [];
    const busy = busyAction !== null;

    async function run(actionKey: string, task: (signal: AbortSignal) => Promise<void>) {
        if (active.current) return;
        const c = new AbortController();
        active.current = c;
        setBusyAction(actionKey);
        onBusy(true);
        setError(false);
        setNotice('');
        setProgress(null);
        try {
            await task(c.signal);
            await reload(c.signal);
        } catch (err) {
            if (live.current) {
                setError(true);
                setNotice(c.signal.aborted ? t('Cancelled.', 'لغو شد.') : formatOfflineError(err, locale));
            }
        } finally {
            active.current = null;
            if (live.current) {
                setBusyAction(null);
                onBusy(false);
                setProgress(null);
            }
        }
    }

    function saveDeviceTrust(nextRetention: 'keep' | 'clear') {
        const saved = saveBrowserOfflinePreferences({
            logoutRetention: nextRetention,
            deviceTrustChosen: true,
        });
        setRetention(saved.logoutRetention);
        setTrustChosen(true);
    }

    function saveLocal(record: OfflineFileView) {
        void run(`export:${record.version}`, async (signal) => {
            const { downloadBlob } = await readVerifiedOfflineFile(owner, record, signal, (bytes) =>
                setProgress({ phase: t('Verifying', 'بررسی سلامت'), bytes, size: record.size }),
            );
            signal.throwIfAborted();
            const url = URL.createObjectURL(downloadBlob);
            const a = document.createElement('a');
            a.href = url;
            const safeName = Array.from(file.name, (c) =>
                c === '/' || c === '\\' || c.charCodeAt(0) < 32 ? '_' : c,
            ).join('');
            a.download = `offline-v${record.version}-${safeName}`;
            a.click();
            setTimeout(() => URL.revokeObjectURL(url), 30_000);
            setNotice(
                t('Verified local copy sent to browser download.', 'نسخه محلی تأییدشده به دانلود مرورگر ارسال شد.'),
            );
        });
    }

    return (
        <div className="space-y-4">
            <p className="text-xs leading-6 text-muted-foreground">
                {t(
                    'Save this file on this device so you can open it anytime — even without internet.',
                    'این فایل را روی همین دستگاه ذخیره کنید تا هر زمان — حتی بدون اینترنت — بتوانید آن را باز کنید.',
                )}
            </p>

            {!trustChosen && (
                <div className="space-y-2 rounded-xl border border-border/75 bg-muted/20 p-3">
                    <p className="text-xs font-medium text-foreground">
                        {t('Is this your personal device?', 'آیا این دستگاه شخصی شماست؟')}
                    </p>
                    <ChoiceCardGroup label={t('Device trust', 'نوع دستگاه')} columns={2}>
                        <ChoiceCard
                            selected={retention === 'keep'}
                            onSelect={() => saveDeviceTrust('keep')}
                            title={t('Personal device', 'دستگاه شخصی')}
                            description={t('Keep offline files after sign-out', 'نگه‌داری فایل‌ها پس از خروج')}
                            icon={ShieldCheck}
                            tone="emerald"
                            className="p-2.5"
                        />
                        <ChoiceCard
                            selected={retention === 'clear'}
                            onSelect={() => saveDeviceTrust('clear')}
                            title={t('Shared device', 'دستگاه مشترک')}
                            description={t('Clear offline files on sign-out', 'پاک‌سازی خودکار هنگام خروج')}
                            icon={Trash2}
                            tone="rose"
                            className="p-2.5"
                        />
                    </ChoiceCardGroup>
                </div>
            )}

            {!p && (
                <p
                    role="alert"
                    className="rounded-xl border border-destructive/40 bg-destructive/10 px-3 py-2 text-xs text-danger-text"
                >
                    {t(
                        'Offline saving supports verified files up to 64 MB.',
                        'ذخیره آفلاین برای فایل‌های تأییدشده تا ۶۴ مگابایت پشتیبانی می‌شود.',
                    )}
                </p>
            )}

            {notice && (
                <p
                    role={error ? 'alert' : 'status'}
                    className={
                        'rounded-xl border px-3 py-2 text-xs ' +
                        (error
                            ? 'border-destructive/40 bg-destructive/10 text-danger-text'
                            : 'border-emerald-500/35 bg-emerald-500/10 text-emerald-800 dark:text-emerald-200')
                    }
                >
                    {notice}
                </p>
            )}

            {versions !== null && (
                <div className="space-y-1.5 rounded-xl border border-border/75 bg-muted/15 px-3 py-2.5 text-xs">
                    <div className="flex flex-wrap items-center justify-between gap-2">
                        <span className="text-muted-foreground">
                            {t('Saved on this device', 'فضای آفلاین استفاده‌شده')}
                        </span>
                        <span dir="ltr" className="font-medium tabular-nums">
                            {formatMb(usedBytes, locale)} / {formatMb(budgetBytes, locale)}
                        </span>
                    </div>
                    <Progress
                        value={Math.min(100, Math.round((usedBytes / Math.max(1, budgetBytes)) * 100))}
                        max={100}
                    />
                </div>
            )}

            {p && !currentCopy && olderCopies.length > 0 && (
                <div
                    role="status"
                    data-offline-update-available="true"
                    className="rounded-xl border border-amber-500/35 bg-amber-500/10 px-3 py-2 text-xs text-amber-800 dark:text-amber-200"
                >
                    {t(
                        'A newer version of this file is available. Update your offline copy to replace the older saved version.',
                        'نسخهٔ جدیدتری از این فایل موجود است. برای جایگزینی نسخهٔ قبلی، نسخهٔ آفلاین را به‌روزرسانی کنید.',
                    )}
                </div>
            )}

            {p && (
                <p className="text-xs text-muted-foreground">
                    {t('Current version', 'نسخه جاری')}: <bdi>{p.version}</bdi> ·{' '}
                    {versions === null
                        ? t('Checking…', 'در حال بررسی…')
                        : currentCopy
                          ? currentCopy.status === 'present'
                              ? t(
                                    'Local copy present — ready to open offline',
                                    'نسخه محلی موجود است — آمادهٔ باز شدن بدون اینترنت',
                                )
                              : t('Incomplete copy — remove and retry', 'نسخه ناقص است — حذف کنید و دوباره ذخیره کنید')
                          : t('Not pinned', 'هنوز ذخیره نشده')}
                </p>
            )}

            {progress && (
                <div className="space-y-1.5">
                    <div className="flex items-center justify-between text-xs text-muted-foreground">
                        <span>{progress.phase}</span>
                        <span className="tabular-nums">
                            {progress.size > 0 ? Math.min(100, Math.floor((progress.bytes / progress.size) * 100)) : 0}%
                        </span>
                    </div>
                    <Progress
                        max={Math.max(1, progress.size)}
                        value={Math.min(Math.max(0, progress.bytes), Math.max(1, progress.size))}
                    />
                </div>
            )}

            {p && (
                <div className="flex flex-wrap items-center gap-2">
                    <Button
                        type="button"
                        size="sm"
                        loading={busyAction === 'pin'}
                        disabled={busy || versions === null || Boolean(currentCopy)}
                        onClick={() => {
                            if (!trustChosen) saveDeviceTrust(retention);
                            const previous = olderCopies;
                            void run('pin', async (signal) => {
                                await pinFileForOffline(owner, file, signal, (phase, bytes) =>
                                    setProgress({
                                        phase:
                                            phase === 'prepare'
                                                ? t('Preparing file…', 'در حال آماده‌سازی فایل…')
                                                : phase === 'download'
                                                  ? t('Saving to device…', 'در حال ذخیره روی دستگاه…')
                                                  : t('Checking file…', 'در حال بررسی سلامت…'),
                                        bytes,
                                        size: p.size,
                                    }),
                                );
                                if (previous.length > 0) {
                                    for (const old of previous) {
                                        await removeOfflineFile(owner, old, signal).catch(() => {});
                                    }
                                    setNotice(
                                        t(
                                            'Updated offline copy and replaced older version.',
                                            'نسخهٔ آفلاین به‌روزرسانی شد و نسخهٔ قدیمی جایگزین گردید.',
                                        ),
                                    );
                                } else {
                                    setNotice(t('Pinned and verified.', 'با موفقیت ذخیره و تأیید شد.'));
                                }
                            });
                        }}
                    >
                        <HardDriveDownload className="size-3.5" aria-hidden="true" />
                        {!currentCopy && olderCopies.length > 0
                            ? t('Update offline copy', 'به‌روزرسانی نسخه آفلاین')
                            : t('Pin offline', 'ذخیره برای آفلاین')}
                    </Button>
                    <Button
                        type="button"
                        size="sm"
                        variant="outline"
                        loading={busyAction === 'refresh'}
                        disabled={busy}
                        onClick={() => void run('refresh', async () => {})}
                    >
                        <RefreshCw className="size-3.5" aria-hidden="true" />
                        {t('Refresh', 'تازه‌سازی')}
                    </Button>
                </div>
            )}

            {versions?.map((v) => (
                <div
                    key={`${v.driver}:${v.storedPath}`}
                    className="space-y-2 rounded-xl border border-border/75 bg-card p-3 text-xs"
                >
                    <div className="flex flex-wrap items-center justify-between gap-2">
                        <span className="font-medium text-foreground">
                            {t('Version', 'نسخه')} <bdi>{v.version}</bdi> ·{' '}
                            <bdi dir="ltr">{formatMb(v.size, locale)}</bdi>
                        </span>
                        {v.status !== 'present' && (
                            <span className="rounded-full bg-destructive/15 px-2 py-0.5 text-[11px] font-medium text-danger-text">
                                {t('Incomplete', 'ناقص')}
                            </span>
                        )}
                    </div>
                    <div className="flex flex-wrap gap-2">
                        <Button
                            type="button"
                            size="sm"
                            disabled={busy || v.status !== 'present'}
                            onClick={() => setPreviewRecord(v)}
                        >
                            <Eye className="size-3.5" aria-hidden="true" />
                            {t('Preview offline', 'پیش‌نمایش آفلاین')}
                        </Button>
                        <Button
                            type="button"
                            size="sm"
                            variant="outline"
                            loading={busyAction === `export:${v.version}`}
                            disabled={busy || v.status !== 'present'}
                            onClick={() => saveLocal(v)}
                        >
                            <Download className="size-3.5" aria-hidden="true" />
                            {t('Download local copy', 'دریافت نسخه محلی')}
                        </Button>
                        <Button
                            type="button"
                            size="sm"
                            variant="ghost"
                            loading={busyAction === `unpin:${v.version}`}
                            disabled={busy}
                            onClick={() =>
                                void run(`unpin:${v.version}`, async (signal) => {
                                    await removeOfflineFile(owner, v, signal);
                                    setNotice(t('Removed from this device.', 'از روی این دستگاه حذف شد.'));
                                })
                            }
                        >
                            <Trash2 className="size-3.5" aria-hidden="true" />
                            {t('Unpin', 'حذف از آفلاین')}
                        </Button>
                    </div>
                </div>
            ))}

            <div className="flex flex-wrap items-center justify-between gap-2 border-t border-border/60 pt-3">
                <Link
                    href="/offline"
                    onClick={onClose}
                    className="text-xs font-medium text-primary underline-offset-4 hover:underline"
                >
                    {t('Manage all offline files', 'مدیریت همهٔ فایل‌های آفلاین')}
                </Link>
                <div className="flex gap-2">
                    {busy && (
                        <Button type="button" size="sm" variant="outline" onClick={() => active.current?.abort()}>
                            {t('Cancel', 'لغو')}
                        </Button>
                    )}
                    <Button type="button" size="sm" variant="outline" disabled={busy} onClick={onClose}>
                        {t('Close', 'بستن')}
                    </Button>
                </div>
            </div>

            <OfflineFilePreviewModal
                open={previewRecord !== null}
                onOpenChange={(next) => {
                    if (!next) setPreviewRecord(null);
                }}
                owner={owner}
                record={previewRecord}
                locale={locale}
            />
        </div>
    );
}
