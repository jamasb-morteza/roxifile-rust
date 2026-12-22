import { Head, Link, router, useForm, usePage } from '@inertiajs/react';
import { Badge } from '@/components/ui/badge';
import { Button, buttonVariants } from '@/components/ui/button';
import { AccountField, AccountStatus, useAccountText } from '@/components/account/AccountFields';
import type { UserPlanItem } from '@/components/admin/PlansLimitsSection';
import { AppSelect } from '@/components/ui/select';
import { errorLabel, mutate } from '@/lib/catalog-ui';
import { useLocale } from '@/lib/ui-preferences';
import { useNavigationGuard } from '@/layouts/navigation-guard';
import { useState } from 'react';
import { toast } from '@ui-sdk/react/toast';

type EffectiveUserLimits = {
    plan_id: string | null;
    plan_slug: string;
    plan_name: string;
    max_telegram_connections: number;
    max_drives_per_connection: number;
    max_channel_drives: number;
    max_bot_connections: number;
    max_concurrent_uploads: number;
    has_overrides: boolean;
};

type UserLimitOverrides = {
    max_telegram_connections: number | null;
    max_drives_per_connection: number | null;
    max_channel_drives: number | null;
    max_bot_connections: number | null;
    max_concurrent_uploads: number | null;
};

type User = {
    id: string;
    name: string;
    email: string;
    verified: boolean;
    administrator: boolean;
    current: boolean;
    suspended?: boolean;
    plan_id?: string | null;
    plan_slug?: string;
    plan_name?: string;
    effective_limits?: EffectiveUserLimits;
    overrides?: UserLimitOverrides;
};

function parseNullableInt(raw: string): number | null {
    const trimmed = raw.trim();
    if (!trimmed) return null;
    const n = Number(trimmed);
    return Number.isFinite(n) ? Math.trunc(n) : null;
}

function UserRow({ user, plans }: { user: User; plans: UserPlanItem[] }) {
    const t = useAccountText();
    const locale = useLocale();
    const [editing, setEditing] = useState(false);
    const [suspendingOpen, setSuspendingOpen] = useState(false);
    const [suspendReason, setSuspendReason] = useState('');
    const [suspendPassword, setSuspendPassword] = useState('');
    const [suspendProcessing, setSuspendProcessing] = useState(false);
    const [suspendError, setSuspendError] = useState<string | null>(null);
    const [limitsOpen, setLimitsOpen] = useState(false);
    const [planDraft, setPlanDraft] = useState(user.plan_id ?? '');
    const [ovConns, setOvConns] = useState(
        user.overrides?.max_telegram_connections != null ? String(user.overrides.max_telegram_connections) : '',
    );
    const [ovDrives, setOvDrives] = useState(
        user.overrides?.max_drives_per_connection != null ? String(user.overrides.max_drives_per_connection) : '',
    );
    const [ovChannels, setOvChannels] = useState(
        user.overrides?.max_channel_drives != null ? String(user.overrides.max_channel_drives) : '',
    );
    const [ovBots, setOvBots] = useState(
        user.overrides?.max_bot_connections != null ? String(user.overrides.max_bot_connections) : '',
    );
    const [ovUploads, setOvUploads] = useState(
        user.overrides?.max_concurrent_uploads != null ? String(user.overrides.max_concurrent_uploads) : '',
    );
    const [limitsPassword, setLimitsPassword] = useState('');
    const [limitsProcessing, setLimitsProcessing] = useState(false);
    const [limitsError, setLimitsError] = useState<string | null>(null);
    const form = useForm({ name: user.name, verify: false, password: '' });
    useNavigationGuard(form.processing || suspendProcessing || limitsProcessing);
    const isSuspended = Boolean(user.suspended);
    const canEditLimits = plans.length > 0 && (!user.administrator || user.current);

    function resetLimitsDraft() {
        setPlanDraft(user.plan_id ?? '');
        setOvConns(
            user.overrides?.max_telegram_connections != null ? String(user.overrides.max_telegram_connections) : '',
        );
        setOvDrives(
            user.overrides?.max_drives_per_connection != null ? String(user.overrides.max_drives_per_connection) : '',
        );
        setOvChannels(user.overrides?.max_channel_drives != null ? String(user.overrides.max_channel_drives) : '');
        setOvBots(user.overrides?.max_bot_connections != null ? String(user.overrides.max_bot_connections) : '');
        setOvUploads(
            user.overrides?.max_concurrent_uploads != null ? String(user.overrides.max_concurrent_uploads) : '',
        );
        setLimitsPassword('');
        setLimitsError(null);
    }

    async function handleLimitsSubmit(event: React.FormEvent) {
        event.preventDefault();
        setLimitsError(null);
        setLimitsProcessing(true);
        try {
            await mutate('/admin/users/' + user.id + '/limits', 'PATCH', {
                plan_id: planDraft || null,
                max_telegram_connections: parseNullableInt(ovConns),
                max_drives_per_connection: parseNullableInt(ovDrives),
                max_channel_drives: parseNullableInt(ovChannels),
                max_bot_connections: parseNullableInt(ovBots),
                max_concurrent_uploads: parseNullableInt(ovUploads),
                password: limitsPassword,
            });
            setLimitsPassword('');
            setLimitsOpen(false);
            toast.success(t('Plan and limits updated.', 'پلن و محدودیت‌ها ذخیره شد.'));
            router.reload({ only: ['users', 'plans'] });
        } catch (error) {
            setLimitsPassword('');
            setLimitsError(errorLabel(error, locale));
        } finally {
            setLimitsProcessing(false);
        }
    }

    async function handleSuspensionSubmit(event: React.FormEvent) {
        event.preventDefault();
        setSuspendError(null);
        setSuspendProcessing(true);
        try {
            await mutate<{ suspended: boolean }>('/admin/users/' + user.id + '/suspension', 'PATCH', {
                suspend: !isSuspended,
                reason: !isSuspended && suspendReason.trim() ? suspendReason.trim() : null,
                password: suspendPassword,
            });
            setSuspendPassword('');
            setSuspendReason('');
            setSuspendingOpen(false);
            router.reload({ only: ['users'] });
        } catch (error) {
            setSuspendPassword('');
            setSuspendError(errorLabel(error, locale));
        } finally {
            setSuspendProcessing(false);
        }
    }

    return (
        <article className="space-y-2.5 border-b border-border/60 py-3 last:border-b-0">
            <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="min-w-0 space-y-0.5">
                    <p className="break-all text-[13px] font-medium">{user.name}</p>
                    <p dir="ltr" className="break-all text-start text-xs text-muted-foreground">
                        {user.email}
                    </p>
                    {user.effective_limits && (
                        <p className="text-[11px] text-muted-foreground tabular-nums">
                            {t('Limits', 'محدودیت‌ها')}: {user.effective_limits.max_telegram_connections}{' '}
                            {t('conn', 'اتصال')} · {user.effective_limits.max_drives_per_connection} {t('drv', 'درایو')}{' '}
                            · {user.effective_limits.max_channel_drives} {t('ch', 'کانال')} ·{' '}
                            {user.effective_limits.max_bot_connections} {t('bot', 'ربات')} ·{' '}
                            {user.effective_limits.max_concurrent_uploads} {t('up', 'آپلود')}
                        </p>
                    )}
                </div>
                <div className="flex flex-wrap items-center gap-2">
                    <Badge variant="outline">
                        {user.administrator ? t('Administrator', 'مدیر') : t('User', 'کاربر')}
                    </Badge>
                    {user.plan_name && (
                        <Badge variant="secondary" data-user-plan-badge={user.id}>
                            {user.plan_name}
                            {user.effective_limits?.has_overrides ? ` · ${t('Custom', 'سفارشی')}` : ''}
                        </Badge>
                    )}
                    <Badge variant="secondary">
                        {user.verified ? t('Verified', 'تأییدشده') : t('Unverified', 'تأییدنشده')}
                    </Badge>
                    {isSuspended && <Badge variant="destructive">{t('Suspended', 'معلق')}</Badge>}
                    {user.current && <Badge>{t('You', 'شما')}</Badge>}
                    {canEditLimits && (
                        <Button
                            variant="outline"
                            size="sm"
                            data-user-limits-btn={user.id}
                            onClick={() => {
                                setEditing(false);
                                setSuspendingOpen(false);
                                resetLimitsDraft();
                                setLimitsOpen(!limitsOpen);
                            }}
                            disabled={form.processing || suspendProcessing || limitsProcessing}
                        >
                            {limitsOpen ? t('Cancel', 'انصراف') : t('Plan & limits', 'پلن و محدودیت‌ها')}
                        </Button>
                    )}
                    {!user.administrator && !user.current && (
                        <>
                            <Button
                                variant="outline"
                                size="sm"
                                onClick={() => {
                                    form.setData({ name: user.name, verify: false, password: '' });
                                    setSuspendingOpen(false);
                                    setLimitsOpen(false);
                                    setEditing(!editing);
                                }}
                                disabled={form.processing || suspendProcessing || limitsProcessing}
                            >
                                {editing ? t('Cancel', 'انصراف') : t('Edit', 'ویرایش')}
                            </Button>
                            <Button
                                variant={isSuspended ? 'outline' : 'destructive'}
                                size="sm"
                                onClick={() => {
                                    setEditing(false);
                                    setLimitsOpen(false);
                                    setSuspendError(null);
                                    setSuspendPassword('');
                                    setSuspendReason('');
                                    setSuspendingOpen(!suspendingOpen);
                                }}
                                disabled={form.processing || suspendProcessing || limitsProcessing}
                            >
                                {suspendingOpen
                                    ? t('Cancel', 'انصراف')
                                    : isSuspended
                                      ? t('Unsuspend', 'رفع تعلیق')
                                      : t('Suspend', 'تعلیق')}
                            </Button>
                        </>
                    )}
                </div>
            </div>
            {editing && (
                <form
                    className="max-w-md space-y-3 rounded-md border p-4"
                    onSubmit={(event) => {
                        event.preventDefault();
                        form.patch('/admin/users/' + user.id, {
                            preserveScroll: true,
                            onSuccess: () => {
                                form.reset('password');
                                setEditing(false);
                            },
                            onError: () => form.reset('password'),
                        });
                    }}
                >
                    <AccountField
                        id={'name-' + user.id}
                        label={t('Name', 'نام')}
                        name="name"
                        value={form.data.name}
                        onChange={(event) => form.setData('name', event.target.value)}
                        required
                        maxLength={255}
                        error={form.errors.name}
                    />
                    {!user.verified && (
                        <label className="flex items-center gap-2 text-sm">
                            <input
                                type="checkbox"
                                checked={form.data.verify}
                                onChange={(event) => form.setData('verify', event.target.checked)}
                            />
                            {t('Manually verify email', 'تأیید دستی ایمیل')}
                        </label>
                    )}
                    <AccountField
                        id={'password-' + user.id}
                        label={t('Your current administrator password', 'رمز عبور فعلی مدیر')}
                        name="password"
                        type="password"
                        autoComplete="current-password"
                        value={form.data.password}
                        onChange={(event) => form.setData('password', event.target.value)}
                        required
                        error={form.errors.password}
                    />
                    <Button type="submit" disabled={form.processing}>
                        {t('Save changes', 'ذخیره تغییرات')}
                    </Button>
                </form>
            )}
            {limitsOpen && (
                <form
                    className="max-w-xl space-y-3 rounded-md border bg-muted/15 p-4"
                    data-user-limits-form={user.id}
                    onSubmit={(e) => void handleLimitsSubmit(e)}
                >
                    <div className="space-y-1.5">
                        <label htmlFor={'user-plan-' + user.id} className="text-xs font-medium">
                            {t('Assigned plan', 'پلن اختصاص‌یافته')}
                        </label>
                        <AppSelect
                            id={'user-plan-' + user.id}
                            aria-label={t('Assigned plan', 'پلن اختصاص‌یافته')}
                            value={planDraft}
                            onValueChange={setPlanDraft}
                            options={[
                                { value: '', label: t('Default plan', 'پلن پیش‌فرض') },
                                ...plans.map((p) => ({
                                    value: p.id,
                                    label: `${p.name} (${p.slug})`,
                                })),
                            ]}
                        />
                    </div>
                    <p className="text-[11px] text-muted-foreground">
                        {t(
                            'Optional per-user overrides (leave blank to inherit from plan).',
                            'مقادیر سفارشی اختیاری برای این کاربر (برای پیروی از پلن خالی بگذارید).',
                        )}
                    </p>
                    <div className="grid grid-cols-2 gap-2.5 sm:grid-cols-3">
                        <AccountField
                            id={'ov-conns-' + user.id}
                            label={t('Connections', 'اتصال‌ها')}
                            name="max_telegram_connections"
                            type="number"
                            min={0}
                            max={1000}
                            dir="ltr"
                            value={ovConns}
                            onChange={(e) => setOvConns(e.target.value)}
                        />
                        <AccountField
                            id={'ov-drives-' + user.id}
                            label={t('Drives/conn', 'درایو/اتصال')}
                            name="max_drives_per_connection"
                            type="number"
                            min={0}
                            max={1000}
                            dir="ltr"
                            value={ovDrives}
                            onChange={(e) => setOvDrives(e.target.value)}
                        />
                        <AccountField
                            id={'ov-channels-' + user.id}
                            label={t('Channels', 'کانال‌ها')}
                            name="max_channel_drives"
                            type="number"
                            min={0}
                            max={1000}
                            dir="ltr"
                            value={ovChannels}
                            onChange={(e) => setOvChannels(e.target.value)}
                        />
                        <AccountField
                            id={'ov-bots-' + user.id}
                            label={t('Bots', 'ربات‌ها')}
                            name="max_bot_connections"
                            type="number"
                            min={0}
                            max={1000}
                            dir="ltr"
                            value={ovBots}
                            onChange={(e) => setOvBots(e.target.value)}
                        />
                        <AccountField
                            id={'ov-uploads-' + user.id}
                            label={t('Concurrent uploads', 'آپلود هم‌زمان')}
                            name="max_concurrent_uploads"
                            type="number"
                            min={1}
                            max={1000}
                            dir="ltr"
                            value={ovUploads}
                            onChange={(e) => setOvUploads(e.target.value)}
                        />
                    </div>
                    <AccountField
                        id={'limits-password-' + user.id}
                        label={t('Your current administrator password', 'رمز عبور فعلی مدیر')}
                        name="password"
                        type="password"
                        autoComplete="current-password"
                        value={limitsPassword}
                        onChange={(e) => setLimitsPassword(e.target.value)}
                        required
                        error={limitsError ?? undefined}
                    />
                    <Button type="submit" size="sm" disabled={limitsProcessing} loading={limitsProcessing}>
                        {t('Save plan & limits', 'ذخیره پلن و محدودیت‌ها')}
                    </Button>
                </form>
            )}
            {suspendingOpen && (
                <form
                    className="max-w-md space-y-3 rounded-md border p-4"
                    onSubmit={(e) => void handleSuspensionSubmit(e)}
                >
                    {!isSuspended && (
                        <AccountField
                            id={'suspend-reason-' + user.id}
                            label={t('Suspension reason (optional)', 'دلیل تعلیق (اختیاری)')}
                            name="reason"
                            value={suspendReason}
                            onChange={(event) => setSuspendReason(event.target.value)}
                            maxLength={255}
                        />
                    )}
                    <AccountField
                        id={'suspend-password-' + user.id}
                        label={t('Your current administrator password', 'رمز عبور فعلی مدیر')}
                        name="password"
                        type="password"
                        autoComplete="current-password"
                        value={suspendPassword}
                        onChange={(event) => setSuspendPassword(event.target.value)}
                        required
                        error={suspendError ?? undefined}
                    />
                    <Button
                        type="submit"
                        variant={isSuspended ? 'default' : 'destructive'}
                        disabled={suspendProcessing}
                    >
                        {isSuspended
                            ? t('Confirm unsuspension', 'تأیید رفع تعلیق')
                            : t('Confirm suspension', 'تأیید تعلیق')}
                    </Button>
                </form>
            )}
        </article>
    );
}

export default function Users({
    users,
    next,
    plans = [],
}: {
    users: User[];
    next: string | null;
    plans?: UserPlanItem[];
}) {
    const t = useAccountText();
    const locale = useLocale();
    const {
        props: { status },
        url,
    } = usePage();
    const after = new URLSearchParams(url.split('?')[1]).has('after');
    return (
        <main lang={locale} dir={locale === 'fa' ? 'rtl' : 'ltr'} className="min-h-full">
            <Head title={t('User management', 'مدیریت کاربران')} />
            <div className="workspace-frame workspace-page">
                <header className="workspace-heading">
                    <div className="min-w-0 space-y-1">
                        <h1 className="page-title">{t('User management', 'مدیریت کاربران')}</h1>
                        <p className="text-sm text-muted-foreground">
                            {t(
                                'Review accounts and manually verify ordinary users.',
                                'حساب‌ها را بررسی کنید و کاربران عادی را دستی تأیید کنید.',
                            )}
                        </p>
                    </div>
                    <nav
                        aria-label={t('Administration sections', 'بخش‌های مدیریت')}
                        className="flex items-center gap-1.5"
                    >
                        <Link href="/admin" className={buttonVariants({ variant: 'outline', size: 'sm' })}>
                            {t('Overview', 'نمای کلی')}
                        </Link>
                        <Link
                            href="/admin/users"
                            aria-current="page"
                            className={buttonVariants({ variant: 'secondary', size: 'sm' })}
                        >
                            {t('Users', 'کاربران')}
                        </Link>
                    </nav>
                </header>
                <AccountStatus status={status} />
                <section aria-label={t('Users', 'کاربران')} className="border-t pt-3">
                    {users.map((user) => (
                        <UserRow key={user.id} user={user} plans={plans} />
                    ))}
                    {users.length === 0 && (
                        <p className="text-sm text-muted-foreground">
                            {t('No accounts on this page.', 'حسابی در این صفحه نیست.')}
                        </p>
                    )}
                    {(after || next) && (
                        <div className="flex flex-wrap gap-2 pt-3">
                            {after && (
                                <Link href="/admin/users" className={buttonVariants({ variant: 'ghost', size: 'sm' })}>
                                    {t('First page', 'صفحه اول')}
                                </Link>
                            )}
                            {next && (
                                <Link
                                    href={'/admin/users?after=' + encodeURIComponent(next)}
                                    className={buttonVariants({ variant: 'outline', size: 'sm' })}
                                >
                                    {t('Next page', 'صفحه بعد')}
                                </Link>
                            )}
                        </div>
                    )}
                </section>
            </div>
        </main>
    );
}
