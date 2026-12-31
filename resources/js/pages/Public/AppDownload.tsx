import { Head, Link } from '@inertiajs/react';
import { Check, Copy, Download, Laptop, ShieldCheck, Smartphone, Terminal } from 'lucide-react';
import { useState } from 'react';
import PublicHeader from '@/components/account/PublicHeader';
import { Badge } from '@/components/ui/badge';
import { Button, buttonVariants } from '@/components/ui/button';
import { useLocale } from '@/lib/ui-preferences';

interface ClientVariant {
    arch: string;
    filename: string;
    download_url: string;
    sha256_url: string;
    hosted_locally: boolean;
    available: boolean;
    size_bytes: string | null;
    sha256: string | null;
}

interface ClientPlatformItem {
    platform: string;
    supported: boolean;
    available: boolean;
    hosted_locally: boolean;
    install_script_url: string | null;
    download_url: string | null;
    sha256_url: string | null;
    recommended_install_command: string | null;
    default_arch: string | null;
    variants: ClientVariant[];
}

interface Props {
    catalog: {
        origin: string;
        platforms: ClientPlatformItem[];
    };
    app_origin: string;
}

function formatBytes(raw: string | null, locale: 'en' | 'fa'): string {
    if (!raw) return '—';
    const bytes = Number(raw);
    if (!Number.isFinite(bytes) || bytes <= 0) return '—';
    const mb = (bytes / (1024 * 1024)).toFixed(1);
    return locale === 'fa' ? `${mb} مگابایت` : `${mb} MB`;
}

export default function AppDownload({ catalog, app_origin }: Props) {
    const locale = useLocale();
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const [copied, setCopied] = useState<string | null>(null);

    const android = catalog.platforms.find((p) => p.platform === 'android');
    const desktop = catalog.platforms.filter((p) => ['linux', 'macos', 'windows'].includes(p.platform));

    async function copyText(key: string, value: string) {
        try {
            await navigator.clipboard.writeText(value);
            setCopied(key);
            window.setTimeout(() => setCopied((prev) => (prev === key ? null : prev)), 2000);
        } catch {
            // Clipboard permission denied — no-op.
        }
    }

    return (
        <div
            className="flex min-h-dvh flex-col bg-background text-foreground"
            lang={locale}
            dir={locale === 'fa' ? 'rtl' : 'ltr'}
        >
            <Head title={t('Download RoxiFile App', 'دانلود اپلیکیشن RoxiFile')} />
            <PublicHeader />

            <main className="page-gutter mx-auto flex w-full max-w-5xl flex-1 flex-col gap-8 py-8 sm:py-12">
                <section className="space-y-4">
                    <Badge
                        variant="outline"
                        className="border-emerald-500/30 bg-emerald-500/10 text-emerald-700 dark:text-emerald-300"
                    >
                        <ShieldCheck className="me-1 size-3.5" aria-hidden="true" />
                        {t('Free · Standalone · Zero Server Lock-In', 'رایگان · مستقل · بدون اجبار ساخت حساب')}
                    </Badge>
                    <h1 className="text-2xl font-semibold tracking-tight sm:text-3xl">
                        {t('RoxiFile for Android & Desktop Mesh', 'RoxiFile برای اندروید و دسکتاپ Mesh')}
                    </h1>
                    <p className="max-w-2xl text-sm leading-7 text-muted-foreground">
                        {t(
                            'Connect your personal Telegram drives, play music with offline playlists, back up photos, and protect files with ROXIF001 encryption directly on your device — free without requiring an account.',
                            'درایوهای شخصی تلگرام را مستقیم روی گوشی متصل کنید، موسیقی را آفلاین پخش کنید، از گالری بکاپ بگیرید و فایل‌ها را با رمزنگاری ROXIF001 محافظت کنید — کاملاً رایگان و بدون نیاز به ساخت حساب.',
                        )}
                    </p>
                </section>

                <section className="space-y-4 rounded-2xl border border-border/80 bg-card p-5 shadow-xs">
                    <div className="flex flex-wrap items-center justify-between gap-2">
                        <div className="flex items-center gap-2.5">
                            <Smartphone className="size-5 text-emerald-600 dark:text-emerald-400" aria-hidden="true" />
                            <h2 className="text-lg font-semibold">
                                {t('Android (Direct Signed APK)', 'اندروید (نصب مستقیم APK امضاشده)')}
                            </h2>
                        </div>
                        <Badge variant={android?.available ? 'default' : 'secondary'}>
                            {android?.available
                                ? t('Ready to download', 'آمادهٔ دانلود')
                                : t('Pending APK upload', 'در انتظار بارگذاری APK')}
                        </Badge>
                    </div>

                    {android && android.variants.length > 0 ? (
                        <div className="grid gap-3 sm:grid-cols-2">
                            {android.variants.map((variant) => (
                                <div
                                    key={variant.arch}
                                    className="flex flex-col justify-between gap-3 rounded-xl border border-border/75 bg-background/60 p-4"
                                >
                                    <div className="space-y-1">
                                        <div className="flex items-center justify-between gap-2">
                                            <span className="font-mono text-sm font-semibold">{variant.arch}</span>
                                            <span className="text-xs text-muted-foreground">
                                                {formatBytes(variant.size_bytes, locale)}
                                            </span>
                                        </div>
                                        <p className="truncate font-mono text-xs text-muted-foreground">
                                            {variant.filename}
                                        </p>
                                        {variant.sha256 && (
                                            <div className="flex items-center gap-1.5 pt-1">
                                                <code
                                                    dir="ltr"
                                                    className="max-w-[220px] truncate rounded bg-muted px-1.5 py-0.5 text-[10px]"
                                                >
                                                    {variant.sha256}
                                                </code>
                                                <Button
                                                    type="button"
                                                    size="icon"
                                                    variant="ghost"
                                                    className="size-6"
                                                    onClick={() =>
                                                        void copyText(`sha-${variant.arch}`, variant.sha256 ?? '')
                                                    }
                                                    aria-label={t('Copy SHA-256 checksum', 'کپی هش SHA-256')}
                                                >
                                                    {copied === `sha-${variant.arch}` ? (
                                                        <Check className="size-3 text-emerald-600" />
                                                    ) : (
                                                        <Copy className="size-3" />
                                                    )}
                                                </Button>
                                            </div>
                                        )}
                                    </div>
                                    <div className="flex flex-wrap items-center gap-2">
                                        {variant.available ? (
                                            <a href={variant.download_url} className={buttonVariants({ size: 'sm' })}>
                                                <Download aria-hidden="true" />
                                                {t('Download APK', 'دانلود APK')}
                                            </a>
                                        ) : (
                                            <Button size="sm" disabled>
                                                {t('Unavailable yet', 'هنوز بارگذاری نشده')}
                                            </Button>
                                        )}
                                        {variant.available && (
                                            <a
                                                href={variant.sha256_url}
                                                className={buttonVariants({ size: 'sm', variant: 'outline' })}
                                            >
                                                SHA-256
                                            </a>
                                        )}
                                    </div>
                                </div>
                            ))}
                        </div>
                    ) : (
                        <p className="text-sm text-muted-foreground">
                            {t(
                                'Android APK packages are not yet hosted on this server.',
                                'بسته‌های APK اندروید هنوز روی این سرور قرار نگرفته‌اند.',
                            )}
                        </p>
                    )}

                    <p className="text-xs leading-6 text-muted-foreground">
                        {t(
                            `Verify the SHA-256 checksum before installing. After install, connect directly to ${app_origin} only if you want sharing, workspaces, or cross-device sync.`,
                            `پیش از نصب، هش SHA-256 را بررسی کنید. پس از نصب، تنها در صورت نیاز به اشتراک‌گذاری، فضاهای کاری یا همگام‌سازی می‌توانید به ${app_origin} متصل شوید.`,
                        )}
                    </p>
                </section>

                <section className="space-y-4">
                    <div className="flex items-center gap-2">
                        <Laptop className="size-4 text-muted-foreground" aria-hidden="true" />
                        <h2 className="text-base font-semibold">
                            {t('Desktop & Server Mesh Agent', 'کلاینت دسکتاپ و سرور Mesh')}
                        </h2>
                    </div>
                    <div className="grid gap-3 md:grid-cols-3">
                        {desktop.map((item) => (
                            <div
                                key={item.platform}
                                className="flex flex-col justify-between gap-3 rounded-xl border border-border/75 bg-card p-4"
                            >
                                <div className="space-y-2">
                                    <div className="flex items-center justify-between gap-2">
                                        <span className="text-sm font-semibold capitalize">{item.platform}</span>
                                        <Badge variant="outline" className="text-[11px]">
                                            {item.available
                                                ? t('Available', 'در دسترس')
                                                : t('Script ready', 'اسکریپت آماده')}
                                        </Badge>
                                    </div>
                                    {item.recommended_install_command && (
                                        <div className="flex items-start gap-1.5 rounded-lg bg-muted/60 p-2">
                                            <Terminal className="mt-0.5 size-3.5 shrink-0 text-muted-foreground" />
                                            <code dir="ltr" className="break-all text-[11px] leading-relaxed">
                                                {item.recommended_install_command}
                                            </code>
                                        </div>
                                    )}
                                </div>
                                {item.recommended_install_command && (
                                    <Button
                                        type="button"
                                        size="sm"
                                        variant="outline"
                                        onClick={() =>
                                            void copyText(item.platform, item.recommended_install_command ?? '')
                                        }
                                    >
                                        {copied === item.platform ? (
                                            <>
                                                <Check className="size-3.5 text-emerald-600" />
                                                {t('Copied', 'کپی شد')}
                                            </>
                                        ) : (
                                            <>
                                                <Copy className="size-3.5" />
                                                {t('Copy command', 'کپی دستور')}
                                            </>
                                        )}
                                    </Button>
                                )}
                            </div>
                        ))}
                    </div>
                </section>

                <footer className="flex flex-wrap items-center justify-between gap-3 border-t border-border/60 pt-5 text-xs text-muted-foreground">
                    <span>
                        {t(
                            'RoxiFile is a Bring Your Own Storage (BYOS) personal cloud. Free Launch Mode is active.',
                            'RoxiFile یک فضای ابری شخصی BYOS است. حالت انتشار رایگان فعال است.',
                        )}
                    </span>
                    <div className="flex items-center gap-4">
                        <Link href="/privacy" className="hover:text-foreground">
                            {t('Security & Privacy', 'امنیت و حریم خصوصی')}
                        </Link>
                        <Link href="/login" className="hover:text-foreground">
                            {t('Sign in', 'ورود')}
                        </Link>
                    </div>
                </footer>
            </main>
        </div>
    );
}
