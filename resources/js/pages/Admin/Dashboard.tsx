import { Head, Link, router } from '@inertiajs/react';
import { RefreshCw } from 'lucide-react';
import { useState } from 'react';
import { useAccountText } from '@/components/account/AccountFields';
import { Badge } from '@/components/ui/badge';
import { Button, buttonVariants } from '@/components/ui/button';
import { storageSize } from '@/lib/storage-usage';
import { useLocale } from '@/lib/ui-preferences';

export type SecurityAuditEntry = {
    id: string;
    actor_user_id: string | null;
    target_user_id: string | null;
    event_type: string;
    summary: string;
    created_at_unix: string;
};

export type AdminOverview = {
    database_ok: boolean;
    database_latency_ms: number;
    users_total: number;
    users_verified: number;
    users_administrators: number;
    users_suspended: number;
    sessions_total: number;
    sessions_authorized: number;
    sessions_pending: number;
    sessions_invalidated: number;
    upload_queued: number;
    upload_active: number;
    upload_retry_waiting: number;
    upload_failed: number;
    upload_completed: number;
    download_queued: number;
    download_ready: number;
    download_failed: number;
    storage_verified_objects: number;
    storage_total_bytes: number | string;
    storage_active_files: number;
    proxies_total: number;
    proxies_enabled: number;
    proxies_recent_probe_failures: number;
    jobs_pending: number;
    jobs_failed: number;
    workflows_active: number;
    workflows_failed: number;
    recent_security_events: SecurityAuditEntry[];
};

function formatStorageBytes(value: number | string): string {
    try {
        const big = typeof value === 'string' ? BigInt(value) : BigInt(Math.max(0, Math.trunc(value)));
        return storageSize(big < 0n ? 0n : big);
    } catch {
        return String(value);
    }
}

function formatUnixTime(unixSeconds: string, locale: string): string {
    const secs = Number(unixSeconds);
    if (!Number.isFinite(secs) || secs <= 0) return unixSeconds;
    return new Date(secs * 1000).toLocaleString(locale === 'fa' ? 'fa-IR' : 'en-US');
}

function MetricRow({ label, value, ltr = false }: { label: string; value: string | number; ltr?: boolean }) {
    return (
        <div className="flex items-center justify-between gap-2 text-xs">
            <dt className="text-muted-foreground">{label}</dt>
            <dd dir={ltr ? 'ltr' : undefined} className="font-medium tabular-nums">
                {value}
            </dd>
        </div>
    );
}

function MetricCard({ title, children }: { title: string; children: React.ReactNode }) {
    return (
        <section className="space-y-2 rounded-lg border border-border/75 bg-card p-3">
            <h2 className="text-[13px] font-semibold">{title}</h2>
            <dl className="space-y-1.5">{children}</dl>
        </section>
    );
}

export default function Dashboard({
    overview,
    audit_logs,
}: {
    overview: AdminOverview;
    audit_logs: SecurityAuditEntry[];
}) {
    const t = useAccountText();
    const locale = useLocale();
    const [reloading, setReloading] = useState(false);

    function handleRefresh() {
        router.reload({
            only: ['overview', 'audit_logs'],
            onStart: () => setReloading(true),
            onFinish: () => setReloading(false),
        });
    }

    return (
        <main lang={locale} dir={locale === 'fa' ? 'rtl' : 'ltr'} className="min-h-full">
            <Head title={t('System overview', 'نمای کلی سیستم')} />
            <div className="workspace-frame workspace-page">
                <header className="workspace-heading">
                    <div className="min-w-0 space-y-1">
                        <h1 className="page-title">{t('System overview', 'نمای کلی سیستم')}</h1>
                        <p className="text-sm text-muted-foreground">
                            {t(
                                'Operational metrics and security audit history.',
                                'آمار عملیاتی سامانه و تاریخچه رویدادهای امنیتی.',
                            )}
                        </p>
                    </div>
                    <div className="flex flex-wrap items-center gap-2">
                        <nav
                            aria-label={t('Administration sections', 'بخش‌های مدیریت')}
                            className="flex items-center gap-1.5"
                        >
                            <Link
                                href="/admin"
                                aria-current="page"
                                className={buttonVariants({ variant: 'secondary', size: 'sm' })}
                            >
                                {t('Overview', 'نمای کلی')}
                            </Link>
                            <Link href="/admin/users" className={buttonVariants({ variant: 'outline', size: 'sm' })}>
                                {t('Users', 'کاربران')}
                            </Link>
                        </nav>
                        <Button type="button" variant="outline" size="sm" onClick={handleRefresh} disabled={reloading}>
                            <RefreshCw className={`size-3.5 ${reloading ? 'animate-spin' : ''}`} aria-hidden="true" />
                            {t('Refresh', 'تازه‌سازی')}
                        </Button>
                    </div>
                </header>

                <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
                    <MetricCard title={t('Health', 'سلامت سامانه')}>
                        <div className="flex items-center justify-between gap-2 text-xs">
                            <dt className="text-muted-foreground">{t('Database', 'پایگاه داده')}</dt>
                            <dd>
                                <Badge variant={overview.database_ok ? 'secondary' : 'destructive'}>
                                    {overview.database_ok ? t('Healthy', 'سالم') : t('Unavailable', 'قطع')}
                                </Badge>
                            </dd>
                        </div>
                        <MetricRow label={t('Latency', 'تاخیر')} value={`${overview.database_latency_ms} ms`} ltr />
                    </MetricCard>

                    <MetricCard title={t('Users', 'کاربران')}>
                        <MetricRow label={t('Total', 'کل')} value={overview.users_total} />
                        <MetricRow label={t('Verified', 'تأییدشده')} value={overview.users_verified} />
                        <MetricRow label={t('Administrators', 'مدیران')} value={overview.users_administrators} />
                        <MetricRow label={t('Suspended', 'معلق')} value={overview.users_suspended} />
                    </MetricCard>

                    <MetricCard title={t('Telegram sessions', 'نشست‌های تلگرام')}>
                        <MetricRow label={t('Total', 'کل')} value={overview.sessions_total} />
                        <MetricRow label={t('Authorized', 'مجاز')} value={overview.sessions_authorized} />
                        <MetricRow label={t('Pending', 'در انتظار')} value={overview.sessions_pending} />
                        <MetricRow label={t('Invalidated', 'نامعتبر')} value={overview.sessions_invalidated} />
                    </MetricCard>

                    <MetricCard title={t('Storage', 'ذخیره‌سازی')}>
                        <MetricRow label={t('Active files', 'فایل‌های فعال')} value={overview.storage_active_files} />
                        <MetricRow
                            label={t('Verified objects', 'اشیای تأییدشده')}
                            value={overview.storage_verified_objects}
                        />
                        <MetricRow
                            label={t('Total size', 'حجم کل')}
                            value={formatStorageBytes(overview.storage_total_bytes)}
                            ltr
                        />
                    </MetricCard>

                    <MetricCard title={t('Uploads', 'آپلودها')}>
                        <MetricRow label={t('Queued', 'در صف')} value={overview.upload_queued} />
                        <MetricRow label={t('Active', 'در حال انجام')} value={overview.upload_active} />
                        <MetricRow
                            label={t('Retry waiting', 'در انتظار تلاش مجدد')}
                            value={overview.upload_retry_waiting}
                        />
                        <MetricRow label={t('Completed', 'تکمیل‌شده')} value={overview.upload_completed} />
                        <MetricRow label={t('Failed / cancelled', 'ناموفق / لغو')} value={overview.upload_failed} />
                    </MetricCard>

                    <MetricCard title={t('Downloads', 'دانلودها')}>
                        <MetricRow label={t('Queued', 'در صف')} value={overview.download_queued} />
                        <MetricRow label={t('Ready cache', 'آماده در کش')} value={overview.download_ready} />
                        <MetricRow label={t('Failed', 'ناموفق')} value={overview.download_failed} />
                    </MetricCard>

                    <MetricCard title={t('Proxies', 'پروکسی‌ها')}>
                        <MetricRow label={t('Total', 'کل')} value={overview.proxies_total} />
                        <MetricRow label={t('Enabled', 'فعال')} value={overview.proxies_enabled} />
                        <MetricRow
                            label={t('Probe failures (24h)', 'خطای بررسی (۲۴س)')}
                            value={overview.proxies_recent_probe_failures}
                        />
                    </MetricCard>

                    <MetricCard title={t('Jobs & workflows', 'صف و گردش‌کارها')}>
                        <MetricRow label={t('Pending jobs', 'کارهای در صف')} value={overview.jobs_pending} />
                        <MetricRow label={t('Failed jobs', 'کارهای ناموفق')} value={overview.jobs_failed} />
                        <MetricRow label={t('Active workflows', 'گردش‌کارهای فعال')} value={overview.workflows_active} />
                        <MetricRow
                            label={t('Failed workflows', 'گردش‌کارهای ناموفق')}
                            value={overview.workflows_failed}
                        />
                    </MetricCard>
                </div>

                <section aria-label={t('Security audit log', 'گزارش ممیزی امنیتی')} className="space-y-2 border-t pt-3">
                    <div className="flex items-center justify-between gap-2">
                        <h2 className="text-sm font-semibold">{t('Security audit log', 'گزارش ممیزی امنیتی')}</h2>
                        <Badge variant="secondary" className="tabular-nums">
                            {audit_logs.length}
                        </Badge>
                    </div>
                    {audit_logs.length === 0 ? (
                        <p className="text-sm text-muted-foreground">
                            {t('No security audit events recorded yet.', 'هنوز رویداد امنیتی ثبت نشده است.')}
                        </p>
                    ) : (
                        <div className="overflow-x-auto rounded-lg border border-border/75 bg-card">
                            <table className="w-full min-w-[36rem] border-collapse text-start text-xs">
                                <thead className="border-b bg-muted/40 text-muted-foreground">
                                    <tr>
                                        <th className="px-3 py-2 text-start font-medium">{t('Time', 'زمان')}</th>
                                        <th className="px-3 py-2 text-start font-medium">{t('Event', 'رویداد')}</th>
                                        <th className="px-3 py-2 text-start font-medium">{t('Summary', 'شرح')}</th>
                                        <th className="px-3 py-2 text-start font-medium">{t('Actor', 'عامل')}</th>
                                        <th className="px-3 py-2 text-start font-medium">{t('Target', 'هدف')}</th>
                                    </tr>
                                </thead>
                                <tbody className="divide-y divide-border/60">
                                    {audit_logs.map((entry) => (
                                        <tr key={entry.id}>
                                            <td className="whitespace-nowrap px-3 py-2 tabular-nums text-muted-foreground">
                                                {formatUnixTime(entry.created_at_unix, locale)}
                                            </td>
                                            <td dir="ltr" className="whitespace-nowrap px-3 py-2 text-start font-mono">
                                                {entry.event_type}
                                            </td>
                                            <td className="px-3 py-2">{entry.summary}</td>
                                            <td
                                                dir="ltr"
                                                className="whitespace-nowrap px-3 py-2 text-start tabular-nums text-muted-foreground"
                                            >
                                                {entry.actor_user_id ?? '—'}
                                            </td>
                                            <td
                                                dir="ltr"
                                                className="whitespace-nowrap px-3 py-2 text-start tabular-nums text-muted-foreground"
                                            >
                                                {entry.target_user_id ?? '—'}
                                            </td>
                                        </tr>
                                    ))}
                                </tbody>
                            </table>
                        </div>
                    )}
                </section>
            </div>
        </main>
    );
}
