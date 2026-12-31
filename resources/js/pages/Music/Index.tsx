import { Head, router, usePage } from '@inertiajs/react';
import {
    BookOpen,
    ArrowLeft,
    CheckSquare,
    Compass,
    FolderPlus,
    Globe,
    HardDriveDownload,
    Heart,
    LayoutGrid,
    List,
    Lock,
    Pencil,
    Search,
    Settings2,
    Trash2,
    Users,
    X,
    Clock,
    ListMusic,
    Music,
    Pause,
    Play,
    Plus,
    Radio,
    RefreshCw,
    SlidersHorizontal,
    Sparkles,
    Star,
} from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { AccountField, useAccountText } from '@/components/account/AccountFields';
import { AddAudioFileModal } from '@/components/music/AddAudioFileModal';
import Artwork from '@/components/music/Artwork';
import { FOCUS_CURRENT_TRACK_EVENT, usePlayback } from '@/components/music/MusicPlayback';
import { timeLabel, type MusicTrack } from '@/components/music/player-state';
import { PlaylistFormDialog } from '@/components/music/PlaylistFormDialog';
import { PlaylistManageDialog } from '@/components/music/PlaylistManageDialog';
import {
    buildPlaylistQueryString,
    canAddPlaylistTracks,
    canCopyPlaylistTrack,
    canEditPlaylistMeta,
    canRemovePlaylistTrack,
    moveTrackId,
    type PlaylistCollaboratorSummary,
    type PlaylistFolderSummary,
    type PlaylistSnapshotSummary,
    type PlaylistSummary,
    type PlaylistTrackMeta,
    type SmartPlaylistRules,
} from '@/components/music/playlist-helpers';
import { TelegramSyncPanel } from '@/components/music/TelegramSyncPanel';
import { TrackManageModal, type MusicTagOption } from '@/components/music/TrackManageModal';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { IconBadge } from '@/components/ui/icon-badge';
import { IconButton } from '@/components/ui/icon-button';
import { Input } from '@/components/ui/input';
import { SegmentedControl, SegmentedControlItem } from '@/components/ui/segmented-control';
import { AppSelect } from '@/components/ui/select';
import { PaginationBar } from '@/components/ui/PaginationBar';
import { useNavigationGuard } from '@/layouts/navigation-guard';
import { errorLabel, json, mutate, appendUniqueById, type PageSizeOption } from '@/lib/catalog-ui';
import { getConfiguredOfflineBudget } from '@/lib/offline-files';
import { useLocale } from '@/lib/ui-preferences';

import { TrackCollection } from '@/components/music/TrackCollection';
import { MusicFiltersDialog, emptyMusicFilters } from '@/components/music/MusicFiltersDialog';
import { MusicShowcaseView } from '@/components/music/MusicShowcaseView';
import { CuratorStudioPanel } from '@/components/media/CuratorStudioPanel';
import { ListeningWrappedCard } from '@/components/media/ListeningWrappedCard';
import { PlaylistTracksDialog, type PlaylistTarget } from '@/components/music/PlaylistTracksDialog';
import { TrackDossierSheet } from '@/components/music/TrackDossierSheet';
import { TRACK_META_UPDATED_EVENT, type TrackMetaPatch } from '@/components/music/useMusicPlayer';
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
export type { PlaylistSummary };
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
    has_lyrics: boolean;
    has_dossier: boolean;
    is_public_showcase: boolean;
    comment_count: number;
};

export type TrackListResponse = {
    data: TrackSummary[];
    total: number;
    page: number;
    per_page: number;
    has_more: boolean;
};

export type PlaylistDetail = {
    playlist: PlaylistSummary;
    role: string | null;
    followed_by_actor: boolean;
    liked_by_actor: boolean;
    smart_rules?: SmartPlaylistRules | null;
    tracks: TrackSummary[];
    track_meta?: PlaylistTrackMeta[];
    collaborators?: PlaylistCollaboratorSummary[];
    snapshots?: PlaylistSnapshotSummary[];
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

type MusicView = 'library' | 'favorites' | 'recent' | 'offline' | 'playlists' | 'showcase' | 'stats';

function parseView(url: string): MusicView {
    const view = new URLSearchParams(url.split('?')[1]).get('view');
    if (
        view === 'favorites' ||
        view === 'recent' ||
        view === 'offline' ||
        view === 'playlists' ||
        view === 'showcase' ||
        view === 'stats'
    ) {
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
        has_lyrics: false,
        has_dossier: false,
        is_public_showcase: false,
        comment_count: 0,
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
    const [loadedToPage, setLoadedToPage] = useState(1);
    const [hasMoreTracks, setHasMoreTracks] = useState(false);
    const [loadingMore, setLoadingMore] = useState(false);
    const [autoLoadPaused, setAutoLoadPaused] = useState(false);
    const loadMoreAbortRef = useRef<AbortController | null>(null);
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
    const [dossierTrack, setDossierTrack] = useState<{ id: string; mode: 'read' | 'edit' } | null>(null);

    // Register storage track & Telegram sync modals
    const [registerOpen, setRegisterOpen] = useState(false);
    const [telegramSyncOpen, setTelegramSyncOpen] = useState(false);
    const [syncDefaultPlaylistId, setSyncDefaultPlaylistId] = useState<string | null>(null);

    // Playlist management, folders, filters & discovery state
    const [playlistFormOpen, setPlaylistFormOpen] = useState(false);
    const [playlistFormMode, setPlaylistFormMode] = useState<'create' | 'edit'>('create');
    const [playlistManageOpen, setPlaylistManageOpen] = useState(false);
    const [playlistsMode, setPlaylistsMode] = useState<'mine' | 'discover'>('mine');
    const [folders, setFolders] = useState<PlaylistFolderSummary[]>([]);
    const [activeFolderId, setActiveFolderId] = useState<string | null>(null);
    const [playlistSearch, setPlaylistSearch] = useState('');
    const [playlistQuery, setPlaylistQuery] = useState('');
    const [playlistKindFilter, setPlaylistKindFilter] = useState<'' | 'manual' | 'smart'>('');
    const [playlistTagFilter, setPlaylistTagFilter] = useState('');
    const [folderDialogOpen, setFolderDialogOpen] = useState(false);
    const [newFolderName, setNewFolderName] = useState('');
    const [folderError, setFolderError] = useState<string | null>(null);
    const [deletingFolderId, setDeletingFolderId] = useState<string | null>(null);
    const [bulkMode, setBulkMode] = useState(false);
    const [bulkSelectedIds, setBulkSelectedIds] = useState<Set<string>>(() => new Set());
    const offlineBudget = getConfiguredOfflineBudget();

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
    useEffect(() => {
        const timer = window.setTimeout(() => setPlaylistQuery(playlistSearch.trim()), 250);
        return () => window.clearTimeout(timer);
    }, [playlistSearch]);
    useEffect(() => {
        setBulkMode(false);
        setBulkSelectedIds(new Set());
    }, [playlistId]);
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
        if (filtersOpen || managedTrack || view === 'playlists') ensureTagsLoaded();
    }, [filtersOpen, managedTrack, view, ensureTagsLoaded]);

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

    useEffect(() => {
        const onAddAudio = () => setRegisterOpen(true);
        const onSync = () => {
            setSyncDefaultPlaylistId(playlistId);
            setTelegramSyncOpen(true);
        };
        window.addEventListener('roxifile:music-add-audio', onAddAudio);
        window.addEventListener('roxifile:music-sync', onSync);
        return () => {
            window.removeEventListener('roxifile:music-add-audio', onAddAudio);
            window.removeEventListener('roxifile:music-sync', onSync);
        };
    }, [playlistId]);

    useEffect(() => {
        return () => {
            loadMoreAbortRef.current?.abort();
        };
    }, []);

    useEffect(() => {
        const onMetaUpdated = (event: Event) => {
            const detail = (event as CustomEvent<{ trackId: string; patch: TrackMetaPatch }>).detail;
            if (!detail?.trackId || !detail.patch) return;
            const patchTrack = (tr: TrackSummary): TrackSummary =>
                tr.id !== detail.trackId
                    ? tr
                    : {
                          ...tr,
                          ...(detail.patch.favorite !== undefined ? { favorite: detail.patch.favorite } : {}),
                          ...(detail.patch.rating !== undefined ? { rating: detail.patch.rating } : {}),
                          ...(detail.patch.hasLyrics !== undefined ? { has_lyrics: detail.patch.hasLyrics } : {}),
                          ...(detail.patch.hasDossier !== undefined ? { has_dossier: detail.patch.hasDossier } : {}),
                          ...(detail.patch.commentCount !== undefined
                              ? { comment_count: detail.patch.commentCount }
                              : {}),
                      };
            setTracks((prev) => prev.map(patchTrack));
            setManagedTrack((prev) => (prev ? patchTrack(prev) : null));
            setSelectedPlaylist((prev) => (prev ? { ...prev, tracks: prev.tracks.map(patchTrack) } : prev));
        };
        window.addEventListener(TRACK_META_UPDATED_EVENT, onMetaUpdated);
        return () => window.removeEventListener(TRACK_META_UPDATED_EVENT, onMetaUpdated);
    }, []);

    useNavigationGuard(busy);

    const loadData = useCallback(async () => {
        request.current?.abort();
        loadMoreAbortRef.current?.abort();
        setLoadingMore(false);
        setAutoLoadPaused(false);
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
            if (view === 'showcase') {
                const tracksRes = await json<TrackListResponse>('/media/tracks?per_page=25&page=1', { signal }).catch(
                    () => null,
                );
                if (!signal.aborted && tracksRes) {
                    setTracks(tracksRes.data);
                    setTotalTracks(tracksRes.total);
                }
                return;
            }
            if (view === 'stats' || view === 'recent') {
                const result = await json<ListeningStatsSummary>('/media/stats', { signal });
                if (!signal.aborted) setStats(result);
                return;
            }

            if (view === 'playlists') {
                if (playlistId) {
                    const [detail, folderRes] = await Promise.all([
                        json<PlaylistDetail>(`/media/playlists/${playlistId}`, { signal }),
                        json<{ data: PlaylistFolderSummary[] }>('/media/playlist-folders', { signal }).catch(() => ({
                            data: [],
                        })),
                    ]);
                    if (!signal.aborted) {
                        setSelectedPlaylist(detail);
                        setFolders(folderRes.data);
                    }
                } else if (playlistsMode === 'discover') {
                    const q = playlistQuery ? `?q=${encodeURIComponent(playlistQuery)}` : '';
                    const lists = await json<{ data: PlaylistSummary[] }>(`/media/playlists/discover${q}`, { signal });
                    if (!signal.aborted) setPlaylists(lists.data);
                } else {
                    const qs = buildPlaylistQueryString({
                        q: playlistQuery,
                        folderId: activeFolderId,
                        kind: playlistKindFilter,
                        tag: playlistTagFilter,
                    });
                    const [lists, folderRes] = await Promise.all([
                        json<{ data: PlaylistSummary[] }>(`/media/playlists${qs}`, { signal }),
                        json<{ data: PlaylistFolderSummary[] }>('/media/playlist-folders', { signal }),
                    ]);
                    if (!signal.aborted) {
                        setPlaylists(lists.data);
                        setFolders(folderRes.data);
                    }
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
            setHasMoreTracks(tracksRes.has_more);
            setLoadedToPage(tracksRes.page);
        } catch (err) {
            if (!signal.aborted) setError(errorLabel(err, locale));
        } finally {
            if (!signal.aborted) setLoading(false);
        }
    }, [
        activeFolderId,
        filters,
        locale,
        page,
        perPage,
        playlistId,
        playlistKindFilter,
        playlistQuery,
        playlistTagFilter,
        playlistsMode,
        query,
        refreshOfflineMusic,
        sort,
        view,
    ]);
    useEffect(() => {
        void loadData();
        return () => request.current?.abort();
    }, [loadData]);

    const loadMoreTracks = useCallback(async () => {
        if (loading || loadingMore || !hasMoreTracks || !isLibrary) return;
        loadMoreAbortRef.current?.abort();
        const controller = new AbortController();
        loadMoreAbortRef.current = controller;
        const { signal } = controller;
        setLoadingMore(true);
        setAutoLoadPaused(false);
        try {
            const nextPage = loadedToPage + 1;
            const params = new URLSearchParams({ sort, page: String(nextPage), per_page: String(perPage) });
            if (query) params.set('q', query);
            if (view === 'favorites') params.set('favorite', 'true');
            for (const [key, value] of Object.entries(filters)) if (value.trim()) params.set(key, value.trim());
            const tracksRes = await json<TrackListResponse>(`/media/tracks?${params}`, { signal });
            if (signal.aborted) return;
            if (tracksRes.data.length === 0) {
                setHasMoreTracks(false);
                setAutoLoadPaused(true);
                return;
            }
            setTracks((prev) => appendUniqueById(prev, tracksRes.data));
            setTotalTracks(tracksRes.total);
            setHasMoreTracks(tracksRes.has_more);
            setLoadedToPage(tracksRes.page);
        } catch (err) {
            if (!signal.aborted) {
                setAutoLoadPaused(true);
                setError(errorLabel(err, locale));
            }
        } finally {
            if (!signal.aborted) setLoadingMore(false);
        }
    }, [filters, hasMoreTracks, isLibrary, loadedToPage, loading, loadingMore, locale, perPage, query, sort, view]);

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
                    genre: item.genre,
                    favorite: item.favorite,
                    rating: item.rating,
                    hasLyrics: item.has_lyrics,
                    hasDossier: item.has_dossier,
                    commentCount: item.comment_count,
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

    function handlePlayNext(item: TrackSummary) {
        const source = item.file_id
            ? `/files/${item.file_id}/preview`
            : item.telegram_document_id
              ? `/telegram/documents/${item.telegram_document_id}/stream`
              : offlineIds.has(item.id)
                ? `/media/offline/${item.id}`
                : null;
        if (!source) {
            setError(
                t(
                    'Sync this track or add it to storage before playback.',
                    'برای پخش، قطعه را همگام‌سازی یا به فایل‌ها اضافه کنید.',
                ),
            );
            return;
        }
        player.playNextInQueue({
            id: item.id,
            title: item.title,
            artist: item.artist || t('Unknown artist', 'هنرمند نامشخص'),
            album: item.album,
            genre: item.genre,
            favorite: item.favorite,
            rating: item.rating,
            hasLyrics: item.has_lyrics,
            hasDossier: item.has_dossier,
            commentCount: item.comment_count,
            duration: item.duration_seconds,
            source,
            ...(item.cover_file_id ? { artwork: `/files/${item.cover_file_id}/preview` } : {}),
        });
        toast.success(t('Added to play next.', 'به عنوان قطعهٔ بعدی در صف قرار گرفت.'));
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

    async function handleCreateFolder(event: React.FormEvent) {
        event.preventDefault();
        if (!newFolderName.trim() || busy) return;
        setBusy(true);
        setFolderError(null);
        try {
            await mutate('/media/playlist-folders', 'POST', { name: newFolderName.trim() });
            setNewFolderName('');
            setFolderDialogOpen(false);
            toast.success(t('Folder created.', 'پوشه ایجاد شد.'));
            await loadData();
        } catch (err) {
            setFolderError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function handleDeleteFolder(folderId: string) {
        if (busy) return;
        setBusy(true);
        setError(null);
        try {
            await mutate(`/media/playlist-folders/${folderId}`, 'DELETE');
            if (activeFolderId === folderId) setActiveFolderId(null);
            setDeletingFolderId(null);
            toast.success(t('Folder deleted.', 'پوشه حذف شد.'));
            await loadData();
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function handleToggleFollow() {
        if (!selectedPlaylist || busy) return;
        setBusy(true);
        setError(null);
        try {
            const res = await mutate<{ active: boolean; count: number }>(
                `/media/playlists/${selectedPlaylist.playlist.id}/follow`,
                'POST',
            );
            setSelectedPlaylist((prev) =>
                prev
                    ? {
                          ...prev,
                          followed_by_actor: res.active,
                          playlist: { ...prev.playlist, follower_count: res.count },
                      }
                    : prev,
            );
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function handleToggleLike() {
        if (!selectedPlaylist || busy) return;
        setBusy(true);
        setError(null);
        try {
            const res = await mutate<{ active: boolean; count: number }>(
                `/media/playlists/${selectedPlaylist.playlist.id}/like`,
                'POST',
            );
            setSelectedPlaylist((prev) =>
                prev
                    ? {
                          ...prev,
                          liked_by_actor: res.active,
                          playlist: { ...prev.playlist, like_count: res.count },
                      }
                    : prev,
            );
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function handleMoveTrack(trackId: string, direction: 'up' | 'down') {
        if (!selectedPlaylist || busy) return;
        const currentIds = selectedPlaylist.tracks.map((tr) => tr.id);
        const nextIds = moveTrackId(currentIds, trackId, direction);
        if (nextIds === currentIds) return;
        setBusy(true);
        setError(null);
        try {
            await mutate(`/media/playlists/${selectedPlaylist.playlist.id}/tracks`, 'POST', {
                op: 'reorder',
                track_ids: nextIds.map(Number),
            });
            await loadData();
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function handleBulkRemove() {
        if (!selectedPlaylist || bulkSelectedIds.size === 0 || busy) return;
        setBusy(true);
        setError(null);
        try {
            await mutate(`/media/playlists/${selectedPlaylist.playlist.id}/tracks`, 'POST', {
                op: 'remove',
                track_ids: Array.from(bulkSelectedIds, Number),
            });
            setBulkSelectedIds(new Set());
            setBulkMode(false);
            toast.success(t('Selected tracks removed.', 'قطعات انتخاب‌شده حذف شدند.'));
            await loadData();
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function handleCopyTrack(track: TrackSummary) {
        if (!selectedPlaylist || busy) return;
        setBusy(true);
        setError(null);
        try {
            await mutate(`/media/playlists/${selectedPlaylist.playlist.id}/tracks/${track.id}/copy`, 'POST');
            toast.success(t('Track copied to your library.', 'قطعه به کتابخانه شما کپی شد.'));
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
                  : view === 'showcase'
                    ? t('Music guide', 'معرفی موسیقی')
                    : view === 'stats'
                      ? t('Listening statistics', 'آمار گوش دادن')
                      : t('Music library', 'کتابخانه موسیقی');

    const editable = canAddPlaylistTracks(selectedPlaylist);
    const canEditMeta = canEditPlaylistMeta(selectedPlaylist);
    const canReorderTracks = selectedPlaylist?.playlist.kind === 'manual' && canEditPlaylistMeta(selectedPlaylist);
    const canBulkRemove =
        selectedPlaylist?.playlist.kind === 'manual' &&
        Boolean(selectedPlaylist.tracks.some((tr) => canRemovePlaylistTrack(selectedPlaylist, musicOwner, tr.id)));
    const tabs: [MusicView, string][] = [
        ['library', t('Library', 'کتابخانه')],
        ['favorites', t('Favorites', 'علاقه‌مندی‌ها')],
        ['recent', t('Recent', 'اخیر')],
        ['offline', t('Offline', 'آفلاین')],
        ['playlists', t('Playlists', 'لیست‌های پخش')],
        ['showcase', t('Guide', 'معرفی')],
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
                    <div className="flex shrink-0 items-center gap-1">
                        <IconButton
                            icon={RefreshCw}
                            label={t('Refresh', 'تازه‌سازی')}
                            className={`size-8 text-muted-foreground ${loading ? '[&_svg]:animate-spin motion-reduce:[&_svg]:animate-none' : ''}`}
                            disabled={loading || busy}
                            onClick={() => void loadData()}
                        />
                        {(isLibrary ||
                            (view === 'playlists' &&
                                ((!playlistId && playlistsMode === 'mine') || (playlistId && editable)))) && (
                            <>
                                <IconButton
                                    icon={Radio}
                                    variant="outline"
                                    label={syncLabel}
                                    className="size-8 text-sky-600 dark:text-sky-400"
                                    disabled={busy}
                                    onClick={() => {
                                        setSyncDefaultPlaylistId(playlistId);
                                        setTelegramSyncOpen(true);
                                    }}
                                />
                                <IconButton
                                    icon={Plus}
                                    variant="default"
                                    label={addLabel}
                                    data-playlist-add={playlistId || undefined}
                                    className="size-8"
                                    disabled={busy}
                                    onClick={() => {
                                        if (isLibrary) setRegisterOpen(true);
                                        else if (selectedPlaylist) setPicker({ playlist: selectedPlaylist });
                                        else {
                                            setError(null);
                                            setPlaylistFormMode('create');
                                            setPlaylistFormOpen(true);
                                        }
                                    }}
                                />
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

                {error && !playlistFormOpen && !playlistManageOpen && !folderDialogOpen && (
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

                <TrackDossierSheet
                    trackId={dossierTrack?.id ?? null}
                    initialMode={dossierTrack?.mode ?? 'read'}
                    onClose={() => setDossierTrack(null)}
                    onSeekTimestamp={(seconds) => player.seek(seconds)}
                    onFilterByName={(name) => {
                        setDossierTrack(null);
                        setSearch(name);
                        setQuery(name);
                        setPage(1);
                        if (!isLibrary) router.visit('/music');
                    }}
                    onSaved={({ dossier }) => {
                        const patch = (tr: TrackSummary): TrackSummary =>
                            tr.id !== dossier.track_id
                                ? tr
                                : {
                                      ...tr,
                                      has_lyrics: dossier.has_lyrics,
                                      has_dossier: Boolean(
                                          dossier.headline ||
                                          dossier.story ||
                                          dossier.artist_bio ||
                                          dossier.fun_facts.length ||
                                          dossier.credits.length ||
                                          dossier.has_lyrics,
                                      ),
                                      is_public_showcase: dossier.is_public_showcase,
                                      comment_count: dossier.comment_count,
                                      ...(dossier.is_owner
                                          ? { favorite: dossier.actor_liked, rating: dossier.actor_rating }
                                          : {}),
                                  };
                        setTracks((prev) => prev.map(patch));
                        setSelectedPlaylist((prev) => (prev ? { ...prev, tracks: prev.tracks.map(patch) } : prev));
                    }}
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
                        {view === 'library' && (
                            <div
                                className="flex flex-wrap items-center gap-1.5"
                                aria-label={t('Quick filters', 'فیلترهای سریع')}
                            >
                                <Button
                                    type="button"
                                    size="sm"
                                    variant={!filters.min_rating ? 'secondary' : 'outline'}
                                    className="h-7 rounded-full text-xs"
                                    onClick={() => {
                                        setFilters((prev) => ({ ...prev, min_rating: '' }));
                                        setPage(1);
                                    }}
                                >
                                    {t('All tracks', 'همه قطعات')}
                                </Button>
                                <Button
                                    type="button"
                                    size="sm"
                                    variant="outline"
                                    className="h-7 rounded-full text-xs"
                                    onClick={() => router.visit('/music?view=favorites')}
                                >
                                    <Heart className="size-3 text-rose-500" aria-hidden="true" />
                                    {t('Favorites', 'علاقه‌مندی‌ها')}
                                </Button>
                                <Button
                                    type="button"
                                    size="sm"
                                    variant={filters.min_rating === '4' ? 'secondary' : 'outline'}
                                    className="h-7 rounded-full text-xs"
                                    onClick={() => {
                                        setFilters((prev) => ({
                                            ...prev,
                                            min_rating: prev.min_rating === '4' ? '' : '4',
                                        }));
                                        setPage(1);
                                    }}
                                >
                                    <Star className="size-3 text-amber-500" aria-hidden="true" />
                                    {t('4★+', '۴ ستاره+')}
                                </Button>
                                <Button
                                    type="button"
                                    size="sm"
                                    variant="ghost"
                                    className="ms-auto h-7 rounded-full text-xs text-amber-600 hover:text-amber-700 dark:text-amber-400"
                                    onClick={() => router.visit('/music?view=showcase')}
                                >
                                    <BookOpen className="size-3.5" aria-hidden="true" />
                                    {t('Music guide', 'معرفی موسیقی')}
                                </Button>
                            </div>
                        )}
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
                                onPlayNext={handlePlayNext}
                                onOpenDossier={(track) => setDossierTrack({ id: track.id, mode: 'read' })}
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
                                    collapsible
                                    total={totalTracks}
                                    page={page}
                                    perPage={perPage}
                                    loadedCount={tracks.length}
                                    loadedToPage={loadedToPage}
                                    hasMore={hasMoreTracks}
                                    loadingMore={loadingMore}
                                    autoLoadPaused={autoLoadPaused}
                                    disabled={loading || busy}
                                    locale={locale}
                                    onLoadMore={() => void loadMoreTracks()}
                                    onPageChange={(next) => {
                                        setPage(next);
                                        window.scrollTo({ top: 0, behavior: 'smooth' });
                                    }}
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
                        <PlaylistFormDialog
                            open={playlistFormOpen}
                            mode={playlistFormMode}
                            detail={playlistFormMode === 'edit' ? selectedPlaylist : null}
                            folders={folders}
                            availableTags={availableTags}
                            onOpenChange={setPlaylistFormOpen}
                            onSaved={async (_pl, savedMode) => {
                                setNotice(
                                    savedMode === 'edit'
                                        ? t('Playlist updated.', 'لیست پخش به‌روزرسانی شد.')
                                        : t('Playlist created.', 'لیست پخش ایجاد شد.'),
                                );
                                await loadData();
                            }}
                            onDeleted={async () => {
                                toast.success(t('Playlist deleted.', 'لیست پخش حذف شد.'));
                                router.visit('/music?view=playlists');
                            }}
                        />

                        {selectedPlaylist && (
                            <PlaylistManageDialog
                                open={playlistManageOpen}
                                detail={selectedPlaylist}
                                availableTags={availableTags}
                                onOpenChange={setPlaylistManageOpen}
                                onChanged={loadData}
                            />
                        )}

                        <Dialog
                            open={folderDialogOpen}
                            onOpenChange={(next) => {
                                if (!busy) {
                                    setFolderDialogOpen(next);
                                    setFolderError(null);
                                }
                            }}
                        >
                            <DialogContent
                                data-folder-dialog
                                dir={locale === 'fa' ? 'rtl' : 'ltr'}
                                lang={locale}
                                className="max-w-sm"
                            >
                                <DialogHeader>
                                    <DialogTitle>{t('New playlist folder', 'پوشهٔ جدید لیست پخش')}</DialogTitle>
                                    <DialogDescription>
                                        {t(
                                            'Group related playlists together for quick filtering.',
                                            'لیست‌های پخش مرتبط را در یک پوشه دسته‌بندی کنید.',
                                        )}
                                    </DialogDescription>
                                </DialogHeader>
                                {folderError && (
                                    <p role="alert" className="text-xs text-danger-text">
                                        {folderError}
                                    </p>
                                )}
                                <form className="space-y-3" onSubmit={(e) => void handleCreateFolder(e)}>
                                    <AccountField
                                        id="pl-folder-name"
                                        label={t('Folder name', 'نام پوشه')}
                                        value={newFolderName}
                                        maxLength={120}
                                        required
                                        onChange={(e) => setNewFolderName(e.target.value)}
                                    />
                                    <DialogFooter className="gap-2">
                                        <Button
                                            type="button"
                                            size="sm"
                                            variant="outline"
                                            disabled={busy}
                                            onClick={() => setFolderDialogOpen(false)}
                                        >
                                            {t('Cancel', 'انصراف')}
                                        </Button>
                                        <Button
                                            type="submit"
                                            size="sm"
                                            loading={busy}
                                            disabled={busy || !newFolderName.trim()}
                                            data-folder-save
                                        >
                                            {t('Create', 'ایجاد')}
                                        </Button>
                                    </DialogFooter>
                                </form>
                            </DialogContent>
                        </Dialog>

                        {!playlistId && (
                            <div className="space-y-3">
                                <div className="flex flex-wrap items-center justify-between gap-2">
                                    <SegmentedControl
                                        value={playlistsMode}
                                        onValueChange={(val) => {
                                            setPlaylistsMode(val as 'mine' | 'discover');
                                            setPlaylists([]);
                                        }}
                                    >
                                        <SegmentedControlItem value="mine" data-playlists-mode-mine>
                                            <ListMusic className="size-3.5" aria-hidden="true" />
                                            {t('My playlists', 'لیست‌های من')}
                                        </SegmentedControlItem>
                                        <SegmentedControlItem value="discover" data-playlists-mode-discover>
                                            <Compass className="size-3.5" aria-hidden="true" />
                                            {t('Discover', 'کشف')}
                                        </SegmentedControlItem>
                                    </SegmentedControl>
                                </div>

                                <div className="flex flex-wrap items-center gap-2">
                                    <div className="relative min-w-0 flex-1 sm:max-w-xs">
                                        <Search
                                            aria-hidden="true"
                                            className="pointer-events-none absolute start-2.5 top-1/2 size-4 -translate-y-1/2 text-muted-foreground"
                                        />
                                        <Input
                                            type="search"
                                            data-playlist-search
                                            className="h-9 w-full bg-card ps-8 text-sm"
                                            aria-label={t('Search playlists', 'جست‌وجو در لیست‌های پخش')}
                                            placeholder={
                                                playlistsMode === 'discover'
                                                    ? t('Search public playlists…', 'جست‌وجوی لیست‌های عمومی…')
                                                    : t('Search playlists…', 'جست‌وجو در لیست‌ها…')
                                            }
                                            value={playlistSearch}
                                            onChange={(e) => setPlaylistSearch(e.target.value)}
                                        />
                                    </div>
                                    {playlistsMode === 'mine' && (
                                        <>
                                            <div className="w-28 shrink-0 sm:w-32">
                                                <AppSelect
                                                    data-playlist-kind-filter
                                                    aria-label={t('Filter by kind', 'فیلتر نوع')}
                                                    className="h-9 bg-card text-xs"
                                                    value={playlistKindFilter}
                                                    onValueChange={(val) =>
                                                        setPlaylistKindFilter(val as '' | 'manual' | 'smart')
                                                    }
                                                    options={[
                                                        { value: '', label: t('All kinds', 'همه انواع') },
                                                        { value: 'manual', label: t('Manual', 'دستی') },
                                                        { value: 'smart', label: t('Smart', 'هوشمند') },
                                                    ]}
                                                />
                                            </div>
                                            {availableTags.length > 0 && (
                                                <div className="w-32 shrink-0 sm:w-36">
                                                    <AppSelect
                                                        data-playlist-tag-filter
                                                        aria-label={t('Filter by tag', 'فیلتر برچسب')}
                                                        className="h-9 bg-card text-xs"
                                                        value={playlistTagFilter}
                                                        onValueChange={setPlaylistTagFilter}
                                                        options={[
                                                            { value: '', label: t('All tags', 'همه برچسب‌ها') },
                                                            ...availableTags.map((tag) => ({
                                                                value: tag.name,
                                                                label: tag.name,
                                                            })),
                                                        ]}
                                                    />
                                                </div>
                                            )}
                                        </>
                                    )}
                                </div>

                                {playlistsMode === 'mine' && (
                                    <div className="flex flex-wrap items-center gap-1.5">
                                        <Button
                                            type="button"
                                            size="sm"
                                            variant={activeFolderId === null ? 'secondary' : 'outline'}
                                            className="h-7 rounded-full text-xs"
                                            onClick={() => setActiveFolderId(null)}
                                        >
                                            {t('All folders', 'همه پوشه‌ها')}
                                        </Button>
                                        {folders.map((folder) => {
                                            const active = activeFolderId === folder.id;
                                            const confirming = deletingFolderId === folder.id;
                                            return (
                                                <div
                                                    key={folder.id}
                                                    className="inline-flex items-center rounded-full border bg-card"
                                                >
                                                    <button
                                                        type="button"
                                                        data-folder-chip={folder.id}
                                                        aria-pressed={active}
                                                        className={`h-7 rounded-s-full px-2.5 text-xs font-medium ${active ? 'bg-secondary text-foreground' : 'text-muted-foreground hover:text-foreground'}`}
                                                        onClick={() => setActiveFolderId(active ? null : folder.id)}
                                                    >
                                                        {folder.name}
                                                    </button>
                                                    {confirming ? (
                                                        <button
                                                            type="button"
                                                            data-folder-delete-confirm={folder.id}
                                                            disabled={busy}
                                                            className="h-7 rounded-e-full bg-destructive/15 px-2 text-[11px] font-medium text-danger-text"
                                                            onClick={() => void handleDeleteFolder(folder.id)}
                                                        >
                                                            {t('Delete', 'حذف')}
                                                        </button>
                                                    ) : (
                                                        <button
                                                            type="button"
                                                            data-folder-delete={folder.id}
                                                            aria-label={t(
                                                                `Delete folder ${folder.name}`,
                                                                `حذف پوشه ${folder.name}`,
                                                            )}
                                                            className="flex h-7 items-center rounded-e-full px-1.5 text-muted-foreground hover:text-danger-text"
                                                            onClick={() => setDeletingFolderId(folder.id)}
                                                        >
                                                            <X className="size-3" aria-hidden="true" />
                                                        </button>
                                                    )}
                                                </div>
                                            );
                                        })}
                                        <Button
                                            type="button"
                                            size="sm"
                                            variant="ghost"
                                            className="h-7 rounded-full text-xs"
                                            data-folder-create
                                            onClick={() => {
                                                setFolderError(null);
                                                setNewFolderName('');
                                                setFolderDialogOpen(true);
                                            }}
                                        >
                                            <FolderPlus className="size-3.5" aria-hidden="true" />
                                            {t('Folder', 'پوشه جدید')}
                                        </Button>
                                    </div>
                                )}
                            </div>
                        )}

                        {loading && !selectedPlaylist && !playlists.length ? (
                            <p role="status" className="p-4 text-center text-sm text-muted-foreground">
                                {t('Loading playlists…', 'در حال بارگذاری لیست‌ها…')}
                            </p>
                        ) : playlistId ? (
                            selectedPlaylist && (
                                <>
                                    <div className="space-y-3 rounded-xl border bg-card p-3">
                                        <div className="flex flex-wrap items-center gap-3">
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
                                                <div className="flex flex-wrap items-center gap-1.5">
                                                    <Badge variant="secondary">
                                                        {selectedPlaylist.playlist.kind === 'smart'
                                                            ? t('Smart', 'هوشمند')
                                                            : t('Manual', 'دستی')}
                                                    </Badge>
                                                    <Badge variant="outline" className="gap-1">
                                                        {selectedPlaylist.playlist.visibility === 'public' ? (
                                                            <Globe className="size-3" aria-hidden="true" />
                                                        ) : selectedPlaylist.playlist.visibility === 'shared' ? (
                                                            <Users className="size-3" aria-hidden="true" />
                                                        ) : (
                                                            <Lock className="size-3" aria-hidden="true" />
                                                        )}
                                                        {selectedPlaylist.playlist.visibility}
                                                    </Badge>
                                                    {selectedPlaylist.playlist.collaborative && (
                                                        <Badge variant="outline">{t('Collaborative', 'مشارکتی')}</Badge>
                                                    )}
                                                    {selectedPlaylist.playlist.encrypted && (
                                                        <Badge variant="outline" className="gap-1">
                                                            <Lock className="size-3" aria-hidden="true" />
                                                            {t('Encrypted', 'رمزگذاری‌شده')}
                                                        </Badge>
                                                    )}
                                                    <span className="tabular-nums">
                                                        {selectedPlaylist.tracks.length} {t('tracks', 'قطعه')}
                                                    </span>
                                                </div>
                                                {selectedPlaylist.playlist.description && (
                                                    <p className="wrap-anywhere">
                                                        {selectedPlaylist.playlist.description}
                                                    </p>
                                                )}
                                                {selectedPlaylist.playlist.tags.length > 0 && (
                                                    <div className="flex flex-wrap gap-1">
                                                        {selectedPlaylist.playlist.tags.map((tag) => (
                                                            <Badge
                                                                key={tag}
                                                                variant="secondary"
                                                                className="px-1.5 py-0 text-[10px]"
                                                            >
                                                                #{tag}
                                                            </Badge>
                                                        ))}
                                                    </div>
                                                )}
                                            </div>
                                            {firstTrack && (
                                                <Button
                                                    size="icon"
                                                    className="shrink-0 rounded-full"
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

                                        <div className="flex flex-wrap items-center gap-1.5">
                                            {musicOwner && (
                                                <>
                                                    <Button
                                                        type="button"
                                                        size="sm"
                                                        variant={
                                                            selectedPlaylist.followed_by_actor ? 'secondary' : 'outline'
                                                        }
                                                        disabled={busy}
                                                        aria-pressed={selectedPlaylist.followed_by_actor}
                                                        data-playlist-follow
                                                        onClick={() => void handleToggleFollow()}
                                                    >
                                                        <Users className="size-3.5" aria-hidden="true" />
                                                        {selectedPlaylist.followed_by_actor
                                                            ? t('Following', 'دنبال‌شده')
                                                            : t('Follow', 'دنبال کردن')}{' '}
                                                        <span className="tabular-nums">
                                                            ({selectedPlaylist.playlist.follower_count})
                                                        </span>
                                                    </Button>
                                                    <Button
                                                        type="button"
                                                        size="sm"
                                                        variant={
                                                            selectedPlaylist.liked_by_actor ? 'secondary' : 'outline'
                                                        }
                                                        disabled={busy}
                                                        aria-pressed={selectedPlaylist.liked_by_actor}
                                                        data-playlist-like
                                                        onClick={() => void handleToggleLike()}
                                                    >
                                                        <Heart
                                                            className={
                                                                selectedPlaylist.liked_by_actor
                                                                    ? 'size-3.5 fill-rose-500 text-rose-500'
                                                                    : 'size-3.5'
                                                            }
                                                            aria-hidden="true"
                                                        />
                                                        <span className="tabular-nums">
                                                            {selectedPlaylist.playlist.like_count}
                                                        </span>
                                                    </Button>
                                                </>
                                            )}
                                            {canEditMeta && (
                                                <Button
                                                    type="button"
                                                    size="sm"
                                                    variant="outline"
                                                    disabled={busy}
                                                    data-playlist-edit
                                                    onClick={() => {
                                                        setPlaylistFormMode('edit');
                                                        setPlaylistFormOpen(true);
                                                    }}
                                                >
                                                    <Pencil className="size-3.5" aria-hidden="true" />
                                                    {t('Edit', 'ویرایش')}
                                                </Button>
                                            )}
                                            {selectedPlaylist.role && (
                                                <Button
                                                    type="button"
                                                    size="sm"
                                                    variant="outline"
                                                    disabled={busy}
                                                    data-playlist-manage
                                                    onClick={() => setPlaylistManageOpen(true)}
                                                >
                                                    <Settings2 className="size-3.5" aria-hidden="true" />
                                                    {t('Manage', 'مدیریت')}
                                                </Button>
                                            )}
                                            {canBulkRemove && (
                                                <Button
                                                    type="button"
                                                    size="sm"
                                                    variant={bulkMode ? 'secondary' : 'outline'}
                                                    disabled={busy}
                                                    data-playlist-bulk-toggle
                                                    onClick={() => {
                                                        setBulkMode((prev) => !prev);
                                                        setBulkSelectedIds(new Set());
                                                    }}
                                                >
                                                    <CheckSquare className="size-3.5" aria-hidden="true" />
                                                    {bulkMode ? t('Done', 'پایان انتخاب') : t('Select', 'انتخاب')}
                                                </Button>
                                            )}
                                            {bulkMode && bulkSelectedIds.size > 0 && (
                                                <Button
                                                    type="button"
                                                    size="sm"
                                                    variant="destructive"
                                                    loading={busy}
                                                    data-playlist-bulk-remove
                                                    onClick={() => void handleBulkRemove()}
                                                >
                                                    <Trash2 className="size-3.5" aria-hidden="true" />
                                                    {t(
                                                        `Remove (${bulkSelectedIds.size})`,
                                                        `حذف (${bulkSelectedIds.size})`,
                                                    )}
                                                </Button>
                                            )}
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
                                                            <HardDriveDownload
                                                                className="size-3.5"
                                                                aria-hidden="true"
                                                            />
                                                            <span className="max-sm:sr-only">
                                                                {t('Save playlist offline', 'ذخیره آفلاین لیست')}
                                                            </span>
                                                        </Button>
                                                    )}
                                                </div>
                                            )}
                                        </div>
                                    </div>
                                    {firstTrack ? (
                                        <TrackCollection
                                            tracks={selectedPlaylist.tracks}
                                            busy={busy}
                                            playlistId={playlistId}
                                            offlineIds={offlineIds}
                                            downloadingTrack={downloadingTrack}
                                            selectable={bulkMode}
                                            selectedIds={bulkSelectedIds}
                                            onToggleSelect={(trackId) =>
                                                setBulkSelectedIds((prev) => {
                                                    const next = new Set(prev);
                                                    if (next.has(trackId)) next.delete(trackId);
                                                    else next.add(trackId);
                                                    return next;
                                                })
                                            }
                                            canReorder={canReorderTracks}
                                            onMoveTrack={
                                                canReorderTracks
                                                    ? (trackId, dir) => void handleMoveTrack(trackId, dir)
                                                    : undefined
                                            }
                                            canRemoveTrack={(tr) =>
                                                canRemovePlaylistTrack(selectedPlaylist, musicOwner, tr.id)
                                            }
                                            canCopyTrack={(tr) =>
                                                canCopyPlaylistTrack(selectedPlaylist, musicOwner, tr.id)
                                            }
                                            onCopyTrack={(tr) => void handleCopyTrack(tr)}
                                            onPlay={(track) => startTrack(track, selectedPlaylist.tracks, playlistId)}
                                            onPlayNext={handlePlayNext}
                                            onOpenDossier={(track) => setDossierTrack({ id: track.id, mode: 'read' })}
                                            onRemove={
                                                selectedPlaylist.playlist.kind === 'manual' ? removeTrack : undefined
                                            }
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
                                    <p>
                                        {playlistsMode === 'discover'
                                            ? t('No public playlists found.', 'لیست پخش عمومی پیدا نشد.')
                                            : playlistQuery || activeFolderId || playlistKindFilter || playlistTagFilter
                                              ? t(
                                                    'No playlists match your filters.',
                                                    'لیست پخشی با این فیلترها پیدا نشد.',
                                                )
                                              : t('No playlists created yet.', 'هنوز لیست پخشی ایجاد نشده است.')}
                                    </p>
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
                                            <span className="flex flex-wrap items-center gap-1 text-[11px] text-muted-foreground">
                                                {pl.kind === 'smart' ? (
                                                    <span className="inline-flex items-center gap-0.5">
                                                        <Sparkles className="size-3" aria-hidden="true" />
                                                        {t('Smart', 'هوشمند')}
                                                    </span>
                                                ) : (
                                                    <ListMusic className="size-3" aria-hidden="true" />
                                                )}
                                                <span>
                                                    · {pl.track_count} {t('tracks', 'قطعه')}
                                                </span>
                                                {pl.visibility === 'public' && (
                                                    <Globe className="size-3" aria-hidden="true" />
                                                )}
                                                {pl.collaborative && <Users className="size-3" aria-hidden="true" />}
                                                {pl.encrypted && <Lock className="size-3" aria-hidden="true" />}
                                            </span>
                                            <span className="flex flex-wrap items-center gap-2 text-[11px] text-muted-foreground tabular-nums">
                                                <span>
                                                    {pl.follower_count} {t('followers', 'دنبال‌کننده')}
                                                </span>
                                                <span className="inline-flex items-center gap-0.5">
                                                    <Heart className="size-3" aria-hidden="true" />
                                                    {pl.like_count}
                                                </span>
                                            </span>
                                            {pl.tags.length > 0 && (
                                                <span className="flex flex-wrap gap-1">
                                                    {pl.tags.slice(0, 2).map((tag) => (
                                                        <span
                                                            key={tag}
                                                            className="rounded bg-muted px-1.5 text-[10px] text-muted-foreground"
                                                        >
                                                            #{tag}
                                                        </span>
                                                    ))}
                                                </span>
                                            )}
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
                        const usedPct = Math.min(100, Math.round((offlineBytes / offlineBudget) * 100));
                        return (
                            <section aria-label={t('Offline music', 'موسیقی آفلاین')} className="space-y-3">
                                <div className="space-y-2 rounded-xl border border-border/75 bg-card p-3.5 shadow-2xs">
                                    <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
                                        <span className="font-medium text-foreground">
                                            {offlineTracks.length} {t('saved track(s)', 'قطعه ذخیره‌شده')}
                                        </span>
                                        <span dir="ltr" className="font-semibold tabular-nums text-foreground">
                                            {formatMusicMb(offlineBytes, locale)} /{' '}
                                            {formatMusicMb(offlineBudget, locale)}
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
                                                onPlayNext={handlePlayNext}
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

                {view === 'showcase' && (
                    <MusicShowcaseView ownerTracks={tracks} onRequestPickTrack={() => router.visit('/music')} />
                )}
                {view === 'stats' && (
                    <section aria-label={t('Listening statistics', 'آمار گوش دادن')} className="space-y-4">
                        <ListeningWrappedCard />
                        <CuratorStudioPanel />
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
