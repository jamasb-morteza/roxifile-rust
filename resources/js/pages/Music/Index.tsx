import { Head, router, usePage } from '@inertiajs/react';
import {
    ArrowLeft,
    HardDriveDownload,
    LayoutGrid,
    List,
    Search,
    Trash2,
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
import { AppSelect } from '@/components/ui/select';
import { PaginationBar } from '@/components/ui/PaginationBar';
import { useNavigationGuard } from '@/layouts/navigation-guard';
import { errorLabel, json, mutate, type PageSizeOption } from '@/lib/catalog-ui';
import { useLocale } from '@/lib/ui-preferences';

import { TrackCollection } from '@/components/music/TrackCollection';
import { MusicFiltersDialog, emptyMusicFilters } from '@/components/music/MusicFiltersDialog';
import { PlaylistTracksDialog, type PlaylistTarget } from '@/components/music/PlaylistTracksDialog';
import { toast } from '@ui-sdk/react/toast';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import { Progress } from '@/components/ui/progress';
import { Spinner } from '@/components/ui/spinner';
import type { OfflineTrackRecord } from '@/lib/media-player-engine';
import {
    MUSIC_OFFLINE_BUDGET,
    OFFLINE_MUSIC_CHANGED_EVENT,
    clearAllOfflineTracks,
    downloadPlaylistForOffline,
    downloadTrackForOffline,
    formatOfflineMusicError,
    isOfflineMusicSupported,
    listOfflineTracks,
    removeOfflineTrack,
    type PlaylistDownloadProgress,
} from '@/lib/offline-music';
import { OFFLINE_OWNER_EVENT, OFFLINE_OWNER_KEY } from '@/lib/offline-pins';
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

type MusicView = 'library' | 'favorites' | 'recent' | 'offline' | 'playlists' | 'stats';

function parseView(url: string): MusicView {
    const view = new URLSearchParams(url.split('?')[1]).get('view');
    if (view === 'favorites' || view === 'recent' || view === 'offline' || view === 'playlists' || view === 'stats') {
        return view;
    }
    return 'library';
}

function formatMusicMb(bytes: number, locale: 'en' | 'fa'): string {
    const value = (bytes / 1048576).toFixed(bytes >= 10 * 1048576 ? 0 : 1);
    return locale === 'fa' ? `${value} مگابایت` : `${value} MB`;
}

function offlineRecordToTrackSummary(rec: OfflineTrackRecord, owner: string): TrackSummary {
    const fileMatch = rec.sourceUrl?.match(/^\/files\/(\d+)\/preview$/);
    const tgMatch = rec.sourceUrl?.match(/^\/telegram\/documents\/(\d+)\/stream$/);
    const coverMatch = rec.artwork?.match(/^\/files\/(\d+)\/preview$/);
    return {
        id: rec.trackId,
        owner_user_id: owner,
        source_kind: rec.sourceKind,
        file_id: fileMatch ? fileMatch[1] : null,
        telegram_document_id: tgMatch ? tgMatch[1] : null,
        media_chat_id: null,
        external_message_id: null,
        copied_from_track_id: null,
        track_identity: `${rec.sourceKind}:${rec.trackId}`,
        title: rec.title,
        artist: rec.artist ?? '',
        album: rec.album ?? '',
        genre: '',
        duration_seconds: rec.durationSeconds ?? 0,
        size_bytes: rec.sizeBytes,
        mime_type: rec.mimeType,
        cover_file_id: coverMatch ? coverMatch[1] : null,
        favorite: false,
        rating: null,
        play_count: 0,
        total_listened_seconds: 0,
        completed_count: 0,
        skip_count: 0,
        last_played_at_unix: null,
        tags: [],
    };
}

export default function MusicIndex() {
    const t = useAccountText();
    const locale = useLocale();
    const pageObj = usePage<{ playbackOwner?: string | null; offline_owner?: string | null }>();
    const { url } = pageObj;
    const view = parseView(url);
    const [musicOwner, setMusicOwner] = useState<string | null>(() => {
        if (pageObj.props.playbackOwner) return pageObj.props.playbackOwner;
        if (pageObj.props.offline_owner) return pageObj.props.offline_owner;
        if (typeof localStorage === 'undefined') return null;
        try {
            return localStorage.getItem(OFFLINE_OWNER_KEY);
        } catch {
            return null;
        }
    });
    const offlineSupported = isOfflineMusicSupported();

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

    // Offline music state
    const [offlineTracks, setOfflineTracks] = useState<OfflineTrackRecord[]>([]);
    const [offlineSearch, setOfflineSearch] = useState('');
    const [clearOfflineOpen, setClearOfflineOpen] = useState(false);
    const [downloadingTrack, setDownloadingTrack] = useState<{ id: string; percent: number } | null>(null);
    const [playlistDownload, setPlaylistDownload] = useState<
        (PlaylistDownloadProgress & { playlistId: string }) | null
    >(null);
    const downloadAbortRef = useRef<AbortController | null>(null);
    const offlineIds = new Set(offlineTracks.map((r) => r.trackId));
    const offlineBytes = offlineTracks.reduce((sum, r) => sum + r.sizeBytes, 0);

    const player = usePlayback();
    const request = useRef<AbortController | null>(null);
    const [query, setQuery] = useState('');

    useEffect(() => {
        if (pageObj.props.playbackOwner) setMusicOwner(pageObj.props.playbackOwner);
        else if (pageObj.props.offline_owner) setMusicOwner(pageObj.props.offline_owner);
    }, [pageObj.props.playbackOwner, pageObj.props.offline_owner]);

    const refreshOfflineMusic = useCallback(async () => {
        if (!musicOwner || !offlineSupported) {
            setOfflineTracks([]);
            return;
        }
        try {
            const list = await listOfflineTracks(musicOwner);
            setOfflineTracks(list);
        } catch {
            setOfflineTracks([]);
        }
    }, [musicOwner, offlineSupported]);

    useEffect(() => {
        void refreshOfflineMusic();
        const onMusicChanged = () => void refreshOfflineMusic();
        const onOwnerChange = () => {
            if (pageObj.props.playbackOwner || pageObj.props.offline_owner) {
                void refreshOfflineMusic();
                return;
            }
            try {
                setMusicOwner(localStorage.getItem(OFFLINE_OWNER_KEY));
            } catch {
                setMusicOwner(null);
            }
        };
        window.addEventListener(OFFLINE_MUSIC_CHANGED_EVENT, onMusicChanged);
        window.addEventListener(OFFLINE_OWNER_EVENT, onOwnerChange);
        return () => {
            window.removeEventListener(OFFLINE_MUSIC_CHANGED_EVENT, onMusicChanged);
            window.removeEventListener(OFFLINE_OWNER_EVENT, onOwnerChange);
        };
    }, [refreshOfflineMusic, pageObj.props.playbackOwner, pageObj.props.offline_owner]);

    useEffect(() => {
        return () => {
            downloadAbortRef.current?.abort();
        };
    }, []);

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
        const action = params.get('action');
        if (action === 'sync' || action === 'add-audio') {
            if (action === 'sync') setTelegramSyncOpen(true);
            if (action === 'add-audio') setRegisterOpen(true);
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
            if (view === 'offline') {
                await refreshOfflineMusic();
                return;
            }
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
    }, [filters, locale, page, perPage, query, refreshOfflineMusic, sort, view, playlistId]);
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
                  : offlineIds.has(item.id)
                    ? `/media/offline/${item.id}`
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

    async function handleSaveTrackOffline(track: TrackSummary) {
        if (!musicOwner || !offlineSupported || downloadingTrack || playlistDownload) return;
        const controller = new AbortController();
        downloadAbortRef.current = controller;
        setDownloadingTrack({ id: track.id, percent: 0 });
        try {
            await downloadTrackForOffline(musicOwner, track, {
                signal: controller.signal,
                playlistId: playlistId ?? undefined,
                onProgress: (p) => {
                    if (!controller.signal.aborted) setDownloadingTrack({ id: track.id, percent: p.percent });
                },
            });
            toast.success(t('Saved for offline playback.', 'برای پخش آفلاین ذخیره شد.'));
        } catch (err) {
            toast.error(formatOfflineMusicError(err, locale));
        } finally {
            downloadAbortRef.current = null;
            setDownloadingTrack(null);
        }
    }

    async function handleRemoveTrackOffline(track: TrackSummary) {
        if (!musicOwner || !offlineSupported) return;
        try {
            await removeOfflineTrack(musicOwner, track.id);
            toast.success(t('Removed from offline music.', 'از موسیقی آفلاین حذف شد.'));
        } catch (err) {
            toast.error(formatOfflineMusicError(err, locale));
        }
    }

    async function handleDownloadPlaylistOffline(detail: PlaylistDetail) {
        if (!musicOwner || !offlineSupported || downloadingTrack || playlistDownload) return;
        const controller = new AbortController();
        downloadAbortRef.current = controller;
        setPlaylistDownload({
            playlistId: detail.playlist.id,
            completed: 0,
            total: detail.tracks.length,
            currentTrackTitle: detail.tracks[0]?.title ?? '',
            currentPercent: 0,
        });
        try {
            const res = await downloadPlaylistForOffline(musicOwner, detail.playlist.id, detail.tracks, {
                signal: controller.signal,
                onProgress: (p) => {
                    if (!controller.signal.aborted) {
                        setPlaylistDownload({ playlistId: detail.playlist.id, ...p });
                    }
                },
            });
            toast.success(
                t(
                    `Saved ${res.downloaded} track(s) offline${res.failed ? ` (${res.failed} failed)` : ''}.`,
                    `${res.downloaded} قطعه آفلاین ذخیره شد${res.failed ? ` (${res.failed} ناموفق)` : ''}.`,
                ),
            );
        } catch (err) {
            toast.error(formatOfflineMusicError(err, locale));
        } finally {
            downloadAbortRef.current = null;
            setPlaylistDownload(null);
        }
    }

    async function handleClearAllOfflineTracks() {
        if (!musicOwner || !offlineSupported) return;
        try {
            await clearAllOfflineTracks(musicOwner);
            setClearOfflineOpen(false);
            toast.success(t('All offline music cleared from this device.', 'همهٔ آهنگ‌های آفلاین این دستگاه پاک شدند.'));
        } catch (err) {
            toast.error(formatOfflineMusicError(err, locale));
        }
    }

    const heading =
        view === 'favorites'
            ? t('Favorite tracks', 'قطعات مورد علاقه')
            : view === 'recent'
              ? t('Recently played', 'پخش‌های اخیر')
              : view === 'offline'
                ? t('Offline music', 'موسیقی آفلاین')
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
        ['offline', t('Offline', 'آفلاین')],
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
        : view === 'offline'
          ? offlineTracks.length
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
                    className="flex min-w-0 items-center gap-0.5 overflow-x-auto rounded-lg bg-muted/70 p-0.5 sm:w-fit lg:hidden"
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
                            <div className="w-28 shrink-0 sm:w-32" title={t('Sort tracks', 'مرتب‌سازی قطعات')}>
                                <AppSelect
                                    aria-label={t('Sort tracks', 'مرتب‌سازی قطعات')}
                                    className="h-9 bg-card text-xs"
                                    value={sort}
                                    onValueChange={(val) => {
                                        setSort(val as typeof sort);
                                        setPage(1);
                                    }}
                                    options={[
                                        { value: 'recent', label: t('Recent', 'اخیر') },
                                        { value: 'title', label: t('Title', 'عنوان') },
                                        { value: 'artist', label: t('Artist', 'هنرمند') },
                                        { value: 'plays', label: t('Most played', 'پرپخش‌ترین') },
                                        { value: 'rating', label: t('Top rated', 'امتیاز') },
                                    ]}
                                />
                            </div>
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
                                offlineIds={offlineIds}
                                downloadingTrack={downloadingTrack}
                                onPlay={(track) => startTrack(track)}
                                onFavorite={handleToggleFavorite}
                                onManage={setManagedTrack}
                                onAdd={(track) => setPicker({ track })}
                                onSaveOffline={
                                    offlineSupported && musicOwner
                                        ? (track) => void handleSaveTrackOffline(track)
                                        : undefined
                                }
                                onRemoveOffline={
                                    offlineSupported && musicOwner
                                        ? (track) => void handleRemoveTrackOffline(track)
                                        : undefined
                                }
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
                                        {offlineSupported && musicOwner && selectedPlaylist.tracks.length > 0 && (
                                            <div className="flex shrink-0 items-center gap-1.5">
                                                {playlistDownload?.playlistId === playlistId ? (
                                                    <>
                                                        <span className="inline-flex items-center gap-1 text-xs tabular-nums text-muted-foreground">
                                                            <Spinner
                                                                className="size-3.5 text-primary"
                                                                aria-hidden="true"
                                                            />
                                                            {playlistDownload.completed}/{playlistDownload.total}
                                                        </span>
                                                        <Button
                                                            type="button"
                                                            size="sm"
                                                            variant="outline"
                                                            onClick={() => downloadAbortRef.current?.abort()}
                                                        >
                                                            {t('Cancel', 'لغو')}
                                                        </Button>
                                                    </>
                                                ) : selectedPlaylist.tracks.every((tr) => offlineIds.has(tr.id)) ? (
                                                    <Badge
                                                        variant="secondary"
                                                        className="gap-1 border-emerald-500/25 bg-emerald-500/12 text-emerald-700 dark:text-emerald-300"
                                                    >
                                                        <HardDriveDownload className="size-3" aria-hidden="true" />
                                                        {t('Saved offline', 'آفلاین')}
                                                    </Badge>
                                                ) : (
                                                    <Button
                                                        type="button"
                                                        size="sm"
                                                        variant="outline"
                                                        disabled={
                                                            busy ||
                                                            downloadingTrack !== null ||
                                                            playlistDownload !== null
                                                        }
                                                        data-playlist-save-offline
                                                        onClick={() =>
                                                            void handleDownloadPlaylistOffline(selectedPlaylist)
                                                        }
                                                    >
                                                        <HardDriveDownload className="size-3.5" aria-hidden="true" />
                                                        <span className="max-sm:sr-only">
                                                            {t('Save playlist offline', 'ذخیره آفلاین لیست')}
                                                        </span>
                                                    </Button>
                                                )}
                                            </div>
                                        )}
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
                                            offlineIds={offlineIds}
                                            downloadingTrack={downloadingTrack}
                                            onPlay={(track) => startTrack(track, selectedPlaylist.tracks, playlistId)}
                                            onRemove={editable ? removeTrack : undefined}
                                            onSaveOffline={
                                                offlineSupported && musicOwner
                                                    ? (track) => void handleSaveTrackOffline(track)
                                                    : undefined
                                            }
                                            onRemoveOffline={
                                                offlineSupported && musicOwner
                                                    ? (track) => void handleRemoveTrackOffline(track)
                                                    : undefined
                                            }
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

                {view === 'offline' &&
                    (() => {
                        const q = offlineSearch.trim().toLowerCase();
                        const ownerKey = musicOwner ?? '0';
                        const offlineSummaries = offlineTracks
                            .map((rec) => offlineRecordToTrackSummary(rec, ownerKey))
                            .filter(
                                (tr) =>
                                    !q ||
                                    tr.title.toLowerCase().includes(q) ||
                                    tr.artist.toLowerCase().includes(q) ||
                                    tr.album.toLowerCase().includes(q),
                            );
                        const usedPct = Math.min(100, Math.round((offlineBytes / MUSIC_OFFLINE_BUDGET) * 100));
                        return (
                            <section aria-label={t('Offline music', 'موسیقی آفلاین')} className="space-y-3">
                                <div className="space-y-2 rounded-xl border border-border/75 bg-card p-3.5 shadow-2xs">
                                    <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
                                        <span className="font-medium text-foreground">
                                            {offlineTracks.length} {t('saved track(s)', 'قطعه ذخیره‌شده')}
                                        </span>
                                        <span dir="ltr" className="font-semibold tabular-nums text-foreground">
                                            {formatMusicMb(offlineBytes, locale)} /{' '}
                                            {formatMusicMb(MUSIC_OFFLINE_BUDGET, locale)}
                                        </span>
                                    </div>
                                    <Progress value={usedPct} max={100} className="h-2" />
                                    <div className="flex flex-wrap items-center gap-2 pt-1">
                                        <Button
                                            type="button"
                                            size="sm"
                                            disabled={offlineSummaries.length === 0}
                                            onClick={() => {
                                                if (offlineSummaries[0])
                                                    startTrack(offlineSummaries[0], offlineSummaries);
                                            }}
                                        >
                                            <Play className="size-3.5 fill-current" aria-hidden="true" />
                                            {t('Play all', 'پخش همه')}
                                        </Button>
                                        <Button
                                            type="button"
                                            size="sm"
                                            variant="outline"
                                            disabled={offlineTracks.length === 0}
                                            onClick={() => setClearOfflineOpen(true)}
                                        >
                                            <Trash2 className="size-3.5" aria-hidden="true" />
                                            {t('Clear all', 'پاک کردن همه')}
                                        </Button>
                                    </div>
                                </div>

                                {!offlineSupported ? (
                                    <div className="rounded-xl border border-border/75 bg-card p-6 text-center text-sm text-muted-foreground">
                                        {t(
                                            'Offline music is unavailable in this browser.',
                                            'ذخیره آفلاین موسیقی در این مرورگر پشتیبانی نمی‌شود.',
                                        )}
                                    </div>
                                ) : offlineTracks.length === 0 ? (
                                    <div className="space-y-2 rounded-xl border border-border/75 bg-card p-8 text-center text-sm text-muted-foreground">
                                        <IconBadge
                                            icon={HardDriveDownload}
                                            tone="emerald"
                                            size="lg"
                                            className="mx-auto"
                                        />
                                        <p className="font-medium text-foreground">
                                            {t(
                                                'No tracks saved offline yet',
                                                'هنوز هیچ آهنگی برای پخش آفلاین ذخیره نشده است',
                                            )}
                                        </p>
                                        <p className="text-xs">
                                            {t(
                                                'Tap the save offline icon next to any track or playlist to listen without internet.',
                                                'روی دکمهٔ ذخیره آفلاین کنار هر آهنگ یا لیست پخش بزنید تا بدون اینترنت گوش دهید.',
                                            )}
                                        </p>
                                    </div>
                                ) : (
                                    <>
                                        <div className="relative w-full sm:max-w-xs">
                                            <Search
                                                aria-hidden="true"
                                                className="pointer-events-none absolute start-2.5 top-1/2 size-4 -translate-y-1/2 text-muted-foreground"
                                            />
                                            <Input
                                                type="search"
                                                data-offline-music-search
                                                className="h-9 bg-card ps-8 text-xs"
                                                aria-label={t('Search offline music', 'جست‌وجو در موسیقی آفلاین')}
                                                placeholder={t('Search saved tracks…', 'جست‌وجو بین آهنگ‌های ذخیره‌شده…')}
                                                value={offlineSearch}
                                                onChange={(e) => setOfflineSearch(e.target.value)}
                                            />
                                        </div>
                                        {offlineSummaries.length === 0 ? (
                                            <p className="rounded-xl border bg-card p-6 text-center text-xs text-muted-foreground">
                                                {t('No matching offline tracks.', 'آهنگ مطابقی پیدا نشد.')}
                                            </p>
                                        ) : (
                                            <TrackCollection
                                                tracks={offlineSummaries}
                                                busy={busy}
                                                offlineIds={offlineIds}
                                                onPlay={(track) => startTrack(track, offlineSummaries)}
                                                onRemoveOffline={(track) => void handleRemoveTrackOffline(track)}
                                            />
                                        )}
                                    </>
                                )}
                                <Dialog open={clearOfflineOpen} onOpenChange={setClearOfflineOpen}>
                                    <DialogContent
                                        dir={locale === 'fa' ? 'rtl' : 'ltr'}
                                        lang={locale}
                                        className="sm:max-w-md"
                                    >
                                        <DialogHeader className="text-start">
                                            <DialogTitle>
                                                {t('Clear all offline music?', 'همهٔ آهنگ‌های آفلاین پاک شوند؟')}
                                            </DialogTitle>
                                            <DialogDescription>
                                                {t(
                                                    'This removes only the local copies saved on this device. Your original tracks stay completely safe.',
                                                    'این کار فقط نسخه‌های ذخیره‌شده روی همین دستگاه را پاک می‌کند. آهنگ‌های اصلی شما کاملاً امن می‌مانند.',
                                                )}
                                            </DialogDescription>
                                        </DialogHeader>
                                        <DialogFooter className="flex-row justify-end gap-2">
                                            <Button
                                                type="button"
                                                variant="outline"
                                                size="sm"
                                                onClick={() => setClearOfflineOpen(false)}
                                            >
                                                {t('Cancel', 'انصراف')}
                                            </Button>
                                            <Button
                                                type="button"
                                                variant="destructive"
                                                size="sm"
                                                onClick={() => void handleClearAllOfflineTracks()}
                                            >
                                                {t('Clear offline music', 'پاک کردن نسخه‌های محلی')}
                                            </Button>
                                        </DialogFooter>
                                    </DialogContent>
                                </Dialog>
                            </section>
                        );
                    })()}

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
