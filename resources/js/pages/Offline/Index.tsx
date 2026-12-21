import { Head, Link } from '@inertiajs/react';
import { Download, Eye, HardDriveDownload, Search, Settings, ShieldCheck, Trash2, WifiOff } from 'lucide-react';
import { useCallback, useEffect, useMemo, useState } from 'react';
import { toast } from '@ui-sdk/react/toast';
import CatalogIcon from '@/components/file-manager/CatalogIcon';
import { OfflineFilePreviewModal } from '@/components/file-manager/OfflineFilePreviewModal';
import { Button } from '@/components/ui/button';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import { IconBadge } from '@/components/ui/icon-badge';
import { Input } from '@/components/ui/input';
import { Progress } from '@/components/ui/progress';
import { Spinner } from '@/components/ui/spinner';
import {
    OFFLINE_PINS_CHANGED_EVENT,
    OWNER_BUDGET,
    activateOfflineOwnerUnified,
    clearAllOfflineFiles,
    formatOfflineError,
    friendlyDriverLabel,
    isOfflineSupported,
    listOfflineFiles,
    readVerifiedOfflineFile,
    reconcileAndCleanOfflineStorage,
    removeOfflineFile,
    type OfflineFileView,
} from '@/lib/offline-files';
import { OFFLINE_OWNER_EVENT, OFFLINE_OWNER_KEY } from '@/lib/offline-pins';
import type { OfflineDriverId } from '@/lib/offline-storage-arch';
import { useLocale } from '@/lib/ui-preferences';

function formatMb(bytes: number, locale: 'en' | 'fa'): string {
    const value = (bytes / 1048576).toFixed(bytes >= 10 * 1048576 ? 0 : 1);
    return locale === 'fa' ? `${value} مگابایت` : `${value} MB`;
}

export default function OfflineIndex({
    offline_owner,
    offline_shell = false,
}: {
    offline_owner?: string;
    offline_shell?: boolean;
}) {
    const locale = useLocale();
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);

    const [activeOwner, setActiveOwner] = useState<string | null>(() => {
        if (offline_owner) return offline_owner;
        if (typeof localStorage === 'undefined') return null;
        try {
            return localStorage.getItem(OFFLINE_OWNER_KEY);
        } catch {
            return null;
        }
    });

    const [files, setFiles] = useState<OfflineFileView[]>([]);
    const [usedBytes, setUsedBytes] = useState(0);
    const [budgetBytes, setBudgetBytes] = useState(OWNER_BUDGET);
    const [activeDriver, setActiveDriver] = useState<OfflineDriverId | null>(null);
    const [loading, setLoading] = useState(true);
    const [error, setError] = useState('');
    const [query, setQuery] = useState('');
    const [busyKey, setBusyKey] = useState<string | null>(null);
    const [clearOpen, setClearOpen] = useState(false);
    const [previewRecord, setPreviewRecord] = useState<OfflineFileView | null>(null);
    const supported = isOfflineSupported();

    const load = useCallback(
        async (signal?: AbortSignal) => {
            if (!activeOwner || !supported) {
                setFiles([]);
                setUsedBytes(0);
                setLoading(false);
                return;
            }
            const reqSignal = signal ?? new AbortController().signal;
            setLoading(true);
            setError('');
            try {
                if (
                    offline_owner &&
                    !offline_shell &&
                    (typeof navigator === 'undefined' || navigator.onLine !== false)
                ) {
                    const activated = await activateOfflineOwnerUnified(offline_owner, reqSignal);
                    if (!activated) {
                        if (!reqSignal.aborted) {
                            setFiles([]);
                            setUsedBytes(0);
                        }
                        return;
                    }
                }
                const res = await listOfflineFiles(activeOwner, reqSignal);
                if (!reqSignal.aborted) {
                    setFiles(res.files);
                    setUsedBytes(res.usedBytes);
                    setBudgetBytes(res.budgetBytes);
                    setActiveDriver(res.activeDriver);
                }
            } catch (err) {
                if (!reqSignal.aborted) {
                    setError(formatOfflineError(err, locale));
                }
            } finally {
                if (!reqSignal.aborted) setLoading(false);
            }
        },
        [activeOwner, offline_owner, offline_shell, supported, locale],
    );

    useEffect(() => {
        const controller = new AbortController();
        void load(controller.signal);

        const onChanged = () => void load();
        const onOwnerChange = () => {
            try {
                const stored = localStorage.getItem(OFFLINE_OWNER_KEY);
                setActiveOwner(offline_owner ? (stored === offline_owner ? offline_owner : null) : stored);
            } catch {
                setActiveOwner(null);
            }
        };
        window.addEventListener(OFFLINE_PINS_CHANGED_EVENT, onChanged);
        window.addEventListener(OFFLINE_OWNER_EVENT, onOwnerChange);
        window.addEventListener('storage', onOwnerChange);
        return () => {
            controller.abort();
            window.removeEventListener(OFFLINE_PINS_CHANGED_EVENT, onChanged);
            window.removeEventListener(OFFLINE_OWNER_EVENT, onOwnerChange);
            window.removeEventListener('storage', onOwnerChange);
        };
    }, [load, offline_owner]);

    const filtered = useMemo(() => {
        const q = query.trim().toLowerCase();
        if (!q) return files;
        return files.filter((item) => item.name.toLowerCase().includes(q) || item.fileId.includes(q));
    }, [files, query]);

    async function handleExport(item: OfflineFileView) {
        if (!activeOwner || busyKey) return;
        setBusyKey(`export:${item.driver}:${item.storedPath}`);
        try {
            const { downloadBlob } = await readVerifiedOfflineFile(activeOwner, item, new AbortController().signal);
            const url = URL.createObjectURL(downloadBlob);
            const anchor = document.createElement('a');
            anchor.href = url;
            const safeName = Array.from(item.name, (c) =>
                c === '/' || c === '\\' || c.charCodeAt(0) < 32 ? '_' : c,
            ).join('');
            anchor.download = `offline-v${item.version}-${safeName}`;
            anchor.click();
            setTimeout(() => URL.revokeObjectURL(url), 30_000);
            toast.success(t('Copy ready in downloads.', 'نسخه تأییدشده آمادهٔ ذخیره در سیستم شد.'));
        } catch (err) {
            toast.error(formatOfflineError(err, locale));
        } finally {
            setBusyKey(null);
        }
    }

    async function handleRemove(item: OfflineFileView) {
        if (!activeOwner || busyKey) return;
        setBusyKey(`remove:${item.driver}:${item.storedPath}`);
        try {
            await removeOfflineFile(activeOwner, item, new AbortController().signal);
            toast.success(t('Removed from this device.', 'فایل از روی این دستگاه حذف شد.'));
        } catch (err) {
            toast.error(formatOfflineError(err, locale));
        } finally {
            setBusyKey(null);
        }
    }

    async function handleCheckHealth() {
        if (!activeOwner || busyKey) return;
        setBusyKey('health');
        try {
            const res = await reconcileAndCleanOfflineStorage(activeOwner, new AbortController().signal);
            const cleaned = res.removedMissing + res.removedCorrupt + res.removedOrphans;
            toast.success(
                cleaned > 0
                    ? t(
                          `Checked ${res.verified} file(s); cleaned ${cleaned} damaged or leftover item(s).`,
                          `${res.verified} فایل سالم بررسی شد و ${cleaned} مورد ناقص یا اضافه پاک‌سازی شد.`,
                      )
                    : t(
                          `All ${res.verified} saved file(s) are healthy.`,
                          `همهٔ ${res.verified} فایل ذخیره‌شده سالم هستند.`,
                      ),
            );
        } catch (err) {
            toast.error(formatOfflineError(err, locale));
        } finally {
            setBusyKey(null);
        }
    }

    async function handleClearAll() {
        if (!activeOwner || busyKey) return;
        setBusyKey('clear');
        try {
            await clearAllOfflineFiles(activeOwner, new AbortController().signal);
            setClearOpen(false);
            toast.success(t('All offline files cleared from this device.', 'همهٔ فایل‌های آفلاین این دستگاه پاک شدند.'));
        } catch (err) {
            toast.error(formatOfflineError(err, locale));
        } finally {
            setBusyKey(null);
        }
    }

    const usedPercent = Math.min(100, Math.round((usedBytes / Math.max(1, budgetBytes)) * 100));

    return (
        <main dir={locale === 'fa' ? 'rtl' : 'ltr'} lang={locale} className="min-h-full">
            <Head title={t('Offline files — RoxiFile', 'فایل‌های آفلاین — RoxiFile')} />
            <div className="workspace-frame workspace-page gap-4">
                <header className="flex flex-col gap-3 rounded-2xl border border-border/75 bg-card p-4 shadow-2xs sm:flex-row sm:items-center sm:justify-between">
                    <div className="flex min-w-0 items-start gap-3">
                        <IconBadge icon={HardDriveDownload} tone="emerald" size="md" />
                        <div className="min-w-0 space-y-0.5">
                            <h1 className="page-title">{t('Offline files', 'فایل‌های آفلاین')}</h1>
                            <p className="text-xs leading-6 text-muted-foreground">
                                {t(
                                    'Files saved on this device — ready to open anytime, even without internet.',
                                    'فایل‌هایی که روی این دستگاه ذخیره کرده‌اید؛ هر زمان حتی بدون اینترنت در دسترس هستند.',
                                )}
                            </p>
                        </div>
                    </div>
                    <div className="flex flex-wrap items-center gap-2">
                        <Button
                            type="button"
                            size="sm"
                            variant="outline"
                            loading={busyKey === 'health'}
                            disabled={!activeOwner || !supported || files.length === 0 || busyKey !== null}
                            onClick={() => void handleCheckHealth()}
                        >
                            <ShieldCheck className="size-3.5" aria-hidden="true" />
                            {t('Check health', 'بررسی سلامت')}
                        </Button>
                        <Button
                            type="button"
                            size="sm"
                            variant="outline"
                            disabled={!activeOwner || !supported || files.length === 0 || busyKey !== null}
                            onClick={() => setClearOpen(true)}
                        >
                            <Trash2 className="size-3.5" aria-hidden="true" />
                            {t('Clear all', 'پاک کردن همه')}
                        </Button>
                        {!offline_shell && (
                            <Link
                                href="/account?section=advanced"
                                className="inline-flex h-8 items-center gap-1.5 rounded-md border border-input bg-background px-3 text-xs font-medium shadow-xs hover:bg-accent"
                            >
                                <Settings className="size-3.5" aria-hidden="true" />
                                {t('Settings', 'تنظیمات')}
                            </Link>
                        )}
                    </div>
                </header>

                <section className="space-y-2 rounded-2xl border border-border/75 bg-card p-4 shadow-2xs">
                    <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
                        <span className="font-medium text-foreground">
                            {friendlyDriverLabel(activeDriver, locale)} · {files.length}{' '}
                            {t('saved file(s)', 'فایل ذخیره‌شده')}
                        </span>
                        <span dir="ltr" className="font-semibold tabular-nums text-foreground">
                            {formatMb(usedBytes, locale)} / {formatMb(budgetBytes, locale)}
                        </span>
                    </div>
                    <Progress value={usedPercent} max={100} className="h-2" />
                </section>

                {!supported ? (
                    <div className="flex flex-col items-center justify-center gap-2 rounded-2xl border border-border/75 bg-card p-8 text-center">
                        <IconBadge icon={WifiOff} tone="amber" size="md" />
                        <p className="text-sm font-semibold text-foreground">
                            {t(
                                'Offline saving is unavailable in this browser',
                                'ذخیره آفلاین در این مرورگر پشتیبانی نمی‌شود',
                            )}
                        </p>
                        <p className="max-w-md text-xs leading-6 text-muted-foreground">
                            {t(
                                'Use a modern browser over HTTPS to keep files available without internet.',
                                'برای نگه‌داری فایل‌ها روی دستگاه و دسترسی بدون اینترنت، از مرورگر جدید روی HTTPS استفاده کنید.',
                            )}
                        </p>
                    </div>
                ) : !activeOwner ? (
                    <div className="flex flex-col items-center justify-center gap-3 rounded-2xl border border-border/75 bg-card p-8 text-center">
                        <IconBadge icon={HardDriveDownload} tone="sky" size="md" />
                        <p className="text-sm font-semibold text-foreground">
                            {t(
                                'Sign in while online to view your offline files',
                                'برای دیدن فایل‌های آفلاین ابتدا آنلاین وارد شوید',
                            )}
                        </p>
                        <p className="max-w-md text-xs leading-6 text-muted-foreground">
                            {t(
                                'Your device needs an active account marker to verify which saved copies belong to you.',
                                'برای حفظ امنیت، نمایش فایل‌های ذخیره‌شده نیازمند تأیید حساب فعال روی این دستگاه است.',
                            )}
                        </p>
                        <a
                            href="/login"
                            className="inline-flex h-8 items-center rounded-md bg-primary px-4 text-xs font-medium text-primary-foreground shadow-xs hover:bg-primary/90"
                        >
                            {t('Go to Sign in', 'رفتن به صفحه ورود')}
                        </a>
                    </div>
                ) : loading ? (
                    <div className="flex items-center justify-center gap-2 rounded-2xl border border-border/75 bg-card p-8 text-xs text-muted-foreground">
                        <Spinner className="size-4 text-primary" aria-hidden="true" />
                        <span>{t('Loading offline files…', 'در حال خواندن فایل‌های آفلاین…')}</span>
                    </div>
                ) : error ? (
                    <div
                        role="alert"
                        className="rounded-2xl border border-destructive/40 bg-destructive/10 p-4 text-xs text-danger-text"
                    >
                        {error}
                    </div>
                ) : files.length === 0 ? (
                    <div className="flex flex-col items-center justify-center gap-3 rounded-2xl border border-border/75 bg-card p-8 text-center">
                        <IconBadge icon={HardDriveDownload} tone="emerald" size="md" />
                        <p className="text-sm font-semibold text-foreground">
                            {t('No files saved offline yet', 'هنوز هیچ فایلی برای استفاده آفلاین ذخیره نشده است')}
                        </p>
                        <p className="max-w-md text-xs leading-6 text-muted-foreground">
                            {t(
                                'Open any file in My files, click Offline copies, and press Pin offline once to keep it ready here.',
                                'در «فایل‌های من» روی هر فایلی گزینهٔ «نسخه‌های آفلاین» را بزنید تا همیشه همین‌جا بدون اینترنت آماده باشد.',
                            )}
                        </p>
                        {!offline_shell && (
                            <Link
                                href="/files"
                                className="inline-flex h-8 items-center rounded-md bg-primary px-4 text-xs font-medium text-primary-foreground shadow-xs hover:bg-primary/90"
                            >
                                {t('Browse My files', 'رفتن به فایل‌های من')}
                            </Link>
                        )}
                    </div>
                ) : (
                    <div className="space-y-3">
                        <div className="relative w-full sm:max-w-xs">
                            <Search
                                className="pointer-events-none absolute start-2.5 top-1/2 size-4 -translate-y-1/2 text-muted-foreground"
                                aria-hidden="true"
                            />
                            <Input
                                type="search"
                                data-offline-search
                                value={query}
                                onChange={(e) => setQuery(e.target.value)}
                                aria-label={t('Search offline files', 'جست‌وجو در فایل‌های آفلاین')}
                                placeholder={t('Search saved files…', 'جست‌وجو بین فایل‌های ذخیره‌شده…')}
                                className="h-9 bg-card ps-8 text-xs"
                            />
                        </div>

                        {filtered.length === 0 ? (
                            <p className="rounded-2xl border border-border/75 bg-card p-6 text-center text-xs text-muted-foreground">
                                {t('No matching offline files found.', 'فایل مطابقی پیدا نشد.')}
                            </p>
                        ) : (
                            <div className="divide-y divide-border/65 rounded-2xl border border-border/75 bg-card shadow-2xs">
                                {filtered.map((item) => {
                                    const rowKey = `${item.driver}:${item.storedPath}`;
                                    return (
                                        <div
                                            key={rowKey}
                                            data-offline-item={`${item.fileId}:${item.version}`}
                                            className="flex flex-col gap-3 p-3.5 sm:flex-row sm:items-center sm:justify-between"
                                        >
                                            <div className="flex min-w-0 items-center gap-3">
                                                <CatalogIcon kind="file" mime={item.mimeType ?? null} />
                                                <div className="min-w-0 space-y-0.5">
                                                    <p className="truncate text-sm font-medium text-foreground">
                                                        {item.name}
                                                    </p>
                                                    <p className="flex flex-wrap items-center gap-2 text-[11px] text-muted-foreground">
                                                        <bdi dir="ltr">{formatMb(item.size, locale)}</bdi>
                                                        <span>·</span>
                                                        <span>
                                                            {t('Version', 'نسخه')} <bdi>{item.version}</bdi>
                                                        </span>
                                                        {item.status !== 'present' && (
                                                            <span className="rounded-full bg-destructive/15 px-2 py-0.5 font-medium text-danger-text">
                                                                {item.status === 'missing'
                                                                    ? t('Missing', 'یافت نشد')
                                                                    : t('Incomplete', 'ناقص')}
                                                            </span>
                                                        )}
                                                    </p>
                                                </div>
                                            </div>
                                            <div className="flex flex-wrap items-center gap-1.5">
                                                <Button
                                                    type="button"
                                                    size="sm"
                                                    disabled={item.status !== 'present' || busyKey !== null}
                                                    onClick={() => setPreviewRecord(item)}
                                                >
                                                    <Eye className="size-3.5" aria-hidden="true" />
                                                    {t('Preview', 'پیش‌نمایش')}
                                                </Button>
                                                <Button
                                                    type="button"
                                                    size="sm"
                                                    variant="outline"
                                                    loading={busyKey === `export:${rowKey}`}
                                                    disabled={item.status !== 'present' || busyKey !== null}
                                                    onClick={() => void handleExport(item)}
                                                >
                                                    <Download className="size-3.5" aria-hidden="true" />
                                                    {t('Save copy', 'ذخیره در سیستم')}
                                                </Button>
                                                <Button
                                                    type="button"
                                                    size="sm"
                                                    variant="ghost"
                                                    loading={busyKey === `remove:${rowKey}`}
                                                    disabled={busyKey !== null}
                                                    onClick={() => void handleRemove(item)}
                                                >
                                                    <Trash2 className="size-3.5" aria-hidden="true" />
                                                    {t('Remove', 'حذف')}
                                                </Button>
                                            </div>
                                        </div>
                                    );
                                })}
                            </div>
                        )}
                    </div>
                )}
            </div>

            {activeOwner && (
                <OfflineFilePreviewModal
                    open={previewRecord !== null}
                    onOpenChange={(next) => {
                        if (!next) setPreviewRecord(null);
                    }}
                    owner={activeOwner}
                    record={previewRecord}
                    locale={locale}
                />
            )}

            <Dialog open={clearOpen} onOpenChange={setClearOpen}>
                <DialogContent dir={locale === 'fa' ? 'rtl' : 'ltr'} lang={locale} className="sm:max-w-md">
                    <DialogHeader className="text-start">
                        <DialogTitle>{t('Clear all offline files?', 'همهٔ فایل‌های آفلاین پاک شوند؟')}</DialogTitle>
                        <DialogDescription>
                            {t(
                                'This removes only the local copies stored on this browser. Your original files in Telegram stay completely safe.',
                                'این کار فقط نسخه‌های محلی ذخیره‌شده روی همین مرورگر را پاک می‌کند. فایل‌های اصلی شما در تلگرام کاملاً امن می‌مانند.',
                            )}
                        </DialogDescription>
                    </DialogHeader>
                    <DialogFooter className="flex-row justify-end gap-2">
                        <Button type="button" variant="outline" size="sm" onClick={() => setClearOpen(false)}>
                            {t('Cancel', 'انصراف')}
                        </Button>
                        <Button
                            type="button"
                            variant="destructive"
                            size="sm"
                            loading={busyKey === 'clear'}
                            onClick={() => void handleClearAll()}
                        >
                            {t('Clear device copies', 'پاک کردن نسخه‌های محلی')}
                        </Button>
                    </DialogFooter>
                </DialogContent>
            </Dialog>
        </main>
    );
}
