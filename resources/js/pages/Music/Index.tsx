import { Head, router, usePage } from '@inertiajs/react';
import {
    BarChart3,
    Heart,
    ListMusic,
    Music,
    Pause,
    Play,
    Plus,
    Radio,
    RefreshCw,
    SkipBack,
    SkipForward,
    Sparkles,
    Trash2,
    Volume2,
} from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { AccountField, useAccountText } from '@/components/account/AccountFields';
import { timeLabel } from '@/components/music/player-state';
import { TelegramSyncPanel } from '@/components/music/TelegramSyncPanel';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { ChoiceCard, ChoiceCardGroup } from '@/components/ui/choice-card';
import { IconBadge, iconToneClass } from '@/components/ui/icon-badge';
import { Input } from '@/components/ui/input';
import { PaginationBar } from '@/components/ui/PaginationBar';
import { useNavigationGuard } from '@/layouts/navigation-guard';
import {
    errorLabel,
    json,
    mutate,
    type FileEntry,
    type Page as CatalogPage,
    type PageSizeOption,
} from '@/lib/catalog-ui';
import { useLocale } from '@/lib/ui-preferences';
import { watchStoragePlayback } from '@/lib/playback-feedback';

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
};

type MusicView = 'library' | 'favorites' | 'playlists' | 'stats';

function parseView(url: string): MusicView {
    const view = new URLSearchParams(url.split('?')[1]).get('view');
    if (view === 'favorites' || view === 'playlists' || view === 'stats') return view;
    return 'library';
}

export default function MusicIndex() {
    const t = useAccountText();
    const locale = useLocale();
    const { url } = usePage();
    const view = parseView(url);

    const [tracks, setTracks] = useState<TrackSummary[]>([]);
    const [totalTracks, setTotalTracks] = useState(0);
    const [playlists, setPlaylists] = useState<PlaylistSummary[]>([]);
    const [selectedPlaylist, setSelectedPlaylist] = useState<PlaylistDetail | null>(null);
    const [stats, setStats] = useState<ListeningStatsSummary | null>(null);
    const [audioFiles, setAudioFiles] = useState<FileEntry[]>([]);
    const [loading, setLoading] = useState(true);
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState<string | null>(null);
    const [notice, setNotice] = useState<string | null>(null);

    const [search, setSearch] = useState('');
    const [sort, setSort] = useState<'recent' | 'title' | 'artist' | 'plays' | 'rating'>('recent');
    const [page, setPage] = useState(1);
    const [perPage, setPerPage] = useState<PageSizeOption>(50);

    // Register storage track & Telegram sync forms
    const [registerOpen, setRegisterOpen] = useState(false);
    const [telegramSyncOpen, setTelegramSyncOpen] = useState(false);
    const [regFileId, setRegFileId] = useState('');
    const [regTitle, setRegTitle] = useState('');
    const [regArtist, setRegArtist] = useState('');
    const [regAlbum, setRegAlbum] = useState('');
    const [regGenre, setRegGenre] = useState('');

    // Create playlist form
    const [createPlaylistOpen, setCreatePlaylistOpen] = useState(false);
    const [plName, setPlName] = useState('');
    const [plDesc, setPlDesc] = useState('');
    const [plKind, setPlKind] = useState<'manual' | 'smart'>('manual');
    const [plSmartFavorite, setPlSmartFavorite] = useState(true);
    const [plSmartArtist, setPlSmartArtist] = useState('');
    const [addTrackId, setAddTrackId] = useState('');

    // Minimal player state
    const audioRef = useRef<HTMLAudioElement>(null);
    const [currentTrack, setCurrentTrack] = useState<TrackSummary | null>(null);
    const [playing, setPlaying] = useState(false);
    const [currentTime, setCurrentTime] = useState(0);
    const [duration, setDuration] = useState(0);
    const [volume, setVolume] = useState(0.85);

    useNavigationGuard(busy);

    const loadData = useCallback(async () => {
        setLoading(true);
        setError(null);
        try {
            const params = new URLSearchParams();
            if (search.trim()) params.set('q', search.trim());
            if (view === 'favorites') params.set('favorite', 'true');
            params.set('sort', sort);
            params.set('page', String(page));
            params.set('per_page', String(perPage));

            const [tracksRes, playlistsRes, statsRes, filesRes] = await Promise.all([
                json<TrackListResponse>(`/media/tracks?${params.toString()}`),
                json<{ data: PlaylistSummary[] }>('/media/playlists'),
                view === 'stats' ? json<ListeningStatsSummary>('/media/stats') : Promise.resolve(null),
                json<CatalogPage<FileEntry>>('/files/verified').catch(() => ({ data: [], next_cursor: null })),
            ]);
            setTracks(tracksRes.data);
            setTotalTracks(tracksRes.total);
            setPlaylists(playlistsRes.data);
            if (statsRes) setStats(statsRes);
            setAudioFiles(filesRes.data.filter((f) => !f.trashed));
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setLoading(false);
        }
    }, [locale, page, perPage, search, sort, view]);

    useEffect(() => {
        void loadData();
    }, [loadData]);

    useEffect(() => {
        if (audioRef.current) audioRef.current.volume = volume;
    }, [volume]);

    const playbackFile = currentTrack?.file_id;
    useEffect(() => {
        if (!playbackFile || !audioRef.current) return;
        return watchStoragePlayback(audioRef.current, `/files/${playbackFile}/preview`);
    }, [playbackFile]);

    function trackStreamUrl(track: TrackSummary): string | null {
        if (track.file_id) return `/files/${track.file_id}/preview`;
        if (track.telegram_document_id) return `/telegram/documents/${track.telegram_document_id}/stream`;
        return null;
    }

    function startTrack(track: TrackSummary) {
        const streamUrl = trackStreamUrl(track);
        if (!streamUrl) {
            setError(
                t(
                    'This chat-discovered track must be synced/downloaded to storage before browser playback.',
                    'این قطعه از چت تلگرام پیدا شده و پیش از پخش در مرورگر باید در فضای ذخیره‌سازی ثبت شود.',
                ),
            );
            return;
        }
        setError(null);
        setCurrentTrack(track);
        setCurrentTime(0);
        setDuration(track.duration_seconds || 0);
        const audio = audioRef.current;
        if (!audio) return;
        audio.src = streamUrl;
        audio.play().then(
            () => setPlaying(true),
            () => setPlaying(false),
        );
    }

    function togglePlayPause() {
        const audio = audioRef.current;
        if (!audio || !currentTrack) return;
        if (audio.paused) {
            audio.play().then(
                () => setPlaying(true),
                () => setPlaying(false),
            );
        } else {
            audio.pause();
            setPlaying(false);
        }
    }

    function stepTrack(delta: -1 | 1) {
        const playable = tracks.filter((tr) => Boolean(tr.file_id || tr.telegram_document_id));
        if (playable.length === 0) return;
        const idx = currentTrack ? playable.findIndex((tr) => tr.id === currentTrack.id) : -1;
        const nextIdx = idx < 0 ? 0 : (idx + delta + playable.length) % playable.length;
        startTrack(playable[nextIdx]);
    }

    async function handleToggleFavorite(track: TrackSummary) {
        setBusy(true);
        setError(null);
        try {
            const updated = await mutate<TrackSummary>(`/media/tracks/${track.id}/preferences`, 'PATCH', {
                favorite: !track.favorite,
            });
            setTracks((prev) => prev.map((tr) => (tr.id === updated.id ? updated : tr)));
            if (currentTrack?.id === updated.id) setCurrentTrack(updated);
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function handleRegisterTrack(event: React.FormEvent) {
        event.preventDefault();
        const fid = Number(regFileId.trim());
        if (!Number.isSafeInteger(fid) || fid <= 0 || !regTitle.trim()) return;
        setBusy(true);
        setError(null);
        setNotice(null);
        try {
            await mutate('/media/tracks/from-file', 'POST', {
                file_id: fid,
                title: regTitle.trim(),
                artist: regArtist.trim() || null,
                album: regAlbum.trim() || null,
                genre: regGenre.trim() || null,
                duration_seconds: 0,
            });
            setRegisterOpen(false);
            setRegTitle('');
            setRegArtist('');
            setRegAlbum('');
            setRegGenre('');
            setNotice(t('Audio track added to your music library.', 'قطعه به کتابخانه موسیقی شما اضافه شد.'));
            await loadData();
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

    async function openPlaylist(id: string) {
        setError(null);
        try {
            const detail = await json<PlaylistDetail>(`/media/playlists/${id}`);
            setSelectedPlaylist(detail);
        } catch (err) {
            setError(errorLabel(err, locale));
        }
    }

    async function mutatePlaylistTrack(op: 'add' | 'remove', trackId: string) {
        if (!selectedPlaylist) return;
        const tid = Number(trackId);
        if (!Number.isSafeInteger(tid) || tid <= 0) return;
        setBusy(true);
        setError(null);
        try {
            await mutate(`/media/playlists/${selectedPlaylist.playlist.id}/tracks`, 'POST', {
                op,
                track_ids: [tid],
            });
            setAddTrackId('');
            await openPlaylist(selectedPlaylist.playlist.id);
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
            : view === 'playlists'
              ? t('Playlists', 'لیست‌های پخش')
              : view === 'stats'
                ? t('Listening statistics', 'آمار گوش دادن')
                : t('Music library', 'کتابخانه موسیقی');

    return (
        <main lang={locale} dir={locale === 'fa' ? 'rtl' : 'ltr'} className="min-h-full">
            <Head title={heading} />
            <audio
                ref={audioRef}
                preload="metadata"
                onTimeUpdate={() => setCurrentTime(audioRef.current?.currentTime ?? 0)}
                onLoadedMetadata={() => setDuration(audioRef.current?.duration ?? 0)}
                onEnded={() => {
                    setPlaying(false);
                    if (currentTrack) {
                        void mutate(`/media/tracks/${currentTrack.id}/plays`, 'POST', {
                            listened_seconds: Math.max(1, Math.round(duration || currentTrack.duration_seconds || 1)),
                            completed: true,
                        }).catch(() => {});
                    }
                    stepTrack(1);
                }}
            />
            <div className="workspace-frame workspace-page">
                <header className="workspace-heading">
                    <div className="min-w-0 space-y-1">
                        <h1 className="page-title">{heading}</h1>
                        <p className="text-sm text-muted-foreground">
                            {t(
                                'Personal audio library, playlists, and playback.',
                                'کتابخانه صوتی شخصی، لیست‌های پخش و پخش‌کننده.',
                            )}
                        </p>
                    </div>
                    <div className="flex flex-wrap items-center gap-1.5">
                        <Button
                            type="button"
                            size="sm"
                            variant="outline"
                            disabled={loading || busy}
                            onClick={() => void loadData()}
                        >
                            <RefreshCw className={`size-3.5 ${loading ? 'animate-spin' : ''}`} aria-hidden="true" />
                            {t('Refresh', 'تازه‌سازی')}
                        </Button>
                        {(view === 'library' || view === 'favorites') && (
                            <>
                                <Button
                                    type="button"
                                    size="sm"
                                    variant="outline"
                                    disabled={busy}
                                    onClick={() => setTelegramSyncOpen(true)}
                                >
                                    <Radio className={`size-3.5 ${iconToneClass('sky')}`} aria-hidden="true" />
                                    {t('Telegram sync', 'همگام‌سازی تلگرام')}
                                </Button>
                                <Button
                                    type="button"
                                    size="sm"
                                    disabled={busy}
                                    onClick={() => setRegisterOpen((v) => !v)}
                                >
                                    <Plus className="size-3.5" aria-hidden="true" />
                                    {t('Add audio file', 'افزودن فایل صوتی')}
                                </Button>
                            </>
                        )}
                        {view === 'playlists' && (
                            <Button
                                type="button"
                                size="sm"
                                disabled={busy}
                                onClick={() => setCreatePlaylistOpen((v) => !v)}
                            >
                                <Plus className="size-3.5" aria-hidden="true" />
                                {t('New playlist', 'لیست پخش جدید')}
                            </Button>
                        )}
                    </div>
                </header>

                <nav aria-label={t('Music views', 'بخش‌های موسیقی')} className="flex flex-wrap items-center gap-1.5">
                    <Button
                        type="button"
                        size="sm"
                        variant={view === 'library' ? 'secondary' : 'outline'}
                        onClick={() => router.visit('/music')}
                    >
                        <Music className={`size-3.5 ${iconToneClass('violet')}`} aria-hidden="true" />
                        {t('Library', 'کتابخانه')}
                    </Button>
                    <Button
                        type="button"
                        size="sm"
                        variant={view === 'favorites' ? 'secondary' : 'outline'}
                        onClick={() => router.visit('/music?view=favorites')}
                    >
                        <Heart className={`size-3.5 ${iconToneClass('rose')}`} aria-hidden="true" />
                        {t('Favorites', 'علاقه‌مندی‌ها')}
                    </Button>
                    <Button
                        type="button"
                        size="sm"
                        variant={view === 'playlists' ? 'secondary' : 'outline'}
                        onClick={() => router.visit('/music?view=playlists')}
                    >
                        <ListMusic className={`size-3.5 ${iconToneClass('indigo')}`} aria-hidden="true" />
                        {t('Playlists', 'لیست‌های پخش')}
                    </Button>
                    <Button
                        type="button"
                        size="sm"
                        variant={view === 'stats' ? 'secondary' : 'outline'}
                        onClick={() => router.visit('/music?view=stats')}
                    >
                        <BarChart3 className={`size-3.5 ${iconToneClass('emerald')}`} aria-hidden="true" />
                        {t('Stats', 'آمار')}
                    </Button>
                </nav>

                {notice && (
                    <p role="status" className="rounded-md border bg-muted/50 p-3 text-sm">
                        {notice}
                    </p>
                )}

                {error && (
                    <p
                        role="alert"
                        className="rounded-md border border-destructive/40 bg-destructive/10 p-3 text-sm text-danger-text"
                    >
                        {error}
                    </p>
                )}

                <TelegramSyncPanel
                    open={telegramSyncOpen}
                    onClose={() => setTelegramSyncOpen(false)}
                    onSynced={loadData}
                />

                {currentTrack && (
                    <section
                        aria-label={t('Now playing', 'در حال پخش')}
                        className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-primary/25 bg-primary/[0.04] p-3.5 text-sm shadow-xs dark:bg-primary/[0.08]"
                    >
                        <div className="flex min-w-0 flex-1 items-center gap-3">
                            <IconBadge icon={Music} tone="violet" size="sm" />
                            <div className="min-w-0 flex-1">
                                <p className="truncate font-semibold">{currentTrack.title}</p>
                                <p className="truncate text-xs text-muted-foreground">
                                    {currentTrack.artist || t('Unknown artist', 'هنرمند نامشخص')}
                                </p>
                            </div>
                        </div>
                        <div className="flex flex-wrap items-center gap-2">
                            <Button
                                type="button"
                                size="icon"
                                variant="outline"
                                aria-label={t('Previous track', 'قطعه قبلی')}
                                onClick={() => stepTrack(-1)}
                            >
                                <SkipBack className="size-4 rtl:rotate-180" aria-hidden="true" />
                            </Button>
                            <Button
                                type="button"
                                size="icon"
                                aria-label={playing ? t('Pause', 'توقف') : t('Play', 'پخش')}
                                onClick={togglePlayPause}
                            >
                                {playing ? (
                                    <Pause className="size-4" aria-hidden="true" />
                                ) : (
                                    <Play className="size-4" aria-hidden="true" />
                                )}
                            </Button>
                            <Button
                                type="button"
                                size="icon"
                                variant="outline"
                                aria-label={t('Next track', 'قطعه بعدی')}
                                onClick={() => stepTrack(1)}
                            >
                                <SkipForward className="size-4 rtl:rotate-180" aria-hidden="true" />
                            </Button>
                            <span dir="ltr" className="text-xs tabular-nums text-muted-foreground">
                                {timeLabel(currentTime)} / {timeLabel(duration)}
                            </span>
                            <input
                                type="range"
                                aria-label={t('Seek position', 'موقعیت پخش')}
                                min={0}
                                max={Math.max(1, Math.floor(duration || 1))}
                                value={Math.min(Math.floor(currentTime), Math.max(1, Math.floor(duration || 1)))}
                                onChange={(e) => {
                                    const next = Number(e.target.value);
                                    if (audioRef.current) audioRef.current.currentTime = next;
                                    setCurrentTime(next);
                                }}
                                className="w-24 accent-foreground"
                            />
                            <Volume2 className="size-4 text-muted-foreground" aria-hidden="true" />
                            <input
                                type="range"
                                aria-label={t('Volume', 'بلندی صدا')}
                                min={0}
                                max={1}
                                step={0.05}
                                value={volume}
                                onChange={(e) => setVolume(Number(e.target.value))}
                                className="w-16 accent-foreground"
                            />
                        </div>
                    </section>
                )}

                {registerOpen && (view === 'library' || view === 'favorites') && (
                    <form
                        className="space-y-3 rounded-xl border border-border/75 bg-card p-4 text-sm shadow-xs"
                        onSubmit={(e) => void handleRegisterTrack(e)}
                    >
                        <h2 className="font-semibold">
                            {t('Register audio file from library', 'ثبت فایل صوتی از کتابخانه')}
                        </h2>
                        <div className="grid gap-3 sm:grid-cols-2">
                            <label className="block space-y-1">
                                <span>{t('Verified file', 'فایل تأییدشده')}</span>
                                <select
                                    className="h-9 w-full rounded-md border border-input bg-background px-2 text-sm"
                                    value={regFileId}
                                    onChange={(e) => {
                                        const id = e.target.value;
                                        setRegFileId(id);
                                        const found = audioFiles.find((f) => f.id === id);
                                        if (found && !regTitle) setRegTitle(found.name.replace(/\.[^.]+$/, ''));
                                    }}
                                >
                                    <option value="">{t('Choose file…', 'انتخاب فایل…')}</option>
                                    {audioFiles.map((f) => (
                                        <option key={f.id} value={f.id}>
                                            {f.name} (#{f.id})
                                        </option>
                                    ))}
                                </select>
                            </label>
                            <AccountField
                                id="music-reg-file-id"
                                label={t('File ID', 'شناسه فایل')}
                                dir="ltr"
                                inputMode="numeric"
                                value={regFileId}
                                onChange={(e) => setRegFileId(e.target.value)}
                                required
                            />
                            <AccountField
                                id="music-reg-title"
                                label={t('Track title', 'عنوان قطعه')}
                                value={regTitle}
                                maxLength={255}
                                onChange={(e) => setRegTitle(e.target.value)}
                                required
                            />
                            <AccountField
                                id="music-reg-artist"
                                label={t('Artist (optional)', 'هنرمند (اختیاری)')}
                                value={regArtist}
                                maxLength={255}
                                onChange={(e) => setRegArtist(e.target.value)}
                            />
                            <AccountField
                                id="music-reg-album"
                                label={t('Album (optional)', 'آلبوم (اختیاری)')}
                                value={regAlbum}
                                maxLength={255}
                                onChange={(e) => setRegAlbum(e.target.value)}
                            />
                            <AccountField
                                id="music-reg-genre"
                                label={t('Genre (optional)', 'سبک (اختیاری)')}
                                value={regGenre}
                                maxLength={128}
                                onChange={(e) => setRegGenre(e.target.value)}
                            />
                        </div>
                        <div className="flex flex-wrap gap-2">
                            <Button type="submit" size="sm" disabled={busy || !regFileId.trim() || !regTitle.trim()}>
                                {t('Add track', 'افزودن قطعه')}
                            </Button>
                            <Button type="button" size="sm" variant="outline" onClick={() => setRegisterOpen(false)}>
                                {t('Cancel', 'انصراف')}
                            </Button>
                        </div>
                    </form>
                )}

                {(view === 'library' || view === 'favorites') && (
                    <section aria-label={t('Tracks list', 'فهرست قطعات')} className="space-y-3">
                        <div className="flex flex-wrap items-center gap-2">
                            <Input
                                type="search"
                                className="min-w-[12rem] flex-1"
                                aria-label={t('Search music library', 'جست‌وجو در کتابخانه موسیقی')}
                                placeholder={t('Search title, artist, album…', 'جست‌وجوی عنوان، هنرمند، آلبوم…')}
                                value={search}
                                onChange={(e) => {
                                    setSearch(e.target.value);
                                    setPage(1);
                                }}
                            />
                            <select
                                aria-label={t('Sort tracks', 'مرتب‌سازی قطعات')}
                                className="h-9 rounded-md border border-input bg-background px-2 text-sm"
                                value={sort}
                                onChange={(e) => {
                                    setSort(e.target.value as typeof sort);
                                    setPage(1);
                                }}
                            >
                                <option value="recent">{t('Recent', 'اخیر')}</option>
                                <option value="title">{t('Title', 'عنوان')}</option>
                                <option value="artist">{t('Artist', 'هنرمند')}</option>
                                <option value="plays">{t('Most played', 'پربازدیدترین')}</option>
                                <option value="rating">{t('Top rated', 'امتیاز')}</option>
                            </select>
                            <Badge variant="secondary" className="tabular-nums">
                                {totalTracks}
                            </Badge>
                        </div>

                        {loading && tracks.length === 0 ? (
                            <p role="status" className="text-sm text-muted-foreground">
                                {t('Loading music library…', 'در حال بارگذاری کتابخانه…')}
                            </p>
                        ) : tracks.length === 0 ? (
                            <div className="rounded-xl border border-border/75 bg-card p-6 text-center text-sm text-muted-foreground shadow-xs">
                                <IconBadge icon={Music} tone="violet" size="lg" className="mx-auto mb-2.5" />
                                <p>{t('No tracks in this view yet.', 'هنوز قطعه‌ای در این بخش ثبت نشده است.')}</p>
                            </div>
                        ) : (
                            <div className="divide-y rounded-xl border border-border/75 bg-card shadow-xs">
                                {tracks.map((track) => {
                                    const active = currentTrack?.id === track.id;
                                    return (
                                        <article
                                            key={track.id}
                                            data-music-track={track.id}
                                            className={`workspace-heading p-3 ${active ? 'bg-primary/[0.06] dark:bg-primary/[0.12]' : ''}`}
                                        >
                                            <div className="flex min-w-0 flex-1 items-center gap-3">
                                                <Button
                                                    type="button"
                                                    size="icon"
                                                    variant={active && playing ? 'default' : 'outline'}
                                                    aria-label={t(`Play ${track.title}`, `پخش ${track.title}`)}
                                                    onClick={() => startTrack(track)}
                                                >
                                                    {active && playing ? (
                                                        <Pause className="size-4" aria-hidden="true" />
                                                    ) : (
                                                        <Play className="size-4" aria-hidden="true" />
                                                    )}
                                                </Button>
                                                <div className="min-w-0 flex-1 space-y-0.5">
                                                    <h2 className="truncate text-sm font-medium">{track.title}</h2>
                                                    <p className="truncate text-xs text-muted-foreground">
                                                        {track.artist || t('Unknown artist', 'هنرمند نامشخص')}
                                                        {track.album ? ` · ${track.album}` : ''}
                                                    </p>
                                                </div>
                                            </div>
                                            <div className="flex items-center gap-2">
                                                <span dir="ltr" className="text-xs tabular-nums text-muted-foreground">
                                                    {timeLabel(track.duration_seconds)}
                                                </span>
                                                <Button
                                                    type="button"
                                                    size="icon"
                                                    variant="ghost"
                                                    disabled={busy}
                                                    aria-label={
                                                        track.favorite
                                                            ? t(
                                                                  `Remove ${track.title} from favorites`,
                                                                  `حذف ${track.title} از علاقه‌مندی‌ها`,
                                                              )
                                                            : t(
                                                                  `Favorite ${track.title}`,
                                                                  `افزودن ${track.title} به علاقه‌مندی‌ها`,
                                                              )
                                                    }
                                                    aria-pressed={track.favorite}
                                                    onClick={() => void handleToggleFavorite(track)}
                                                >
                                                    <Heart
                                                        className={`size-4 ${track.favorite ? 'fill-rose-500 text-rose-500' : 'text-muted-foreground'}`}
                                                        aria-hidden="true"
                                                    />
                                                </Button>
                                            </div>
                                        </article>
                                    );
                                })}
                            </div>
                        )}
                        {(tracks.length > 0 || page > 1) && (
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
                        {createPlaylistOpen && (
                            <form
                                className="space-y-4 rounded-xl border border-border/75 bg-card p-4 text-sm shadow-xs"
                                onSubmit={(e) => void handleCreatePlaylist(e)}
                            >
                                <div className="flex items-center gap-2.5">
                                    <IconBadge icon={ListMusic} tone="indigo" size="sm" />
                                    <h2 className="font-semibold">{t('Create playlist', 'ایجاد لیست پخش')}</h2>
                                </div>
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
                                        onClick={() => setCreatePlaylistOpen(false)}
                                    >
                                        {t('Cancel', 'انصراف')}
                                    </Button>
                                </div>
                            </form>
                        )}

                        {playlists.length === 0 ? (
                            <div className="rounded-xl border border-border/75 bg-card p-6 text-center text-sm text-muted-foreground shadow-xs">
                                <IconBadge icon={ListMusic} tone="indigo" size="lg" className="mx-auto mb-2.5" />
                                <p>{t('No playlists created yet.', 'هنوز لیست پخشی ایجاد نشده است.')}</p>
                            </div>
                        ) : (
                            <div className="divide-y rounded-xl border border-border/75 bg-card shadow-xs">
                                {playlists.map((pl) => (
                                    <article key={pl.id} className="workspace-heading p-3.5">
                                        <div className="flex min-w-0 flex-1 items-start gap-3">
                                            <IconBadge
                                                icon={pl.kind === 'smart' ? Sparkles : ListMusic}
                                                tone={pl.kind === 'smart' ? 'violet' : 'indigo'}
                                                size="sm"
                                            />
                                            <div className="min-w-0 flex-1 space-y-1">
                                                <div className="flex flex-wrap items-center gap-2">
                                                    <h2 className="break-all text-sm font-medium">{pl.name}</h2>
                                                    <Badge variant="outline">{pl.kind}</Badge>
                                                    <Badge variant="secondary" className="tabular-nums">
                                                        {pl.track_count} {t('tracks', 'قطعه')}
                                                    </Badge>
                                                </div>
                                                {pl.description && (
                                                    <p className="text-xs text-muted-foreground">{pl.description}</p>
                                                )}
                                            </div>
                                        </div>
                                        <Button
                                            type="button"
                                            size="sm"
                                            variant="outline"
                                            onClick={() => void openPlaylist(pl.id)}
                                        >
                                            {t('Open', 'باز کردن')}
                                        </Button>
                                    </article>
                                ))}
                            </div>
                        )}

                        {selectedPlaylist && (
                            <div className="space-y-3 rounded-xl border border-border/75 bg-card p-4 shadow-xs">
                                <div className="flex flex-wrap items-center justify-between gap-2">
                                    <h2 className="text-sm font-semibold">{selectedPlaylist.playlist.name}</h2>
                                    <Button
                                        type="button"
                                        size="sm"
                                        variant="ghost"
                                        onClick={() => setSelectedPlaylist(null)}
                                    >
                                        {t('Close', 'بستن')}
                                    </Button>
                                </div>
                                {selectedPlaylist.playlist.kind === 'manual' && tracks.length > 0 && (
                                    <div className="flex flex-wrap items-center gap-2">
                                        <select
                                            aria-label={t('Select track to add', 'انتخاب قطعه برای افزودن')}
                                            className="h-9 flex-1 rounded-md border border-input bg-background px-2 text-sm"
                                            value={addTrackId}
                                            onChange={(e) => setAddTrackId(e.target.value)}
                                        >
                                            <option value="">
                                                {t('Add track to playlist…', 'افزودن قطعه به لیست پخش…')}
                                            </option>
                                            {tracks.map((tr) => (
                                                <option key={tr.id} value={tr.id}>
                                                    {tr.title} — {tr.artist || t('Unknown', 'نامشخص')}
                                                </option>
                                            ))}
                                        </select>
                                        <Button
                                            type="button"
                                            size="sm"
                                            disabled={busy || !addTrackId}
                                            onClick={() => void mutatePlaylistTrack('add', addTrackId)}
                                        >
                                            {t('Add', 'افزودن')}
                                        </Button>
                                    </div>
                                )}
                                {selectedPlaylist.tracks.length === 0 ? (
                                    <p className="text-sm text-muted-foreground">
                                        {t('No tracks in this playlist.', 'قطعه‌ای در این لیست پخش نیست.')}
                                    </p>
                                ) : (
                                    <ul className="divide-y rounded-md border">
                                        {selectedPlaylist.tracks.map((tr) => (
                                            <li
                                                key={tr.id}
                                                className="flex flex-wrap items-center justify-between gap-2 p-2.5 text-sm"
                                            >
                                                <button
                                                    type="button"
                                                    className="min-w-0 flex-1 text-start font-medium hover:underline"
                                                    onClick={() => startTrack(tr)}
                                                >
                                                    {tr.title}
                                                </button>
                                                {selectedPlaylist.playlist.kind === 'manual' && (
                                                    <Button
                                                        type="button"
                                                        size="icon"
                                                        variant="ghost"
                                                        disabled={busy}
                                                        aria-label={t(`Remove ${tr.title}`, `حذف ${tr.title}`)}
                                                        onClick={() => void mutatePlaylistTrack('remove', tr.id)}
                                                    >
                                                        <Trash2 className="size-3.5" aria-hidden="true" />
                                                    </Button>
                                                )}
                                            </li>
                                        ))}
                                    </ul>
                                )}
                            </div>
                        )}
                        {(tracks.length > 0 || page > 1) && (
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

                {view === 'stats' && (
                    <section aria-label={t('Listening statistics', 'آمار گوش دادن')} className="space-y-3">
                        {stats ? (
                            <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
                                <div className="rounded-xl border border-border/75 bg-card p-3.5 shadow-xs">
                                    <p className="text-xs text-muted-foreground">{t('Total plays', 'کل پخش‌ها')}</p>
                                    <p className="text-lg font-semibold tabular-nums">{stats.total_plays}</p>
                                </div>
                                <div className="rounded-xl border border-border/75 bg-card p-3.5 shadow-xs">
                                    <p className="text-xs text-muted-foreground">{t('Unique tracks', 'قطعات یکتا')}</p>
                                    <p className="text-lg font-semibold tabular-nums">{stats.unique_tracks_played}</p>
                                </div>
                                <div className="rounded-xl border border-border/75 bg-card p-3.5 shadow-xs">
                                    <p className="text-xs text-muted-foreground">{t('Listening time', 'زمان شنیدن')}</p>
                                    <p dir="ltr" className="text-start text-lg font-semibold tabular-nums">
                                        {timeLabel(stats.total_listened_seconds)}
                                    </p>
                                </div>
                                <div className="rounded-xl border border-border/75 bg-card p-3.5 shadow-xs">
                                    <p className="text-xs text-muted-foreground">{t('Completion rate', 'نرخ تکمیل')}</p>
                                    <p dir="ltr" className="text-start text-lg font-semibold tabular-nums">
                                        {stats.completion_rate_pct}%
                                    </p>
                                </div>
                            </div>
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
