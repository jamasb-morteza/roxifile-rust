import { BookOpen, Heart, Lightbulb, MessageSquare, PenLine, Search, Star } from 'lucide-react';
import { useCallback, useEffect, useState } from 'react';
import { useAccountText } from '@/components/account/AccountFields';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { AppSelect } from '@/components/ui/select';
import { errorLabel, json } from '@/lib/catalog-ui';
import { ambientArtworkPalette } from '@/lib/media-player-engine';
import { useLocale } from '@/lib/ui-preferences';
import type { TrackSummary } from '@/pages/Music/Index';
import Artwork from './Artwork';
import { TrackDossierSheet, type ShowcaseListResponse, type TrackDossierSummary } from './TrackDossierSheet';

export function MusicShowcaseView({
    ownerTracks,
    onRequestPickTrack,
}: {
    ownerTracks: TrackSummary[];
    onRequestPickTrack?: () => void;
}) {
    const t = useAccountText();
    const locale = useLocale();
    const [res, setRes] = useState<ShowcaseListResponse | null>(null);
    const [loading, setLoading] = useState(true);
    const [error, setError] = useState<string | null>(null);
    const [search, setSearch] = useState('');
    const [query, setQuery] = useState('');
    const [genre, setGenre] = useState('');
    const [mood, setMood] = useState('');
    const [sort, setSort] = useState<'recent' | 'top_rated' | 'most_liked'>('recent');
    const [activeTrackId, setActiveTrackId] = useState<string | null>(null);
    const [activeMode, setActiveMode] = useState<'read' | 'edit'>('read');

    useEffect(() => {
        const timer = window.setTimeout(() => setQuery(search.trim()), 260);
        return () => window.clearTimeout(timer);
    }, [search]);

    const load = useCallback(async () => {
        setLoading(true);
        setError(null);
        try {
            const params = new URLSearchParams({ sort, per_page: '18' });
            if (query) params.set('q', query);
            if (genre) params.set('genre', genre);
            if (mood) params.set('mood', mood);
            const payload = await json<ShowcaseListResponse>(`/media/showcase?${params.toString()}`);
            setRes(payload);
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setLoading(false);
        }
    }, [genre, locale, mood, query, sort]);

    useEffect(() => {
        void load();
    }, [load]);

    const items = res?.data ?? [];
    const featured = !query && !genre && !mood && items.length > 0 ? items[0] : null;
    const gridItems = featured ? items.slice(1) : items;

    const openDossier = (item: TrackDossierSummary) => {
        setActiveMode('read');
        setActiveTrackId(item.track_id);
    };

    const writeFirstAvailable = () => {
        if (ownerTracks.length > 0) {
            setActiveMode('edit');
            setActiveTrackId(ownerTracks[0].id);
        } else {
            onRequestPickTrack?.();
        }
    };

    return (
        <section aria-label={t('Music Guide & Showcase', 'معرفی موسیقی')} data-music-showcase className="space-y-5">
            <div className="flex flex-wrap items-center justify-between gap-3">
                <div className="space-y-0.5">
                    <h2 className="flex items-center gap-2 text-base font-semibold">
                        <BookOpen className="size-4 text-amber-500" aria-hidden="true" />
                        {t('Music Guide & Liner Notes', 'معرفی موسیقی و داستان آهنگ‌ها')}
                    </h2>
                    <p className="text-xs text-muted-foreground">
                        {t(
                            'Curated song stories, artist bios, fun facts, credits, and synced lyrics shared voluntarily.',
                            'داستان آثار، معرفی هنرمندان، نکات جالب، عوامل و متن شعرهای به‌اشتراک‌گذاشته‌شده به شکل داوطلبانه.',
                        )}
                    </p>
                </div>
                <Button
                    type="button"
                    size="sm"
                    onClick={writeFirstAvailable}
                    disabled={ownerTracks.length === 0 && !onRequestPickTrack}
                >
                    <PenLine className="size-3.5" aria-hidden="true" />
                    {t('Write a music guide', 'نوشتن معرفی‌نامه')}
                </Button>
            </div>

            <div className="flex flex-wrap items-center gap-2">
                <div className="relative min-w-0 flex-1 basis-52">
                    <Search className="pointer-events-none absolute start-2.5 top-1/2 size-4 -translate-y-1/2 text-muted-foreground" />
                    <Input
                        type="search"
                        value={search}
                        onChange={(e) => setSearch(e.target.value)}
                        placeholder={t('Search stories, artists, moods…', 'جست‌وجو در داستان، هنرمند، حال‌وهوا…')}
                        className="h-9 bg-card ps-8 text-sm"
                    />
                </div>
                {(res?.genres.length ?? 0) > 0 && (
                    <div className="w-32 shrink-0">
                        <AppSelect
                            value={genre}
                            onValueChange={setGenre}
                            className="h-9 bg-card text-xs"
                            options={[
                                { value: '', label: t('All genres', 'همه سبک‌ها') },
                                ...res!.genres.map((g) => ({ value: g, label: g })),
                            ]}
                        />
                    </div>
                )}
                {(res?.moods.length ?? 0) > 0 && (
                    <div className="w-32 shrink-0">
                        <AppSelect
                            value={mood}
                            onValueChange={setMood}
                            className="h-9 bg-card text-xs"
                            options={[
                                { value: '', label: t('All moods', 'همه حال‌وهواها') },
                                ...res!.moods.map((m) => ({ value: m, label: m })),
                            ]}
                        />
                    </div>
                )}
                <div className="w-32 shrink-0">
                    <AppSelect
                        value={sort}
                        onValueChange={(val) => setSort(val as typeof sort)}
                        className="h-9 bg-card text-xs"
                        options={[
                            { value: 'recent', label: t('Latest', 'تازه‌ترین') },
                            { value: 'top_rated', label: t('Top rated', 'بیشترین امتیاز') },
                            { value: 'most_liked', label: t('Most liked', 'محبوب‌ترین') },
                        ]}
                    />
                </div>
            </div>

            {error && (
                <p
                    role="alert"
                    className="rounded-lg border border-destructive/40 bg-destructive/10 p-3 text-xs text-danger-text"
                >
                    {error}
                </p>
            )}

            {featured &&
                (() => {
                    const pal = ambientArtworkPalette(featured.album || featured.artist || featured.title);
                    return (
                        <article
                            data-showcase-featured
                            className="overflow-hidden rounded-2xl border border-border/75 bg-card shadow-sm transition-shadow hover:shadow-md"
                            style={{
                                background: `linear-gradient(135deg, ${pal.from}22, ${pal.via}14 55%, var(--card))`,
                            }}
                        >
                            <div className="grid gap-5 p-5 sm:grid-cols-[auto_minmax(0,1fr)] sm:items-center sm:p-6">
                                <Artwork
                                    source={
                                        featured.cover_file_id ? `/files/${featured.cover_file_id}/preview` : undefined
                                    }
                                    seed={featured.album || featured.artist || featured.title}
                                    className="size-32 rounded-2xl shadow-lg sm:size-40"
                                />
                                <div className="min-w-0 space-y-2.5">
                                    <div className="flex flex-wrap items-center gap-1.5">
                                        <Badge className="bg-amber-500/15 text-amber-800 dark:text-amber-200">
                                            {t('Featured story', 'معرفی برگزیده')}
                                        </Badge>
                                        {featured.release_year && (
                                            <Badge variant="secondary">{featured.release_year}</Badge>
                                        )}
                                        {featured.genre && <Badge variant="outline">{featured.genre}</Badge>}
                                        {featured.mood && <Badge variant="outline">{featured.mood}</Badge>}
                                    </div>
                                    <h3 className="text-xl font-bold leading-snug sm:text-2xl">
                                        <bdi>{featured.headline || featured.title}</bdi>
                                    </h3>
                                    <p className="text-xs font-medium text-muted-foreground sm:text-sm">
                                        <bdi>{featured.title}</bdi> ·{' '}
                                        <bdi>{featured.artist || t('Unknown artist', 'هنرمند نامشخص')}</bdi>
                                    </p>
                                    {featured.story && (
                                        <p className="line-clamp-3 text-sm leading-7 text-foreground/85">
                                            {featured.story}
                                        </p>
                                    )}
                                    {featured.fun_facts[0] && (
                                        <p className="flex items-start gap-1.5 rounded-lg bg-amber-500/10 px-2.5 py-1.5 text-xs text-foreground/90">
                                            <Lightbulb
                                                className="mt-0.5 size-3.5 shrink-0 text-amber-600 dark:text-amber-400"
                                                aria-hidden="true"
                                            />
                                            <span className="line-clamp-2">{featured.fun_facts[0]}</span>
                                        </p>
                                    )}
                                    <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
                                        <div className="flex items-center gap-3 text-xs text-muted-foreground">
                                            <span className="inline-flex items-center gap-1 tabular-nums">
                                                <Heart
                                                    className={
                                                        featured.actor_liked
                                                            ? 'size-3.5 fill-rose-500 text-rose-500'
                                                            : 'size-3.5'
                                                    }
                                                />
                                                {featured.like_count}
                                            </span>
                                            <span className="inline-flex items-center gap-1 tabular-nums">
                                                <Star className="size-3.5 fill-amber-400 text-amber-500" />
                                                {featured.rating_average !== null
                                                    ? featured.rating_average.toFixed(1)
                                                    : '—'}
                                            </span>
                                            <span className="inline-flex items-center gap-1 tabular-nums">
                                                <MessageSquare className="size-3.5" />
                                                {featured.comment_count}
                                            </span>
                                        </div>
                                        <Button type="button" size="sm" onClick={() => openDossier(featured)}>
                                            <BookOpen className="size-3.5" aria-hidden="true" />
                                            {t('Read full guide', 'مطالعه کامل معرفی‌نامه')}
                                        </Button>
                                    </div>
                                </div>
                            </div>
                        </article>
                    );
                })()}

            {gridItems.length > 0 ? (
                <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-3">
                    {gridItems.map((item) => {
                        const pal = ambientArtworkPalette(item.album || item.artist || item.title);
                        return (
                            <article
                                key={item.track_id}
                                data-showcase-card={item.track_id}
                                className="interactive-card flex flex-col justify-between gap-3 overflow-hidden rounded-2xl border border-border/75 bg-card p-4 shadow-2xs hover:border-primary/40"
                            >
                                <div className="space-y-3">
                                    <div className="flex items-start gap-3">
                                        <Artwork
                                            source={
                                                item.cover_file_id ? `/files/${item.cover_file_id}/preview` : undefined
                                            }
                                            seed={item.album || item.artist || item.title}
                                            className="size-16 rounded-xl shadow-xs"
                                        />
                                        <div className="min-w-0 flex-1 space-y-1">
                                            <div className="flex flex-wrap gap-1">
                                                {item.release_year && (
                                                    <Badge
                                                        variant="secondary"
                                                        className="px-1.5 py-0 text-[10px] tabular-nums"
                                                    >
                                                        {item.release_year}
                                                    </Badge>
                                                )}
                                                {item.mood && (
                                                    <Badge variant="outline" className="px-1.5 py-0 text-[10px]">
                                                        {item.mood}
                                                    </Badge>
                                                )}
                                            </div>
                                            <h3 className="line-clamp-2 text-sm font-semibold leading-snug">
                                                <bdi>{item.headline || item.title}</bdi>
                                            </h3>
                                            <p className="truncate text-xs text-muted-foreground">
                                                <bdi>{item.artist || t('Unknown artist', 'هنرمند نامشخص')}</bdi>
                                            </p>
                                        </div>
                                    </div>
                                    {item.story && (
                                        <p className="line-clamp-3 text-xs leading-6 text-foreground/85">
                                            {item.story}
                                        </p>
                                    )}
                                    {item.fun_facts[0] && (
                                        <p
                                            className="line-clamp-2 rounded-lg px-2.5 py-1.5 text-[11px] leading-5"
                                            style={{ backgroundColor: `${pal.from}14` }}
                                        >
                                            <Lightbulb
                                                className="me-1 inline size-3 text-amber-500"
                                                aria-hidden="true"
                                            />
                                            {item.fun_facts[0]}
                                        </p>
                                    )}
                                </div>
                                <div className="flex items-center justify-between gap-2 border-t border-border/55 pt-2.5 text-xs">
                                    <div className="flex items-center gap-2.5 text-muted-foreground tabular-nums">
                                        <span className="inline-flex items-center gap-1">
                                            <Heart
                                                className={
                                                    item.actor_liked ? 'size-3 fill-rose-500 text-rose-500' : 'size-3'
                                                }
                                            />
                                            {item.like_count}
                                        </span>
                                        <span className="inline-flex items-center gap-1">
                                            <Star className="size-3 fill-amber-400 text-amber-500" />
                                            {item.rating_average !== null ? item.rating_average.toFixed(1) : '—'}
                                        </span>
                                        <span className="inline-flex items-center gap-1">
                                            <MessageSquare className="size-3" />
                                            {item.comment_count}
                                        </span>
                                    </div>
                                    <Button
                                        type="button"
                                        size="sm"
                                        variant="outline"
                                        className="h-7 px-2.5 text-xs"
                                        onClick={() => openDossier(item)}
                                    >
                                        {t('Open', 'مشاهده')}
                                    </Button>
                                </div>
                            </article>
                        );
                    })}
                </div>
            ) : !featured && !loading ? (
                <div className="flex flex-col items-center justify-center gap-3 rounded-2xl border border-dashed bg-card p-10 text-center">
                    <BookOpen className="size-8 text-amber-500/80" aria-hidden="true" />
                    <div className="space-y-1">
                        <p className="text-sm font-medium">
                            {t('No published music guides yet', 'هنوز معرفی‌نامه‌ای منتشر نشده است')}
                        </p>
                        <p className="max-w-md text-xs leading-6 text-muted-foreground">
                            {t(
                                'Pick a favorite track from your library to write its backstory, artist bio, fun facts, credits, and synced lyrics—and publish it voluntarily.',
                                'یک آهنگ محبوب از کتابخانه‌تان انتخاب کنید، داستان ساخت، معرفی هنرمند، نکات جالب، عوامل و متن شعر آن را بنویسید و در صورت تمایل اینجا منتشر کنید.',
                            )}
                        </p>
                    </div>
                    <Button type="button" size="sm" onClick={writeFirstAvailable}>
                        <PenLine className="size-3.5" aria-hidden="true" />
                        {t('Create first music guide', 'ایجاد اولین معرفی‌نامه')}
                    </Button>
                </div>
            ) : null}

            <TrackDossierSheet
                trackId={activeTrackId}
                initialMode={activeMode}
                onClose={() => setActiveTrackId(null)}
                onSaved={() => void load()}
            />
        </section>
    );
}
