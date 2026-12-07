import { useEffect, useState } from 'react';
import { Button } from '@/components/ui/button';
import { Skeleton } from '@/components/ui/skeleton';
import { useLoadingIndicator } from '@/hooks/use-loading-indicator';
import { Badge } from '@/components/ui/badge';
import { RefreshCw, HardDrive } from 'lucide-react';
import { useAccountText } from './AccountFields';
import { json } from '../../lib/catalog-ui';
import { parseStorageUsage, quotaPercent, storageSize } from '../../lib/storage-usage';
import {
    detectBrowserStorageCapabilities,
    type BrowserStorageCapabilities,
    type OfflineDriverId,
} from '../../lib/offline-storage-arch';
import { OWNER_BUDGET, PIN_MAX_BYTES, supported } from '../../lib/offline-pins';
import { setLocale, setTheme, useLocale, useTheme, type Theme } from '../../lib/ui-preferences';

export function StorageUsage() {
    const t = useAccountText();
    const [usage, setUsage] = useState<ReturnType<typeof parseStorageUsage> | null>(null);
    const [error, setError] = useState(false);
    const [loading, setLoading] = useState(true);
    const [revision, setRevision] = useState(0);
    const showLoading = useLoadingIndicator(loading && !usage);
    useEffect(() => {
        const controller = new AbortController();
        setLoading(true);
        setError(false);
        void json<unknown>('/files/quota', { signal: controller.signal, redirect: 'error' })
            .then((raw) => {
                if (!controller.signal.aborted) setUsage(parseStorageUsage(raw));
            })
            .catch(() => {
                if (!controller.signal.aborted) {
                    setUsage(null);
                    setError(true);
                }
            })
            .finally(() => {
                if (!controller.signal.aborted) setLoading(false);
            });
        return () => controller.abort();
    }, [revision]);
    const amount = (n: bigint) => (
        <bdi dir="ltr" title={n.toString() + ' B'}>
            {storageSize(n)}
        </bdi>
    );
    return (
        <div className="space-y-4" aria-busy={loading}>
            <div className="flex flex-wrap items-center justify-between gap-2">
                <p className="text-sm text-muted-foreground">
                    {t('Account storage quota', 'سهمیه فضای ذخیره‌سازی حساب')}
                </p>
                <Button size="sm" variant="outline" disabled={loading} onClick={() => setRevision((v) => v + 1)}>
                    <RefreshCw aria-hidden="true" />
                    {t('Refresh usage', 'تازه‌سازی مصرف')}
                </Button>
            </div>
            {showLoading && (
                <div
                    role="status"
                    className="space-y-4"
                    aria-label={t('Loading storage usage…', 'در حال بارگذاری مصرف…')}
                >
                    <div className="space-y-2.5 rounded-lg border p-3">
                        <div className="flex justify-between gap-4">
                            <Skeleton className="h-3 w-1/4" />
                            <Skeleton className="h-3 w-24" />
                        </div>
                        <Skeleton className="h-2 w-full rounded-full" />
                        <Skeleton className="h-2.5 w-1/3" />
                    </div>
                    <div className="divide-y rounded-lg border">
                        {Array.from({ length: 3 }, (_, i) => (
                            <div key={i} className="flex justify-between gap-6 p-3">
                                <Skeleton className="h-3 w-1/3" />
                                <Skeleton className="h-3 w-16" />
                            </div>
                        ))}
                    </div>
                </div>
            )}
            {error && (
                <p role="alert" className="rounded-md border border-destructive/40 p-3 text-sm text-danger-text">
                    {t(
                        'Storage usage is unavailable. Try refreshing.',
                        'اطلاعات مصرف در دسترس نیست؛ دوباره تازه‌سازی کنید.',
                    )}
                </p>
            )}
            {!showLoading && usage && (
                <div className="content-arrive space-y-4">
                    <div className="space-y-2 rounded-lg border bg-muted/30 p-3">
                        <div className="flex flex-wrap items-center justify-between gap-2 text-sm">
                            <span>{t('Used', 'مصرف‌شده')}</span>
                            <span dir="ltr" className="font-medium tabular-nums">
                                {amount(usage.charged_bytes)} / {amount(usage.limit_bytes)}
                            </span>
                        </div>
                        <progress
                            aria-label={t('Storage quota usage', 'مصرف سهمیه ذخیره‌سازی')}
                            max={100}
                            value={quotaPercent(usage.charged_bytes, usage.limit_bytes)}
                            className="h-2 w-full overflow-hidden rounded-full border-0 bg-muted align-middle"
                        />
                        <div className="flex flex-wrap justify-between gap-2 text-xs text-muted-foreground">
                            <span>
                                {t('Available', 'در دسترس')}: {amount(usage.remaining_bytes)}
                            </span>
                            {usage.charged_bytes > usage.limit_bytes && (
                                <Badge variant="destructive">{t('Over quota', 'بیش از سهمیه')}</Badge>
                            )}
                        </div>
                    </div>
                    <dl className="divide-y rounded-lg border text-sm">
                        {(
                            [
                                [t('Verified storage', 'فضای تأییدشده'), usage.verified_bytes],
                                [t('Reserved for transfers', 'رزروشده برای انتقال'), usage.reserved_bytes],
                                [
                                    t('Awaiting safe retirement', 'در انتظار آزادسازی ایمن'),
                                    usage.retirement_pending_bytes,
                                ],
                            ] as const
                        ).map(([label, n]) => (
                            <div key={label} className="flex flex-wrap justify-between gap-2 p-3">
                                <dt>{label}</dt>
                                <dd className="font-medium">{amount(n)}</dd>
                            </div>
                        ))}
                    </dl>
                    <p className="text-xs text-muted-foreground">
                        {t(
                            'Moving files to trash does not release quota. Pending storage is released only after safe retirement is confirmed.',
                            'انتقال فایل به سطل زباله سهمیه را آزاد نمی‌کند. فضای معوق فقط پس از تأیید آزادسازی ایمن آزاد می‌شود.',
                        )}
                    </p>
                    <details className="rounded-lg border p-3 text-sm">
                        <summary className="cursor-pointer font-medium">
                            {t('Advanced usage details', 'جزئیات پیشرفته مصرف')}
                        </summary>
                        <dl className="mt-3 space-y-2">
                            <div className="flex flex-wrap justify-between gap-2">
                                <dt>
                                    {t(
                                        'Logical file entries (including trash)',
                                        'رکوردهای منطقی فایل (شامل سطل زباله)',
                                    )}
                                </dt>
                                <dd>
                                    <bdi>{usage.logical_file_count.toString()}</bdi>
                                </dd>
                            </div>
                            <div className="flex flex-wrap justify-between gap-2">
                                <dt>{t('Logical file size', 'حجم منطقی فایل‌ها')}</dt>
                                <dd>{amount(usage.logical_file_bytes)}</dd>
                            </div>
                        </dl>
                        <p className="mt-2 text-xs text-muted-foreground">
                            {t(
                                'Logical copies may reference the same stored object, so logical size can differ from charged storage. Quota is not local disk capacity.',
                                'کپی‌های منطقی ممکن است به یک آبجکت مشترک اشاره کنند؛ بنابراین حجم منطقی با مصرف سهمیه متفاوت است. سهمیه به معنای ظرفیت دیسک محلی نیست.',
                            )}
                        </p>
                    </details>
                </div>
            )}
        </div>
    );
}

const BROWSER_PREFS_KEY = 'roxifile.offline-prefs.browser.v1';

export function AdvancedSettings() {
    const t = useAccountText();
    const locale = useLocale();
    const theme = useTheme();
    const [offline, setOffline] = useState<boolean | null>(null);
    const [capabilities, setCapabilities] = useState<BrowserStorageCapabilities | null>(null);
    const [preferredDriver, setPreferredDriver] = useState<OfflineDriverId>('opfs');
    const [logoutRetention, setLogoutRetention] = useState<'keep' | 'clear'>('keep');
    const [estimate, setEstimate] = useState<{ usage: number; quota: number } | null>(null);
    const [loading, setLoading] = useState(true);
    const [revision, setRevision] = useState(0);
    useEffect(() => {
        let cancelled = false;
        const caps = detectBrowserStorageCapabilities();
        setCapabilities(caps);
        setOffline(supported());
        try {
            const raw = localStorage.getItem(BROWSER_PREFS_KEY);
            if (raw) {
                const parsed = JSON.parse(raw) as {
                    preferredDriver?: OfflineDriverId;
                    logoutRetention?: 'keep' | 'clear';
                };
                if (
                    parsed.preferredDriver === 'opfs' ||
                    parsed.preferredDriver === 'indexeddb' ||
                    parsed.preferredDriver === 'local'
                ) {
                    setPreferredDriver(parsed.preferredDriver);
                }
                if (parsed.logoutRetention === 'keep' || parsed.logoutRetention === 'clear') {
                    setLogoutRetention(parsed.logoutRetention);
                }
            } else if (caps.recommendedDriver) {
                setPreferredDriver(caps.recommendedDriver);
            }
        } catch {
            /* localStorage unavailable */
        }
        setEstimate(null);
        setLoading(true);
        void (async () => {
            try {
                const value = await navigator.storage?.estimate?.();
                if (
                    !cancelled &&
                    value &&
                    Number.isSafeInteger(value.usage) &&
                    Number.isSafeInteger(value.quota) &&
                    value.usage! >= 0 &&
                    value.quota! >= 0
                ) {
                    setEstimate({ usage: value.usage!, quota: value.quota! });
                }
            } catch {
                /* browser can deny estimate access */
            } finally {
                if (!cancelled) setLoading(false);
            }
        })();
        return () => {
            cancelled = true;
        };
    }, [revision]);
    function persistOfflinePreference(nextDriver: OfflineDriverId, nextRetention: 'keep' | 'clear') {
        setPreferredDriver(nextDriver);
        setLogoutRetention(nextRetention);
        try {
            localStorage.setItem(
                BROWSER_PREFS_KEY,
                JSON.stringify({ preferredDriver: nextDriver, logoutRetention: nextRetention }),
            );
        } catch {
            /* localStorage unavailable */
        }
    }
    const field =
        'h-9 w-full rounded-md border border-input bg-background px-2 text-sm focus-visible:outline-2 focus-visible:outline-ring';
    return (
        <div className="space-y-5">
            <section className="space-y-3">
                <h3 className="font-medium">{t('Interface preferences', 'تنظیمات رابط کاربری')}</h3>
                <div className="grid gap-3 sm:grid-cols-2">
                    <label className="space-y-1 text-sm">
                        <span>{t('Language', 'زبان')}</span>
                        <select
                            className={field}
                            value={locale}
                            onChange={(e) => setLocale(e.target.value === 'fa' ? 'fa' : 'en')}
                        >
                            <option value="en">English</option>
                            <option value="fa">فارسی</option>
                        </select>
                    </label>
                    <label className="space-y-1 text-sm">
                        <span>{t('Theme', 'تم')}</span>
                        <select className={field} value={theme} onChange={(e) => setTheme(e.target.value as Theme)}>
                            <option value="system">{t('System', 'سیستم')}</option>
                            <option value="light">{t('Light', 'روشن')}</option>
                            <option value="dark">{t('Dark', 'تیره')}</option>
                        </select>
                    </label>
                </div>
                <p className="text-xs text-muted-foreground">
                    {t('Preferences are stored on this browser.', 'تنظیمات در همین مرورگر ذخیره می‌شوند.')}
                </p>
            </section>
            <section className="space-y-3 border-t pt-4">
                <div className="flex flex-wrap items-center justify-between gap-2">
                    <h3 className="flex items-center gap-2 font-medium">
                        <HardDrive className="size-4" aria-hidden="true" />
                        {t('Offline storage on this device', 'فضای آفلاین این دستگاه')}
                    </h3>
                    <Button size="sm" variant="outline" disabled={loading} onClick={() => setRevision((v) => v + 1)}>
                        {t('Refresh estimate', 'تازه‌سازی برآورد')}
                    </Button>
                </div>
                <p className="text-sm">
                    {offline === null
                        ? t('Checking…', 'در حال بررسی…')
                        : offline
                          ? t(
                                'Offline copies supported by this browser.',
                                'نسخه‌های آفلاین در این مرورگر پشتیبانی می‌شوند.',
                            )
                          : t(
                                'Offline copies are not supported here.',
                                'نسخه‌های آفلاین در این مرورگر پشتیبانی نمی‌شوند.',
                            )}
                </p>
                <dl className="divide-y rounded-md border text-sm">
                    <div className="flex flex-wrap justify-between gap-2 p-3">
                        <dt>{t('Maximum per offline file', 'حداکثر هر فایل آفلاین')}</dt>
                        <dd>
                            <bdi>{storageSize(BigInt(PIN_MAX_BYTES))}</bdi>
                        </dd>
                    </div>
                    <div className="flex flex-wrap justify-between gap-2 p-3">
                        <dt>{t('Offline budget per account', 'سقف آفلاین هر حساب')}</dt>
                        <dd>
                            <bdi>{storageSize(BigInt(OWNER_BUDGET))}</bdi>
                        </dd>
                    </div>
                </dl>
                {capabilities && (
                    <div className="space-y-3 rounded-md border p-3 text-sm">
                        <div className="flex flex-wrap items-center justify-between gap-2">
                            <span className="font-medium">
                                {t('Storage capabilities & preferences', 'قابلیت‌ها و تنظیمات فضای آفلاین')}
                            </span>
                            <div className="flex flex-wrap gap-1">
                                {(
                                    [
                                        ['OPFS', capabilities.opfs],
                                        ['IndexedDB', capabilities.indexedDb],
                                        [t('Local folder', 'پوشه محلی'), capabilities.fileSystemAccess],
                                        ['WebCrypto', capabilities.webCrypto],
                                        ['Web Locks', capabilities.webLocks],
                                    ] as const
                                ).map(([label, ok]) => (
                                    <Badge key={label} variant={ok ? 'secondary' : 'outline'}>
                                        {label}
                                    </Badge>
                                ))}
                            </div>
                        </div>
                        <div className="grid gap-3 sm:grid-cols-2">
                            <label className="space-y-1 text-xs">
                                <span className="font-medium text-muted-foreground">
                                    {t('Preferred offline driver', 'درایور ترجیحی آفلاین')}
                                </span>
                                <select
                                    className={field}
                                    aria-label={t('Preferred offline driver', 'درایور ترجیحی آفلاین')}
                                    value={preferredDriver}
                                    onChange={(e) =>
                                        persistOfflinePreference(e.target.value as OfflineDriverId, logoutRetention)
                                    }
                                >
                                    <option value="opfs" disabled={!capabilities.opfs}>
                                        OPFS
                                    </option>
                                    <option value="indexeddb" disabled={!capabilities.indexedDb}>
                                        IndexedDB
                                    </option>
                                    <option value="local" disabled={!capabilities.fileSystemAccess}>
                                        {t('Local folder (File System Access)', 'پوشه محلی')}
                                    </option>
                                </select>
                            </label>
                            <label className="space-y-1 text-xs">
                                <span className="font-medium text-muted-foreground">
                                    {t('Sign-out retention', 'نگهداری پس از خروج')}
                                </span>
                                <select
                                    className={field}
                                    aria-label={t('Sign-out retention', 'نگهداری پس از خروج')}
                                    value={logoutRetention}
                                    onChange={(e) =>
                                        persistOfflinePreference(
                                            preferredDriver,
                                            e.target.value === 'clear' ? 'clear' : 'keep',
                                        )
                                    }
                                >
                                    <option value="keep">{t('Keep local copies', 'نگهداری نسخه‌های محلی')}</option>
                                    <option value="clear">{t('Clear on sign-out', 'پاک‌سازی هنگام خروج')}</option>
                                </select>
                            </label>
                        </div>
                    </div>
                )}
                <p className="text-xs text-muted-foreground">
                    {t(
                        'Manage individual offline copies from the file actions menu.',
                        'نسخه آفلاین هر فایل را از منوی عملیات فایل مدیریت کنید.',
                    )}
                </p>
                <details className="rounded-md border p-3 text-sm">
                    <summary className="cursor-pointer font-medium">
                        {t('Browser storage estimate', 'برآورد فضای مرورگر')}
                    </summary>
                    <p className="mt-2 text-xs text-muted-foreground">
                        {t(
                            'Origin-wide estimate, not the account quota or exact offline usage.',
                            'برآورد کل فضای این سایت در مرورگر، نه سهمیه حساب یا مصرف دقیق آفلاین.',
                        )}
                    </p>
                    <p className="mt-2" role="status">
                        {loading ? (
                            t('Loading…', 'در حال بارگذاری…')
                        ) : estimate ? (
                            <bdi>
                                {storageSize(BigInt(estimate.usage))} / {storageSize(BigInt(estimate.quota))}
                            </bdi>
                        ) : (
                            t('Estimate unavailable', 'برآورد در دسترس نیست')
                        )}
                    </p>
                </details>
            </section>
        </div>
    );
}
