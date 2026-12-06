import { Button, buttonVariants } from '@/components/ui/button';
import { Card, CardContent, CardHeader } from '@/components/ui/card';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { FolderClosed } from 'lucide-react';
import { clearOfflineOwner } from '../../lib/offline-pins';
import { useEffect } from 'react';
import { AccountStatus, useAccountText } from '@/components/account/AccountFields';
import { useLocale } from '../../lib/ui-preferences';
import AppearanceControls from '@/components/account/AppearanceControls';
import { Head, Form, Link, usePage } from '@inertiajs/react';

type Mode = 'login' | 'register' | 'forgot' | 'reset' | 'verify' | 'expired';
interface Props {
    mode: Mode;
    email?: string;
    token?: string;
    google?: boolean;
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

export default function AccountForm({ mode, email, token, google }: Props) {
    const { status } = usePage().props;
    const t = useAccountText();
    const locale = useLocale();
    const direction = locale === 'fa' ? 'rtl' : 'ltr';
    useEffect(() => {
        if (mode !== 'verify') clearOfflineOwner();
    }, [mode]);
    return (
        <main
            lang={locale}
            dir={direction}
            className="flex min-h-dvh items-center justify-center bg-background p-4 text-foreground sm:p-6"
        >
            <Head title={t(...titles[mode])} />
            <Card className="w-full max-w-sm gap-5 shadow-none">
                <CardHeader className="gap-4">
                    <AppearanceControls />
                    <div className="flex items-center gap-2 text-sm font-semibold">
                        <span className="flex size-8 items-center justify-center rounded-md bg-primary text-primary-foreground">
                            <FolderClosed className="size-4" aria-hidden="true" />
                        </span>
                        RoxiFile
                    </div>
                    <h1 className="text-xl font-semibold tracking-tight">{t(...titles[mode])}</h1>
                </CardHeader>
                <CardContent className="space-y-4">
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
                                        )}
                                        {Object.entries(errors).map(([key, message]) => (
                                            <p
                                                key={key}
                                                id={'auth-error-' + key}
                                                role="alert"
                                                className="text-sm text-danger-text"
                                            >
                                                {message}
                                            </p>
                                        ))}
                                        <Button type="submit" disabled={processing} className="w-full">
                                            {mode === 'verify'
                                                ? t('Resend verification link', 'ارسال مجدد پیوند تأیید')
                                                : t(...titles[mode])}
                                        </Button>
                                    </div>
                                )}
                            </Form>
                            {google && (mode === 'login' || mode === 'register') && (
                                <a
                                    className={buttonVariants({ variant: 'outline', className: 'w-full' })}
                                    href="/auth/google/redirect"
                                >
                                    {t('Continue with Google', 'ادامه با گوگل')}
                                </a>
                            )}
                            <nav className="flex flex-wrap gap-3 text-sm text-muted-foreground [&_a]:underline [&_button]:underline">
                                {mode !== 'login' && mode !== 'verify' && (
                                    <Link href="/login">{t('Sign in', 'ورود')}</Link>
                                )}
                                {mode === 'login' && (
                                    <>
                                        <Link href="/register">{t('Create account', 'ایجاد حساب')}</Link>
                                        <Link href="/forgot-password">
                                            {t('Forgot password?', 'رمز عبور را فراموش کرده‌اید؟')}
                                        </Link>
                                    </>
                                )}
                                {mode === 'verify' && (
                                    <>
                                        <Link href="/files">{t('My files', 'فایل‌های من')}</Link>
                                        <Link href="/logout" method="post" as="button" onClick={clearOfflineOwner}>
                                            {t('Sign out', 'خروج')}
                                        </Link>
                                    </>
                                )}
                            </nav>
                        </>
                    )}
                </CardContent>
            </Card>
        </main>
    );
}
