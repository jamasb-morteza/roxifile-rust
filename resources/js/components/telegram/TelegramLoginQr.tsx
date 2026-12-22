import { Check, Copy, ExternalLink, Smartphone } from 'lucide-react';
import QRCode from 'qrcode';
import { useEffect, useRef, useState } from 'react';
import { useAccountText } from '@/components/account/AccountFields';
import { Button, buttonVariants } from '@/components/ui/button';
import { Input } from '@/components/ui/input';

export type TelegramQrToken = { url: string; expiresAt: number };

export function telegramQrToken(step: {
    qr_login_url?: string | null;
    qr_expires_at?: number | null;
}): TelegramQrToken | null {
    const url = step.qr_login_url;
    if (
        !url ||
        !/^tg:\/\/login\?token=[\w-]+$/.test(url) ||
        !step.qr_expires_at ||
        !Number.isSafeInteger(step.qr_expires_at)
    )
        return null;
    return { url, expiresAt: step.qr_expires_at * 1000 };
}

interface TelegramLoginQrProps {
    token: TelegramQrToken | null;
    busy: boolean;
    onRefresh: () => Promise<void>;
    onUsePhone?: () => void;
}

export function TelegramLoginQr({ token, busy, onRefresh, onUsePhone }: TelegramLoginQrProps) {
    const t = useAccountText();
    const [now, setNow] = useState(Date.now);
    const attempted = useRef<TelegramQrToken | null>(null);
    const lastAttempt = useRef(0);
    const remaining = token ? Math.max(0, Math.ceil((token.expiresAt - now) / 1000)) : 0;

    useEffect(() => {
        if (!token) return;
        let timer: number | undefined;
        function tick() {
            window.clearTimeout(timer);
            const time = Date.now();
            setNow(time);
            if (document.hidden || !token) return;
            if (time >= token.expiresAt) {
                // Once per response. An error leaves manual retry available without a loop.
                if (busy || attempted.current === token) return;
                const backoff = lastAttempt.current + 3000 - time;
                if (backoff > 0) {
                    timer = window.setTimeout(tick, backoff);
                    return;
                }
                attempted.current = token;
                lastAttempt.current = time;
                void onRefresh();
                return;
            }
            timer = window.setTimeout(tick, Math.min(1000, token.expiresAt - time));
        }
        tick();
        document.addEventListener('visibilitychange', tick);
        return () => {
            window.clearTimeout(timer);
            document.removeEventListener('visibilitychange', tick);
        };
    }, [token, busy, onRefresh]);

    return (
        <div className="w-full min-w-0 space-y-2 text-center" data-telegram-login-qr>
            {token && remaining > 0 ? (
                <>
                    <LoginLink key={token.url} token={token} busy={busy} />
                    <p className="text-xs tabular-nums text-muted-foreground" role="timer">
                        {t(`New QR in ${remaining}s`, `تازه‌سازی خودکار تا ${remaining} ثانیهٔ دیگر`)}
                    </p>
                </>
            ) : (
                <p role="status" className="py-3 text-xs text-muted-foreground">
                    {busy
                        ? t('Refreshing QR…', 'در حال تازه‌سازی QR…')
                        : t(
                              'The link expired. Check approval to get a fresh QR.',
                              'لینک منقضی شد. برای دریافت QR تازه، تأیید را بررسی کنید.',
                          )}
                </p>
            )}
            {onUsePhone && (
                <Button type="button" variant="ghost" size="sm" disabled={busy} data-qr-use-phone onClick={onUsePhone}>
                    <Smartphone aria-hidden="true" />
                    {t('Sign in with a code', 'ورود با کد')}
                </Button>
            )}
        </div>
    );
}

function LoginLink({ token, busy }: { token: TelegramQrToken; busy: boolean }) {
    const t = useAccountText();
    const canvas = useRef<HTMLCanvasElement>(null);
    const [copy, setCopy] = useState<'idle' | 'copied' | 'manual'>('idle');
    useEffect(() => {
        const element = canvas.current;
        if (!element) return;
        void QRCode.toCanvas(element, token.url, { width: 176, margin: 4 }).catch(() => {
            element.hidden = true;
        });
    }, [token.url]);
    useEffect(() => {
        if (copy !== 'copied') return;
        const timer = window.setTimeout(() => setCopy('idle'), 2000);
        return () => window.clearTimeout(timer);
    }, [copy]);

    async function copyLink() {
        if (busy || Date.now() >= token.expiresAt) return;
        try {
            await navigator.clipboard.writeText(token.url);
            setCopy('copied');
        } catch {
            setCopy('manual');
        }
    }

    return (
        <>
            <canvas
                ref={canvas}
                role="img"
                aria-label={t('Telegram sign-in QR code', 'کد QR ورود به تلگرام')}
                className="mx-auto max-w-full rounded-lg"
            />
            <p className="text-xs leading-5 text-muted-foreground">
                {t(
                    'In Telegram, go to Settings → Devices → Link Desktop Device. Keep this QR and login link private.',
                    'تلگرام را باز کنید و از «تنظیمات ← دستگاه‌ها ← اتصال دستگاه دسکتاپ» کد را اسکن کنید. QR و لینک ورود را به کسی ندهید.',
                )}
            </p>
            <div className="flex flex-wrap justify-center gap-1.5">
                <a
                    href={token.url}
                    rel="noreferrer"
                    onClick={(event) => {
                        if (busy || Date.now() >= token.expiresAt) event.preventDefault();
                    }}
                    className={buttonVariants({ variant: 'outline', size: 'sm' })}
                >
                    <ExternalLink aria-hidden="true" />
                    {t('Open in Telegram', 'باز کردن در تلگرام')}
                </a>
                <Button
                    type="button"
                    size="sm"
                    variant="outline"
                    disabled={busy}
                    data-copy-telegram-login
                    onClick={() => void copyLink()}
                >
                    {copy === 'copied' ? <Check aria-hidden="true" /> : <Copy aria-hidden="true" />}
                    <span aria-live="polite">
                        {copy === 'copied' ? t('Copied', 'کپی شد') : t('Copy login link', 'کپی لینک ورود')}
                    </span>
                </Button>
            </div>
            {copy === 'manual' && (
                <label className="block space-y-1 text-xs">
                    {t('Select and copy this private link manually.', 'لینک خصوصی زیر را انتخاب و کپی کنید.')}
                    <Input readOnly dir="ltr" value={token.url} onFocus={(event) => event.target.select()} />
                </label>
            )}
        </>
    );
}
