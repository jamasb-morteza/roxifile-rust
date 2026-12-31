import { Head, Link } from '@inertiajs/react';
import { Download, ExternalLink, FileText, Folder, Lock, ShieldCheck, Smartphone } from 'lucide-react';
import { type FormEvent, useState } from 'react';
import PublicHeader from '@/components/account/PublicHeader';
import { Badge } from '@/components/ui/badge';
import { Button, buttonVariants } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { mutate } from '@/lib/catalog-ui';
import { useLocale } from '@/lib/ui-preferences';

interface SharePreview {
    status: 'ready' | 'password_required' | 'payment_required' | 'requires_auth' | 'restricted' | 'revoked' | 'expired';
    token: string;
    share_id: string | null;
    target_kind: string | null;
    display_name: string | null;
    size_bytes: string | null;
    mime_type: string | null;
    is_protected: boolean;
    has_password: boolean;
    allow_download: boolean;
    remaining_downloads: number | null;
    expires_at_unix: string | null;
    deep_link_uri: string | null;
    paywall?: {
        offer_id: string;
        slug: string;
        offer_kind: string;
        title: string;
        market: string;
        currency: string;
        price_minor: number;
        formatted_price: string;
        platform_fee_bps: number;
    } | null;
}

interface Props {
    preview: SharePreview;
    app_download_url: string;
    android_apk_available: boolean;
    android_download_url: string | null;
}

function formatSize(raw: string | null, locale: 'en' | 'fa'): string {
    if (!raw) return '';
    const bytes = Number(raw);
    if (!Number.isFinite(bytes) || bytes < 0) return '';
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
    if (bytes < 1024 * 1024 * 1024) {
        return locale === 'fa'
            ? `${(bytes / (1024 * 1024)).toFixed(1)} مگابایت`
            : `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
    }
    return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

export default function ShareLinkPage({
    preview,
    app_download_url,
    android_apk_available,
    android_download_url,
}: Props) {
    const locale = useLocale();
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const [password, setPassword] = useState('');
    const [checking, setChecking] = useState(false);
    const [error, setError] = useState<string | null>(null);
    const [unlocked, setUnlocked] = useState<{
        id: string;
        target_kind: string;
        allow_download: boolean;
        download_count: number;
        max_downloads: number | null;
    } | null>(null);

    async function handleUnlock(event: FormEvent) {
        event.preventDefault();
        setChecking(true);
        setError(null);
        try {
            const res = (await mutate(`/sharing/public/links/${encodeURIComponent(preview.token)}/access`, 'POST', {
                password,
                consume_download: false,
            })) as {
                id: string;
                target_kind: string;
                allow_download: boolean;
                download_count: number;
                max_downloads: number | null;
            };
            setUnlocked(res);
        } catch {
            setError(t('Password is incorrect or link is unavailable.', 'رمز عبور نادرست است یا لینک در دسترس نیست.'));
        } finally {
            setChecking(false);
        }
    }

    const isUnavailable = preview.status === 'revoked' || preview.status === 'expired';
    const isFolder = preview.target_kind === 'directory' || unlocked?.target_kind === 'directory';

    return (
        <div
            className="flex min-h-dvh flex-col bg-background text-foreground"
            lang={locale}
            dir={locale === 'fa' ? 'rtl' : 'ltr'}
        >
            <Head
                title={
                    preview.display_name
                        ? `${preview.display_name} · RoxiFile`
                        : t('Shared item · RoxiFile', 'مورد اشتراکی · RoxiFile')
                }
            />
            <PublicHeader />

            <main className="page-gutter mx-auto flex w-full max-w-2xl flex-1 flex-col justify-center gap-6 py-10">
                <section className="space-y-5 rounded-2xl border border-border/80 bg-card p-6 shadow-xs">
                    <div className="flex items-start justify-between gap-3">
                        <div className="flex items-center gap-3">
                            <div className="flex size-11 shrink-0 items-center justify-center rounded-xl bg-muted">
                                {preview.status === 'password_required' && !unlocked ? (
                                    <Lock className="size-5 text-amber-600 dark:text-amber-400" aria-hidden="true" />
                                ) : isFolder ? (
                                    <Folder className="size-5 text-sky-600 dark:text-sky-400" aria-hidden="true" />
                                ) : (
                                    <FileText
                                        className="size-5 text-emerald-600 dark:text-emerald-400"
                                        aria-hidden="true"
                                    />
                                )}
                            </div>
                            <div className="min-w-0">
                                <h1 className="truncate text-lg font-semibold">
                                    {preview.display_name
                                        ? preview.display_name
                                        : preview.status === 'payment_required'
                                          ? preview.paywall?.title || t('Paid creator content', 'محتوای پولی سازنده')
                                          : preview.status === 'password_required'
                                            ? t('Password-protected share', 'لینک محافظت‌شده با رمز عبور')
                                            : preview.status === 'requires_auth'
                                              ? t('Sign in required', 'نیاز به ورود به حساب')
                                              : preview.status === 'restricted'
                                                ? t('Restricted share', 'اشتراک محدودشده')
                                                : preview.status === 'revoked'
                                                  ? t('Share link revoked', 'این لینک لغو شده است')
                                                  : t('Share link expired', 'مهلت این لینک به پایان رسیده')}
                                </h1>
                                <p className="text-xs text-muted-foreground">
                                    {preview.size_bytes
                                        ? formatSize(preview.size_bytes, locale)
                                        : preview.status === 'payment_required'
                                          ? t(
                                                'File details unlock after purchase.',
                                                'جزئیات فایل پس از خرید نمایش داده می‌شود.',
                                            )
                                          : preview.status === 'password_required'
                                            ? t(
                                                  'Metadata is hidden until unlocked.',
                                                  'جزئیات فایل تا زمان وارد کردن رمز مخفی است.',
                                              )
                                            : t('Shared via RoxiFile BYOS Cloud', 'اشتراک‌گذاری‌شده با RoxiFile')}
                                </p>
                            </div>
                        </div>
                        {preview.is_protected && (
                            <Badge
                                variant="outline"
                                className="shrink-0 border-emerald-500/30 bg-emerald-500/10 text-emerald-700 dark:text-emerald-300"
                            >
                                <ShieldCheck className="me-1 size-3.5" aria-hidden="true" />
                                ROXIF001 E2EE
                            </Badge>
                        )}
                    </div>

                    {preview.status === 'payment_required' && preview.paywall && (
                        <div className="space-y-3 rounded-xl border border-emerald-500/25 bg-emerald-500/5 p-4">
                            <div className="flex items-center justify-between gap-2 text-sm">
                                <span className="font-medium">{preview.paywall.title}</span>
                                <Badge variant="secondary" className="tabular-nums">
                                    {preview.paywall.formatted_price}
                                </Badge>
                            </div>
                            <Link
                                href={`/packs/${preview.paywall.slug}`}
                                className={buttonVariants({ className: 'w-full' })}
                            >
                                {t(
                                    `View creator pack (${preview.paywall.formatted_price})`,
                                    `مشاهده و خرید بسته (${preview.paywall.formatted_price})`,
                                )}
                            </Link>
                        </div>
                    )}

                    {preview.status === 'password_required' && !unlocked && (
                        <form onSubmit={(e) => void handleUnlock(e)} className="space-y-3">
                            <Input
                                type="password"
                                value={password}
                                onChange={(e) => setPassword(e.target.value)}
                                placeholder={t('Enter share password', 'رمز عبور لینک را وارد کنید')}
                                required
                                autoComplete="off"
                            />
                            {error && <p className="text-xs text-destructive">{error}</p>}
                            <Button type="submit" disabled={checking} className="w-full">
                                {checking ? t('Verifying…', 'در حال بررسی…') : t('Unlock share', 'باز کردن لینک')}
                            </Button>
                        </form>
                    )}

                    {unlocked && (
                        <div className="rounded-xl border border-emerald-500/25 bg-emerald-500/5 p-3 text-xs text-foreground">
                            {t(
                                'Share password verified. Open in the RoxiFile app or sign in to save this item to your library.',
                                'رمز عبور تأیید شد. برای مشاهده یا ذخیره در کتابخانه، از اپ RoxiFile یا ورود وب استفاده کنید.',
                            )}
                        </div>
                    )}

                    {preview.status === 'requires_auth' && (
                        <Link href="/login" className={buttonVariants({ className: 'w-full' })}>
                            {t('Sign in to access', 'ورود برای دسترسی')}
                        </Link>
                    )}

                    {!isUnavailable && (preview.status === 'ready' || unlocked) && (
                        <div className="flex flex-wrap gap-2">
                            {preview.deep_link_uri && (
                                <a href={preview.deep_link_uri} className={buttonVariants({ className: 'flex-1' })}>
                                    <ExternalLink aria-hidden="true" />
                                    {t('Open in RoxiFile App', 'باز کردن در اپ RoxiFile')}
                                </a>
                            )}
                            <Link href={app_download_url} className={buttonVariants({ variant: 'outline' })}>
                                <Smartphone aria-hidden="true" />
                                {t('Get the App', 'دانلود اپ')}
                            </Link>
                            {android_apk_available && android_download_url && (
                                <a href={android_download_url} className={buttonVariants({ variant: 'outline' })}>
                                    <Download aria-hidden="true" />
                                    APK
                                </a>
                            )}
                        </div>
                    )}

                    {isUnavailable && (
                        <Link
                            href={app_download_url}
                            className={buttonVariants({ variant: 'outline', className: 'w-full' })}
                        >
                            <Smartphone aria-hidden="true" />
                            {t('Try RoxiFile free on Android', 'استفاده رایگان از RoxiFile روی اندروید')}
                        </Link>
                    )}

                    {preview.remaining_downloads !== null && !isUnavailable && (
                        <p className="text-xs text-muted-foreground">
                            {t(
                                `Remaining downloads: ${preview.remaining_downloads}`,
                                `دانلودهای باقی‌مانده: ${preview.remaining_downloads}`,
                            )}
                        </p>
                    )}
                </section>
            </main>
        </div>
    );
}
