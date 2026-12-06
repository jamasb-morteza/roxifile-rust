import { StorageUsage, AdvancedSettings } from '@/components/account/StorageSettings';
import { SlidersHorizontal, Database } from 'lucide-react';
import { Button, buttonVariants } from '@/components/ui/button';
import { Badge } from '@/components/ui/badge';
import { Card, CardContent, CardDescription, CardHeader } from '@/components/ui/card';
import { AccountField, AccountStatus, useAccountText } from '@/components/account/AccountFields';
import { Head, Form, Link, usePage } from '@inertiajs/react';
import { KeyRound, Laptop, LockKeyhole, ShieldCheck, UserRound, HardDrive, LogOut } from 'lucide-react';
import { useState } from 'react';
import { clearOfflineOwner } from '../../lib/offline-pins';
import { useLocale } from '../../lib/ui-preferences';
import { useNavigationGuard } from '../../layouts/navigation-guard';

interface WebSession {
    current: boolean;
    ip_address: string | null;
    user_agent: string | null;
    last_activity_unix: string;
}
interface TelegramConnection {
    id: string;
    kind: string;
    state: string;
    account_id: string | null;
    home_dc: number | null;
    in_use: boolean;
}
interface Props {
    name: string;
    email: string;
    verified: boolean;
    session_inventory_supported: boolean;
    sessions: WebSession[];
    telegram_connections: TelegramConnection[];
}
type Section = 'profile' | 'password' | 'confirmation' | 'sessions' | 'connections' | 'storage' | 'advanced';

export default function AccountSettings({
    name,
    email,
    verified,
    session_inventory_supported,
    sessions,
    telegram_connections,
}: Props) {
    const { status } = usePage().props;
    const t = useAccountText();
    const locale = useLocale();
    const [section, setSection] = useState<Section>('profile');
    const [pending, setPending] = useState(false);
    useNavigationGuard(pending);
    const lifecycle = { onStart: () => setPending(true), onFinish: () => setPending(false) };
    const sections = [
        {
            id: 'profile',
            title: t('Profile', 'پروفایل'),
            icon: UserRound,
            description: t('Manage your name and email verification.', 'نام و تأیید ایمیل حساب خود را مدیریت کنید.'),
        },
        {
            id: 'password',
            title: t('Password', 'رمز عبور'),
            icon: KeyRound,
            description: t(
                'Change your password and protect your account.',
                'رمز عبور را تغییر دهید و از حساب خود محافظت کنید.',
            ),
        },
        {
            id: 'confirmation',
            title: t('Sensitive operations', 'عملیات حساس'),
            icon: ShieldCheck,
            description: t('Confirm your password for five minutes.', 'رمز عبور را برای پنج دقیقه تأیید کنید.'),
        },
        {
            id: 'sessions',
            title: t('Devices & sessions', 'دستگاه‌ها و نشست‌ها'),
            icon: Laptop,
            description: t(
                'Review recent sessions and sign out other devices.',
                'نشست‌های اخیر را بررسی و دستگاه‌های دیگر را خارج کنید.',
            ),
        },
        {
            id: 'storage',
            title: t('Storage usage', 'مصرف فضای ذخیره‌سازی'),
            icon: Database,
            description: t('Review your quota and reserved storage.', 'سهمیه و فضای رزروشده را بررسی کنید.'),
        },
        {
            id: 'connections',
            title: t('Storage connections', 'اتصال‌های ذخیره‌سازی'),
            icon: HardDrive,
            description: t(
                'Review your linked Telegram storage accounts.',
                'حساب‌های تلگرام متصل به فضای ذخیره‌سازی را بررسی کنید.',
            ),
        },
        {
            id: 'advanced',
            title: t('Advanced settings', 'تنظیمات پیشرفته'),
            icon: SlidersHorizontal,
            description: t(
                'Browser preferences and offline storage limits.',
                'تنظیمات مرورگر و محدودیت‌های فضای آفلاین.',
            ),
        },
    ] as const;
    const selected = sections.find((item) => item.id === section)!;
    const passwordLabel = t('Current password', 'رمز عبور فعلی');
    function connectionState(state: string) {
        const labels: Record<string, [string, string]> = {
            pending: ['Pending', 'در انتظار'],
            authorized: ['Authorized', 'مجاز'],
            invalidated: ['Invalidated', 'باطل‌شده'],
            invalid_session: ['Invalid session', 'نشست نامعتبر'],
        };
        return labels[state] ? t(...labels[state]) : state;
    }

    return (
        <main
            lang={locale}
            dir={locale === 'fa' ? 'rtl' : 'ltr'}
            className="min-h-full bg-background p-4 text-foreground sm:p-6"
        >
            <Head title={t('Account settings', 'تنظیمات حساب')} />
            <div className="mx-auto max-w-5xl space-y-6">
                <header className="flex flex-wrap items-start justify-between gap-3">
                    <div className="space-y-1">
                        <h1 className="text-xl font-semibold">{t('Account settings', 'تنظیمات حساب')}</h1>
                        <p className="text-sm text-muted-foreground">
                            {t('Account security and personal preferences', 'امنیت حساب و تنظیمات شخصی')}
                        </p>
                    </div>
                    <Link
                        href="/logout"
                        method="post"
                        as="button"
                        disabled={pending}
                        onClick={clearOfflineOwner}
                        className={buttonVariants({ variant: 'outline', size: 'sm' })}
                    >
                        <LogOut aria-hidden="true" />
                        {t('Sign out', 'خروج')}
                    </Link>
                </header>
                <AccountStatus status={status} />
                <div className="grid min-w-0 gap-4 md:grid-cols-[12rem_minmax(0,1fr)]">
                    <nav
                        aria-label={t('Account sections', 'بخش‌های حساب')}
                        className="flex flex-wrap gap-1 self-start md:flex-col"
                    >
                        {sections.map(({ id, title, icon: Icon }) => (
                            <Button
                                key={id}
                                type="button"
                                variant={id === section ? 'secondary' : 'ghost'}
                                size="sm"
                                aria-pressed={id === section}
                                disabled={pending}
                                onClick={() => setSection(id)}
                                className="justify-start whitespace-normal text-start"
                            >
                                <Icon aria-hidden="true" />
                                {title}
                            </Button>
                        ))}
                    </nav>
                    <Card className="min-w-0 gap-5 shadow-none">
                        <CardHeader>
                            <h2 className="font-semibold">{selected.title}</h2>
                            <CardDescription>{selected.description}</CardDescription>
                        </CardHeader>
                        <CardContent className="min-w-0 space-y-5">
                            {section === 'profile' && (
                                <>
                                    <div className="space-y-2">
                                        <p className="text-sm font-medium">{t('Email', 'ایمیل')}</p>
                                        <div className="flex flex-wrap items-center gap-2">
                                            <span dir="ltr" className="min-w-0 break-all text-sm">
                                                {email}
                                            </span>
                                            {verified ? (
                                                <Badge variant="secondary">{t('Verified', 'تأییدشده')}</Badge>
                                            ) : (
                                                <Link
                                                    href="/verify-email"
                                                    className={buttonVariants({ variant: 'outline', size: 'sm' })}
                                                >
                                                    {t('Verify email', 'تأیید ایمیل')}
                                                </Link>
                                            )}
                                        </div>
                                    </div>
                                    <Form action="/account/profile" method="patch" {...lifecycle}>
                                        {({ errors, processing }) => (
                                            <div className="max-w-sm space-y-4">
                                                <AccountField
                                                    id="profile-name"
                                                    label={t('Name', 'نام')}
                                                    name="name"
                                                    defaultValue={name}
                                                    required
                                                    maxLength={255}
                                                    autoComplete="name"
                                                    error={errors.name}
                                                />
                                                <Button type="submit" disabled={processing}>
                                                    {t('Save profile', 'ذخیره پروفایل')}
                                                </Button>
                                            </div>
                                        )}
                                    </Form>
                                </>
                            )}
                            {section === 'password' && (
                                <Form action="/account/password" method="put" resetOnSuccess {...lifecycle}>
                                    {({ errors, processing }) => (
                                        <div className="max-w-sm space-y-4">
                                            <AccountField
                                                id="change-current"
                                                label={passwordLabel}
                                                name="current_password"
                                                type="password"
                                                autoComplete="current-password"
                                                required
                                                error={errors.current_password}
                                            />
                                            <AccountField
                                                id="change-new"
                                                label={t('New password', 'رمز عبور جدید')}
                                                name="password"
                                                type="password"
                                                autoComplete="new-password"
                                                required
                                                error={errors.password}
                                            />
                                            <AccountField
                                                id="change-confirm"
                                                label={t('Confirm new password', 'تکرار رمز عبور جدید')}
                                                name="password_confirmation"
                                                type="password"
                                                autoComplete="new-password"
                                                required
                                                error={errors.password_confirmation}
                                            />
                                            <p className="text-sm text-muted-foreground">
                                                {t(
                                                    'Changing your password signs out other devices.',
                                                    'تغییر رمز عبور باعث خروج دستگاه‌های دیگر می‌شود.',
                                                )}
                                            </p>
                                            <Button type="submit" disabled={processing}>
                                                {t('Change password', 'تغییر رمز عبور')}
                                            </Button>
                                        </div>
                                    )}
                                </Form>
                            )}
                            {section === 'confirmation' && (
                                <Form action="/account/confirm-password" method="post" resetOnSuccess {...lifecycle}>
                                    {({ errors, processing }) => (
                                        <div className="max-w-sm space-y-4">
                                            <AccountField
                                                id="step-up-password"
                                                label={passwordLabel}
                                                name="password"
                                                type="password"
                                                autoComplete="current-password"
                                                required
                                                error={errors.password}
                                            />
                                            <Button type="submit" disabled={processing}>
                                                <LockKeyhole aria-hidden="true" />
                                                {t('Confirm for five minutes', 'تأیید برای پنج دقیقه')}
                                            </Button>
                                        </div>
                                    )}
                                </Form>
                            )}
                            {section === 'sessions' && (
                                <>
                                    <div className="space-y-3">
                                        {session_inventory_supported ? (
                                            <p className="text-sm text-muted-foreground">
                                                {t(
                                                    'Showing up to 25 recent sessions.',
                                                    'حداکثر ۲۵ نشست اخیر نمایش داده می‌شود.',
                                                )}
                                            </p>
                                        ) : (
                                            <p className="text-sm text-muted-foreground">
                                                {t(
                                                    'Session details are available with the default database session table.',
                                                    'جزئیات نشست‌ها با جدول پیش‌فرض نشست دیتابیس در دسترس است.',
                                                )}
                                            </p>
                                        )}
                                        {session_inventory_supported &&
                                            (sessions.length === 0 ? (
                                                <p className="text-sm text-muted-foreground">
                                                    {t('No active sessions found.', 'نشست فعالی یافت نشد.')}
                                                </p>
                                            ) : (
                                                <ul className="divide-y rounded-md border">
                                                    {sessions.map((session, index) => (
                                                        <li
                                                            key={session.last_activity_unix + '-' + index}
                                                            className="flex min-w-0 gap-3 p-3"
                                                        >
                                                            <Laptop
                                                                className="mt-1 size-4 shrink-0 text-muted-foreground"
                                                                aria-hidden="true"
                                                            />
                                                            <div className="min-w-0 space-y-1 text-sm">
                                                                <p className="font-medium">
                                                                    {session.current
                                                                        ? t('Current device', 'دستگاه فعلی')
                                                                        : t('Other device', 'دستگاه دیگر')}
                                                                </p>
                                                                <p
                                                                    className="break-all text-muted-foreground"
                                                                    dir="auto"
                                                                >
                                                                    {session.user_agent ||
                                                                        t('Unknown browser', 'مرورگر نامشخص')}{' '}
                                                                    ·{' '}
                                                                    {session.ip_address ||
                                                                        t('Unknown address', 'آدرس نامشخص')}
                                                                </p>
                                                                <p className="text-xs text-muted-foreground">
                                                                    {t('Last active', 'آخرین فعالیت')}{' '}
                                                                    {new Date(
                                                                        Number(session.last_activity_unix) * 1000,
                                                                    ).toLocaleString(locale === 'fa' ? 'fa-IR' : 'en')}
                                                                </p>
                                                            </div>
                                                        </li>
                                                    ))}
                                                </ul>
                                            ))}
                                    </div>
                                    <div className="space-y-4 border-t pt-4">
                                        <h3 className="font-medium">
                                            {t('Sign out other devices', 'خروج از دستگاه‌های دیگر')}
                                        </h3>
                                        <p className="text-sm text-muted-foreground">
                                            {t(
                                                'This invalidates other sessions and remembered logins. Your current session stays active.',
                                                'نشست‌ها و ورودهای ذخیره‌شده دیگر باطل می‌شوند. نشست فعلی فعال می‌ماند.',
                                            )}
                                        </p>
                                        <Form
                                            action="/account/revoke-other-sessions"
                                            method="post"
                                            resetOnSuccess
                                            {...lifecycle}
                                        >
                                            {({ errors, processing }) => (
                                                <div className="max-w-sm space-y-4">
                                                    <AccountField
                                                        id="revoke-password"
                                                        label={passwordLabel}
                                                        name="password"
                                                        type="password"
                                                        autoComplete="current-password"
                                                        required
                                                        error={errors.password}
                                                    />
                                                    <Button type="submit" variant="destructive" disabled={processing}>
                                                        {t('Sign out other devices', 'خروج از دستگاه‌های دیگر')}
                                                    </Button>
                                                </div>
                                            )}
                                        </Form>
                                    </div>
                                </>
                            )}
                            {section === 'storage' && <StorageUsage />}
                            {section === 'advanced' && <AdvancedSettings />}
                            {section === 'connections' && (
                                <>
                                    <p className="text-sm text-muted-foreground">
                                        {t(
                                            'Connection setup is managed from the command line in this release.',
                                            'در این نسخه راه‌اندازی اتصال‌ها از طریق خط فرمان انجام می‌شود.',
                                        )}
                                    </p>
                                    {telegram_connections.length === 0 ? (
                                        <p className="text-sm text-muted-foreground">
                                            {t('No connections are linked.', 'اتصالی ثبت نشده است.')}
                                        </p>
                                    ) : (
                                        <ul className="divide-y rounded-md border">
                                            {telegram_connections.map((connection) => (
                                                <li key={connection.id} className="min-w-0 space-y-2 p-3 text-sm">
                                                    <div className="flex flex-wrap items-center gap-2">
                                                        <span className="font-medium">
                                                            {connection.kind === 'personal'
                                                                ? t('Personal account', 'حساب شخصی')
                                                                : t('Bot connection', 'اتصال ربات')}{' '}
                                                            <bdi>#{connection.id}</bdi>
                                                        </span>
                                                        <Badge variant="secondary">
                                                            {connectionState(connection.state)}
                                                        </Badge>
                                                        {connection.in_use && (
                                                            <Badge variant="outline">
                                                                {t('In use', 'در حال استفاده')}
                                                            </Badge>
                                                        )}
                                                    </div>
                                                    <details className="text-muted-foreground">
                                                        <summary className="cursor-pointer">
                                                            {t('Connection details', 'جزئیات اتصال')}
                                                        </summary>
                                                        {connection.account_id && (
                                                            <p className="mt-2 break-all">
                                                                {t('Telegram account', 'حساب تلگرام')}:{' '}
                                                                <bdi>{connection.account_id}</bdi>
                                                            </p>
                                                        )}
                                                        {connection.home_dc !== null && (
                                                            <p>
                                                                {t('Verified home DC', 'دیتاسنتر تأییدشده')}:{' '}
                                                                {connection.home_dc}
                                                            </p>
                                                        )}
                                                    </details>
                                                </li>
                                            ))}
                                        </ul>
                                    )}
                                </>
                            )}
                        </CardContent>
                    </Card>
                </div>
            </div>
        </main>
    );
}
