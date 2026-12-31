import { ConsentCenterSection } from '@/components/account/ConsentCenterSection';
import { SecurityOverviewSection } from '@/components/account/SecurityOverviewSection';
import { DeviceKeysSection } from '@/components/account/DeviceKeysSection';
import { VaultSection } from '@/components/account/VaultSection';
import { PasskeysSection } from '@/components/account/PasskeysSection';
import { TelegramLoginWidget, TelegramOtpLinkForm } from '@/components/account/SocialAuthSection';
import { StorageUsage, AdvancedSettings } from '@/components/account/StorageSettings';
import { BillingEntitlementsSection } from '@/components/account/BillingEntitlementsSection';
import { TelegramConnectionsSection } from '@/components/account/TelegramConnectionsSection';
import { ProxyManagerSection } from '@/components/account/ProxyManagerSection';
import { TwoFactorSection } from '@/components/account/TwoFactorSection';
import { TransferHistoryMount } from '@/components/transfers/TransferHistoryContext';
import { SlidersHorizontal, Database, Download, Fingerprint, History, Waypoints } from 'lucide-react';
import { Avatar, AvatarFallback } from '@/components/ui/avatar';
import { Badge } from '@/components/ui/badge';
import { Button, buttonVariants } from '@/components/ui/button';
import { AppSelect } from '@/components/ui/select';
import { IconBadge, type IconTone } from '@/components/ui/icon-badge';
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs';
import { AccountField, AccountStatus, useAccountText } from '@/components/account/AccountFields';
import { Head, Form, Link, usePage } from '@inertiajs/react';
import {
    Activity,
    CreditCard,
    KeyRound,
    Laptop,
    LockKeyhole,
    ShieldCheck,
    UserCheck,
    UserRound,
    HardDrive,
} from 'lucide-react';
import { useEffect, useState } from 'react';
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
    label?: string;
    state: string;
    account_id: string | null;
    home_dc: number | null;
    in_use: boolean;
    is_default?: boolean;
    destination_kind?: string;
    destination_title?: string | null;
    quota_bytes?: string | null;
    shared_enabled?: boolean;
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
type Section = 'profile' | 'security' | 'connections' | 'proxies' | 'encryption' | 'storage' | 'history';
type SecurityTab = 'password' | 'two_factor' | 'confirmation' | 'sessions' | 'activity' | 'consent';
type EncryptionTab = 'device_keys' | 'vault';
type StorageTab = 'usage' | 'plan' | 'advanced';

function resolveInitialNavigation(url: string): {
    section: Section;
    securityTab: SecurityTab;
    encryptionTab: EncryptionTab;
    storageTab: StorageTab;
} {
    const query = new URLSearchParams(url.split('#')[0].split('?')[1]);
    const raw =
        query.get('section') ?? (query.get('tab') === 'telegram' ? 'connections' : (query.get('tab') ?? 'profile'));
    switch (raw) {
        case 'history':
        case 'reports':
        case 'transfers':
            return { section: 'history', securityTab: 'password', encryptionTab: 'device_keys', storageTab: 'usage' };
        case 'password':
            return { section: 'security', securityTab: 'password', encryptionTab: 'device_keys', storageTab: 'usage' };
        case 'two_factor':
            return {
                section: 'security',
                securityTab: 'two_factor',
                encryptionTab: 'device_keys',
                storageTab: 'usage',
            };
        case 'confirmation':
            return {
                section: 'security',
                securityTab: 'confirmation',
                encryptionTab: 'device_keys',
                storageTab: 'usage',
            };
        case 'sessions':
            return { section: 'security', securityTab: 'sessions', encryptionTab: 'device_keys', storageTab: 'usage' };
        case 'activity':
        case 'privacy':
            return { section: 'security', securityTab: 'activity', encryptionTab: 'device_keys', storageTab: 'usage' };
        case 'consent':
            return { section: 'security', securityTab: 'consent', encryptionTab: 'device_keys', storageTab: 'usage' };
        case 'security':
            return { section: 'security', securityTab: 'password', encryptionTab: 'device_keys', storageTab: 'usage' };
        case 'device_keys':
        case 'encryption':
            return {
                section: 'encryption',
                securityTab: 'password',
                encryptionTab: 'device_keys',
                storageTab: 'usage',
            };
        case 'vault':
            return { section: 'encryption', securityTab: 'password', encryptionTab: 'vault', storageTab: 'usage' };
        case 'storage':
            return { section: 'storage', securityTab: 'password', encryptionTab: 'device_keys', storageTab: 'usage' };
        case 'plan':
        case 'billing':
            return { section: 'storage', securityTab: 'password', encryptionTab: 'device_keys', storageTab: 'plan' };
        case 'advanced':
            return {
                section: 'storage',
                securityTab: 'password',
                encryptionTab: 'device_keys',
                storageTab: 'advanced',
            };
        case 'connections':
            return {
                section: 'connections',
                securityTab: 'password',
                encryptionTab: 'device_keys',
                storageTab: 'usage',
            };
        case 'proxies':
            return { section: 'proxies', securityTab: 'password', encryptionTab: 'device_keys', storageTab: 'usage' };
        default:
            return { section: 'profile', securityTab: 'password', encryptionTab: 'device_keys', storageTab: 'usage' };
    }
}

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
    const [initialNav] = useState(() => resolveInitialNavigation(url));
    const [section, setSection] = useState<Section>(initialNav.section);
    const [securityTab, setSecurityTab] = useState<SecurityTab>(initialNav.securityTab);
    const [encryptionTab, setEncryptionTab] = useState<EncryptionTab>(initialNav.encryptionTab);
    const [storageTab, setStorageTab] = useState<StorageTab>(initialNav.storageTab);
    const [pending, setPending] = useState(false);
    useEffect(() => {
        const query = new URLSearchParams(url.split('#')[0].split('?')[1]);
        if (!query.has('section') && !query.has('tab')) return;
        const resolved = resolveInitialNavigation(url);
        setSection(resolved.section);
        setSecurityTab(resolved.securityTab);
        setEncryptionTab(resolved.encryptionTab);
        setStorageTab(resolved.storageTab);
    }, [url]);
    useNavigationGuard(pending);
    const lifecycle = { onStart: () => setPending(true), onFinish: () => setPending(false) };
    const sections = [
        {
            id: 'profile',
            title: t('Profile', 'پروفایل'),
            icon: UserRound,
            tone: 'sky' as IconTone,
            description: t(
                'Manage your name, email verification and Telegram identity.',
                'مدیریت نام، تأیید ایمیل و هویت تلگرام.',
            ),
        },
        {
            id: 'security',
            title: t('Security & sessions', 'امنیت و نشست‌ها'),
            icon: KeyRound,
            tone: 'indigo' as IconTone,
            description: t(
                'Password, two-factor authenticator, passkeys and active devices.',
                'رمز عبور، تایید دومرحله‌ای، Passkey و نشست‌های فعال.',
            ),
        },
        {
            id: 'connections',
            title: t('Telegram connections', 'اتصالات تلگرام'),
            icon: HardDrive,
            tone: 'emerald' as IconTone,
            description: t(
                'Connect Telegram accounts and manage their routes.',
                'اتصال حساب‌های تلگرام و مدیریت مسیرهای آن‌ها.',
            ),
        },
        {
            id: 'proxies',
            title: t('Proxies', 'پروکسی‌ها'),
            icon: Waypoints,
            tone: 'indigo' as IconTone,
            description: t(
                'Create, test and maintain reusable proxy profiles.',
                'ساخت، آزمایش و مدیریت پروفایل‌های قابل استفادهٔ پروکسی.',
            ),
        },
        {
            id: 'encryption',
            title: t('Encryption & vault', 'رمزنگاری و گاوصندوق'),
            icon: Fingerprint,
            tone: 'violet' as IconTone,
            description: t(
                'Manage E2EE device keys, trusted recipients and your encrypted vault.',
                'کلیدهای رمزنگاری دستگاه‌ها، گیرندگان مورد اعتماد و گاوصندوق رمزنگاری‌شده.',
            ),
        },
        {
            id: 'storage',
            title: t('Storage & appearance', 'فضا و ظاهر'),
            icon: SlidersHorizontal,
            tone: 'amber' as IconTone,
            description: t(
                'Storage quota, color palette, display mode, language and offline cache.',
                'سهمیه فضا، پالت رنگی، حالت نمایش، زبان و تنظیمات آفلاین.',
            ),
        },
        {
            id: 'history',
            title: t('History & reports', 'تاریخچه و گزارشات'),
            icon: History,
            tone: 'teal' as IconTone,
            description: t(
                'Live upload queue, download cache, completed transfer history and activity reports.',
                'صف زنده آپلودها، کش دانلود، تاریخچه انتقال‌های تکمیل‌شده و گزارش وضعیت.',
            ),
        },
    ] as const;
    const selected = sections.find((item) => item.id === section)!;
    const passwordLabel = t('Current password', 'رمز عبور فعلی');
    const profileInitial = name.trim().charAt(0).toUpperCase();

    return (
        <main lang={locale} dir={locale === 'fa' ? 'rtl' : 'ltr'} className="min-h-full">
            <Head title={t('Account settings', 'تنظیمات حساب')} />
            <div className="workspace-frame workspace-page">
                <header className="workspace-heading">
                    <div className="min-w-0 space-y-0.5">
                        <h1 className="page-title">{t('Account settings', 'تنظیمات حساب')}</h1>
                        <p className="hidden text-xs text-muted-foreground md:block">
                            {t(
                                'Account security, appearance and connected storage',
                                'امنیت حساب، ظاهر برنامه و فضای متصل',
                            )}
                        </p>
                    </div>
                </header>
                <AccountStatus status={status} />
                <div className="grid min-w-0 gap-4 md:grid-cols-[12.5rem_minmax(0,1fr)]">
                    <nav
                        aria-label={t('Account sections', 'بخش‌های حساب')}
                        className="min-w-0 self-start rounded-xl border border-border/75 bg-card/70 shadow-2xs md:flex md:flex-col md:gap-1 md:p-1.5"
                    >
                        <div className="md:hidden">
                            <AppSelect
                                aria-label={t('Account section', 'بخش تنظیمات حساب')}
                                className="h-10 rounded-xl border-0 bg-card px-3 text-sm font-medium shadow-none"
                                value={section}
                                disabled={pending}
                                onValueChange={(nextValue) => setSection(nextValue as Section)}
                                options={sections.map(({ id, title }) => ({
                                    value: id,
                                    label: title,
                                }))}
                            />
                        </div>
                        {sections.map(({ id, title, icon: Icon, tone }) => (
                            <Button
                                key={id}
                                data-account-section={id}
                                type="button"
                                variant={id === section ? 'secondary' : 'ghost'}
                                size="sm"
                                aria-pressed={id === section}
                                disabled={pending}
                                onClick={() => setSection(id)}
                                className={
                                    'hidden h-9 justify-start gap-2 whitespace-normal rounded-lg md:inline-flex px-2 text-start text-[13px] ' +
                                    (id === section
                                        ? 'bg-primary/10 font-semibold text-foreground ring-1 ring-primary/25 hover:bg-primary/15 dark:bg-primary/18'
                                        : '')
                                }
                            >
                                <IconBadge icon={Icon} tone={tone} size="xs" />
                                {title}
                            </Button>
                        ))}
                    </nav>
                    <section
                        className={
                            section === 'connections'
                                ? 'min-w-0'
                                : 'min-w-0 space-y-4 rounded-xl border border-border/75 bg-card p-4 shadow-xs sm:p-5'
                        }
                    >
                        <header
                            className={
                                section === 'connections'
                                    ? 'sr-only'
                                    : 'flex items-start gap-3 border-b border-border/60 pb-3.5'
                            }
                        >
                            <IconBadge icon={selected.icon} tone={selected.tone} size="md" className="mt-0.5" />
                            <div className="min-w-0 space-y-0.5">
                                <h2 className="text-base font-semibold">{selected.title}</h2>
                                <p className="text-xs text-muted-foreground">{selected.description}</p>
                            </div>
                        </header>
                        <div key={section} className="page-enter min-w-0 space-y-4">
                            {section === 'profile' && (
                                <>
                                    <div className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-border/75 bg-muted/25 p-3.5">
                                        <div className="flex min-w-0 items-center gap-3">
                                            <Avatar className="size-10 rounded-xl ring-1 ring-primary/25">
                                                <AvatarFallback className="rounded-xl bg-primary/15 text-sm font-semibold text-primary">
                                                    {profileInitial || <UserRound className="size-4" />}
                                                </AvatarFallback>
                                            </Avatar>
                                            <div className="min-w-0 space-y-0.5">
                                                <p className="truncate text-sm font-semibold">{name}</p>
                                                <p
                                                    dir="ltr"
                                                    className="min-w-0 break-all text-xs text-muted-foreground"
                                                >
                                                    {email}
                                                </p>
                                            </div>
                                        </div>
                                        {verified ? (
                                            <Badge className="border-emerald-500/25 bg-emerald-500/12 text-emerald-700 dark:text-emerald-300">
                                                {t('Verified', 'تأییدشده')}
                                            </Badge>
                                        ) : (
                                            <Link
                                                href="/verify-account"
                                                className={buttonVariants({ variant: 'outline', size: 'sm' })}
                                            >
                                                {t('Verify account', 'تأیید حساب')}
                                            </Link>
                                        )}
                                    </div>
                                    <div className="space-y-2 rounded-xl border border-border/75 bg-muted/20 p-3.5">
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
                                                <Badge className="border-emerald-500/25 bg-emerald-500/12 text-emerald-700 dark:text-emerald-300">
                                                    {t('Linked', 'متصل')}
                                                </Badge>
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
                            {section === 'security' && (
                                <Tabs
                                    value={securityTab}
                                    onValueChange={(v) => v && setSecurityTab(v as SecurityTab)}
                                    className="space-y-4"
                                >
                                    <TabsList aria-label={t('Security sections', 'زیربخش‌های امنیت')}>
                                        <TabsTrigger value="password">
                                            <KeyRound className="size-3.5" aria-hidden="true" />
                                            {t('Password', 'رمز عبور')}
                                        </TabsTrigger>
                                        <TabsTrigger value="two_factor">
                                            <ShieldCheck className="size-3.5" aria-hidden="true" />
                                            {t('Two-factor & Passkeys', 'دومرحله‌ای و Passkey')}
                                        </TabsTrigger>
                                        <TabsTrigger value="confirmation">
                                            <LockKeyhole className="size-3.5" aria-hidden="true" />
                                            {t('Sensitive operations', 'عملیات حساس')}
                                        </TabsTrigger>
                                        <TabsTrigger value="sessions">
                                            <Laptop className="size-3.5" aria-hidden="true" />
                                            {t('Devices & sessions', 'دستگاه‌ها و نشست‌ها')}
                                        </TabsTrigger>
                                        <TabsTrigger value="activity">
                                            <Activity className="size-3.5" aria-hidden="true" />
                                            {t('Activity & data', 'فعالیت و داده‌ها')}
                                        </TabsTrigger>
                                        <TabsTrigger value="consent">
                                            <UserCheck className="size-3.5" aria-hidden="true" />
                                            {t('Consent & AI/MCP', 'رضایت و AI/MCP')}
                                        </TabsTrigger>
                                    </TabsList>
                                    <TabsContent value="password">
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
                                    </TabsContent>
                                    <TabsContent value="two_factor">
                                        <div className="space-y-6">
                                            <TwoFactorSection onPendingChange={setPending} />
                                            <PasskeysSection onPendingChange={setPending} />
                                        </div>
                                    </TabsContent>
                                    <TabsContent value="confirmation">
                                        <Form
                                            action="/account/confirm-password"
                                            method="post"
                                            resetOnSuccess
                                            {...lifecycle}
                                        >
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
                                    </TabsContent>
                                    <TabsContent value="sessions" className="space-y-4">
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
                                                    <ul className="space-y-2">
                                                        {sessions.map((session, index) => (
                                                            <li
                                                                key={session.last_activity_unix + '-' + index}
                                                                className="flex min-w-0 items-start gap-3 rounded-xl border border-border/75 bg-muted/20 p-3.5"
                                                            >
                                                                <IconBadge
                                                                    icon={Laptop}
                                                                    tone={session.current ? 'emerald' : 'slate'}
                                                                    size="sm"
                                                                    className="mt-0.5"
                                                                />
                                                                <div className="min-w-0 flex-1 space-y-1 text-sm">
                                                                    <div className="flex flex-wrap items-center gap-2">
                                                                        <p className="font-medium">
                                                                            {session.current
                                                                                ? t('Current device', 'دستگاه فعلی')
                                                                                : t('Other device', 'دستگاه دیگر')}
                                                                        </p>
                                                                        {session.current && (
                                                                            <Badge className="border-emerald-500/25 bg-emerald-500/12 text-emerald-700 dark:text-emerald-300">
                                                                                {t('Active now', 'فعال')}
                                                                            </Badge>
                                                                        )}
                                                                    </div>
                                                                    <p
                                                                        className="break-all text-xs text-muted-foreground"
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
                                                                        ).toLocaleString(
                                                                            locale === 'fa' ? 'fa-IR' : 'en',
                                                                        )}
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
                                                        <Button
                                                            type="submit"
                                                            variant="destructive"
                                                            disabled={processing}
                                                        >
                                                            {t('Sign out other devices', 'خروج از دستگاه‌های دیگر')}
                                                        </Button>
                                                    </div>
                                                )}
                                            </Form>
                                        </div>
                                    </TabsContent>
                                    <TabsContent value="activity">
                                        <SecurityOverviewSection ownerId={owner_id} onPendingChange={setPending} />
                                    </TabsContent>
                                    <TabsContent value="consent">
                                        <ConsentCenterSection onPendingChange={setPending} />
                                    </TabsContent>
                                </Tabs>
                            )}
                            {section === 'encryption' && (
                                <Tabs
                                    value={encryptionTab}
                                    onValueChange={(v) => v && setEncryptionTab(v as EncryptionTab)}
                                    className="space-y-4"
                                >
                                    <TabsList aria-label={t('Encryption sections', 'زیربخش‌های رمزنگاری')}>
                                        <TabsTrigger value="device_keys">
                                            <Fingerprint className="size-3.5" aria-hidden="true" />
                                            {t('Device keys', 'کلیدهای دستگاه')}
                                        </TabsTrigger>
                                        <TabsTrigger value="vault">
                                            <LockKeyhole className="size-3.5" aria-hidden="true" />
                                            {t('Encrypted vault', 'Vault رمزنگاری‌شده')}
                                        </TabsTrigger>
                                    </TabsList>
                                    <TabsContent value="device_keys">
                                        <DeviceKeysSection ownerId={owner_id} />
                                    </TabsContent>
                                    <TabsContent value="vault">
                                        <VaultSection ownerId={owner_id} />
                                    </TabsContent>
                                </Tabs>
                            )}
                            {section === 'storage' && (
                                <Tabs
                                    value={storageTab}
                                    onValueChange={(v) => v && setStorageTab(v as StorageTab)}
                                    className="space-y-4"
                                >
                                    <TabsList aria-label={t('Storage & appearance sections', 'زیربخش‌های فضا و ظاهر')}>
                                        <TabsTrigger value="usage">
                                            <Database className="size-3.5" aria-hidden="true" />
                                            {t('Storage usage', 'مصرف فضا')}
                                        </TabsTrigger>
                                        <TabsTrigger value="plan">
                                            <CreditCard className="size-3.5" aria-hidden="true" />
                                            {t('Plan & billing', 'پلن و پرداخت')}
                                        </TabsTrigger>
                                        <TabsTrigger value="advanced">
                                            <SlidersHorizontal className="size-3.5" aria-hidden="true" />
                                            {t('Appearance & offline', 'ظاهر و آفلاین')}
                                        </TabsTrigger>
                                    </TabsList>
                                    <TabsContent value="usage">
                                        <StorageUsage />
                                    </TabsContent>
                                    <TabsContent value="plan">
                                        <BillingEntitlementsSection />
                                    </TabsContent>
                                    <TabsContent value="advanced">
                                        <AdvancedSettings ownerId={owner_id} />
                                    </TabsContent>
                                </Tabs>
                            )}
                            {section === 'connections' && (
                                <TelegramConnectionsSection
                                    verified={verified}
                                    ownerId={owner_id}
                                    initialConnections={telegram_connections}
                                />
                            )}
                            {section === 'proxies' && <ProxyManagerSection />}
                            {section === 'history' && (
                                <div className="space-y-4">
                                    <TransferHistoryMount />
                                    <div className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-border/75 bg-muted/20 p-3 text-xs">
                                        <span className="text-muted-foreground">
                                            {t(
                                                'Looking for security events, active shares, or a full JSON export?',
                                                'دنبال رویدادهای امنیتی، اشتراک‌های فعال یا خروجی کامل JSON هستید؟',
                                            )}
                                        </span>
                                        <div className="flex flex-wrap items-center gap-2">
                                            <Button
                                                type="button"
                                                size="sm"
                                                variant="outline"
                                                fx="pop"
                                                onClick={() => {
                                                    setSection('security');
                                                    setSecurityTab('activity');
                                                }}
                                            >
                                                <Activity className="size-3.5" aria-hidden="true" />
                                                {t('Security & activity', 'امنیت و فعالیت')}
                                            </Button>
                                            <a
                                                href="/account/data-export?download=1"
                                                className={buttonVariants({ variant: 'outline', size: 'sm' })}
                                            >
                                                <Download className="size-3.5" aria-hidden="true" />
                                                {t('Export JSON', 'خروجی JSON')}
                                            </a>
                                        </div>
                                    </div>
                                </div>
                            )}
                        </div>
                    </section>
                </div>
            </div>
        </main>
    );
}
