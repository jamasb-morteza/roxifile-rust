import { useEffect, useMemo, useRef, useState } from 'react';
import {
    Headphones,
    Heart,
    ListMusic,
    Play,
    Search,
    ArrowDown,
    ArrowUp,
    MoreHorizontal,
    LocateFixed,
} from 'lucide-react';
import { Button } from '../ui/button';
import { Input } from '../ui/input';
import Artwork from './Artwork';
import { timeLabel, type MusicTrack } from './player-state';
import type { MusicPlayer } from './useMusicPlayer';
import type { Locale } from '../../lib/catalog-ui';

export type MusicCollection = { id: string; name: string; trackIds: readonly string[] };
export type LibraryView = 'all' | 'favorites' | 'recent' | 'albums' | 'artists' | 'playlist';
const PAGE_SIZE = 20;
export default function MusicLibrary({
    tracks,
    collections,
    favorites,
    recent,
    view,
    collectionId,
    player,
    locale,
    onFavorite,
}: {
    tracks: readonly MusicTrack[];
    collections: readonly MusicCollection[];
    favorites: readonly string[];
    recent: readonly string[];
    view: LibraryView;
    collectionId?: string;
    player: MusicPlayer;
    locale: Locale;
    onFavorite: (id: string) => void;
}) {
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const [query, setQuery] = useState('');
    const [sort, setSort] = useState<'title' | 'artist' | 'album' | 'duration'>('title');
    const [descending, setDescending] = useState(false);
    const [group, setGroup] = useState('');
    const [page, setPage] = useState(1);
    const [menu, setMenu] = useState<string | null>(null);
    const focusRequested = useRef(false);
    const list = useRef<HTMLElement>(null);
    const collection = collections.find((c) => c.id === collectionId);
    const matching = useMemo(() => {
        const q = query.trim().toLocaleLowerCase();
        const subset = tracks.filter((track) => {
            if (view === 'favorites' && !favorites.includes(track.id)) return false;
            if (view === 'recent' && !recent.includes(track.id)) return false;
            if (view === 'playlist' && !collection?.trackIds.includes(track.id)) return false;
            if (group && (view === 'albums' ? track.album : view === 'artists' ? track.artist : '') !== group)
                return false;
            return !q || [track.title, track.artist, track.album].some((v) => v.toLocaleLowerCase().includes(q));
        });
        return [...subset].sort((a, b) => {
            const result =
                sort === 'duration' ? (a.duration ?? 0) - (b.duration ?? 0) : a[sort].localeCompare(b[sort], locale);
            return descending ? -result : result;
        });
    }, [tracks, query, view, favorites, recent, collection, group, sort, descending, locale]);
    const pages = Math.max(1, Math.ceil(matching.length / PAGE_SIZE));
    const currentPage = Math.min(page, pages);
    const rows = matching.slice((currentPage - 1) * PAGE_SIZE, currentPage * PAGE_SIZE);
    const heading =
        view === 'favorites'
            ? t('Favorites', 'علاقه‌مندی‌ها')
            : view === 'recent'
              ? t('Recently played', 'پخش‌شده‌های اخیر')
              : view === 'albums'
                ? t('Albums', 'آلبوم‌ها')
                : view === 'artists'
                  ? t('Artists', 'هنرمندان')
                  : view === 'playlist'
                    ? (collection?.name ?? t('Playlist', 'فهرست پخش'))
                    : t('Music library', 'کتابخانه موسیقی');
    function focusTrack() {
        const i = matching.findIndex((item) => item.id === player.track?.id);
        if (i < 0) return;
        focusRequested.current = true;
        const next = Math.floor(i / PAGE_SIZE) + 1;
        if (next === currentPage) focusCurrentRow();
        else setPage(next);
    }
    function focusCurrentRow() {
        if (!focusRequested.current) return;
        focusRequested.current = false;
        const row = list.current?.querySelector<HTMLElement>('[data-music-track][aria-current=true]');
        row?.scrollIntoView({ block: 'nearest' });
        row?.focus();
    }
    useEffect(focusCurrentRow, [currentPage]);
    return (
        <main className="mx-auto max-w-screen-xl space-y-4 p-3 sm:p-6">
            <header className="flex flex-wrap items-center justify-between gap-3">
                <div className="min-w-0">
                    <h1 className="text-xl font-semibold tracking-tight wrap-anywhere">{heading}</h1>
                    <p className="text-sm text-muted-foreground">
                        {matching.length} {t('tracks', 'قطعه')}
                    </p>
                </div>
                <div className="flex flex-wrap gap-2">
                    <Button
                        size="sm"
                        variant="outline"
                        disabled={!matching.some((track) => track.id === player.track?.id)}
                        onClick={focusTrack}
                    >
                        <LocateFixed />
                        {t('Current track', 'قطعه فعلی')}
                    </Button>
                    <Button size="sm" disabled={!matching.length} onClick={() => player.select(matching[0], matching)}>
                        <Play />
                        {t('Play all', 'پخش همه')}
                    </Button>
                </div>
            </header>
            <div className="flex flex-wrap items-center gap-2">
                <div className="relative min-w-0 flex-1 basis-48">
                    <Search className="pointer-events-none absolute start-3 top-1/2 size-4 -translate-y-1/2 text-muted-foreground" />
                    <Input
                        type="search"
                        aria-label={t('Search tracks', 'جست‌وجوی قطعات')}
                        className="ps-9"
                        placeholder={t('Title, artist or album…', 'نام قطعه، هنرمند یا آلبوم…')}
                        value={query}
                        onChange={(e) => {
                            setQuery(e.target.value);
                            setPage(1);
                        }}
                    />
                </div>
                {(view === 'albums' || view === 'artists') && (
                    <select
                        aria-label={t('Group', 'گروه')}
                        className="h-9 max-w-full rounded-md border border-input bg-background px-2 text-sm"
                        value={group}
                        onChange={(e) => {
                            setGroup(e.target.value);
                            setPage(1);
                        }}
                    >
                        <option value="">{t('All', 'همه')}</option>
                        {[...new Set(tracks.map((track) => (view === 'albums' ? track.album : track.artist)))].map(
                            (name) => (
                                <option key={name}>{name}</option>
                            ),
                        )}
                    </select>
                )}
                <select
                    aria-label={t('Sort tracks', 'مرتب‌سازی قطعات')}
                    className="h-9 rounded-md border border-input bg-background px-2 text-sm"
                    value={sort}
                    onChange={(e) => {
                        setSort(e.target.value as typeof sort);
                        setPage(1);
                    }}
                >
                    <option value="title">{t('Title', 'عنوان')}</option>
                    <option value="artist">{t('Artist', 'هنرمند')}</option>
                    <option value="album">{t('Album', 'آلبوم')}</option>
                    <option value="duration">{t('Duration', 'مدت')}</option>
                </select>
                <Button
                    size="icon"
                    variant="outline"
                    aria-label={t('Reverse sort', 'معکوس ترتیب')}
                    aria-pressed={descending}
                    onClick={() => {
                        setDescending((v) => !v);
                        setPage(1);
                    }}
                >
                    {descending ? <ArrowDown /> : <ArrowUp />}
                </Button>
            </div>
            <section
                ref={list}
                aria-label={t('Track list', 'فهرست قطعات')}
                className="min-w-0 overflow-hidden rounded-lg border bg-card"
            >
                <div className="grid grid-cols-[minmax(0,1fr)_auto] items-center gap-2 border-b bg-muted/40 px-3 py-2 text-xs text-muted-foreground md:grid-cols-[minmax(0,1fr)_minmax(0,0.65fr)_5rem_5.5rem]">
                    <span>{t('Title', 'عنوان')}</span>
                    <span className="hidden md:block">{t('Album', 'آلبوم')}</span>
                    <span className="hidden md:block">{t('Duration', 'مدت')}</span>
                    <span className="text-end">{t('Actions', 'عملیات')}</span>
                </div>
                {rows.length ? (
                    <ul className="divide-y">
                        {rows.map((item) => {
                            const active = player.track?.id === item.id;
                            return (
                                <li
                                    key={item.id}
                                    data-music-track={item.id}
                                    aria-current={active || undefined}
                                    tabIndex={-1}
                                    className={
                                        'grid min-w-0 grid-cols-[minmax(0,1fr)_auto] items-center gap-2 p-2 outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring md:grid-cols-[minmax(0,1fr)_minmax(0,0.65fr)_5rem_5.5rem] ' +
                                        (active ? 'bg-accent' : 'hover:bg-muted/40')
                                    }
                                >
                                    <button
                                        className="flex min-w-0 items-center gap-3 rounded-sm text-start focus-visible:outline-2 focus-visible:outline-ring"
                                        aria-label={
                                            (active && player.playing ? t('Pause', 'توقف پخش') : t('Play', 'پخش')) +
                                            ': ' +
                                            item.title
                                        }
                                        onClick={() => (active ? player.togglePlay() : player.select(item, matching))}
                                    >
                                        <Artwork key={item.id} source={item.artwork} />
                                        <span className="min-w-0">
                                            <span className="flex items-center gap-1 text-sm font-medium wrap-anywhere">
                                                {active && <Headphones className="size-3.5 shrink-0" />}
                                                {item.title}
                                            </span>
                                            <span className="block text-xs text-muted-foreground wrap-anywhere">
                                                {item.artist}
                                                <span className="md:hidden"> · {timeLabel(item.duration)}</span>
                                            </span>
                                        </span>
                                    </button>
                                    <span className="hidden truncate text-sm text-muted-foreground md:block">
                                        {item.album}
                                    </span>
                                    <span
                                        dir="ltr"
                                        className="hidden text-sm tabular-nums text-muted-foreground md:block"
                                    >
                                        {timeLabel(item.duration)}
                                    </span>
                                    <div className="flex items-center justify-end gap-1">
                                        <Button
                                            variant="ghost"
                                            size="icon"
                                            aria-label={t('Favorite', 'علاقه‌مندی') + ': ' + item.title}
                                            aria-pressed={favorites.includes(item.id)}
                                            onClick={() => onFavorite(item.id)}
                                        >
                                            <Heart className={favorites.includes(item.id) ? 'fill-current' : ''} />
                                        </Button>
                                        <Button
                                            variant="ghost"
                                            size="icon"
                                            aria-label={t('Track details', 'جزئیات قطعه') + ': ' + item.title}
                                            aria-expanded={menu === item.id}
                                            onClick={() => setMenu(menu === item.id ? null : item.id)}
                                        >
                                            <MoreHorizontal />
                                        </Button>
                                    </div>
                                    {menu === item.id && (
                                        <div className="col-span-full rounded-md bg-muted/50 p-2 text-xs text-muted-foreground wrap-anywhere">
                                            {item.artist} · {item.album} · {timeLabel(item.duration)}{' '}
                                            <Button variant="ghost" size="sm" onClick={() => setMenu(null)}>
                                                {t('Close', 'بستن')}
                                            </Button>
                                        </div>
                                    )}
                                </li>
                            );
                        })}
                    </ul>
                ) : (
                    <div className="p-10 text-center text-sm text-muted-foreground">
                        <ListMusic className="mx-auto mb-2 size-7" />
                        {t('No matching tracks', 'قطعه‌ای یافت نشد')}
                    </div>
                )}
                {pages > 1 && (
                    <nav
                        aria-label={t('Track pages', 'صفحات قطعات')}
                        className="flex flex-wrap items-center justify-end gap-2 border-t p-2 text-sm"
                    >
                        <Button
                            size="sm"
                            variant="outline"
                            disabled={currentPage <= 1}
                            onClick={() => setPage(currentPage - 1)}
                        >
                            {t('Previous', 'قبلی')}
                        </Button>
                        <bdi>
                            {currentPage} / {pages}
                        </bdi>
                        <Button
                            size="sm"
                            variant="outline"
                            disabled={currentPage >= pages}
                            onClick={() => setPage(currentPage + 1)}
                        >
                            {t('Next', 'بعدی')}
                        </Button>
                    </nav>
                )}
            </section>
        </main>
    );
}
