import { DeviceKeysSection } from '@/components/account/DeviceKeysSection';
import { VaultSection } from '@/components/account/VaultSection';
import { PasskeysSection } from '@/components/account/PasskeysSection';
import { TelegramLoginWidget, TelegramOtpLinkForm } from '@/components/account/SocialAuthSection';
import { StorageUsage, AdvancedSettings } from '@/components/account/StorageSettings';
import { TwoFactorSection } from '@/components/account/TwoFactorSection';
import { SlidersHorizontal, Database, Fingerprint } from 'lucide-react';
import { Button, buttonVariants } from '@/components/ui/button';
import { Badge } from '@/components/ui/badge';
import { AccountField, AccountStatus, useAccountText } from '@/components/account/AccountFields';
import { Head, Form, Link, usePage } from '@inertiajs/react';
import { KeyRound, Laptop, LockKeyhole, ShieldCheck, UserRound, HardDrive } from 'lucide-react';
import { useState } from 'react';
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
interface TelegramIdentity {
    telegram_user_id: string | null;
    username: string | null;
    first_name: string;
}
interface Props {
    name: string;
    email: string;
    verified: boolean;
    session_inventory_supported: boolean;
    sessions: WebSession[];
    telegram_connections: TelegramConnection[];
    telegram_identity?: TelegramIdentity | null;
    telegram_bot_username?: string | null;
    telegram_code_enabled?: boolean;
    owner_id?: string;
}
type Section =
    | 'profile'
    | 'password'
    | 'two_factor'
    | 'confirmation'
    | 'sessions'
    | 'device_keys'
    | 'vault'
    | 'connections'
    | 'storage'
    | 'advanced';

export default function AccountSettings({
    name,
    email,
    verified,
    session_inventory_supported,
    sessions,
    telegram_connections,
    telegram_identity,
    telegram_bot_username,
    telegram_code_enabled,
    owner_id,
}: Props) {
    const {
        props: { status },
        url,
    } = usePage();
    const t = useAccountText();
    const locale = useLocale();
    const [section, setSection] = useState<Section>(() =>
        new URLSearchParams(url.split('?')[1]).get('section') === 'connections' ? 'connections' : 'profile',
    );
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
            id: 'two_factor',
            title: t('Two-factor auth', 'تایید دومرحله‌ای'),
            icon: ShieldCheck,
            description: t(
                'Authenticator app (TOTP) and single-use recovery codes.',
                'برنامه Authenticator و کدهای بازیابی یک‌بارمصرف.',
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
            id: 'device_keys',
            title: t('Device keys', 'کلیدهای دستگاه'),
            icon: Fingerprint,
            description: t(
                'Manage encryption device keys and trusted recipients.',
                'مدیریت کلیدهای رمزنگاری دستگاه و گیرندگان مورد اعتماد.',
            ),
        },
        {
            id: 'vault',
            title: t('Encrypted vault', 'Vault رمزنگاری‌شده'),
            icon: LockKeyhole,
            description: t(
                'Create, unlock and recover your client-side encryption vault.',
                'ساخت، باز کردن و بازیابی Vault رمزنگاری سمت کاربر.',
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
            title: t('Telegram connections', 'اتصال‌های تلگرام'),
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
        <main lang={locale} dir={locale === 'fa' ? 'rtl' : 'ltr'} className="min-h-full">
            <Head title={t('Account settings', 'تنظیمات حساب')} />
            <div className="workspace-frame workspace-page">
                <header className="workspace-heading">
                    <div className="min-w-0 space-y-0.5">
                        <h1 className="page-title">{t('Account settings', 'تنظیمات حساب')}</h1>
                        <p className="text-xs text-muted-foreground">
                            {t('Account security and personal preferences', 'امنیت حساب و تنظیمات شخصی')}
                        </p>
                    </div>
                </header>
                <AccountStatus status={status} />
                <div className="grid min-w-0 gap-3 md:grid-cols-[11.5rem_minmax(0,1fr)]">
                    <nav
                        aria-label={t('Account sections', 'بخش‌های حساب')}
                        className="flex flex-wrap gap-0.5 self-start md:flex-col"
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
                                className="h-8 justify-start gap-2 whitespace-normal px-2.5 text-start text-[13px]"
                            >
                                <Icon className="size-3.5 shrink-0 opacity-80" aria-hidden="true" />
                                {title}
                            </Button>
                        ))}
                    </nav>
                    <section className="min-w-0 space-y-3 border-t border-border/75 pt-3 md:border-t-0 md:border-s md:pt-0 md:ps-4">
                        <header className="space-y-0.5 border-b border-border/60 pb-2.5">
                            <h2 className="text-sm font-semibold">{selected.title}</h2>
                            <p className="text-xs text-muted-foreground">{selected.description}</p>
                        </header>
                        <div key={section} className="page-enter min-w-0 space-y-4">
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
                                    <div className="space-y-2 border-t border-border/60 pt-3">
                                        <p className="text-sm font-medium">
                                            {t('Telegram authentication', 'احراز هویت تلگرام')}
                                        </p>
                                        {telegram_identity ? (
                                            <div className="flex flex-wrap items-center gap-2 text-sm">
                                                <span>{telegram_identity.first_name}</span>
                                                {telegram_identity.username && (
                                                    <span dir="ltr" className="text-muted-foreground">
                                                        @{telegram_identity.username}
                                                    </span>
                                                )}
                                                {telegram_identity.telegram_user_id && (
                                                    <span dir="ltr" className="text-xs text-muted-foreground">
                                                        #{telegram_identity.telegram_user_id}
                                                    </span>
                                                )}
                                                <Badge variant="secondary">{t('Linked', 'متصل')}</Badge>
                                            </div>
                                        ) : telegram_bot_username || telegram_code_enabled ? (
                                            <div className="space-y-3">
                                                <p className="text-xs text-muted-foreground">
                                                    {t(
                                                        'Link your Telegram account using the widget or a direct OTP verification code.',
                                                        'حساب تلگرام خود را با ویجت تلگرام یا کد تأیید مستقیم OTP متصل کنید.',
                                                    )}
                                                </p>
                                                {telegram_bot_username && (
                                                    <TelegramLoginWidget
                                                        botUsername={telegram_bot_username}
                                                        endpoint="/account/telegram/link"
                                                        size="medium"
                                                        onPendingChange={setPending}
                                                    />
                                                )}
                                                {telegram_code_enabled && (
                                                    <TelegramOtpLinkForm onPendingChange={setPending} />
                                                )}
                                            </div>
                                        ) : (
                                            <p className="text-xs text-muted-foreground">
                                                {t(
                                                    'Telegram login is not configured on this server.',
                                                    'ورود با تلگرام در این سرور پیکربندی نشده است.',
                                                )}
                                            </p>
                                        )}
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
                            {section === 'two_factor' && (
                                <div className="space-y-6">
                                    <TwoFactorSection onPendingChange={setPending} />
                                    <PasskeysSection onPendingChange={setPending} />
                                </div>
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
                            {section === 'device_keys' && <DeviceKeysSection ownerId={owner_id} />}
                            {section === 'vault' && <VaultSection ownerId={owner_id} />}
                            {section === 'storage' && <StorageUsage />}
                            {section === 'advanced' && <AdvancedSettings />}
                            {section === 'connections' && (
                                <>
                                    <p className="text-sm text-muted-foreground">
                                        {t(
                                            'Add a personal connection here. After the server operator authorizes it, choose it in Files → Upload → Storage connection.',
                                            'اتصال شخصی را اینجا اضافه کنید. پس از تأیید آن توسط مدیر سرور، از فایل‌ها ← بارگذاری ← اتصال ذخیره‌سازی آن را انتخاب کنید.',
                                        )}
                                    </p>
                                    {verified &&
                                        !telegram_connections.some(
                                            (connection) =>
                                                connection.kind === 'personal' && connection.state === 'pending',
                                        ) && (
                                            <Form action="/account/connections" method="post" {...lifecycle}>
                                                {({ processing }) => (
                                                    <Button type="submit" disabled={processing || pending}>
                                                        {t('Add personal connection', 'افزودن اتصال شخصی')}
                                                    </Button>
                                                )}
                                            </Form>
                                        )}
                                    {!verified && (
                                        <p className="text-sm">
                                            {t('Verify your email first.', 'ابتدا ایمیل خود را تأیید کنید.')}
                                        </p>
                                    )}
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
                                                    {connection.state === 'pending' && owner_id && (
                                                        <div className="space-y-2 rounded-md border p-3">
                                                            <p className="text-muted-foreground">
                                                                {t(
                                                                    'Run this command on the RoxiFile server using the configured Telegram credentials and assigned proxy. Enter your phone, code and optional two-step password privately.',
                                                                    'این دستور را روی سرور RoxiFile اجرا کنید. اعتبارنامه برنامه و پروکسی تخصیص‌یافته استفاده می‌شود. شماره، کد و رمز دومرحله‌ای را محرمانه وارد کنید.',
                                                                )}
                                                            </p>
                                                            <pre
                                                                dir="ltr"
                                                                className="overflow-x-auto whitespace-pre-wrap break-all rounded bg-muted p-2 text-xs"
                                                            >
                                                                {`./target/debug/roxifile-rust telegram:connect ${owner_id} ${connection.id}`}
                                                            </pre>
                                                            <Link
                                                                href="/account"
                                                                preserveState
                                                                className={buttonVariants({
                                                                    variant: 'outline',
                                                                    size: 'sm',
                                                                })}
                                                            >
                                                                {t(
                                                                    'Refresh connection status',
                                                                    'به‌روزرسانی وضعیت اتصال',
                                                                )}
                                                            </Link>
                                                        </div>
                                                    )}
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
                        </div>
                    </section>
                </div>
            </div>
        </main>
    );
}
