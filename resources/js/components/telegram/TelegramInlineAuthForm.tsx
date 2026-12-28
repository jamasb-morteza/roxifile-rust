import { toast } from '@ui-sdk/react/toast';
import { KeyRound, Link2, RefreshCw, RotateCcw, Smartphone, Unlock, UserRoundCog } from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import type { TelegramConnectionItem } from '@/components/account/TelegramConnectionsSection';
import { Button } from '@/components/ui/button';
import { normalizeTelegramDigits } from '@/lib/telegram-phone';
import { TelegramPhoneInput } from '@/components/telegram/TelegramPhoneInput';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { SegmentedControl, SegmentedControlItem } from '@/components/ui/segmented-control';
import { errorLabel, mutate, RequestError, type Locale } from '@/lib/catalog-ui';
import { TelegramLoginQr, telegramQrToken, type TelegramQrToken } from './TelegramLoginQr';
import { TelegramMtprotoDisclosureCard } from './TelegramTrustDisclosures';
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
    activeMatch?: TelegramConnectionItem;
    onUseActive: (active: TelegramConnectionItem) => void;
    liveAuthEnabled: boolean;
    locale: Locale;
    autoReconnect?: boolean;
    initiallyChanging?: boolean;
    hasLinkedDestinations: boolean;
    onAuthorized: (changed: boolean) => Promise<void> | void;
    onSeparateConnection: () => void;
    onBusyChange?: (busy: boolean) => void;
    onConnectionUpdated?: () => Promise<void> | void;
}

export function TelegramInlineAuthForm({
    connection,
    activeMatch,
    onUseActive,
    liveAuthEnabled,
    locale,
    autoReconnect = false,
    initiallyChanging = false,
    hasLinkedDestinations,
    onAuthorized,
    onSeparateConnection,
    onBusyChange,
    onConnectionUpdated,
}: TelegramInlineAuthFormProps) {
    const t = useCallback((en: string, fa: string) => (locale === 'fa' ? fa : en), [locale]);
    const bound = connection.kind === 'personal' && Boolean(connection.account_id);
    const unverifiedPhone = bound && !connection.has_verified_phone;
    const [changing, setChanging] = useState(initiallyChanging);
    const [serverRequiresSeparate, setServerRequiresSeparate] = useState(false);
    const needsSeparate =
        serverRequiresSeparate ||
        hasLinkedDestinations ||
        connection.shared_enabled ||
        connection.destination_kind !== 'saved_messages' ||
        connection.used_bytes !== '0';
    const [method, setMethod] = useState<'phone' | 'qr'>(unverifiedPhone || initiallyChanging ? 'qr' : 'phone');
    const [step, setStep] = useState<'phone' | 'code' | 'password' | 'qr'>('phone');
    const useExisting = !changing && step === 'phone' && activeMatch;
    const [challengeId, setChallengeId] = useState<string | null>(null);
    const [phone, setPhone] = useState('');
    const [code, setCode] = useState('');
    const [password, setPassword] = useState('');
    const [botToken, setBotToken] = useState('');
    const [qrToken, setQrToken] = useState<TelegramQrToken | null>(null);
    const [localState, setLocalState] = useState(connection.state);
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState<string | null>(null);
    const [notice, setNotice] = useState<string | null>(null);
    const activeChallenge = useRef<string | null>(null);
    useEffect(() => {
        activeChallenge.current = challengeId;
    }, [challengeId]);
    useEffect(
        () => () => {
            const pending = activeChallenge.current;
            if (pending) {
                void mutate(`/account/telegram-connections/${connection.id}/auth/cancel`, 'POST', {
                    challenge_id: pending,
                }).catch(() => {});
            }
        },
        [connection.id],
    );
    useEffect(() => {
        onBusyChange?.(busy);
        return () => onBusyChange?.(false);
    }, [busy, onBusyChange]);
    const autoReconnectedRef = useRef<string | null>(null);

    useEffect(() => {
        setLocalState(connection.state);
    }, [connection.id, connection.state]);

    const resetWizard = useCallback((nextMethod: 'phone' | 'qr' = 'phone') => {
        activeChallenge.current = null;
        setMethod(nextMethod);
        setStep('phone');
        setPhone('');
        setChallengeId(null);
        setCode('');
        setPassword('');
        setBotToken('');
        setQrToken(null);
    }, []);

    function chooseAccountChange(next: boolean) {
        setChanging(next);
        resetWizard(next || unverifiedPhone ? 'qr' : 'phone');
        setError(null);
        setNotice(null);
    }

    function notifyChanged() {
        window.dispatchEvent(new Event(TELEGRAM_CONNECTIONS_CHANGED_EVENT));
    }

    const handleAuthError = useCallback(
        (err: unknown) => {
            if (err instanceof RequestError && err.headers?.get('x-roxi-telegram-login') === 'separate-connection') {
                setServerRequiresSeparate(true);
                resetWizard();
                setError(null);
                return;
            }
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
            resetWizard(unverifiedPhone ? 'qr' : 'phone');
            setNotice(t('Session reset. Complete sign-in below.', 'نشست بازنشانی شد. ورود را در ادامه کامل کنید.'));
            notifyChanged();
            await onConnectionUpdated?.();
        } catch (err) {
            handleAuthError(err);
        } finally {
            setBusy(false);
        }
    }, [connection.id, handleAuthError, onConnectionUpdated, resetWizard, t, unverifiedPhone]);

    const needsReconnectBeforeSignIn =
        localState !== 'pending' &&
        (localState === 'invalid_session' ||
            localState === 'invalidated' ||
            connection.authentication_required ||
            connection.dc_migration_required);

    useEffect(() => {
        if (
            !useExisting &&
            autoReconnect &&
            needsReconnectBeforeSignIn &&
            autoReconnectedRef.current !== connection.id
        ) {
            autoReconnectedRef.current = connection.id;
            void handleReconnect();
        }
    }, [autoReconnect, connection.id, handleReconnect, needsReconnectBeforeSignIn, useExisting]);

    async function applyStep(res: BrowserAuthStep, fallbackMethod: 'phone' | 'qr', isPoll = false) {
        if (res.status === 'authorized') {
            resetWizard(fallbackMethod);
            setLocalState('authorized');
            const changed = changing && Boolean(res.account_id && res.account_id !== connection.account_id);
            toast.success(
                changed
                    ? t(
                          `Telegram account changed to ID ${res.account_id}.`,
                          `حساب تلگرام اتصال به شناسهٔ ${res.account_id} تغییر کرد.`,
                      )
                    : connection.kind === 'bot'
                      ? t('Bot connected.', 'ربات با موفقیت متصل شد.')
                      : t('Telegram connected.', 'تلگرام با موفقیت متصل شد.'),
            );
            notifyChanged();
            await onAuthorized(changed);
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
            setQrToken(telegramQrToken(res));
            setStep('qr');
            if (isPoll) {
                setNotice(t('Still waiting for approval in Telegram.', 'هنوز در انتظار تأیید در تلگرام هستیم.'));
            }
            return;
        }
        if (res.status === 'password_required') {
            setQrToken(null);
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
                `/account/telegram-connections/${connection.id}/auth/${changing ? 'change-account' : 'phone'}`,
                'POST',
                {
                    phone: phone.trim(),
                    ...(changing
                        ? { current_account_id: connection.account_id }
                        : unverifiedPhone
                          ? { confirmed_account_id: connection.account_id }
                          : {}),
                },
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
            const base = `/account/telegram-connections/${connection.id}/auth`;
            const res = changing
                ? await mutate<BrowserAuthStep>(`${base}/change-account`, 'POST', {
                      current_account_id: connection.account_id,
                  })
                : await mutate<BrowserAuthStep>(`${base}/qr`, 'POST');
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

    async function handleCancelChallenge(nextMethod: 'qr' | 'phone' = method) {
        if (busy) return;
        setBusy(true);
        if (challengeId) {
            activeChallenge.current = null;
            await mutate(`/account/telegram-connections/${connection.id}/auth/cancel`, 'POST', {
                challenge_id: challengeId,
            }).catch(() => {});
        }
        resetWizard(nextMethod);
        setBusy(false);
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

            {localState !== 'pending' && !useExisting ? (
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
                    {!useExisting && <TelegramMtprotoDisclosureCard locale={locale} compact />}
                    {bound && (
                        <div className="space-y-2">
                            <div className="flex flex-wrap items-center justify-between gap-2">
                                <span className="text-xs text-muted-foreground">
                                    {t('Linked Telegram ID', 'شناسهٔ تلگرام این اتصال')}{' '}
                                    <bdi dir="ltr" className="font-medium text-foreground">
                                        {connection.account_id}
                                    </bdi>
                                    {(connection.account_display_name ||
                                        connection.account_username ||
                                        connection.masked_phone) && (
                                        <>
                                            {' · '}
                                            <bdi className="font-medium text-foreground">
                                                {[
                                                    connection.account_display_name,
                                                    connection.account_username
                                                        ? `@${connection.account_username}`
                                                        : null,
                                                    connection.masked_phone,
                                                ]
                                                    .filter(Boolean)
                                                    .join(' · ')}
                                            </bdi>
                                        </>
                                    )}
                                </span>
                                {step === 'phone' && !connection.managed && (
                                    <Button
                                        type="button"
                                        variant="outline"
                                        size="sm"
                                        disabled={busy}
                                        data-inline-change-account
                                        onClick={() => chooseAccountChange(!changing)}
                                    >
                                        <UserRoundCog aria-hidden="true" />
                                        {changing
                                            ? t('Use current account', 'ورود با حساب فعلی')
                                            : t('Change account', 'تغییر حساب')}
                                    </Button>
                                )}
                            </div>
                            {changing ? (
                                <p className="rounded-lg bg-muted/60 px-3 py-2 text-xs leading-5">
                                    {needsSeparate
                                        ? t(
                                              'This connection has files, destinations or settings tied to the current account. Create a separate connection here to keep them intact.',
                                              'فایل‌ها، مقصدها یا تنظیمات این اتصال به حساب فعلی وابسته‌اند. برای حفظ آن‌ها، همین‌جا برای حساب جدید یک اتصال جداگانه بسازید.',
                                          )
                                        : t(
                                              'Approve sign-in with the new account in Telegram. The connection name and ID stay the same. Cancelling keeps your current account.',
                                              'در تلگرام با حساب جدید ورود را تأیید کنید. نام و شناسهٔ اتصال حفظ می‌شود. اگر انصراف بدهید، حساب فعلی باقی می‌ماند.',
                                          )}
                                </p>
                            ) : useExisting ? (
                                <div className="space-y-2 rounded-lg bg-muted/60 p-3 text-xs leading-5">
                                    <p>
                                        {t('This Telegram account is already active on ', 'این حساب تلگرام روی اتصال ')}
                                        <bdi className="font-medium">{useExisting.label}</bdi>{' '}
                                        <bdi dir="ltr">#{useExisting.id}</bdi>
                                        {t('. No new code is needed.', ' فعال است و نیازی به کد جدید ندارد.')}
                                    </p>
                                    <Button
                                        type="button"
                                        size="sm"
                                        className="w-full"
                                        disabled={busy}
                                        data-inline-use-active={useExisting.id}
                                        onClick={() => onUseActive(useExisting)}
                                    >
                                        {t('Use this connection', 'استفاده از این اتصال')}
                                    </Button>
                                </div>
                            ) : (
                                unverifiedPhone &&
                                step === 'phone' && (
                                    <p className="text-xs leading-5 text-muted-foreground">
                                        {t(
                                            'Use QR or confirm the original phone number. The Telegram ID must match this connection.',
                                            'با QR وارد شوید یا شمارهٔ حساب اصلی را تأیید کنید. شناسهٔ تلگرام باید با این اتصال یکسان باشد.',
                                        )}
                                    </p>
                                )
                            )}
                        </div>
                    )}
                    {step === 'phone' && !(changing && needsSeparate) && !useExisting && (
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
                            <SegmentedControlItem
                                data-inline-method-phone
                                value="phone"
                                disabled={busy}
                                className="flex-1 gap-1.5 text-xs"
                            >
                                <Smartphone className="size-3.5" aria-hidden="true" />
                                {t('Sign in with a code', 'ورود با کد')}
                            </SegmentedControlItem>
                            <SegmentedControlItem
                                data-inline-method-qr
                                value="qr"
                                disabled={busy}
                                className="flex-1 gap-1.5 text-xs"
                            >
                                <Link2 className="size-3.5" aria-hidden="true" />
                                {t('QR & link (Preferred)', 'QR و لینک (پیشنهادی)')}
                            </SegmentedControlItem>
                        </SegmentedControl>
                    )}

                    {step === 'phone' && method === 'phone' && !(changing && needsSeparate) && !useExisting && (
                        <form onSubmit={(e) => void handleSendPhone(e)} className="space-y-2.5">
                            <div className="space-y-1">
                                <Label htmlFor={`inline-phone-${connection.id}`} className="text-xs">
                                    {t('Phone number', 'شماره تلفن')}
                                </Label>
                                <TelegramPhoneInput
                                    id={`inline-phone-${connection.id}`}
                                    value={phone}
                                    confirmAccount={changing ? 'new' : unverifiedPhone ? connection.account_id : null}
                                    onChange={setPhone}
                                    disabled={busy}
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

                    {step === 'phone' && !useExisting && !(changing && needsSeparate) && method === 'qr' && (
                        <Button
                            type="button"
                            size="sm"
                            className="w-full"
                            loading={busy}
                            disabled={busy}
                            data-inline-start-qr
                            onClick={() => void handleStartQr()}
                        >
                            <Link2 className="size-3.5" aria-hidden="true" />
                            {changing
                                ? t('Get QR for new account', 'دریافت QR برای حساب جدید')
                                : t('Get sign-in QR', 'دریافت QR ورود')}
                        </Button>
                    )}

                    {changing && step === 'phone' && (
                        <Button
                            type="button"
                            variant={needsSeparate ? 'default' : 'ghost'}
                            size="sm"
                            className="w-full"
                            disabled={busy}
                            data-inline-separate-connection
                            onClick={onSeparateConnection}
                        >
                            {t('Create a separate connection', 'ساخت اتصال جداگانه')}
                        </Button>
                    )}

                    {step === 'qr' && (
                        <div className="space-y-2.5">
                            <TelegramLoginQr
                                token={qrToken}
                                busy={busy}
                                onRefresh={handlePollQr}
                                onUsePhone={() => void handleCancelChallenge('phone')}
                            />
                            <div className="flex flex-wrap gap-2">
                                <Button
                                    type="button"
                                    size="sm"
                                    className="flex-1"
                                    loading={busy}
                                    disabled={busy}
                                    data-inline-poll-qr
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
                                    inputMode="numeric"
                                    autoComplete="one-time-code"
                                    dir="ltr"
                                    value={code}
                                    onChange={(e) => setCode(normalizeTelegramDigits(e.target.value))}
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
