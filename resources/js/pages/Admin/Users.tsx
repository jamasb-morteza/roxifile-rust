import { Head, Link, router, useForm, usePage } from '@inertiajs/react';
import { Badge } from '@/components/ui/badge';
import { Button, buttonVariants } from '@/components/ui/button';
import { AccountField, AccountStatus, useAccountText } from '@/components/account/AccountFields';
import { errorLabel, mutate } from '@/lib/catalog-ui';
import { useLocale } from '@/lib/ui-preferences';
import { useNavigationGuard } from '@/layouts/navigation-guard';
import { useState } from 'react';

type User = {
    id: string;
    name: string;
    email: string;
    verified: boolean;
    administrator: boolean;
    current: boolean;
    suspended?: boolean;
};

function UserRow({ user }: { user: User }) {
    const t = useAccountText();
    const locale = useLocale();
    const [editing, setEditing] = useState(false);
    const [suspendingOpen, setSuspendingOpen] = useState(false);
    const [suspendReason, setSuspendReason] = useState('');
    const [suspendPassword, setSuspendPassword] = useState('');
    const [suspendProcessing, setSuspendProcessing] = useState(false);
    const [suspendError, setSuspendError] = useState<string | null>(null);
    const form = useForm({ name: user.name, verify: false, password: '' });
    useNavigationGuard(form.processing || suspendProcessing);
    const isSuspended = Boolean(user.suspended);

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
                <div className="min-w-0">
                    <p className="break-all text-[13px] font-medium">{user.name}</p>
                    <p dir="ltr" className="break-all text-start text-xs text-muted-foreground">
                        {user.email}
                    </p>
                </div>
                <div className="flex flex-wrap items-center gap-2">
                    <Badge variant="outline">
                        {user.administrator ? t('Administrator', 'مدیر') : t('User', 'کاربر')}
                    </Badge>
                    <Badge variant="secondary">
                        {user.verified ? t('Verified', 'تأییدشده') : t('Unverified', 'تأییدنشده')}
                    </Badge>
                    {isSuspended && <Badge variant="destructive">{t('Suspended', 'معلق')}</Badge>}
                    {user.current && <Badge>{t('You', 'شما')}</Badge>}
                    {!user.administrator && !user.current && (
                        <>
                            <Button
                                variant="outline"
                                size="sm"
                                onClick={() => {
                                    form.setData({ name: user.name, verify: false, password: '' });
                                    setSuspendingOpen(false);
                                    setEditing(!editing);
                                }}
                                disabled={form.processing || suspendProcessing}
                            >
                                {editing ? t('Cancel', 'انصراف') : t('Edit', 'ویرایش')}
                            </Button>
                            <Button
                                variant={isSuspended ? 'outline' : 'destructive'}
                                size="sm"
                                onClick={() => {
                                    setEditing(false);
                                    setSuspendError(null);
                                    setSuspendPassword('');
                                    setSuspendReason('');
                                    setSuspendingOpen(!suspendingOpen);
                                }}
                                disabled={form.processing || suspendProcessing}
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

export default function Users({ users, next }: { users: User[]; next: string | null }) {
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
                        <UserRow key={user.id} user={user} />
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
