import { Link } from '@inertiajs/react';
import { toast } from '@ui-sdk/react/toast';
import { useCallback, useEffect, useState } from 'react';
import { Button } from '@/components/ui/button';
import { ChoiceCard, ChoiceCardGroup } from '@/components/ui/choice-card';
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from '@/components/ui/collapsible';
import { IconBadge, type IconTone } from '@/components/ui/icon-badge';
import { Progress } from '@/components/ui/progress';
import { AppSelect } from '@/components/ui/select';
import { Skeleton } from '@/components/ui/skeleton';
import { useLoadingIndicator } from '@/hooks/use-loading-indicator';
import { Badge } from '@/components/ui/badge';
import {
    ArrowRightLeft,
    ArrowUpDown,
    Clock,
    Database,
    FolderOpen,
    HardDrive,
    Monitor,
    Moon,
    Palette,
    RefreshCw,
    ShieldCheck,
    Sun,
    Trash2,
} from 'lucide-react';
import { useAccountText } from './AccountFields';
import { json } from '../../lib/catalog-ui';
import { parseStorageUsage, quotaPercent, storageSize } from '../../lib/storage-usage';
import {
    OFFLINE_BUDGET_TIERS,
    detectBrowserStorageCapabilities,
    loadBrowserOfflinePreferences,
    saveBrowserOfflinePreferences,
    type BrowserStorageCapabilities,
    type DriverUsageSummary,
    type OfflineDriverId,
} from '../../lib/offline-storage-arch';
import {
    OWNER_BUDGET,
    PIN_MAX_BYTES,
    OFFLINE_PINS_CHANGED_EVENT,
    activateOfflineOwnerUnified,
    formatOfflineError,
    getOfflineStorageOverview,
    isOfflineSupported,
    migrateOfflineFilesDriver,
} from '../../lib/offline-files';
import {
    disconnectLocalFolder,
    pickAndConnectLocalFolder,
    reconnectLocalFolderPermission,
    type ConnectedLocalFolder,
} from '../../lib/offline-local-folder';
import { OFFLINE_OWNER_KEY } from '../../lib/offline-pins';
import {
    COLOR_THEMES,
    setColorTheme,
    setLocale,
    setTheme,
    useColorTheme,
    useLocale,
    useTheme,
    type ColorTheme,
    type Theme,
} from '../../lib/ui-preferences';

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
    const pct = usage ? quotaPercent(usage.charged_bytes, usage.limit_bytes) : 0;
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
                    <div className="space-y-2.5 rounded-xl border p-4">
                        <div className="flex justify-between gap-4">
                            <Skeleton className="h-3 w-1/4" />
                            <Skeleton className="h-3 w-24" />
                        </div>
                        <Skeleton className="h-2.5 w-full rounded-full" />
                        <Skeleton className="h-2.5 w-1/3" />
                    </div>
                    <div className="grid gap-2.5 sm:grid-cols-3">
                        {Array.from({ length: 3 }, (_, i) => (
                            <div key={i} className="space-y-2 rounded-xl border p-3">
                                <Skeleton className="h-3 w-2/3" />
                                <Skeleton className="h-4 w-16" />
                            </div>
                        ))}
                    </div>
                </div>
            )}
            {error && (
                <p
                    role="alert"
                    className="rounded-xl border border-destructive/40 bg-destructive/10 p-3 text-sm text-danger-text"
                >
                    {t(
                        'Storage usage is unavailable. Try refreshing.',
                        'اطلاعات مصرف در دسترس نیست؛ دوباره تازه‌سازی کنید.',
                    )}
                </p>
            )}
            {!showLoading && usage && (
                <div className="content-arrive space-y-4">
                    <div className="space-y-3 rounded-xl border border-primary/20 bg-primary/[0.04] p-4 dark:bg-primary/[0.08]">
                        <div className="flex flex-wrap items-center justify-between gap-2">
                            <div className="flex items-center gap-2.5">
                                <IconBadge icon={Database} tone="primary" size="sm" />
                                <span className="text-sm font-medium">{t('Used', 'مصرف‌شده')}</span>
                            </div>
                            <div className="flex items-center gap-2">
                                <Badge variant="secondary" className="tabular-nums">
                                    {pct}%
                                </Badge>
                                <span dir="ltr" className="text-sm font-semibold tabular-nums">
                                    {amount(usage.charged_bytes)} / {amount(usage.limit_bytes)}
                                </span>
                            </div>
                        </div>
                        <Progress
                            aria-label={t('Storage quota usage', 'مصرف سهمیه ذخیره‌سازی')}
                            max={100}
                            value={pct}
                            className="h-2.5"
                        />
                        <div className="flex flex-wrap justify-between gap-2 text-xs text-muted-foreground">
                            <span>
                                {t('Available', 'در دسترس')}:{' '}
                                <strong className="text-foreground">{amount(usage.remaining_bytes)}</strong>
                            </span>
                            {usage.charged_bytes > usage.limit_bytes && (
                                <Badge variant="destructive">{t('Over quota', 'بیش از سهمیه')}</Badge>
                            )}
                        </div>
                    </div>
                    <dl className="grid gap-2.5 sm:grid-cols-3">
                        {(
                            [
                                [
                                    t('Verified storage', 'فضای تأییدشده'),
                                    usage.verified_bytes,
                                    ShieldCheck,
                                    'emerald' as IconTone,
                                ],
                                [
                                    t('Reserved for transfers', 'رزروشده برای انتقال'),
                                    usage.reserved_bytes,
                                    ArrowUpDown,
                                    'sky' as IconTone,
                                ],
                                [
                                    t('Awaiting safe retirement', 'در انتظار آزادسازی ایمن'),
                                    usage.retirement_pending_bytes,
                                    Clock,
                                    'amber' as IconTone,
                                ],
                            ] as const
                        ).map(([label, n, StatIcon, tone]) => (
                            <div
                                key={label}
                                className="flex items-start gap-2.5 rounded-xl border border-border/75 bg-muted/20 p-3.5"
                            >
                                <IconBadge icon={StatIcon} tone={tone} size="sm" />
                                <div className="min-w-0 space-y-0.5">
                                    <dt className="text-xs text-muted-foreground">{label}</dt>
                                    <dd className="text-sm font-semibold tabular-nums">{amount(n)}</dd>
                                </div>
                            </div>
                        ))}
                    </dl>
                    <p className="text-xs text-muted-foreground">
                        {t(
                            'Moving files to trash does not release quota. Pending storage is released only after safe retirement is confirmed.',
                            'انتقال فایل به سطل زباله سهمیه را آزاد نمی‌کند. فضای معوق فقط پس از تأیید آزادسازی ایمن آزاد می‌شود.',
                        )}
                    </p>
                    <Collapsible className="rounded-xl border border-border/75 bg-muted/15 p-3.5 text-sm">
                        <CollapsibleTrigger className="flex w-full cursor-pointer items-center justify-between text-start font-medium">
                            {t('Advanced usage details', 'جزئیات پیشرفته مصرف')}
                        </CollapsibleTrigger>
                        <CollapsibleContent>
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
                        </CollapsibleContent>
                    </Collapsible>
                </div>
            )}
        </div>
    );
}

export function AdvancedSettings({ ownerId }: { ownerId?: string } = {}) {
    const t = useAccountText();
    const locale = useLocale();
    const theme = useTheme();
    const colorTheme = useColorTheme();
    const [offline, setOffline] = useState<boolean | null>(null);
    const [capabilities, setCapabilities] = useState<BrowserStorageCapabilities | null>(null);
    const [preferredDriver, setPreferredDriver] = useState<OfflineDriverId>('opfs');
    const [logoutRetention, setLogoutRetention] = useState<'keep' | 'clear'>('keep');
    const [budgetBytes, setBudgetBytes] = useState<number>(OWNER_BUDGET);
    const [connectedFolder, setConnectedFolder] = useState<ConnectedLocalFolder | null>(null);
    const [driverUsage, setDriverUsage] = useState<Record<OfflineDriverId, DriverUsageSummary>>({
        opfs: { count: 0, bytes: 0 },
        indexeddb: { count: 0, bytes: 0 },
        local: { count: 0, bytes: 0 },
    });
    const [folderBusy, setFolderBusy] = useState<'connect' | 'reconnect' | 'disconnect' | 'migrate' | null>(null);
    const [estimate, setEstimate] = useState<{ usage: number; quota: number } | null>(null);
    const [loading, setLoading] = useState(true);
    const [revision, setRevision] = useState(0);

    const resolveOwner = useCallback((): string | null => {
        if (ownerId) return ownerId;
        try {
            return localStorage.getItem(OFFLINE_OWNER_KEY);
        } catch {
            return null;
        }
    }, [ownerId]);

    const refreshOverview = useCallback(
        async (signal?: AbortSignal) => {
            const owner = resolveOwner();
            if (!owner) {
                setConnectedFolder(null);
                return;
            }
            const reqSignal = signal ?? new AbortController().signal;
            try {
                if (ownerId && (typeof navigator === 'undefined' || navigator.onLine !== false)) {
                    await activateOfflineOwnerUnified(ownerId, reqSignal).catch(() => false);
                }
                const overview = await getOfflineStorageOverview(owner, reqSignal);
                if (!reqSignal.aborted) {
                    setDriverUsage(overview.usage);
                    setConnectedFolder(overview.connectedFolder);
                }
            } catch {
                // Keep settings usable even if offline owner marker is not yet active.
            }
        },
        [ownerId, resolveOwner],
    );

    useEffect(() => {
        let cancelled = false;
        const controller = new AbortController();
        const caps = detectBrowserStorageCapabilities();
        setCapabilities(caps);
        setOffline(isOfflineSupported(caps));
        const saved = loadBrowserOfflinePreferences(caps);
        setPreferredDriver(saved.preferredDriver);
        setLogoutRetention(saved.logoutRetention);
        setBudgetBytes(saved.budgetBytes);
        setEstimate(null);
        setLoading(true);
        void refreshOverview(controller.signal);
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
        const onChanged = () => void refreshOverview();
        window.addEventListener(OFFLINE_PINS_CHANGED_EVENT, onChanged);
        return () => {
            cancelled = true;
            controller.abort();
            window.removeEventListener(OFFLINE_PINS_CHANGED_EVENT, onChanged);
        };
    }, [revision, refreshOverview]);

    function persistOfflinePreference(
        nextDriver: OfflineDriverId,
        nextRetention: 'keep' | 'clear',
        nextBudget: number = budgetBytes,
    ) {
        setPreferredDriver(nextDriver);
        setLogoutRetention(nextRetention);
        setBudgetBytes(nextBudget);
        saveBrowserOfflinePreferences(
            {
                preferredDriver: nextDriver,
                logoutRetention: nextRetention,
                deviceTrustChosen: true,
                budgetBytes: nextBudget,
            },
            capabilities,
        );
    }

    async function handleConnectLocalFolder() {
        const owner = resolveOwner();
        if (!owner || folderBusy) return;
        setFolderBusy('connect');
        try {
            if (ownerId && (typeof navigator === 'undefined' || navigator.onLine !== false)) {
                await activateOfflineOwnerUnified(ownerId, new AbortController().signal).catch(() => false);
            }
            const connected = await pickAndConnectLocalFolder(owner);
            setConnectedFolder(connected);
            toast.success(t(`Connected folder "${connected.name}".`, `پوشه «${connected.name}» با موفقیت متصل شد.`));
            await refreshOverview();
        } catch (err) {
            if (!(err instanceof DOMException && err.name === 'AbortError')) {
                toast.error(
                    err instanceof Error && err.message
                        ? err.message
                        : t('Could not connect the selected folder.', 'اتصال به پوشه انتخاب‌شده انجام نشد.'),
                );
            }
        } finally {
            setFolderBusy(null);
        }
    }

    async function handleReconnectLocalFolder() {
        const owner = resolveOwner();
        if (!owner || folderBusy) return;
        setFolderBusy('reconnect');
        try {
            const connected = await reconnectLocalFolderPermission(owner);
            setConnectedFolder(connected);
            if (connected?.permission === 'granted') {
                toast.success(t('Folder access restored.', 'دسترسی به پوشه دوباره فعال شد.'));
            } else {
                toast.error(t('Permission to the folder was not granted.', 'مجوز دسترسی به پوشه داده نشد.'));
            }
        } catch {
            toast.error(t('Could not restore folder access.', 'فعال‌سازی مجدد دسترسی انجام نشد.'));
        } finally {
            setFolderBusy(null);
        }
    }

    async function handleDisconnectLocalFolder() {
        const owner = resolveOwner();
        if (!owner || folderBusy) return;
        setFolderBusy('disconnect');
        try {
            await disconnectLocalFolder(owner);
            setConnectedFolder(null);
            if (preferredDriver === 'local') {
                persistOfflinePreference(capabilities?.opfs ? 'opfs' : 'indexeddb', logoutRetention);
            }
            toast.success(t('Computer folder disconnected.', 'اتصال پوشه کامپیوتر قطع شد.'));
        } finally {
            setFolderBusy(null);
        }
    }

    async function handleMigrateCopies() {
        const owner = resolveOwner();
        if (!owner || folderBusy) return;
        setFolderBusy('migrate');
        try {
            const res = await migrateOfflineFilesDriver(owner, preferredDriver, new AbortController().signal);
            await refreshOverview();
            if (res.failed > 0) {
                toast.error(
                    t(
                        `Moved ${res.migrated} copy(ies); ${res.failed} failed and were kept safely in place.`,
                        `${res.migrated} فایل منتقل شد؛ ${res.failed} مورد ناموفق بود و در جای قبلی امن باقی ماند.`,
                    ),
                );
            } else {
                toast.success(
                    t(
                        `Moved ${res.migrated} saved copy(ies) with integrity verification.`,
                        `${res.migrated} نسخه آفلاین پس از بررسی سلامت منتقل شد.`,
                    ),
                );
            }
        } catch (err) {
            toast.error(formatOfflineError(err, locale));
        } finally {
            setFolderBusy(null);
        }
    }

    const localConnected = connectedFolder?.permission === 'granted';
    const hasCopiesOnOtherDrivers = (['opfs', 'indexeddb', 'local'] as const).some(
        (id) => id !== preferredDriver && driverUsage[id].count > 0,
    );
    const canMigrateToPreferred =
        hasCopiesOnOtherDrivers &&
        (preferredDriver !== 'local' || localConnected) &&
        (preferredDriver !== 'opfs' || Boolean(capabilities?.opfs)) &&
        (preferredDriver !== 'indexeddb' || Boolean(capabilities?.indexedDb));
    return (
        <div className="space-y-6">
            <section className="space-y-4">
                <div className="flex items-center gap-2.5">
                    <IconBadge icon={Palette} tone="violet" size="sm" />
                    <div>
                        <h3 className="text-sm font-semibold">
                            {t('Color theme & appearance', 'تم رنگی و ظاهر برنامه')}
                        </h3>
                        <p className="text-xs text-muted-foreground">
                            {t(
                                'Pick a soft color palette and light/dark mode. Stored only in this browser.',
                                'پالت رنگی دلخواه و حالت روشن یا تیره را انتخاب کنید. این تنظیم فقط در همین مرورگر ذخیره می‌شود.',
                            )}
                        </p>
                    </div>
                </div>

                <div className="space-y-2">
                    <p className="text-xs font-medium text-muted-foreground">{t('Color palette', 'پالت رنگی')}</p>
                    <ChoiceCardGroup label={t('Color palette', 'پالت رنگی')} columns={3}>
                        {COLOR_THEMES.map((item) => (
                            <ChoiceCard
                                key={item.id}
                                selected={colorTheme === item.id}
                                onSelect={() => setColorTheme(item.id as ColorTheme)}
                                title={t(...item.label)}
                                description={t(...item.description)}
                                preview={
                                    <span
                                        aria-hidden="true"
                                        className="flex size-9 shrink-0 flex-col overflow-hidden rounded-xl border border-border/80 shadow-2xs"
                                    >
                                        <span className="h-1/2 w-full" style={{ backgroundColor: item.swatches[0] }} />
                                        <span className="flex h-1/2 w-full">
                                            <span className="w-1/2" style={{ backgroundColor: item.swatches[1] }} />
                                            <span className="w-1/2" style={{ backgroundColor: item.swatches[2] }} />
                                        </span>
                                    </span>
                                }
                            />
                        ))}
                    </ChoiceCardGroup>
                </div>

                <div className="space-y-2">
                    <p className="text-xs font-medium text-muted-foreground">{t('Display mode', 'حالت نمایش')}</p>
                    <ChoiceCardGroup label={t('Display mode', 'حالت نمایش')} columns={3}>
                        <ChoiceCard
                            selected={theme === 'light'}
                            onSelect={() => setTheme('light')}
                            title={t('Light', 'روشن')}
                            description={t('Bright, gentle surfaces for daytime', 'نور ملایم و خوانا برای روز')}
                            icon={Sun}
                            tone="amber"
                        />
                        <ChoiceCard
                            selected={theme === 'dark'}
                            onSelect={() => setTheme('dark')}
                            title={t('Dark', 'تیره')}
                            description={t('Soft slate-tinted dark mode', 'تیره ملایم و راحت برای چشم')}
                            icon={Moon}
                            tone="indigo"
                        />
                        <ChoiceCard
                            selected={theme === 'system'}
                            onSelect={() => setTheme('system')}
                            title={t('System', 'سیستم')}
                            description={t('Follow your device preference', 'هماهنگ با تنظیمات دستگاه')}
                            icon={Monitor}
                            tone="sky"
                        />
                    </ChoiceCardGroup>
                </div>

                <div className="grid gap-3 rounded-xl border border-border/75 bg-muted/20 p-3 sm:grid-cols-2">
                    <div className="space-y-1 text-sm">
                        <span className="text-xs font-medium text-muted-foreground">{t('Language', 'زبان')}</span>
                        <AppSelect
                            aria-label={t('Language', 'زبان')}
                            className="bg-background"
                            value={locale}
                            onValueChange={(next) => setLocale(next === 'fa' ? 'fa' : 'en')}
                            options={[
                                { value: 'en', label: 'English' },
                                { value: 'fa', label: 'فارسی' },
                            ]}
                        />
                    </div>
                    <div className="space-y-1 text-sm">
                        <span className="text-xs font-medium text-muted-foreground">{t('Theme', 'تم')}</span>
                        <AppSelect
                            data-storage-theme-select
                            aria-label={t('Theme', 'تم')}
                            className="bg-background"
                            value={theme}
                            onValueChange={(next) => setTheme(next as Theme)}
                            options={[
                                { value: 'system', label: t('System', 'سیستم') },
                                { value: 'light', label: t('Light', 'روشن') },
                                { value: 'dark', label: t('Dark', 'تیره') },
                            ]}
                        />
                    </div>
                </div>
            </section>

            <section className="space-y-3 border-t border-border/70 pt-5">
                <div className="flex flex-wrap items-center justify-between gap-2">
                    <div className="flex items-center gap-2.5">
                        <IconBadge icon={HardDrive} tone="sky" size="sm" />
                        <h3 className="text-sm font-semibold">
                            {t('Offline storage on this device', 'فضای آفلاین این دستگاه')}
                        </h3>
                    </div>
                    <Button size="sm" variant="outline" loading={loading} onClick={() => setRevision((v) => v + 1)}>
                        {t('Refresh estimate', 'تازه‌سازی برآورد')}
                    </Button>
                </div>
                <p className="text-sm text-muted-foreground">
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
                <dl className="grid gap-2.5 sm:grid-cols-2">
                    <div className="rounded-xl border border-border/75 bg-muted/20 p-3 text-sm">
                        <dt className="text-xs text-muted-foreground">
                            {t('Maximum per offline file', 'حداکثر هر فایل آفلاین')}
                        </dt>
                        <dd className="mt-0.5 font-semibold">
                            <bdi>{storageSize(BigInt(PIN_MAX_BYTES))}</bdi>
                        </dd>
                    </div>
                    <div className="rounded-xl border border-border/75 bg-muted/20 p-3 text-sm">
                        <dt className="text-xs text-muted-foreground">
                            {t('Offline budget per account', 'سقف آفلاین هر حساب')}
                        </dt>
                        <dd className="mt-0.5 font-semibold">
                            <bdi>{storageSize(BigInt(budgetBytes))}</bdi>
                        </dd>
                    </div>
                </dl>
                {capabilities && (
                    <div className="space-y-3 rounded-xl border border-border/75 bg-muted/15 p-3.5 text-sm">
                        <div className="grid gap-3 sm:grid-cols-2">
                            <div className="space-y-1 text-xs">
                                <span className="font-medium text-muted-foreground">
                                    {t('Offline storage limit', 'سقف حافظهٔ آفلاین این دستگاه')}
                                </span>
                                <AppSelect
                                    data-offline-budget-select
                                    aria-label={t('Offline storage limit', 'سقف حافظهٔ آفلاین این دستگاه')}
                                    className="bg-background"
                                    value={String(budgetBytes)}
                                    onValueChange={(next) => {
                                        const parsed = Number(next);
                                        if (Number.isFinite(parsed) && parsed > 0) {
                                            persistOfflinePreference(preferredDriver, logoutRetention, parsed);
                                        }
                                    }}
                                    options={OFFLINE_BUDGET_TIERS.map((tier) => ({
                                        value: String(tier),
                                        label: storageSize(BigInt(tier)),
                                    }))}
                                />
                            </div>
                            <div className="space-y-1.5 rounded-lg border border-border/65 bg-background/60 p-2.5 text-xs">
                                <div className="flex flex-wrap items-center justify-between gap-2">
                                    <span className="inline-flex items-center gap-1.5 font-medium text-foreground">
                                        <FolderOpen className="size-3.5 text-primary" aria-hidden="true" />
                                        {t('Computer folder (optional)', 'پوشه روی کامپیوتر (اختیاری)')}
                                    </span>
                                    {connectedFolder && (
                                        <Badge
                                            data-local-folder-status={connectedFolder.permission}
                                            variant={connectedFolder.permission === 'granted' ? 'secondary' : 'outline'}
                                            className={
                                                connectedFolder.permission === 'granted'
                                                    ? 'border-emerald-500/25 bg-emerald-500/12 text-emerald-700 dark:text-emerald-300'
                                                    : 'border-amber-500/35 bg-amber-500/10 text-amber-800 dark:text-amber-200'
                                            }
                                        >
                                            {connectedFolder.permission === 'granted'
                                                ? t('Connected', 'متصل')
                                                : t('Permission needed', 'نیازمند تأیید مجدد')}
                                        </Badge>
                                    )}
                                </div>
                                {capabilities.fileSystemAccess ? (
                                    <div className="space-y-2">
                                        <p className="text-[11px] text-muted-foreground">
                                            {connectedFolder
                                                ? t(
                                                      `Folder: ${connectedFolder.name}`,
                                                      `پوشه متصل: ${connectedFolder.name}`,
                                                  )
                                                : t(
                                                      'Store offline copies directly in a folder on your computer.',
                                                      'نسخه‌های آفلاین را مستقیم داخل یک پوشه روی کامپیوتر نگه دارید.',
                                                  )}
                                        </p>
                                        <div className="flex flex-wrap gap-1.5">
                                            <Button
                                                type="button"
                                                size="sm"
                                                variant="outline"
                                                className="h-7 text-xs"
                                                data-connect-local-folder
                                                loading={folderBusy === 'connect'}
                                                disabled={folderBusy !== null || !resolveOwner()}
                                                onClick={() => void handleConnectLocalFolder()}
                                            >
                                                {connectedFolder
                                                    ? t('Change folder', 'تغییر پوشه')
                                                    : t('Choose computer folder', 'انتخاب پوشه روی کامپیوتر')}
                                            </Button>
                                            {connectedFolder && connectedFolder.permission !== 'granted' && (
                                                <Button
                                                    type="button"
                                                    size="sm"
                                                    variant="secondary"
                                                    className="h-7 text-xs"
                                                    data-reconnect-local-folder
                                                    loading={folderBusy === 'reconnect'}
                                                    disabled={folderBusy !== null}
                                                    onClick={() => void handleReconnectLocalFolder()}
                                                >
                                                    {t('Reconnect', 'اتصال مجدد')}
                                                </Button>
                                            )}
                                            {connectedFolder && (
                                                <Button
                                                    type="button"
                                                    size="sm"
                                                    variant="ghost"
                                                    className="h-7 text-xs"
                                                    data-disconnect-local-folder
                                                    loading={folderBusy === 'disconnect'}
                                                    disabled={folderBusy !== null}
                                                    onClick={() => void handleDisconnectLocalFolder()}
                                                >
                                                    {t('Disconnect', 'قطع اتصال')}
                                                </Button>
                                            )}
                                        </div>
                                    </div>
                                ) : (
                                    <p
                                        data-local-folder-unsupported="true"
                                        className="text-[11px] text-muted-foreground"
                                    >
                                        {t(
                                            'This browser manages offline copies inside private browser storage automatically.',
                                            'این مرورگر نسخه‌های آفلاین را به‌صورت خودکار در حافظه داخلی مرورگر نگه می‌دارد.',
                                        )}
                                    </p>
                                )}
                            </div>
                        </div>
                        <ChoiceCardGroup label={t('Sign-out retention', 'نگهداری پس از خروج')} columns={2}>
                            <ChoiceCard
                                selected={logoutRetention === 'keep'}
                                onSelect={() => persistOfflinePreference(preferredDriver, 'keep')}
                                title={t('Keep local copies', 'نگهداری نسخه‌های محلی')}
                                description={t(
                                    'Stay available offline when you sign back in',
                                    'فایل‌های آفلاین برای ورود بعدی باقی بمانند',
                                )}
                                icon={ShieldCheck}
                                tone="emerald"
                            />
                            <ChoiceCard
                                selected={logoutRetention === 'clear'}
                                onSelect={() => persistOfflinePreference(preferredDriver, 'clear')}
                                title={t('Clear on sign-out', 'پاک‌سازی هنگام خروج')}
                                description={t(
                                    'Remove offline browser copies on logout',
                                    'حذف خودکار نسخه‌های آفلاین هنگام خروج',
                                )}
                                icon={Trash2}
                                tone="rose"
                            />
                        </ChoiceCardGroup>
                        <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
                            <span className="text-xs text-muted-foreground">
                                {t(
                                    'Open all saved files, preview them offline, or free up space.',
                                    'مشاهده همهٔ فایل‌های ذخیره‌شده، پیش‌نمایش آفلاین و آزادسازی فضا.',
                                )}
                            </span>
                            <Link
                                href="/offline"
                                className="inline-flex h-8 items-center rounded-md border border-input bg-background px-3 text-xs font-medium shadow-xs hover:bg-accent"
                            >
                                {t('Manage offline files', 'مدیریت فایل‌های آفلاین')}
                            </Link>
                        </div>
                        <Collapsible className="rounded-lg border border-border/65 bg-background/60 p-3 text-xs">
                            <CollapsibleTrigger className="flex w-full cursor-pointer items-center justify-between text-start font-medium text-muted-foreground hover:text-foreground">
                                {t('Advanced offline settings', 'تنظیمات پیشرفتهٔ آفلاین')}
                            </CollapsibleTrigger>
                            <CollapsibleContent className="mt-3 space-y-3">
                                <div className="flex flex-wrap gap-1.5">
                                    {(
                                        [
                                            ['OPFS', capabilities.opfs],
                                            ['IndexedDB', capabilities.indexedDb],
                                            [t('Local folder', 'پوشه محلی'), capabilities.fileSystemAccess],
                                            ['WebCrypto', capabilities.webCrypto],
                                            ['Web Locks', capabilities.webLocks],
                                        ] as const
                                    ).map(([label, ok]) => (
                                        <Badge
                                            key={label}
                                            variant={ok ? 'secondary' : 'outline'}
                                            className={
                                                ok
                                                    ? 'border-emerald-500/25 bg-emerald-500/12 text-emerald-700 dark:text-emerald-300'
                                                    : 'opacity-65'
                                            }
                                        >
                                            {label}
                                        </Badge>
                                    ))}
                                </div>
                                <div className="grid gap-2 sm:grid-cols-3" data-offline-driver-usage>
                                    {(
                                        [
                                            ['opfs', 'OPFS'],
                                            ['indexeddb', 'IndexedDB'],
                                            ['local', t('Local folder', 'پوشه محلی')],
                                        ] as const
                                    ).map(([id, label]) => (
                                        <div
                                            key={id}
                                            className="rounded-md border border-border/60 bg-muted/20 px-2.5 py-1.5"
                                        >
                                            <div className="text-[11px] text-muted-foreground">{label}</div>
                                            <div className="mt-0.5 font-medium tabular-nums text-foreground">
                                                {driverUsage[id].count} ·{' '}
                                                <bdi dir="ltr">{storageSize(BigInt(driverUsage[id].bytes))}</bdi>
                                            </div>
                                        </div>
                                    ))}
                                </div>
                                <div className="block space-y-1 text-xs">
                                    <span className="font-medium text-muted-foreground">
                                        {t('Preferred offline driver', 'درایور ترجیحی آفلاین')}
                                    </span>
                                    <AppSelect
                                        data-preferred-driver-select
                                        aria-label={t('Preferred offline driver', 'درایور ترجیحی آفلاین')}
                                        className="bg-background"
                                        value={preferredDriver}
                                        onValueChange={(next) =>
                                            persistOfflinePreference(next as OfflineDriverId, logoutRetention)
                                        }
                                        options={[
                                            { value: 'opfs', label: 'OPFS', disabled: !capabilities.opfs },
                                            {
                                                value: 'indexeddb',
                                                label: 'IndexedDB',
                                                disabled: !capabilities.indexedDb,
                                            },
                                            {
                                                value: 'local',
                                                label: t('Local folder (File System Access)', 'پوشه محلی'),
                                                disabled: !capabilities.fileSystemAccess || !localConnected,
                                            },
                                        ]}
                                    />
                                </div>
                                {canMigrateToPreferred && (
                                    <div className="flex flex-wrap items-center justify-between gap-2 rounded-md border border-border/60 bg-muted/15 px-2.5 py-2">
                                        <span className="text-[11px] text-muted-foreground">
                                            {t(
                                                'Move existing copies to the selected storage location with SHA-256 verification.',
                                                'انتقال ایمن فایل‌های آفلاین فعلی به محل ذخیره‌سازی انتخاب‌شده با بررسی سلامت.',
                                            )}
                                        </span>
                                        <Button
                                            type="button"
                                            size="sm"
                                            variant="outline"
                                            className="h-7 text-xs"
                                            data-migrate-offline-copies
                                            loading={folderBusy === 'migrate'}
                                            disabled={folderBusy !== null}
                                            onClick={() => void handleMigrateCopies()}
                                        >
                                            <ArrowRightLeft className="size-3.5" aria-hidden="true" />
                                            {t('Move saved copies', 'انتقال نسخه‌های آفلاین')}
                                        </Button>
                                    </div>
                                )}
                            </CollapsibleContent>
                        </Collapsible>
                    </div>
                )}
                <p className="text-xs text-muted-foreground">
                    {t(
                        'Manage individual offline copies from the file actions menu.',
                        'نسخه آفلاین هر فایل را از منوی عملیات فایل مدیریت کنید.',
                    )}
                </p>
                <Collapsible className="rounded-xl border border-border/75 bg-muted/15 p-3.5 text-sm">
                    <CollapsibleTrigger className="flex w-full cursor-pointer items-center justify-between text-start font-medium">
                        {t('Browser storage estimate', 'برآورد فضای مرورگر')}
                    </CollapsibleTrigger>
                    <CollapsibleContent>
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
                    </CollapsibleContent>
                </Collapsible>
            </section>
        </div>
    );
}
