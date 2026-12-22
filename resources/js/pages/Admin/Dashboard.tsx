import { Head, Link, router } from '@inertiajs/react';
import {
    Activity,
    ArrowDownToLine,
    ArrowUpFromLine,
    Cpu,
    HardDrive,
    RefreshCw,
    Send,
    Server,
    Users,
    Wifi,
    type LucideIcon,
} from 'lucide-react';
import { useState } from 'react';
import { AccountField, useAccountText } from '@/components/account/AccountFields';
import MeshQosCard from '@/components/admin/MeshQosCard';
import PlansLimitsSection, { type UserPlanItem } from '@/components/admin/PlansLimitsSection';
import { Badge } from '@/components/ui/badge';
import { Button, buttonVariants } from '@/components/ui/button';
import { IconBadge, type IconTone } from '@/components/ui/icon-badge';
import { AppSelect } from '@/components/ui/select';
import { errorLabel, mutate } from '@/lib/catalog-ui';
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

export type AdminTelegramSessionOption = {
    id: string;
    user_id: string;
    kind: string;
    state: string;
    account_id: string | null;
};

export type TelegramSystemMessagingSettings = {
    transport: string;
    admin_telegram_session_id: string | null;
    bot_configured: boolean;
    effective_ready: boolean;
    admin_sessions: AdminTelegramSessionOption[];
    queue: {
        queued: number;
        sent: number;
        failed: number;
    };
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
    worker_reserved_jobs: number;
    worker_oldest_pending_age_secs: number | null;
    workflows_active: number;
    workflows_failed: number;
    redis_configured: boolean;
    redis_ok: boolean;
    redis_latency_ms: number | null;
    reverb_configured?: boolean;
    reverb_ok?: boolean;
    reverb_latency_ms?: number | null;
    spool_path: string;
    spool_reserved_bytes: number | string;
    spool_active_reservations: number;
    spool_disk_total_bytes: number | string | null;
    spool_disk_free_bytes: number | string | null;
    mesh_devices_online: number;
    mesh_transfers_active: number;
    host_load_1m: number | null;
    host_mem_total_bytes: number | string | null;
    host_mem_available_bytes: number | string | null;
    recent_security_events: SecurityAuditEntry[];
};

function formatStorageBytes(value: number | string | null | undefined): string {
    if (value == null) return '—';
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
                {value ?? '—'}
            </dd>
        </div>
    );
}

function MetricCard({
    title,
    icon,
    tone = 'primary',
    children,
}: {
    title: string;
    icon?: LucideIcon;
    tone?: IconTone;
    children: React.ReactNode;
}) {
    return (
        <section className="space-y-2.5 rounded-xl border border-border/75 bg-card p-3.5 shadow-xs">
            <div className="flex items-center gap-2">
                {icon && <IconBadge icon={icon} tone={tone} size="xs" />}
                <h2 className="text-[13px] font-semibold">{title}</h2>
            </div>
            <dl className="space-y-1.5">{children}</dl>
        </section>
    );
}

function TelegramMessagingCard({ settings }: { settings: TelegramSystemMessagingSettings }) {
    const t = useAccountText();
    const locale = useLocale();
    const [transport, setTransport] = useState(settings.transport);
    const [sessionId, setSessionId] = useState(settings.admin_telegram_session_id ?? '');
    const [password, setPassword] = useState('');
    const [saving, setSaving] = useState(false);
    const [saveMessage, setSaveMessage] = useState<string | null>(null);
    const [saveError, setSaveError] = useState<string | null>(null);

    const [testRecipient, setTestRecipient] = useState('');
    const [testMessage, setTestMessage] = useState('');
    const [testing, setTesting] = useState(false);
    const [testStatus, setTestStatus] = useState<string | null>(null);
    const [testError, setTestError] = useState<string | null>(null);

    const authorizedAdminSessions = settings.admin_sessions.filter((item) => item.state === 'authorized');

    async function handleSave(event: React.FormEvent) {
        event.preventDefault();
        setSaveError(null);
        setSaveMessage(null);
        setSaving(true);
        try {
            await mutate('/admin/telegram-messaging', 'PATCH', {
                transport,
                admin_telegram_session_id: transport === 'admin_account' && sessionId ? sessionId : null,
                password,
            });
            setPassword('');
            setSaveMessage(t('Telegram messaging settings saved.', 'تنظیمات پیام‌رسانی تلگرام ذخیره شد.'));
            router.reload({ only: ['telegram_messaging', 'audit_logs'] });
        } catch (error) {
            setPassword('');
            setSaveError(errorLabel(error, locale));
        } finally {
            setSaving(false);
        }
    }

    async function handleTestSend(event: React.FormEvent) {
        event.preventDefault();
        setTestError(null);
        setTestStatus(null);
        setTesting(true);
        try {
            const res = await mutate<{ message_id: string }>('/admin/telegram-messaging/test', 'POST', {
                recipient: testRecipient,
                message: testMessage.trim() || null,
            });
            setTestStatus(
                t(`Queued/sent test message #${res.message_id}.`, `پیام آزمایشی #${res.message_id} ثبت/ارسال شد.`),
            );
            router.reload({ only: ['telegram_messaging'] });
        } catch (error) {
            setTestError(errorLabel(error, locale));
        } finally {
            setTesting(false);
        }
    }

    return (
        <section
            aria-label={t('Telegram system messaging', 'پیام‌رسانی سیستمی تلگرام')}
            className="space-y-3 rounded-lg border border-border/75 bg-card p-4"
        >
            <div className="flex flex-wrap items-center justify-between gap-2 border-b border-border/60 pb-2.5">
                <div className="space-y-0.5">
                    <h2 className="text-sm font-semibold">
                        {t('Telegram system messaging & OTP', 'پیام‌رسانی سیستمی و OTP تلگرام')}
                    </h2>
                    <p className="text-xs text-muted-foreground">
                        {t(
                            'Choose whether OTP codes and system alerts are sent directly by an Administration Telegram Account (MTProto) or by the Telegram Bot.',
                            'مشخص کنید کدهای ورود (OTP) و پیام‌های سیستمی مستقیماً از طریق اکانت مدیریتی تلگرام (MTProto) ارسال شوند یا با ربات تلگرام.',
                        )}
                    </p>
                </div>
                <div className="flex flex-wrap items-center gap-1.5">
                    <Badge variant={settings.effective_ready ? 'secondary' : 'outline'}>
                        {settings.effective_ready ? t('Ready', 'آماده') : t('Inactive', 'غیرفعال')}
                    </Badge>
                    <Badge variant="outline" className="tabular-nums">
                        {t('Queued', 'در صف')}: {settings.queue.queued}
                    </Badge>
                    <Badge variant="outline" className="tabular-nums">
                        {t('Sent', 'ارسال‌شده')}: {settings.queue.sent}
                    </Badge>
                    {settings.queue.failed > 0 && (
                        <Badge variant="destructive" className="tabular-nums">
                            {t('Failed', 'ناموفق')}: {settings.queue.failed}
                        </Badge>
                    )}
                </div>
            </div>

            <div className="grid gap-4 lg:grid-cols-2">
                <form onSubmit={handleSave} className="space-y-3 rounded-md border border-border/60 bg-muted/20 p-3">
                    <h3 className="text-xs font-semibold">{t('Transport settings', 'تنظیمات روش ارسال')}</h3>
                    <div className="space-y-1.5">
                        <label htmlFor="tg-msg-transport" className="text-xs font-medium">
                            {t('Delivery transport', 'روش ارسال پیام‌ها و OTP')}
                        </label>
                        <AppSelect
                            id="tg-msg-transport"
                            aria-label={t('Delivery transport', 'روش ارسال پیام‌ها و OTP')}
                            value={transport}
                            onValueChange={setTransport}
                            options={[
                                { value: 'disabled', label: t('Disabled (OTP off)', 'غیرفعال (بدون OTP تلگرام)') },
                                {
                                    value: 'admin_account',
                                    label: t(
                                        'Administration Telegram Account (Direct MTProto, no bot needed)',
                                        'اکانت مدیریتی تلگرام (ارسال مستقیم بدون نیاز به ربات)',
                                    ),
                                },
                                {
                                    value: 'bot',
                                    label: t(
                                        'Telegram Bot API (TELEGRAM_LOGIN_BOT_TOKEN)',
                                        'ربات تلگرام (Telegram Bot API)',
                                    ),
                                    disabled: !settings.bot_configured,
                                },
                            ]}
                        />
                    </div>

                    {transport === 'admin_account' && (
                        <div className="space-y-1.5">
                            <label htmlFor="tg-admin-session" className="text-xs font-medium">
                                {t('Administration Telegram session', 'نشست تلگرام اکانت مدیریتی')}
                            </label>
                            {authorizedAdminSessions.length === 0 ? (
                                <p className="rounded-md border border-dashed p-2.5 text-xs text-muted-foreground">
                                    {t(
                                        'No authorized Telegram sessions found for administrators. Create and authorize one in Account Settings or CLI, then select it here and run `telegram:system-messages-worker`.',
                                        'هیچ نشست تلگرام مجازشده‌ای برای مدیران یافت نشد. ابتدا در تنظیمات حساب یا CLI یک نشست مدیر را مجاز کنید، اینجا انتخابش کنید و ورکر `telegram:system-messages-worker` را اجرا نمایید.',
                                    )}
                                </p>
                            ) : (
                                <AppSelect
                                    id="tg-admin-session"
                                    aria-label={t('Administration Telegram session', 'نشست تلگرام اکانت مدیریتی')}
                                    value={sessionId}
                                    onValueChange={setSessionId}
                                    required
                                    options={[
                                        { value: '', label: t('Select session…', 'انتخاب نشست…') },
                                        ...authorizedAdminSessions.map((item) => ({
                                            value: item.id,
                                            label: `#${item.id} · ${item.kind}${item.account_id ? ` (TG ${item.account_id})` : ''}`,
                                        })),
                                    ]}
                                />
                            )}
                        </div>
                    )}

                    <AccountField
                        id="tg-msg-password"
                        label={t('Current password to confirm', 'رمز عبور فعلی برای تأیید')}
                        name="password"
                        type="password"
                        autoComplete="current-password"
                        value={password}
                        onChange={(event) => setPassword(event.target.value)}
                        required
                    />

                    {saveMessage && (
                        <p role="status" className="text-xs text-muted-foreground">
                            {saveMessage}
                        </p>
                    )}
                    {saveError && (
                        <p role="alert" className="text-xs text-danger-text">
                            {saveError}
                        </p>
                    )}

                    <Button type="submit" size="sm" disabled={saving}>
                        {t('Save messaging settings', 'ذخیره تنظیمات پیام‌رسانی')}
                    </Button>
                </form>

                <form
                    onSubmit={handleTestSend}
                    className="space-y-3 rounded-md border border-border/60 bg-muted/20 p-3"
                >
                    <h3 className="text-xs font-semibold">
                        {t('Send test system notification', 'ارسال پیام آزمایشی سیستمی')}
                    </h3>
                    <AccountField
                        id="tg-test-recipient"
                        label={t('Recipient @username or Telegram ID', 'گیرنده (@username یا شناسه عددی تلگرام)')}
                        name="recipient"
                        dir="ltr"
                        value={testRecipient}
                        onChange={(event) => setTestRecipient(event.target.value)}
                        placeholder="@username"
                        required
                    />
                    <AccountField
                        id="tg-test-message"
                        label={t('Message (optional)', 'متن پیام (اختیاری)')}
                        name="message"
                        value={testMessage}
                        onChange={(event) => setTestMessage(event.target.value)}
                    />
                    {testStatus && (
                        <p role="status" className="text-xs text-muted-foreground">
                            {testStatus}
                        </p>
                    )}
                    {testError && (
                        <p role="alert" className="text-xs text-danger-text">
                            {testError}
                        </p>
                    )}
                    <Button type="submit" variant="outline" size="sm" disabled={testing || !settings.effective_ready}>
                        {t('Enqueue / send test message', 'ارسال / ثبت پیام آزمایشی')}
                    </Button>
                </form>
            </div>
        </section>
    );
}

export default function Dashboard({
    overview,
    audit_logs,
    telegram_messaging,
    plans,
}: {
    overview: AdminOverview;
    audit_logs: SecurityAuditEntry[];
    telegram_messaging?: TelegramSystemMessagingSettings;
    plans?: UserPlanItem[];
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
                    <MetricCard title={t('Health', 'سلامت سامانه')} icon={Activity} tone="emerald">
                        <div className="flex items-center justify-between gap-2 text-xs">
                            <dt className="text-muted-foreground">{t('Database', 'پایگاه داده')}</dt>
                            <dd>
                                <Badge variant={overview.database_ok ? 'secondary' : 'destructive'}>
                                    {overview.database_ok ? t('Healthy', 'سالم') : t('Unavailable', 'قطع')}
                                </Badge>
                            </dd>
                        </div>
                        <MetricRow
                            label={t('DB latency', 'تاخیر دیتابیس')}
                            value={`${overview.database_latency_ms} ms`}
                            ltr
                        />
                        <div className="flex items-center justify-between gap-2 text-xs">
                            <dt className="text-muted-foreground">Redis</dt>
                            <dd>
                                <Badge
                                    variant={
                                        !overview.redis_configured
                                            ? 'outline'
                                            : overview.redis_ok
                                              ? 'secondary'
                                              : 'destructive'
                                    }
                                >
                                    {!overview.redis_configured
                                        ? t('Not configured', 'پیکربندی‌نشده')
                                        : overview.redis_ok
                                          ? t('Healthy', 'سالم')
                                          : t('Unreachable', 'ناموفق')}
                                </Badge>
                            </dd>
                        </div>
                        {overview.redis_latency_ms != null && (
                            <MetricRow
                                label={t('Redis latency', 'تاخیر ردیس')}
                                value={`${overview.redis_latency_ms} ms`}
                                ltr
                            />
                        )}
                        <div className="flex items-center justify-between gap-2 text-xs">
                            <dt className="text-muted-foreground">Reverb</dt>
                            <dd>
                                <Badge
                                    variant={
                                        !overview.reverb_configured
                                            ? 'outline'
                                            : overview.reverb_ok
                                              ? 'secondary'
                                              : 'destructive'
                                    }
                                >
                                    {!overview.reverb_configured
                                        ? t('Not configured', 'پیکربندی‌نشده')
                                        : overview.reverb_ok
                                          ? t('Healthy', 'سالم')
                                          : t('Unreachable', 'ناموفق')}
                                </Badge>
                            </dd>
                        </div>
                        {overview.reverb_latency_ms != null && (
                            <MetricRow
                                label={t('Reverb latency', 'تاخیر ریورب')}
                                value={`${overview.reverb_latency_ms} ms`}
                                ltr
                            />
                        )}
                        {typeof overview.host_load_1m === 'number' && Number.isFinite(overview.host_load_1m) && (
                            <MetricRow
                                label={t('Host CPU load (1m)', 'بار پردازنده (۱د)')}
                                value={overview.host_load_1m.toFixed(2)}
                                ltr
                            />
                        )}
                        {overview.host_mem_total_bytes != null && overview.host_mem_available_bytes != null && (
                            <MetricRow
                                label={t('Host RAM free', 'حافظه آزاد میزبان')}
                                value={`${formatStorageBytes(overview.host_mem_available_bytes)} / ${formatStorageBytes(overview.host_mem_total_bytes)}`}
                                ltr
                            />
                        )}
                    </MetricCard>

                    <MetricCard title={t('Users', 'کاربران')} icon={Users} tone="indigo">
                        <MetricRow label={t('Total', 'کل')} value={overview.users_total} />
                        <MetricRow label={t('Verified', 'تأییدشده')} value={overview.users_verified} />
                        <MetricRow label={t('Administrators', 'مدیران')} value={overview.users_administrators} />
                        <MetricRow label={t('Suspended', 'معلق')} value={overview.users_suspended} />
                    </MetricCard>

                    <MetricCard title={t('Telegram sessions', 'نشست‌های تلگرام')} icon={Send} tone="sky">
                        <MetricRow label={t('Total', 'کل')} value={overview.sessions_total} />
                        <MetricRow label={t('Authorized', 'مجاز')} value={overview.sessions_authorized} />
                        <MetricRow label={t('Pending', 'در انتظار')} value={overview.sessions_pending} />
                        <MetricRow label={t('Invalidated', 'نامعتبر')} value={overview.sessions_invalidated} />
                    </MetricCard>

                    <MetricCard title={t('Storage', 'ذخیره‌سازی')} icon={HardDrive} tone="amber">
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

                    <MetricCard title={t('Uploads', 'آپلودها')} icon={ArrowUpFromLine} tone="sky">
                        <MetricRow label={t('Queued', 'در صف')} value={overview.upload_queued} />
                        <MetricRow label={t('Active', 'در حال انجام')} value={overview.upload_active} />
                        <MetricRow
                            label={t('Retry waiting', 'در انتظار تلاش مجدد')}
                            value={overview.upload_retry_waiting}
                        />
                        <MetricRow label={t('Completed', 'تکمیل‌شده')} value={overview.upload_completed} />
                        <MetricRow label={t('Failed / cancelled', 'ناموفق / لغو')} value={overview.upload_failed} />
                    </MetricCard>

                    <MetricCard title={t('Downloads', 'دانلودها')} icon={ArrowDownToLine} tone="emerald">
                        <MetricRow label={t('Queued', 'در صف')} value={overview.download_queued} />
                        <MetricRow label={t('Ready cache', 'آماده در کش')} value={overview.download_ready} />
                        <MetricRow label={t('Failed', 'ناموفق')} value={overview.download_failed} />
                    </MetricCard>

                    <MetricCard title={t('Proxies', 'پروکسی‌ها')} icon={Wifi} tone="violet">
                        <MetricRow label={t('Total', 'کل')} value={overview.proxies_total} />
                        <MetricRow label={t('Enabled', 'فعال')} value={overview.proxies_enabled} />
                        <MetricRow
                            label={t('Probe failures (24h)', 'خطای بررسی (۲۴س)')}
                            value={overview.proxies_recent_probe_failures}
                        />
                    </MetricCard>

                    <MetricCard title={t('Jobs & workers', 'صف، ورکرها و گردش‌کار')} icon={Cpu} tone="orange">
                        <MetricRow label={t('Pending jobs', 'کارهای در صف')} value={overview.jobs_pending} />
                        <MetricRow
                            label={t('Reserved by workers', 'در حال اجرا توسط ورکر')}
                            value={overview.worker_reserved_jobs}
                        />
                        <MetricRow
                            label={t('Oldest queued age', 'سن قدیمی‌ترین کار')}
                            value={
                                overview.worker_oldest_pending_age_secs != null
                                    ? `${overview.worker_oldest_pending_age_secs} s`
                                    : '—'
                            }
                            ltr
                        />
                        <MetricRow label={t('Failed jobs', 'کارهای ناموفق')} value={overview.jobs_failed} />
                        <MetricRow label={t('Active workflows', 'گردش‌کارهای فعال')} value={overview.workflows_active} />
                        <MetricRow
                            label={t('Failed workflows', 'گردش‌کارهای ناموفق')}
                            value={overview.workflows_failed}
                        />
                    </MetricCard>

                    <MetricCard title={t('Spool & Storage Mesh', 'اسپول دیسک و شبکه Mesh')} icon={Server} tone="teal">
                        <MetricRow
                            label={t('Active reservations', 'رزروهای فعال اسپول')}
                            value={overview.spool_active_reservations}
                        />
                        <MetricRow
                            label={t('Reserved bytes', 'حجم رزروشده اسپول')}
                            value={formatStorageBytes(overview.spool_reserved_bytes)}
                            ltr
                        />
                        <MetricRow
                            label={t('Spool disk free', 'فضای آزاد دیسک اسپول')}
                            value={
                                overview.spool_disk_free_bytes != null
                                    ? formatStorageBytes(overview.spool_disk_free_bytes)
                                    : '—'
                            }
                            ltr
                        />
                        <MetricRow
                            label={t('Mesh devices online', 'دستگاه‌های آنلاین Mesh')}
                            value={overview.mesh_devices_online}
                        />
                        <MetricRow
                            label={t('Mesh P2P transfers', 'انتقال‌های فعال P2P')}
                            value={overview.mesh_transfers_active}
                        />
                    </MetricCard>
                </div>

                <MeshQosCard />

                {plans && <PlansLimitsSection plans={plans} />}

                {telegram_messaging && <TelegramMessagingCard settings={telegram_messaging} />}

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
