import { Link } from '@inertiajs/react';
import {
    Bookmark,
    Check,
    CheckCircle2,
    HardDrive,
    KeyRound,
    Music,
    QrCode,
    Radio,
    RefreshCw,
    Send,
    Smartphone,
    Sparkles,
    Upload,
} from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { toast } from '@ui-sdk/react/toast';
import { useAccountText } from '@/components/account/AccountFields';
import { usePendingVisit } from '@/hooks/use-pending-visit';
import { Button } from '@/components/ui/button';
import { ChoiceCard, ChoiceCardGroup } from '@/components/ui/choice-card';
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { IconBadge } from '@/components/ui/icon-badge';
import { TelegramLoginQr, telegramQrToken, type TelegramQrToken } from '@/components/telegram/TelegramLoginQr';
import { normalizeTelegramDigits } from '@/lib/telegram-phone';
import { TelegramPhoneInput } from '@/components/telegram/TelegramPhoneInput';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { SegmentedControl, SegmentedControlItem } from '@/components/ui/segmented-control';
import { errorLabel, json, mutate, RequestError } from '@/lib/catalog-ui';
import { useLocale } from '@/lib/ui-preferences';
import {
    OPEN_ONBOARDING_EVENT,
    completedOnboardingCount,
    emptyOnboardingProgress,
    isOnboardingDismissed,
    resolveInitialOnboardingStep,
    setOnboardingDismissed,
    shouldAutoOpenOnboarding,
    type OnboardingProgress,
    type OnboardingStep,
} from './onboarding-state';
import { OnboardingTutorialClip } from './OnboardingTutorialClip';

type ConnectionDrive = {
    id: string;
    label: string;
    destination_kind: string;
    destination_title: string | null;
    is_default: boolean;
};

type ConnectionSummary = {
    id: string;
    kind: string;
    label: string;
    state: string;
    account_id: string | null;
    has_verified_phone?: boolean;
    is_default: boolean;
    drives?: ConnectionDrive[];
};

type ConnectionsPayload = {
    live_auth_enabled?: boolean;
    direct_login_allowed?: boolean;
    connections?: ConnectionSummary[];
};

type ProxyPayload = {
    data?: Array<{ id: string; enabled: boolean }>;
    proxies?: Array<{ id: string; enabled: boolean }>;
};

type BrowserAuthStep = {
    status:
        | 'code_required'
        | 'qr_required'
        | 'password_required'
        | 'invalid_code'
        | 'invalid_password'
        | 'authorized'
        | 'sign_up_required';
    challenge_id: string | null;
    qr_login_url?: string | null;
    qr_expires_at?: number | null;
};

type StepDef = { id: Exclude<OnboardingStep, 'done'>; en: string; fa: string; icon: typeof Send };

const STEPS: readonly StepDef[] = [
    { id: 'telegram', en: '1. Telegram', fa: '۱. تلگرام', icon: Send },
    { id: 'drive', en: '2. Drive', fa: '۲. درایو', icon: HardDrive },
    { id: 'upload', en: '3. Upload', fa: '۳. آپلود', icon: Upload },
    { id: 'music', en: '4. Music', fa: '۴. موسیقی', icon: Music },
];

export function OnboardingGuide({
    owner,
    pageComponent,
    pageUrl,
    onSummaryChange,
}: {
    owner: string | null;
    pageComponent: string;
    pageUrl: string;
    onSummaryChange?: (summary: { completed: number; total: number; loaded: boolean }) => void;
}) {
    const t = useAccountText();
    const locale = useLocale();
    const { pendingKey, visit } = usePendingVisit();
    const [open, setOpen] = useState(false);
    const [loaded, setLoaded] = useState(false);
    const [progress, setProgress] = useState<OnboardingProgress>(() => emptyOnboardingProgress());
    const [step, setStep] = useState<OnboardingStep>('telegram');
    const [busy, setBusy] = useState<string | null>(null);
    const [error, setError] = useState<string | null>(null);

    const [authMethod, setAuthMethod] = useState<'phone' | 'qr'>('phone');
    const [authStage, setAuthStage] = useState<'input' | 'code' | 'qr' | 'password'>('input');
    const [phone, setPhone] = useState('');
    const [code, setCode] = useState('');
    const [twoFactorPassword, setTwoFactorPassword] = useState('');
    const [challengeId, setChallengeId] = useState<string | null>(null);
    const [qrToken, setQrToken] = useState<TelegramQrToken | null>(null);
    const [activeConnId, setActiveConnId] = useState<string | null>(null);
    const [pendingAccount, setPendingAccount] = useState<ConnectionSummary | null>(null);
    const confirmAccount =
        pendingAccount &&
        pendingAccount.id === (activeConnId ?? progress.pendingPersonalId) &&
        !pendingAccount.has_verified_phone
            ? pendingAccount.account_id
            : null;

    const [driveChoice, setDriveChoice] = useState<'channel' | 'saved'>('channel');
    const [driveTitle, setDriveTitle] = useState('RoxiFile Drive');

    const autoCheckedOwnerRef = useRef<string | null>(null);
    const userPickedStepRef = useRef(false);
    const summaryCallbackRef = useRef(onSummaryChange);
    summaryCallbackRef.current = onSummaryChange;
    const isFilesRoot =
        pageComponent === 'Files/Index' &&
        !pageUrl.includes('trash=1') &&
        !pageUrl.includes('collection=') &&
        !pageUrl.includes('directory=');
    const isFilesRootRef = useRef(isFilesRoot);
    isFilesRootRef.current = isFilesRoot;

    const clearSecrets = useCallback(() => {
        setCode('');
        setTwoFactorPassword('');
        setChallengeId(null);
        setQrToken(null);
        setAuthStage('input');
    }, []);

    const fetchProgress = useCallback(
        async (signal?: AbortSignal): Promise<OnboardingProgress | null> => {
            if (!owner) return null;
            try {
                const reqSignal = signal
                    ? AbortSignal.any([signal, AbortSignal.timeout(10_000)])
                    : AbortSignal.timeout(10_000);
                const [connRes, filesRes, chatsRes] = await Promise.all([
                    json<ConnectionsPayload>('/account/telegram-connections', { signal: reqSignal }),
                    json<{ data?: unknown[]; total?: number }>('/files/verified?per_page=1', { signal: reqSignal }),
                    json<{ data?: unknown[] }>('/media/chats', { signal: reqSignal }),
                ]);
                if (signal?.aborted) return null;
                const connections = Array.isArray(connRes.connections) ? connRes.connections : [];
                const authorized =
                    connections.find((c) => c.state === 'authorized' && c.kind === 'personal' && c.is_default) ??
                    connections.find((c) => c.state === 'authorized' && c.is_default) ??
                    connections.find((c) => c.state === 'authorized') ??
                    null;
                const pendingPersonal = connections.find((c) => c.state === 'pending' && c.kind === 'personal') ?? null;
                const allDrives = connections.flatMap((c) => (Array.isArray(c.drives) ? c.drives : []));
                const authDrives = authorized && Array.isArray(authorized.drives) ? authorized.drives : [];
                const defaultDrive =
                    authDrives.find((d) => d.is_default) ??
                    authDrives[0] ??
                    allDrives.find((d) => d.is_default) ??
                    allDrives[0] ??
                    null;
                const directLoginAllowed = Boolean(connRes.direct_login_allowed);
                let firstEnabledProxyId: string | null = null;
                if (!directLoginAllowed) {
                    try {
                        const proxyRes = await json<ProxyPayload>('/account/proxies', { signal: reqSignal });
                        const list = Array.isArray(proxyRes.proxies)
                            ? proxyRes.proxies
                            : Array.isArray(proxyRes.data)
                              ? proxyRes.data
                              : [];
                        firstEnabledProxyId = list.find((p) => p.enabled)?.id ?? null;
                    } catch {
                        firstEnabledProxyId = null;
                    }
                }
                if (signal?.aborted) return null;
                const next: OnboardingProgress = {
                    hasTelegramAccount: Boolean(authorized),
                    hasDrive: Boolean(defaultDrive),
                    hasUploadedFile:
                        (typeof filesRes.total === 'number' && filesRes.total > 0) ||
                        (Array.isArray(filesRes.data) && filesRes.data.length > 0),
                    hasMusicChannel: Array.isArray(chatsRes.data) && chatsRes.data.length > 0,
                    authorizedConnectionId: authorized?.id ?? null,
                    authorizedConnectionLabel: authorized?.label || (authorized ? `#${authorized.id}` : null),
                    defaultDriveLabel: defaultDrive?.label ?? defaultDrive?.destination_title ?? null,
                    pendingPersonalId: pendingPersonal?.id ?? null,
                    directLoginAllowed,
                    hasEnabledProxy: Boolean(firstEnabledProxyId),
                    firstEnabledProxyId,
                    liveAuthEnabled: Boolean(connRes.live_auth_enabled),
                };
                setPendingAccount(pendingPersonal);
                setProgress(next);
                setLoaded(true);
                summaryCallbackRef.current?.({
                    completed: completedOnboardingCount(next),
                    total: STEPS.length,
                    loaded: true,
                });
                return next;
            } catch {
                // Fail silently when optional endpoints are unavailable (e.g. isolated fixtures).
                return null;
            }
        },
        [owner],
    );

    useEffect(() => {
        if (!owner) {
            setOpen(false);
            setLoaded(false);
            setProgress(emptyOnboardingProgress());
            autoCheckedOwnerRef.current = null;
            summaryCallbackRef.current?.({ completed: 0, total: STEPS.length, loaded: false });
            return;
        }
        const controller = new AbortController();
        void fetchProgress(controller.signal).then((next) => {
            if (!next || controller.signal.aborted) return;
            if (autoCheckedOwnerRef.current === owner) return;
            autoCheckedOwnerRef.current = owner;
            if (
                shouldAutoOpenOnboarding({
                    owner,
                    isFilesRoot: isFilesRootRef.current,
                    dismissed: isOnboardingDismissed(owner),
                    progress: next,
                })
            ) {
                setStep(resolveInitialOnboardingStep(next));
                setOpen(true);
            }
        });
        return () => controller.abort();
    }, [owner, fetchProgress]);

    useEffect(() => {
        if (!owner) return;
        const onRefresh = () => {
            void fetchProgress();
        };
        const onOpen = () => {
            userPickedStepRef.current = false;
            setError(null);
            setOpen(true);
            void fetchProgress().then((next) => {
                if (next && !userPickedStepRef.current) setStep(resolveInitialOnboardingStep(next));
            });
        };
        window.addEventListener('roxifile:telegram-connections-changed', onRefresh);
        window.addEventListener('roxifile:catalog-published', onRefresh);
        window.addEventListener('roxifile:upload-published', onRefresh);
        window.addEventListener(OPEN_ONBOARDING_EVENT, onOpen);
        return () => {
            window.removeEventListener('roxifile:telegram-connections-changed', onRefresh);
            window.removeEventListener('roxifile:catalog-published', onRefresh);
            window.removeEventListener('roxifile:upload-published', onRefresh);
            window.removeEventListener(OPEN_ONBOARDING_EVENT, onOpen);
        };
    }, [owner, fetchProgress]);

    async function ensurePersonalConnection(): Promise<string> {
        const existing = activeConnId ?? progress.pendingPersonalId;
        if (existing) {
            setActiveConnId(existing);
            return existing;
        }
        const proxyIds = progress.directLoginAllowed
            ? []
            : progress.firstEnabledProxyId
              ? [progress.firstEnabledProxyId]
              : [];
        const created = await mutate<{ id: string }>('/account/telegram-connections', 'POST', {
            kind: 'personal',
            label: locale === 'fa' ? 'تلگرام من' : 'My Telegram',
            destination_kind: 'saved_messages',
            destination_chat_id: null,
            destination_title: null,
            is_default: true,
            proxy_ids: proxyIds,
            proxy_failure_limit: 3,
        });
        setActiveConnId(created.id);
        return created.id;
    }

    async function handleAuthStep(res: BrowserAuthStep, connId: string) {
        if (res.status === 'authorized') {
            clearSecrets();
            setPhone('');
            setActiveConnId(null);
            window.dispatchEvent(new Event('roxifile:telegram-connections-changed'));
            toast.success(t('Telegram connected!', 'تلگرام با موفقیت متصل شد!'));
            const next = await fetchProgress();
            setStep(next && next.hasDrive ? resolveInitialOnboardingStep(next) : 'drive');
            return;
        }
        if (res.status === 'code_required') {
            setChallengeId(res.challenge_id);
            setAuthStage('code');
            return;
        }
        if (res.status === 'qr_required') {
            setChallengeId(res.challenge_id);
            setQrToken(telegramQrToken(res));
            setAuthStage('qr');
            return;
        }
        if (res.status === 'password_required') {
            setQrToken(null);
            setChallengeId(res.challenge_id);
            setAuthStage('password');
            return;
        }
        if (res.status === 'invalid_code') {
            setError(
                t(
                    'That code was not accepted. Check Telegram and try again.',
                    'کد واردشده صحیح نیست. دوباره تلاش کنید.',
                ),
            );
            return;
        }
        if (res.status === 'invalid_password') {
            setError(
                t(
                    'That two-step password was not accepted. Please try again.',
                    'رمز تأیید دومرحله‌ای صحیح نیست. دوباره تلاش کنید.',
                ),
            );
            return;
        }
        setActiveConnId(connId);
        setError(t('Could not finish Telegram sign-in.', 'ورود به تلگرام تکمیل نشد.'));
    }

    async function handleSendPhone(event: React.FormEvent) {
        event.preventDefault();
        if (!phone.trim() || busy) return;
        setError(null);
        setBusy('auth-phone');
        try {
            const connId = await ensurePersonalConnection();
            const res = await mutate<BrowserAuthStep>(`/account/telegram-connections/${connId}/auth/phone`, 'POST', {
                phone: phone.trim(),
                ...(confirmAccount ? { confirmed_account_id: confirmAccount } : {}),
            });
            await handleAuthStep(res, connId);
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(null);
        }
    }

    async function handleVerifyCode(event: React.FormEvent) {
        event.preventDefault();
        const connId = activeConnId ?? progress.pendingPersonalId;
        if (!connId || !challengeId || !code.trim() || busy) return;
        setError(null);
        setBusy('auth-code');
        try {
            const res = await mutate<BrowserAuthStep>(`/account/telegram-connections/${connId}/auth/code`, 'POST', {
                challenge_id: challengeId,
                code: code.trim(),
            });
            await handleAuthStep(res, connId);
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(null);
        }
    }

    async function handleVerifyPassword(event: React.FormEvent) {
        event.preventDefault();
        const connId = activeConnId ?? progress.pendingPersonalId;
        if (!connId || !challengeId || !twoFactorPassword || busy) return;
        setError(null);
        setBusy('auth-password');
        try {
            const res = await mutate<BrowserAuthStep>(`/account/telegram-connections/${connId}/auth/password`, 'POST', {
                challenge_id: challengeId,
                password: twoFactorPassword,
            });
            await handleAuthStep(res, connId);
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(null);
        }
    }

    async function handleStartQr() {
        if (busy) return;
        setError(null);
        setBusy('auth-qr');
        try {
            const connId = await ensurePersonalConnection();
            const res = await mutate<BrowserAuthStep>(`/account/telegram-connections/${connId}/auth/qr`, 'POST');
            await handleAuthStep(res, connId);
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(null);
        }
    }

    async function cancelSignIn(nextMethod: 'phone' | 'qr' = authMethod) {
        const connId = activeConnId ?? progress.pendingPersonalId;
        if (busy) return;
        if (connId && challengeId) {
            setBusy('cancel-auth');
            await mutate(`/account/telegram-connections/${connId}/auth/cancel`, 'POST', {
                challenge_id: challengeId,
            }).catch(() => {});
            setBusy(null);
        }
        setAuthMethod(nextMethod);
        clearSecrets();
        setError(null);
    }

    async function handlePollQr() {
        const connId = activeConnId ?? progress.pendingPersonalId;
        if (!connId || !challengeId || busy) return;
        setError(null);
        setBusy('auth-qr-poll');
        try {
            const res = await mutate<BrowserAuthStep>(`/account/telegram-connections/${connId}/auth/qr/poll`, 'POST', {
                challenge_id: challengeId,
            });
            await handleAuthStep(res, connId);
        } catch (err) {
            if (err instanceof RequestError && (err.status === 410 || err.status === 409)) clearSecrets();
            setError(errorLabel(err, locale));
        } finally {
            setBusy(null);
        }
    }

    async function handleCreateFirstDrive() {
        const connId = progress.authorizedConnectionId;
        if (!connId || busy) return;
        setError(null);
        setBusy('drive');
        try {
            if (driveChoice === 'channel') {
                const title = driveTitle.trim() || 'RoxiFile Drive';
                await mutate(`/account/telegram-connections/${connId}/destinations/create`, 'POST', {
                    destination_kind: 'channel',
                    title,
                    about: 'RoxiFile personal storage',
                    bind_as_destination: true,
                });
            } else {
                await mutate(`/account/telegram-connections/${connId}/drives`, 'POST', {
                    label: locale === 'fa' ? 'پیام‌های ذخیره‌شده' : 'Saved Messages',
                    destination_kind: 'saved_messages',
                    destination_chat_id: null,
                    destination_title: null,
                    is_default: true,
                });
            }
            window.dispatchEvent(new Event('roxifile:telegram-connections-changed'));
            window.dispatchEvent(new Event('roxifile:transfer-refresh'));
            toast.success(t('Your first Telegram Drive is ready!', 'اولین درایو تلگرام شما آماده شد!'));
            await fetchProgress();
            setStep('upload');
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(null);
        }
    }

    function handleStartUpload() {
        clearSecrets();
        if (typeof window !== 'undefined' && window.location.pathname === '/files') {
            setOpen(false);
            window.dispatchEvent(new Event('roxifile:open-upload'));
        } else {
            visit('files-upload', '/files?action=upload', () => setOpen(false));
        }
    }

    function handleOpenMusicSync() {
        clearSecrets();
        visit('music-sync', '/music?action=sync', () => setOpen(false));
    }

    function handleOpenMusicAddAudio() {
        clearSecrets();
        visit('music-add', '/music?action=add-audio', () => setOpen(false));
    }

    function handleSkipForNow() {
        setOnboardingDismissed(owner, true);
        void cancelSignIn();
        setOpen(false);
    }

    function isStepDone(id: Exclude<OnboardingStep, 'done'>): boolean {
        if (id === 'telegram') return progress.hasTelegramAccount;
        if (id === 'drive') return progress.hasDrive;
        if (id === 'upload') return progress.hasUploadedFile;
        return progress.hasMusicChannel;
    }

    const doneCount = completedOnboardingCount(progress);

    if (!owner) return null;

    return (
        <Dialog
            open={open}
            onOpenChange={(next) => {
                if (!next && !busy) {
                    void cancelSignIn();
                    setOpen(false);
                }
            }}
        >
            <DialogContent
                data-onboarding-dialog
                dir={locale === 'fa' ? 'rtl' : 'ltr'}
                lang={locale}
                className="max-h-[90dvh] grid-cols-[minmax(0,1fr)] overflow-y-auto p-4 sm:max-w-xl sm:p-6"
            >
                <DialogHeader className="pe-5 text-start">
                    <div className="flex items-center gap-2">
                        <IconBadge icon={Sparkles} tone="sky" size="sm" />
                        <DialogTitle>{t('Quick start guide', 'راهنمای شروع سریع')}</DialogTitle>
                    </div>
                    <DialogDescription>
                        {t(
                            'Four simple steps to connect Telegram, create your first Drive, upload a file, and stream music.',
                            'در ۴ مرحله ساده تلگرام را وصل کنید، اولین درایو را بسازید، یک فایل آپلود کنید و موسیقی گوش دهید.',
                        )}
                    </DialogDescription>
                </DialogHeader>

                <div
                    className="grid grid-cols-2 gap-1.5 sm:grid-cols-4"
                    role="tablist"
                    aria-label={t('Onboarding steps', 'مراحل راه‌اندازی')}
                >
                    {STEPS.map((item) => {
                        const completed = isStepDone(item.id);
                        const active = step === item.id;
                        const StepIcon = completed ? Check : item.icon;
                        return (
                            <button
                                key={item.id}
                                type="button"
                                role="tab"
                                aria-selected={active}
                                data-onboarding-step={item.id}
                                disabled={Boolean(busy)}
                                onClick={() => {
                                    userPickedStepRef.current = true;
                                    if (challengeId && step !== item.id) void cancelSignIn();
                                    setError(null);
                                    setStep(item.id);
                                }}
                                className={
                                    'flex min-w-0 items-center justify-center gap-1.5 rounded-lg border px-2 py-1.5 text-xs font-medium transition-colors ' +
                                    (active
                                        ? 'border-primary bg-primary/10 text-primary'
                                        : completed
                                          ? 'border-emerald-500/35 bg-emerald-500/10 text-emerald-700 dark:text-emerald-300'
                                          : 'border-border/75 bg-muted/25 text-muted-foreground hover:bg-accent/50')
                                }
                            >
                                <StepIcon className="size-3.5 shrink-0" aria-hidden="true" />
                                <span className="truncate">{t(item.en, item.fa)}</span>
                            </button>
                        );
                    })}
                </div>

                {error && (
                    <div
                        role="alert"
                        className="rounded-xl border border-destructive/40 bg-destructive/10 px-3.5 py-2.5 text-xs font-medium text-danger-text"
                    >
                        {error}
                    </div>
                )}

                {step === 'telegram' && (
                    <div className="space-y-4 text-sm tab-panel-arrive">
                        <p className="text-xs leading-6 text-muted-foreground">
                            {t(
                                'Your files and music stay safely inside your own Telegram account. RoxiFile only helps you organize, search, and stream them.',
                                'فایل‌ها و موزیک‌های شما داخل حساب تلگرام خودتان ذخیره می‌شوند. روکسی‌فایل فقط به شما کمک می‌کند آن‌ها را مرتب، جست‌وجو و پخش کنید.',
                            )}
                        </p>

                        {progress.hasTelegramAccount ? (
                            <div className="space-y-3 rounded-xl border border-emerald-500/30 bg-emerald-500/10 p-4">
                                <div className="flex items-center gap-2 text-sm font-medium text-emerald-800 dark:text-emerald-200">
                                    <CheckCircle2 className="size-4 shrink-0" aria-hidden="true" />
                                    <span>
                                        {t(
                                            `Telegram connected (${progress.authorizedConnectionLabel ?? 'account'}).`,
                                            `تلگرام متصل است (${progress.authorizedConnectionLabel ?? 'حساب فعال'}).`,
                                        )}
                                    </span>
                                </div>
                                <Button type="button" size="sm" onClick={() => setStep('drive')}>
                                    {t('Next: Create first Drive', 'بعدی: ساخت اولین درایو')}
                                </Button>
                            </div>
                        ) : loaded && !progress.directLoginAllowed && !progress.hasEnabledProxy ? (
                            <div className="space-y-3 rounded-xl border border-border/75 bg-muted/25 p-4 text-xs">
                                <p className="leading-6 text-muted-foreground">
                                    {t(
                                        'This server requires a proxy before connecting to Telegram. Add one in Proxies settings, then return here.',
                                        'این سرور برای اتصال به تلگرام نیاز به پروکسی دارد. ابتدا از بخش پروکسی‌ها یک پروکسی اضافه کنید و به اینجا برگردید.',
                                    )}
                                </p>
                                <Link
                                    href="/account?section=proxies"
                                    onClick={() => setOpen(false)}
                                    className="inline-flex h-8 items-center gap-1.5 rounded-lg bg-primary px-3 text-xs font-medium text-primary-foreground hover:bg-primary/90"
                                >
                                    {t('Open Proxy settings', 'باز کردن تنظیمات پروکسی')}
                                </Link>
                            </div>
                        ) : (
                            <div className="space-y-3 rounded-xl border border-border/75 bg-muted/15 p-3.5">
                                <SegmentedControl
                                    aria-label={t('Sign-in method', 'روش ورود')}
                                    value={authMethod}
                                    className="w-full"
                                    onValueChange={(next) => {
                                        if ((next === 'phone' || next === 'qr') && !busy) {
                                            if (next !== authMethod) void cancelSignIn(next);
                                        }
                                    }}
                                >
                                    <SegmentedControlItem value="phone" className="flex-1 gap-1.5 py-1.5">
                                        <Smartphone className="size-3.5" aria-hidden="true" />
                                        {t('Phone code', 'کد تلگرام')}
                                    </SegmentedControlItem>
                                    <SegmentedControlItem value="qr" className="flex-1 gap-1.5 py-1.5">
                                        <QrCode className="size-3.5" aria-hidden="true" />
                                        {t('Quick link', 'لینک سریع')}
                                    </SegmentedControlItem>
                                </SegmentedControl>

                                {authStage === 'password' ? (
                                    <form onSubmit={handleVerifyPassword} className="space-y-3">
                                        <div className="space-y-1">
                                            <Label htmlFor="onboard-tg-2fa">
                                                {t('Two-step verification password', 'رمز تأیید دومرحله‌ای تلگرام')}
                                            </Label>
                                            <Input
                                                id="onboard-tg-2fa"
                                                type="password"
                                                value={twoFactorPassword}
                                                onChange={(e) => setTwoFactorPassword(e.target.value)}
                                                autoComplete="off"
                                                required
                                            />
                                        </div>
                                        <Button
                                            type="submit"
                                            size="sm"
                                            loading={busy === 'auth-password'}
                                            disabled={Boolean(busy) || !twoFactorPassword}
                                        >
                                            <KeyRound className="size-3.5" aria-hidden="true" />
                                            {busy === 'auth-password'
                                                ? t('Checking…', 'در حال بررسی…')
                                                : t('Verify password', 'تأیید رمز')}
                                        </Button>
                                    </form>
                                ) : authMethod === 'phone' ? (
                                    authStage === 'code' ? (
                                        <form onSubmit={handleVerifyCode} className="space-y-3">
                                            <div className="space-y-1">
                                                <Label htmlFor="onboard-tg-code">
                                                    {t('Code from Telegram', 'کد ارسال‌شده به تلگرام')}
                                                </Label>
                                                <Input
                                                    id="onboard-tg-code"
                                                    dir="ltr"
                                                    inputMode="numeric"
                                                    value={code}
                                                    onChange={(e) => setCode(normalizeTelegramDigits(e.target.value))}
                                                    placeholder="12345"
                                                    autoComplete="one-time-code"
                                                    required
                                                />
                                            </div>
                                            <div className="flex flex-wrap items-center gap-2">
                                                <Button
                                                    type="submit"
                                                    size="sm"
                                                    loading={busy === 'auth-code'}
                                                    disabled={Boolean(busy) || !code.trim()}
                                                >
                                                    {busy === 'auth-code'
                                                        ? t('Signing in…', 'در حال ورود…')
                                                        : t('Confirm code', 'تأیید کد')}
                                                </Button>
                                                <Button
                                                    type="button"
                                                    size="sm"
                                                    variant="ghost"
                                                    disabled={Boolean(busy)}
                                                    onClick={() => {
                                                        void cancelSignIn();
                                                    }}
                                                >
                                                    {t('Change number', 'تغییر شماره')}
                                                </Button>
                                            </div>
                                        </form>
                                    ) : (
                                        <form onSubmit={handleSendPhone} className="space-y-3">
                                            <div className="space-y-1">
                                                <Label htmlFor="onboard-tg-phone">
                                                    {t('Phone number', 'شماره تلفن')}
                                                </Label>
                                                <TelegramPhoneInput
                                                    id="onboard-tg-phone"
                                                    confirmAccount={confirmAccount}
                                                    value={phone}
                                                    onChange={setPhone}
                                                    disabled={Boolean(busy)}
                                                />
                                            </div>
                                            <Button
                                                type="submit"
                                                size="sm"
                                                loading={busy === 'auth-phone'}
                                                disabled={Boolean(busy) || !phone.trim()}
                                            >
                                                <Send className="size-3.5" aria-hidden="true" />
                                                {busy === 'auth-phone'
                                                    ? t('Sending code…', 'در حال ارسال کد…')
                                                    : t('Send login code', 'ارسال کد ورود')}
                                            </Button>
                                        </form>
                                    )
                                ) : authStage === 'qr' ? (
                                    <div className="space-y-3">
                                        <TelegramLoginQr
                                            token={qrToken}
                                            busy={Boolean(busy) || !open}
                                            onRefresh={handlePollQr}
                                        />
                                        <div>
                                            <Button
                                                type="button"
                                                size="sm"
                                                loading={busy === 'auth-qr-poll'}
                                                disabled={Boolean(busy)}
                                                onClick={() => void handlePollQr()}
                                            >
                                                <RefreshCw className="size-3.5" aria-hidden="true" />
                                                {t('Check approval', 'بررسی تأیید')}
                                            </Button>
                                        </div>
                                    </div>
                                ) : (
                                    <div className="space-y-2.5">
                                        <p className="text-xs leading-6 text-muted-foreground">
                                            {t(
                                                'Create a one-time link to approve sign-in directly inside your Telegram app.',
                                                'یک لینک یک‌بارمصرف بسازید و مستقیم در اپلیکیشن تلگرام ورود را تأیید کنید.',
                                            )}
                                        </p>
                                        <Button
                                            type="button"
                                            size="sm"
                                            loading={busy === 'auth-qr'}
                                            disabled={Boolean(busy)}
                                            onClick={() => void handleStartQr()}
                                        >
                                            <QrCode className="size-3.5" aria-hidden="true" />
                                            {busy === 'auth-qr'
                                                ? t('Creating link…', 'در حال ساخت لینک…')
                                                : t('Create login link', 'ساخت لینک ورود')}
                                        </Button>
                                    </div>
                                )}
                            </div>
                        )}
                    </div>
                )}

                {step === 'drive' && (
                    <div className="space-y-4 text-sm tab-panel-arrive">
                        <p className="text-xs leading-6 text-muted-foreground">
                            {t(
                                'A Drive is just the place in your Telegram where uploaded files are stored. A new private channel keeps everything neat and separate from your chats.',
                                'درایو همان جایی در تلگرام شماست که فایل‌های آپلودشده در آن نگه‌داری می‌شوند. یک کانال خصوصی جدید فایل‌ها را منظم و جدا از چت‌هایتان نگه می‌دارد.',
                            )}
                        </p>

                        {progress.hasDrive ? (
                            <div className="space-y-3 rounded-xl border border-emerald-500/30 bg-emerald-500/10 p-4">
                                <div className="flex items-center gap-2 text-sm font-medium text-emerald-800 dark:text-emerald-200">
                                    <CheckCircle2 className="size-4 shrink-0" aria-hidden="true" />
                                    <span>
                                        {t(
                                            `Your Drive is ready (${progress.defaultDriveLabel ?? 'default'}).`,
                                            `درایو شما آماده است (${progress.defaultDriveLabel ?? 'پیش‌فرض'}).`,
                                        )}
                                    </span>
                                </div>
                                <Button type="button" size="sm" onClick={() => setStep('upload')}>
                                    {t('Next: First file upload', 'بعدی: اولین آپلود فایل')}
                                </Button>
                            </div>
                        ) : !progress.hasTelegramAccount ? (
                            <div className="space-y-3 rounded-xl border border-border/75 bg-muted/25 p-4 text-xs">
                                <p className="text-muted-foreground">
                                    {t(
                                        'Connect your Telegram account in Step 1 first.',
                                        'ابتدا در مرحله ۱ حساب تلگرام خود را متصل کنید.',
                                    )}
                                </p>
                                <Button type="button" size="sm" onClick={() => setStep('telegram')}>
                                    {t('Go to Step 1', 'رفتن به مرحله ۱')}
                                </Button>
                            </div>
                        ) : (
                            <div className="space-y-3">
                                <ChoiceCardGroup label={t('Choose Drive type', 'انتخاب نوع درایو')} columns={1}>
                                    <ChoiceCard
                                        selected={driveChoice === 'channel'}
                                        onSelect={() => setDriveChoice('channel')}
                                        title={t('New private channel', 'کانال خصوصی جدید')}
                                        badge={t('Recommended', 'پیشنهادی')}
                                        description={t(
                                            'RoxiFile creates a private channel only you can see.',
                                            'یک کانال خصوصی می‌سازد که فقط خودتان به آن دسترسی دارید.',
                                        )}
                                        icon={Radio}
                                        tone="sky"
                                    />
                                    <ChoiceCard
                                        selected={driveChoice === 'saved'}
                                        onSelect={() => setDriveChoice('saved')}
                                        title={t('Saved Messages', 'پیام‌های ذخیره‌شده')}
                                        description={t(
                                            'Use your existing Saved Messages without creating a channel.',
                                            'بدون ساخت کانال، از همان بخش پیام‌های ذخیره‌شده استفاده کنید.',
                                        )}
                                        icon={Bookmark}
                                        tone="amber"
                                    />
                                </ChoiceCardGroup>

                                {driveChoice === 'channel' && (
                                    <div className="space-y-1">
                                        <Label htmlFor="onboard-drive-title">{t('Channel name', 'نام کانال')}</Label>
                                        <Input
                                            id="onboard-drive-title"
                                            value={driveTitle}
                                            onChange={(e) => setDriveTitle(e.target.value)}
                                            maxLength={128}
                                            placeholder="RoxiFile Drive"
                                        />
                                    </div>
                                )}

                                <div className="flex flex-wrap items-center justify-between gap-2">
                                    <Button
                                        type="button"
                                        size="sm"
                                        loading={busy === 'drive'}
                                        disabled={Boolean(busy)}
                                        onClick={() => void handleCreateFirstDrive()}
                                    >
                                        <Sparkles className="size-3.5" aria-hidden="true" />
                                        {busy === 'drive'
                                            ? t('Creating Drive…', 'در حال ساخت درایو…')
                                            : t('Create first Drive', 'ساخت اولین درایو')}
                                    </Button>
                                    <Link
                                        href="/account?section=connections"
                                        onClick={() => setOpen(false)}
                                        className="text-xs text-muted-foreground underline-offset-4 hover:text-foreground hover:underline"
                                    >
                                        {t('Pick an existing chat instead', 'انتخاب از چت‌های موجود')}
                                    </Link>
                                </div>
                            </div>
                        )}
                    </div>
                )}

                {step === 'upload' && (
                    <div className="space-y-4 text-sm tab-panel-arrive">
                        <p className="text-xs leading-6 text-muted-foreground">
                            {t(
                                'Watch this short walkthrough, then upload a small file to try it yourself.',
                                'این آموزش کوتاه را ببینید و بعد برای امتحان، یک فایل کوچک آپلود کنید.',
                            )}
                        </p>
                        <OnboardingTutorialClip mode="upload" locale={locale} />
                        {progress.hasUploadedFile && (
                            <div className="flex items-center gap-2 rounded-xl border border-emerald-500/30 bg-emerald-500/10 px-3.5 py-2.5 text-xs font-medium text-emerald-800 dark:text-emerald-200">
                                <CheckCircle2 className="size-4 shrink-0" aria-hidden="true" />
                                <span>
                                    {t('Your first file is already uploaded!', 'اولین فایل شما آپلود شده است!')}
                                </span>
                            </div>
                        )}
                        <div className="flex flex-wrap items-center gap-2">
                            <Button
                                type="button"
                                size="sm"
                                loading={pendingKey === 'files-upload'}
                                onClick={handleStartUpload}
                            >
                                <Upload className="size-3.5" aria-hidden="true" />
                                {t('Upload your first file', 'آپلود اولین فایل')}
                            </Button>
                            <Button type="button" size="sm" variant="outline" onClick={() => setStep('music')}>
                                {t('Next: Music', 'بعدی: موسیقی')}
                            </Button>
                        </div>
                    </div>
                )}

                {step === 'music' && (
                    <div className="space-y-4 text-sm tab-panel-arrive">
                        <p className="text-xs leading-6 text-muted-foreground">
                            {t(
                                'Sync any Telegram music channel or add your own uploaded MP3 files to listen online without downloading first.',
                                'یک کانال موسیقی تلگرام را همگام‌سازی کنید یا فایل صوتی خودتان را اضافه کنید تا بدون دانلود قبلی آنلاین گوش دهید.',
                            )}
                        </p>
                        <OnboardingTutorialClip mode="music" locale={locale} />
                        {progress.hasMusicChannel && (
                            <div className="flex items-center gap-2 rounded-xl border border-emerald-500/30 bg-emerald-500/10 p-3 text-xs font-medium text-emerald-800 dark:text-emerald-200">
                                <CheckCircle2 className="size-4 shrink-0" aria-hidden="true" />
                                <span>
                                    {t(
                                        'You already have a synced music channel!',
                                        'یک کانال موسیقی همگام‌سازی شده دارید!',
                                    )}
                                </span>
                            </div>
                        )}
                        <div className="flex flex-wrap items-center gap-2">
                            <Button
                                type="button"
                                size="sm"
                                loading={pendingKey === 'music-sync'}
                                onClick={handleOpenMusicSync}
                            >
                                <Music className="size-3.5" aria-hidden="true" />
                                {t('Sync a Music channel', 'همگام‌سازی کانال موسیقی')}
                            </Button>
                            <Button
                                type="button"
                                size="sm"
                                variant="outline"
                                loading={pendingKey === 'music-add'}
                                onClick={handleOpenMusicAddAudio}
                            >
                                <Upload className="size-3.5" aria-hidden="true" />
                                {t('Add audio file', 'افزودن فایل صوتی')}
                            </Button>
                            <Button type="button" size="sm" variant="ghost" onClick={handleSkipForNow}>
                                {t('Finish', 'پایان راهنما')}
                            </Button>
                        </div>
                    </div>
                )}

                {step === 'done' && (
                    <div className="space-y-4 rounded-xl border border-emerald-500/30 bg-emerald-500/10 p-4 text-sm tab-panel-arrive">
                        <div className="flex items-center gap-2 font-semibold text-emerald-800 dark:text-emerald-200">
                            <CheckCircle2 className="size-5 shrink-0" aria-hidden="true" />
                            <span>{t('All set! Enjoy RoxiFile.', 'همه‌چیز آماده است! لذت ببرید.')}</span>
                        </div>
                        <div className="flex flex-wrap items-center gap-2">
                            <Link
                                href="/files"
                                onClick={() => setOpen(false)}
                                className="inline-flex h-8 items-center gap-1.5 rounded-lg bg-primary px-3 text-xs font-medium text-primary-foreground hover:bg-primary/90"
                            >
                                {t('Go to My files', 'رفتن به فایل‌های من')}
                            </Link>
                            <Link
                                href="/music"
                                onClick={() => setOpen(false)}
                                className="inline-flex h-8 items-center gap-1.5 rounded-lg border border-border bg-background px-3 text-xs font-medium hover:bg-accent"
                            >
                                {t('Go to Music', 'رفتن به موسیقی')}
                            </Link>
                        </div>
                    </div>
                )}

                <div className="flex items-center justify-between gap-2 border-t border-border/60 pt-3 text-xs text-muted-foreground">
                    <span className="tabular-nums">
                        {t(`${doneCount} of 4 completed`, `${doneCount} از ۴ مرحله تکمیل شده`)}
                    </span>
                    <Button type="button" variant="ghost" size="sm" disabled={Boolean(busy)} onClick={handleSkipForNow}>
                        {t('Skip for now', 'بعداً انجام می‌دم')}
                    </Button>
                </div>
            </DialogContent>
        </Dialog>
    );
}
