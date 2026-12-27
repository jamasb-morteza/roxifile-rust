import { ShieldAlert, Zap } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { useAccountText } from '@/components/account/AccountFields';
import { Badge } from '@/components/ui/badge';
import { Button, buttonVariants } from '@/components/ui/button';
import { IconBadge } from '@/components/ui/icon-badge';
import { errorLabel, json, mutate } from '@/lib/catalog-ui';
import { useLocale } from '@/lib/ui-preferences';

const endpoint = '/account/telegram-pairings';
type Status = {
    id: string | null;
    username: string | null;
    state: 'issued' | 'observed' | 'paired' | 'expired' | 'canceled' | 'revoked' | null;
    peer_id: string | null;
    drive_id: string | null;
    transfers_enabled?: boolean;
};
type Draft = { id: string; username: string; code: string; quota_mib: number; max_file_mib: number };

export function QuickDrivePairing() {
    const t = useAccountText();
    const locale = useLocale();
    const [status, setStatus] = useState<Status>();
    const [draft, setDraft] = useState<Draft>();
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState('');
    const [refresh, setRefresh] = useState(0);
    const pending = status?.state === 'issued' || status?.state === 'observed';
    const paired = status?.state === 'paired';
    const generation = useRef(0);
    useEffect(() => {
        if (busy) return;
        const controller = new AbortController();
        let timer: ReturnType<typeof setTimeout>;
        const request = generation.current;
        async function read() {
            try {
                const current = await json<Status>(endpoint, { signal: controller.signal });
                if (controller.signal.aborted || request !== generation.current) return;
                setStatus(current);
                if (current.state !== 'issued') setDraft(undefined);
                if (current.state === 'issued' || current.state === 'observed') timer = setTimeout(read, 8000);
            } catch (e) {
                if (!controller.signal.aborted && request === generation.current) setError(errorLabel(e, locale));
            }
        }
        void read();
        return () => {
            controller.abort();
            clearTimeout(timer);
        };
    }, [busy, locale, refresh]);

    async function act(action: 'start' | 'confirm' | 'cancel') {
        if (busy || !status) return;
        if (
            paired &&
            action === 'cancel' &&
            !window.confirm(
                t(
                    'Disconnect this Quick Drive? Telegram messages will be kept.',
                    'اتصال این درایو قطع شود؟ پیام‌های تلگرام باقی می‌مانند.',
                ),
            )
        )
            return;
        generation.current++;
        setBusy(true);
        setError('');
        try {
            if (action === 'start') {
                const next = await mutate<Draft>(endpoint, 'POST');
                setDraft(next);
                setStatus({ id: next.id, username: next.username, state: 'issued', peer_id: null, drive_id: null });
            } else if (action === 'confirm') {
                setStatus(
                    await mutate<Status>(endpoint + '/' + status.id + '/confirm', 'POST', { peer_id: status.peer_id }),
                );
            } else {
                await mutate(endpoint + '/' + status.id, 'DELETE');
                setDraft(undefined);
                setStatus(undefined);
            }
        } catch (e) {
            setError(errorLabel(e, locale));
        } finally {
            setBusy(false);
            setRefresh((value) => value + 1);
        }
    }
    const link =
        draft &&
        status?.state === 'issued' &&
        status.id === draft.id &&
        status.username === draft.username &&
        /^[a-zA-Z][a-zA-Z0-9_]{4,63}$/.test(draft.username) &&
        /^[0-9a-f]{32}$/.test(draft.code)
            ? 'https://t.me/' + draft.username + '?text=' + encodeURIComponent(draft.code)
            : null;
    return (
        <section
            className="space-y-3 rounded-xl border border-border/75 bg-card p-4 shadow-xs"
            aria-labelledby="quick-drive-title"
        >
            <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex items-center gap-2.5">
                    <IconBadge icon={Zap} tone={paired ? 'emerald' : 'sky'} size="sm" />
                    <h2 className="text-sm font-semibold" id="quick-drive-title">
                        {t('Telegram Quick Drive', 'درایو سریع تلگرام')}
                    </h2>
                </div>
                {status?.state && (
                    <Badge
                        variant={paired ? 'secondary' : status.state === 'expired' ? 'destructive' : 'outline'}
                        className={
                            paired
                                ? 'border-emerald-500/25 bg-emerald-500/12 text-emerald-700 dark:text-emerald-300'
                                : undefined
                        }
                    >
                        {paired
                            ? t('Paired', 'متصل')
                            : pending
                              ? t('Pending', 'در انتظار')
                              : status.state === 'expired'
                                ? t('Expired', 'منقضی‌شده')
                                : t('Ready', 'آماده')}
                    </Badge>
                )}
            </div>
            <p className="text-sm text-muted-foreground">
                {paired && status?.transfers_enabled
                    ? t(
                          'Files sent to this Quick Drive are stored in the service account chat. People with access to that Telegram account can see them.',
                          'فایل‌های این درایو در گفتگوی حساب سرویس ذخیره می‌شوند و افرادی که به آن حساب تلگرام دسترسی دارند می‌توانند آن‌ها را ببینند.',
                      )
                    : t(
                          'Pair without signing in to Telegram here. The service can read messages you send it. File transfers are not enabled yet.',
                          'بدون ورود به حساب تلگرام در سایت، اتصال را برقرار کنید. حساب سرویس پیام‌هایی را که برایش می‌فرستید می‌بیند. انتقال فایل هنوز فعال نیست.',
                      )}
            </p>
            <p className="flex items-start gap-2 rounded-md border border-amber-500/30 bg-amber-500/10 p-2.5 text-xs text-foreground">
                <ShieldAlert className="mt-0.5 size-4 shrink-0 text-amber-600 dark:text-amber-400" aria-hidden="true" />
                <span>
                    {t(
                        'Standard Quick Drive uploads and Telegram Inbox imports are plaintext and visible to the service account. For browser-encrypted files (.roxif), use ',
                        'آپلودهای معمولی درایو سریع و فایل‌های واردشده از صندوق ورودی تلگرام به‌صورت رمزنشده برای حساب سرویس قابل مشاهده هستند. برای رمزنگاری سمت مرورگر (‎.roxif)، از ',
                    )}
                    <a href="/account?section=vault" className="underline underline-offset-2">
                        {t('Private Vault', 'Vault رمزنگاری‌شده')}
                    </a>
                    {t('.', ' استفاده کنید.')}
                </span>
            </p>
            <div className="text-sm" role="status">
                {link && draft && (
                    <p className="mb-2 rounded-md bg-muted p-3">
                        {t(
                            `You are connecting to @${draft.username}. Your storage limit is ${draft.quota_mib} MiB, with a maximum of ${draft.max_file_mib} MiB per file.`,
                            `به حساب @${draft.username} متصل می‌شوید. سقف فضای ذخیره‌سازی ${draft.quota_mib} مگابایت و حداکثر حجم هر فایل ${draft.max_file_mib} مگابایت است.`,
                        )}
                    </p>
                )}
                {status?.state === 'issued' &&
                    (link
                        ? t(
                              'Send the prepared message within 10 minutes. Leave it as your latest message until verified.',
                              'پیام آماده را تا ۱۰ دقیقه بفرستید و تا زمان شناسایی، پیام دیگری ارسال نکنید.',
                          )
                        : t(
                              'A request is pending. If you lost the draft, cancel and start again.',
                              'درخواست در انتظار است. اگر پیش‌نویس را ندارید، لغو کنید و دوباره شروع کنید.',
                          ))}
                {status?.state === 'observed' &&
                    t(
                        'Confirm only if you sent the message from this Telegram account.',
                        'فقط اگر پیام را از این حساب تلگرام فرستاده‌اید تأیید کنید.',
                    )}
                {paired && t('Paired with', 'متصل به')} {paired && <bdi>@{status.username}</bdi>}
                {(paired || status?.state === 'observed') && <bdi className="ms-1 font-mono">{status?.peer_id}</bdi>}
                {status?.state === 'expired' && t('The request expired.', 'درخواست منقضی شد.')}
            </div>
            {error && (
                <p role="alert" className="text-sm text-destructive">
                    {error}
                </p>
            )}
            <div className="flex flex-wrap gap-2">
                {link && (
                    <a className={buttonVariants({ size: 'sm' })} href={link} target="_blank" rel="noreferrer">
                        {t('Open Telegram', 'باز کردن تلگرام')} <bdi>@{draft?.username}</bdi>
                    </a>
                )}
                {status && !pending && !paired && (
                    <Button size="sm" disabled={busy} onClick={() => void act('start')}>
                        {t('Pair Telegram', 'اتصال تلگرام')}
                    </Button>
                )}
                {status?.state === 'observed' && (
                    <Button size="sm" disabled={busy} onClick={() => void act('confirm')}>
                        {t('Confirm account', 'تأیید حساب')}
                    </Button>
                )}
                {(pending || paired) && (
                    <Button size="sm" variant="outline" disabled={busy} onClick={() => void act('cancel')}>
                        {paired ? t('Disconnect', 'قطع اتصال') : t('Cancel', 'لغو')}
                    </Button>
                )}
                {error && (
                    <Button
                        size="sm"
                        variant="outline"
                        disabled={busy}
                        onClick={() => {
                            setError('');
                            setRefresh((value) => value + 1);
                        }}
                    >
                        {t('Refresh', 'بازخوانی')}
                    </Button>
                )}
            </div>
        </section>
    );
}
