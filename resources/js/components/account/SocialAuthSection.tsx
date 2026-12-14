import { Button, buttonVariants } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { router } from '@inertiajs/react';
import { useEffect, useId, useRef, useState } from 'react';
import { useAccountText } from './AccountFields';
import { localizeValidationMessage } from '../../lib/localized-errors';
import { useLocale } from '../../lib/ui-preferences';

interface GoogleCredentialResponse {
    credential?: string;
}

interface GooglePromptMomentNotification {
    isDisplayed?: () => boolean;
    isNotDisplayed?: () => boolean;
    isSkippedMoment?: () => boolean;
}

export interface TelegramWidgetUser {
    id: number;
    first_name: string;
    last_name?: string;
    username?: string;
    photo_url?: string;
    auth_date: number;
    hash: string;
}

declare global {
    interface Window {
        google?: {
            accounts?: {
                id?: {
                    initialize: (config: {
                        client_id: string;
                        callback: (response: GoogleCredentialResponse) => void;
                        auto_select?: boolean;
                        cancel_on_tap_outside?: boolean;
                        context?: 'signin' | 'signup' | 'use';
                        itp_support?: boolean;
                    }) => void;
                    prompt: (listener?: (notification: GooglePromptMomentNotification) => void) => void;
                    cancel: () => void;
                };
            };
        };
        __roxiTelegramAuth?: (user: TelegramWidgetUser) => void;
    }
}

interface TelegramWidgetProps {
    botUsername: string;
    endpoint: string;
    size?: 'large' | 'medium' | 'small';
    onPendingChange?: (pending: boolean) => void;
    onErrorMessage?: (message: string | null) => void;
}

export function TelegramLoginWidget({
    botUsername,
    endpoint,
    size = 'large',
    onPendingChange,
    onErrorMessage,
}: TelegramWidgetProps) {
    const containerRef = useRef<HTMLDivElement | null>(null);
    const onPendingRef = useRef(onPendingChange);
    const onErrorRef = useRef(onErrorMessage);
    onPendingRef.current = onPendingChange;
    onErrorRef.current = onErrorMessage;

    useEffect(() => {
        const container = containerRef.current;
        const normalizedBot = botUsername.trim().replace(/^@/, '');
        if (!container || !normalizedBot) return;

        const handler = (user: TelegramWidgetUser) => {
            onErrorRef.current?.(null);
            router.post(
                endpoint,
                {
                    id: user.id,
                    first_name: user.first_name,
                    last_name: user.last_name ?? null,
                    username: user.username ?? null,
                    photo_url: user.photo_url ?? null,
                    auth_date: user.auth_date,
                    hash: user.hash,
                },
                {
                    preserveScroll: true,
                    onStart: () => onPendingRef.current?.(true),
                    onFinish: () => onPendingRef.current?.(false),
                    onError: (errors) => {
                        const firstError = Object.values(errors)[0];
                        if (typeof firstError === 'string') {
                            onErrorRef.current?.(firstError);
                        }
                    },
                },
            );
        };

        window.__roxiTelegramAuth = handler;
        container.innerHTML = '';

        const script = document.createElement('script');
        script.async = true;
        script.src = 'https://telegram.org/js/telegram-widget.js?22';
        script.setAttribute('data-telegram-login', normalizedBot);
        script.setAttribute('data-size', size);
        script.setAttribute('data-radius', '8');
        script.setAttribute('data-request-access', 'write');
        script.setAttribute('data-onauth', '__roxiTelegramAuth(user)');
        container.appendChild(script);

        return () => {
            if (window.__roxiTelegramAuth === handler) {
                delete window.__roxiTelegramAuth;
            }
            container.innerHTML = '';
        };
    }, [botUsername, endpoint, size]);

    return <div ref={containerRef} className="flex min-h-10 items-center justify-center" />;
}

interface SocialAuthSectionProps {
    mode: 'login' | 'register';
    google?: boolean;
    googleClientId?: string | null;
    telegramBotUsername?: string | null;
    telegramCodeEnabled?: boolean;
}

export default function SocialAuthSection({
    mode,
    google,
    googleClientId,
    telegramBotUsername,
    telegramCodeEnabled,
}: SocialAuthSectionProps) {
    const t = useAccountText();
    const locale = useLocale();
    const idPrefix = useId();
    const [pending, setPending] = useState(false);
    const [socialError, setSocialError] = useState<string | null>(null);
    const [codePanelOpen, setCodePanelOpen] = useState(false);
    const [codeStep, setCodeStep] = useState<'request' | 'verify'>('request');
    const [identifier, setIdentifier] = useState('');
    const [code, setCode] = useState('');
    const [codeErrors, setCodeErrors] = useState<Record<string, string>>({});

    const hasGoogle = Boolean(google);
    const normalizedGoogleClientId = googleClientId?.trim() || '';
    const normalizedTelegramBot = telegramBotUsername?.trim().replace(/^@/, '') || '';
    const hasTelegramWidget = Boolean(normalizedTelegramBot);
    const canRequestTelegramCode = Boolean(telegramCodeEnabled || hasTelegramWidget);
    const hasTelegramSection = hasTelegramWidget || canRequestTelegramCode;
    const showCodePanel = canRequestTelegramCode && (!hasTelegramWidget || codePanelOpen);

    useEffect(() => {
        if (!hasGoogle || !normalizedGoogleClientId) return;
        let cancelled = false;

        const initOneTap = () => {
            if (cancelled) return;
            const gsi = window.google?.accounts?.id;
            if (!gsi) return;
            gsi.initialize({
                client_id: normalizedGoogleClientId,
                callback: (response) => {
                    if (!response.credential) return;
                    setSocialError(null);
                    router.post(
                        '/auth/google/one-tap',
                        { credential: response.credential },
                        {
                            onStart: () => setPending(true),
                            onFinish: () => setPending(false),
                            onError: (errors) => {
                                const first = Object.values(errors)[0];
                                if (typeof first === 'string') setSocialError(first);
                            },
                        },
                    );
                },
                auto_select: false,
                cancel_on_tap_outside: true,
                context: mode === 'register' ? 'signup' : 'signin',
                itp_support: true,
            });
            gsi.prompt();
        };

        if (window.google?.accounts?.id) {
            initOneTap();
        } else {
            const existing = document.getElementById('google-identity-services') as HTMLScriptElement | null;
            if (existing) {
                existing.addEventListener('load', initOneTap);
            } else {
                const script = document.createElement('script');
                script.id = 'google-identity-services';
                script.src = 'https://accounts.google.com/gsi/client';
                script.async = true;
                script.defer = true;
                script.addEventListener('load', initOneTap);
                document.head.appendChild(script);
            }
        }

        return () => {
            cancelled = true;
            window.google?.accounts?.id?.cancel();
            const existing = document.getElementById('google-identity-services');
            existing?.removeEventListener('load', initOneTap);
        };
    }, [hasGoogle, normalizedGoogleClientId, mode]);

    if (!hasGoogle && !hasTelegramSection) {
        return null;
    }

    function submitCodeRequest(event: React.FormEvent) {
        event.preventDefault();
        setCodeErrors({});
        setSocialError(null);
        router.post(
            '/auth/telegram/code/request',
            { identifier },
            {
                preserveScroll: true,
                onStart: () => setPending(true),
                onFinish: () => setPending(false),
                onSuccess: () => setCodeStep('verify'),
                onError: (errors) => setCodeErrors(errors),
            },
        );
    }

    function submitCodeVerify(event: React.FormEvent) {
        event.preventDefault();
        setCodeErrors({});
        setSocialError(null);
        router.post(
            '/auth/telegram/code/verify',
            { identifier, code },
            {
                preserveScroll: true,
                onStart: () => setPending(true),
                onFinish: () => setPending(false),
                onError: (errors) => setCodeErrors(errors),
            },
        );
    }

    return (
        <div className="space-y-3.5">
            <div className="flex items-center gap-3 text-xs text-muted-foreground">
                <span className="h-px flex-1 bg-border" />
                {t('or', 'یا')}
                <span className="h-px flex-1 bg-border" />
            </div>

            {socialError && (
                <p role="alert" className="text-sm text-danger-text">
                    {localizeValidationMessage(socialError, locale)}
                </p>
            )}

            {hasGoogle && (
                <a
                    className={buttonVariants({ variant: 'outline', className: 'h-11 w-full gap-2' })}
                    href="/auth/google/redirect"
                    aria-disabled={pending || undefined}
                >
                    <svg viewBox="0 0 24 24" className="size-4 shrink-0" aria-hidden="true">
                        <path
                            fill="#EA4335"
                            d="M12 10.2v3.9h5.5c-.2 1.3-1.5 3.9-5.5 3.9-3.3 0-6-2.7-6-6s2.7-6 6-6c1.9 0 3.2.8 3.9 1.5l2.7-2.6C16.9 3.3 14.7 2.4 12 2.4 6.7 2.4 2.4 6.7 2.4 12s4.3 9.6 9.6 9.6c5.5 0 9.2-3.9 9.2-9.4 0-.6-.1-1.1-.2-1.6H12z"
                        />
                    </svg>
                    {t('Continue with Google', 'ادامه با گوگل')}
                </a>
            )}

            {hasTelegramSection && (
                <div className="space-y-2.5 rounded-lg border border-border/75 bg-muted/20 p-3">
                    {hasTelegramWidget && (
                        <TelegramLoginWidget
                            botUsername={normalizedTelegramBot}
                            endpoint="/auth/telegram/callback"
                            onPendingChange={setPending}
                            onErrorMessage={setSocialError}
                        />
                    )}
                    {hasTelegramWidget && canRequestTelegramCode && (
                        <div className="text-center">
                            <button
                                type="button"
                                onClick={() => setCodePanelOpen((prev) => !prev)}
                                className="text-xs text-muted-foreground underline underline-offset-4 hover:text-foreground"
                            >
                                {codePanelOpen
                                    ? t('Hide Telegram code sign-in', 'بستن ورود با کد تلگرام')
                                    : t('Sign in with Telegram code', 'ورود با کد تلگرام')}
                            </button>
                        </div>
                    )}
                    {!hasTelegramWidget && canRequestTelegramCode && (
                        <p className="text-xs font-medium text-muted-foreground">
                            {t('Sign in with Telegram code', 'ورود با کد تلگرام')}
                        </p>
                    )}

                    {showCodePanel && (
                        <div className={hasTelegramWidget ? 'space-y-3 border-t border-border/60 pt-3' : 'space-y-3'}>
                            {codeStep === 'request' ? (
                                <form onSubmit={submitCodeRequest} className="space-y-2.5">
                                    <div className="space-y-1.5">
                                        <Label htmlFor={`${idPrefix}-tg-identifier`} className="text-xs">
                                            {t(
                                                'Telegram @username, numeric ID, or linked email',
                                                'نام کاربری @تلگرام، شناسه عددی یا ایمیل متصل',
                                            )}
                                        </Label>
                                        <Input
                                            id={`${idPrefix}-tg-identifier`}
                                            dir="ltr"
                                            className="h-10"
                                            value={identifier}
                                            onChange={(event) => setIdentifier(event.target.value)}
                                            placeholder="@username"
                                            required
                                            maxLength={255}
                                        />
                                    </div>
                                    {codeErrors.identifier && (
                                        <p role="alert" className="text-xs text-danger-text">
                                            {localizeValidationMessage(codeErrors.identifier, locale)}
                                        </p>
                                    )}
                                    <Button type="submit" variant="secondary" disabled={pending} className="h-9 w-full">
                                        {t('Send code via Telegram', 'ارسال کد به تلگرام')}
                                    </Button>
                                </form>
                            ) : (
                                <form onSubmit={submitCodeVerify} className="space-y-2.5">
                                    <p className="text-xs text-muted-foreground">
                                        {t(
                                            'Enter the 6-digit code sent to your Telegram account:',
                                            'کد ۶ رقمی ارسال‌شده به تلگرام خود را وارد کنید:',
                                        )}{' '}
                                        <bdi>{identifier}</bdi>
                                    </p>
                                    <div className="space-y-1.5">
                                        <Label htmlFor={`${idPrefix}-tg-code`} className="text-xs">
                                            {t('6-digit Telegram code', 'کد ۶ رقمی تلگرام')}
                                        </Label>
                                        <Input
                                            id={`${idPrefix}-tg-code`}
                                            dir="ltr"
                                            inputMode="numeric"
                                            autoComplete="one-time-code"
                                            className="h-10"
                                            value={code}
                                            onChange={(event) => setCode(event.target.value)}
                                            placeholder="123456"
                                            required
                                            maxLength={16}
                                        />
                                    </div>
                                    {Object.entries(codeErrors).map(([key, msg]) => (
                                        <p key={key} role="alert" className="text-xs text-danger-text">
                                            {localizeValidationMessage(msg, locale)}
                                        </p>
                                    ))}
                                    <div className="flex gap-2">
                                        <Button
                                            type="button"
                                            variant="ghost"
                                            size="sm"
                                            disabled={pending}
                                            onClick={() => {
                                                setCode('');
                                                setCodeStep('request');
                                            }}
                                        >
                                            {t('Back', 'بازگشت')}
                                        </Button>
                                        <Button type="submit" disabled={pending} className="h-9 flex-1">
                                            {t('Sign in with code', 'ورود با کد')}
                                        </Button>
                                    </div>
                                </form>
                            )}
                        </div>
                    )}
                </div>
            )}
        </div>
    );
}

export function TelegramOtpLinkForm({ onPendingChange }: { onPendingChange?: (pending: boolean) => void }) {
    const t = useAccountText();
    const locale = useLocale();
    const idPrefix = useId();
    const [recipient, setRecipient] = useState('');
    const [code, setCode] = useState('');
    const [step, setStep] = useState<'request' | 'verify'>('request');
    const [busy, setBusy] = useState(false);
    const [errors, setErrors] = useState<Record<string, string>>({});

    function submitRequest(event: React.FormEvent) {
        event.preventDefault();
        setErrors({});
        router.post(
            '/account/telegram/link-code/request',
            { recipient },
            {
                preserveScroll: true,
                onStart: () => {
                    setBusy(true);
                    onPendingChange?.(true);
                },
                onFinish: () => {
                    setBusy(false);
                    onPendingChange?.(false);
                },
                onSuccess: () => setStep('verify'),
                onError: (errs) => setErrors(errs),
            },
        );
    }

    function submitVerify(event: React.FormEvent) {
        event.preventDefault();
        setErrors({});
        router.post(
            '/account/telegram/link-code/verify',
            { recipient, code },
            {
                preserveScroll: true,
                onStart: () => {
                    setBusy(true);
                    onPendingChange?.(true);
                },
                onFinish: () => {
                    setBusy(false);
                    onPendingChange?.(false);
                },
                onError: (errs) => setErrors(errs),
            },
        );
    }

    return step === 'request' ? (
        <form onSubmit={submitRequest} className="max-w-sm space-y-2.5">
            <div className="space-y-1.5">
                <Label htmlFor={`${idPrefix}-link-recipient`} className="text-xs">
                    {t('Telegram @username or numeric ID', 'نام کاربری @تلگرام یا شناسه عددی')}
                </Label>
                <Input
                    id={`${idPrefix}-link-recipient`}
                    dir="ltr"
                    className="h-9"
                    value={recipient}
                    onChange={(event) => setRecipient(event.target.value)}
                    placeholder="@username"
                    required
                    maxLength={64}
                />
            </div>
            {errors.recipient && (
                <p role="alert" className="text-xs text-danger-text">
                    {localizeValidationMessage(errors.recipient, locale)}
                </p>
            )}
            <Button type="submit" variant="outline" size="sm" disabled={busy}>
                {t('Send link verification code', 'ارسال کد تأیید اتصال')}
            </Button>
        </form>
    ) : (
        <form onSubmit={submitVerify} className="max-w-sm space-y-2.5">
            <p className="text-xs text-muted-foreground">
                {t('Enter the 6-digit code sent to:', 'کد ۶ رقمی ارسال‌شده به این حساب را وارد کنید:')}{' '}
                <bdi>{recipient}</bdi>
            </p>
            <div className="space-y-1.5">
                <Label htmlFor={`${idPrefix}-link-code`} className="text-xs">
                    {t('6-digit Telegram code', 'کد ۶ رقمی تلگرام')}
                </Label>
                <Input
                    id={`${idPrefix}-link-code`}
                    dir="ltr"
                    inputMode="numeric"
                    className="h-9"
                    value={code}
                    onChange={(event) => setCode(event.target.value)}
                    placeholder="123456"
                    required
                    maxLength={16}
                />
            </div>
            {Object.entries(errors).map(([key, msg]) => (
                <p key={key} role="alert" className="text-xs text-danger-text">
                    {localizeValidationMessage(msg, locale)}
                </p>
            ))}
            <div className="flex gap-2">
                <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    disabled={busy}
                    onClick={() => {
                        setCode('');
                        setStep('request');
                    }}
                >
                    {t('Back', 'بازگشت')}
                </Button>
                <Button type="submit" size="sm" disabled={busy}>
                    {t('Verify & link Telegram', 'تأیید و اتصال تلگرام')}
                </Button>
            </div>
        </form>
    );
}

export function TelegramRecoveryPanel() {
    const t = useAccountText();
    const locale = useLocale();
    const idPrefix = useId();
    const [open, setOpen] = useState(false);
    const [step, setStep] = useState<'request' | 'reset'>('request');
    const [identifier, setIdentifier] = useState('');
    const [code, setCode] = useState('');
    const [password, setPassword] = useState('');
    const [passwordConfirmation, setPasswordConfirmation] = useState('');
    const [busy, setBusy] = useState(false);
    const [errors, setErrors] = useState<Record<string, string>>({});

    function submitRequest(event: React.FormEvent) {
        event.preventDefault();
        setErrors({});
        router.post(
            '/auth/telegram/recovery/request',
            { identifier },
            {
                preserveScroll: true,
                onStart: () => setBusy(true),
                onFinish: () => setBusy(false),
                onSuccess: () => setStep('reset'),
                onError: (errs) => setErrors(errs),
            },
        );
    }

    function submitReset(event: React.FormEvent) {
        event.preventDefault();
        setErrors({});
        router.post(
            '/auth/telegram/recovery/reset',
            { identifier, code, password, password_confirmation: passwordConfirmation },
            {
                preserveScroll: true,
                onStart: () => setBusy(true),
                onFinish: () => setBusy(false),
                onError: (errs) => setErrors(errs),
            },
        );
    }

    return (
        <div className="space-y-3 border-t border-border/60 pt-3">
            <button
                type="button"
                onClick={() => setOpen((prev) => !prev)}
                className="block w-full text-center text-xs text-muted-foreground underline underline-offset-4 hover:text-foreground"
            >
                {open
                    ? t('Hide Telegram password recovery', 'بستن بازیابی رمز با تلگرام')
                    : t('Reset password with Telegram code', 'بازنشانی رمز عبور با کد تلگرام')}
            </button>
            {open &&
                (step === 'request' ? (
                    <form onSubmit={submitRequest} className="space-y-2.5">
                        <div className="space-y-1.5">
                            <Label htmlFor={`${idPrefix}-rec-id`} className="text-xs">
                                {t(
                                    'Telegram @username, numeric ID, or linked email',
                                    'نام کاربری @تلگرام، شناسه عددی یا ایمیل متصل',
                                )}
                            </Label>
                            <Input
                                id={`${idPrefix}-rec-id`}
                                dir="ltr"
                                className="h-10"
                                value={identifier}
                                onChange={(event) => setIdentifier(event.target.value)}
                                placeholder="@username"
                                required
                                maxLength={255}
                            />
                        </div>
                        {errors.identifier && (
                            <p role="alert" className="text-xs text-danger-text">
                                {localizeValidationMessage(errors.identifier, locale)}
                            </p>
                        )}
                        <Button type="submit" variant="secondary" disabled={busy} className="h-9 w-full">
                            {t('Send recovery code via Telegram', 'ارسال کد بازیابی به تلگرام')}
                        </Button>
                    </form>
                ) : (
                    <form onSubmit={submitReset} className="space-y-2.5">
                        <div className="space-y-1.5">
                            <Label htmlFor={`${idPrefix}-rec-code`} className="text-xs">
                                {t('6-digit Telegram code', 'کد ۶ رقمی تلگرام')}
                            </Label>
                            <Input
                                id={`${idPrefix}-rec-code`}
                                dir="ltr"
                                inputMode="numeric"
                                className="h-10"
                                value={code}
                                onChange={(event) => setCode(event.target.value)}
                                placeholder="123456"
                                required
                                maxLength={16}
                            />
                        </div>
                        <div className="space-y-1.5">
                            <Label htmlFor={`${idPrefix}-rec-pw`} className="text-xs">
                                {t('New password', 'رمز عبور جدید')}
                            </Label>
                            <Input
                                id={`${idPrefix}-rec-pw`}
                                type="password"
                                className="h-10"
                                value={password}
                                onChange={(event) => setPassword(event.target.value)}
                                required
                                autoComplete="new-password"
                            />
                        </div>
                        <div className="space-y-1.5">
                            <Label htmlFor={`${idPrefix}-rec-pw2`} className="text-xs">
                                {t('Confirm password', 'تکرار رمز عبور')}
                            </Label>
                            <Input
                                id={`${idPrefix}-rec-pw2`}
                                type="password"
                                className="h-10"
                                value={passwordConfirmation}
                                onChange={(event) => setPasswordConfirmation(event.target.value)}
                                required
                                autoComplete="new-password"
                            />
                        </div>
                        {Object.entries(errors).map(([key, msg]) => (
                            <p key={key} role="alert" className="text-xs text-danger-text">
                                {localizeValidationMessage(msg, locale)}
                            </p>
                        ))}
                        <div className="flex gap-2">
                            <Button
                                type="button"
                                variant="ghost"
                                size="sm"
                                disabled={busy}
                                onClick={() => {
                                    setCode('');
                                    setStep('request');
                                }}
                            >
                                {t('Back', 'بازگشت')}
                            </Button>
                            <Button type="submit" disabled={busy} className="h-9 flex-1">
                                {t('Reset password', 'بازنشانی رمز عبور')}
                            </Button>
                        </div>
                    </form>
                ))}
        </div>
    );
}
