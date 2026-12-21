import { useState } from 'react';
import { useAccountText } from '@/components/account/AccountFields';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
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
    const selectClass = 'h-9 w-full min-w-0 rounded-md border border-input bg-background px-2 text-sm';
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
                        <label className="grid min-w-0 gap-1.5">
                            {t('Source', 'منبع')}
                            <select data-music-filter-source className={selectClass} {...field('source_kind')}>
                                <option value="">{t('All sources', 'همه منابع')}</option>
                                <option value="storage">{t('Storage', 'فایل‌ها')}</option>
                                <option value="chat">{t('Telegram', 'تلگرام')}</option>
                                <option value="copied">{t('Copied', 'کپی‌شده')}</option>
                            </select>
                        </label>
                        <label className="grid min-w-0 gap-1.5">
                            {t('Minimum rating', 'حداقل امتیاز')}
                            <select data-music-filter-rating className={selectClass} {...field('min_rating')}>
                                <option value="">{t('Any rating', 'هر امتیازی')}</option>
                                {[1, 2, 3, 4, 5].map((n) => (
                                    <option key={n} value={n}>
                                        {t(`${n}+ stars`, `${n} ستاره و بیشتر`)}
                                    </option>
                                ))}
                            </select>
                        </label>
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
                        <label className="grid min-w-0 gap-1.5">
                            {t('Tag', 'برچسب')}
                            <select
                                data-music-filter-tag
                                className={selectClass}
                                disabled={loadingTags}
                                {...field('tag')}
                            >
                                <option value="">
                                    {loadingTags ? t('Loading…', 'در حال دریافت…') : t('All tags', 'همه برچسب‌ها')}
                                </option>
                                {tags.map((tag) => (
                                    <option key={tag.id} value={tag.name}>
                                        {tag.name}
                                    </option>
                                ))}
                            </select>
                        </label>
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
