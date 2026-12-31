import { Check, Copy, Download, Sparkles } from 'lucide-react';
import { useEffect, useState } from 'react';
import { Button } from '@/components/ui/button';
import { json } from '@/lib/catalog-ui';
import { useLocale } from '@/lib/ui-preferences';
import {
    buildWrappedShareText,
    type ListeningWrappedSummary,
    svgToDataImageUrl,
    wrappedDownloadFilename,
} from '@/lib/wrapped-helpers';

export function ListeningWrappedCard() {
    const locale = useLocale();
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const [period, setPeriod] = useState<'monthly' | 'yearly'>('monthly');
    const [wrapped, setWrapped] = useState<ListeningWrappedSummary | null>(null);
    const [loading, setLoading] = useState(true);
    const [copied, setCopied] = useState(false);

    useEffect(() => {
        const controller = new AbortController();
        setLoading(true);
        void json<ListeningWrappedSummary>(`/media/wrapped?period=${period}&locale=${locale}`, {
            signal: controller.signal,
        })
            .then((data) => {
                if (!controller.signal.aborted) setWrapped(data);
            })
            .catch(() => {
                if (!controller.signal.aborted) setWrapped(null);
            })
            .finally(() => {
                if (!controller.signal.aborted) setLoading(false);
            });
        return () => controller.abort();
    }, [period, locale]);

    function handleDownloadSvg() {
        if (!wrapped) return;
        const blob = new Blob([wrapped.card_svg], { type: 'image/svg+xml;charset=utf-8' });
        const url = URL.createObjectURL(blob);
        const anchor = document.createElement('a');
        anchor.href = url;
        anchor.download = wrappedDownloadFilename(wrapped);
        anchor.click();
        window.setTimeout(() => URL.revokeObjectURL(url), 1000);
    }

    async function handleCopySummary() {
        if (!wrapped) return;
        try {
            await navigator.clipboard.writeText(buildWrappedShareText(wrapped, locale));
            setCopied(true);
            window.setTimeout(() => setCopied(false), 2000);
        } catch {
            // Clipboard unavailable.
        }
    }

    return (
        <section className="space-y-4 rounded-xl border border-border/75 bg-card p-4 shadow-xs">
            <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex items-center gap-2">
                    <Sparkles className="size-4 text-emerald-600 dark:text-emerald-400" aria-hidden="true" />
                    <h2 className="text-sm font-semibold">
                        {t('Listening Wrapped Card', 'کارت مرور شنیداری (Wrapped)')}
                    </h2>
                </div>
                <div className="inline-flex rounded-lg border border-border/75 bg-muted/40 p-0.5 text-xs">
                    <button
                        type="button"
                        onClick={() => setPeriod('monthly')}
                        className={`rounded-md px-2.5 py-1 transition-colors ${
                            period === 'monthly'
                                ? 'bg-card font-medium text-foreground shadow-2xs'
                                : 'text-muted-foreground hover:text-foreground'
                        }`}
                    >
                        {t('Monthly', 'ماهانه')}
                    </button>
                    <button
                        type="button"
                        onClick={() => setPeriod('yearly')}
                        className={`rounded-md px-2.5 py-1 transition-colors ${
                            period === 'yearly'
                                ? 'bg-card font-medium text-foreground shadow-2xs'
                                : 'text-muted-foreground hover:text-foreground'
                        }`}
                    >
                        {t('Yearly', 'سالانه')}
                    </button>
                </div>
            </div>

            {loading ? (
                <div className="h-56 animate-pulse rounded-xl bg-muted/40" />
            ) : wrapped ? (
                <div className="grid gap-4 md:grid-cols-[240px_1fr]">
                    <img
                        src={svgToDataImageUrl(wrapped.card_svg)}
                        alt={t('RoxiFile Listening Wrapped preview card', 'پیش‌نمایش کارت مرور شنیداری RoxiFile')}
                        className="w-full max-w-[240px] rounded-xl border border-border/60 shadow-xs"
                    />
                    <div className="flex flex-col justify-between gap-3">
                        <div className="space-y-1.5 text-sm">
                            <p className="font-semibold">{wrapped.period_label}</p>
                            <p className="text-xs text-muted-foreground">
                                {t(
                                    `${wrapped.total_plays} plays · ${wrapped.total_listened_minutes} min · ${wrapped.unique_tracks} tracks · ${wrapped.completion_rate_pct}% completed`,
                                    `${wrapped.total_plays} پخش · ${wrapped.total_listened_minutes} دقیقه · ${wrapped.unique_tracks} قطعه · ${wrapped.completion_rate_pct}٪ تکمیل`,
                                )}
                            </p>
                            {wrapped.excluded_protected_count > 0 && (
                                <p className="text-xs text-emerald-700 dark:text-emerald-400">
                                    {t(
                                        `${wrapped.excluded_protected_count} ROXIF001 protected play(s) excluded.`,
                                        `${wrapped.excluded_protected_count} پخش محافظت‌شده (ROXIF001) کاملاً حذف شد.`,
                                    )}
                                </p>
                            )}
                        </div>
                        <div className="flex flex-wrap gap-2">
                            <Button type="button" size="sm" onClick={handleDownloadSvg}>
                                <Download aria-hidden="true" />
                                {t('Download SVG card', 'دانلود کارت SVG')}
                            </Button>
                            <Button type="button" size="sm" variant="outline" onClick={() => void handleCopySummary()}>
                                {copied ? (
                                    <>
                                        <Check className="text-emerald-600" aria-hidden="true" />
                                        {t('Copied summary', 'خلاصه کپی شد')}
                                    </>
                                ) : (
                                    <>
                                        <Copy aria-hidden="true" />
                                        {t('Copy share text', 'کپی متن اشتراک')}
                                    </>
                                )}
                            </Button>
                        </div>
                    </div>
                </div>
            ) : (
                <p className="text-xs text-muted-foreground">
                    {t('Could not load Listening Wrapped right now.', 'بارگذاری کارت مرور شنیداری در دسترس نیست.')}
                </p>
            )}
        </section>
    );
}
