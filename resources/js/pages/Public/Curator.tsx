import { Head, Link } from '@inertiajs/react';
import { BadgeCheck, Disc3, ExternalLink, Heart, Lock, Smartphone, Users } from 'lucide-react';
import { useState } from 'react';
import PublicHeader from '@/components/account/PublicHeader';
import { Badge } from '@/components/ui/badge';
import { Button, buttonVariants } from '@/components/ui/button';
import { useLocale } from '@/lib/ui-preferences';

interface CuratorProfile {
    id: string;
    handle: string;
    display_name: string;
    bio: string;
    verification_status: string;
    accepts_fan_support: boolean;
    default_market: string;
    support_currency: string;
    suggested_tip_minor: number;
    formatted_suggested_tip: string;
    subscriber_monthly_minor: number | null;
    formatted_subscriber_monthly: string | null;
    original_content_attested: boolean;
    deep_link_uri: string | null;
}

interface CuratorPlaylistItem {
    id: string;
    name: string;
    description: string;
    subscriber_only: boolean;
    track_count: number;
    follower_count: number;
    like_count: number;
}

interface Props {
    curator: {
        profile: CuratorProfile;
        follower_count: number;
        like_count: number;
        subscriber_count: number;
        viewer_is_owner: boolean;
        viewer_is_subscribed: boolean;
        platform_fee_bps: number;
        payment_gateway_configured: boolean;
        playlists: CuratorPlaylistItem[];
    };
    app_download_url: string;
}

export default function CuratorPage({ curator, app_download_url }: Props) {
    const locale = useLocale();
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const { profile } = curator;
    const [notice, setNotice] = useState<string | null>(null);

    return (
        <div
            className="flex min-h-dvh flex-col bg-background text-foreground"
            lang={locale}
            dir={locale === 'fa' ? 'rtl' : 'ltr'}
        >
            <Head title={`${profile.display_name} (@${profile.handle}) · RoxiFile`} />
            <PublicHeader />

            <main className="page-gutter mx-auto flex w-full max-w-3xl flex-1 flex-col gap-6 py-8 sm:py-12">
                <section className="space-y-4 rounded-2xl border border-border/80 bg-card p-6 shadow-xs">
                    <div className="flex flex-wrap items-start justify-between gap-4">
                        <div className="space-y-1.5">
                            <div className="flex flex-wrap items-center gap-2">
                                <h1 className="text-xl font-semibold sm:text-2xl">{profile.display_name}</h1>
                                {profile.verification_status === 'verified' && (
                                    <Badge
                                        variant="outline"
                                        className="border-emerald-500/30 bg-emerald-500/10 text-emerald-700 dark:text-emerald-300"
                                    >
                                        <BadgeCheck className="me-1 size-3.5" aria-hidden="true" />
                                        {t('Verified Curator', 'کیوریتور تأییدشده')}
                                    </Badge>
                                )}
                            </div>
                            <p dir="ltr" className="text-start text-xs text-muted-foreground">
                                @{profile.handle}
                            </p>
                        </div>

                        <div className="flex flex-wrap items-center gap-3 text-xs text-muted-foreground">
                            <span className="inline-flex items-center gap-1">
                                <Users className="size-3.5" aria-hidden="true" />
                                {curator.follower_count}
                            </span>
                            <span className="inline-flex items-center gap-1">
                                <Heart className="size-3.5" aria-hidden="true" />
                                {curator.like_count}
                            </span>
                            <span>
                                {curator.subscriber_count} {t('subscribers', 'مشترک')}
                            </span>
                        </div>
                    </div>

                    {profile.bio && <p className="text-sm leading-6 text-muted-foreground">{profile.bio}</p>}

                    <div className="flex flex-wrap gap-2 pt-1">
                        {profile.deep_link_uri && (
                            <a href={profile.deep_link_uri} className={buttonVariants({ size: 'sm' })}>
                                <ExternalLink aria-hidden="true" />
                                {t('Open in RoxiFile App', 'باز کردن در اپ RoxiFile')}
                            </a>
                        )}
                        <Link href={app_download_url} className={buttonVariants({ size: 'sm', variant: 'outline' })}>
                            <Smartphone aria-hidden="true" />
                            {t('Get the App', 'دریافت اپ')}
                        </Link>
                    </div>
                </section>

                {profile.accepts_fan_support && (
                    <section className="space-y-3 rounded-2xl border border-emerald-500/25 bg-emerald-500/5 p-5">
                        <div className="flex flex-wrap items-center justify-between gap-2">
                            <h2 className="text-sm font-semibold">{t('Support this curator', 'حمایت از کیوریتور')}</h2>
                            <Badge variant="outline" className="text-[11px]">
                                {t(
                                    `Platform fee: ${(curator.platform_fee_bps / 100).toFixed(1)}%`,
                                    `کارمزد پلتفرم: ${(curator.platform_fee_bps / 100).toFixed(1)}٪`,
                                )}
                            </Badge>
                        </div>
                        <p className="text-xs text-muted-foreground">
                            {t(
                                'Fan support applies solely to original or authorized curator content. ROXIF001 encrypted files are never monetized.',
                                'حمایت فقط برای محتوای اصیل یا مجاز کیوریتور است و فایل‌های رمزنگاری‌شده ROXIF001 هرگز فروخته نمی‌شوند.',
                            )}
                        </p>
                        {!curator.payment_gateway_configured ? (
                            <p className="rounded-lg border border-border/70 bg-card p-3 text-xs text-muted-foreground">
                                {t(
                                    'Payments are paused in Free Launch Mode until payment gateway credentials are configured.',
                                    'پرداخت آنلاین تا زمان تنظیم درگاه پرداخت (Free Launch Mode) غیرفعال است.',
                                )}
                            </p>
                        ) : (
                            <div className="flex flex-wrap gap-2">
                                {profile.suggested_tip_minor > 0 && (
                                    <Button
                                        type="button"
                                        size="sm"
                                        onClick={() =>
                                            setNotice(
                                                t(
                                                    'Sign in on RoxiFile Web or App to complete tip checkout.',
                                                    'برای تکمیل حمایت، وارد حساب RoxiFile شوید.',
                                                ),
                                            )
                                        }
                                    >
                                        {t(
                                            `Send tip (${profile.formatted_suggested_tip})`,
                                            `ارسال حمایت (${profile.formatted_suggested_tip})`,
                                        )}
                                    </Button>
                                )}
                                {profile.formatted_subscriber_monthly && !curator.viewer_is_subscribed && (
                                    <Button
                                        type="button"
                                        size="sm"
                                        variant="outline"
                                        onClick={() =>
                                            setNotice(
                                                t(
                                                    'Sign in on RoxiFile Web or App to subscribe monthly.',
                                                    'برای اشتراک ماهانه وارد حساب RoxiFile شوید.',
                                                ),
                                            )
                                        }
                                    >
                                        {t(
                                            `Subscribe (${profile.formatted_subscriber_monthly}/mo)`,
                                            `اشتراک ماهانه (${profile.formatted_subscriber_monthly})`,
                                        )}
                                    </Button>
                                )}
                            </div>
                        )}
                        {notice && <p className="text-xs text-emerald-700 dark:text-emerald-300">{notice}</p>}
                    </section>
                )}

                <section className="space-y-3 rounded-2xl border border-border/80 bg-card p-5 shadow-xs">
                    <h2 className="text-sm font-semibold">{t('Public playlists', 'پلی‌لیست‌های عمومی')}</h2>
                    {curator.playlists.length === 0 ? (
                        <p className="text-xs text-muted-foreground">
                            {t('No public playlists published yet.', 'هنوز پلی‌لیست عمومی منتشر نشده است.')}
                        </p>
                    ) : (
                        <ul className="divide-y divide-border/60">
                            {curator.playlists.map((pl) => (
                                <li key={pl.id} className="flex items-center justify-between gap-3 py-3">
                                    <div className="flex min-w-0 items-center gap-3">
                                        <Disc3 className="size-4 shrink-0 text-emerald-600" aria-hidden="true" />
                                        <div className="min-w-0">
                                            <Link
                                                href={`/p/${pl.id}`}
                                                className="truncate text-sm font-medium hover:underline"
                                            >
                                                {pl.name}
                                            </Link>
                                            <p className="text-xs text-muted-foreground">
                                                {pl.track_count} {t('tracks', 'قطعه')} · {pl.follower_count}{' '}
                                                {t('followers', 'دنبال‌کننده')}
                                            </p>
                                        </div>
                                    </div>
                                    {pl.subscriber_only && (
                                        <Badge variant="outline" className="shrink-0 text-[10px]">
                                            <Lock className="me-1 size-3" aria-hidden="true" />
                                            {t('Subscribers only', 'ویژه مشترکین')}
                                        </Badge>
                                    )}
                                </li>
                            ))}
                        </ul>
                    )}
                </section>
            </main>
        </div>
    );
}
