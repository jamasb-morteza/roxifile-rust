import { useCallback, useEffect, useState } from 'react';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Skeleton } from '@/components/ui/skeleton';
import { CreditCard, RefreshCw, ShieldCheck } from 'lucide-react';
import { toast } from '@ui-sdk/react/toast';
import {
    formatMinorCurrency,
    labelForRail,
    labelForTier,
    type BillingCatalogOffer,
    type BillingCatalogResponse,
    type BillingEntitlementsResponse,
    type BillingMarket,
} from '@/lib/billing-helpers';
import { json, mutate } from '@/lib/catalog-ui';
import { storageSize } from '@/lib/storage-usage';
import { useLocale } from '@/lib/ui-preferences';
import { useAccountText } from './AccountFields';

export function BillingEntitlementsSection() {
    const t = useAccountText();
    const locale = useLocale();
    const [market, setMarket] = useState<BillingMarket>(locale === 'fa' ? 'iran' : 'international');
    const [entitlements, setEntitlements] = useState<BillingEntitlementsResponse | null>(null);
    const [catalog, setCatalog] = useState<BillingCatalogResponse | null>(null);
    const [loading, setLoading] = useState(true);
    const [busySku, setBusySku] = useState<string | null>(null);
    const [canceling, setCanceling] = useState(false);
    const [error, setError] = useState<string | null>(null);

    const load = useCallback(
        async (selectedMarket: BillingMarket) => {
            setLoading(true);
            setError(null);
            try {
                const [ent, cat] = await Promise.all([
                    json<BillingEntitlementsResponse>('/account/billing/entitlements', { redirect: 'error' }),
                    json<BillingCatalogResponse>(
                        `/account/billing/catalog?market=${selectedMarket}&channel=web_direct`,
                        {
                            redirect: 'error',
                        },
                    ),
                ]);
                setEntitlements(ent);
                setCatalog(cat);
            } catch {
                setError(t('Could not load billing status.', 'دریافت وضعیت پلن و پرداخت ناموفق بود.'));
            } finally {
                setLoading(false);
            }
        },
        [t],
    );

    useEffect(() => {
        void load(market);
    }, [load, market]);

    async function handleCheckout(offer: BillingCatalogOffer) {
        const rail = catalog?.allowed_rails.find((item) => item.status === 'configured')?.rail;
        if (!rail) {
            toast.info(
                t(
                    'Payment gateway credentials are not configured on this server yet.',
                    'درگاه پرداخت هنوز روی این سرور پیکربندی نشده است.',
                ),
            );
            return;
        }
        setBusySku(offer.sku);
        try {
            const data = (await mutate('/account/billing/checkout', 'POST', {
                offer_sku: offer.sku,
                market,
                distribution_channel: 'web_direct',
                payment_rail: rail,
                seat_count: offer.seats_included,
                idempotency_key: `web-${offer.sku}-${Date.now()}`,
            })) as { checkout_url?: string | null };
            if (data.checkout_url) {
                toast.success(t('Checkout order created.', 'سفارش پرداخت ایجاد شد.'));
            } else {
                toast.success(t('Order recorded.', 'سفارش ثبت شد.'));
            }
        } catch {
            toast.error(t('Checkout failed. Please try again.', 'ایجاد سفارش پرداخت ناموفق بود.'));
        } finally {
            setBusySku(null);
        }
    }

    async function handleCancel() {
        setCanceling(true);
        try {
            const updated = (await mutate(
                '/account/billing/subscription/cancel',
                'POST',
                {},
            )) as BillingEntitlementsResponse;
            setEntitlements(updated);
            toast.success(
                t(
                    'Subscription will end at the close of the current billing period.',
                    'اشتراک در پایان دورهٔ فعلی متوقف خواهد شد.',
                ),
            );
        } catch {
            toast.error(t('Could not cancel subscription.', 'لغو اشتراک ناموفق بود.'));
        } finally {
            setCanceling(false);
        }
    }

    const configuredRail = catalog?.allowed_rails.find((r) => r.status === 'configured') ?? null;

    return (
        <div className="space-y-4">
            <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex items-center gap-2">
                    <CreditCard className="size-4 text-muted-foreground" aria-hidden="true" />
                    <p className="text-sm font-medium">
                        {t('Plan, S3 Edge & AI credits', 'پلن، فضای S3 Edge و اعتبار هوش مصنوعی')}
                    </p>
                </div>
                <div className="flex items-center gap-2">
                    <div className="inline-flex rounded-lg border border-border/75 bg-muted/40 p-0.5 text-xs">
                        <button
                            type="button"
                            onClick={() => setMarket('iran')}
                            className={`rounded-md px-2.5 py-1 transition-colors ${
                                market === 'iran'
                                    ? 'bg-card font-medium text-foreground shadow-2xs'
                                    : 'text-muted-foreground hover:text-foreground'
                            }`}
                        >
                            {t('Iran (Toman)', 'ایران (تومان)')}
                        </button>
                        <button
                            type="button"
                            onClick={() => setMarket('international')}
                            className={`rounded-md px-2.5 py-1 transition-colors ${
                                market === 'international'
                                    ? 'bg-card font-medium text-foreground shadow-2xs'
                                    : 'text-muted-foreground hover:text-foreground'
                            }`}
                        >
                            {t('International (USD)', 'بین‌المللی (دلار)')}
                        </button>
                    </div>
                    <Button size="sm" variant="outline" disabled={loading} onClick={() => void load(market)}>
                        <RefreshCw aria-hidden="true" />
                        {t('Refresh', 'تازه‌سازی')}
                    </Button>
                </div>
            </div>

            <div className="flex items-start gap-2.5 rounded-xl border border-emerald-500/25 bg-emerald-500/5 p-3 text-xs text-foreground">
                <ShieldCheck
                    className="mt-0.5 size-4 shrink-0 text-emerald-600 dark:text-emerald-400"
                    aria-hidden="true"
                />
                <p>
                    {t(
                        'Zero privacy penalty: standalone Telegram drives, on-device music playback, ROXIF001 Vault, and LAN Mesh P2P remain free without requiring consent or a subscription.',
                        'بدون جریمهٔ حریم خصوصی: درایوهای مستقل تلگرام، پخش‌کنندهٔ موسیقی، گاوصندوق ROXIF001 و انتقال LAN Mesh بدون نیاز به رضایت یا اشتراک رایگان می‌مانند.',
                    )}
                </p>
            </div>

            {entitlements && (entitlements.free_launch_mode ?? !entitlements.gates_enforced) && (
                <div className="flex flex-wrap items-center gap-2 rounded-xl border border-border/80 bg-muted/40 p-3 text-xs text-foreground">
                    <Badge variant="secondary">{t('Free Launch Mode', 'حالت انتشار رایگان')}</Badge>
                    <p className="text-muted-foreground">
                        {t(
                            'All cloud, sync, sharing, and Pro features are currently unlocked for everyone while payment gateways are not configured.',
                            'تا زمان فعال‌سازی درگاه‌های پرداخت، همهٔ امکانات ابری، همگام‌سازی، اشتراک‌گذاری و حرفه‌ای برای همه باز و رایگان است.',
                        )}
                    </p>
                </div>
            )}

            {error && (
                <p className="rounded-lg border border-destructive/30 bg-destructive/5 p-3 text-xs text-destructive">
                    {error}
                </p>
            )}

            {loading && !entitlements ? (
                <div className="space-y-2.5 rounded-xl border p-4">
                    <Skeleton className="h-4 w-1/3" />
                    <Skeleton className="h-3 w-2/3" />
                    <Skeleton className="h-16 w-full" />
                </div>
            ) : (
                entitlements && (
                    <div className="space-y-3 rounded-xl border border-border/75 bg-card p-4">
                        <div className="flex flex-wrap items-center justify-between gap-2">
                            <div className="space-y-1">
                                <div className="flex flex-wrap items-center gap-2">
                                    <span className="text-sm font-semibold">
                                        {labelForTier(entitlements.effective_tier, locale)}
                                    </span>
                                    <Badge variant="outline">
                                        {entitlements.subscription?.status ?? t('standalone/default', 'پیش‌فرض')}
                                    </Badge>
                                    {entitlements.subscription?.cancel_at_period_end && (
                                        <Badge variant="secondary">
                                            {t('Cancels at period end', 'پایان در انتهای دوره')}
                                        </Badge>
                                    )}
                                </div>
                                <p className="text-xs text-muted-foreground">
                                    {t('S3 Edge:', 'فضای S3 Edge:')}{' '}
                                    <bdi dir="ltr">
                                        {storageSize(BigInt(entitlements.capabilities.s3_edge_storage_bytes))}
                                    </bdi>
                                    {' · '}
                                    {t('AI credits:', 'اعتبار AI:')}{' '}
                                    <bdi dir="ltr">{entitlements.capabilities.ai_credits_balance}</bdi>
                                    {' · '}
                                    {t('Seats:', 'اعضا:')}{' '}
                                    <bdi dir="ltr">{entitlements.capabilities.workspace_seat_limit}</bdi>
                                </p>
                            </div>
                            {entitlements.subscription && !entitlements.subscription.cancel_at_period_end && (
                                <Button
                                    size="sm"
                                    variant="outline"
                                    disabled={canceling}
                                    onClick={() => void handleCancel()}
                                >
                                    {t('Cancel at period end', 'لغو در پایان دوره')}
                                </Button>
                            )}
                        </div>
                    </div>
                )
            )}

            {catalog && (
                <div className="space-y-2.5">
                    <div className="flex flex-wrap items-center gap-1.5 text-xs text-muted-foreground">
                        <span>{t('Payment rails:', 'درگاه‌های مجاز:')}</span>
                        {catalog.allowed_rails.map((r) => (
                            <Badge key={r.rail} variant={r.status === 'configured' ? 'default' : 'outline'}>
                                {labelForRail(r.rail, locale)}
                                {r.status !== 'configured' ? ` · ${t('pending', 'در انتظار تنظیم')}` : ''}
                            </Badge>
                        ))}
                    </div>
                    <div className="grid gap-2.5 sm:grid-cols-2">
                        {catalog.offers.map((offer) => (
                            <div
                                key={offer.sku}
                                className="flex flex-col justify-between gap-2 rounded-xl border border-border/75 bg-card p-3.5"
                            >
                                <div className="space-y-1">
                                    <div className="flex items-center justify-between gap-2">
                                        <span className="text-sm font-medium">
                                            {offer.kind === 'plan_subscription' && offer.plan_tier
                                                ? labelForTier(offer.plan_tier, locale)
                                                : offer.kind === 's3_edge_pack'
                                                  ? `S3 Edge ${storageSize(BigInt(offer.edge_storage_bytes))}`
                                                  : `${offer.ai_credits_grant.toLocaleString(locale === 'fa' ? 'fa-IR' : 'en-US')} ${t('AI credits', 'اعتبار AI')}`}
                                        </span>
                                        <Badge variant="outline">{offer.billing_period}</Badge>
                                    </div>
                                    <p className="text-xs font-semibold text-foreground">
                                        <bdi dir="ltr">
                                            {formatMinorCurrency(offer.currency, offer.unit_amount_minor, locale)}
                                        </bdi>
                                    </p>
                                </div>
                                <Button
                                    size="sm"
                                    variant={configuredRail ? 'default' : 'outline'}
                                    disabled={!configuredRail || busySku === offer.sku}
                                    onClick={() => void handleCheckout(offer)}
                                >
                                    {configuredRail
                                        ? t('Continue to checkout', 'ادامه به پرداخت')
                                        : t('Gateway pending setup', 'در انتظار فعال‌سازی درگاه')}
                                </Button>
                            </div>
                        ))}
                    </div>
                </div>
            )}
        </div>
    );
}
