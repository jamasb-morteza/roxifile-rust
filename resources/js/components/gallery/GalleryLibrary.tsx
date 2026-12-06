import { useEffect, useMemo, useRef, useState } from 'react';
import { Album, Check, Heart, Image as ImageIcon, Search, X } from 'lucide-react';
import { Button } from '../ui/button';
import { Input } from '../ui/input';
import { Skeleton } from '../ui/skeleton';
import GalleryThumbnail from './GalleryThumbnail';
import GalleryViewer from './GalleryViewer';
import {
    assetDay,
    dayLabel,
    filterAssets,
    groupAssets,
    type GalleryAlbum,
    type GalleryAsset,
    type GalleryView,
} from './gallery-state';

const PAGE_SIZE = 24;
const MAX_SELECTION = 100;
export default function GalleryLibrary({
    assets,
    albums,
    favorites,
    view,
    albumId,
    locale,
    onOpenAlbum,
    onFavorite,
    onAlbumMembership,
    downloadHref,
    status = 'ready',
    onRetry,
}: {
    assets: readonly GalleryAsset[];
    albums: readonly GalleryAlbum[];
    favorites: readonly string[];
    view: GalleryView;
    albumId?: string;
    locale: 'en' | 'fa';
    onOpenAlbum: (id: string) => void;
    onFavorite: (id: string) => void;
    onAlbumMembership: (albumId: string, ids: readonly string[], action: 'add' | 'remove') => void;
    downloadHref?: (asset: GalleryAsset) => string | undefined;
    status?: 'loading' | 'ready' | 'error';
    onRetry?: () => void;
}) {
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const [query, setQuery] = useState('');
    const [type, setType] = useState<'all' | 'photo' | 'video'>('all');
    const [month, setMonth] = useState('');
    const [limit, setLimit] = useState(PAGE_SIZE);
    const [selecting, setSelecting] = useState(false);
    const [selected, setSelected] = useState<string[]>([]);
    const [albumTarget, setAlbumTarget] = useState('');
    const [viewer, setViewer] = useState<{ id: string; ids: string[] } | null>(null);
    const trigger = useRef<HTMLButtonElement | null>(null);
    const byId = useMemo(() => new Map(assets.map((a) => [a.id, a])), [assets]);
    const album = albums.find((a) => a.id === albumId);
    const matching = useMemo(
        () => filterAssets(assets, view, favorites, album, query, type, month),
        [assets, view, favorites, album, query, type, month],
    );
    const groups = useMemo(() => groupAssets(matching), [matching]);
    const ordered = useMemo(() => groups.flatMap((g) => g.items), [groups]);
    const visibleGroups = useMemo(() => groupAssets(ordered.slice(0, limit)), [ordered, limit]);
    const months = [...new Set(assets.map((a) => assetDay(a).date?.slice(0, 7) ?? 'unknown'))].sort((a, b) =>
        a === 'unknown' ? 1 : b === 'unknown' ? -1 : b.localeCompare(a),
    );
    const visibleIds = new Set(ordered.map((a) => a.id));
    const chosen = selected.filter((id) => visibleIds.has(id));
    const current = viewer ? byId.get(viewer.id) : undefined;
    const sequence = viewer
        ? viewer.ids.flatMap((id) => {
              const a = byId.get(id);
              return a ? [a] : [];
          })
        : [];
    function clearSelection() {
        setSelected([]);
        setSelecting(false);
        setAlbumTarget('');
    }
    function resetFilter() {
        setLimit(PAGE_SIZE);
        clearSelection();
    }
    function toggle(id: string) {
        setSelected((old) =>
            old.includes(id) ? old.filter((x) => x !== id) : old.length < MAX_SELECTION ? [...old, id] : old,
        );
    }
    function closeViewer() {
        setViewer(null);
        requestAnimationFrame(() => {
            if (trigger.current?.isConnected) trigger.current.focus();
        });
    }
    useEffect(() => {
        function invalidate() {
            setViewer(null);
            clearSelection();
        }
        function storage(event: StorageEvent) {
            if (
                event.key === null ||
                event.key === 'roxifile.offline-owner.v1' ||
                event.key === 'roxifile.offline-epoch.v1'
            )
                invalidate();
        }
        window.addEventListener('roxifile:offline-owner-change', invalidate);
        window.addEventListener('storage', storage);
        window.addEventListener('pagehide', invalidate);
        return () => {
            window.removeEventListener('roxifile:offline-owner-change', invalidate);
            window.removeEventListener('storage', storage);
            window.removeEventListener('pagehide', invalidate);
        };
    }, []);
    const heading =
        view === 'videos'
            ? t('Videos', 'ویدیوها')
            : view === 'favorites'
              ? t('Favorites', 'علاقه‌مندی‌ها')
              : view === 'albums'
                ? t('Albums', 'آلبوم‌ها')
                : view === 'album'
                  ? (album?.name ?? t('Album', 'آلبوم'))
                  : t('Photos', 'تصاویر');
    const matchingAlbums = albums.filter((a) => a.name.toLocaleLowerCase().includes(query.trim().toLocaleLowerCase()));
    return (
        <main className="mx-auto max-w-screen-xl space-y-4 p-3 sm:p-6" data-gallery-library>
            <header className="flex flex-wrap items-center justify-between gap-3">
                <div className="min-w-0">
                    <h1 className="text-xl font-semibold tracking-tight wrap-anywhere">{heading}</h1>
                    {status === 'ready' && (
                        <p className="text-sm text-muted-foreground">
                            {view === 'albums'
                                ? matchingAlbums.length + ' ' + t('albums', 'آلبوم')
                                : matching.length + ' ' + t('items', 'رسانه')}
                        </p>
                    )}
                </div>
                {view !== 'albums' && status === 'ready' && (
                    <Button
                        size="sm"
                        variant="outline"
                        aria-pressed={selecting}
                        disabled={!ordered.length}
                        onClick={() => (selecting ? clearSelection() : setSelecting(true))}
                    >
                        <Check />
                        {selecting ? t('Done', 'تمام') : t('Select', 'انتخاب')}
                    </Button>
                )}
            </header>
            <div className="flex flex-wrap items-center gap-2">
                <div className="relative min-w-0 flex-1 basis-44">
                    <Search className="pointer-events-none absolute start-3 top-1/2 size-4 -translate-y-1/2 text-muted-foreground" />
                    <Input
                        type="search"
                        aria-label={t('Search gallery', 'جست‌وجوی گالری')}
                        className="ps-9"
                        placeholder={
                            view === 'albums'
                                ? t('Search albums…', 'جست‌وجوی آلبوم…')
                                : t('Search photos and videos…', 'جست‌وجوی تصویر و ویدیو…')
                        }
                        value={query}
                        onChange={(e) => {
                            setQuery(e.target.value);
                            resetFilter();
                        }}
                    />
                </div>
                {view !== 'albums' && (
                    <>
                        <select
                            aria-label={t('Media type', 'نوع رسانه')}
                            value={type}
                            onChange={(e) => {
                                setType(e.target.value as typeof type);
                                resetFilter();
                            }}
                            className="h-9 max-w-full rounded-md border border-input bg-background px-2 text-sm"
                        >
                            <option value="all">{t('All types', 'همه انواع')}</option>
                            <option value="photo">{t('Photos', 'تصاویر')}</option>
                            <option value="video">{t('Videos', 'ویدیوها')}</option>
                        </select>
                        <select
                            aria-label={t('Month', 'ماه میلادی')}
                            value={month}
                            onChange={(e) => {
                                setMonth(e.target.value);
                                resetFilter();
                            }}
                            className="h-9 max-w-full rounded-md border border-input bg-background px-2 text-sm"
                        >
                            <option value="">{t('All dates', 'همه تاریخ‌ها')}</option>
                            {months.map((m) => (
                                <option key={m} value={m}>
                                    {m === 'unknown'
                                        ? t('Unknown date', 'تاریخ نامشخص')
                                        : new Intl.DateTimeFormat(locale, {
                                              calendar: 'gregory',
                                              month: 'long',
                                              year: 'numeric',
                                              timeZone: 'UTC',
                                          }).format(new Date(m + '-01T00:00:00Z'))}
                                </option>
                            ))}
                        </select>
                    </>
                )}
            </div>
            {status === 'loading' ? (
                <div role="status" className="space-y-3">
                    <p className="text-sm text-muted-foreground">{t('Loading gallery…', 'در حال بارگذاری گالری…')}</p>
                    <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
                        {Array.from({ length: 8 }, (_, i) => (
                            <Skeleton key={i} className="aspect-[4/3]" />
                        ))}
                    </div>
                </div>
            ) : status === 'error' ? (
                <div role="alert" className="rounded-md border p-4 text-sm">
                    {t('Gallery unavailable', 'گالری در دسترس نیست')}
                    {onRetry && (
                        <Button size="sm" variant="outline" className="ms-2" onClick={onRetry}>
                            {t('Retry', 'تلاش مجدد')}
                        </Button>
                    )}
                </div>
            ) : (
                <>
                    {view === 'albums' ? (
                        matchingAlbums.length ? (
                            <div className="grid grid-cols-2 gap-3 sm:grid-cols-3 xl:grid-cols-4">
                                {matchingAlbums.map((a) => {
                                    const members = a.assetIds.flatMap((id) => {
                                        const item = byId.get(id);
                                        return item ? [item] : [];
                                    });
                                    return (
                                        <button
                                            key={a.id}
                                            data-gallery-album={a.id}
                                            className="min-w-0 rounded-lg border p-2 text-start hover:bg-accent focus-visible:outline-2 focus-visible:outline-ring"
                                            onClick={() => onOpenAlbum(a.id)}
                                        >
                                            {members[0] ? (
                                                <GalleryThumbnail
                                                    key={members[0].id}
                                                    asset={members[0]}
                                                    locale={locale}
                                                />
                                            ) : (
                                                <span className="flex aspect-[4/3] items-center justify-center rounded-md bg-muted">
                                                    <Album className="text-muted-foreground" />
                                                </span>
                                            )}
                                            <p className="mt-2 truncate text-sm font-medium">{a.name}</p>
                                            <p className="text-xs text-muted-foreground">
                                                {members.length} {t('items', 'رسانه')}
                                            </p>
                                        </button>
                                    );
                                })}
                            </div>
                        ) : (
                            <Empty label={t('No matching albums', 'آلبومی یافت نشد')} />
                        )
                    ) : (
                        <>
                            {selecting && (
                                <div
                                    data-gallery-selection
                                    className="flex flex-wrap items-center gap-2 rounded-md border bg-muted/40 p-2 text-sm"
                                >
                                    <span role="status">
                                        {chosen.length} {t('selected', 'انتخاب شده')}
                                    </span>
                                    <Button variant="ghost" size="sm" onClick={clearSelection}>
                                        <X />
                                        {t('Clear', 'پاک کردن')}
                                    </Button>
                                    {albums.length > 0 && (
                                        <>
                                            <select
                                                aria-label={t('Destination album', 'آلبوم مقصد')}
                                                value={albumTarget}
                                                onChange={(e) => setAlbumTarget(e.target.value)}
                                                className="min-w-0 max-w-full rounded-md border bg-background px-2 py-1.5"
                                            >
                                                <option value="">{t('Choose album', 'انتخاب آلبوم')}</option>
                                                {albums.map((a) => (
                                                    <option key={a.id} value={a.id}>
                                                        {a.name}
                                                    </option>
                                                ))}
                                            </select>
                                            <Button
                                                size="sm"
                                                disabled={!chosen.length || !albumTarget}
                                                onClick={() => {
                                                    onAlbumMembership(albumTarget, chosen, 'add');
                                                    clearSelection();
                                                }}
                                            >
                                                {t('Add to album', 'افزودن به آلبوم')}
                                            </Button>
                                        </>
                                    )}
                                    {view === 'album' && album && (
                                        <Button
                                            size="sm"
                                            variant="outline"
                                            disabled={!chosen.length}
                                            onClick={() => {
                                                onAlbumMembership(album.id, chosen, 'remove');
                                                clearSelection();
                                            }}
                                        >
                                            {t('Remove from album', 'حذف از آلبوم')}
                                        </Button>
                                    )}
                                </div>
                            )}
                            {visibleGroups.length ? (
                                visibleGroups.map((g) => (
                                    <section
                                        key={g.date ?? 'unknown'}
                                        data-gallery-day={g.date ?? 'unknown'}
                                        className="space-y-2"
                                    >
                                        <div className="flex flex-wrap items-baseline gap-2">
                                            <h2 className="text-sm font-semibold">{dayLabel(g.date, locale)}</h2>
                                            {g.items.some((a) => assetDay(a).source === 'added') && (
                                                <span className="text-xs text-muted-foreground">
                                                    {t('Includes added dates', 'شامل تاریخ افزودن')}
                                                </span>
                                            )}
                                        </div>
                                        <div className="grid grid-cols-2 gap-2 sm:grid-cols-3 lg:grid-cols-4 xl:grid-cols-5">
                                            {g.items.map((asset) => {
                                                const active = chosen.includes(asset.id);
                                                return (
                                                    <article
                                                        key={asset.id}
                                                        data-gallery-asset={asset.id}
                                                        className={
                                                            'min-w-0 overflow-hidden rounded-lg border bg-card p-1.5 ' +
                                                            (active ? 'ring-2 ring-ring' : '')
                                                        }
                                                    >
                                                        <button
                                                            className="relative block w-full rounded-md text-start focus-visible:outline-2 focus-visible:outline-ring"
                                                            aria-label={
                                                                (selecting
                                                                    ? t('Select', 'انتخاب')
                                                                    : t('Open', 'باز کردن')) +
                                                                ': ' +
                                                                asset.name
                                                            }
                                                            aria-pressed={selecting ? active : undefined}
                                                            onClick={(e) => {
                                                                if (selecting) toggle(asset.id);
                                                                else {
                                                                    trigger.current = e.currentTarget;
                                                                    setViewer({
                                                                        id: asset.id,
                                                                        ids: ordered.map((a) => a.id),
                                                                    });
                                                                }
                                                            }}
                                                        >
                                                            <GalleryThumbnail
                                                                key={asset.thumbnail ?? 'missing'}
                                                                asset={asset}
                                                                locale={locale}
                                                            />
                                                            {selecting && (
                                                                <span
                                                                    className={
                                                                        'absolute start-2 top-2 flex size-5 items-center justify-center rounded border bg-background ' +
                                                                        (active
                                                                            ? 'bg-primary text-primary-foreground'
                                                                            : '')
                                                                    }
                                                                >
                                                                    {active && <Check className="size-4" />}
                                                                </span>
                                                            )}
                                                        </button>
                                                        <div className="flex min-w-0 items-center gap-1">
                                                            <div className="min-w-0 flex-1">
                                                                <p
                                                                    title={asset.name}
                                                                    className="truncate text-xs font-medium"
                                                                >
                                                                    {asset.name}
                                                                </p>
                                                                {assetDay(asset).source === 'added' && (
                                                                    <p className="truncate text-[10px] text-muted-foreground">
                                                                        {t('Added date', 'تاریخ افزودن')}
                                                                    </p>
                                                                )}
                                                            </div>
                                                            <Button
                                                                variant="ghost"
                                                                size="icon"
                                                                aria-label={
                                                                    t('Favorite', 'علاقه‌مندی') + ': ' + asset.name
                                                                }
                                                                aria-pressed={favorites.includes(asset.id)}
                                                                onClick={() => onFavorite(asset.id)}
                                                            >
                                                                <Heart
                                                                    className={
                                                                        favorites.includes(asset.id)
                                                                            ? 'fill-current'
                                                                            : ''
                                                                    }
                                                                />
                                                            </Button>
                                                        </div>
                                                    </article>
                                                );
                                            })}
                                        </div>
                                    </section>
                                ))
                            ) : (
                                <Empty label={t('No matching media', 'رسانه‌ای یافت نشد')} />
                            )}
                            {ordered.length > limit && (
                                <div className="flex justify-center">
                                    <Button variant="outline" onClick={() => setLimit((n) => n + PAGE_SIZE)}>
                                        {t('Load more', 'نمایش بیشتر')}
                                    </Button>
                                </div>
                            )}
                        </>
                    )}
                </>
            )}
            {status === 'ready' && viewer && current && (
                <GalleryViewer
                    assets={sequence}
                    asset={current}
                    onChange={(id) => setViewer((old) => (old ? { ...old, id } : null))}
                    onClose={closeViewer}
                    locale={locale}
                    favorite={favorites.includes(current.id)}
                    onFavorite={() => onFavorite(current.id)}
                    downloadHref={downloadHref?.(current)}
                />
            )}
        </main>
    );
}
function Empty({ label }: { label: string }) {
    return (
        <div className="rounded-lg border p-10 text-center text-sm text-muted-foreground">
            <ImageIcon className="mx-auto mb-2 size-6" />
            {label}
        </div>
    );
}
