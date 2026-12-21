import { Head, router, usePage } from '@inertiajs/react';
import {
    ArrowLeft,
    ArrowDownWideNarrow,
    LayoutGrid,
    List,
    Search,
    X,
    Clock,
    ListMusic,
    LocateFixed,
    Music,
    Pause,
    Play,
    Plus,
    Radio,
    RefreshCw,
    SlidersHorizontal,
    Sparkles,
} from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { AccountField, useAccountText } from '@/components/account/AccountFields';
import { AddAudioFileModal } from '@/components/music/AddAudioFileModal';
import Artwork from '@/components/music/Artwork';
import { FOCUS_CURRENT_TRACK_EVENT, usePlayback } from '@/components/music/MusicPlayback';
import { timeLabel, type MusicTrack } from '@/components/music/player-state';
import { TelegramSyncPanel } from '@/components/music/TelegramSyncPanel';
import { TrackManageModal, type MusicTagOption } from '@/components/music/TrackManageModal';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { ChoiceCard, ChoiceCardGroup } from '@/components/ui/choice-card';
import { IconBadge } from '@/components/ui/icon-badge';
import { Input } from '@/components/ui/input';
import { PaginationBar } from '@/components/ui/PaginationBar';
import { useNavigationGuard } from '@/layouts/navigation-guard';
import { errorLabel, json, mutate, type PageSizeOption } from '@/lib/catalog-ui';
import { useLocale } from '@/lib/ui-preferences';

import { TrackCollection } from '@/components/music/TrackCollection';
import { MusicFiltersDialog, emptyMusicFilters } from '@/components/music/MusicFiltersDialog';
import { PlaylistTracksDialog, type PlaylistTarget } from '@/components/music/PlaylistTracksDialog';
import { Dialog, DialogContent, DialogHeader, DialogTitle, DialogDescription } from '@/components/ui/dialog';
export type TrackSummary = {
    id: string;
    owner_user_id: string;
    source_kind: string;
    file_id: string | null;
    telegram_document_id: string | null;
    media_chat_id: string | null;
    external_message_id: number | null;
    copied_from_track_id: string | null;
    track_identity: string;
    title: string;
    artist: string;
    album: string;
    genre: string;
    duration_seconds: number;
    size_bytes: number;
    mime_type: string;
    cover_file_id: string | null;
    favorite: boolean;
    rating: number | null;
    play_count: number;
    total_listened_seconds: number;
    completed_count: number;
    skip_count: number;
    last_played_at_unix: string | null;
    tags: string[];
};

export type TrackListResponse = {
    data: TrackSummary[];
    total: number;
    page: number;
    per_page: number;
    has_more: boolean;
};

export type PlaylistSummary = {
    id: string;
    owner_id: string;
    folder_id: string | null;
    name: string;
    description: string;
    kind: string;
    cover_file_id: string | null;
    visibility: string;
    collaborative: boolean;
    allow_guest_playback: boolean;
    allow_contributor_copy: boolean;
    encrypted: boolean;
    follower_count: number;
    like_count: number;
    track_count: number;
    tags: string[];
};

export type PlaylistDetail = {
    playlist: PlaylistSummary;
    role: string | null;
    followed_by_actor: boolean;
    liked_by_actor: boolean;
    tracks: TrackSummary[];
};

export type ListeningEventSummary = {
    id: string;
    track_id: string;
    track_title: string;
    playlist_id: string | null;
    listener_user_id: string | null;
    shared_playback: boolean;
    listened_seconds: number;
    completed: boolean;
    skipped: boolean;
    played_at_unix: string;
};

export type ListeningStatsSummary = {
    total_plays: number;
    total_listened_seconds: number;
    unique_tracks_played: number;
    shared_plays: number;
    shared_listened_seconds: number;
    completed_plays: number;
    skipped_plays: number;
    completion_rate_pct: number;
    top_tracks: TrackSummary[];
    recent_events: ListeningEventSummary[];
};

type MusicView = 'library' | 'favorites' | 'recent' | 'playlists' | 'stats';

function parseView(url: string): MusicView {
    const view = new URLSearchParams(url.split('?')[1]).get('view');
    if (view === 'favorites' || view === 'recent' || view === 'playlists' || view === 'stats') return view;
    return 'library';
}

export default function MusicIndex() {
    const t = useAccountText();
    const locale = useLocale();
    const { url } = usePage();
    const view = parseView(url);

    const isLibrary = view === 'library' || view === 'favorites';
    const listParam = new URLSearchParams(url.split('?')[1]).get('playlist');
    const playlistId = view === 'playlists' && listParam && /^[1-9][0-9]*$/.test(listParam) ? listParam : null;
    const [picker, setPicker] = useState<PlaylistTarget | null>(null);
    const [filters, setFilters] = useState(emptyMusicFilters);
    const [grid, setGrid] = useState(() => {
        try {
            return localStorage.getItem('roxifile.music.view-mode') === 'grid';
        } catch {
            return false;
        }
    });
    function changeLayout(next: boolean) {
        setGrid(next);
        try {
            localStorage.setItem('roxifile.music.view-mode', next ? 'grid' : 'list');
        } catch {
            /* Storage is optional. */
        }
    }
    const [tracks, setTracks] = useState<TrackSummary[]>([]);
    const [totalTracks, setTotalTracks] = useState(0);
    const [playlists, setPlaylists] = useState<PlaylistSummary[]>([]);
    const [selectedPlaylist, setSelectedPlaylist] = useState<PlaylistDetail | null>(null);
    const [stats, setStats] = useState<ListeningStatsSummary | null>(null);
    const [loading, setLoading] = useState(true);
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState<string | null>(null);
    const [notice, setNotice] = useState<string | null>(null);

    const [search, setSearch] = useState('');
    const [sort, setSort] = useState<'recent' | 'title' | 'artist' | 'plays' | 'rating'>('recent');
    const [page, setPage] = useState(1);
    const [perPage, setPerPage] = useState<PageSizeOption>(50);
    const [filtersOpen, setFiltersOpen] = useState(false);
    const [availableTags, setAvailableTags] = useState<MusicTagOption[]>([]);
    const [loadingTags, setLoadingTags] = useState(false);
    const tagsLoadedRef = useRef(false);
    const [managedTrack, setManagedTrack] = useState<TrackSummary | null>(null);

    // Register storage track & Telegram sync modals
    const [registerOpen, setRegisterOpen] = useState(false);
    const [telegramSyncOpen, setTelegramSyncOpen] = useState(false);
    const [syncDefaultPlaylistId, setSyncDefaultPlaylistId] = useState<string | null>(null);

    // Create playlist form
    const [createPlaylistOpen, setCreatePlaylistOpen] = useState(false);
    const [plName, setPlName] = useState('');
    const [plDesc, setPlDesc] = useState('');
    const [plKind, setPlKind] = useState<'manual' | 'smart'>('manual');
    const [plSmartFavorite, setPlSmartFavorite] = useState(true);
    const [plSmartArtist, setPlSmartArtist] = useState('');

    const player = usePlayback();
    const request = useRef<AbortController | null>(null);
    const [query, setQuery] = useState('');

    useEffect(() => {
        const timer = window.setTimeout(() => setQuery(search.trim()), 250);
        return () => window.clearTimeout(timer);
    }, [search]);
    const activeFilterCount = Object.values(filters).filter((value) => value.trim()).length;
    const ensureTagsLoaded = useCallback(() => {
        if (tagsLoadedRef.current) return;
        tagsLoadedRef.current = true;
        setLoadingTags(true);
        void json<{ data: MusicTagOption[] }>('/tags')
            .then((res) => setAvailableTags(res.data))
            .catch(() => {
                tagsLoadedRef.current = false;
            })
            .finally(() => setLoadingTags(false));
    }, []);

    useEffect(() => {
        if (filtersOpen || managedTrack) ensureTagsLoaded();
    }, [filtersOpen, managedTrack, ensureTagsLoaded]);

    useEffect(() => {
        if (typeof window === 'undefined') return;
        const params = new URLSearchParams(url.split('?')[1] ?? window.location.search);
        if (params.get('action') === 'sync') {
            setTelegramSyncOpen(true);
            const clean = new URL(window.location.href);
            clean.searchParams.delete('action');
            window.history.replaceState(window.history.state, '', clean.pathname + clean.search + clean.hash);
        }
    }, [url]);

    const focusCurrentTrack = useCallback(() => {
        if (!player.track) return;
        const row = document.querySelector<HTMLElement>(`[data-music-track="${player.track.id}"]`);
        if (row) {
            row.scrollIntoView({ block: 'nearest' });
            row.focus();
            setNotice(null);
            return;
        }
        setNotice(
            t('The currently playing track is not on this page.', 'قطعهٔ در حال پخش در این صفحه نمایش داده نمی‌شود.'),
        );
    }, [player.track, t]);

    useEffect(() => {
        const handler = () => focusCurrentTrack();
        window.addEventListener(FOCUS_CURRENT_TRACK_EVENT, handler);
        return () => window.removeEventListener(FOCUS_CURRENT_TRACK_EVENT, handler);
    }, [focusCurrentTrack]);

    useNavigationGuard(busy);

    const loadData = useCallback(async () => {
        request.current?.abort();
        const controller = new AbortController();
        request.current = controller;
        const { signal } = controller;
        setLoading(true);
        setError(null);
        try {
            if (view === 'stats' || view === 'recent') {
                const result = await json<ListeningStatsSummary>('/media/stats', { signal });
                if (!signal.aborted) setStats(result);
                return;
            }

            if (view === 'playlists') {
                if (playlistId) {
                    const detail = await json<PlaylistDetail>(`/media/playlists/${playlistId}`, { signal });
                    if (!signal.aborted) setSelectedPlaylist(detail);
                } else {
                    const lists = await json<{ data: PlaylistSummary[] }>('/media/playlists', { signal });
                    if (!signal.aborted) setPlaylists(lists.data);
                }
                return;
            }
            const params = new URLSearchParams({ sort, page: String(page), per_page: String(perPage) });
            if (query) params.set('q', query);
            if (view === 'favorites') params.set('favorite', 'true');

            for (const [key, value] of Object.entries(filters)) if (value.trim()) params.set(key, value.trim());
            const tracksRes = await json<TrackListResponse>(`/media/tracks?${params}`, { signal });
            if (signal.aborted) return;
            setTracks(tracksRes.data);
            setTotalTracks(tracksRes.total);
        } catch (err) {
            if (!signal.aborted) setError(errorLabel(err, locale));
        } finally {
            if (!signal.aborted) setLoading(false);
        }
    }, [filters, locale, page, perPage, query, sort, view, playlistId]);
    useEffect(() => {
        void loadData();
        return () => request.current?.abort();
    }, [loadData]);

    function startTrack(track: TrackSummary, list = tracks, playlistId?: string | null) {
        if (
            track.id === player.track?.id &&
            (playlistId === undefined || playlistId === (player.track.playlistId ?? null))
        ) {
            player.togglePlay();
            return;
        }
        const queue: MusicTrack[] = list.flatMap((item) => {
            const source = item.file_id
                ? `/files/${item.file_id}/preview`
                : item.telegram_document_id
                  ? `/telegram/documents/${item.telegram_document_id}/stream`
                  : null;
            if (!source) return [];
            return [
                {
                    id: item.id,
                    title: item.title,
                    artist: item.artist || t('Unknown artist', 'هنرمند نامشخص'),
                    album: item.album,
                    duration: item.duration_seconds,
                    source,
                    ...(item.cover_file_id ? { artwork: `/files/${item.cover_file_id}/preview` } : {}),
                    ...(playlistId ? { playlistId } : {}),
                },
            ];
        });
        const selected = queue.find((item) => item.id === track.id);
        if (!selected) {
            setError(
                t(
                    'Sync this track or add it to storage before playback.',
                    'برای پخش، قطعه را همگام‌سازی یا به فایل‌ها اضافه کنید.',
                ),
            );
            return;
        }
        setError(null);
        player.select(selected, queue);
    }

    function applyTrackUpdate(updated: TrackSummary) {
        setTracks((prev) => prev.map((tr) => (tr.id === updated.id ? updated : tr)));
        setManagedTrack((prev) => (prev?.id === updated.id ? updated : prev));
        setSelectedPlaylist((prev) =>
            prev ? { ...prev, tracks: prev.tracks.map((tr) => (tr.id === updated.id ? updated : tr)) } : prev,
        );
    }

    async function handleToggleFavorite(track: TrackSummary) {
        setBusy(true);
        setError(null);
        try {
            const updated = await mutate<TrackSummary>(`/media/tracks/${track.id}/preferences`, 'PATCH', {
                favorite: !track.favorite,
            });

            applyTrackUpdate(updated);
            if (view === 'favorites' && !updated.favorite) {
                if (page > 1 && tracks.length === 1) setPage(page - 1);
                else await loadData();
            }
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function handleCreatePlaylist(event: React.FormEvent) {
        event.preventDefault();
        if (!plName.trim()) return;
        setBusy(true);
        setError(null);
        setNotice(null);
        try {
            await mutate('/media/playlists', 'POST', {
                name: plName.trim(),
                description: plDesc.trim() || null,
                kind: plKind,
                smart_rules:
                    plKind === 'smart'
                        ? {
                              favorite: plSmartFavorite || null,
                              artist: plSmartArtist.trim() || null,
                          }
                        : null,
                visibility: 'private',
            });
            setCreatePlaylistOpen(false);
            setPlName('');
            setPlDesc('');
            setPlSmartArtist('');
            setNotice(t('Playlist created.', 'لیست پخش ایجاد شد.'));
            await loadData();
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function removeTrack(track: TrackSummary) {
        if (!selectedPlaylist) return;
        const tid = Number(track.id);
        if (!Number.isSafeInteger(tid) || tid <= 0) return;
        setBusy(true);
        setError(null);
        try {
            await mutate(`/media/playlists/${selectedPlaylist.playlist.id}/tracks`, 'POST', {
                op: 'remove',
                track_ids: [tid],
            });
            await loadData();
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    const heading =
        view === 'favorites'
            ? t('Favorite tracks', 'قطعات مورد علاقه')
            : view === 'recent'
              ? t('Recently played', 'پخش‌های اخیر')
              : view === 'playlists'
                ? t('Playlists', 'لیست‌های پخش')
                : view === 'stats'
                  ? t('Listening statistics', 'آمار گوش دادن')
                  : t('Music library', 'کتابخانه موسیقی');

    const editable =
        selectedPlaylist?.playlist.kind === 'manual' &&
        (selectedPlaylist.role === 'owner' ||
            selectedPlaylist.role === 'editor' ||
            (selectedPlaylist.role === 'contributor' && selectedPlaylist.playlist.collaborative));
    const tabs: [MusicView, string][] = [
        ['library', t('Library', 'کتابخانه')],
        ['favorites', t('Favorites', 'علاقه‌مندی‌ها')],
        ['recent', t('Recent', 'اخیر')],
        ['playlists', t('Playlists', 'لیست‌های پخش')],
        ['stats', t('Stats', 'آمار')],
    ];
    const sourceLabels: Record<string, string> = {
        storage: t('Storage', 'فایل‌ها'),
        chat: t('Telegram', 'تلگرام'),
        copied: t('Copied', 'کپی‌شده'),
    };
    const addLabel = isLibrary
        ? t('Add audio file', 'افزودن فایل صوتی')
        : playlistId
          ? t('Add tracks', 'افزودن قطعه')
          : t('New playlist', 'لیست پخش جدید');
    const syncLabel = t('Telegram sync', 'همگام‌سازی تلگرام');
    const firstTrack = selectedPlaylist?.tracks[0];
    const firstPlaying =
        firstTrack &&
        player.track?.playlistId === playlistId &&
        player.track.id === firstTrack.id &&
        (player.playing || player.loading);
    const count = isLibrary
        ? totalTracks
        : view === 'playlists'
          ? playlistId
              ? selectedPlaylist?.tracks.length
              : playlists.length
          : null;
    return (
        <main lang={locale} dir={locale === 'fa' ? 'rtl' : 'ltr'} className="min-h-full">
            <Head title={heading} />
            <div className="workspace-frame workspace-page">
                <header className="flex min-w-0 items-center justify-between gap-1">
                    <div className="flex min-w-0 items-center gap-2">
                        {playlistId && (
                            <Button
                                size="icon"
                                variant="ghost"
                                className="size-8"
                                data-playlist-back
                                aria-label={t('Back to playlists', 'بازگشت به لیست‌های پخش')}
                                onClick={() => router.visit('/music?view=playlists')}
                            >
                                <ArrowLeft className="rtl:rotate-180" />
                            </Button>
                        )}
                        <h1 className="page-title truncate max-sm:text-base">
                            <bdi>{selectedPlaylist?.playlist.name ?? heading}</bdi>
                        </h1>
                        {count != null && !loading && (
                            <Badge variant="secondary" className="hidden rounded-full tabular-nums sm:inline-flex">
                                {count.toLocaleString(locale)}
                            </Badge>
                        )}
                    </div>
                    <div className="flex shrink-0 items-center gap-1 sm:gap-2">
                        {isLibrary && player.track && (
                            <Button
                                size="icon"
                                variant="ghost"
                                className="size-8 text-muted-foreground"
                                data-focus-current-track
                                aria-label={t('Current track', 'قطعه فعلی')}
                                title={t('Current track', 'قطعه فعلی')}
                                onClick={focusCurrentTrack}
                            >
                                <LocateFixed />
                            </Button>
                        )}
                        <Button
                            size="icon"
                            variant="ghost"
                            className="size-8 text-muted-foreground"
                            disabled={loading || busy}
                            aria-label={t('Refresh', 'تازه‌سازی')}
                            title={t('Refresh', 'تازه‌سازی')}
                            onClick={() => void loadData()}
                        >
                            <RefreshCw className={loading ? 'animate-spin motion-reduce:animate-none' : ''} />
                        </Button>
                        {(isLibrary || (view === 'playlists' && (!playlistId || editable))) && (
                            <>
                                <Button
                                    size="sm"
                                    variant="outline"
                                    className="max-sm:size-8 max-sm:px-0"
                                    title={syncLabel}
                                    disabled={busy}
                                    onClick={() => {
                                        setSyncDefaultPlaylistId(playlistId);
                                        setTelegramSyncOpen(true);
                                    }}
                                >
                                    <Radio className="text-sky-600 dark:text-sky-400" />
                                    <span className="max-sm:sr-only">{syncLabel}</span>
                                </Button>
                                <Button
                                    size="sm"
                                    className="max-sm:size-8 max-sm:px-0"
                                    data-playlist-add={playlistId || undefined}
                                    title={addLabel}
                                    disabled={busy}
                                    onClick={() => {
                                        if (isLibrary) setRegisterOpen(true);
                                        else if (selectedPlaylist) setPicker({ playlist: selectedPlaylist });
                                        else {
                                            setError(null);
                                            setCreatePlaylistOpen(true);
                                        }
                                    }}
                                >
                                    <Plus />
                                    <span className="max-sm:sr-only">{addLabel}</span>
                                </Button>
                            </>
                        )}
                    </div>
                </header>
                <nav
                    aria-label={t('Music views', 'بخش‌های موسیقی')}
                    className="flex min-w-0 items-center justify-between rounded-lg bg-muted/70 p-0.5 sm:w-fit lg:hidden"
                >
                    {tabs.map(([key, label]) => (
                        <button
                            key={key}
                            aria-current={view === key ? 'page' : undefined}
                            className="min-h-8 rounded-md px-1 text-[11px] font-medium whitespace-nowrap text-muted-foreground hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring aria-[current=page]:bg-card aria-[current=page]:text-foreground aria-[current=page]:shadow-xs min-[390px]:px-2 min-[390px]:text-xs sm:px-3"
                            type="button"
                            onClick={() => router.visit(key === 'library' ? '/music' : '/music?view=' + key)}
                        >
                            {label}
                        </button>
                    ))}
                </nav>
                {notice && (
                    <p role="status" className="rounded-md border bg-muted/50 p-3 text-sm">
                        {notice}
                    </p>
                )}

                {error && !createPlaylistOpen && (
                    <p
                        role="alert"
                        className="rounded-md border border-destructive/40 bg-destructive/10 p-3 text-sm text-danger-text"
                    >
                        {error}
                    </p>
                )}

                <TelegramSyncPanel
                    open={telegramSyncOpen}
                    defaultPlaylistId={syncDefaultPlaylistId}
                    onClose={() => {
                        setTelegramSyncOpen(false);
                        setSyncDefaultPlaylistId(null);
                    }}
                    onSynced={async () => {
                        await loadData();
                    }}
                />

                <AddAudioFileModal
                    open={registerOpen}
                    onOpenChange={setRegisterOpen}
                    onRegistered={async () => {
                        setNotice(
                            t('Audio track added to your music library.', 'قطعه به کتابخانه موسیقی شما اضافه شد.'),
                        );
                        await loadData();
                    }}
                />

                <TrackManageModal
                    track={managedTrack}
                    availableTags={availableTags}
                    loadingTags={loadingTags}
                    onOpenChange={(open) => {
                        if (!open) setManagedTrack(null);
                    }}
                    onUpdated={applyTrackUpdate}
                />

                {filtersOpen && (
                    <MusicFiltersDialog
                        filters={filters}
                        tags={availableTags}
                        loadingTags={loadingTags}
                        onClose={() => setFiltersOpen(false)}
                        onApply={(values) => {
                            setFilters(values);
                            setPage(1);
                            setFiltersOpen(false);
                        }}
                    />
                )}
                {picker && (
                    <PlaylistTracksDialog
                        target={picker}
                        onClose={() => setPicker(null)}
                        onAdded={(name) => {
                            setPicker(null);
                            setNotice(t(`Added to ${name}.`, `به «${name}» اضافه شد.`));
                            if (selectedPlaylist) void loadData();
                        }}
                    />
                )}
                {isLibrary && (
                    <section aria-label={t('Tracks list', 'فهرست قطعات')} className="space-y-3" aria-busy={loading}>
                        <div className="flex min-w-0 items-center gap-1 sm:gap-2">
                            <div className="relative min-w-0 flex-1">
                                <Search
                                    aria-hidden="true"
                                    className="pointer-events-none absolute start-2.5 top-1/2 size-4 -translate-y-1/2 text-muted-foreground"
                                />
                                <Input
                                    type="search"
                                    className="h-9 w-full min-w-0 bg-card ps-8 text-sm"
                                    aria-label={t('Search music library', 'جست‌وجو در کتابخانه موسیقی')}
                                    placeholder={t('Search title, artist, album…', 'جست‌وجوی عنوان، هنرمند، آلبوم…')}
                                    value={search}
                                    onChange={(e) => {
                                        setSearch(e.target.value);
                                        setPage(1);
                                    }}
                                />
                            </div>
                            <Button
                                size="sm"
                                className="relative h-9 max-sm:w-8 max-sm:px-0"
                                variant={activeFilterCount ? 'secondary' : 'outline'}
                                aria-haspopup="dialog"
                                aria-expanded={filtersOpen}
                                title={t('Filters', 'فیلترها')}
                                data-music-filters-toggle
                                onClick={() => setFiltersOpen(true)}
                            >
                                <SlidersHorizontal />
                                <span className="max-sm:sr-only">{t('Filters', 'فیلترها')}</span>
                                {activeFilterCount > 0 && (
                                    <Badge className="h-4 px-1 text-[10px] tabular-nums max-sm:absolute max-sm:-end-1 max-sm:-top-1">
                                        {activeFilterCount}
                                    </Badge>
                                )}
                            </Button>
                            <label
                                className="relative grid h-9 w-8 shrink-0 place-items-center rounded-md border border-input bg-card focus-within:ring-2 focus-within:ring-ring sm:w-auto"
                                title={t('Sort tracks', 'مرتب‌سازی قطعات')}
                            >
                                <ArrowDownWideNarrow className="pointer-events-none size-4 sm:absolute sm:start-2" />
                                <select
                                    aria-label={t('Sort tracks', 'مرتب‌سازی قطعات')}
                                    className="h-full cursor-pointer rounded-md bg-card ps-8 pe-2 text-xs max-sm:absolute max-sm:inset-0 max-sm:w-full max-sm:opacity-0"
                                    value={sort}
                                    onChange={(e) => {
                                        setSort(e.target.value as typeof sort);
                                        setPage(1);
                                    }}
                                >
                                    <option value="recent">{t('Recent', 'اخیر')}</option>
                                    <option value="title">{t('Title', 'عنوان')}</option>
                                    <option value="artist">{t('Artist', 'هنرمند')}</option>
                                    <option value="plays">{t('Most played', 'پرپخش‌ترین')}</option>
                                    <option value="rating">{t('Top rated', 'امتیاز')}</option>
                                </select>
                            </label>
                            <div className="flex h-9 items-center rounded-md border bg-muted/50 p-0.5">
                                <Button
                                    size="icon"
                                    variant="ghost"
                                    className="size-8 rounded-sm text-muted-foreground aria-pressed:bg-card aria-pressed:text-foreground aria-pressed:shadow-xs"
                                    aria-label={t('List view', 'نمای فهرستی')}
                                    title={t('List view', 'نمای فهرستی')}
                                    data-music-list
                                    aria-pressed={!grid}
                                    onClick={() => changeLayout(false)}
                                >
                                    <List />
                                </Button>
                                <Button
                                    size="icon"
                                    variant="ghost"
                                    className="size-8 rounded-sm text-muted-foreground aria-pressed:bg-card aria-pressed:text-foreground aria-pressed:shadow-xs"
                                    aria-label={t('Grid view', 'نمای کارتی')}
                                    title={t('Grid view', 'نمای کارتی')}
                                    data-music-grid
                                    aria-pressed={grid}
                                    onClick={() => changeLayout(true)}
                                >
                                    <LayoutGrid />
                                </Button>
                            </div>
                        </div>
                        {activeFilterCount > 0 && (
                            <div className="flex flex-wrap items-center gap-1.5">
                                {Object.entries(filters).map(
                                    ([key, value]) =>
                                        value.trim() && (
                                            <button
                                                type="button"
                                                key={key}
                                                onClick={() => {
                                                    setFilters({ ...filters, [key]: '' });
                                                    setPage(1);
                                                }}
                                                className="inline-flex max-w-full items-center gap-1 rounded-full border bg-card px-2 py-1 text-xs"
                                            >
                                                <span className="truncate">
                                                    {key === 'min_rating'
                                                        ? value + '★+'
                                                        : key === 'source_kind'
                                                          ? sourceLabels[value]
                                                          : value}
                                                </span>
                                                <X className="size-3 shrink-0" />
                                            </button>
                                        ),
                                )}
                            </div>
                        )}
                        {tracks.length > 0 ? (
                            <TrackCollection
                                tracks={tracks}
                                grid={grid}
                                busy={busy}
                                onPlay={(track) => startTrack(track)}
                                onFavorite={handleToggleFavorite}
                                onManage={setManagedTrack}
                                onAdd={(track) => setPicker({ track })}
                            />
                        ) : loading ? (
                            <p className="p-4 text-center text-sm text-muted-foreground" role="status">
                                {t('Loading tracks…', 'در حال بارگذاری قطعات…')}
                            </p>
                        ) : (
                            !error && (
                                <div className="space-y-3 rounded-xl border bg-card p-8 text-center text-sm text-muted-foreground">
                                    <IconBadge icon={Music} tone="violet" size="lg" className="mx-auto" />
                                    <p>
                                        {activeFilterCount || query
                                            ? t('No matching tracks.', 'قطعه‌ای با این مشخصات پیدا نشد.')
                                            : view === 'favorites'
                                              ? t(
                                                    'Tap the heart on a track to save it here.',
                                                    'با زدن قلب کنار هر قطعه، آن را به اینجا اضافه کنید.',
                                                )
                                              : t(
                                                    'Add an audio file or sync music from Telegram.',
                                                    'فایل صوتی اضافه کنید یا موسیقی را از تلگرام همگام کنید.',
                                                )}
                                    </p>
                                    {(activeFilterCount > 0 || query) && (
                                        <Button
                                            variant="outline"
                                            size="sm"
                                            onClick={() => {
                                                setSearch('');
                                                setQuery('');
                                                setFilters(emptyMusicFilters);
                                                setPage(1);
                                            }}
                                        >
                                            {t('Clear search and filters', 'پاک کردن جست‌وجو و فیلترها')}
                                        </Button>
                                    )}
                                </div>
                            )
                        )}
                        {(totalTracks > 25 || page > 1) && (
                            <div className="overflow-hidden rounded-lg border">
                                <PaginationBar
                                    total={totalTracks}
                                    page={page}
                                    perPage={perPage}
                                    disabled={loading || busy}
                                    locale={locale}
                                    onPageChange={(next) => setPage(next)}
                                    onPerPageChange={(next) => {
                                        setPerPage(next);
                                        setPage(1);
                                    }}
                                />
                            </div>
                        )}
                    </section>
                )}

                {view === 'playlists' && (
                    <section aria-label={t('Playlists', 'لیست‌های پخش')} className="space-y-4">
                        <Dialog
                            open={createPlaylistOpen}
                            onOpenChange={(open) => {
                                if (!busy) {
                                    setCreatePlaylistOpen(open);
                                    setError(null);
                                }
                            }}
                        >
                            <DialogContent
                                data-create-playlist
                                className="max-h-[90dvh] grid-cols-[minmax(0,1fr)] overflow-y-auto p-4 sm:p-6"
                            >
                                <DialogHeader>
                                    <DialogTitle>{t('Create playlist', 'ایجاد لیست پخش')}</DialogTitle>
                                    <DialogDescription>
                                        {t(
                                            'Choose how to collect tracks in this private playlist.',
                                            'شیوهٔ افزودن قطعات به این لیست خصوصی را انتخاب کنید.',
                                        )}
                                    </DialogDescription>
                                </DialogHeader>
                                {error && (
                                    <p role="alert" className="text-sm text-danger-text">
                                        {error}
                                    </p>
                                )}
                                <form className="space-y-4 text-sm" onSubmit={handleCreatePlaylist}>
                                    <div className="space-y-2">
                                        <p className="text-xs font-medium text-muted-foreground">{t('Kind', 'نوع')}</p>
                                        <ChoiceCardGroup label={t('Playlist type', 'نوع لیست پخش')} columns={2}>
                                            <ChoiceCard
                                                selected={plKind === 'manual'}
                                                onSelect={() => setPlKind('manual')}
                                                title={t('Manual', 'دستی')}
                                                description={t(
                                                    'Hand-pick tracks you want in this playlist',
                                                    'انتخاب دستی قطعات دلخواه',
                                                )}
                                                icon={ListMusic}
                                                tone="indigo"
                                            />
                                            <ChoiceCard
                                                selected={plKind === 'smart'}
                                                onSelect={() => setPlKind('smart')}
                                                title={t('Smart rules', 'هوشمند')}
                                                description={t(
                                                    'Automatically include matching tracks',
                                                    'افزودن خودکار بر اساس قوانین',
                                                )}
                                                icon={Sparkles}
                                                tone="violet"
                                            />
                                        </ChoiceCardGroup>
                                    </div>
                                    <div className="grid gap-3 sm:grid-cols-2">
                                        <AccountField
                                            id="pl-name"
                                            label={t('Name', 'نام')}
                                            value={plName}
                                            maxLength={120}
                                            onChange={(e) => setPlName(e.target.value)}
                                            required
                                        />
                                        <AccountField
                                            id="pl-desc"
                                            label={t('Description (optional)', 'توضیحات (اختیاری)')}
                                            value={plDesc}
                                            maxLength={500}
                                            onChange={(e) => setPlDesc(e.target.value)}
                                        />
                                        {plKind === 'smart' && (
                                            <AccountField
                                                id="pl-smart-artist"
                                                label={t('Filter by artist (optional)', 'فیلتر هنرمند (اختیاری)')}
                                                value={plSmartArtist}
                                                onChange={(e) => setPlSmartArtist(e.target.value)}
                                            />
                                        )}
                                    </div>
                                    {plKind === 'smart' && (
                                        <label className="flex items-center gap-2 text-sm">
                                            <input
                                                type="checkbox"
                                                checked={plSmartFavorite}
                                                onChange={(e) => setPlSmartFavorite(e.target.checked)}
                                            />
                                            {t('Include favorite tracks only', 'فقط قطعات مورد علاقه')}
                                        </label>
                                    )}
                                    <div className="flex flex-wrap gap-2">
                                        <Button type="submit" size="sm" disabled={busy || !plName.trim()}>
                                            {t('Create', 'ایجاد')}
                                        </Button>
                                        <Button
                                            type="button"
                                            size="sm"
                                            variant="outline"
                                            disabled={busy}
                                            onClick={() => {
                                                setCreatePlaylistOpen(false);
                                                setError(null);
                                            }}
                                        >
                                            {t('Cancel', 'انصراف')}
                                        </Button>
                                    </div>
                                </form>
                            </DialogContent>
                        </Dialog>
                        {loading && !selectedPlaylist && !playlists.length ? (
                            <p role="status" className="p-4 text-center text-sm text-muted-foreground">
                                {t('Loading playlists…', 'در حال بارگذاری لیست‌ها…')}
                            </p>
                        ) : playlistId ? (
                            selectedPlaylist && (
                                <>
                                    <div className="flex items-center gap-3 rounded-xl border bg-card p-3">
                                        <Artwork
                                            source={
                                                selectedPlaylist.playlist.cover_file_id
                                                    ? `/files/${selectedPlaylist.playlist.cover_file_id}/preview`
                                                    : undefined
                                            }
                                            seed={selectedPlaylist.playlist.name}
                                            className="size-14 rounded-lg"
                                        />
                                        <div className="min-w-0 flex-1 space-y-1 text-xs text-muted-foreground">
                                            <p>
                                                {selectedPlaylist.playlist.kind === 'smart'
                                                    ? t('Smart playlist', 'لیست هوشمند')
                                                    : t('Manual playlist', 'لیست دستی')}{' '}
                                                · {selectedPlaylist.tracks.length} {t('tracks', 'قطعه')}
                                            </p>
                                            {selectedPlaylist.playlist.description && (
                                                <p className="wrap-anywhere">{selectedPlaylist.playlist.description}</p>
                                            )}
                                        </div>
                                        {firstTrack && (
                                            <Button
                                                size="icon"
                                                className="rounded-full"
                                                aria-label={
                                                    firstPlaying
                                                        ? t('Pause', 'توقف پخش')
                                                        : t('Play first track', 'پخش قطعهٔ اول')
                                                }
                                                onClick={() =>
                                                    startTrack(firstTrack, selectedPlaylist.tracks, playlistId)
                                                }
                                            >
                                                {firstPlaying ? (
                                                    <Pause className="fill-current" />
                                                ) : (
                                                    <Play className="fill-current" />
                                                )}
                                            </Button>
                                        )}
                                    </div>
                                    {firstTrack ? (
                                        <TrackCollection
                                            tracks={selectedPlaylist.tracks}
                                            busy={busy}
                                            playlistId={playlistId}
                                            onPlay={(track) => startTrack(track, selectedPlaylist.tracks, playlistId)}
                                            onRemove={editable ? removeTrack : undefined}
                                        />
                                    ) : (
                                        <p className="p-4 text-center text-sm text-muted-foreground">
                                            {t('This playlist is empty.', 'این لیست پخش خالی است.')}
                                        </p>
                                    )}
                                </>
                            )
                        ) : !playlists.length ? (
                            !error && (
                                <div className="rounded-xl border border-border/75 bg-card p-6 text-center text-sm text-muted-foreground shadow-xs">
                                    <IconBadge icon={ListMusic} tone="indigo" size="lg" className="mx-auto mb-2.5" />
                                    <p>{t('No playlists created yet.', 'هنوز لیست پخشی ایجاد نشده است.')}</p>
                                </div>
                            )
                        ) : (
                            <div className="grid grid-cols-[repeat(auto-fill,minmax(min(100%,16rem),1fr))] gap-3">
                                {playlists.map((pl) => (
                                    <button
                                        key={pl.id}
                                        data-playlist-card={pl.id}
                                        type="button"
                                        className="flex min-w-0 items-center gap-3 rounded-xl border border-border/75 bg-card p-3 text-start shadow-2xs transition-colors hover:border-primary/40 hover:bg-accent/40 focus-visible:ring-2 focus-visible:ring-ring"
                                        onClick={() => router.visit('/music?view=playlists&playlist=' + pl.id)}
                                    >
                                        <Artwork
                                            source={pl.cover_file_id ? `/files/${pl.cover_file_id}/preview` : undefined}
                                            seed={pl.name}
                                            className="size-16 rounded-lg"
                                        />
                                        <span className="min-w-0 flex-1 space-y-1">
                                            <bdi className="block truncate text-sm font-semibold">{pl.name}</bdi>
                                            <span className="flex items-center gap-1.5 text-xs text-muted-foreground">
                                                {pl.kind === 'smart' ? (
                                                    <>
                                                        <Sparkles className="size-3.5" />
                                                        {t('Smart', 'هوشمند')} ·{' '}
                                                    </>
                                                ) : (
                                                    <ListMusic className="size-3.5" />
                                                )}
                                                {pl.track_count} {t('tracks', 'قطعه')}
                                            </span>
                                            {pl.description && (
                                                <span className="block truncate text-xs text-muted-foreground">
                                                    {pl.description}
                                                </span>
                                            )}
                                        </span>
                                    </button>
                                ))}
                            </div>
                        )}
                    </section>
                )}
                {view === 'recent' && (
                    <section aria-label={t('Recently played', 'پخش‌های اخیر')} className="space-y-3">
                        {!stats ? (
                            <p role="status" className="text-sm text-muted-foreground">
                                {t('Loading listening history…', 'در حال بارگذاری تاریخچه…')}
                            </p>
                        ) : stats.recent_events.length === 0 ? (
                            <div className="rounded-xl border border-border/75 bg-card p-6 text-center text-sm text-muted-foreground shadow-xs">
                                <IconBadge icon={Clock} tone="sky" size="lg" className="mx-auto mb-2.5" />
                                <p>{t('No listening history recorded yet.', 'هنوز سابقهٔ پخشی ثبت نشده است.')}</p>
                            </div>
                        ) : (
                            <ul className="divide-y rounded-xl border border-border/75 bg-card shadow-xs">
                                {stats.recent_events.map((ev) => {
                                    const playable =
                                        stats.top_tracks.find((tr) => tr.id === ev.track_id) ??
                                        tracks.find((tr) => tr.id === ev.track_id);
                                    return (
                                        <li
                                            key={ev.id}
                                            className="flex flex-wrap items-center justify-between gap-2 px-3 py-2.5 text-sm"
                                        >
                                            <div className="flex min-w-0 flex-1 items-center gap-2.5">
                                                {playable && (
                                                    <Button
                                                        type="button"
                                                        size="icon"
                                                        variant="outline"
                                                        className="size-8 shrink-0"
                                                        aria-label={t(
                                                            `Play ${ev.track_title}`,
                                                            `پخش ${ev.track_title}`,
                                                        )}
                                                        onClick={() =>
                                                            startTrack(playable, stats.top_tracks, ev.playlist_id)
                                                        }
                                                    >
                                                        <Play className="size-3.5" aria-hidden="true" />
                                                    </Button>
                                                )}
                                                <div className="min-w-0 space-y-0.5">
                                                    <p className="truncate font-medium">{ev.track_title}</p>
                                                    <p className="text-xs text-muted-foreground">
                                                        {new Date(Number(ev.played_at_unix) * 1000).toLocaleString(
                                                            locale === 'fa' ? 'fa-IR' : 'en',
                                                            { dateStyle: 'short', timeStyle: 'short' },
                                                        )}
                                                    </p>
                                                </div>
                                            </div>
                                            <div className="flex flex-wrap items-center gap-1.5 text-xs">
                                                {ev.completed && (
                                                    <Badge variant="secondary">{t('Completed', 'تکمیل‌شده')}</Badge>
                                                )}
                                                {ev.skipped && <Badge variant="outline">{t('Skipped', 'ردشده')}</Badge>}
                                                {ev.shared_playback && (
                                                    <Badge variant="outline">{t('Shared', 'مشترک')}</Badge>
                                                )}
                                                <span dir="ltr" className="tabular-nums text-muted-foreground">
                                                    {timeLabel(ev.listened_seconds)}
                                                </span>
                                            </div>
                                        </li>
                                    );
                                })}
                            </ul>
                        )}
                    </section>
                )}

                {view === 'stats' && (
                    <section aria-label={t('Listening statistics', 'آمار گوش دادن')} className="space-y-4">
                        {stats ? (
                            <>
                                <div className="grid grid-cols-2 gap-3 lg:grid-cols-3">
                                    <div className="rounded-xl border border-border/75 bg-card p-3.5 shadow-xs">
                                        <p className="text-xs text-muted-foreground">{t('Total plays', 'کل پخش‌ها')}</p>
                                        <p className="text-lg font-semibold tabular-nums">{stats.total_plays}</p>
                                    </div>
                                    <div className="rounded-xl border border-border/75 bg-card p-3.5 shadow-xs">
                                        <p className="text-xs text-muted-foreground">
                                            {t('Unique tracks', 'قطعات یکتا')}
                                        </p>
                                        <p className="text-lg font-semibold tabular-nums">
                                            {stats.unique_tracks_played}
                                        </p>
                                    </div>
                                    <div className="rounded-xl border border-border/75 bg-card p-3.5 shadow-xs">
                                        <p className="text-xs text-muted-foreground">
                                            {t('Listening time', 'زمان شنیدن')}
                                        </p>
                                        <p dir="ltr" className="text-start text-lg font-semibold tabular-nums">
                                            {timeLabel(stats.total_listened_seconds)}
                                        </p>
                                    </div>
                                    <div className="rounded-xl border border-border/75 bg-card p-3.5 shadow-xs">
                                        <p className="text-xs text-muted-foreground">
                                            {t('Completion rate', 'نرخ تکمیل')}
                                        </p>
                                        <p dir="ltr" className="text-start text-lg font-semibold tabular-nums">
                                            {stats.completion_rate_pct}%
                                        </p>
                                    </div>
                                    <div className="rounded-xl border border-border/75 bg-card p-3.5 shadow-xs">
                                        <p className="text-xs text-muted-foreground">
                                            {t('Completed / Skipped', 'تکمیل / ردشده')}
                                        </p>
                                        <p dir="ltr" className="text-start text-lg font-semibold tabular-nums">
                                            {stats.completed_plays} / {stats.skipped_plays}
                                        </p>
                                    </div>
                                    <div className="rounded-xl border border-border/75 bg-card p-3.5 shadow-xs">
                                        <p className="text-xs text-muted-foreground">
                                            {t('Shared plays', 'پخش‌های مشترک')}
                                        </p>
                                        <p className="text-lg font-semibold tabular-nums">
                                            {stats.shared_plays}
                                            <span dir="ltr" className="ms-2 text-xs font-normal text-muted-foreground">
                                                ({timeLabel(stats.shared_listened_seconds)})
                                            </span>
                                        </p>
                                    </div>
                                </div>

                                <div className="grid gap-4 lg:grid-cols-2">
                                    <div className="space-y-2 rounded-xl border border-border/75 bg-card p-3.5 shadow-xs">
                                        <h2 className="text-sm font-semibold">{t('Top tracks', 'پرپخش‌ترین قطعات')}</h2>
                                        {stats.top_tracks.length === 0 ? (
                                            <p className="text-xs text-muted-foreground">
                                                {t('No played tracks yet.', 'هنوز قطعه‌ای پخش نشده است.')}
                                            </p>
                                        ) : (
                                            <ul className="divide-y">
                                                {stats.top_tracks.map((tr) => (
                                                    <li
                                                        key={tr.id}
                                                        className="flex items-center justify-between gap-2 py-2 text-sm"
                                                    >
                                                        <button
                                                            type="button"
                                                            className="min-w-0 flex-1 truncate text-start font-medium hover:underline"
                                                            onClick={() => startTrack(tr, stats.top_tracks)}
                                                        >
                                                            {tr.title}
                                                        </button>
                                                        <Badge variant="secondary" className="shrink-0 tabular-nums">
                                                            {tr.play_count}
                                                        </Badge>
                                                    </li>
                                                ))}
                                            </ul>
                                        )}
                                    </div>

                                    <div className="space-y-2 rounded-xl border border-border/75 bg-card p-3.5 shadow-xs">
                                        <h2 className="text-sm font-semibold">
                                            {t('Recent activity', 'فعالیت‌های اخیر')}
                                        </h2>
                                        {stats.recent_events.length === 0 ? (
                                            <p className="text-xs text-muted-foreground">
                                                {t('No recent activity.', 'فعالیت اخیری ثبت نشده است.')}
                                            </p>
                                        ) : (
                                            <ul className="divide-y">
                                                {stats.recent_events.slice(0, 10).map((ev) => (
                                                    <li
                                                        key={ev.id}
                                                        className="flex flex-wrap items-center justify-between gap-2 py-2 text-xs"
                                                    >
                                                        <span className="min-w-0 flex-1 truncate font-medium">
                                                            {ev.track_title}
                                                        </span>
                                                        <div className="flex shrink-0 items-center gap-1.5">
                                                            {ev.completed && (
                                                                <Badge variant="secondary">
                                                                    {t('Completed', 'تکمیل')}
                                                                </Badge>
                                                            )}
                                                            {ev.skipped && (
                                                                <Badge variant="outline">{t('Skipped', 'ردشده')}</Badge>
                                                            )}
                                                            {ev.shared_playback && (
                                                                <Badge variant="outline">{t('Shared', 'مشترک')}</Badge>
                                                            )}
                                                            <span
                                                                dir="ltr"
                                                                className="tabular-nums text-muted-foreground"
                                                            >
                                                                {timeLabel(ev.listened_seconds)}
                                                            </span>
                                                        </div>
                                                    </li>
                                                ))}
                                            </ul>
                                        )}
                                    </div>
                                </div>
                            </>
                        ) : (
                            <p className="text-sm text-muted-foreground">
                                {t('Loading statistics…', 'در حال بارگذاری آمار…')}
                            </p>
                        )}
                    </section>
                )}
            </div>
        </main>
    );
}
