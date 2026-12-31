import { ExternalLink, Package, Trash2 } from 'lucide-react';
import { type FormEvent, useCallback, useEffect, useState } from 'react';
import { Badge } from '@/components/ui/badge';
import { Button, buttonVariants } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { errorLabel, json, mutate } from '@/lib/catalog-ui';
import { computeCreatorFeePreview, CREATOR_PACK_FEE_BPS, formatCreatorPrice } from '@/lib/creator-helpers';
import { useLocale } from '@/lib/ui-preferences';

interface CreatorOfferItem {
    id: string;
    share_link_id: string;
    offer_kind: string;
    slug: string;
    title: string;
    description: string;
    market: string;
    currency: string;
    price_minor: number;
    formatted_price: string;
    platform_fee_bps: number;
    active: boolean;
    sales_count: number;
    creator_net_minor: number;
    formatted_creator_net: string;
}

interface ShareOption {
    id: string;
    target_kind: string;
    target_id: string;
}

export function CreatorOffersPanel({ shareLinks }: { shareLinks: ShareOption[] }) {
    const locale = useLocale();
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const [offers, setOffers] = useState<CreatorOfferItem[]>([]);
    const [shareLinkId, setShareLinkId] = useState(shareLinks[0]?.id ?? '');
    const [slug, setSlug] = useState('');
    const [title, setTitle] = useState('');
    const [priceMinor, setPriceMinor] = useState('500000');
    const [currency, setCurrency] = useState<'IRR' | 'USD'>('IRR');
    const [attested, setAttested] = useState(false);
    const [saving, setSaving] = useState(false);
    const [feedback, setFeedback] = useState<{ kind: 'ok' | 'err'; text: string } | null>(null);

    const load = useCallback(async () => {
        try {
            const res = await json<{ data: CreatorOfferItem[] }>('/sharing/creator-offers');
            setOffers(res.data);
        } catch {
            // Keep existing list on transient error.
        }
    }, []);

    useEffect(() => {
        void load();
    }, [load]);

    const parsedPrice = Number(priceMinor) || 0;
    const fee = computeCreatorFeePreview(parsedPrice, CREATOR_PACK_FEE_BPS);

    async function handleCreate(e: FormEvent) {
        e.preventDefault();
        setFeedback(null);
        setSaving(true);
        try {
            await mutate('/sharing/creator-offers', 'POST', {
                share_link_id: Number(shareLinkId),
                offer_kind: 'creator_file_pack',
                slug: slug.trim().toLowerCase(),
                title: title.trim(),
                market: currency === 'IRR' ? 'iran' : 'international',
                currency,
                price_minor: Math.floor(parsedPrice),
                original_content_attested: attested,
            });
            setSlug('');
            setTitle('');
            setAttested(false);
            setFeedback({ kind: 'ok', text: t('Creator pack created.', 'بستهٔ سازنده ایجاد شد.') });
            await load();
        } catch (err) {
            setFeedback({ kind: 'err', text: errorLabel(err, locale) });
        } finally {
            setSaving(false);
        }
    }

    async function handleDeactivate(id: string) {
        try {
            await mutate(`/sharing/creator-offers/${id}`, 'DELETE');
            await load();
        } catch (err) {
            setFeedback({ kind: 'err', text: errorLabel(err, locale) });
        }
    }

    return (
        <section className="space-y-4">
            <form
                onSubmit={(e) => void handleCreate(e)}
                className="space-y-3 rounded-xl border border-border/75 bg-card p-4 shadow-xs"
            >
                <div className="flex items-center gap-2">
                    <Package className="size-4 text-emerald-600" aria-hidden="true" />
                    <h2 className="text-sm font-semibold">
                        {t('Create Paywalled Share / Creator Pack', 'ایجاد لینک پولی / بستهٔ سازنده')}
                    </h2>
                </div>
                <p className="text-xs text-muted-foreground">
                    {t(
                        'Only original or authorized non-encrypted files may be sold. ROXIF001 encrypted items are rejected.',
                        'فقط فایل‌های اصیل یا مجاز و غیررمزنگاری‌شده قابل فروش هستند؛ فایل‌های ROXIF001 رد می‌شوند.',
                    )}
                </p>
                <div className="grid gap-2.5 sm:grid-cols-2">
                    <Input
                        dir="ltr"
                        value={shareLinkId}
                        onChange={(e) => setShareLinkId(e.target.value)}
                        placeholder={t('Share link ID', 'شناسه لینک اشتراک')}
                        required
                    />
                    <Input
                        dir="ltr"
                        value={slug}
                        onChange={(e) => setSlug(e.target.value)}
                        placeholder={t('Pack slug (e.g. synth-kit-v1)', 'اسلاگ بسته (مثلاً synth-kit-v1)')}
                        required
                    />
                    <Input
                        value={title}
                        onChange={(e) => setTitle(e.target.value)}
                        placeholder={t('Offer title', 'عنوان بسته')}
                        required
                    />
                    <div className="flex gap-2">
                        <Input
                            dir="ltr"
                            type="number"
                            value={priceMinor}
                            onChange={(e) => setPriceMinor(e.target.value)}
                            placeholder={currency === 'IRR' ? 'IRR (e.g. 500000)' : 'USD cents (e.g. 999)'}
                            required
                        />
                        <Button
                            type="button"
                            size="sm"
                            variant="outline"
                            onClick={() => setCurrency((c) => (c === 'IRR' ? 'USD' : 'IRR'))}
                        >
                            {currency}
                        </Button>
                    </div>
                </div>
                <p className="text-xs text-muted-foreground">
                    {t(
                        `Fee preview (7.5%): Platform ${formatCreatorPrice(currency, fee.platformFeeMinor)} · Net ${formatCreatorPrice(currency, fee.creatorNetMinor)}`,
                        `پیش‌نمایش کارمزد (۷.۵٪): پلتفرم ${formatCreatorPrice(currency, fee.platformFeeMinor)} · خالص شما ${formatCreatorPrice(currency, fee.creatorNetMinor)}`,
                    )}
                </p>
                <label className="flex items-center gap-2 text-xs">
                    <input
                        type="checkbox"
                        checked={attested}
                        onChange={(e) => setAttested(e.target.checked)}
                        required
                    />
                    {t(
                        'I attest that this content is my original or authorized work.',
                        'تأیید می‌کنم این فایل‌ها محتوای اصیل یا مجاز من هستند.',
                    )}
                </label>
                {feedback && (
                    <p
                        className={`text-xs ${
                            feedback.kind === 'ok' ? 'text-emerald-700 dark:text-emerald-400' : 'text-destructive'
                        }`}
                    >
                        {feedback.text}
                    </p>
                )}
                <Button type="submit" size="sm" disabled={saving || !attested}>
                    {saving ? t('Creating…', 'در حال ایجاد…') : t('Publish creator offer', 'انتشار بستهٔ سازنده')}
                </Button>
            </form>

            <div className="space-y-2">
                {offers.length === 0 ? (
                    <p className="rounded-xl border border-border/75 bg-card p-6 text-center text-sm text-muted-foreground">
                        {t('No creator offers created yet.', 'هنوز بستهٔ سازنده‌ای ایجاد نکرده‌اید.')}
                    </p>
                ) : (
                    offers.map((offer) => (
                        <div
                            key={offer.id}
                            className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-border/75 bg-card p-3.5"
                        >
                            <div className="min-w-0 space-y-0.5">
                                <div className="flex items-center gap-2">
                                    <span className="truncate text-sm font-medium">{offer.title}</span>
                                    <Badge variant={offer.active ? 'secondary' : 'outline'} className="text-[10px]">
                                        {offer.active ? t('Active', 'فعال') : t('Paused', 'متوقف')}
                                    </Badge>
                                </div>
                                <p className="text-xs text-muted-foreground">
                                    {offer.formatted_price} · {offer.sales_count} {t('sales', 'فروش')} ·{' '}
                                    {t(`Net ${offer.formatted_creator_net}`, `خالص ${offer.formatted_creator_net}`)}
                                </p>
                            </div>
                            <div className="flex items-center gap-2">
                                <a
                                    href={`/packs/${offer.slug}`}
                                    className={buttonVariants({ size: 'sm', variant: 'outline' })}
                                >
                                    <ExternalLink aria-hidden="true" />
                                    {t('Open', 'باز کردن')}
                                </a>
                                {offer.active && (
                                    <Button
                                        type="button"
                                        size="sm"
                                        variant="ghost"
                                        onClick={() => void handleDeactivate(offer.id)}
                                    >
                                        <Trash2 className="size-4" aria-hidden="true" />
                                    </Button>
                                )}
                            </div>
                        </div>
                    ))
                )}
            </div>
        </section>
    );
}
