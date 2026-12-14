import { Check, Copy, Link2, QrCode, RotateCcw } from 'lucide-react';
import QRCode from 'qrcode';
import { useEffect, useState } from 'react';
import { useAccountText } from '@/components/account/AccountFields';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { buildPairingDeepLink, normalizePairingOrigin } from '@/lib/pairing-link';

interface PairingQrCardProps {
    pairingCode: string;
    copiedValue: string | null;
    onCopy: (text: string) => void;
    onDismiss?: () => void;
}

export function PairingQrCard({ pairingCode, copiedValue, onCopy, onDismiss }: PairingQrCardProps) {
    const t = useAccountText();
    const browserOrigin = typeof window !== 'undefined' ? window.location.origin : 'https://localhost:8000';
    const [serverOrigin, setServerOrigin] = useState(browserOrigin);
    const [qrDataUrl, setQrDataUrl] = useState<string | null>(null);
    const [qrError, setQrError] = useState(false);

    const normalizedOrigin = normalizePairingOrigin(serverOrigin) || normalizePairingOrigin(browserOrigin);
    const deepLink = buildPairingDeepLink(normalizedOrigin, pairingCode);
    const isLoopbackBrowser = /^https?:\/\/(localhost|127\.0\.0\.1)(:\d+)?$/i.test(browserOrigin);

    useEffect(() => {
        let active = true;
        setQrError(false);
        QRCode.toDataURL(deepLink, {
            width: 360,
            margin: 2,
            errorCorrectionLevel: 'M',
            color: {
                dark: '#0f172a',
                light: '#ffffff',
            },
        })
            .then((url) => {
                if (active) {
                    setQrDataUrl(url);
                }
            })
            .catch(() => {
                if (active) {
                    setQrError(true);
                    setQrDataUrl(null);
                }
            });
        return () => {
            active = false;
        };
    }, [deepLink]);

    return (
        <div role="status" className="space-y-4 rounded-xl border bg-card p-4 text-sm shadow-xs">
            <div className="flex flex-wrap items-start justify-between gap-2">
                <div className="space-y-1">
                    <div className="flex items-center gap-2 font-semibold">
                        <QrCode className="size-4 text-primary" aria-hidden="true" />
                        <span>
                            {t(
                                'Scan QR Code or open Pairing Link (expires in 10 minutes)',
                                'اسکن کد QR یا استفاده از لینک جفت‌سازی (اعتبار ۱۰ دقیقه)',
                            )}
                        </span>
                    </div>
                    <p className="text-xs text-muted-foreground">
                        {t(
                            'Scan with the RoxiFile Android app or copy the pairing link so you do not have to type IP addresses manually.',
                            'با اپ موبایل RoxiFile اسکن کنید یا لینک را کپی کنید تا نیازی به وارد کردن دستی IP و کد نباشد.',
                        )}
                    </p>
                </div>
                {onDismiss && (
                    <Button type="button" variant="ghost" size="sm" onClick={onDismiss}>
                        {t('Dismiss', 'بستن')}
                    </Button>
                )}
            </div>

            <div className="grid gap-4 sm:grid-cols-[192px_1fr] sm:items-start">
                <div className="flex flex-col items-center justify-center rounded-xl border bg-white p-3">
                    {qrDataUrl ? (
                        <img
                            src={qrDataUrl}
                            alt={t('RoxiFile device pairing QR code', 'کد QR اتصال دستگاه به RoxiFile')}
                            className="size-40 select-none"
                        />
                    ) : (
                        <div className="flex size-40 items-center justify-center text-center text-xs text-muted-foreground">
                            {qrError
                                ? t('Could not render QR code.', 'خطا در ساخت تصویر QR.')
                                : t('Generating QR…', 'در حال ساخت QR...')}
                        </div>
                    )}
                </div>

                <div className="min-w-0 space-y-3">
                    <div className="space-y-1.5">
                        <div className="flex items-center justify-between gap-2">
                            <Label htmlFor="pairing-server-origin" className="text-xs font-medium">
                                {t('Server URL reachable from phone', 'آدرس سرور قابل دسترس از موبایل')}
                            </Label>
                            {serverOrigin !== browserOrigin && (
                                <Button
                                    type="button"
                                    variant="ghost"
                                    size="sm"
                                    className="h-6 px-2 text-xs"
                                    onClick={() => setServerOrigin(browserOrigin)}
                                >
                                    <RotateCcw className="size-3" aria-hidden="true" />
                                    {t('Reset', 'بازنشانی')}
                                </Button>
                            )}
                        </div>
                        <Input
                            id="pairing-server-origin"
                            dir="ltr"
                            value={serverOrigin}
                            onChange={(e) => setServerOrigin(e.target.value)}
                            placeholder="https://files.example.com"
                            className="font-mono text-xs"
                        />
                        {isLoopbackBrowser && normalizedOrigin === normalizePairingOrigin(browserOrigin) && (
                            <p className="text-xs text-amber-600 dark:text-amber-400">
                                {t(
                                    'Tip: localhost/127.0.0.1 only works on this PC. Replace it with your LAN IP (e.g. http://192.168.1.x:8000) or HTTPS domain before scanning.',
                                    'نکته: localhost/127.0.0.1 فقط روی همین سیستم باز می‌شود؛ پیش از اسکن روی گوشی، IP شبکه محلی (مثلاً http://192.168.1.x:8000) یا دامنه HTTPS را وارد کنید.',
                                )}
                            </p>
                        )}
                    </div>

                    <div className="flex flex-wrap gap-2">
                        <Button type="button" size="sm" onClick={() => onCopy(deepLink)}>
                            {copiedValue === deepLink ? (
                                <Check className="size-3.5" aria-hidden="true" />
                            ) : (
                                <Link2 className="size-3.5" aria-hidden="true" />
                            )}
                            {copiedValue === deepLink
                                ? t('Link Copied', 'لینک کپی شد')
                                : t('Copy Pairing Link', 'کپی لینک اتصال')}
                        </Button>
                        <Button type="button" variant="outline" size="sm" onClick={() => onCopy(pairingCode)}>
                            {copiedValue === pairingCode ? (
                                <Check className="size-3.5" aria-hidden="true" />
                            ) : (
                                <Copy className="size-3.5" aria-hidden="true" />
                            )}
                            {copiedValue === pairingCode
                                ? t('Code Copied', 'کد کپی شد')
                                : t('Copy Code Only', 'کپی کد دستی')}
                        </Button>
                    </div>

                    <div className="space-y-1 rounded-lg border bg-muted/40 p-2.5 text-xs">
                        <div className="font-medium text-muted-foreground">
                            {t('Deep link & one-time code', 'لینک مستقیم و کد یک‌بارمصرف')}
                        </div>
                        <p dir="ltr" className="break-all font-mono text-[11px] text-foreground/90">
                            {deepLink}
                        </p>
                        <p dir="ltr" className="font-mono text-[11px] text-muted-foreground">
                            Code: {pairingCode}
                        </p>
                    </div>

                    <details className="text-xs text-muted-foreground">
                        <summary className="cursor-pointer select-none font-medium hover:text-foreground">
                            {t('CLI / Manual API setup', 'تنظیمات CLI و API دستی')}
                        </summary>
                        <div className="mt-2 space-y-1.5 rounded-lg border bg-muted/30 p-2.5">
                            <p dir="ltr" className="break-all font-mono text-[11px]">
                                roxifile-mesh-agent pair --server {normalizedOrigin} --code {pairingCode}
                            </p>
                            <p dir="ltr" className="break-all font-mono text-[11px]">
                                POST /api/v1/mesh/pair ·{' '}
                                {`{"pairing_code":"${pairingCode}","device_name":"My Device","iroh_node_id":"..."}`}
                            </p>
                        </div>
                    </details>
                </div>
            </div>
        </div>
    );
}
