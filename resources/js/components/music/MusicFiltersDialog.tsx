import { useState } from 'react';
import { useAccountText } from '@/components/account/AccountFields';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { AppSelect } from '@/components/ui/select';
import type { MusicTagOption } from './TrackManageModal';

export const emptyMusicFilters = { source_kind: '', min_rating: '', tag: '', artist: '', album: '', genre: '' };
export type MusicFilters = typeof emptyMusicFilters;

export function MusicFiltersDialog({
    filters,
    tags,
    loadingTags,
    onClose,
    onApply,
}: {
    filters: MusicFilters;
    tags: MusicTagOption[];
    loadingTags: boolean;
    onClose: () => void;
    onApply: (filters: MusicFilters) => void;
}) {
    const t = useAccountText();
    const [draft, setDraft] = useState(filters);
    function field(key: keyof MusicFilters) {
        return {
            value: draft[key],
            onChange: (event: React.ChangeEvent<HTMLInputElement | HTMLSelectElement>) =>
                setDraft({ ...draft, [key]: event.target.value }),
        };
    }
    return (
        <Dialog
            open
            onOpenChange={(open) => {
                if (!open) onClose();
            }}
        >
            <DialogContent
                className="max-h-[90dvh] grid-cols-[minmax(0,1fr)] overflow-y-auto p-4 sm:p-6"
                data-music-filters
            >
                <DialogHeader className="pe-5 text-start">
                    <DialogTitle>{t('Filter tracks', 'فیلتر قطعات')}</DialogTitle>
                    <DialogDescription>
                        {t(
                            'Combine filters to narrow your search.',
                            'برای جست‌وجوی دقیق‌تر چند فیلتر را با هم انتخاب کنید.',
                        )}
                    </DialogDescription>
                </DialogHeader>
                <form
                    className="space-y-5"
                    onSubmit={(event) => {
                        event.preventDefault();
                        onApply({
                            ...draft,
                            artist: draft.artist.trim(),
                            album: draft.album.trim(),
                            genre: draft.genre.trim(),
                        });
                    }}
                >
                    <div className="grid gap-3 text-sm sm:grid-cols-2">
                        <div className="grid min-w-0 gap-1.5">
                            <span>{t('Source', 'منبع')}</span>
                            <AppSelect
                                data-music-filter-source
                                aria-label={t('Source', 'منبع')}
                                value={draft.source_kind}
                                onValueChange={(value) => setDraft((current) => ({ ...current, source_kind: value }))}
                                options={[
                                    { value: '', label: t('All sources', 'همه منابع') },
                                    { value: 'storage', label: t('Storage', 'فایل‌ها') },
                                    { value: 'chat', label: t('Telegram', 'تلگرام') },
                                    { value: 'copied', label: t('Copied', 'کپی‌شده') },
                                ]}
                            />
                        </div>
                        <div className="grid min-w-0 gap-1.5">
                            <span>{t('Minimum rating', 'حداقل امتیاز')}</span>
                            <AppSelect
                                data-music-filter-rating
                                aria-label={t('Minimum rating', 'حداقل امتیاز')}
                                value={draft.min_rating}
                                onValueChange={(value) => setDraft((current) => ({ ...current, min_rating: value }))}
                                options={[
                                    { value: '', label: t('Any rating', 'هر امتیازی') },
                                    ...[1, 2, 3, 4, 5].map((n) => ({
                                        value: String(n),
                                        label: t(`${n}+ stars`, `${n} ستاره و بیشتر`),
                                    })),
                                ]}
                            />
                        </div>
                        <label className="grid min-w-0 gap-1.5">
                            {t('Artist', 'هنرمند')}
                            <Input {...field('artist')} />
                        </label>
                        <label className="grid min-w-0 gap-1.5">
                            {t('Album', 'آلبوم')}
                            <Input {...field('album')} />
                        </label>
                        <label className="grid min-w-0 gap-1.5">
                            {t('Genre', 'سبک')}
                            <Input {...field('genre')} />
                        </label>
                        <div className="grid min-w-0 gap-1.5">
                            <span>{t('Tag', 'برچسب')}</span>
                            <AppSelect
                                data-music-filter-tag
                                aria-label={t('Tag', 'برچسب')}
                                disabled={loadingTags}
                                value={draft.tag}
                                onValueChange={(value) => setDraft((current) => ({ ...current, tag: value }))}
                                options={[
                                    {
                                        value: '',
                                        label: loadingTags
                                            ? t('Loading…', 'در حال دریافت…')
                                            : t('All tags', 'همه برچسب‌ها'),
                                    },
                                    ...tags.map((tag) => ({ value: tag.name, label: tag.name })),
                                ]}
                            />
                        </div>
                    </div>
                    <div className="flex flex-wrap items-center justify-end gap-2">
                        <Button
                            type="button"
                            variant="ghost"
                            size="sm"
                            className="me-auto text-xs"
                            onClick={() => setDraft(emptyMusicFilters)}
                        >
                            {t('Reset', 'بازنشانی')}
                        </Button>
                        <Button type="button" variant="outline" size="sm" onClick={onClose}>
                            {t('Cancel', 'انصراف')}
                        </Button>
                        <Button type="submit" size="sm" data-apply-filters>
                            {t('Apply', 'اعمال فیلتر')}
                        </Button>
                    </div>
                </form>
            </DialogContent>
        </Dialog>
    );
}
