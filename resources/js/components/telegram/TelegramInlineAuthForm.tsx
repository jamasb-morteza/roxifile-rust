import { toast } from '@ui-sdk/react/toast';
import { KeyRound, Link2, RefreshCw, RotateCcw, Smartphone, Unlock } from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import type { TelegramConnectionItem } from '@/components/account/TelegramConnectionsSection';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { SegmentedControl, SegmentedControlItem } from '@/components/ui/segmented-control';
import { errorLabel, mutate, RequestError, type Locale } from '@/lib/catalog-ui';
import { TELEGRAM_CONNECTIONS_CHANGED_EVENT } from './telegram-warning-helpers';

type BrowserAuthStep = {
    status: string;
    challenge_id: string | null;
    account_id: string | null;
    qr_login_url?: string | null;
    qr_expires_at?: number | null;
};

interface TelegramInlineAuthFormProps {
    connection: TelegramConnectionItem;
    liveAuthEnabled: boolean;
    locale: Locale;
    autoReconnect?: boolean;
    onAuthorized: () => Promise<void> | void;
    onConnectionUpdated?: () => Promise<void> | void;
}

export function TelegramInlineAuthForm({
    connection,
    liveAuthEnabled,
    locale,
    autoReconnect = false,
    onAuthorized,
    onConnectionUpdated,
}: TelegramInlineAuthFormProps) {
    const t = useCallback((en: string, fa: string) => (locale === 'fa' ? fa : en), [locale]);
    const [method, setMethod] = useState<'phone' | 'qr'>('phone');
    const [step, setStep] = useState<'phone' | 'code' | 'password' | 'qr'>('phone');
    const [challengeId, setChallengeId] = useState<string | null>(null);
    const [phone, setPhone] = useState('');
    const [code, setCode] = useState('');
    const [password, setPassword] = useState('');
    const [botToken, setBotToken] = useState('');
    const [qrUrl, setQrUrl] = useState<string | null>(null);
    const [localState, setLocalState] = useState(connection.state);
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState<string | null>(null);
    const [notice, setNotice] = useState<string | null>(null);
    const autoReconnectedRef = useRef<string | null>(null);

    useEffect(() => {
        setLocalState(connection.state);
    }, [connection.id, connection.state]);

    const resetWizard = useCallback((nextMethod: 'phone' | 'qr' = 'phone') => {
        setMethod(nextMethod);
        setStep(nextMethod === 'qr' ? 'qr' : 'phone');
        setChallengeId(null);
        setCode('');
        setPassword('');
        setBotToken('');
        setQrUrl(null);
    }, []);

    function notifyChanged() {
        window.dispatchEvent(new Event(TELEGRAM_CONNECTIONS_CHANGED_EVENT));
    }

    const handleAuthError = useCallback(
        (err: unknown) => {
            if (err instanceof RequestError && err.status === 410) {
                resetWizard(method);
                setError(
                    t(
                        'The previous sign-in was interrupted. Start again here with a new code or link.',
                        'ورود قبلی متوقف شد. همین‌جا دوباره با کد یا لینک جدید تلاش کنید.',
                    ),
                );
                return;
            }
            if (err instanceof RequestError && err.status === 409 && challengeId !== null) {
                resetWizard(method);
            }
            setError(errorLabel(err, locale));
        },
        [challengeId, locale, method, resetWizard, t],
    );

    const handleReconnect = useCallback(async () => {
        setBusy(true);
        setError(null);
        setNotice(null);
        try {
            await mutate(`/account/telegram-connections/${connection.id}/reconnect`, 'POST');
            setLocalState('pending');
            resetWizard('phone');
            setNotice(t('Session reset. Complete sign-in below.', 'نشست بازنشانی شد. ورود را در ادامه کامل کنید.'));
            notifyChanged();
            await onConnectionUpdated?.();
        } catch (err) {
            handleAuthError(err);
        } finally {
            setBusy(false);
        }
    }, [connection.id, handleAuthError, onConnectionUpdated, resetWizard, t]);

    const needsReconnectBeforeSignIn =
        localState !== 'pending' &&
        (localState === 'invalid_session' ||
            localState === 'invalidated' ||
            connection.authentication_required ||
            connection.dc_migration_required);

    useEffect(() => {
        if (autoReconnect && needsReconnectBeforeSignIn && autoReconnectedRef.current !== connection.id) {
            autoReconnectedRef.current = connection.id;
            void handleReconnect();
        }
    }, [autoReconnect, connection.id, handleReconnect, needsReconnectBeforeSignIn]);

    async function applyStep(res: BrowserAuthStep, fallbackMethod: 'phone' | 'qr', isPoll = false) {
        if (res.status === 'authorized') {
            resetWizard(fallbackMethod);
            setLocalState('authorized');
            toast.success(
                connection.kind === 'bot'
                    ? t('Bot connected.', 'ربات با موفقیت متصل شد.')
                    : t('Telegram connected.', 'تلگرام با موفقیت متصل شد.'),
            );
            notifyChanged();
            await onAuthorized();
            return;
        }
        if (res.status === 'code_required') {
            setChallengeId(res.challenge_id);
            setStep('code');
            setNotice(t('Verification code sent to Telegram.', 'کد تأیید به تلگرام ارسال شد.'));
            return;
        }
        if (res.status === 'qr_required') {
            setChallengeId(res.challenge_id);
            setQrUrl(res.qr_login_url ?? null);
            setStep('qr');
            if (isPoll) {
                setNotice(t('Still waiting for approval in Telegram.', 'هنوز در انتظار تأیید در تلگرام هستیم.'));
            }
            return;
        }
        if (res.status === 'password_required') {
            setChallengeId(res.challenge_id);
            setCode('');
            setPassword('');
            setStep('password');
            setNotice(t('Enter your two-step verification password.', 'رمز تأیید دو مرحله‌ای را وارد کنید.'));
            return;
        }
        if (res.status === 'invalid_code') {
            setCode('');
            setError(
                t(
                    'That code was not accepted. Check Telegram and try again.',
                    'کد واردشده صحیح نیست. دوباره تلاش کنید.',
                ),
            );
            return;
        }
        if (res.status === 'invalid_password') {
            setPassword('');
            setError(
                t(
                    'That two-step password was not accepted. Please try again.',
                    'رمز تأیید دومرحله‌ای صحیح نیست. دوباره تلاش کنید.',
                ),
            );
            return;
        }
        if (res.status === 'sign_up_required') {
            setError(
                t(
                    'This phone number does not have a Telegram account yet.',
                    'برای این شماره هنوز حساب تلگرام ساخته نشده است.',
                ),
            );
            return;
        }
        setError(t('Could not finish Telegram sign-in. Try again.', 'ورود به تلگرام تکمیل نشد. دوباره تلاش کنید.'));
    }

    async function handleReleaseLock() {
        setBusy(true);
        setError(null);
        try {
            await mutate(`/account/telegram-connections/${connection.id}/release-lock`, 'POST');
            setNotice(t('Stale lock released.', 'قفل قدیمی آزاد شد.'));
            notifyChanged();
            await onConnectionUpdated?.();
        } catch (err) {
            handleAuthError(err);
        } finally {
            setBusy(false);
        }
    }

    async function handleResetCircuit() {
        setBusy(true);
        setError(null);
        try {
            await mutate(`/account/telegram-connections/${connection.id}/circuit/reset`, 'POST');
            setNotice(t('Protection state reset.', 'وضعیت حفاظتی اتصال بازنشانی شد.'));
            notifyChanged();
            await onConnectionUpdated?.();
        } catch (err) {
            handleAuthError(err);
        } finally {
            setBusy(false);
        }
    }

    async function handleSendPhone(event: React.FormEvent) {
        event.preventDefault();
        if (!phone.trim() || busy) return;
        setBusy(true);
        setError(null);
        setNotice(null);
        try {
            const res = await mutate<BrowserAuthStep>(
                `/account/telegram-connections/${connection.id}/auth/phone`,
                'POST',
                { phone: phone.trim() },
            );
            await applyStep(res, 'phone');
        } catch (err) {
            handleAuthError(err);
        } finally {
            setBusy(false);
        }
    }

    async function handleVerifyCode(event: React.FormEvent) {
        event.preventDefault();
        if (!code.trim() || !challengeId || busy) return;
        setBusy(true);
        setError(null);
        setNotice(null);
        try {
            const res = await mutate<BrowserAuthStep>(
                `/account/telegram-connections/${connection.id}/auth/code`,
                'POST',
                { challenge_id: challengeId, code: code.trim() },
            );
            await applyStep(res, 'phone');
        } catch (err) {
            handleAuthError(err);
        } finally {
            setBusy(false);
        }
    }

    async function handleVerifyPassword(event: React.FormEvent) {
        event.preventDefault();
        if (!password || !challengeId || busy) return;
        setBusy(true);
        setError(null);
        setNotice(null);
        try {
            const res = await mutate<BrowserAuthStep>(
                `/account/telegram-connections/${connection.id}/auth/password`,
                'POST',
                { challenge_id: challengeId, password },
            );
            await applyStep(res, method);
        } catch (err) {
            handleAuthError(err);
        } finally {
            setBusy(false);
        }
    }

    async function handleStartQr() {
        if (busy) return;
        setBusy(true);
        setError(null);
        setNotice(null);
        try {
            const res = await mutate<BrowserAuthStep>(`/account/telegram-connections/${connection.id}/auth/qr`, 'POST');
            await applyStep(res, 'qr');
        } catch (err) {
            handleAuthError(err);
        } finally {
            setBusy(false);
        }
    }

    async function handlePollQr() {
        if (!challengeId || busy) return;
        setBusy(true);
        setError(null);
        setNotice(null);
        try {
            const res = await mutate<BrowserAuthStep>(
                `/account/telegram-connections/${connection.id}/auth/qr/poll`,
                'POST',
                { challenge_id: challengeId },
            );
            await applyStep(res, 'qr', true);
        } catch (err) {
            handleAuthError(err);
        } finally {
            setBusy(false);
        }
    }

    async function handleCancelChallenge() {
        if (challengeId) {
            await mutate(`/account/telegram-connections/${connection.id}/auth/cancel`, 'POST', {
                challenge_id: challengeId,
            }).catch(() => {});
        }
        resetWizard(method);
        setError(null);
        setNotice(null);
    }

    async function handleBotAuth(event: React.FormEvent) {
        event.preventDefault();
        if (!botToken.trim() || busy) return;
        setBusy(true);
        setError(null);
        setNotice(null);
        try {
            const res = await mutate<BrowserAuthStep>(
                `/account/telegram-connections/${connection.id}/auth/bot`,
                'POST',
                { bot_token: botToken.trim() },
            );
            await applyStep(res, 'phone');
        } catch (err) {
            handleAuthError(err);
        } finally {
            setBusy(false);
        }
    }

    const circuitPaused =
        Boolean(connection.circuit_state && connection.circuit_state !== 'closed') ||
        (connection.cooldown_remaining_ms ?? 0) > 0;

    return (
        <div className="space-y-3" data-telegram-inline-auth-form={connection.id}>
            {error && (
                <p
                    role="alert"
                    className="rounded-lg border border-destructive/40 bg-destructive/10 px-3 py-2 text-xs text-danger-text"
                >
                    {error}
                </p>
            )}
            {notice && (
                <p role="status" className="rounded-lg border bg-muted/50 px-3 py-2 text-xs text-foreground">
                    {notice}
                </p>
            )}

            {circuitPaused && (
                <Button
                    type="button"
                    size="sm"
                    variant="outline"
                    className="w-full"
                    loading={busy}
                    disabled={busy}
                    onClick={() => void handleResetCircuit()}
                >
                    <RefreshCw className="size-3.5" aria-hidden="true" />
                    {t('Reset protection state', 'بازنشانی وضعیت حفاظتی')}
                </Button>
            )}

            {connection.in_use && localState !== 'pending' && (
                <Button
                    type="button"
                    size="sm"
                    variant="outline"
                    className="w-full"
                    loading={busy}
                    disabled={busy}
                    onClick={() => void handleReleaseLock()}
                >
                    <Unlock className="size-3.5" aria-hidden="true" />
                    {t('Release stale lock', 'آزادسازی قفل قدیمی')}
                </Button>
            )}

            {localState !== 'pending' ? (
                <div className="space-y-2.5 rounded-xl border bg-muted/20 p-3">
                    <p className="text-xs text-muted-foreground">
                        {t(
                            'Reset this session to sign in again right here.',
                            'برای ورود مجدد همین‌جا، نشست این حساب را بازنشانی کنید.',
                        )}
                    </p>
                    <Button
                        type="button"
                        size="sm"
                        className="w-full"
                        loading={busy}
                        disabled={busy}
                        data-inline-auth-reconnect
                        onClick={() => void handleReconnect()}
                    >
                        <RotateCcw className="size-3.5" aria-hidden="true" />
                        {t('Reconnect account', 'اتصال مجدد حساب')}
                    </Button>
                </div>
            ) : !liveAuthEnabled ? (
                <p className="rounded-lg border border-amber-500/30 bg-amber-500/10 p-3 text-xs text-amber-800 dark:text-amber-200">
                    {t(
                        'Live Telegram authentication (`grammers-client`) is disabled on this server build.',
                        'ورود زنده تلگرام (`grammers-client`) در این نسخه از سرور فعال نیست.',
                    )}
                </p>
            ) : connection.kind === 'bot' ? (
                <form onSubmit={(e) => void handleBotAuth(e)} className="space-y-2.5">
                    <div className="space-y-1">
                        <Label htmlFor={`inline-bot-${connection.id}`} className="text-xs">
                            {t('Bot token (from @BotFather)', 'توکن ربات (از @BotFather)')}
                        </Label>
                        <Input
                            id={`inline-bot-${connection.id}`}
                            type="password"
                            dir="ltr"
                            value={botToken}
                            onChange={(e) => setBotToken(e.target.value)}
                            placeholder="123456:ABC..."
                            required
                        />
                    </div>
                    <Button
                        type="submit"
                        size="sm"
                        className="w-full"
                        loading={busy}
                        disabled={busy || !botToken.trim()}
                    >
                        <KeyRound className="size-3.5" aria-hidden="true" />
                        {t('Authorize bot', 'اتصال ربات')}
                    </Button>
                </form>
            ) : (
                <div className="space-y-3">
                    {step === 'phone' && (
                        <SegmentedControl
                            aria-label={t('Sign-in method', 'روش ورود')}
                            value={method}
                            className="w-full"
                            onValueChange={(next) => {
                                if (next === 'phone' || next === 'qr') {
                                    setMethod(next);
                                    setError(null);
                                    setNotice(null);
                                }
                            }}
                        >
                            <SegmentedControlItem value="phone" className="flex-1 gap-1.5 text-xs">
                                <Smartphone className="size-3.5" aria-hidden="true" />
                                {t('Phone code', 'شماره و کد')}
                            </SegmentedControlItem>
                            <SegmentedControlItem value="qr" className="flex-1 gap-1.5 text-xs">
                                <Link2 className="size-3.5" aria-hidden="true" />
                                {t('Login link', 'لینک ورود')}
                            </SegmentedControlItem>
                        </SegmentedControl>
                    )}

                    {step === 'phone' && method === 'phone' && (
                        <form onSubmit={(e) => void handleSendPhone(e)} className="space-y-2.5">
                            <div className="space-y-1">
                                <Label htmlFor={`inline-phone-${connection.id}`} className="text-xs">
                                    {t('Phone number (with country code)', 'شماره تلفن (با کد کشور)')}
                                </Label>
                                <Input
                                    id={`inline-phone-${connection.id}`}
                                    dir="ltr"
                                    value={phone}
                                    onChange={(e) => setPhone(e.target.value)}
                                    placeholder="+989121234567"
                                    required
                                />
                            </div>
                            <Button
                                type="submit"
                                size="sm"
                                className="w-full"
                                loading={busy}
                                disabled={busy || !phone.trim()}
                            >
                                <KeyRound className="size-3.5" aria-hidden="true" />
                                {t('Send Telegram code', 'ارسال کد تلگرام')}
                            </Button>
                        </form>
                    )}

                    {step === 'phone' && method === 'qr' && (
                        <Button
                            type="button"
                            size="sm"
                            className="w-full"
                            loading={busy}
                            disabled={busy}
                            onClick={() => void handleStartQr()}
                        >
                            <Link2 className="size-3.5" aria-hidden="true" />
                            {t('Generate login link', 'دریافت لینک ورود')}
                        </Button>
                    )}

                    {step === 'qr' && (
                        <div className="space-y-2.5">
                            <div className="space-y-1">
                                <Label htmlFor={`inline-qr-${connection.id}`} className="text-xs">
                                    {t('Telegram login link', 'لینک ورود تلگرام')}
                                </Label>
                                <Input id={`inline-qr-${connection.id}`} dir="ltr" readOnly value={qrUrl ?? ''} />
                            </div>
                            <div className="flex flex-wrap gap-2">
                                <Button
                                    type="button"
                                    size="sm"
                                    className="flex-1"
                                    loading={busy}
                                    disabled={busy}
                                    onClick={() => void handlePollQr()}
                                >
                                    <RefreshCw className="size-3.5" aria-hidden="true" />
                                    {t('Check approval', 'بررسی تأیید')}
                                </Button>
                                <Button
                                    type="button"
                                    size="sm"
                                    variant="outline"
                                    disabled={busy}
                                    onClick={() => void handleCancelChallenge()}
                                >
                                    {t('Cancel', 'انصراف')}
                                </Button>
                            </div>
                        </div>
                    )}

                    {step === 'code' && (
                        <form onSubmit={(e) => void handleVerifyCode(e)} className="space-y-2.5">
                            <div className="space-y-1">
                                <Label htmlFor={`inline-code-${connection.id}`} className="text-xs">
                                    {t('Verification code', 'کد تأیید')}
                                </Label>
                                <Input
                                    id={`inline-code-${connection.id}`}
                                    dir="ltr"
                                    value={code}
                                    onChange={(e) => setCode(e.target.value)}
                                    placeholder="12345"
                                    required
                                />
                            </div>
                            <div className="flex flex-wrap gap-2">
                                <Button
                                    type="submit"
                                    size="sm"
                                    className="flex-1"
                                    loading={busy}
                                    disabled={busy || !code.trim()}
                                >
                                    {t('Verify code', 'تأیید کد')}
                                </Button>
                                <Button
                                    type="button"
                                    size="sm"
                                    variant="outline"
                                    disabled={busy}
                                    onClick={() => void handleCancelChallenge()}
                                >
                                    {t('Cancel', 'انصراف')}
                                </Button>
                            </div>
                        </form>
                    )}

                    {step === 'password' && (
                        <form onSubmit={(e) => void handleVerifyPassword(e)} className="space-y-2.5">
                            <div className="space-y-1">
                                <Label htmlFor={`inline-2fa-${connection.id}`} className="text-xs">
                                    {t('Two-step verification password', 'رمز تأیید دو مرحله‌ای')}
                                </Label>
                                <Input
                                    id={`inline-2fa-${connection.id}`}
                                    type="password"
                                    value={password}
                                    onChange={(e) => setPassword(e.target.value)}
                                    required
                                />
                            </div>
                            <div className="flex flex-wrap gap-2">
                                <Button type="submit" size="sm" className="flex-1" loading={busy} disabled={busy}>
                                    {t('Verify password', 'تأیید رمز')}
                                </Button>
                                <Button
                                    type="button"
                                    size="sm"
                                    variant="outline"
                                    disabled={busy}
                                    onClick={() => void handleCancelChallenge()}
                                >
                                    {t('Cancel', 'انصراف')}
                                </Button>
                            </div>
                        </form>
                    )}
                </div>
            )}
        </div>
    );
}
