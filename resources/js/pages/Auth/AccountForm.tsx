import { Button, buttonVariants } from '@/components/ui/button';
import { IconBadge, type IconTone } from '@/components/ui/icon-badge';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import {
    Check,
    Copy,
    ExternalLink,
    KeyRound,
    LockKeyhole,
    MailCheck,
    RefreshCw,
    ShieldAlert,
    UserPlus,
} from 'lucide-react';
import { clearOfflineOwner, OFFLINE_OWNER_KEY } from '../../lib/offline-pins';
import { clearOfflineSessionOnLogout } from '../../lib/offline-files';
import { useEffect, useState } from 'react';
import { AccountStatus, useAccountText } from '@/components/account/AccountFields';
import { PasskeyLoginButton } from '@/components/account/PasskeysSection';
import SocialAuthSection, { TelegramRecoveryPanel } from '@/components/account/SocialAuthSection';
import { useLocale } from '../../lib/ui-preferences';
import { localizeValidationMessage } from '../../lib/localized-errors';
import PublicHeader from '@/components/account/PublicHeader';
import { Head, Form, Link, router, usePage } from '@inertiajs/react';

type Mode = 'login' | 'register' | 'forgot' | 'reset' | 'verify' | 'expired';
interface TelegramVerificationProps {
    bot_username: string;
    deep_link: string;
    code_sent: boolean;
    expires_at_unix: string;
}
interface Props {
    mode: Mode;
    email?: string;
    token?: string;
    google?: boolean;
    google_client_id?: string | null;
    telegram_bot_username?: string | null;
    telegram_code_enabled?: boolean;
    email_verification_enabled?: boolean;
    telegram_verification?: TelegramVerificationProps | null;
}

const titles: Record<Mode, [string, string]> = {
    login: ['Sign in', 'ورود'],
    register: ['Create account', 'ایجاد حساب'],
    forgot: ['Recover account', 'بازیابی حساب'],
    reset: ['Reset password', 'بازنشانی رمز عبور'],
    verify: ['Verify email', 'تأیید ایمیل'],
    expired: ['Reset link expired', 'پیوند بازنشانی منقضی شده'],
};
const paths: Record<Mode, string> = {
    login: '/login',
    register: '/register',
    forgot: '/forgot-password',
    reset: '/reset-password',
    verify: '/verify-email',
    expired: '/forgot-password',
};
const modeIcons: Record<Mode, [typeof KeyRound, IconTone, [string, string]]> = {
    login: [KeyRound, 'primary', ['Sign in to your RoxiFile account.', 'برای دسترسی به فایل‌هایتان وارد حساب شوید.']],
    register: [UserPlus, 'emerald', ['Create your private cloud account.', 'حساب شخصی خود را بسازید و شروع کنید.']],
    forgot: [LockKeyhole, 'amber', ['Reset your password or recover via Telegram.', 'رمز عبور خود را بازیابی کنید.']],
    reset: [LockKeyhole, 'indigo', ['Choose a new strong password.', 'یک رمز عبور جدید برای حساب خود انتخاب کنید.']],
    verify: [
        MailCheck,
        'sky',
        ['Verify your email to unlock Telegram & sharing.', 'ایمیل خود را تأیید کنید تا اتصال تلگرام فعال شود.'],
    ],
    expired: [ShieldAlert, 'rose', ['This recovery link is no longer active.', 'این پیوند بازیابی دیگر معتبر نیست.']],
};

export default function AccountForm({
    mode,
    email,
    token,
    google,
    google_client_id,
    telegram_bot_username,
    telegram_code_enabled,
    email_verification_enabled = true,
    telegram_verification = null,
}: Props) {
    const { status } = usePage().props;
    const t = useAccountText();
    const locale = useLocale();
    const direction = locale === 'fa' ? 'rtl' : 'ltr';
    const [linkCopied, setLinkCopied] = useState(false);
    const [refreshingLink, setRefreshingLink] = useState(false);
    const isTelegramVerify = mode === 'verify' && Boolean(telegram_verification);
    const heading = isTelegramVerify ? t('Verify with Telegram', 'تأیید حساب با تلگرام') : t(...titles[mode]);
    const subtitle = isTelegramVerify
        ? t(
              'Start the Telegram bot using the link below and enter the 6-digit code.',
              'بات تلگرام را با لینک زیر استارت کنید و کد ۶ رقمی دریافتی را وارد کنید.',
          )
        : t(...modeIcons[mode][2]);
    useEffect(() => {
        if (mode !== 'verify') clearOfflineOwner();
    }, [mode]);
    async function copyVerificationLink() {
        if (!telegram_verification) return;
        try {
            await navigator.clipboard.writeText(telegram_verification.deep_link);
            setLinkCopied(true);
            window.setTimeout(() => setLinkCopied(false), 2000);
        } catch {
            setLinkCopied(false);
        }
    }
    return (
        <div
            lang={locale}
            dir={direction}
            className="welcome-page relative isolate flex min-h-dvh flex-col overflow-hidden bg-background text-foreground"
        >
            <Head title={heading} />
            <div className="pointer-events-none absolute inset-0 -z-10 overflow-hidden" aria-hidden="true">
                <div className="welcome-grid absolute inset-0 opacity-70" />
            </div>
            <PublicHeader />
            <main className="page-gutter flex flex-1 items-center justify-center py-6 sm:py-10">
                <div className="w-full max-w-[24.5rem] space-y-5 overflow-hidden rounded-2xl border border-border/80 bg-card/95 p-6 shadow-md sm:p-7">
                    <header className="flex items-start gap-3">
                        <IconBadge icon={modeIcons[mode][0]} tone={modeIcons[mode][1]} size="md" className="mt-0.5" />
                        <div className="min-w-0 space-y-1">
                            <h1 className="text-xl font-semibold tracking-tight">{heading}</h1>
                            <p className="text-xs leading-relaxed text-muted-foreground">{subtitle}</p>
                        </div>
                    </header>
                    <AccountStatus status={status} />
                    {mode === 'expired' ? (
                        <>
                            <p className="text-sm text-muted-foreground">
                                {t(
                                    'This reset link is invalid or expired.',
                                    'این پیوند بازنشانی نامعتبر یا منقضی شده است.',
                                )}
                            </p>
                            <Link
                                className={buttonVariants({ variant: 'outline', className: 'w-full' })}
                                href="/forgot-password"
                            >
                                {t('Request another link', 'درخواست پیوند جدید')}
                            </Link>
                            <Link className="block text-center text-sm underline" href="/login">
                                {t('Sign in', 'ورود')}
                            </Link>
                        </>
                    ) : isTelegramVerify && telegram_verification ? (
                        <>
                            <div className="space-y-3 rounded-xl border border-border/75 bg-muted/20 p-3.5">
                                <a
                                    href={telegram_verification.deep_link}
                                    target="_blank"
                                    rel="noopener noreferrer"
                                    data-telegram-verify-link
                                    className={buttonVariants({ className: 'h-11 w-full gap-2' })}
                                >
                                    <ExternalLink className="size-4 shrink-0" aria-hidden="true" />
                                    <span className="truncate">
                                        {t(
                                            `Open Telegram bot (@${telegram_verification.bot_username}) & get code`,
                                            `باز کردن بات تلگرام (@${telegram_verification.bot_username}) و دریافت کد`,
                                        )}
                                    </span>
                                </a>
                                <div className="flex flex-wrap items-center gap-2">
                                    <Button
                                        type="button"
                                        variant="outline"
                                        size="sm"
                                        className="flex-1 gap-1.5"
                                        onClick={() => void copyVerificationLink()}
                                    >
                                        {linkCopied ? (
                                            <Check className="size-3.5 text-emerald-600" aria-hidden="true" />
                                        ) : (
                                            <Copy className="size-3.5" aria-hidden="true" />
                                        )}
                                        {linkCopied ? t('Copied', 'کپی شد') : t('Copy link', 'کپی لینک')}
                                    </Button>
                                    <Button
                                        type="button"
                                        variant="outline"
                                        size="sm"
                                        data-telegram-verify-refresh
                                        loading={refreshingLink}
                                        className="flex-1 gap-1.5"
                                        onClick={() => {
                                            router.post(
                                                '/verify-email/telegram/link',
                                                {},
                                                {
                                                    preserveScroll: true,
                                                    onStart: () => setRefreshingLink(true),
                                                    onFinish: () => setRefreshingLink(false),
                                                },
                                            );
                                        }}
                                    >
                                        <RefreshCw className="size-3.5" aria-hidden="true" />
                                        {t('New link', 'لینک جدید')}
                                    </Button>
                                </div>
                                {telegram_verification.code_sent && (
                                    <p
                                        role="status"
                                        className="rounded-lg border border-emerald-500/25 bg-emerald-500/10 px-3 py-2 text-xs text-emerald-800 dark:text-emerald-200"
                                    >
                                        {t(
                                            'Code sent in Telegram. Enter it below.',
                                            'کد تأیید در تلگرام ارسال شد. آن را در کادر زیر وارد کنید.',
                                        )}
                                    </p>
                                )}
                            </div>
                            <Form action="/verify-email/telegram/verify" method="post" data-telegram-verify-form>
                                {({ errors, processing }) => (
                                    <div className="space-y-4">
                                        <div className="space-y-2">
                                            <Label htmlFor="auth-telegram-code">
                                                {t('6-digit Telegram code', 'کد ۶ رقمی تلگرام')}
                                            </Label>
                                            <Input
                                                dir="ltr"
                                                className="h-11 text-center tracking-widest tabular-nums"
                                                id="auth-telegram-code"
                                                name="code"
                                                inputMode="numeric"
                                                autoComplete="one-time-code"
                                                placeholder="123456"
                                                maxLength={12}
                                                required
                                                aria-invalid={!!errors.code || undefined}
                                                aria-describedby={errors.code ? 'auth-error-code' : undefined}
                                            />
                                        </div>
                                        {Object.entries(errors).map(([key, message]) => (
                                            <p
                                                key={key}
                                                id={'auth-error-' + key}
                                                role="alert"
                                                className="text-sm text-danger-text"
                                            >
                                                {localizeValidationMessage(message, locale)}
                                            </p>
                                        ))}
                                        <Button type="submit" loading={processing} className="h-11 w-full">
                                            {t('Verify account', 'تأیید حساب')}
                                        </Button>
                                    </div>
                                )}
                            </Form>
                            {email_verification_enabled === true && (
                                <Form action="/verify-email" method="post">
                                    {({ processing }) => (
                                        <Button
                                            type="submit"
                                            variant="ghost"
                                            size="sm"
                                            loading={processing}
                                            className="w-full text-xs text-muted-foreground"
                                        >
                                            {t('Or send verification email', 'یا ارسال پیوند به ایمیل')}
                                        </Button>
                                    )}
                                </Form>
                            )}
                            <nav className="flex flex-wrap justify-center gap-2 text-sm text-muted-foreground [&_a]:font-medium [&_a]:text-foreground [&_a]:underline [&_a]:underline-offset-4 [&_button]:underline">
                                <Link href="/files">{t('My files', 'فایل‌های من')}</Link>
                                <button
                                    type="button"
                                    onClick={() => {
                                        let owner: string | null = null;
                                        try {
                                            owner = localStorage.getItem(OFFLINE_OWNER_KEY);
                                        } catch {
                                            owner = null;
                                        }
                                        void clearOfflineSessionOnLogout(owner).finally(() => {
                                            router.post('/logout');
                                        });
                                    }}
                                >
                                    {t('Sign out', 'خروج')}
                                </button>
                            </nav>
                        </>
                    ) : (
                        <>
                            {mode === 'verify' && (
                                <p className="text-sm text-muted-foreground">
                                    {t(
                                        'Check your inbox for your verification link:',
                                        'برای دریافت پیوند تأیید، صندوق ورودی ایمیل خود را بررسی کنید:',
                                    )}{' '}
                                    <bdi>{email}</bdi>
                                </p>
                            )}
                            <Form
                                key={mode}
                                action={paths[mode]}
                                method="post"
                                resetOnSuccess={['password', 'password_confirmation']}
                            >
                                {({ errors, processing }) => (
                                    <div className="space-y-4">
                                        {mode === 'register' && (
                                            <div className="space-y-2">
                                                <Label htmlFor="auth-name">{t('Name', 'نام')}</Label>
                                                <Input
                                                    className="h-11"
                                                    id="auth-name"
                                                    aria-invalid={!!errors.name || undefined}
                                                    aria-describedby={errors.name ? 'auth-error-name' : undefined}
                                                    name="name"
                                                    autoComplete="name"
                                                    required
                                                    maxLength={255}
                                                />
                                            </div>
                                        )}
                                        {mode !== 'verify' && (
                                            <div className="space-y-2">
                                                <Label htmlFor="auth-email">{t('Email', 'ایمیل')}</Label>
                                                <Input
                                                    dir="ltr"
                                                    className="h-11"
                                                    id="auth-email"
                                                    aria-invalid={!!errors.email || undefined}
                                                    aria-describedby={errors.email ? 'auth-error-email' : undefined}
                                                    name="email"
                                                    type="email"
                                                    autoComplete="username"
                                                    required
                                                    defaultValue={email}
                                                    readOnly={mode === 'reset'}
                                                />
                                            </div>
                                        )}
                                        {mode === 'reset' && <input type="hidden" name="token" value={token ?? ''} />}
                                        {['login', 'register', 'reset'].includes(mode) && (
                                            <div className="space-y-2">
                                                <Label htmlFor="auth-password">{t('Password', 'رمز عبور')}</Label>
                                                <Input
                                                    className="h-11"
                                                    id="auth-password"
                                                    aria-invalid={!!errors.password || undefined}
                                                    aria-describedby={
                                                        errors.password ? 'auth-error-password' : undefined
                                                    }
                                                    name="password"
                                                    type="password"
                                                    required
                                                    autoComplete={
                                                        mode === 'login' ? 'current-password' : 'new-password'
                                                    }
                                                />
                                            </div>
                                        )}
                                        {['register', 'reset'].includes(mode) && (
                                            <div className="space-y-2">
                                                <Label htmlFor="auth-password_confirmation">
                                                    {t('Confirm password', 'تکرار رمز عبور')}
                                                </Label>
                                                <Input
                                                    className="h-11"
                                                    id="auth-password_confirmation"
                                                    aria-invalid={!!errors.password_confirmation || undefined}
                                                    aria-describedby={
                                                        errors.password_confirmation
                                                            ? 'auth-error-password_confirmation'
                                                            : undefined
                                                    }
                                                    name="password_confirmation"
                                                    type="password"
                                                    autoComplete="new-password"
                                                    required
                                                />
                                            </div>
                                        )}
                                        {mode === 'login' && (
                                            <div className="space-y-2">
                                                <Label htmlFor="auth-totp_code">
                                                    {t(
                                                        'Two-factor or recovery code (if enabled)',
                                                        'کد تایید دومرحله‌ای یا بازیابی (در صورت فعال بودن)',
                                                    )}
                                                </Label>
                                                <Input
                                                    className="h-11"
                                                    id="auth-totp_code"
                                                    name="totp_code"
                                                    dir="ltr"
                                                    inputMode="numeric"
                                                    autoComplete="one-time-code"
                                                    placeholder="123456"
                                                    maxLength={32}
                                                />
                                            </div>
                                        )}
                                        {mode === 'login' && (
                                            <div className="flex flex-wrap items-center justify-between gap-3">
                                                <div className="flex items-center gap-2">
                                                    <input
                                                        id="auth-remember"
                                                        name="remember"
                                                        type="checkbox"
                                                        value="true"
                                                        className="size-4 accent-primary"
                                                    />
                                                    <Label htmlFor="auth-remember">
                                                        {t('Remember me', 'مرا به خاطر بسپار')}
                                                    </Label>
                                                </div>
                                                <Link
                                                    href="/forgot-password"
                                                    className="text-sm underline-offset-4 hover:underline"
                                                >
                                                    {t('Forgot password?', 'رمز عبور را فراموش کرده‌اید؟')}
                                                </Link>
                                            </div>
                                        )}
                                        {Object.entries(errors).map(([key, message]) => (
                                            <p
                                                key={key}
                                                id={'auth-error-' + key}
                                                role="alert"
                                                className="text-sm text-danger-text"
                                            >
                                                {localizeValidationMessage(message, locale)}
                                            </p>
                                        ))}
                                        <Button type="submit" loading={processing} className="h-11 w-full">
                                            {mode === 'verify'
                                                ? t('Resend verification link', 'ارسال مجدد پیوند تأیید')
                                                : t(...titles[mode])}
                                        </Button>
                                    </div>
                                )}
                            </Form>
                            {(mode === 'login' || mode === 'register') && (
                                <SocialAuthSection
                                    mode={mode}
                                    google={google}
                                    googleClientId={google_client_id}
                                    telegramBotUsername={telegram_bot_username}
                                    telegramCodeEnabled={telegram_code_enabled}
                                />
                            )}
                            {mode === 'login' && <PasskeyLoginButton email={email} />}
                            {mode === 'forgot' && telegram_code_enabled && <TelegramRecoveryPanel />}
                            <nav className="flex flex-wrap justify-center gap-2 text-sm text-muted-foreground [&_a]:font-medium [&_a]:text-foreground [&_a]:underline [&_a]:underline-offset-4 [&_button]:underline">
                                {mode !== 'login' && mode !== 'verify' && (
                                    <Link href="/login">{t('Sign in', 'ورود')}</Link>
                                )}
                                {mode === 'login' && (
                                    <>
                                        <span>{t('New to RoxiFile?', 'حساب ندارید؟')}</span>
                                        <Link href="/register">{t('Create account', 'ایجاد حساب')}</Link>
                                    </>
                                )}
                                {mode === 'verify' && (
                                    <>
                                        <Link href="/files">{t('My files', 'فایل‌های من')}</Link>
                                        <button
                                            type="button"
                                            onClick={() => {
                                                let owner: string | null = null;
                                                try {
                                                    owner = localStorage.getItem(OFFLINE_OWNER_KEY);
                                                } catch {
                                                    owner = null;
                                                }
                                                void clearOfflineSessionOnLogout(owner).finally(() => {
                                                    router.post('/logout');
                                                });
                                            }}
                                        >
                                            {t('Sign out', 'خروج')}
                                        </button>
                                    </>
                                )}
                            </nav>
                        </>
                    )}
                </div>
            </main>
        </div>
    );
}
