import { BadgeCheck, ExternalLink } from 'lucide-react';
import { type FormEvent, useEffect, useState } from 'react';
import { Badge } from '@/components/ui/badge';
import { Button, buttonVariants } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { errorLabel, json, mutate } from '@/lib/catalog-ui';
import { validateCuratorHandleClient } from '@/lib/creator-helpers';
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
    subscriber_monthly_minor: number | null;
    original_content_attested: boolean;
}

interface CuratorAnalytics {
    public_playlists: number;
    total_followers: number;
    total_likes: number;
    total_plays: number;
    completed_plays: number;
    skipped_plays: number;
    total_listened_minutes: number;
    unique_listeners: number;
    active_subscribers: number;
    total_tips: number;
}

interface StudioResponse {
    profile: CuratorProfile | null;
    analytics: CuratorAnalytics | null;
    platform_fee_bps: number;
}

export function CuratorStudioPanel() {
    const locale = useLocale();
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const [studio, setStudio] = useState<StudioResponse | null>(null);
    const [handle, setHandle] = useState('');
    const [displayName, setDisplayName] = useState('');
    const [bio, setBio] = useState('');
    const [acceptsSupport, setAcceptsSupport] = useState(false);
    const [attested, setAttested] = useState(false);
    const [saving, setSaving] = useState(false);
    const [feedback, setFeedback] = useState<{ kind: 'ok' | 'err'; text: string } | null>(null);

    useEffect(() => {
        const controller = new AbortController();
        void json<StudioResponse>('/media/curator/profile', { signal: controller.signal })
            .then((data) => {
                if (controller.signal.aborted) return;
                setStudio(data);
                if (data.profile) {
                    setHandle(data.profile.handle);
                    setDisplayName(data.profile.display_name);
                    setBio(data.profile.bio);
                    setAcceptsSupport(data.profile.accepts_fan_support);
                    setAttested(data.profile.original_content_attested);
                }
            })
            .catch(() => {
                if (!controller.signal.aborted) setStudio(null);
            });
        return () => controller.abort();
    }, []);

    async function handleSave(e: FormEvent) {
        e.preventDefault();
        setFeedback(null);
        const handleErr = validateCuratorHandleClient(handle);
        if (handleErr) {
            setFeedback({ kind: 'err', text: handleErr });
            return;
        }
        setSaving(true);
        try {
            const saved = (await mutate('/media/curator/profile', 'PUT', {
                handle: handle.trim().toLowerCase(),
                display_name: displayName.trim(),
                bio: bio.trim(),
                accepts_fan_support: acceptsSupport,
                original_content_attested: attested,
                default_market: studio?.profile?.default_market ?? 'iran',
                support_currency: studio?.profile?.support_currency ?? 'IRR',
                suggested_tip_minor: studio?.profile?.suggested_tip_minor ?? 0,
                subscriber_monthly_minor: studio?.profile?.subscriber_monthly_minor ?? null,
            })) as CuratorProfile;
            setStudio((prev) =>
                prev ? { ...prev, profile: saved } : { profile: saved, analytics: null, platform_fee_bps: 1200 },
            );
            setFeedback({ kind: 'ok', text: t('Curator profile saved.', 'پروفایل کیوریتور ذخیره شد.') });
        } catch (err) {
            setFeedback({ kind: 'err', text: errorLabel(err, locale) });
        } finally {
            setSaving(false);
        }
    }

    const analytics = studio?.analytics;

    return (
        <section className="space-y-4 rounded-xl border border-border/75 bg-card p-4 shadow-xs">
            <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex items-center gap-2">
                    <BadgeCheck className="size-4 text-emerald-600 dark:text-emerald-400" aria-hidden="true" />
                    <h2 className="text-sm font-semibold">{t('Curator Studio', 'استودیو کیوریتور')}</h2>
                    {studio?.profile && (
                        <Badge variant="outline" className="text-[11px]">
                            {studio.profile.verification_status}
                        </Badge>
                    )}
                </div>
                {studio?.profile && (
                    <a
                        href={`/c/${studio.profile.handle}`}
                        className={buttonVariants({ size: 'sm', variant: 'outline' })}
                    >
                        <ExternalLink aria-hidden="true" />
                        {t('Public profile', 'صفحه عمومی')}
                    </a>
                )}
            </div>

            {analytics && (
                <div className="grid grid-cols-2 gap-2.5 sm:grid-cols-4">
                    <div className="rounded-lg border border-border/70 bg-muted/30 p-2.5">
                        <p className="text-[11px] text-muted-foreground">{t('Followers', 'دنبال‌کننده‌ها')}</p>
                        <p className="text-base font-semibold tabular-nums">{analytics.total_followers}</p>
                    </div>
                    <div className="rounded-lg border border-border/70 bg-muted/30 p-2.5">
                        <p className="text-[11px] text-muted-foreground">{t('Public plays', 'پخش‌های عمومی')}</p>
                        <p className="text-base font-semibold tabular-nums">{analytics.total_plays}</p>
                    </div>
                    <div className="rounded-lg border border-border/70 bg-muted/30 p-2.5">
                        <p className="text-[11px] text-muted-foreground">{t('Subscribers', 'مشترکین فعال')}</p>
                        <p className="text-base font-semibold tabular-nums">{analytics.active_subscribers}</p>
                    </div>
                    <div className="rounded-lg border border-border/70 bg-muted/30 p-2.5">
                        <p className="text-[11px] text-muted-foreground">{t('Tips received', 'حمایت‌های دریافتی')}</p>
                        <p className="text-base font-semibold tabular-nums">{analytics.total_tips}</p>
                    </div>
                </div>
            )}

            <form onSubmit={(e) => void handleSave(e)} className="grid gap-3 sm:grid-cols-2">
                <Input
                    dir="ltr"
                    value={handle}
                    onChange={(e) => setHandle(e.target.value)}
                    placeholder={t('Handle (e.g. nima_beats)', 'شناسه (مثلاً nima_beats)')}
                    required
                />
                <Input
                    value={displayName}
                    onChange={(e) => setDisplayName(e.target.value)}
                    placeholder={t('Display name', 'نام نمایشی')}
                    required
                />
                <Input
                    className="sm:col-span-2"
                    value={bio}
                    onChange={(e) => setBio(e.target.value)}
                    placeholder={t('Short curator bio (optional)', 'معرفی کوتاه کیوریتور (اختیاری)')}
                />
                <label className="flex items-center gap-2 text-xs sm:col-span-2">
                    <input type="checkbox" checked={attested} onChange={(e) => setAttested(e.target.checked)} />
                    {t(
                        'I attest that monetized playlists feature original or authorized content (ROXIF001 excluded).',
                        'تأیید می‌کنم پلی‌لیست‌های دارای حمایت شامل محتوای اصیل یا مجاز هستند (ROXIF001 مستثنی است).',
                    )}
                </label>
                <label className="flex items-center gap-2 text-xs sm:col-span-2">
                    <input
                        type="checkbox"
                        checked={acceptsSupport}
                        onChange={(e) => setAcceptsSupport(e.target.checked)}
                    />
                    {t(
                        `Accept fan support (platform fee ${((studio?.platform_fee_bps ?? 1200) / 100).toFixed(1)}%)`,
                        `فعال‌سازی حمایت مخاطبان (کارمزد پلتفرم ${((studio?.platform_fee_bps ?? 1200) / 100).toFixed(1)}٪)`,
                    )}
                </label>
                {feedback && (
                    <p
                        className={`text-xs sm:col-span-2 ${
                            feedback.kind === 'ok' ? 'text-emerald-700 dark:text-emerald-400' : 'text-destructive'
                        }`}
                    >
                        {feedback.text}
                    </p>
                )}
                <div className="sm:col-span-2">
                    <Button type="submit" size="sm" disabled={saving}>
                        {saving ? t('Saving…', 'در حال ذخیره…') : t('Save curator profile', 'ذخیره پروفایل کیوریتور')}
                    </Button>
                </div>
            </form>
        </section>
    );
}
