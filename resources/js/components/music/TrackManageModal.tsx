import { Link } from '@inertiajs/react';
import { Star, Tag, X } from 'lucide-react';
import { useEffect, useState } from 'react';
import { useAccountText } from '@/components/account/AccountFields';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import { IconBadge } from '@/components/ui/icon-badge';
import { errorLabel, mutate } from '@/lib/catalog-ui';
import { useLocale } from '@/lib/ui-preferences';

export type MusicTagOption = {
    id: string;
    name: string;
};

export type ManagedTrack = {
    id: string;
    title: string;
    artist: string;
    album: string;
    rating: number | null;
    tags: string[];
};

export function TrackManageModal<T extends ManagedTrack>({
    track,
    availableTags,
    loadingTags,
    onOpenChange,
    onUpdated,
}: {
    track: T | null;
    availableTags: MusicTagOption[];
    loadingTags: boolean;
    onOpenChange: (open: boolean) => void;
    onUpdated: (updated: T) => void;
}) {
    const t = useAccountText();
    const locale = useLocale();
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState<string | null>(null);

    useEffect(() => {
        setError(null);
        setBusy(false);
    }, [track?.id]);

    async function updateRating(rating: number | null) {
        if (!track || busy) return;
        setBusy(true);
        setError(null);
        try {
            const payload = rating === null ? { clear_rating: true } : { rating };
            const updated = await mutate<T>(`/media/tracks/${track.id}/preferences`, 'PATCH', payload);
            onUpdated(updated);
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function toggleTag(tag: MusicTagOption) {
        if (!track || busy) return;
        const assigned = track.tags.includes(tag.name);
        setBusy(true);
        setError(null);
        try {
            const updated = await mutate<T>(`/media/tracks/${track.id}/tags`, assigned ? 'DELETE' : 'POST', {
                tag_ids: [Number(tag.id)],
            });
            onUpdated(updated);
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    return (
        <Dialog
            open={track !== null}
            onOpenChange={(next) => {
                if (!busy) onOpenChange(next);
            }}
        >
            <DialogContent
                dir={locale === 'fa' ? 'rtl' : 'ltr'}
                lang={locale}
                className="max-h-[90dvh] w-[min(28rem,calc(100vw-1rem))] max-w-md overflow-y-auto"
            >
                <DialogHeader>
                    <DialogTitle className="flex items-center gap-2 pe-6 text-base">
                        <IconBadge icon={Tag} tone="violet" size="sm" />
                        <span className="truncate">{track?.title ?? t('Track details', 'جزئیات قطعه')}</span>
                    </DialogTitle>
                    {track && (
                        <DialogDescription className="truncate">
                            {track.artist || t('Unknown artist', 'هنرمند نامشخص')}
                            {track.album ? ` · ${track.album}` : ''}
                        </DialogDescription>
                    )}
                </DialogHeader>

                {error && (
                    <p
                        role="alert"
                        className="rounded-lg border border-destructive/40 bg-destructive/10 p-3 text-xs text-danger-text"
                    >
                        {error}
                    </p>
                )}

                {track && (
                    <div className="space-y-4 text-sm">
                        <div className="space-y-2">
                            <div className="flex items-center justify-between gap-2">
                                <span className="text-xs font-medium text-muted-foreground">
                                    {t('Rating', 'امتیاز')}
                                </span>
                                {track.rating !== null && (
                                    <Button
                                        type="button"
                                        size="sm"
                                        variant="ghost"
                                        className="h-7 px-2 text-xs text-muted-foreground"
                                        disabled={busy}
                                        data-track-clear-rating
                                        onClick={() => void updateRating(null)}
                                    >
                                        <X className="size-3.5" aria-hidden="true" />
                                        {t('Clear rating', 'حذف امتیاز')}
                                    </Button>
                                )}
                            </div>
                            <div
                                className="flex flex-wrap items-center gap-1.5"
                                role="group"
                                aria-label={t('Track rating', 'امتیاز قطعه')}
                            >
                                {[1, 2, 3, 4, 5].map((star) => {
                                    const active = (track.rating ?? 0) >= star;
                                    return (
                                        <Button
                                            key={star}
                                            type="button"
                                            size="sm"
                                            variant={track.rating === star ? 'secondary' : 'outline'}
                                            aria-pressed={track.rating === star}
                                            aria-label={t(`Rate ${star} of 5`, `امتیاز ${star} از ۵`)}
                                            data-track-rating={star}
                                            disabled={busy}
                                            className="h-8 gap-1 px-2.5"
                                            onClick={() => void updateRating(star)}
                                        >
                                            <Star
                                                className={`size-3.5 ${active ? 'fill-amber-500 text-amber-500' : 'text-muted-foreground'}`}
                                                aria-hidden="true"
                                            />
                                            <span className="tabular-nums">{star}</span>
                                        </Button>
                                    );
                                })}
                            </div>
                        </div>

                        <div className="space-y-2">
                            <div className="flex items-center justify-between gap-2">
                                <span className="text-xs font-medium text-muted-foreground">
                                    {t('Tags', 'برچسب‌ها')}
                                </span>
                                <Link href="/tags/explorer" className="text-xs text-primary hover:underline">
                                    {t('Manage tags', 'مدیریت برچسب‌ها')}
                                </Link>
                            </div>
                            {loadingTags ? (
                                <p role="status" className="text-xs text-muted-foreground">
                                    {t('Loading tags…', 'در حال بارگذاری برچسب‌ها…')}
                                </p>
                            ) : availableTags.length === 0 ? (
                                <div className="space-y-1.5 rounded-lg border border-dashed p-3 text-xs text-muted-foreground">
                                    <p>{t('No tags created yet.', 'هنوز برچسبی ایجاد نشده است.')}</p>
                                    {track.tags.length > 0 && (
                                        <div className="flex flex-wrap gap-1 pt-1">
                                            {track.tags.map((name) => (
                                                <Badge key={name} variant="secondary">
                                                    {name}
                                                </Badge>
                                            ))}
                                        </div>
                                    )}
                                </div>
                            ) : (
                                <div
                                    className="flex flex-wrap gap-1.5"
                                    role="group"
                                    aria-label={t('Track tags', 'برچسب‌های قطعه')}
                                >
                                    {availableTags.map((tag) => {
                                        const assigned = track.tags.includes(tag.name);
                                        return (
                                            <Button
                                                key={tag.id}
                                                type="button"
                                                size="sm"
                                                variant={assigned ? 'default' : 'outline'}
                                                aria-pressed={assigned}
                                                data-track-tag={tag.name}
                                                disabled={busy}
                                                className="h-7 px-2.5 text-xs"
                                                onClick={() => void toggleTag(tag)}
                                            >
                                                {tag.name}
                                            </Button>
                                        );
                                    })}
                                </div>
                            )}
                        </div>
                    </div>
                )}

                <DialogFooter>
                    <Button
                        type="button"
                        size="sm"
                        variant="outline"
                        disabled={busy}
                        onClick={() => onOpenChange(false)}
                    >
                        {t('Close', 'بستن')}
                    </Button>
                </DialogFooter>
            </DialogContent>
        </Dialog>
    );
}
