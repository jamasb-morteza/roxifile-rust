import { Check, Copy, Link2, Monitor, QrCode, RotateCcw, Settings2, Terminal } from 'lucide-react';
import QRCode from 'qrcode';
import { useEffect, useState } from 'react';
import { useAccountText } from '@/components/account/AccountFields';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { SegmentedControl, SegmentedControlItem } from '@/components/ui/segmented-control';
import { buildPairingDeepLink, normalizePairingOrigin } from '@/lib/pairing-link';

interface PairingQrCardProps {
    pairingCode: string;
    platform?: string;
    compact?: boolean;
    copiedValue: string | null;
    onCopy: (text: string) => void;
    onDismiss?: () => void;
}

export function PairingQrCard({
    pairingCode,
    platform,
    compact = false,
    copiedValue,
    onCopy,
    onDismiss,
}: PairingQrCardProps) {
    const t = useAccountText();
    const browserOrigin = typeof window !== 'undefined' ? window.location.origin : 'https://localhost:8000';
    const isLoopbackBrowser = /^https?:\/\/(localhost|127\.0\.0\.1)(:\d+)?$/i.test(browserOrigin);
    const [serverOrigin, setServerOrigin] = useState(browserOrigin);
    const [showOriginEditor, setShowOriginEditor] = useState(isLoopbackBrowser);
    const [mode, setMode] = useState<'desktop' | 'qr'>(() =>
        platform === 'android' || platform === 'ios' ? 'qr' : 'desktop',
    );
    const [qrDataUrl, setQrDataUrl] = useState<string | null>(null);
    const [qrError, setQrError] = useState(false);

    useEffect(() => {
        setMode(platform === 'android' || platform === 'ios' ? 'qr' : 'desktop');
    }, [platform]);

    const normalizedOrigin = normalizePairingOrigin(serverOrigin) || normalizePairingOrigin(browserOrigin);
    const deepLink = buildPairingDeepLink(normalizedOrigin, pairingCode);
    const connectCommand = `roxifile-mesh-agent connect "${deepLink}" --folder ~/RoxiFile`;
    const appCommand = 'roxifile-mesh-agent app';

    useEffect(() => {
        if (mode !== 'qr') return;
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
                if (active) setQrDataUrl(url);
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
    }, [deepLink, mode]);

    return (
        <div
            role="status"
            data-pairing-link-card
            className={compact ? 'space-y-3.5 text-sm' : 'space-y-4 rounded-xl border bg-card p-4 text-sm shadow-xs'}
        >
            <div className="flex flex-wrap items-start justify-between gap-2">
                <div className="min-w-0 space-y-0.5">
                    <div className="flex items-center gap-2 font-semibold">
                        <Link2 className="size-4 shrink-0 text-primary" aria-hidden="true" />
                        <span>
                            {t('Pairing link ready (expires in 10 min)', 'لینک اتصال آماده است (اعتبار ۱۰ دقیقه)')}
                        </span>
                    </div>
                    <p className="text-xs text-muted-foreground">
                        {t(
                            'Copy this one-time link and paste it into the RoxiFile client on your device.',
                            'این لینک یک‌بارمصرف را کپی کنید و در کلاینت RoxiFile روی دستگاه خود وارد کنید.',
                        )}
                    </p>
                </div>
                {onDismiss && !compact && (
                    <Button type="button" variant="ghost" size="sm" onClick={onDismiss}>
                        {t('Dismiss', 'بستن')}
                    </Button>
                )}
            </div>

            <div className="space-y-2 rounded-xl border border-primary/25 bg-primary/5 p-3">
                <div className="flex flex-wrap items-center justify-between gap-2">
                    <span className="text-xs font-medium text-foreground">
                        {t('One-time pairing link', 'لینک اتصال یک‌بارمصرف')}
                    </span>
                    <div className="flex items-center gap-1.5">
                        <Button type="button" size="sm" data-copy-pairing-link onClick={() => onCopy(deepLink)}>
                            {copiedValue === deepLink ? (
                                <Check className="size-3.5" aria-hidden="true" />
                            ) : (
                                <Link2 className="size-3.5" aria-hidden="true" />
                            )}
                            {copiedValue === deepLink ? t('Copied', 'کپی شد') : t('Copy link', 'کپی لینک')}
                        </Button>
                        <Button type="button" variant="outline" size="sm" onClick={() => onCopy(pairingCode)}>
                            {copiedValue === pairingCode ? (
                                <Check className="size-3.5" aria-hidden="true" />
                            ) : (
                                <Copy className="size-3.5" aria-hidden="true" />
                            )}
                            {copiedValue === pairingCode ? t('Copied', 'کپی شد') : t('Code', 'کپی کد')}
                        </Button>
                    </div>
                </div>
                <p
                    dir="ltr"
                    data-pairing-deep-link
                    className="break-all rounded-lg border bg-background px-2.5 py-2 font-mono text-[11px] text-foreground"
                >
                    {deepLink}
                </p>
            </div>

            <SegmentedControl
                className="w-full"
                aria-label={t('Connection method', 'روش اتصال دستگاه')}
                value={mode}
                onValueChange={(next) => {
                    if (next === 'desktop' || next === 'qr') setMode(next);
                }}
            >
                <SegmentedControlItem value="desktop" className="flex-1 gap-1.5" data-pairing-mode="desktop">
                    <Monitor className="size-3.5" aria-hidden="true" />
                    {t('Desktop (Linux / Win / Mac)', 'دسکتاپ')}
                </SegmentedControlItem>
                <SegmentedControlItem value="qr" className="flex-1 gap-1.5" data-pairing-mode="qr">
                    <QrCode className="size-3.5" aria-hidden="true" />
                    {t('Android / QR', 'اندروید / QR')}
                </SegmentedControlItem>
            </SegmentedControl>

            {mode === 'desktop' ? (
                <div className="space-y-2.5">
                    <div className="space-y-1.5 rounded-xl border bg-muted/25 p-3">
                        <div className="flex flex-wrap items-center justify-between gap-2">
                            <span className="text-xs font-semibold text-foreground">
                                {t('1. Simple setup window (recommended)', '۱. پنجرهٔ تنظیم ساده (پیشنهادی)')}
                            </span>
                            <Button
                                type="button"
                                variant="outline"
                                size="sm"
                                className="h-7 px-2 text-xs"
                                onClick={() => onCopy(appCommand)}
                            >
                                {copiedValue === appCommand ? (
                                    <Check className="size-3" aria-hidden="true" />
                                ) : (
                                    <Copy className="size-3" aria-hidden="true" />
                                )}
                                {copiedValue === appCommand ? t('Copied', 'کپی شد') : t('Copy', 'کپی')}
                            </Button>
                        </div>
                        <p className="text-xs text-muted-foreground">
                            {t(
                                'Run it, paste the link above, and pick your shared folder.',
                                'باز کنید، لینک بالا را Paste کنید و پوشه اشتراکی را انتخاب کنید.',
                            )}
                        </p>
                        <pre
                            dir="ltr"
                            className="overflow-x-auto rounded-lg border bg-background px-2.5 py-2 font-mono text-[11px]"
                        >
                            {appCommand}
                        </pre>
                    </div>

                    <div className="space-y-1.5 rounded-xl border bg-muted/25 p-3">
                        <div className="flex flex-wrap items-center justify-between gap-2">
                            <span className="inline-flex items-center gap-1.5 text-xs font-semibold text-foreground">
                                <Terminal className="size-3.5 text-muted-foreground" aria-hidden="true" />
                                {t('2. One-line terminal command', '۲. دستور تک‌خطی ترمینال')}
                            </span>
                            <Button
                                type="button"
                                variant="outline"
                                size="sm"
                                className="h-7 px-2 text-xs"
                                onClick={() => onCopy(connectCommand)}
                            >
                                {copiedValue === connectCommand ? (
                                    <Check className="size-3" aria-hidden="true" />
                                ) : (
                                    <Copy className="size-3" aria-hidden="true" />
                                )}
                                {copiedValue === connectCommand ? t('Copied', 'کپی شد') : t('Copy', 'کپی')}
                            </Button>
                        </div>
                        <pre
                            dir="ltr"
                            className="break-all whitespace-pre-wrap rounded-lg border bg-background px-2.5 py-2 font-mono text-[11px]"
                        >
                            {connectCommand}
                        </pre>
                    </div>
                </div>
            ) : (
                <div className="flex flex-col items-center gap-3 rounded-xl border bg-muted/20 p-4 sm:flex-row sm:items-start">
                    <div className="flex shrink-0 flex-col items-center justify-center rounded-xl border bg-white p-2.5">
                        {qrDataUrl ? (
                            <img
                                src={qrDataUrl}
                                alt={t('RoxiFile device pairing QR code', 'کد QR اتصال دستگاه به RoxiFile')}
                                className="size-36 select-none"
                            />
                        ) : (
                            <div className="flex size-36 items-center justify-center text-center text-xs text-muted-foreground">
                                {qrError
                                    ? t('Could not render QR code.', 'خطا در ساخت تصویر QR.')
                                    : t('Generating QR…', 'در حال ساخت QR...')}
                            </div>
                        )}
                    </div>
                    <div className="min-w-0 space-y-2 text-xs text-muted-foreground">
                        <p className="font-medium text-foreground">
                            {t('Scan with the RoxiFile Android app', 'با اپ اندروید RoxiFile اسکن کنید')}
                        </p>
                        <p>
                            {t(
                                'No manual IP or pairing code typing needed. You can also copy the pairing link above and paste it inside the app.',
                                'نیازی به وارد کردن دستی IP یا کد نیست. همچنین می‌توانید لینک بالا را کپی کرده و در اپ وارد کنید.',
                            )}
                        </p>
                    </div>
                </div>
            )}

            <div className="border-t border-border/60 pt-2">
                {!showOriginEditor ? (
                    <button
                        type="button"
                        onClick={() => setShowOriginEditor(true)}
                        className="inline-flex items-center gap-1.5 text-xs text-muted-foreground hover:text-foreground"
                    >
                        <Settings2 className="size-3.5" aria-hidden="true" />
                        {t('Change server URL', 'تغییر آدرس سرور')}
                    </button>
                ) : (
                    <div className="space-y-1.5">
                        <div className="flex items-center justify-between gap-2">
                            <Label htmlFor="pairing-server-origin" className="text-xs font-medium">
                                {t('Server URL reachable from device', 'آدرس سرور قابل دسترس از دستگاه')}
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
                                    'Tip: localhost/127.0.0.1 only works on this PC. Replace it with your LAN IP or HTTPS domain before connecting from another device.',
                                    'نکته: localhost/127.0.0.1 فقط روی همین سیستم باز می‌شود؛ پیش از اتصال از دستگاه دیگر، IP شبکه محلی یا دامنه HTTPS را وارد کنید.',
                                )}
                            </p>
                        )}
                    </div>
                )}
            </div>
        </div>
    );
}
