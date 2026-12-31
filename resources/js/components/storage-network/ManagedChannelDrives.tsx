import { Check, Copy, RefreshCw, ShieldAlert, Trash2 } from 'lucide-react';
import { useEffect, useId, useRef, useState } from 'react';
import { useToastAlert } from '@/hooks/use-toast-feedback';
import { useAccountText } from '@/components/account/AccountFields';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { errorLabel, json, mutate, RequestError } from '@/lib/catalog-ui';
import { storageSize } from '@/lib/storage-usage';
import { useLocale } from '@/lib/ui-preferences';

const endpoint = '/account/telegram-channel-drives';

type ChannelChallengeStatus = {
    id: string;
    label: string;
    state: 'issued' | 'observed' | 'expired';
    channel_chat_id: string | null;
    channel_title: string | null;
    owner_verified: boolean;
    service_rights_verified: boolean;
    channel_private_verified: boolean;
};

type StartedChallenge = {
    id: string;
    label: string;
    service_username: string;
    code: string;
    quota_mib: number;
    max_file_mib: number;
};

type ChannelDrive = {
    id: string;
    label: string;
    destination_chat_id: string;
    destination_title: string | null;
    state: 'active' | 'permission_lost' | 'revoked';
    permission_loss_reason: string | null;
    recovery_requested: boolean;
    rights_verified_at_unix: string | null;
    quota_mib: number;
    max_file_mib: number;
    used_bytes: string;
    transfers_enabled: boolean;
};

type Overview = {
    paired: boolean;
    channel_drives_allowed: boolean;
    service_username: string | null;
    active_challenge: ChannelChallengeStatus | null;
    drives: ChannelDrive[];
};

function formatMiB(mib: number): string {
    return storageSize(BigInt(Math.max(0, mib)) * 1_048_576n);
}

function formatUsed(raw: string): string {
    try {
        const value = BigInt(raw);
        return storageSize(value < 0n ? 0n : value);
    } catch {
        return raw;
    }
}

export function ManagedChannelDrives() {
    const t = useAccountText();
    const locale = useLocale();
    const labelInputId = useId();
    const [overview, setOverview] = useState<Overview>();
    const [draft, setDraft] = useState<StartedChallenge>();
    const [label, setLabel] = useState('');
    const [copied, setCopied] = useState(false);
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState('');
    useToastAlert(error, { id: 'managed-channels-error', type: 'error', onClear: () => setError('') });
    const [refresh, setRefresh] = useState(0);
    const generation = useRef(0);

    const challenge = overview?.active_challenge ?? null;
    const challengePending = challenge?.state === 'issued' || challenge?.state === 'observed';
    const anyRecovering = overview?.drives.some((d) => d.state === 'permission_lost' && d.recovery_requested) ?? false;

    useEffect(() => {
        if (busy) return;
        const controller = new AbortController();
        let timer: ReturnType<typeof setTimeout>;
        const request = generation.current;
        async function read() {
            try {
                const current = await json<Overview>(endpoint, { signal: controller.signal });
                if (controller.signal.aborted || request !== generation.current) return;
                setOverview(current);
                if (current.active_challenge?.state !== 'issued') {
                    setDraft(undefined);
                }
                const shouldPoll =
                    current.active_challenge?.state === 'issued' ||
                    current.active_challenge?.state === 'observed' ||
                    current.drives.some((d) => d.state === 'permission_lost' && d.recovery_requested);
                if (shouldPoll) {
                    timer = setTimeout(read, 8000);
                }
            } catch (e) {
                if (!controller.signal.aborted && request === generation.current) {
                    setError(errorLabel(e, locale));
                }
            }
        }
        void read();
        return () => {
            controller.abort();
            clearTimeout(timer);
        };
    }, [busy, locale, refresh]);

    function lossReasonText(reason: string | null): string {
        switch (reason) {
            case 'service_left':
                return t(
                    'The service account is no longer a member of this channel.',
                    'حساب سرویس دیگر عضو این کانال نیست.',
                );
            case 'channel_not_private':
                return t(
                    'A public username was set on this channel. Remove the public username to keep it private.',
                    'برای این کانال نام کاربری عمومی تنظیم شده است. برای خصوصی ماندن، نام کاربری عمومی را حذف کنید.',
                );
            case 'service_not_admin':
                return t(
                    'The service account no longer holds administrator rights in this channel.',
                    'حساب سرویس دیگر دسترسی مدیریت در این کانال ندارد.',
                );
            case 'service_missing_post_rights':
                return t(
                    'Grant the service account both post messages and delete messages administrator permissions.',
                    'دسترسی‌های ارسال پیام و حذف پیام را برای حساب سرویس فعال کنید.',
                );
            case 'owner_not_creator':
                return t(
                    'Your paired Telegram account could not be verified as the channel creator.',
                    'حساب تلگرام جفت‌شده شما به‌عنوان سازنده کانال تأیید نشد.',
                );
            default:
                return t(
                    'Channel permissions could not be verified. Check that the channel is private and the service account is an administrator.',
                    'تأیید مجوزهای کانال ممکن نشد. بررسی کنید کانال خصوصی و حساب سرویس مدیر کانال باشد.',
                );
        }
    }

    async function validateLabel() {
        const trimmed = label.trim();
        if (!trimmed) return;
        const token = document.querySelector<HTMLMetaElement>('meta[name="csrf-token"]')?.content;
        try {
            await json(endpoint + '/challenges', {
                method: 'POST',
                headers: {
                    'Content-Type': 'application/json',
                    Precognition: 'true',
                    'Precognition-Validate-Only': 'label',
                    ...(token ? { 'X-CSRF-TOKEN': token } : {}),
                },
                body: JSON.stringify({ label: trimmed }),
            });
            setError('');
        } catch (err) {
            if (err instanceof RequestError && err.validationErrors) {
                setError(errorLabel(err, locale));
            }
        }
    }

    async function startChallenge() {
        const trimmed = label.trim();
        if (busy || !trimmed) return;
        generation.current++;
        setBusy(true);
        setError('');
        setCopied(false);
        try {
            const started = await mutate<StartedChallenge>(endpoint + '/challenges', 'POST', { label: trimmed });
            setDraft(started);
            setLabel('');
        } catch (e) {
            setError(errorLabel(e, locale));
        } finally {
            setBusy(false);
            setRefresh((v) => v + 1);
        }
    }

    async function confirmChallenge() {
        if (busy || !challenge?.id || !challenge.channel_chat_id) return;
        generation.current++;
        setBusy(true);
        setError('');
        try {
            await mutate(endpoint + '/challenges/' + challenge.id + '/confirm', 'POST', {
                channel_chat_id: challenge.channel_chat_id,
            });
            setDraft(undefined);
        } catch (e) {
            setError(errorLabel(e, locale));
        } finally {
            setBusy(false);
            setRefresh((v) => v + 1);
        }
    }

    async function cancelChallenge() {
        if (busy || !challenge?.id) return;
        generation.current++;
        setBusy(true);
        setError('');
        try {
            await mutate(endpoint + '/challenges/' + challenge.id, 'DELETE');
            setDraft(undefined);
        } catch (e) {
            setError(errorLabel(e, locale));
        } finally {
            setBusy(false);
            setRefresh((v) => v + 1);
        }
    }

    async function requestRecovery(driveId: string) {
        if (busy) return;
        generation.current++;
        setBusy(true);
        setError('');
        try {
            await mutate(endpoint + '/' + driveId + '/recover', 'POST');
        } catch (e) {
            setError(errorLabel(e, locale));
        } finally {
            setBusy(false);
            setRefresh((v) => v + 1);
        }
    }

    async function disconnectDrive(driveId: string) {
        if (
            busy ||
            !window.confirm(
                t(
                    'Disconnect this Private Channel Drive? Your file catalog entries and Telegram channel messages will be kept.',
                    'اتصال این درایو کانال خصوصی قطع شود؟ فهرست فایل‌ها و پیام‌های کانال تلگرام باقی می‌مانند.',
                ),
            )
        ) {
            return;
        }
        generation.current++;
        setBusy(true);
        setError('');
        try {
            await mutate(endpoint + '/' + driveId, 'DELETE');
        } catch (e) {
            setError(errorLabel(e, locale));
        } finally {
            setBusy(false);
            setRefresh((v) => v + 1);
        }
    }

    async function copyCode(code: string) {
        try {
            await navigator.clipboard.writeText(code);
            setCopied(true);
        } catch {
            setCopied(false);
        }
    }

    if (!overview) {
        return null;
    }
    if (!overview.paired && overview.drives.length === 0 && !challenge) {
        return null;
    }

    return (
        <section
            data-managed-channel-drives
            className="space-y-3 rounded-xl border border-border/75 bg-card p-4 shadow-xs"
            aria-labelledby="managed-channel-drives-title"
        >
            <div className="flex flex-wrap items-start justify-between gap-2">
                <div>
                    <h2 className="text-sm font-semibold" id="managed-channel-drives-title">
                        {t('Private Channel Drives', 'درایوهای کانال خصوصی تلگرام')}
                    </h2>
                    <p className="text-sm text-muted-foreground">
                        {t(
                            'Store files in your own private Telegram channel through the paired service account without sharing your Telegram login.',
                            'فایل‌ها را بدون نیاز به ورود به حساب تلگرام، از طریق حساب سرویس جفت‌شده در کانال خصوصی خودتان ذخیره کنید.',
                        )}
                    </p>
                </div>
                <Button
                    type="button"
                    size="sm"
                    variant="outline"
                    disabled={busy}
                    onClick={() => {
                        setError('');
                        setRefresh((v) => v + 1);
                    }}
                >
                    <RefreshCw className="size-3.5" aria-hidden="true" />
                    {t('Refresh', 'بازخوانی')}
                </Button>
            </div>

            <p className="flex items-start gap-2 rounded-md border border-amber-500/30 bg-amber-500/10 p-2.5 text-xs text-foreground">
                <ShieldAlert className="mt-0.5 size-4 shrink-0 text-amber-600 dark:text-amber-400" aria-hidden="true" />
                <span>
                    {t(
                        'Standard channel uploads and Telegram Inbox imports are plaintext to the service account and channel participants. For browser-encrypted files (.roxif), use ',
                        'آپلودهای معمولی کانال و فایل‌های واردشده از صندوق ورودی تلگرام برای حساب سرویس و اعضای کانال رمزنشده هستند. برای رمزنگاری سمت مرورگر (‎.roxif)، از ',
                    )}
                    <a href="/account?section=vault" className="underline underline-offset-2">
                        {t('Private Vault', 'Vault رمزنگاری‌شده')}
                    </a>
                    {t('.', ' استفاده کنید.')}
                </span>
            </p>

            {overview.paired && !overview.channel_drives_allowed && !challengePending && (
                <p className="text-xs text-muted-foreground">
                    {t(
                        'Private Channel Drives are not enabled on your managed service account right now.',
                        'در حال حاضر درایوهای کانال خصوصی روی حساب سرویس مدیریت‌شده شما فعال نیستند.',
                    )}
                </p>
            )}

            {overview.paired && overview.channel_drives_allowed && !challengePending && (
                <div className="flex flex-wrap items-end gap-2">
                    <div className="min-w-56 flex-1 space-y-1">
                        <Label htmlFor={labelInputId}>{t('Private channel drive name', 'نام درایو کانال خصوصی')}</Label>
                        <Input
                            id={labelInputId}
                            value={label}
                            maxLength={120}
                            placeholder={t('e.g. Personal Archive', 'مثلاً آرشیو شخصی')}
                            onChange={(event) => setLabel(event.target.value)}
                            onBlur={() => void validateLabel()}
                        />
                    </div>
                    <Button
                        type="button"
                        size="sm"
                        disabled={busy || !label.trim()}
                        onClick={() => void startChallenge()}
                    >
                        {t('Connect Private Channel', 'اتصال کانال خصوصی')}
                    </Button>
                </div>
            )}

            {challenge && (
                <div className="space-y-2 rounded-md border bg-muted/30 p-3 text-sm" role="status">
                    {challenge.state === 'issued' && (
                        <>
                            {draft && draft.id === challenge.id ? (
                                <div className="space-y-2">
                                    <p className="font-medium">
                                        {t('Verify ownership for:', 'تأیید مالکیت برای:')} {draft.label}
                                    </p>
                                    <ol className="list-inside list-decimal space-y-1 text-xs text-muted-foreground">
                                        <li>
                                            {t(
                                                'Create a private Telegram channel (no public @username) with your paired Telegram account.',
                                                'با حساب تلگرام جفت‌شده خود یک کانال خصوصی (بدون نام کاربری عمومی) بسازید.',
                                            )}
                                        </li>
                                        <li>
                                            {t('Add', 'حساب')}{' '}
                                            <bdi dir="ltr" className="font-mono font-medium text-foreground">
                                                @{draft.service_username}
                                            </bdi>{' '}
                                            {t(
                                                'as an administrator with post messages and delete messages permissions.',
                                                'را با دسترسی ارسال و حذف پیام به عنوان مدیر به کانال اضافه کنید.',
                                            )}
                                        </li>
                                        <li>
                                            {t(
                                                'Post this one-time verification code inside the channel within 15 minutes:',
                                                'این کد یک‌بارمصرف را تا ۱۵ دقیقه در کانال منتشر کنید:',
                                            )}
                                        </li>
                                    </ol>
                                    <div className="flex flex-wrap items-center gap-2">
                                        <code
                                            dir="ltr"
                                            className="rounded border bg-background px-2 py-1 font-mono text-xs select-all"
                                        >
                                            {draft.code}
                                        </code>
                                        <Button
                                            type="button"
                                            size="sm"
                                            variant="outline"
                                            onClick={() => void copyCode(draft.code)}
                                        >
                                            {copied ? <Check className="size-3.5" /> : <Copy className="size-3.5" />}
                                            {copied ? t('Copied', 'کپی شد') : t('Copy code', 'کپی کد')}
                                        </Button>
                                    </div>
                                    <p className="text-xs text-muted-foreground">
                                        {t(
                                            `Storage quota: ${formatMiB(draft.quota_mib)}, max file size: ${formatMiB(draft.max_file_mib)}.`,
                                            `سهمیه فضا: ${formatMiB(draft.quota_mib)}، حداکثر حجم هر فایل: ${formatMiB(draft.max_file_mib)}.`,
                                        )}
                                    </p>
                                </div>
                            ) : (
                                <p className="text-xs text-muted-foreground">
                                    {t(
                                        'A channel verification challenge is pending. If you lost the code, cancel and start again.',
                                        'درخواست تأیید کانال در انتظار است. اگر کد را ندارید، لغو کنید و دوباره شروع کنید.',
                                    )}
                                </p>
                            )}
                            <Button
                                type="button"
                                size="sm"
                                variant="outline"
                                disabled={busy}
                                onClick={() => void cancelChallenge()}
                            >
                                {t('Cancel', 'لغو')}
                            </Button>
                        </>
                    )}

                    {challenge.state === 'observed' && (
                        <div className="space-y-2">
                            <p className="font-medium">
                                {t('Private channel verified:', 'کانال خصوصی تأیید شد:')}{' '}
                                <span className="font-semibold">{challenge.channel_title ?? challenge.label}</span>
                            </p>
                            <p className="text-xs text-muted-foreground">
                                {t('Channel ID:', 'شناسه کانال:')}{' '}
                                <bdi dir="ltr" className="font-mono">
                                    {challenge.channel_chat_id}
                                </bdi>
                            </p>
                            <p className="text-xs text-muted-foreground">
                                {t(
                                    'Confirm only if you created this private channel and want to store RoxiFile uploads there.',
                                    'فقط در صورتی تأیید کنید که خودتان این کانال خصوصی را ساخته‌اید و می‌خواهید فایل‌ها در آن ذخیره شوند.',
                                )}
                            </p>
                            <div className="flex flex-wrap gap-2">
                                <Button type="button" size="sm" disabled={busy} onClick={() => void confirmChallenge()}>
                                    {t('Confirm Private Channel', 'تأیید کانال خصوصی')}
                                </Button>
                                <Button
                                    type="button"
                                    size="sm"
                                    variant="outline"
                                    disabled={busy}
                                    onClick={() => void cancelChallenge()}
                                >
                                    {t('Cancel', 'لغو')}
                                </Button>
                            </div>
                        </div>
                    )}

                    {challenge.state === 'expired' && (
                        <p className="text-xs text-muted-foreground">
                            {t(
                                'The previous channel verification request expired.',
                                'درخواست قبلی تأیید کانال منقضی شد.',
                            )}
                        </p>
                    )}
                </div>
            )}

            {overview.drives.length > 0 && (
                <ul className="space-y-2">
                    {overview.drives.map((drive) => (
                        <li key={drive.id} className="space-y-2 rounded-lg border bg-card p-3">
                            <div className="flex flex-wrap items-center justify-between gap-2">
                                <div className="flex flex-wrap items-center gap-2">
                                    <span className="text-sm font-medium">{drive.label}</span>
                                    {drive.destination_title && drive.destination_title !== drive.label && (
                                        <span className="text-xs text-muted-foreground">
                                            ({drive.destination_title})
                                        </span>
                                    )}
                                    <bdi dir="ltr" className="font-mono text-xs text-muted-foreground">
                                        {drive.destination_chat_id}
                                    </bdi>
                                    <Badge
                                        variant={
                                            drive.state === 'active'
                                                ? 'secondary'
                                                : drive.state === 'permission_lost'
                                                  ? 'destructive'
                                                  : 'outline'
                                        }
                                    >
                                        {drive.state === 'active'
                                            ? t('Active', 'فعال')
                                            : drive.state === 'permission_lost'
                                              ? t('Permission lost', 'نقص دسترسی')
                                              : t('Disconnected', 'قطع‌شده')}
                                    </Badge>
                                </div>
                                {drive.state !== 'revoked' && (
                                    <Button
                                        type="button"
                                        size="sm"
                                        variant="outline"
                                        disabled={busy}
                                        onClick={() => void disconnectDrive(drive.id)}
                                    >
                                        <Trash2 className="size-3.5" aria-hidden="true" />
                                        {t('Disconnect', 'قطع اتصال')}
                                    </Button>
                                )}
                            </div>
                            <p dir="ltr" className="text-xs text-muted-foreground tabular-nums">
                                {formatUsed(drive.used_bytes)} / {formatMiB(drive.quota_mib)} ·{' '}
                                {t('Max file', 'حداکثر فایل')}: {formatMiB(drive.max_file_mib)}
                            </p>
                            {drive.state === 'permission_lost' && (
                                <div className="space-y-2 rounded-md border border-destructive/40 bg-destructive/5 p-2.5 text-xs">
                                    <p className="flex items-start gap-1.5 text-destructive">
                                        <ShieldAlert className="mt-0.5 size-3.5 shrink-0" aria-hidden="true" />
                                        <span>{lossReasonText(drive.permission_loss_reason)}</span>
                                    </p>
                                    <p className="text-muted-foreground">
                                        {t(
                                            'Your existing file catalog entries remain preserved. Restore service administrator rights in Telegram, then request a recheck.',
                                            'فهرست فایل‌های قبلی شما حفظ شده است. دسترسی مدیر حساب سرویس را در تلگرام برگردانید و بررسی مجدد را درخواست کنید.',
                                        )}
                                    </p>
                                    <div className="flex flex-wrap items-center gap-2">
                                        <Button
                                            type="button"
                                            size="sm"
                                            variant="outline"
                                            disabled={busy || drive.recovery_requested}
                                            onClick={() => void requestRecovery(drive.id)}
                                        >
                                            {drive.recovery_requested || anyRecovering
                                                ? t('Recheck queued…', 'در انتظار بررسی مجدد…')
                                                : t('Request permission recheck', 'درخواست بررسی مجدد دسترسی')}
                                        </Button>
                                    </div>
                                </div>
                            )}
                        </li>
                    ))}
                </ul>
            )}
        </section>
    );
}
