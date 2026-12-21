import {
    Check,
    Copy,
    Download,
    ExternalLink,
    Laptop,
    Link2,
    Monitor,
    QrCode,
    RotateCcw,
    Server,
    Settings2,
    Smartphone,
    Terminal,
} from 'lucide-react';
import QRCode from 'qrcode';
import { useEffect, useState } from 'react';
import { useAccountText } from '@/components/account/AccountFields';
import { Button, buttonVariants } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { SegmentedControl, SegmentedControlItem } from '@/components/ui/segmented-control';
import {
    buildClientDownloadUrl,
    buildConnectCommand,
    buildInstallAndConnectCommand,
    buildInstallCommand,
    buildPairingDeepLink,
    normalizeClientPlatform,
    normalizePairingOrigin,
    type ClientDownloadsCatalog,
    type ClientPlatformSlug,
} from '@/lib/pairing-link';

interface PairingQrCardProps {
    pairingCode: string;
    platform?: string;
    clients?: ClientDownloadsCatalog;
    compact?: boolean;
    copiedValue: string | null;
    onCopy: (text: string) => void;
    onDismiss?: () => void;
}

export function PairingQrCard({
    pairingCode,
    platform,
    clients,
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
    const [selectedPlatform, setSelectedPlatform] = useState<ClientPlatformSlug>(() =>
        normalizeClientPlatform(platform),
    );
    const [qrDataUrl, setQrDataUrl] = useState<string | null>(null);
    const [qrError, setQrError] = useState(false);

    useEffect(() => {
        setSelectedPlatform(normalizeClientPlatform(platform));
    }, [platform]);

    const normalizedOrigin = normalizePairingOrigin(serverOrigin) || normalizePairingOrigin(browserOrigin);
    const deepLink = buildPairingDeepLink(normalizedOrigin, pairingCode);
    const platformInfo = clients?.platforms.find((p) => p.platform === selectedPlatform);
    const installOnlyCommand = buildInstallCommand(normalizedOrigin, selectedPlatform);
    const installAndConnectCommand = buildInstallAndConnectCommand(normalizedOrigin, selectedPlatform, deepLink);
    const connectCommand = buildConnectCommand(selectedPlatform, deepLink);
    const appCommand = selectedPlatform === 'windows' ? 'roxifile-mesh-agent.exe app' : 'roxifile-mesh-agent app';
    const primaryDownloadUrl = buildClientDownloadUrl(
        normalizedOrigin,
        selectedPlatform,
        platformInfo?.default_arch ?? undefined,
    );
    const secondaryAndroidVariant =
        selectedPlatform === 'android'
            ? platformInfo?.variants.find((v) => v.arch === 'armeabi-v7a' && v.available)
            : undefined;

    useEffect(() => {
        if (selectedPlatform !== 'android') return;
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
    }, [deepLink, selectedPlatform]);

    const isDesktop = selectedPlatform === 'linux' || selectedPlatform === 'windows' || selectedPlatform === 'macos';
    const downloadLabel =
        selectedPlatform === 'windows'
            ? t('Download Windows (.zip/.exe)', 'دانلود کلاینت ویندوز')
            : selectedPlatform === 'macos'
              ? t('Download macOS package', 'دانلود کلاینت مک')
              : t('Download Linux package', 'دانلود کلاینت لینوکس');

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
                            'Choose your device OS below to install and connect in one step.',
                            'سیستم‌عامل دستگاه خود را انتخاب کنید تا در یک مرحله نصب و متصل شود.',
                        )}
                    </p>
                </div>
                {onDismiss && !compact && (
                    <Button type="button" variant="ghost" size="sm" onClick={onDismiss}>
                        {t('Dismiss', 'بستن')}
                    </Button>
                )}
            </div>

            <SegmentedControl
                className="grid w-full grid-cols-5"
                aria-label={t('Client platform', 'سیستم‌عامل کلاینت')}
                value={selectedPlatform}
                onValueChange={(next) => {
                    if (
                        next === 'linux' ||
                        next === 'windows' ||
                        next === 'macos' ||
                        next === 'android' ||
                        next === 'ios'
                    ) {
                        setSelectedPlatform(next);
                    }
                }}
            >
                <SegmentedControlItem value="linux" className="gap-1 px-1.5 text-[11px]" data-pairing-os="linux">
                    <Server className="hidden size-3 sm:inline" aria-hidden="true" />
                    Linux
                </SegmentedControlItem>
                <SegmentedControlItem value="windows" className="gap-1 px-1.5 text-[11px]" data-pairing-os="windows">
                    <Monitor className="hidden size-3 sm:inline" aria-hidden="true" />
                    Win
                </SegmentedControlItem>
                <SegmentedControlItem value="macos" className="gap-1 px-1.5 text-[11px]" data-pairing-os="macos">
                    <Laptop className="hidden size-3 sm:inline" aria-hidden="true" />
                    Mac
                </SegmentedControlItem>
                <SegmentedControlItem value="android" className="gap-1 px-1.5 text-[11px]" data-pairing-os="android">
                    <Smartphone className="hidden size-3 sm:inline" aria-hidden="true" />
                    Android
                </SegmentedControlItem>
                <SegmentedControlItem value="ios" className="gap-1 px-1.5 text-[11px]" data-pairing-os="ios">
                    iOS
                </SegmentedControlItem>
            </SegmentedControl>

            {isDesktop && installAndConnectCommand && (
                <div className="space-y-2.5">
                    <div
                        data-install-connect-cmd
                        className="space-y-2 rounded-xl border border-primary/25 bg-primary/5 p-3"
                    >
                        <div className="flex flex-wrap items-center justify-between gap-2">
                            <span className="text-xs font-semibold text-foreground">
                                {selectedPlatform === 'windows'
                                    ? t('1. Install & connect (PowerShell)', '۱. نصب و اتصال یک‌مرحله‌ای (PowerShell)')
                                    : t('1. Install & connect (Terminal)', '۱. نصب و اتصال یک‌مرحله‌ای (ترمینال)')}
                            </span>
                            <Button
                                type="button"
                                size="sm"
                                className="h-7 px-2.5 text-xs"
                                onClick={() => onCopy(installAndConnectCommand)}
                            >
                                {copiedValue === installAndConnectCommand ? (
                                    <Check className="size-3.5" aria-hidden="true" />
                                ) : (
                                    <Copy className="size-3.5" aria-hidden="true" />
                                )}
                                {copiedValue === installAndConnectCommand ? t('Copied', 'کپی شد') : t('Copy', 'کپی')}
                            </Button>
                        </div>
                        <pre
                            dir="ltr"
                            className="break-all whitespace-pre-wrap rounded-lg border bg-background px-2.5 py-2 font-mono text-[11px] text-foreground"
                        >
                            {installAndConnectCommand}
                        </pre>
                        {installOnlyCommand && (
                            <div className="flex flex-wrap items-center justify-between gap-2 border-t border-primary/15 pt-2 text-xs">
                                <span className="text-muted-foreground">
                                    {t('Install client only:', 'فقط نصب کلاینت:')}{' '}
                                    <code dir="ltr" className="font-mono text-[10px] text-foreground">
                                        {installOnlyCommand}
                                    </code>
                                </span>
                                <div className="flex flex-wrap items-center gap-1.5">
                                    <Button
                                        type="button"
                                        variant="ghost"
                                        size="sm"
                                        className="h-6 px-2 text-[11px]"
                                        onClick={() => onCopy(installOnlyCommand)}
                                    >
                                        {copiedValue === installOnlyCommand ? (
                                            <Check className="size-3" aria-hidden="true" />
                                        ) : (
                                            <Copy className="size-3" aria-hidden="true" />
                                        )}
                                        {copiedValue === installOnlyCommand ? t('Copied', 'کپی شد') : t('Copy', 'کپی')}
                                    </Button>
                                    {primaryDownloadUrl && platformInfo?.available && (
                                        <a
                                            href={primaryDownloadUrl}
                                            className={buttonVariants({
                                                variant: 'outline',
                                                size: 'sm',
                                                className: 'h-6 gap-1 px-2 text-[11px]',
                                            })}
                                        >
                                            <Download className="size-3" aria-hidden="true" />
                                            {downloadLabel}
                                        </a>
                                    )}
                                </div>
                            </div>
                        )}
                        {clients && platformInfo && !platformInfo.available && (
                            <p className="text-[11px] text-amber-700 dark:text-amber-300">
                                {t(
                                    'No prebuilt package is uploaded on this server yet for this OS. Contact the server admin to publish it under ROXIFILE_CLIENTS_DIR or set ROXIFILE_CLIENT_RELEASE_BASE_URL.',
                                    'هنوز فایل نصبی این سیستم‌عامل روی سرور قرار نگرفته است. اگر روی این دستگاه از قبل نصب است از گزینه‌های زیر استفاده کنید.',
                                )}
                            </p>
                        )}
                    </div>

                    <div className="grid gap-2 sm:grid-cols-2">
                        <div className="space-y-1.5 rounded-xl border bg-muted/25 p-3">
                            <div className="flex items-center justify-between gap-2">
                                <span className="text-xs font-semibold text-foreground">
                                    {t('2. Open setup window', '۲. پنجره تنظیم ساده')}
                                </span>
                                <Button
                                    type="button"
                                    variant="outline"
                                    size="sm"
                                    className="h-6 px-2 text-[11px]"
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
                            <p className="text-[11px] text-muted-foreground">
                                {t(
                                    'Already installed? Run this, then paste the link below inside it.',
                                    'اگر قبلاً نصب کرده‌اید، این را بزنید و لینک پایین را داخلش پیست کنید.',
                                )}
                            </p>
                            <pre
                                dir="ltr"
                                className="overflow-x-auto rounded-lg border bg-background px-2 py-1.5 font-mono text-[11px]"
                            >
                                {appCommand}
                            </pre>
                        </div>

                        <div className="space-y-1.5 rounded-xl border bg-muted/25 p-3">
                            <div className="flex items-center justify-between gap-2">
                                <span className="inline-flex items-center gap-1 text-xs font-semibold text-foreground">
                                    <Terminal className="size-3.5 text-muted-foreground" aria-hidden="true" />
                                    {t('3. Already installed CLI', '۳. اتصال مستقیم (اگر نصب است)')}
                                </span>
                                <Button
                                    type="button"
                                    variant="outline"
                                    size="sm"
                                    className="h-6 px-2 text-[11px]"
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
                                className="break-all whitespace-pre-wrap rounded-lg border bg-background px-2 py-1.5 font-mono text-[10px]"
                            >
                                {connectCommand}
                            </pre>
                        </div>
                    </div>
                </div>
            )}

            {selectedPlatform === 'android' && (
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
                                <QrCode className="me-1 size-4" aria-hidden="true" />
                                {qrError
                                    ? t('Could not render QR code.', 'خطا در ساخت تصویر QR.')
                                    : t('Generating QR…', 'در حال ساخت QR...')}
                            </div>
                        )}
                    </div>
                    <div className="min-w-0 flex-1 space-y-2.5 text-xs text-muted-foreground">
                        <p className="font-semibold text-foreground">
                            {t('Scan with the RoxiFile Android app', 'با اپ اندروید RoxiFile اسکن کنید')}
                        </p>
                        <p>
                            {t(
                                'Install the Android APK first, then scan this QR code or tap "Open in app".',
                                'ابتدا فایل APK اندروید را نصب کنید، سپس این کد QR را اسکن کنید یا دکمه «باز کردن در اپ» را بزنید.',
                            )}
                        </p>
                        <div className="flex flex-wrap gap-2">
                            {primaryDownloadUrl && (
                                <a
                                    href={primaryDownloadUrl}
                                    data-android-apk-download
                                    className={buttonVariants({ size: 'sm', className: 'h-8 gap-1.5 text-xs' })}
                                >
                                    <Download className="size-3.5" aria-hidden="true" />
                                    {t('Download Android APK', 'دانلود APK اندروید')}
                                </a>
                            )}
                            {secondaryAndroidVariant && (
                                <a
                                    href={secondaryAndroidVariant.download_url}
                                    className={buttonVariants({
                                        variant: 'outline',
                                        size: 'sm',
                                        className: 'h-8 gap-1.5 text-xs',
                                    })}
                                >
                                    <Download className="size-3.5" aria-hidden="true" />
                                    {t('APK (armeabi-v7a)', 'نسخه ۳۲ بیتی (armeabi-v7a)')}
                                </a>
                            )}
                            <a
                                href={deepLink}
                                className={buttonVariants({
                                    variant: 'outline',
                                    size: 'sm',
                                    className: 'h-8 gap-1.5 text-xs',
                                })}
                            >
                                <ExternalLink className="size-3.5" aria-hidden="true" />
                                {t('Open in app', 'باز کردن در اپ')}
                            </a>
                        </div>
                        {clients && platformInfo && !platformInfo.available && (
                            <p className="text-[11px] text-amber-700 dark:text-amber-300">
                                {t(
                                    'The Android APK has not been uploaded to this server yet.',
                                    'فایل APK اندروید هنوز روی این سرور قرار نگرفته است.',
                                )}
                            </p>
                        )}
                    </div>
                </div>
            )}

            {selectedPlatform === 'ios' && (
                <div className="space-y-1.5 rounded-xl border border-amber-500/30 bg-amber-500/10 p-3.5 text-xs">
                    <p className="font-semibold text-foreground">
                        {t('Native iOS Mesh app is not released yet', 'اپ بومی iOS برای شبکه Mesh هنوز منتشر نشده')}
                    </p>
                    <p className="text-muted-foreground">
                        {t(
                            'Use the RoxiFile web app (Add to Home Screen / PWA) on iPhone or iPad for now, or pair a Linux, Windows, macOS, or Android device.',
                            'فعلاً می‌توانید از نسخه وب / PWA روی آیفون یا آیپد استفاده کنید و برای اتصال دستگاه جدید از لینوکس، ویندوز، مک یا اندروید استفاده نمایید.',
                        )}
                    </p>
                </div>
            )}

            <div className="space-y-1.5 rounded-xl border bg-muted/20 p-3">
                <div className="flex flex-wrap items-center justify-between gap-2">
                    <div className="min-w-0">
                        <span className="text-xs font-medium text-foreground">
                            {t('One-time pairing link', 'لینک اتصال یک‌بارمصرف')}
                        </span>
                        <p className="text-[11px] text-amber-700 dark:text-amber-300">
                            {t(
                                'Paste inside the RoxiFile client app — do not run directly in terminal.',
                                'داخل اپ RoxiFile پیست کنید — مستقیم در ترمینال اجرا نکنید.',
                            )}
                        </p>
                    </div>
                    <div className="flex flex-wrap items-center gap-1.5">
                        <a
                            href={deepLink}
                            className={buttonVariants({
                                variant: 'outline',
                                size: 'sm',
                                className: 'h-7 gap-1 px-2 text-xs',
                            })}
                        >
                            <ExternalLink className="size-3" aria-hidden="true" />
                            {t('Open in app', 'باز کردن در اپ')}
                        </a>
                        <Button
                            type="button"
                            size="sm"
                            variant="outline"
                            className="h-7 px-2 text-xs"
                            data-copy-pairing-link
                            onClick={() => onCopy(deepLink)}
                        >
                            {copiedValue === deepLink ? (
                                <Check className="size-3.5" aria-hidden="true" />
                            ) : (
                                <Link2 className="size-3.5" aria-hidden="true" />
                            )}
                            {copiedValue === deepLink ? t('Copied', 'کپی شد') : t('Copy link', 'کپی لینک')}
                        </Button>
                        <Button
                            type="button"
                            variant="outline"
                            size="sm"
                            className="h-7 px-2 text-xs"
                            onClick={() => onCopy(pairingCode)}
                        >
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
