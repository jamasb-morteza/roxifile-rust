import { Head, router, usePage } from '@inertiajs/react';
import {
    ArrowLeft,
    ChevronLeft,
    ChevronRight,
    Download,
    Folder,
    FolderPlus,
    Grid3x3,
    HardDriveDownload,
    Heart,
    Image as ImageIcon,
    Images,
    Info,
    LayoutGrid,
    Pencil,
    Play,
    RefreshCw,
    ScanSearch,
    Search,
    Trash2,
    Video,
    X,
    ZoomIn,
    ZoomOut,
} from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { toast } from '@ui-sdk/react/toast';
import { FOCUSABLE_SELECTOR, nextTrappedFocusIndex } from '@/lib/a11y';
import { useAccountText } from '@/components/account/AccountFields';
import { Badge } from '@/components/ui/badge';
import { Button, buttonVariants } from '@/components/ui/button';
import { IconBadge } from '@/components/ui/icon-badge';
import { Input } from '@/components/ui/input';
import { PaginationBar } from '@/components/ui/PaginationBar';
import { SegmentedControl, SegmentedControlItem } from '@/components/ui/segmented-control';
import { AppSelect } from '@/components/ui/select';
import { Spinner } from '@/components/ui/spinner';
import { useNavigationGuard } from '@/layouts/navigation-guard';
import { appendUniqueById, errorLabel, json, mutate, normalizePageSize, type PageSizeOption } from '@/lib/catalog-ui';
import {
    formatExifCamera,
    formatExifCoordinates,
    formatExifDimensions,
    formatExifExposure,
    formatGalleryDayHeading,
    galleryMonthKey,
    groupGalleryItemsByDate,
    normalizeGalleryDensity,
    type GalleryAlbumSummary,
    type GalleryDensity,
    type GalleryExifSummary,
    type GalleryItemSummary,
} from '@/lib/gallery-helpers';
import {
    OFFLINE_PINS_CHANGED_EVENT,
    activateOfflineOwnerUnified,
    detectOfflinePreviewKind,
    formatOfflineError,
    isOfflineSupported,
    listOfflineFiles,
    pinFileForOffline,
    readVerifiedOfflineFile,
    removeOfflineFile,
    type OfflineFileView,
} from '@/lib/offline-files';
import { OFFLINE_OWNER_EVENT, OFFLINE_OWNER_KEY } from '@/lib/offline-pins';
import { storageSize } from '@/lib/storage-usage';
import { useLocale } from '@/lib/ui-preferences';

export type { GalleryAlbumSummary, GalleryExifSummary, GalleryItemSummary };

export type GalleryListResponse = {
    data: GalleryItemSummary[];
    total: number;
    page: number;
    per_page: number;
    has_more: boolean;
};

type GalleryAlbumListResponse = {
    data: GalleryAlbumSummary[];
};

type ExtractExifResponse = {
    file_id: string;
    exif: GalleryExifSummary | null;
    extracted: boolean;
};

type MutateAlbumItemsResponse = {
    album: GalleryAlbumSummary;
    added: number;
};

function formatBytesString(raw: string): string {
    try {
        return storageSize(BigInt(raw));
    } catch {
        return raw;
    }
}

function formatUnix(unixSeconds: string, locale: string): string {
    const secs = Number(unixSeconds);
    if (!Number.isFinite(secs) || secs <= 0) return unixSeconds;
    return new Date(secs * 1000).toLocaleString(locale === 'fa' ? 'fa-IR' : 'en-US');
}

export default function GalleryIndex() {
    const t = useAccountText();
    const locale = useLocale();
    const pageObj = usePage<{ offline_owner?: string | null; playbackOwner?: string | null }>();
    const { url } = pageObj;
    const queryParams = new URLSearchParams(url.split('?')[1]);
    const kindParam = queryParams.get('kind');
    const kind: 'image' | 'video' | null = kindParam === 'image' || kindParam === 'video' ? kindParam : null;
    const favoriteOnly = queryParams.get('favorite') === '1' || queryParams.get('favorite') === 'true';
    const offlineOnly = queryParams.get('view') === 'offline';
    const albumsView = queryParams.get('view') === 'albums';
    const albumIdParam = queryParams.get('album');
    const activeAlbumId = albumIdParam && /^\d+$/.test(albumIdParam) ? albumIdParam : null;
    const monthParam = queryParams.get('month') ?? '';

    const [galleryOwner, setGalleryOwner] = useState<string | null>(() => {
        if (pageObj.props.offline_owner) return pageObj.props.offline_owner;
        if (pageObj.props.playbackOwner) return pageObj.props.playbackOwner;
        if (typeof localStorage === 'undefined') return null;
        try {
            return localStorage.getItem(OFFLINE_OWNER_KEY);
        } catch {
            return null;
        }
    });
    const offlineSupported = isOfflineSupported();

    const GALLERY_PER_PAGE_KEY = 'roxifile.gallery.per_page';
    const GALLERY_DENSITY_KEY = 'roxifile.gallery.density';
    const [perPage, setPerPage] = useState<PageSizeOption>(() => {
        try {
            return normalizePageSize(localStorage.getItem(GALLERY_PER_PAGE_KEY), 50);
        } catch {
            return 50;
        }
    });
    const [density, setDensity] = useState<GalleryDensity>(() => {
        try {
            return normalizeGalleryDensity(localStorage.getItem(GALLERY_DENSITY_KEY), 'cozy');
        } catch {
            return 'cozy';
        }
    });
    const [page, setPage] = useState(1);
    const [loadedToPage, setLoadedToPage] = useState(1);
    const [hasMore, setHasMore] = useState(false);
    const [loadingMore, setLoadingMore] = useState(false);
    const [autoLoadPaused, setAutoLoadPaused] = useState(false);
    const loadMoreAbortRef = useRef<AbortController | null>(null);
    const [items, setItems] = useState<GalleryItemSummary[]>([]);
    const [albums, setAlbums] = useState<GalleryAlbumSummary[]>([]);
    const [total, setTotal] = useState(0);
    const [loading, setLoading] = useState(true);
    const [albumsLoading, setAlbumsLoading] = useState(false);
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState<string | null>(null);
    const [search, setSearch] = useState('');
    const [monthFilter, setMonthFilter] = useState(monthParam);
    const [viewerIndex, setViewerIndex] = useState<number | null>(null);
    const [viewerZoomed, setViewerZoomed] = useState(false);
    const [showMetadata, setShowMetadata] = useState(false);
    const [exifBusyId, setExifBusyId] = useState<string | null>(null);
    const [exifNotice, setExifNotice] = useState<string | null>(null);
    const [offlineRecords, setOfflineRecords] = useState<Map<string, OfflineFileView>>(() => new Map());
    const [offlineBusyId, setOfflineBusyId] = useState<string | null>(null);
    const [offlineThumbUrls, setOfflineThumbUrls] = useState<Map<string, string>>(() => new Map());
    const [viewerOfflineUrl, setViewerOfflineUrl] = useState<string | null>(null);
    const [viewerOfflineLoading, setViewerOfflineLoading] = useState(false);

    const [selectedIds, setSelectedIds] = useState<Set<string>>(() => new Set());
    const [targetAlbumId, setTargetAlbumId] = useState('');
    const [showCreateAlbum, setShowCreateAlbum] = useState(false);
    const [newAlbumName, setNewAlbumName] = useState('');
    const [newAlbumDescription, setNewAlbumDescription] = useState('');
    const [showEditAlbum, setShowEditAlbum] = useState(false);
    const [editAlbumName, setEditAlbumName] = useState('');
    const [editAlbumDescription, setEditAlbumDescription] = useState('');
    const [confirmDeleteAlbum, setConfirmDeleteAlbum] = useState(false);
    const [viewerAddAlbumId, setViewerAddAlbumId] = useState('');

    const offlineThumbUrlsRef = useRef<Map<string, string>>(new Map());
    const viewerRef = useRef<HTMLDivElement>(null);

    useNavigationGuard(busy);

    const handlePerPageChange = useCallback((next: PageSizeOption) => {
        try {
            localStorage.setItem(GALLERY_PER_PAGE_KEY, String(next));
        } catch {
            // Storage may be unavailable in private browsing.
        }
        setPerPage(next);
        setPage(1);
        setLoadedToPage(1);
        setAutoLoadPaused(false);
    }, []);

    const handleDensityChange = useCallback((next: GalleryDensity) => {
        setDensity(next);
        try {
            localStorage.setItem(GALLERY_DENSITY_KEY, next);
        } catch {
            // Storage may be unavailable in private browsing.
        }
    }, []);

    useEffect(() => {
        setMonthFilter(monthParam);
    }, [monthParam]);

    useEffect(() => {
        setSelectedIds(new Set());
        setShowEditAlbum(false);
        setConfirmDeleteAlbum(false);
        setExifNotice(null);
    }, [activeAlbumId, albumsView, offlineOnly, kind, favoriteOnly]);

    useEffect(() => {
        setPage(1);
        setLoadedToPage(1);
        setAutoLoadPaused(false);
    }, [activeAlbumId, albumsView, offlineOnly, kind, favoriteOnly, monthFilter, search]);

    useEffect(() => {
        return () => {
            loadMoreAbortRef.current?.abort();
        };
    }, []);

    useEffect(() => {
        if (pageObj.props.offline_owner) setGalleryOwner(pageObj.props.offline_owner);
        else if (pageObj.props.playbackOwner) setGalleryOwner(pageObj.props.playbackOwner);
    }, [pageObj.props.offline_owner, pageObj.props.playbackOwner]);

    const loadAlbums = useCallback(async () => {
        if (typeof navigator !== 'undefined' && navigator.onLine === false) return;
        setAlbumsLoading(true);
        try {
            const res = await json<GalleryAlbumListResponse>('/media/gallery/albums');
            const list = Array.isArray(res.data) ? res.data : [];
            setAlbums(list);
            setTargetAlbumId((prev) => (prev && list.some((a) => a.id === prev) ? prev : (list[0]?.id ?? '')));
            setViewerAddAlbumId((prev) => (prev && list.some((a) => a.id === prev) ? prev : (list[0]?.id ?? '')));
        } catch {
            // Keep existing album state on offline/transient failure.
        } finally {
            setAlbumsLoading(false);
        }
    }, []);

    const loadOfflineRecords = useCallback(
        async (signal?: AbortSignal) => {
            if (!galleryOwner || !offlineSupported) {
                setOfflineRecords(new Map());
                return;
            }
            const reqSignal = signal ?? new AbortController().signal;
            try {
                if (typeof navigator === 'undefined' || navigator.onLine !== false) {
                    const activated = await activateOfflineOwnerUnified(galleryOwner, reqSignal);
                    if (!activated || reqSignal.aborted) {
                        if (!reqSignal.aborted) setOfflineRecords(new Map());
                        return;
                    }
                }
                const res = await listOfflineFiles(galleryOwner, reqSignal);
                if (reqSignal.aborted) return;
                const map = new Map<string, OfflineFileView>();
                for (const rec of res.files) {
                    if (rec.status !== 'present') continue;
                    const mediaKind = detectOfflinePreviewKind(rec.mimeType, rec.extension, rec.size);
                    if (mediaKind === 'image' || mediaKind === 'video') {
                        const existing = map.get(rec.fileId);
                        if (!existing || rec.version >= existing.version) {
                            map.set(rec.fileId, rec);
                        }
                    }
                }
                setOfflineRecords(map);
            } catch {
                if (!reqSignal.aborted) setOfflineRecords(new Map());
            }
        },
        [galleryOwner, offlineSupported],
    );

    useEffect(() => {
        const controller = new AbortController();
        void loadOfflineRecords(controller.signal);
        const onChanged = () => void loadOfflineRecords();
        const onOwnerChange = () => {
            if (pageObj.props.offline_owner) {
                void loadOfflineRecords();
                return;
            }
            try {
                setGalleryOwner(localStorage.getItem(OFFLINE_OWNER_KEY));
            } catch {
                setGalleryOwner(null);
            }
        };
        window.addEventListener(OFFLINE_PINS_CHANGED_EVENT, onChanged);
        window.addEventListener(OFFLINE_OWNER_EVENT, onOwnerChange);
        return () => {
            controller.abort();
            window.removeEventListener(OFFLINE_PINS_CHANGED_EVENT, onChanged);
            window.removeEventListener(OFFLINE_OWNER_EVENT, onOwnerChange);
        };
    }, [loadOfflineRecords, pageObj.props.offline_owner]);

    useEffect(() => {
        if (!offlineOnly) {
            void loadAlbums();
        }
    }, [loadAlbums, offlineOnly]);

    const loadGallery = useCallback(async () => {
        loadMoreAbortRef.current?.abort();
        setLoadingMore(false);
        setAutoLoadPaused(false);
        if (offlineOnly) {
            setLoading(true);
            setError(null);
            await loadOfflineRecords();
            setHasMore(false);
            setLoading(false);
            return;
        }
        if (albumsView) {
            setLoading(true);
            setError(null);
            await loadAlbums();
            setHasMore(false);
            setLoading(false);
            return;
        }
        setLoading(true);
        setError(null);
        try {
            const params = new URLSearchParams();
            if (kind) params.set('kind', kind);
            if (favoriteOnly) params.set('favorite', 'true');
            if (activeAlbumId) params.set('album_id', activeAlbumId);
            if (monthFilter) params.set('month', monthFilter);
            if (search.trim()) params.set('q', search.trim());
            params.set('page', String(page));
            params.set('per_page', String(perPage));
            const res = await json<GalleryListResponse>(`/media/gallery?${params.toString()}`);
            setItems(res.data);
            setTotal(res.total);
            setHasMore(Boolean(res.has_more));
            setLoadedToPage(res.page || page);
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setLoading(false);
        }
    }, [
        activeAlbumId,
        albumsView,
        favoriteOnly,
        kind,
        loadAlbums,
        loadOfflineRecords,
        locale,
        monthFilter,
        offlineOnly,
        page,
        perPage,
        search,
    ]);

    const loadMoreGallery = useCallback(async () => {
        if (loading || loadingMore || !hasMore || offlineOnly || albumsView) return;
        loadMoreAbortRef.current?.abort();
        const controller = new AbortController();
        loadMoreAbortRef.current = controller;
        setLoadingMore(true);
        setAutoLoadPaused(false);
        try {
            const nextPage = loadedToPage + 1;
            const params = new URLSearchParams();
            if (kind) params.set('kind', kind);
            if (favoriteOnly) params.set('favorite', 'true');
            if (activeAlbumId) params.set('album_id', activeAlbumId);
            if (monthFilter) params.set('month', monthFilter);
            if (search.trim()) params.set('q', search.trim());
            params.set('page', String(nextPage));
            params.set('per_page', String(perPage));
            const res = await json<GalleryListResponse>(`/media/gallery?${params.toString()}`, {
                signal: controller.signal,
            });
            if (controller.signal.aborted) return;
            if (res.data.length === 0) {
                setHasMore(false);
                setAutoLoadPaused(true);
                return;
            }
            setItems((prev) => appendUniqueById(prev, res.data));
            setTotal(res.total);
            setHasMore(Boolean(res.has_more));
            setLoadedToPage(res.page || nextPage);
        } catch (err) {
            if (!controller.signal.aborted) {
                setAutoLoadPaused(true);
                setError(errorLabel(err, locale));
            }
        } finally {
            if (!controller.signal.aborted) setLoadingMore(false);
        }
    }, [
        activeAlbumId,
        albumsView,
        favoriteOnly,
        hasMore,
        kind,
        loadedToPage,
        loading,
        loadingMore,
        locale,
        monthFilter,
        offlineOnly,
        perPage,
        search,
    ]);

    useEffect(() => {
        void loadGallery();
    }, [loadGallery]);

    const activeAlbum = useMemo(
        () => (activeAlbumId ? (albums.find((a) => a.id === activeAlbumId) ?? null) : null),
        [activeAlbumId, albums],
    );

    const albumById = useMemo(() => new Map(albums.map((a) => [a.id, a])), [albums]);

    const filteredAlbums = useMemo(() => {
        const q = search.trim().toLowerCase();
        return q
            ? albums.filter((a) => a.name.toLowerCase().includes(q) || a.description.toLowerCase().includes(q))
            : albums;
    }, [albums, search]);

    const offlineItems = useMemo<GalleryItemSummary[]>(() => {
        const q = search.trim().toLowerCase();
        return [...offlineRecords.values()]
            .filter((rec) => !q || rec.name.toLowerCase().includes(q))
            .map((rec) => ({
                id: rec.fileId,
                name: rec.name,
                mime_type:
                    rec.mimeType ??
                    (detectOfflinePreviewKind(rec.mimeType, rec.extension, rec.size) === 'video'
                        ? 'video/mp4'
                        : 'image/png'),
                size_bytes: String(rec.size),
                favorite: false,
                created_at_unix: String(rec.pinnedAtUnix),
                current_version: rec.version,
                sha256: rec.sha256,
                preview_url: `/files/${rec.fileId}/preview`,
                download_url: `/files/${rec.fileId}/download`,
                exif: null,
                album_ids: [],
            }));
    }, [offlineRecords, search]);

    const displayItems = offlineOnly ? offlineItems : items;
    const displayTotal = offlineOnly ? offlineItems.length : albumsView ? filteredAlbums.length : total;

    const availableMonths = useMemo(() => {
        const set = new Set<string>();
        if (monthFilter) set.add(monthFilter);
        for (const item of items) {
            const m = galleryMonthKey(item.taken_at_unix ?? item.created_at_unix);
            if (m) set.add(m);
        }
        return [...set].sort((a, b) => b.localeCompare(a));
    }, [items, monthFilter]);

    const timelineGroups = useMemo(() => {
        if (offlineOnly || activeAlbumId) {
            return [{ key: 'flat', items: displayItems }];
        }
        return groupGalleryItemsByDate(displayItems);
    }, [activeAlbumId, displayItems, offlineOnly]);

    const itemIndexMap = useMemo(() => new Map(displayItems.map((item, idx) => [item.id, idx])), [displayItems]);

    useEffect(() => {
        if (!offlineOnly || !galleryOwner || !offlineSupported) return;
        const controller = new AbortController();
        const created = new Map<string, string>();
        void (async () => {
            for (const rec of offlineRecords.values()) {
                if (controller.signal.aborted) break;
                const mediaKind = detectOfflinePreviewKind(rec.mimeType, rec.extension, rec.size);
                if (mediaKind !== 'image') continue;
                try {
                    const { previewBlob } = await readVerifiedOfflineFile(galleryOwner, rec, controller.signal);
                    if (controller.signal.aborted) break;
                    created.set(rec.fileId, URL.createObjectURL(previewBlob));
                } catch {
                    // Skip damaged local copies for thumbnail rendering.
                }
            }
            if (!controller.signal.aborted) {
                for (const prevUrl of offlineThumbUrlsRef.current.values()) URL.revokeObjectURL(prevUrl);
                offlineThumbUrlsRef.current = created;
                setOfflineThumbUrls(new Map(created));
            } else {
                for (const urlItem of created.values()) URL.revokeObjectURL(urlItem);
            }
        })();
        return () => {
            controller.abort();
            for (const prevUrl of created.values()) URL.revokeObjectURL(prevUrl);
        };
    }, [offlineOnly, galleryOwner, offlineSupported, offlineRecords]);

    useEffect(() => {
        return () => {
            for (const prevUrl of offlineThumbUrlsRef.current.values()) URL.revokeObjectURL(prevUrl);
            offlineThumbUrlsRef.current.clear();
        };
    }, []);

    const viewerItem =
        viewerIndex !== null && viewerIndex >= 0 && viewerIndex < displayItems.length
            ? displayItems[viewerIndex]
            : null;
    const viewerOfflineRecord = viewerItem ? (offlineRecords.get(viewerItem.id) ?? null) : null;
    const isViewerOpen = viewerIndex !== null;

    useEffect(() => {
        setExifNotice(null);
        setViewerZoomed(false);
    }, [viewerItem?.id]);

    useEffect(() => {
        if (!viewerItem || !viewerOfflineRecord || !galleryOwner) {
            setViewerOfflineUrl(null);
            setViewerOfflineLoading(false);
            return;
        }
        const controller = new AbortController();
        let activeUrl: string | null = null;
        setViewerOfflineLoading(true);
        setViewerOfflineUrl(null);
        void readVerifiedOfflineFile(galleryOwner, viewerOfflineRecord, controller.signal)
            .then(({ previewBlob }) => {
                if (controller.signal.aborted) return;
                activeUrl = URL.createObjectURL(previewBlob);
                setViewerOfflineUrl(activeUrl);
            })
            .catch(() => {
                if (!controller.signal.aborted) setViewerOfflineUrl(null);
            })
            .finally(() => {
                if (!controller.signal.aborted) setViewerOfflineLoading(false);
            });
        return () => {
            controller.abort();
            if (activeUrl) URL.revokeObjectURL(activeUrl);
        };
    }, [galleryOwner, viewerItem, viewerOfflineRecord]);

    useEffect(() => {
        if (!isViewerOpen) return;
        const previous = document.activeElement;
        const focusFirst = () => {
            const target = viewerRef.current?.querySelector<HTMLElement>('[data-gallery-close], ' + FOCUSABLE_SELECTOR);
            target?.focus();
        };
        focusFirst();
        const onKey = (event: KeyboardEvent) => {
            if (event.key === 'Escape') {
                event.preventDefault();
                setViewerIndex(null);
            } else if (event.key === 'ArrowRight') {
                event.preventDefault();
                setViewerIndex((i) =>
                    i === null ? null : Math.max(0, Math.min(displayItems.length - 1, i + (locale === 'fa' ? -1 : 1))),
                );
            } else if (event.key === 'ArrowLeft') {
                event.preventDefault();
                setViewerIndex((i) =>
                    i === null ? null : Math.max(0, Math.min(displayItems.length - 1, i + (locale === 'fa' ? 1 : -1))),
                );
            } else if (event.key === 'Tab' && viewerRef.current) {
                const focusables = Array.from(viewerRef.current.querySelectorAll<HTMLElement>(FOCUSABLE_SELECTOR));
                const idx = focusables.indexOf(document.activeElement as HTMLElement);
                const next = nextTrappedFocusIndex(idx, focusables.length, event.shiftKey);
                if (next !== null) {
                    event.preventDefault();
                    focusables[next]?.focus();
                }
            }
        };
        window.addEventListener('keydown', onKey);
        return () => {
            window.removeEventListener('keydown', onKey);
            if (previous instanceof HTMLElement && previous.isConnected) {
                previous.focus();
            }
        };
    }, [isViewerOpen, displayItems.length, locale]);

    function toggleSelected(id: string) {
        setSelectedIds((prev) => {
            const next = new Set(prev);
            if (next.has(id)) next.delete(id);
            else next.add(id);
            return next;
        });
    }

    async function handleToggleFavorite(item: GalleryItemSummary) {
        setBusy(true);
        setError(null);
        try {
            await mutate(`/files/${item.id}/favorite`, 'PATCH', { favorite: !item.favorite });
            setItems((prev) => prev.map((x) => (x.id === item.id ? { ...x, favorite: !item.favorite } : x)));
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function handleToggleOffline(item: GalleryItemSummary) {
        if (!galleryOwner || !offlineSupported || offlineBusyId) return;
        const existing = offlineRecords.get(item.id);
        setOfflineBusyId(item.id);
        try {
            const signal = new AbortController().signal;
            if (existing) {
                await removeOfflineFile(galleryOwner, existing, signal);
                toast.success(t('Removed from offline gallery.', 'از گالری آفلاین حذف شد.'));
            } else {
                const ok = await activateOfflineOwnerUnified(galleryOwner, signal);
                if (!ok) {
                    throw new Error('Account scope unavailable.');
                }
                const ext = item.name.includes('.') ? (item.name.split('.').pop() ?? null) : null;
                await pinFileForOffline(
                    galleryOwner,
                    {
                        id: item.id,
                        name: item.name,
                        mime_type: item.mime_type,
                        extension: ext,
                        current_version: item.current_version ?? 1,
                        size_bytes: item.size_bytes,
                        sha256: item.sha256 ?? '',
                    },
                    signal,
                    () => {},
                );
                toast.success(t('Saved for offline viewing.', 'برای مشاهده آفلاین ذخیره شد.'));
            }
        } catch (err) {
            toast.error(formatOfflineError(err, locale));
        } finally {
            setOfflineBusyId(null);
        }
    }

    async function handleCreateAlbum(event: React.FormEvent) {
        event.preventDefault();
        if (!newAlbumName.trim()) return;
        setBusy(true);
        setError(null);
        try {
            const created = await mutate<GalleryAlbumSummary>('/media/gallery/albums', 'POST', {
                name: newAlbumName.trim(),
                description: newAlbumDescription.trim(),
            });
            setAlbums((prev) => [created, ...prev]);
            setTargetAlbumId(created.id);
            setViewerAddAlbumId(created.id);
            setNewAlbumName('');
            setNewAlbumDescription('');
            setShowCreateAlbum(false);
            toast.success(t('Album created.', 'آلبوم ساخته شد.'));
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function handleUpdateAlbum(event: React.FormEvent) {
        event.preventDefault();
        if (!activeAlbumId || !editAlbumName.trim()) return;
        setBusy(true);
        setError(null);
        try {
            const updated = await mutate<GalleryAlbumSummary>(`/media/gallery/albums/${activeAlbumId}`, 'PATCH', {
                name: editAlbumName.trim(),
                description: editAlbumDescription.trim(),
            });
            setAlbums((prev) => prev.map((a) => (a.id === updated.id ? updated : a)));
            setShowEditAlbum(false);
            toast.success(t('Album updated.', 'آلبوم به‌روزرسانی شد.'));
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function handleSetAlbumCover(fileId: string | null) {
        if (!activeAlbumId) return;
        setBusy(true);
        setError(null);
        try {
            const updated = await mutate<GalleryAlbumSummary>(`/media/gallery/albums/${activeAlbumId}`, 'PATCH', {
                cover_file_id: fileId,
            });
            setAlbums((prev) => prev.map((a) => (a.id === updated.id ? updated : a)));
            toast.success(
                fileId ? t('Album cover updated.', 'کاور آلبوم تنظیم شد.') : t('Cover cleared.', 'کاور سفارشی حذف شد.'),
            );
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function handleDeleteAlbum() {
        if (!activeAlbumId) return;
        setBusy(true);
        setError(null);
        try {
            await mutate(`/media/gallery/albums/${activeAlbumId}`, 'DELETE');
            setAlbums((prev) => prev.filter((a) => a.id !== activeAlbumId));
            toast.success(
                t(
                    'Album deleted. Original files remain in your library.',
                    'آلبوم حذف شد. فایل‌های اصلی در کتابخانه باقی می‌مانند.',
                ),
            );
            router.visit('/gallery?view=albums');
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
            setConfirmDeleteAlbum(false);
        }
    }

    async function handleAddItemsToAlbum(albumId: string, fileIds: string[]) {
        if (!albumId || fileIds.length === 0) return;
        setBusy(true);
        setError(null);
        try {
            const res = await mutate<MutateAlbumItemsResponse>(`/media/gallery/albums/${albumId}/items`, 'POST', {
                file_ids: fileIds,
            });
            setAlbums((prev) => prev.map((a) => (a.id === res.album.id ? res.album : a)));
            const addedSet = new Set(fileIds);
            setItems((prev) =>
                prev.map((item) => {
                    if (!addedSet.has(item.id)) return item;
                    const existing = item.album_ids ?? [];
                    return existing.includes(albumId) ? item : { ...item, album_ids: [...existing, albumId] };
                }),
            );
            setSelectedIds(new Set());
            toast.success(
                res.added > 0
                    ? t(`Added to ${res.album.name}.`, `به آلبوم «${res.album.name}» اضافه شد.`)
                    : t('Already in this album.', 'این موارد قبلاً در این آلبوم بودند.'),
            );
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function handleRemoveItemFromAlbum(albumId: string, fileId: string) {
        setBusy(true);
        setError(null);
        try {
            await mutate(`/media/gallery/albums/${albumId}/items/${fileId}`, 'DELETE');
            setItems((prev) =>
                activeAlbumId === albumId
                    ? prev.filter((item) => item.id !== fileId)
                    : prev.map((item) =>
                          item.id === fileId
                              ? { ...item, album_ids: (item.album_ids ?? []).filter((aid) => aid !== albumId) }
                              : item,
                      ),
            );
            if (activeAlbumId === albumId) {
                setTotal((prev) => Math.max(0, prev - 1));
                setViewerIndex((curr) => (curr !== null && viewerItem?.id === fileId ? null : curr));
            }
            void loadAlbums();
            toast.success(t('Removed from album. Original file was kept.', 'از آلبوم حذف شد. فایل اصلی باقی ماند.'));
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function handleExtractExif(item: GalleryItemSummary) {
        if (exifBusyId) return;
        setExifBusyId(item.id);
        setExifNotice(null);
        try {
            const res = await mutate<ExtractExifResponse>(`/media/gallery/items/${item.id}/exif/extract`, 'POST');
            if (res.exif) {
                setItems((prev) =>
                    prev.map((x) =>
                        x.id === item.id
                            ? { ...x, exif: res.exif, taken_at_unix: res.exif?.taken_at_unix ?? x.taken_at_unix }
                            : x,
                    ),
                );
                toast.success(t('Image metadata loaded.', 'اطلاعات فنی تصویر بارگذاری شد.'));
            } else {
                setExifNotice(
                    t(
                        'No embedded EXIF or dimension metadata was found in this image.',
                        'اطلاعات EXIF یا ابعاد در این تصویر ثبت نشده است.',
                    ),
                );
            }
        } catch (err) {
            setExifNotice(errorLabel(err, locale));
        } finally {
            setExifBusyId(null);
        }
    }

    const heading = offlineOnly
        ? t('Offline gallery', 'گالری آفلاین')
        : albumsView
          ? t('Albums', 'آلبوم‌ها')
          : activeAlbumId
            ? (activeAlbum?.name ?? t('Album', 'آلبوم'))
            : favoriteOnly
              ? t('Favorite media', 'رسانه‌های مورد علاقه')
              : kind === 'image'
                ? t('Photos', 'تصاویر')
                : kind === 'video'
                  ? t('Videos', 'ویدیوها')
                  : t('Gallery', 'گالری');

    const renderMediaCard = (item: GalleryItemSummary) => {
        const idx = itemIndexMap.get(item.id) ?? 0;
        const isVideo = item.mime_type.startsWith('video/');
        const isSavedOffline = offlineRecords.has(item.id);
        const isOfflineBusy = offlineBusyId === item.id;
        const isSelected = selectedIds.has(item.id);
        const canSaveOffline = offlineSupported && Boolean(galleryOwner) && (isSavedOffline || Boolean(item.sha256));
        const thumbSrc = offlineOnly ? (offlineThumbUrls.get(item.id) ?? null) : item.preview_url;
        const isAlbumCover = Boolean(activeAlbum && activeAlbum.cover_file_id === item.id);
        return (
            <article
                key={item.id}
                data-gallery-item={item.id}
                className={`group relative overflow-hidden rounded-2xl border bg-card shadow-2xs hover:border-primary/40 hover:shadow-sm ${
                    isSelected ? 'border-primary ring-2 ring-primary/30' : 'border-border/75'
                }`}
            >
                {!offlineOnly && (
                    <label
                        className="absolute end-2 top-2 z-10 flex size-6 cursor-pointer items-center justify-center rounded-lg bg-background/90 shadow-xs ring-1 ring-border/60"
                        aria-label={t(`Select ${item.name}`, `انتخاب ${item.name}`)}
                    >
                        <input
                            type="checkbox"
                            data-gallery-select={item.id}
                            checked={isSelected}
                            onChange={() => toggleSelected(item.id)}
                            className="size-3.5 accent-primary"
                        />
                    </label>
                )}
                {isSavedOffline && (
                    <span
                        data-gallery-offline="true"
                        aria-label={t('Available offline', 'در دسترس آفلاین')}
                        className="pointer-events-none absolute start-2 top-2 z-10 inline-flex items-center gap-0.5 rounded-full bg-emerald-600/90 px-1.5 py-0.5 text-[10px] font-medium text-white shadow-xs"
                    >
                        <HardDriveDownload className="size-2.5" aria-hidden="true" />
                    </span>
                )}
                <button
                    type="button"
                    className="relative block aspect-square w-full overflow-hidden bg-muted/40 text-start focus-visible:outline-2 focus-visible:outline-ring"
                    aria-label={t(`Open ${item.name}`, `باز کردن ${item.name}`)}
                    onClick={() => {
                        setShowMetadata(false);
                        setViewerZoomed(false);
                        setViewerIndex(idx);
                    }}
                >
                    {isVideo ? (
                        <div className="relative flex h-full w-full flex-col items-center justify-center gap-2 bg-gradient-to-br from-slate-900 via-slate-800 to-rose-950/90 p-2 text-white">
                            <span className="flex size-11 items-center justify-center rounded-full bg-white/15 ring-1 ring-white/25 transition-transform duration-300 group-hover:scale-105">
                                <Play className="size-5 translate-x-px fill-current" aria-hidden="true" />
                            </span>
                            <span className="rounded-md bg-black/45 px-1.5 py-0.5 font-mono text-[9px] font-semibold uppercase tracking-wider text-white/90">
                                VIDEO
                            </span>
                        </div>
                    ) : thumbSrc ? (
                        <img
                            src={thumbSrc}
                            alt={item.name}
                            loading="lazy"
                            className="h-full w-full object-cover transition-transform duration-300 group-hover:scale-[1.03]"
                        />
                    ) : (
                        <div className="flex h-full w-full items-center justify-center text-muted-foreground">
                            <Spinner className="size-4 text-primary" aria-hidden="true" />
                        </div>
                    )}
                </button>
                <div className="flex items-center justify-between gap-0.5 px-2.5 py-1.5">
                    <span className="min-w-0 flex-1 truncate text-xs font-medium">{item.name}</span>
                    {activeAlbumId && !offlineOnly && (
                        <>
                            <Button
                                type="button"
                                size="icon"
                                variant="ghost"
                                className="size-6 shrink-0"
                                data-album-cover-btn={item.id}
                                disabled={busy || isAlbumCover}
                                aria-label={
                                    isAlbumCover
                                        ? t('Current album cover', 'کاور فعلی آلبوم')
                                        : t(`Set ${item.name} as album cover`, `انتخاب ${item.name} به‌عنوان کاور آلبوم`)
                                }
                                title={t('Set as cover', 'کاور آلبوم')}
                                onClick={() => void handleSetAlbumCover(item.id)}
                            >
                                <ImageIcon
                                    className={`size-3.5 ${isAlbumCover ? 'text-primary' : 'text-muted-foreground'}`}
                                    aria-hidden="true"
                                />
                            </Button>
                            <Button
                                type="button"
                                size="icon"
                                variant="ghost"
                                className="size-6 shrink-0"
                                data-album-remove-btn={item.id}
                                disabled={busy}
                                aria-label={t(`Remove ${item.name} from album`, `حذف ${item.name} از آلبوم`)}
                                title={t('Remove from album', 'حذف از آلبوم')}
                                onClick={() => void handleRemoveItemFromAlbum(activeAlbumId, item.id)}
                            >
                                <X className="size-3.5 text-muted-foreground" aria-hidden="true" />
                            </Button>
                        </>
                    )}
                    {canSaveOffline && (
                        <Button
                            type="button"
                            size="icon"
                            variant="ghost"
                            className="size-6 shrink-0"
                            data-gallery-offline-btn={item.id}
                            disabled={busy || isOfflineBusy}
                            aria-label={
                                isSavedOffline
                                    ? t(`Remove ${item.name} from offline`, `حذف ${item.name} از آفلاین`)
                                    : t(`Save ${item.name} offline`, `ذخیره ${item.name} برای آفلاین`)
                            }
                            aria-pressed={isSavedOffline}
                            onClick={() => void handleToggleOffline(item)}
                        >
                            {isOfflineBusy ? (
                                <Spinner className="size-3.5 text-primary" aria-hidden="true" />
                            ) : isSavedOffline && offlineOnly ? (
                                <Trash2 className="size-3.5 text-muted-foreground" aria-hidden="true" />
                            ) : (
                                <HardDriveDownload
                                    className={`size-3.5 ${isSavedOffline ? 'text-emerald-600 dark:text-emerald-400' : 'text-muted-foreground'}`}
                                    aria-hidden="true"
                                />
                            )}
                        </Button>
                    )}
                    {!offlineOnly && (
                        <Button
                            type="button"
                            size="icon"
                            variant="ghost"
                            className="size-6 shrink-0"
                            disabled={busy}
                            aria-label={
                                item.favorite
                                    ? t(`Unfavorite ${item.name}`, `حذف ${item.name} از علاقه‌مندی‌ها`)
                                    : t(`Favorite ${item.name}`, `افزودن ${item.name} به علاقه‌مندی‌ها`)
                            }
                            aria-pressed={item.favorite}
                            onClick={() => void handleToggleFavorite(item)}
                        >
                            <Heart
                                className={`size-3.5 ${item.favorite ? 'fill-rose-500 text-rose-500' : 'text-muted-foreground'}`}
                                aria-hidden="true"
                            />
                        </Button>
                    )}
                </div>
            </article>
        );
    };

    const viewerExif = viewerItem?.exif ?? null;
    const viewerCamera = formatExifCamera(viewerExif);
    const viewerExposure = formatExifExposure(viewerExif);
    const viewerDims = formatExifDimensions(viewerExif);
    const viewerCoords = formatExifCoordinates(viewerExif);

    return (
        <main lang={locale} dir={locale === 'fa' ? 'rtl' : 'ltr'} className="min-h-full">
            <Head title={heading} />
            <div className="workspace-frame workspace-page">
                <header className="workspace-heading">
                    <div className="flex min-w-0 items-start gap-2.5">
                        <IconBadge
                            icon={albumsView || activeAlbumId ? Folder : offlineOnly ? HardDriveDownload : Images}
                            tone={albumsView || activeAlbumId ? 'amber' : 'emerald'}
                            size="sm"
                        />
                        <div className="min-w-0 space-y-1">
                            {activeAlbumId && (
                                <Button
                                    type="button"
                                    size="sm"
                                    variant="ghost"
                                    className="-ms-2 mb-0.5 h-7 gap-1 px-2 text-xs text-muted-foreground"
                                    onClick={() => router.visit('/gallery?view=albums')}
                                >
                                    <ArrowLeft className="size-3.5 rtl:rotate-180" aria-hidden="true" />
                                    {t('All albums', 'همه آلبوم‌ها')}
                                </Button>
                            )}
                            <h1 className="page-title">{heading}</h1>
                            <p className="text-sm text-muted-foreground">
                                {activeAlbumId
                                    ? activeAlbum?.description ||
                                      t(
                                          'Removing an item from this album keeps the original file in your library.',
                                          'حذف یک مورد از این آلبوم، فایل اصلی را در کتابخانه نگه می‌دارد.',
                                      )
                                    : albumsView
                                      ? t(
                                            'Organize verified photos and videos into albums without duplicating files.',
                                            'عکس‌ها و ویدیوهای تأییدشده را بدون کپی‌کردن فایل‌ها در آلبوم‌ها مرتب کنید.',
                                        )
                                      : t(
                                            'Photos and videos from your verified storage library.',
                                            'تصاویر و ویدیوهای تأییدشده در فضای ذخیره‌سازی شما.',
                                        )}
                            </p>
                        </div>
                    </div>
                    <div className="flex flex-wrap items-center gap-1.5">
                        {albumsView && (
                            <Button
                                type="button"
                                size="sm"
                                data-gallery-new-album-btn
                                onClick={() => setShowCreateAlbum((v) => !v)}
                            >
                                <FolderPlus className="size-3.5" aria-hidden="true" />
                                {t('New album', 'آلبوم جدید')}
                            </Button>
                        )}
                        {activeAlbumId && activeAlbum && (
                            <>
                                <Button
                                    type="button"
                                    size="sm"
                                    variant="outline"
                                    data-gallery-album-edit-btn
                                    onClick={() => {
                                        setEditAlbumName(activeAlbum.name);
                                        setEditAlbumDescription(activeAlbum.description);
                                        setShowEditAlbum((v) => !v);
                                        setConfirmDeleteAlbum(false);
                                    }}
                                >
                                    <Pencil className="size-3.5" aria-hidden="true" />
                                    {t('Edit', 'ویرایش')}
                                </Button>
                                <Button
                                    type="button"
                                    size="sm"
                                    variant="outline"
                                    data-gallery-album-delete-btn
                                    onClick={() => {
                                        setConfirmDeleteAlbum((v) => !v);
                                        setShowEditAlbum(false);
                                    }}
                                >
                                    <Trash2 className="size-3.5" aria-hidden="true" />
                                    {t('Delete', 'حذف آلبوم')}
                                </Button>
                            </>
                        )}
                        <Button
                            type="button"
                            size="sm"
                            variant="outline"
                            disabled={loading || albumsLoading || busy}
                            onClick={() => void loadGallery()}
                        >
                            <RefreshCw className={`size-3.5 ${loading ? 'animate-spin' : ''}`} aria-hidden="true" />
                            {t('Refresh', 'تازه‌سازی')}
                        </Button>
                    </div>
                </header>

                <nav
                    aria-label={t('Gallery views', 'بخش‌های گالری')}
                    className="inline-flex w-fit max-w-full flex-wrap items-center gap-1 rounded-xl border border-border/75 bg-muted/45 p-1 shadow-2xs"
                >
                    <Button
                        type="button"
                        size="sm"
                        variant={
                            !kind && !favoriteOnly && !offlineOnly && !albumsView && !activeAlbumId
                                ? 'secondary'
                                : 'outline'
                        }
                        onClick={() => router.visit('/gallery')}
                    >
                        <Images className="size-3.5" aria-hidden="true" />
                        {t('All media', 'همه رسانه‌ها')}
                    </Button>
                    <Button
                        type="button"
                        size="sm"
                        data-gallery-tab="albums"
                        variant={albumsView || activeAlbumId ? 'secondary' : 'outline'}
                        onClick={() => router.visit('/gallery?view=albums')}
                    >
                        <Folder className="size-3.5" aria-hidden="true" />
                        {t('Albums', 'آلبوم‌ها')}
                    </Button>
                    <Button
                        type="button"
                        size="sm"
                        variant={
                            kind === 'image' && !favoriteOnly && !offlineOnly && !albumsView && !activeAlbumId
                                ? 'secondary'
                                : 'outline'
                        }
                        onClick={() => router.visit('/gallery?kind=image')}
                    >
                        <ImageIcon className="size-3.5" aria-hidden="true" />
                        {t('Photos', 'تصاویر')}
                    </Button>
                    <Button
                        type="button"
                        size="sm"
                        variant={
                            kind === 'video' && !favoriteOnly && !offlineOnly && !albumsView && !activeAlbumId
                                ? 'secondary'
                                : 'outline'
                        }
                        onClick={() => router.visit('/gallery?kind=video')}
                    >
                        <Video className="size-3.5" aria-hidden="true" />
                        {t('Videos', 'ویدیوها')}
                    </Button>
                    <Button
                        type="button"
                        size="sm"
                        variant={
                            favoriteOnly && !offlineOnly && !albumsView && !activeAlbumId ? 'secondary' : 'outline'
                        }
                        onClick={() => router.visit('/gallery?favorite=1')}
                    >
                        <Heart className="size-3.5" aria-hidden="true" />
                        {t('Favorites', 'علاقه‌مندی‌ها')}
                    </Button>
                    <Button
                        type="button"
                        size="sm"
                        variant={offlineOnly ? 'secondary' : 'outline'}
                        onClick={() => router.visit('/gallery?view=offline')}
                    >
                        <HardDriveDownload className="size-3.5" aria-hidden="true" />
                        {t('Offline', 'آفلاین')}
                    </Button>
                </nav>

                {showCreateAlbum && albumsView && (
                    <form
                        data-gallery-album-form
                        onSubmit={(e) => void handleCreateAlbum(e)}
                        className="flex flex-col gap-2 rounded-xl border border-border/75 bg-card p-3 shadow-xs sm:flex-row sm:items-end"
                    >
                        <div className="min-w-0 flex-1 space-y-1">
                            <label htmlFor="new-album-name" className="text-xs font-medium text-muted-foreground">
                                {t('Album name', 'نام آلبوم')}
                            </label>
                            <Input
                                id="new-album-name"
                                required
                                maxLength={120}
                                value={newAlbumName}
                                onChange={(e) => setNewAlbumName(e.target.value)}
                                placeholder={t('e.g. Summer trip', 'مثلاً سفر تابستان')}
                            />
                        </div>
                        <div className="min-w-0 flex-1 space-y-1">
                            <label htmlFor="new-album-desc" className="text-xs font-medium text-muted-foreground">
                                {t('Description (optional)', 'توضیحات (اختیاری)')}
                            </label>
                            <Input
                                id="new-album-desc"
                                maxLength={500}
                                value={newAlbumDescription}
                                onChange={(e) => setNewAlbumDescription(e.target.value)}
                                placeholder={t('Short note', 'یادداشت کوتاه')}
                            />
                        </div>
                        <div className="flex items-center gap-1.5">
                            <Button type="submit" size="sm" disabled={busy || !newAlbumName.trim()}>
                                {t('Create', 'ساخت')}
                            </Button>
                            <Button type="button" size="sm" variant="ghost" onClick={() => setShowCreateAlbum(false)}>
                                {t('Cancel', 'انصراف')}
                            </Button>
                        </div>
                    </form>
                )}

                {showEditAlbum && activeAlbum && (
                    <form
                        data-gallery-album-edit-form
                        onSubmit={(e) => void handleUpdateAlbum(e)}
                        className="flex flex-col gap-2 rounded-xl border border-border/75 bg-card p-3 shadow-xs sm:flex-row sm:items-end"
                    >
                        <div className="min-w-0 flex-1 space-y-1">
                            <label htmlFor="edit-album-name" className="text-xs font-medium text-muted-foreground">
                                {t('Album name', 'نام آلبوم')}
                            </label>
                            <Input
                                id="edit-album-name"
                                required
                                maxLength={120}
                                value={editAlbumName}
                                onChange={(e) => setEditAlbumName(e.target.value)}
                            />
                        </div>
                        <div className="min-w-0 flex-1 space-y-1">
                            <label htmlFor="edit-album-desc" className="text-xs font-medium text-muted-foreground">
                                {t('Description', 'توضیحات')}
                            </label>
                            <Input
                                id="edit-album-desc"
                                maxLength={500}
                                value={editAlbumDescription}
                                onChange={(e) => setEditAlbumDescription(e.target.value)}
                            />
                        </div>
                        <div className="flex flex-wrap items-center gap-1.5">
                            <Button type="submit" size="sm" disabled={busy || !editAlbumName.trim()}>
                                {t('Save', 'ذخیره')}
                            </Button>
                            {activeAlbum.cover_file_id && (
                                <Button
                                    type="button"
                                    size="sm"
                                    variant="outline"
                                    disabled={busy}
                                    onClick={() => void handleSetAlbumCover(null)}
                                >
                                    {t('Clear cover', 'حذف کاور')}
                                </Button>
                            )}
                            <Button type="button" size="sm" variant="ghost" onClick={() => setShowEditAlbum(false)}>
                                {t('Cancel', 'انصراف')}
                            </Button>
                        </div>
                    </form>
                )}

                {confirmDeleteAlbum && activeAlbum && (
                    <div
                        data-gallery-album-delete-confirm
                        className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-destructive/40 bg-destructive/10 p-3 text-sm"
                    >
                        <p className="text-danger-text">
                            {t(
                                `Delete album "${activeAlbum.name}"? Your original photos and videos will stay in your library.`,
                                `آلبوم «${activeAlbum.name}» حذف شود؟ عکس‌ها و ویدیوهای اصلی در کتابخانه باقی می‌مانند.`,
                            )}
                        </p>
                        <div className="flex items-center gap-1.5">
                            <Button
                                type="button"
                                size="sm"
                                variant="destructive"
                                data-gallery-album-delete-confirm-btn
                                disabled={busy}
                                onClick={() => void handleDeleteAlbum()}
                            >
                                {t('Confirm delete', 'تأیید حذف')}
                            </Button>
                            <Button
                                type="button"
                                size="sm"
                                variant="outline"
                                onClick={() => setConfirmDeleteAlbum(false)}
                            >
                                {t('Cancel', 'انصراف')}
                            </Button>
                        </div>
                    </div>
                )}

                <div className="flex flex-wrap items-center gap-2 rounded-xl border border-border/75 bg-card p-2 shadow-2xs">
                    <div className="relative min-w-[12rem] flex-1">
                        <Search
                            aria-hidden="true"
                            className="pointer-events-none absolute start-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted-foreground"
                        />
                        <Input
                            type="search"
                            className="h-8 bg-muted/35 ps-8 text-xs"
                            aria-label={t('Search gallery', 'جست‌وجو در گالری')}
                            placeholder={
                                albumsView
                                    ? t('Filter albums…', 'فیلتر آلبوم‌ها…')
                                    : t('Filter by filename or camera…', 'فیلتر بر اساس نام فایل یا دوربین…')
                            }
                            value={search}
                            onChange={(e) => setSearch(e.target.value)}
                        />
                    </div>
                    {!offlineOnly && !albumsView && availableMonths.length > 0 && (
                        <div className="w-36 shrink-0">
                            <AppSelect
                                data-gallery-month-filter
                                aria-label={t('Filter by month', 'فیلتر بر اساس ماه')}
                                size="sm"
                                className="h-8 text-xs"
                                value={monthFilter}
                                onValueChange={setMonthFilter}
                                options={[
                                    { value: '', label: t('All dates', 'همه تاریخ‌ها') },
                                    ...availableMonths.map((m) => ({ value: m, label: m })),
                                ]}
                            />
                        </div>
                    )}
                    {!albumsView && (
                        <SegmentedControl
                            aria-label={t('Grid density', 'تراکم شبکه')}
                            value={density}
                            onValueChange={(next) => {
                                if (next === 'cozy' || next === 'compact') handleDensityChange(next);
                            }}
                            className="hidden sm:inline-flex"
                        >
                            <SegmentedControlItem
                                value="cozy"
                                aria-label={t('Comfortable grid', 'نمای باز')}
                                className="px-2 py-0.5"
                            >
                                <LayoutGrid className="size-3.5" aria-hidden="true" />
                            </SegmentedControlItem>
                            <SegmentedControlItem
                                value="compact"
                                aria-label={t('Compact grid', 'نمای فشرده')}
                                className="px-2 py-0.5"
                            >
                                <Grid3x3 className="size-3.5" aria-hidden="true" />
                            </SegmentedControlItem>
                        </SegmentedControl>
                    )}
                    <Badge variant="secondary" className="tabular-nums">
                        {displayTotal}
                    </Badge>
                </div>

                {!offlineOnly && !albumsView && selectedIds.size > 0 && (
                    <div
                        data-gallery-selection-bar
                        className="flex flex-wrap items-center gap-2 rounded-xl border border-primary/40 bg-primary/5 px-3 py-2 text-xs"
                    >
                        <span className="font-medium tabular-nums">
                            {t(`${selectedIds.size} selected`, `${selectedIds.size} مورد انتخاب‌شده`)}
                        </span>
                        {albums.length > 0 ? (
                            <>
                                <div className="w-44 max-w-full shrink-0">
                                    <AppSelect
                                        data-gallery-target-album
                                        aria-label={t('Target album', 'آلبوم مقصد')}
                                        size="sm"
                                        className="h-8 text-xs"
                                        value={targetAlbumId}
                                        onValueChange={setTargetAlbumId}
                                        options={albums.map((album) => ({
                                            value: album.id,
                                            label: album.name,
                                        }))}
                                    />
                                </div>
                                <Button
                                    type="button"
                                    size="sm"
                                    data-gallery-add-to-album-btn
                                    disabled={busy || !targetAlbumId}
                                    onClick={() => void handleAddItemsToAlbum(targetAlbumId, [...selectedIds])}
                                >
                                    <FolderPlus className="size-3.5" aria-hidden="true" />
                                    {t('Add to album', 'افزودن به آلبوم')}
                                </Button>
                            </>
                        ) : (
                            <Button
                                type="button"
                                size="sm"
                                variant="outline"
                                onClick={() => router.visit('/gallery?view=albums')}
                            >
                                <FolderPlus className="size-3.5" aria-hidden="true" />
                                {t('Create an album first', 'ابتدا آلبوم بسازید')}
                            </Button>
                        )}
                        <Button type="button" size="sm" variant="ghost" onClick={() => setSelectedIds(new Set())}>
                            {t('Clear', 'پاک کردن')}
                        </Button>
                    </div>
                )}

                {error && (
                    <p
                        role="alert"
                        className="rounded-md border border-destructive/40 bg-destructive/10 p-3 text-sm text-danger-text"
                    >
                        {error}
                    </p>
                )}

                {albumsView ? (
                    <section aria-label={t('Gallery albums', 'آلبوم‌های گالری')}>
                        {loading && filteredAlbums.length === 0 ? (
                            <p role="status" className="text-sm text-muted-foreground">
                                {t('Loading albums…', 'در حال بارگذاری آلبوم‌ها…')}
                            </p>
                        ) : filteredAlbums.length === 0 ? (
                            <div className="rounded-xl border border-border/75 bg-card p-6 text-center text-sm text-muted-foreground shadow-xs">
                                <IconBadge icon={Folder} tone="amber" size="lg" className="mx-auto mb-2.5" />
                                <p>
                                    {t(
                                        'No albums yet. Create one to group your photos and videos.',
                                        'هنوز آلبومی ساخته نشده است. برای مرتب‌سازی رسانه‌ها یک آلبوم بسازید.',
                                    )}
                                </p>
                            </div>
                        ) : (
                            <div className="grid grid-cols-2 gap-3 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5">
                                {filteredAlbums.map((album) => (
                                    <button
                                        key={album.id}
                                        type="button"
                                        data-gallery-album-card={album.id}
                                        onClick={() => router.visit(`/gallery?album=${album.id}`)}
                                        className="group overflow-hidden rounded-2xl border border-border/75 bg-card text-start shadow-2xs hover:border-primary/40 hover:shadow-sm focus-visible:outline-2 focus-visible:outline-ring"
                                    >
                                        <div className="relative aspect-square w-full overflow-hidden bg-muted/40">
                                            {album.cover_preview_url ? (
                                                <>
                                                    <img
                                                        src={album.cover_preview_url}
                                                        alt={album.name}
                                                        loading="lazy"
                                                        className="h-full w-full object-cover transition-transform duration-300 group-hover:scale-[1.03]"
                                                    />
                                                    <div
                                                        aria-hidden="true"
                                                        className="pointer-events-none absolute inset-x-0 bottom-0 h-12 bg-gradient-to-t from-black/45 to-transparent"
                                                    />
                                                </>
                                            ) : (
                                                <div className="flex h-full w-full items-center justify-center text-muted-foreground">
                                                    <IconBadge icon={Folder} tone="amber" size="lg" />
                                                </div>
                                            )}
                                            <Badge
                                                variant="secondary"
                                                className="absolute bottom-2 end-2 bg-background/90 text-[10px] tabular-nums shadow-xs"
                                            >
                                                {album.item_count}
                                            </Badge>
                                        </div>
                                        <div className="space-y-0.5 px-3 py-2.5">
                                            <p className="truncate text-xs font-semibold">{album.name}</p>
                                            {album.description && (
                                                <p className="truncate text-[11px] text-muted-foreground">
                                                    {album.description}
                                                </p>
                                            )}
                                        </div>
                                    </button>
                                ))}
                            </div>
                        )}
                    </section>
                ) : (
                    <section aria-label={t('Gallery items', 'آیتم‌های گالری')} className="space-y-4">
                        {loading && displayItems.length === 0 ? (
                            <p role="status" className="text-sm text-muted-foreground">
                                {t('Loading media…', 'در حال بارگذاری رسانه‌ها…')}
                            </p>
                        ) : displayItems.length === 0 ? (
                            <div className="rounded-xl border border-border/75 bg-card p-6 text-center text-sm text-muted-foreground shadow-xs">
                                <IconBadge
                                    icon={offlineOnly ? HardDriveDownload : Images}
                                    tone="emerald"
                                    size="lg"
                                    className="mx-auto mb-2.5"
                                />
                                <p>
                                    {offlineOnly
                                        ? t(
                                              'No photos or videos saved offline yet.',
                                              'هنوز عکس یا ویدیویی برای مشاهده آفلاین ذخیره نشده است.',
                                          )
                                        : activeAlbumId
                                          ? t(
                                                'This album has no items yet. Select photos or videos from All media to add them.',
                                                'این آلبوم هنوز خالی است. از بخش همه رسانه‌ها فایل‌ها را انتخاب و اضافه کنید.',
                                            )
                                          : t(
                                                'No photos or videos match this filter yet.',
                                                'هنوز تصویر یا ویدیویی با این فیلتر یافت نشد.',
                                            )}
                                </p>
                            </div>
                        ) : (
                            timelineGroups.map((group) => (
                                <div key={group.key} className="space-y-2.5">
                                    {group.key !== 'flat' && (
                                        <div className="flex items-center gap-2 border-b border-border/50 pb-1.5">
                                            <h2
                                                data-gallery-date-group={group.key}
                                                className="text-xs font-semibold text-foreground/85"
                                            >
                                                {formatGalleryDayHeading(group.key, locale)}
                                            </h2>
                                            <Badge
                                                variant="secondary"
                                                className="h-4.5 px-1.5 text-[10px] font-medium tabular-nums"
                                            >
                                                {group.items.length}
                                            </Badge>
                                        </div>
                                    )}
                                    <div
                                        className={
                                            density === 'compact'
                                                ? 'grid grid-cols-3 gap-2 sm:grid-cols-4 md:grid-cols-6 lg:grid-cols-8'
                                                : 'grid grid-cols-2 gap-3 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5'
                                        }
                                    >
                                        {group.items.map(renderMediaCard)}
                                    </div>
                                </div>
                            ))
                        )}
                        {!offlineOnly && !albumsView && (total > 25 || page > 1 || hasMore) && (
                            <div className="overflow-hidden rounded-xl border border-border/75 bg-card shadow-2xs">
                                <PaginationBar
                                    collapsible
                                    total={total}
                                    page={page}
                                    perPage={perPage}
                                    loadedCount={items.length}
                                    loadedToPage={loadedToPage}
                                    hasMore={hasMore}
                                    loadingMore={loadingMore}
                                    autoLoadPaused={autoLoadPaused}
                                    disabled={loading || busy}
                                    locale={locale}
                                    onLoadMore={() => void loadMoreGallery()}
                                    onPageChange={(next) => {
                                        setPage(next);
                                        window.scrollTo({ top: 0, behavior: 'smooth' });
                                    }}
                                    onPerPageChange={handlePerPageChange}
                                />
                            </div>
                        )}
                    </section>
                )}
            </div>

            {viewerItem && (
                <div
                    ref={viewerRef}
                    role="dialog"
                    aria-modal="true"
                    aria-labelledby="gallery-viewer-heading"
                    className="fixed inset-0 z-50 flex flex-col bg-zinc-950/95 p-3 text-zinc-100 sm:p-5"
                >
                    <span className="sr-only" aria-live="polite">
                        {(viewerIndex ?? 0) + 1} / {displayItems.length}: {viewerItem.name}
                    </span>
                    <div className="flex flex-wrap items-center justify-between gap-2 rounded-2xl border border-white/10 bg-black/45 px-3 py-2 backdrop-blur-md">
                        <div className="flex min-w-0 flex-1 items-center gap-2">
                            <h2 id="gallery-viewer-heading" className="min-w-0 truncate text-sm font-semibold">
                                {viewerItem.name}
                            </h2>
                            <Badge
                                variant="outline"
                                className="shrink-0 border-white/20 bg-white/10 text-[10px] font-mono tabular-nums text-zinc-100"
                            >
                                {(viewerIndex ?? 0) + 1} / {displayItems.length}
                            </Badge>
                            {viewerOfflineRecord && (
                                <Badge
                                    data-gallery-viewer-offline-badge="true"
                                    variant="secondary"
                                    className="shrink-0 gap-1 border-emerald-400/35 bg-emerald-500/20 text-emerald-200"
                                >
                                    <HardDriveDownload className="size-3" aria-hidden="true" />
                                    {t('Offline', 'آفلاین')}
                                </Badge>
                            )}
                        </div>
                        <div className="flex flex-wrap items-center gap-1.5">
                            <Button
                                type="button"
                                size="icon"
                                variant="ghost"
                                className="size-8 text-zinc-100 hover:bg-white/15 hover:text-white"
                                aria-label={t('Previous item', 'مورد قبلی')}
                                disabled={viewerIndex === 0}
                                onClick={() => setViewerIndex((i) => (i === null ? null : Math.max(0, i - 1)))}
                            >
                                <ChevronLeft className="size-4 rtl:rotate-180" aria-hidden="true" />
                            </Button>
                            <Button
                                type="button"
                                size="icon"
                                variant="ghost"
                                className="size-8 text-zinc-100 hover:bg-white/15 hover:text-white"
                                aria-label={t('Next item', 'مورد بعدی')}
                                disabled={viewerIndex === displayItems.length - 1}
                                onClick={() =>
                                    setViewerIndex((i) =>
                                        i === null ? null : Math.min(displayItems.length - 1, i + 1),
                                    )
                                }
                            >
                                <ChevronRight className="size-4 rtl:rotate-180" aria-hidden="true" />
                            </Button>
                            {!viewerItem.mime_type.startsWith('video/') && (
                                <Button
                                    type="button"
                                    size="icon"
                                    variant="ghost"
                                    className="size-8 text-zinc-100 hover:bg-white/15 hover:text-white"
                                    aria-label={viewerZoomed ? t('Zoom out', 'کوچک‌نمایی') : t('Zoom in', 'بزرگ‌نمایی')}
                                    aria-pressed={viewerZoomed}
                                    onClick={() => setViewerZoomed((z) => !z)}
                                >
                                    {viewerZoomed ? (
                                        <ZoomOut className="size-4" aria-hidden="true" />
                                    ) : (
                                        <ZoomIn className="size-4" aria-hidden="true" />
                                    )}
                                </Button>
                            )}
                            {!offlineOnly && (
                                <Button
                                    type="button"
                                    size="icon"
                                    variant="ghost"
                                    className="size-8 text-zinc-100 hover:bg-white/15 hover:text-white"
                                    disabled={busy}
                                    aria-label={
                                        viewerItem.favorite
                                            ? t(`Unfavorite ${viewerItem.name}`, `حذف ${viewerItem.name} از علاقه‌مندی‌ها`)
                                            : t(
                                                  `Favorite ${viewerItem.name}`,
                                                  `افزودن ${viewerItem.name} به علاقه‌مندی‌ها`,
                                              )
                                    }
                                    aria-pressed={viewerItem.favorite}
                                    onClick={() => void handleToggleFavorite(viewerItem)}
                                >
                                    <Heart
                                        className={`size-4 ${viewerItem.favorite ? 'fill-rose-500 text-rose-400' : ''}`}
                                        aria-hidden="true"
                                    />
                                </Button>
                            )}
                            {offlineSupported && galleryOwner && (viewerOfflineRecord || viewerItem.sha256) && (
                                <Button
                                    type="button"
                                    size="icon"
                                    variant="ghost"
                                    className="size-8 text-zinc-100 hover:bg-white/15 hover:text-white"
                                    data-gallery-viewer-offline
                                    disabled={offlineBusyId === viewerItem.id}
                                    aria-label={
                                        viewerOfflineRecord
                                            ? t('Remove offline copy', 'حذف از آفلاین')
                                            : t('Save offline', 'ذخیره برای آفلاین')
                                    }
                                    aria-pressed={Boolean(viewerOfflineRecord)}
                                    onClick={() => void handleToggleOffline(viewerItem)}
                                >
                                    {offlineBusyId === viewerItem.id ? (
                                        <Spinner className="size-4 text-emerald-300" aria-hidden="true" />
                                    ) : (
                                        <HardDriveDownload
                                            className={`size-4 ${viewerOfflineRecord ? 'text-emerald-400' : ''}`}
                                            aria-hidden="true"
                                        />
                                    )}
                                </Button>
                            )}
                            <Button
                                type="button"
                                size="icon"
                                variant="ghost"
                                className="size-8 text-zinc-100 hover:bg-white/15 hover:text-white"
                                aria-label={t('Toggle metadata', 'نمایش مشخصات')}
                                aria-pressed={showMetadata}
                                onClick={() => setShowMetadata((v) => !v)}
                            >
                                <Info className="size-4" aria-hidden="true" />
                            </Button>
                            <a
                                href={viewerOfflineUrl ?? viewerItem.download_url}
                                download={viewerOfflineUrl ? viewerItem.name : undefined}
                                className={buttonVariants({
                                    variant: 'ghost',
                                    size: 'icon',
                                    className: 'size-8 text-zinc-100 hover:bg-white/15 hover:text-white',
                                })}
                                aria-label={t('Download original', 'دانلود فایل اصلی')}
                            >
                                <Download className="size-4" aria-hidden="true" />
                            </a>
                            <Button
                                type="button"
                                size="icon"
                                variant="ghost"
                                className="size-8 text-zinc-100 hover:bg-white/15 hover:text-white"
                                data-gallery-close
                                aria-label={t('Close viewer', 'بستن نمایشگر')}
                                onClick={() => setViewerIndex(null)}
                            >
                                <X className="size-4" aria-hidden="true" />
                            </Button>
                        </div>
                    </div>
                    <div className="relative flex min-h-0 flex-1 items-center justify-center overflow-auto py-4">
                        {displayItems.length > 1 && (
                            <Button
                                type="button"
                                size="icon"
                                variant="ghost"
                                aria-label={t('Previous item', 'مورد قبلی')}
                                disabled={viewerIndex === 0}
                                onClick={() => setViewerIndex((i) => (i === null ? null : Math.max(0, i - 1)))}
                                className="absolute start-2 top-1/2 z-10 hidden size-10 -translate-y-1/2 rounded-full border border-white/15 bg-black/50 text-white hover:bg-black/75 sm:flex"
                            >
                                <ChevronLeft className="size-5 rtl:rotate-180" aria-hidden="true" />
                            </Button>
                        )}
                        {viewerOfflineLoading ? (
                            <div className="flex items-center gap-2 text-sm text-zinc-300">
                                <Spinner className="size-4 text-emerald-300" aria-hidden="true" />
                                {t('Opening verified offline copy…', 'در حال باز کردن نسخه تأییدشدهٔ آفلاین…')}
                            </div>
                        ) : viewerItem.mime_type.startsWith('video/') ? (
                            <video
                                key={viewerItem.id}
                                src={viewerOfflineUrl ?? viewerItem.preview_url}
                                controls
                                className="max-h-full max-w-full rounded-xl border border-white/10 shadow-2xl"
                            />
                        ) : (
                            <img
                                key={viewerItem.id}
                                src={viewerOfflineUrl ?? viewerItem.preview_url}
                                alt={viewerItem.name}
                                onClick={() => setViewerZoomed((z) => !z)}
                                className={`rounded-xl border border-white/10 object-contain shadow-2xl transition-transform duration-200 ${
                                    viewerZoomed
                                        ? 'max-h-none max-w-none cursor-zoom-out scale-150 sm:scale-200'
                                        : 'max-h-full max-w-full cursor-zoom-in'
                                }`}
                            />
                        )}
                        {displayItems.length > 1 && (
                            <Button
                                type="button"
                                size="icon"
                                variant="ghost"
                                aria-label={t('Next item', 'مورد بعدی')}
                                disabled={viewerIndex === displayItems.length - 1}
                                onClick={() =>
                                    setViewerIndex((i) =>
                                        i === null ? null : Math.min(displayItems.length - 1, i + 1),
                                    )
                                }
                                className="absolute end-2 top-1/2 z-10 hidden size-10 -translate-y-1/2 rounded-full border border-white/15 bg-black/50 text-white hover:bg-black/75 sm:flex"
                            >
                                <ChevronRight className="size-5 rtl:rotate-180" aria-hidden="true" />
                            </Button>
                        )}
                    </div>
                    {showMetadata && (
                        <div
                            data-gallery-metadata-panel
                            className="space-y-3 rounded-2xl border border-border/80 bg-card p-3.5 text-xs text-foreground shadow-xl"
                        >
                            <dl className="grid gap-2 sm:grid-cols-4">
                                <div>
                                    <dt className="text-muted-foreground">{t('File ID', 'شناسه فایل')}</dt>
                                    <dd dir="ltr" className="font-mono">
                                        {viewerItem.id}
                                    </dd>
                                </div>
                                <div>
                                    <dt className="text-muted-foreground">{t('MIME type', 'نوع رسانه')}</dt>
                                    <dd dir="ltr" className="font-mono">
                                        {viewerItem.mime_type}
                                    </dd>
                                </div>
                                <div>
                                    <dt className="text-muted-foreground">{t('Size', 'حجم')}</dt>
                                    <dd dir="ltr" className="tabular-nums">
                                        {formatBytesString(viewerItem.size_bytes)}
                                    </dd>
                                </div>
                                <div>
                                    <dt className="text-muted-foreground">{t('Added', 'تاریخ افزودن')}</dt>
                                    <dd>{formatUnix(viewerItem.created_at_unix, locale)}</dd>
                                </div>
                                {viewerExif?.taken_at_unix && (
                                    <div>
                                        <dt className="text-muted-foreground">{t('Captured', 'زمان ثبت')}</dt>
                                        <dd>{formatUnix(viewerExif.taken_at_unix, locale)}</dd>
                                    </div>
                                )}
                                {viewerDims && (
                                    <div>
                                        <dt className="text-muted-foreground">{t('Dimensions', 'ابعاد')}</dt>
                                        <dd dir="ltr" className="tabular-nums">
                                            {viewerDims}
                                        </dd>
                                    </div>
                                )}
                                {viewerCamera && (
                                    <div>
                                        <dt className="text-muted-foreground">{t('Camera', 'دوربین')}</dt>
                                        <dd dir="ltr">{viewerCamera}</dd>
                                    </div>
                                )}
                                {viewerExif?.lens_model && (
                                    <div>
                                        <dt className="text-muted-foreground">{t('Lens', 'لنز')}</dt>
                                        <dd dir="ltr">{viewerExif.lens_model}</dd>
                                    </div>
                                )}
                                {viewerExposure && (
                                    <div>
                                        <dt className="text-muted-foreground">{t('Exposure', 'نوردهی')}</dt>
                                        <dd dir="ltr" className="tabular-nums">
                                            {viewerExposure}
                                        </dd>
                                    </div>
                                )}
                                {viewerCoords && (
                                    <div>
                                        <dt className="text-muted-foreground">{t('Location', 'موقعیت')}</dt>
                                        <dd dir="ltr" className="font-mono tabular-nums">
                                            {viewerCoords}
                                        </dd>
                                    </div>
                                )}
                            </dl>

                            {!offlineOnly && (
                                <div className="flex flex-wrap items-center gap-2 border-t pt-2.5">
                                    {!viewerExif && viewerItem.mime_type.startsWith('image/') && (
                                        <Button
                                            type="button"
                                            size="sm"
                                            variant="outline"
                                            data-gallery-extract-exif
                                            disabled={exifBusyId === viewerItem.id}
                                            onClick={() => void handleExtractExif(viewerItem)}
                                        >
                                            {exifBusyId === viewerItem.id ? (
                                                <Spinner className="size-3.5 text-primary" aria-hidden="true" />
                                            ) : (
                                                <ScanSearch className="size-3.5" aria-hidden="true" />
                                            )}
                                            {t('Read EXIF', 'استخراج EXIF')}
                                        </Button>
                                    )}
                                    {(viewerItem.album_ids ?? []).map((aid) => {
                                        const album = albumById.get(aid);
                                        if (!album) return null;
                                        return (
                                            <Badge key={aid} variant="secondary" className="gap-1">
                                                <Folder className="size-3" aria-hidden="true" />
                                                {album.name}
                                                <button
                                                    type="button"
                                                    aria-label={t(`Remove from ${album.name}`, `حذف از ${album.name}`)}
                                                    onClick={() => void handleRemoveItemFromAlbum(aid, viewerItem.id)}
                                                    className="ms-0.5 rounded-full hover:text-destructive"
                                                >
                                                    <X className="size-2.5" aria-hidden="true" />
                                                </button>
                                            </Badge>
                                        );
                                    })}
                                    {albums.length > 0 && (
                                        <div className="flex items-center gap-1.5">
                                            <div className="w-40 max-w-full shrink-0">
                                                <AppSelect
                                                    aria-label={t('Add to album', 'افزودن به آلبوم')}
                                                    size="sm"
                                                    className="h-7 text-xs"
                                                    value={viewerAddAlbumId}
                                                    onValueChange={setViewerAddAlbumId}
                                                    options={albums.map((album) => ({
                                                        value: album.id,
                                                        label: album.name,
                                                    }))}
                                                />
                                            </div>
                                            <Button
                                                type="button"
                                                size="sm"
                                                variant="outline"
                                                className="h-7 px-2 text-xs"
                                                disabled={busy || !viewerAddAlbumId}
                                                onClick={() =>
                                                    void handleAddItemsToAlbum(viewerAddAlbumId, [viewerItem.id])
                                                }
                                            >
                                                <FolderPlus className="size-3" aria-hidden="true" />
                                                {t('Add', 'افزودن')}
                                            </Button>
                                        </div>
                                    )}
                                    {exifNotice && (
                                        <p role="status" className="w-full text-muted-foreground">
                                            {exifNotice}
                                        </p>
                                    )}
                                </div>
                            )}
                        </div>
                    )}
                </div>
            )}
        </main>
    );
}
