import { Head, Link } from '@inertiajs/react';
import { CheckCircle2, Package, ShieldCheck, Smartphone } from 'lucide-react';
import PublicHeader from '@/components/account/PublicHeader';
import { Badge } from '@/components/ui/badge';
import { buttonVariants } from '@/components/ui/button';
import { useLocale } from '@/lib/ui-preferences';

interface Props {
    pack: {
        offer_id: string;
        slug: string;
        offer_kind: string;
        title: string;
        description: string;
        creator_name: string;
        market: string;
        currency: string;
        price_minor: number;
        formatted_price: string;
        platform_fee_bps: number;
        original_content_attested: boolean;
        purchased: boolean;
        is_owner: boolean;
        share_token_ready: boolean;
        payment_gateway_configured: boolean;
    };
    app_download_url: string;
}

export default function CreatorPackPage({ pack, app_download_url }: Props) {
    const locale = useLocale();
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);

    return (
        <div
            className="flex min-h-dvh flex-col bg-background text-foreground"
            lang={locale}
            dir={locale === 'fa' ? 'rtl' : 'ltr'}
        >
            <Head title={`${pack.title} · RoxiFile`} />
            <PublicHeader />

            <main className="page-gutter mx-auto flex w-full max-w-2xl flex-1 flex-col justify-center gap-6 py-10">
                <section className="space-y-5 rounded-2xl border border-border/80 bg-card p-6 shadow-xs">
                    <div className="flex items-start justify-between gap-3">
                        <div className="flex items-start gap-3">
                            <div className="flex size-11 shrink-0 items-center justify-center rounded-xl bg-emerald-500/10 text-emerald-600 dark:text-emerald-400">
                                <Package className="size-5" aria-hidden="true" />
                            </div>
                            <div className="space-y-1">
                                <h1 className="text-lg font-semibold sm:text-xl">{pack.title}</h1>
                                <p className="text-xs text-muted-foreground">
                                    {t(`By ${pack.creator_name}`, `اثر ${pack.creator_name}`)} ·{' '}
                                    {pack.offer_kind === 'creator_file_pack'
                                        ? t('Creator file pack', 'بستهٔ فایل سازنده')
                                        : t('Paywalled share link', 'لینک اشتراکی پولی')}
                                </p>
                            </div>
                        </div>
                        <Badge variant="secondary" className="shrink-0 text-sm font-semibold tabular-nums">
                            {pack.formatted_price}
                        </Badge>
                    </div>

                    {pack.description && <p className="text-sm leading-6 text-muted-foreground">{pack.description}</p>}

                    <div className="flex flex-wrap gap-2 text-xs text-muted-foreground">
                        {pack.original_content_attested && (
                            <Badge
                                variant="outline"
                                className="border-emerald-500/30 bg-emerald-500/10 text-emerald-700 dark:text-emerald-300"
                            >
                                <ShieldCheck className="me-1 size-3.5" aria-hidden="true" />
                                {t('Original content attested', 'تأیید مالکیت محتوا')}
                            </Badge>
                        )}
                        <Badge variant="outline">
                            {t(
                                `Platform fee: ${(pack.platform_fee_bps / 100).toFixed(1)}%`,
                                `کارمزد پلتفرم: ${(pack.platform_fee_bps / 100).toFixed(1)}٪`,
                            )}
                        </Badge>
                    </div>

                    {pack.purchased || pack.is_owner ? (
                        <div className="flex items-center gap-2 rounded-xl border border-emerald-500/25 bg-emerald-500/5 p-3 text-xs text-emerald-700 dark:text-emerald-300">
                            <CheckCircle2 className="size-4 shrink-0" aria-hidden="true" />
                            {pack.is_owner
                                ? t('You own this creator offer.', 'شما مالک این بسته هستید.')
                                : t(
                                      'Unlocked! Use your share link or RoxiFile app to download.',
                                      'دسترسی باز شده است! از لینک اشتراک یا اپ RoxiFile دانلود کنید.',
                                  )}
                        </div>
                    ) : !pack.payment_gateway_configured ? (
                        <div className="rounded-xl border border-border/75 bg-muted/40 p-3 text-xs text-muted-foreground">
                            {t(
                                'Online checkout is paused while RoxiFile runs in Free Launch Mode (payment gateway credentials not yet configured).',
                                'پرداخت آنلاین در حالت Free Launch Mode تا زمان اتصال درگاه پرداخت غیرفعال است.',
                            )}
                        </div>
                    ) : (
                        <Link href="/login" className={buttonVariants({ className: 'w-full' })}>
                            {t(
                                `Sign in to purchase (${pack.formatted_price})`,
                                `ورود برای خرید (${pack.formatted_price})`,
                            )}
                        </Link>
                    )}

                    <Link
                        href={app_download_url}
                        className={buttonVariants({ variant: 'outline', size: 'sm', className: 'w-full' })}
                    >
                        <Smartphone aria-hidden="true" />
                        {t('Get RoxiFile App', 'دانلود اپ RoxiFile')}
                    </Link>
                </section>
            </main>
        </div>
    );
}
