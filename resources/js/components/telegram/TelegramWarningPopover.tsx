import { Link } from '@inertiajs/react';
import { toast } from '@ui-sdk/react/toast';
import {
    AlertTriangle,
    CheckCircle2,
    ChevronDown,
    CircleDot,
    Clock,
    KeyRound,
    Link2,
    Play,
    RefreshCw,
    RotateCcw,
    Smartphone,
    Unlock,
    XCircle,
} from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { normalizeTelegramDigits } from '@/lib/telegram-phone';
import { TelegramPhoneInput } from '@/components/telegram/TelegramPhoneInput';
import { Input } from '@/components/ui/input';
import { Popover, PopoverContent, PopoverTrigger } from '@/components/ui/popover';
import { SegmentedControl, SegmentedControlItem } from '@/components/ui/segmented-control';
import { Spinner } from '@/components/ui/spinner';
import { errorLabel, json, mutate, RequestError, type Locale } from '@/lib/catalog-ui';
import {
    activeTelegramConnection,
    buildConnectionSteps,
    connectionNeedsAttention,
    pickWarningConnection,
    TELEGRAM_ATTENTION_EVENT,
    TELEGRAM_CONNECTIONS_CHANGED_EVENT,
    type StepStatus,
    type WarningConnection,
    type WarningConnectionsPayload,
    type WarningRouteStatus,
} from './telegram-warning-helpers';
import { TelegramLoginQr, telegramQrToken, type TelegramQrToken } from './TelegramLoginQr';

type BrowserAuthStep = {
    status: string;
    challenge_id: string | null;
    account_id: string | null;
    qr_login_url?: string | null;
    qr_expires_at?: number | null;
};

type Props = {
    variant: 'header' | 'player';
    locale: Locale;
    targetConnectionId?: string | null;
    playbackState?: string | null;
    onRetryPlayback?: () => void;
};

function StepIcon({ status }: { status: StepStatus }) {
    if (status === 'done')
        return (
            <CheckCircle2
                className="mt-0.5 size-4 shrink-0 text-emerald-600 dark:text-emerald-400"
                aria-hidden="true"
            />
        );
    if (status === 'error') return <XCircle className="mt-0.5 size-4 shrink-0 text-danger-text" aria-hidden="true" />;
    if (status === 'warning')
        return (
            <AlertTriangle className="mt-0.5 size-4 shrink-0 text-amber-600 dark:text-amber-400" aria-hidden="true" />
        );
    if (status === 'active') return <CircleDot className="mt-0.5 size-4 shrink-0 text-primary" aria-hidden="true" />;
    return <Clock className="mt-0.5 size-4 shrink-0 text-muted-foreground" aria-hidden="true" />;
}

function stepTitleClass(status: StepStatus): string {
    if (status === 'done') return 'text-emerald-700 dark:text-emerald-400';
    if (status === 'error') return 'text-danger-text';
    if (status === 'warning') return 'text-amber-700 dark:text-amber-400';
    if (status === 'active') return 'text-primary';
    return 'text-muted-foreground';
}

export function TelegramWarningPopover({
    variant,
    locale,
    targetConnectionId = null,
    playbackState = null,
    onRetryPlayback,
}: Props) {
    const t = useCallback((en: string, fa: string) => (locale === 'fa' ? fa : en), [locale]);
    const mountedRef = useRef(true);
    const [open, setOpen] = useState(false);
    const [payload, setPayload] = useState<WarningConnectionsPayload | null>(null);
    const [routes, setRoutes] = useState<Record<string, WarningRouteStatus>>({});
    const [selectedId, setSelectedId] = useState<string | null>(targetConnectionId);
    const [hintPlaybackState, setHintPlaybackState] = useState<string | null>(playbackState);
    const [loading, setLoading] = useState(false);
    const [busy, setBusy] = useState(false);
    const [actionError, setActionError] = useState<string | null>(null);
    const [actionNotice, setActionNotice] = useState<string | null>(null);
    const [showDetails, setShowDetails] = useState(false);

    // Inline sign-in state
    const [method, setMethod] = useState<'phone' | 'qr'>('phone');
    const [step, setStep] = useState<'phone' | 'code' | 'password' | 'qr'>('phone');
    const [challengeId, setChallengeId] = useState<string | null>(null);
    const [phoneDraft, setPhoneDraft] = useState({ connectionId: '', number: '' });
    const [code, setCode] = useState('');
    const [password, setPassword] = useState('');
    const [botToken, setBotToken] = useState('');
    const [qrToken, setQrToken] = useState<TelegramQrToken | null>(null);

    useEffect(() => {
        mountedRef.current = true;
        return () => {
            mountedRef.current = false;
        };
    }, []);

    const authInProgress = useRef(false);
    useEffect(() => {
        authInProgress.current = !!challengeId || busy;
    }, [challengeId, busy]);
    useEffect(() => {
        if (targetConnectionId && !authInProgress.current) setSelectedId(targetConnectionId);
    }, [targetConnectionId]);

    useEffect(() => {
        setHintPlaybackState(playbackState);
    }, [playbackState]);

    const resetWizard = useCallback((nextMethod: 'phone' | 'qr' = 'phone') => {
        setMethod(nextMethod);
        setStep(nextMethod === 'qr' ? 'qr' : 'phone');
        setChallengeId(null);
        setCode('');
        setPassword('');
        setBotToken('');
        setQrToken(null);
    }, []);

    const fetchState = useCallback(
        async (withRoutes = false) => {
            if (mountedRef.current) setLoading(true);
            try {
                const data = await json<WarningConnectionsPayload>('/account/telegram-connections');
                if (!mountedRef.current) return;
                setPayload(data);
                if (withRoutes) {
                    try {
                        const routeRes = await json<{ data: WarningRouteStatus[] }>(
                            '/account/telegram-connections/routes',
                        );
                        if (!mountedRef.current) return;
                        const map: Record<string, WarningRouteStatus> = {};
                        for (const item of routeRes.data) map[item.id] = item;
                        setRoutes(map);
                    } catch {
                        /* Routes are supplemental diagnostics. */
                    }
                }
            } catch {
                if (!mountedRef.current) return;
                if (variant === 'header') setPayload(null);
                else setActionError(t('Could not check Telegram connections.', 'بررسی اتصال‌های تلگرام ناموفق بود.'));
            } finally {
                if (mountedRef.current) setLoading(false);
            }
        },
        [t, variant],
    );

    // Header badge silently polls on mount and refreshes on attention/change events.
    useEffect(() => {
        if (variant !== 'header') return;
        void fetchState(false);
    }, [variant, fetchState]);

    useEffect(() => {
        const onChanged = () => {
            void fetchState(open);
        };
        const onAttention = (event: Event) => {
            const detail = (event as CustomEvent<{ connectionId?: string | null; state?: string | null }>).detail;
            if (detail?.connectionId && !authInProgress.current) setSelectedId(detail.connectionId);
            if (detail?.state) setHintPlaybackState(detail.state);
            void fetchState(open);
        };
        window.addEventListener(TELEGRAM_CONNECTIONS_CHANGED_EVENT, onChanged);
        window.addEventListener(TELEGRAM_ATTENTION_EVENT, onAttention);
        return () => {
            window.removeEventListener(TELEGRAM_CONNECTIONS_CHANGED_EVENT, onChanged);
            window.removeEventListener(TELEGRAM_ATTENTION_EVENT, onAttention);
        };
    }, [fetchState, open]);

    useEffect(() => {
        if (open) {
            setActionError(null);
            setActionNotice(null);
            void fetchState(true);
        }
    }, [open, fetchState]);

    const connections = payload?.connections ?? [];
    const attentionList = connections.filter((c) => connectionNeedsAttention(c, hintPlaybackState));
    const activeConnection: WarningConnection | null = pickWarningConnection(
        connections,
        selectedId ?? targetConnectionId,
        hintPlaybackState,
    );

    const phone = phoneDraft.connectionId === activeConnection?.id ? phoneDraft.number : '';

    if (variant === 'header' && attentionList.length === 0 && !open) {
        return null;
    }

    function notifyChanged() {
        window.dispatchEvent(new Event(TELEGRAM_CONNECTIONS_CHANGED_EVENT));
    }

    async function applyAuthStep(
        res: BrowserAuthStep,
        fallbackMethod: 'phone' | 'qr',
        options?: { isBot?: boolean; isPoll?: boolean },
    ) {
        if (res.status === 'authorized') {
            resetWizard(fallbackMethod);
            setHintPlaybackState(null);
            toast.success(
                options?.isBot
                    ? t('Bot reconnected.', 'ربات دوباره متصل شد.')
                    : t('Telegram reconnected.', 'تلگرام دوباره متصل شد.'),
            );
            await fetchState(true);
            notifyChanged();
            return;
        }
        if (res.status === 'code_required') {
            setChallengeId(res.challenge_id);
            setStep('code');
            setActionNotice(t('Verification code sent to Telegram.', 'کد تأیید به تلگرام ارسال شد.'));
            return;
        }
        if (res.status === 'qr_required') {
            setChallengeId(res.challenge_id);
            setQrToken(telegramQrToken(res));
            setStep('qr');
            if (options?.isPoll) {
                setActionNotice(t('Still waiting for approval in Telegram.', 'هنوز در انتظار تأیید در تلگرام هستیم.'));
            }
            return;
        }
        if (res.status === 'password_required') {
            setQrToken(null);
            setChallengeId(res.challenge_id);
            setCode('');
            setPassword('');
            setStep('password');
            setActionNotice(t('Enter your two-step verification password.', 'رمز تأیید دو مرحله‌ای را وارد کنید.'));
            return;
        }
        if (res.status === 'invalid_code') {
            setCode('');
            setActionError(
                t(
                    'That code was not accepted. Check Telegram and try again.',
                    'کد واردشده صحیح نیست. دوباره تلاش کنید.',
                ),
            );
            return;
        }
        if (res.status === 'invalid_password') {
            setPassword('');
            setActionError(
                t(
                    'That two-step password was not accepted. Please try again.',
                    'رمز تأیید دومرحله‌ای صحیح نیست. دوباره تلاش کنید.',
                ),
            );
            return;
        }
        if (res.status === 'sign_up_required') {
            setActionError(
                t(
                    'This phone number does not have a Telegram account yet. Sign up in Telegram first.',
                    'برای این شماره هنوز حساب تلگرام ساخته نشده است. ابتدا در تلگرام ثبت‌نام کنید.',
                ),
            );
            return;
        }
        setActionError(
            t('Could not finish Telegram sign-in. Try again.', 'ورود به تلگرام تکمیل نشد. دوباره تلاش کنید.'),
        );
    }

    function handleAuthError(err: unknown) {
        if (err instanceof RequestError && err.status === 410) {
            resetWizard(method);
            setActionError(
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
        setActionError(errorLabel(err, locale));
    }

    async function handleReconnect(conn: WarningConnection) {
        setBusy(true);
        setActionError(null);
        setActionNotice(null);
        try {
            await mutate(`/account/telegram-connections/${conn.id}/reconnect`, 'POST');
            resetWizard('phone');
            setActionNotice(
                t('Session reset. Complete sign-in below.', 'نشست بازنشانی شد. ورود را در ادامه کامل کنید.'),
            );
            await fetchState(true);
            notifyChanged();
        } catch (err) {
            handleAuthError(err);
        } finally {
            setBusy(false);
        }
    }

    async function handleResetCircuit(conn: WarningConnection) {
        setBusy(true);
        setActionError(null);
        setActionNotice(null);
        try {
            await mutate(`/account/telegram-connections/${conn.id}/circuit/reset`, 'POST');
            setActionNotice(t('Protection state reset.', 'وضعیت حفاظتی اتصال بازنشانی شد.'));
            await fetchState(true);
            notifyChanged();
        } catch (err) {
            handleAuthError(err);
        } finally {
            setBusy(false);
        }
    }

    async function handleReleaseLock(conn: WarningConnection) {
        setBusy(true);
        setActionError(null);
        setActionNotice(null);
        try {
            await mutate(`/account/telegram-connections/${conn.id}/release-lock`, 'POST');
            setHintPlaybackState(null);
            setActionNotice(t('Stale lock released.', 'قفل قدیمی آزاد شد.'));
            await fetchState(true);
            notifyChanged();
        } catch (err) {
            handleAuthError(err);
        } finally {
            setBusy(false);
        }
    }

    async function handleSendPhone(conn: WarningConnection, event: React.FormEvent) {
        event.preventDefault();
        if (!phone.trim() || busy) return;
        setBusy(true);
        setActionError(null);
        setActionNotice(null);
        try {
            const res = await mutate<BrowserAuthStep>(`/account/telegram-connections/${conn.id}/auth/phone`, 'POST', {
                phone: phone.trim(),
                ...(conn.account_id && !conn.has_verified_phone ? { confirmed_account_id: conn.account_id } : {}),
            });
            await applyAuthStep(res, 'phone');
        } catch (err) {
            handleAuthError(err);
        } finally {
            setBusy(false);
        }
    }

    async function handleVerifyCode(conn: WarningConnection, event: React.FormEvent) {
        event.preventDefault();
        if (!code.trim() || !challengeId || busy) return;
        setBusy(true);
        setActionError(null);
        setActionNotice(null);
        try {
            const res = await mutate<BrowserAuthStep>(`/account/telegram-connections/${conn.id}/auth/code`, 'POST', {
                challenge_id: challengeId,
                code: code.trim(),
            });
            await applyAuthStep(res, 'phone');
        } catch (err) {
            handleAuthError(err);
        } finally {
            setBusy(false);
        }
    }

    async function handleVerifyPassword(conn: WarningConnection, event: React.FormEvent) {
        event.preventDefault();
        if (!password || !challengeId || busy) return;
        setBusy(true);
        setActionError(null);
        setActionNotice(null);
        try {
            const res = await mutate<BrowserAuthStep>(
                `/account/telegram-connections/${conn.id}/auth/password`,
                'POST',
                {
                    challenge_id: challengeId,
                    password,
                },
            );
            await applyAuthStep(res, method);
        } catch (err) {
            handleAuthError(err);
        } finally {
            setBusy(false);
        }
    }

    async function handleStartQr(conn: WarningConnection) {
        if (busy) return;
        setSelectedId(conn.id);
        setBusy(true);
        setActionError(null);
        setActionNotice(null);
        try {
            const res = await mutate<BrowserAuthStep>(`/account/telegram-connections/${conn.id}/auth/qr`, 'POST');
            await applyAuthStep(res, 'qr');
        } catch (err) {
            handleAuthError(err);
        } finally {
            setBusy(false);
        }
    }

    async function handlePollQr(conn: WarningConnection) {
        if (!challengeId || busy) return;
        setBusy(true);
        setActionError(null);
        setActionNotice(null);
        try {
            const res = await mutate<BrowserAuthStep>(`/account/telegram-connections/${conn.id}/auth/qr/poll`, 'POST', {
                challenge_id: challengeId,
            });
            await applyAuthStep(res, 'qr', { isPoll: true });
        } catch (err) {
            handleAuthError(err);
        } finally {
            setBusy(false);
        }
    }

    async function handleCancelChallenge(conn: WarningConnection, nextMethod: 'phone' | 'qr' = method) {
        if (busy) return;
        setBusy(true);
        if (challengeId) {
            await mutate(`/account/telegram-connections/${conn.id}/auth/cancel`, 'POST', {
                challenge_id: challengeId,
            }).catch(() => {});
        }
        resetWizard(nextMethod);
        setBusy(false);
        setActionError(null);
        setActionNotice(null);
    }

    async function handleBotAuth(conn: WarningConnection, event: React.FormEvent) {
        event.preventDefault();
        if (!botToken.trim() || busy) return;
        setBusy(true);
        setActionError(null);
        setActionNotice(null);
        try {
            const res = await mutate<BrowserAuthStep>(`/account/telegram-connections/${conn.id}/auth/bot`, 'POST', {
                bot_token: botToken.trim(),
            });
            await applyAuthStep(res, 'phone', { isBot: true });
        } catch (err) {
            handleAuthError(err);
        } finally {
            setBusy(false);
        }
    }

    const analysis = activeConnection
        ? buildConnectionSteps(activeConnection, {
              directLoginAllowed: payload?.direct_login_allowed ?? false,
              liveAuthEnabled: payload?.live_auth_enabled ?? false,
              routeStatus: routes[activeConnection.id] ?? null,
              playbackState: hintPlaybackState,
              locale,
          })
        : null;

    const activeMatch =
        activeConnection?.state === 'pending' ? activeTelegramConnection(connections, activeConnection) : undefined;
    const showInlineSignIn = Boolean(
        !activeMatch &&
        activeConnection &&
        activeConnection.state === 'pending' &&
        payload?.live_auth_enabled &&
        analysis?.primaryAction === 'sign_in',
    );

    const isHeaderRecovered = variant === 'header' && attentionList.length === 0;
    const triggerClass = isHeaderRecovered
        ? 'h-8 gap-1.5 border-emerald-500/45 bg-emerald-500/12 px-2 text-xs text-emerald-800 hover:bg-emerald-500/20 dark:text-emerald-300'
        : variant === 'header'
          ? 'h-8 gap-1.5 border-amber-500/45 bg-amber-500/12 px-2 text-xs text-amber-800 hover:bg-amber-500/20 dark:text-amber-300'
          : 'h-7 shrink-0 gap-1 border-amber-500/45 bg-amber-500/10 px-2 text-[11px] text-amber-800 hover:bg-amber-500/20 dark:text-amber-300';

    return (
        <Popover
            open={open}
            onOpenChange={(next) => {
                if (!next) {
                    if (busy) return;
                    if (challengeId && activeConnection) void handleCancelChallenge(activeConnection);
                    setCode('');
                    setPassword('');
                    setBotToken('');
                    setShowDetails(false);
                }
                setOpen(next);
            }}
        >
            <PopoverTrigger
                render={<Button type="button" variant="outline" size="sm" className={triggerClass} />}
                data-telegram-warning-trigger={variant}
                aria-label={
                    isHeaderRecovered
                        ? t('Telegram connection is ready', 'اتصال تلگرام برقرار است')
                        : t('Telegram connection needs attention', 'وضعیت اتصال تلگرام نیاز به بررسی دارد')
                }
            >
                {isHeaderRecovered ? (
                    <>
                        <CheckCircle2 className="size-3.5 shrink-0" aria-hidden="true" />
                        <span className="hidden md:inline">{t('Telegram ready', 'تلگرام متصل شد')}</span>
                    </>
                ) : (
                    <>
                        <AlertTriangle className="size-3.5 shrink-0" aria-hidden="true" />
                        {variant === 'header' ? (
                            <>
                                <span className="hidden md:inline">{t('Telegram check', 'بررسی تلگرام')}</span>
                                <span className="rounded-full bg-amber-500/25 px-1.5 text-[10px] font-semibold tabular-nums">
                                    {attentionList.length}
                                </span>
                            </>
                        ) : (
                            <span>{t('Check & reconnect', 'بررسی و اتصال مجدد')}</span>
                        )}
                    </>
                )}
            </PopoverTrigger>

            <PopoverContent
                side={variant === 'player' ? 'top' : 'bottom'}
                align={variant === 'player' ? 'start' : 'end'}
                sideOffset={8}
                data-telegram-warning-popover
                dir={locale === 'fa' ? 'rtl' : 'ltr'}
                lang={locale}
                className="max-h-[min(32rem,75dvh)] w-[min(23rem,calc(100vw-1.5rem))] space-y-3 overflow-y-auto p-3.5"
            >
                <div className="flex items-start justify-between gap-2">
                    <div className="min-w-0">
                        <p className="text-sm font-semibold text-foreground">
                            {t('Telegram connection status', 'بررسی اتصال تلگرام')}
                        </p>
                        {analysis && <p className="mt-0.5 text-xs text-muted-foreground">{analysis.summary}</p>}
                    </div>
                    <Button
                        type="button"
                        size="icon"
                        variant="ghost"
                        className="size-7 shrink-0"
                        loading={loading}
                        disabled={loading || busy}
                        aria-label={t('Refresh status', 'تازه‌سازی وضعیت')}
                        onClick={() => void fetchState(true)}
                    >
                        <RefreshCw className="size-3.5" aria-hidden="true" />
                    </Button>
                </div>

                {attentionList.length > 1 && (
                    <div className="flex flex-wrap gap-1">
                        {attentionList.map((conn) => (
                            <Button
                                key={conn.id}
                                type="button"
                                size="sm"
                                variant={activeConnection?.id === conn.id ? 'secondary' : 'outline'}
                                className="h-7 px-2 text-xs"
                                onClick={() => {
                                    if (busy || conn.id === activeConnection?.id) return;
                                    if (challengeId && activeConnection)
                                        void handleCancelChallenge(activeConnection, 'phone');
                                    setSelectedId(conn.id);
                                    resetWizard('phone');
                                    setActionError(null);
                                    setActionNotice(null);
                                    setShowDetails(false);
                                }}
                            >
                                <bdi className="truncate">{conn.label || `#${conn.id}`}</bdi>
                            </Button>
                        ))}
                    </div>
                )}

                {loading && !activeConnection ? (
                    <div className="flex items-center justify-center gap-2 py-6 text-xs text-muted-foreground">
                        <Spinner className="size-4" aria-hidden="true" />
                        {t('Checking account status…', 'در حال بررسی وضعیت حساب…')}
                    </div>
                ) : !activeConnection || !analysis ? (
                    <p className="rounded-lg border bg-muted/30 p-3 text-xs text-muted-foreground">
                        {t('No Telegram connections found.', 'اتصال تلگرامی یافت نشد.')}
                    </p>
                ) : (
                    <>
                        <div className="flex items-center justify-between gap-2 rounded-lg border bg-muted/35 px-2.5 py-2 text-xs">
                            <span className="truncate font-medium text-foreground">
                                <bdi>{activeConnection.label || t('Telegram account', 'حساب تلگرام')}</bdi>{' '}
                                <bdi dir="ltr" className="text-muted-foreground">
                                    #{activeConnection.id}
                                </bdi>
                            </span>
                            <Badge variant="outline" className="shrink-0">
                                {activeConnection.state}
                            </Badge>
                        </div>

                        {actionError && (
                            <p
                                role="alert"
                                className="rounded-lg border border-destructive/40 bg-destructive/10 p-2 text-xs text-danger-text"
                            >
                                {actionError}
                            </p>
                        )}
                        {actionNotice && (
                            <p role="status" className="rounded-lg border bg-muted/50 p-2 text-xs text-foreground">
                                {actionNotice}
                            </p>
                        )}

                        {analysis.primaryAction === 'reconnect' && (
                            <Button
                                type="button"
                                size="sm"
                                className="w-full"
                                loading={busy}
                                disabled={busy}
                                data-warning-reconnect
                                onClick={() => void handleReconnect(activeConnection)}
                            >
                                <RotateCcw className="size-3.5" aria-hidden="true" />
                                {t('Reconnect account', 'اتصال مجدد حساب')}
                            </Button>
                        )}

                        {analysis.primaryAction === 'reset_circuit' && (
                            <Button
                                type="button"
                                size="sm"
                                className="w-full"
                                loading={busy}
                                disabled={busy}
                                data-warning-circuit-reset
                                onClick={() => void handleResetCircuit(activeConnection)}
                            >
                                <RefreshCw className="size-3.5" aria-hidden="true" />
                                {t('Reset protection state', 'بازنشانی وضعیت حفاظتی')}
                            </Button>
                        )}

                        {analysis.primaryAction === 'release_lock' && (
                            <Button
                                type="button"
                                size="sm"
                                variant="outline"
                                className="w-full"
                                loading={busy}
                                disabled={busy}
                                data-warning-release-lock
                                onClick={() => void handleReleaseLock(activeConnection)}
                            >
                                <Unlock className="size-3.5" aria-hidden="true" />
                                {t('Release stale lock', 'آزادسازی قفل قدیمی')}
                            </Button>
                        )}

                        {activeMatch && (
                            <div className="rounded-lg bg-muted/50 p-2 text-xs leading-5">
                                {t('This Telegram account is active on ', 'این حساب تلگرام روی اتصال ')}
                                <Link
                                    href={`/account?section=connections#telegram-connection-${activeMatch.id}`}
                                    className="text-primary underline underline-offset-2"
                                    onClick={() => setOpen(false)}
                                >
                                    <bdi>{activeMatch.label}</bdi> <bdi dir="ltr">#{activeMatch.id}</bdi>
                                </Link>
                                {t('. No new code is needed.', ' فعال است و نیازی به کد جدید ندارد.')}
                            </div>
                        )}

                        {showInlineSignIn && (
                            <div className="space-y-2.5 rounded-xl border border-primary/25 bg-muted/25 p-2.5">
                                {activeConnection.kind === 'bot' ? (
                                    <form
                                        className="space-y-2"
                                        onSubmit={(e) => void handleBotAuth(activeConnection, e)}
                                    >
                                        <Input
                                            type="password"
                                            required
                                            disabled={busy}
                                            dir="ltr"
                                            placeholder={t('Bot token', 'توکن ربات')}
                                            value={botToken}
                                            onChange={(e) => setBotToken(e.target.value)}
                                        />
                                        <Button
                                            type="submit"
                                            size="sm"
                                            className="w-full"
                                            loading={busy}
                                            disabled={busy || !botToken.trim()}
                                        >
                                            <KeyRound className="size-3.5" aria-hidden="true" />
                                            {t('Authorize bot', 'تأیید ربات')}
                                        </Button>
                                    </form>
                                ) : (
                                    <>
                                        {!challengeId && (
                                            <SegmentedControl
                                                value={method}
                                                aria-label={t('Sign-in method', 'روش ورود')}
                                                onValueChange={(val) => {
                                                    if (busy || (val !== 'phone' && val !== 'qr')) return;
                                                    const next = val;
                                                    setMethod(next);
                                                    setStep(next === 'qr' ? 'qr' : 'phone');
                                                    setActionError(null);
                                                    setActionNotice(null);
                                                }}
                                            >
                                                <SegmentedControlItem value="phone" data-warning-method-phone>
                                                    <Smartphone className="size-3" aria-hidden="true" />
                                                    {t('Phone code', 'کد موبایل')}
                                                </SegmentedControlItem>
                                                <SegmentedControlItem value="qr" data-warning-method-qr>
                                                    <Link2 className="size-3" aria-hidden="true" />
                                                    {t('Telegram link', 'لینک تلگرام')}
                                                </SegmentedControlItem>
                                            </SegmentedControl>
                                        )}

                                        {step === 'phone' && (
                                            <form
                                                className="space-y-2"
                                                onSubmit={(e) => void handleSendPhone(activeConnection, e)}
                                            >
                                                <TelegramPhoneInput
                                                    key={activeConnection.id}
                                                    id={`warning-phone-${activeConnection.id}`}
                                                    data-warning-phone
                                                    confirmAccount={
                                                        !activeConnection.has_verified_phone
                                                            ? activeConnection.account_id
                                                            : null
                                                    }
                                                    value={phone}
                                                    onChange={(number) =>
                                                        setPhoneDraft({ connectionId: activeConnection.id, number })
                                                    }
                                                    disabled={busy}
                                                />
                                                <Button
                                                    type="submit"
                                                    size="sm"
                                                    className="w-full"
                                                    loading={busy}
                                                    disabled={busy || !phone.trim()}
                                                    data-warning-send-code
                                                >
                                                    {t('Send code', 'ارسال کد تأیید')}
                                                </Button>
                                            </form>
                                        )}

                                        {step === 'code' && (
                                            <form
                                                className="space-y-2"
                                                onSubmit={(e) => void handleVerifyCode(activeConnection, e)}
                                            >
                                                <Input
                                                    type="text"
                                                    required
                                                    dir="ltr"
                                                    inputMode="numeric"
                                                    disabled={busy}
                                                    data-warning-code
                                                    autoComplete="one-time-code"
                                                    placeholder={t('Telegram code', 'کد ارسال‌شده در تلگرام')}
                                                    value={code}
                                                    onChange={(e) => setCode(normalizeTelegramDigits(e.target.value))}
                                                />
                                                <div className="flex gap-1.5">
                                                    <Button
                                                        type="submit"
                                                        size="sm"
                                                        className="flex-1"
                                                        loading={busy}
                                                        disabled={busy || !code.trim()}
                                                        data-warning-verify-code
                                                    >
                                                        {t('Verify', 'تأیید کد')}
                                                    </Button>
                                                    <Button
                                                        type="button"
                                                        size="sm"
                                                        variant="outline"
                                                        disabled={busy}
                                                        onClick={() => void handleCancelChallenge(activeConnection)}
                                                    >
                                                        {t('Cancel', 'انصراف')}
                                                    </Button>
                                                </div>
                                            </form>
                                        )}

                                        {step === 'password' && (
                                            <form
                                                className="space-y-2"
                                                onSubmit={(e) => void handleVerifyPassword(activeConnection, e)}
                                            >
                                                <Input
                                                    type="password"
                                                    required
                                                    disabled={busy}
                                                    data-warning-password
                                                    placeholder={t(
                                                        'Two-step verification password',
                                                        'رمز تأیید دو مرحله‌ای',
                                                    )}
                                                    value={password}
                                                    onChange={(e) => setPassword(e.target.value)}
                                                />
                                                <div className="flex gap-1.5">
                                                    <Button
                                                        type="submit"
                                                        size="sm"
                                                        className="flex-1"
                                                        loading={busy}
                                                        disabled={busy || !password}
                                                        data-warning-verify-password
                                                    >
                                                        {t('Confirm password', 'تأیید رمز')}
                                                    </Button>
                                                    <Button
                                                        type="button"
                                                        size="sm"
                                                        variant="outline"
                                                        disabled={busy}
                                                        onClick={() => void handleCancelChallenge(activeConnection)}
                                                    >
                                                        {t('Cancel', 'انصراف')}
                                                    </Button>
                                                </div>
                                            </form>
                                        )}

                                        {step === 'qr' && (
                                            <div className="space-y-2">
                                                {!challengeId ? (
                                                    <Button
                                                        type="button"
                                                        size="sm"
                                                        className="w-full"
                                                        loading={busy}
                                                        disabled={busy}
                                                        data-warning-qr-start
                                                        onClick={() => void handleStartQr(activeConnection)}
                                                    >
                                                        <Link2 className="size-3.5" aria-hidden="true" />
                                                        {t('Create login link', 'ساخت لینک ورود')}
                                                    </Button>
                                                ) : (
                                                    <>
                                                        <TelegramLoginQr
                                                            token={qrToken}
                                                            busy={busy || !open}
                                                            onRefresh={() => handlePollQr(activeConnection)}
                                                            onUsePhone={() =>
                                                                void handleCancelChallenge(activeConnection, 'phone')
                                                            }
                                                        />
                                                        <Button
                                                            type="button"
                                                            size="sm"
                                                            className="w-full"
                                                            loading={busy}
                                                            disabled={busy}
                                                            data-warning-qr-poll
                                                            onClick={() => void handlePollQr(activeConnection)}
                                                        >
                                                            {t('I approved it, check now', 'تأیید کردم، بررسی کن')}
                                                        </Button>
                                                        <Button
                                                            type="button"
                                                            variant="ghost"
                                                            size="sm"
                                                            className="w-full"
                                                            disabled={busy}
                                                            onClick={() => void handleCancelChallenge(activeConnection)}
                                                        >
                                                            {t('Cancel', 'انصراف')}
                                                        </Button>
                                                    </>
                                                )}
                                            </div>
                                        )}
                                    </>
                                )}
                            </div>
                        )}

                        {analysis.primaryAction === 'retry_playback' && onRetryPlayback && (
                            <Button
                                type="button"
                                size="sm"
                                className="w-full"
                                data-warning-retry-playback
                                onClick={() => {
                                    setOpen(false);
                                    onRetryPlayback();
                                }}
                            >
                                <Play className="size-3.5 fill-current" aria-hidden="true" />
                                {t('Retry playback', 'تلاش دوباره برای پخش')}
                            </Button>
                        )}

                        <div className="space-y-1">
                            <button
                                type="button"
                                data-warning-details-toggle
                                aria-expanded={showDetails}
                                className="flex w-full items-center justify-between rounded-md px-1 py-1 text-xs font-medium text-muted-foreground transition-colors hover:text-foreground"
                                onClick={() => setShowDetails((prev) => !prev)}
                            >
                                <span>{t('Details', 'جزئیات')}</span>
                                <ChevronDown
                                    className={`size-3.5 transition-transform ${showDetails ? 'rotate-180' : ''}`}
                                    aria-hidden="true"
                                />
                            </button>
                            {showDetails && (
                                <ol data-warning-details-list className="space-y-2.5 pt-1.5">
                                    {analysis.steps.map((s) => (
                                        <li
                                            key={s.id}
                                            data-telegram-step={s.id}
                                            data-step-status={s.status}
                                            className="flex items-start gap-2 text-xs"
                                        >
                                            <StepIcon status={s.status} />
                                            <div className="min-w-0 flex-1 space-y-0.5">
                                                <p className={`font-medium ${stepTitleClass(s.status)}`}>{s.title}</p>
                                                <p className="text-muted-foreground">{s.detail}</p>
                                            </div>
                                        </li>
                                    ))}
                                </ol>
                            )}
                        </div>

                        <div className="border-t pt-2">
                            <Link
                                href={`/account?section=connections#telegram-connection-${activeConnection.id}`}
                                className="inline-flex items-center gap-1 text-xs text-primary underline underline-offset-2"
                                onClick={() => setOpen(false)}
                            >
                                {t('Open full connection settings', 'باز کردن تنظیمات کامل اتصال')}
                            </Link>
                        </div>
                    </>
                )}
            </PopoverContent>
        </Popover>
    );
}
