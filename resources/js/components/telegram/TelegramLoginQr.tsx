import { ExternalLink } from 'lucide-react';
import QRCode from 'qrcode';
import { useEffect, useRef } from 'react';
import { useAccountText } from '@/components/account/AccountFields';
import { buttonVariants } from '@/components/ui/button';

export function TelegramLoginQr({ url }: { url: string | null }) {
    const t = useAccountText();
    const canvas = useRef<HTMLCanvasElement>(null);
    const link = url && /^tg:\/\/login\?token=[\w-]+$/.test(url) ? url : null;
    useEffect(() => {
        const element = canvas.current;
        if (!element || !link) return;
        void QRCode.toCanvas(element, link, { width: 176, margin: 4 }).catch(() => {
            element.hidden = true;
        });
    }, [link]);

    if (!link) return null;
    return (
        <div className="space-y-2 text-center">
            <canvas
                ref={canvas}
                role="img"
                aria-label={t('Telegram sign-in QR code', 'کد QR ورود به تلگرام')}
                className="mx-auto max-w-full rounded-lg"
            />
            <p className="text-xs leading-5 text-muted-foreground">
                {t(
                    'In Telegram, open Settings → Devices → Link Desktop Device and scan this code. Keep it private.',
                    'در تلگرام از «تنظیمات» و بخش «دستگاه‌ها»، «اتصال دستگاه دسکتاپ» را بزنید و کد را اسکن کنید. این کد را به کسی ندهید.',
                )}
            </p>
            <a href={link} rel="noreferrer" className={buttonVariants({ variant: 'outline', size: 'sm' })}>
                <ExternalLink aria-hidden="true" />
                {t('Open in Telegram', 'باز کردن در تلگرام')}
            </a>
        </div>
    );
}
