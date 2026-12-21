import { Head, router, usePage } from '@inertiajs/react';
import {
    ChevronLeft,
    ChevronRight,
    Download,
    HardDriveDownload,
    Heart,
    Image as ImageIcon,
    Images,
    Info,
    RefreshCw,
    Trash2,
    Video,
    X,
} from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { toast } from '@ui-sdk/react/toast';
import { FOCUSABLE_SELECTOR, nextTrappedFocusIndex } from '@/lib/a11y';
import { useAccountText } from '@/components/account/AccountFields';
import { Badge } from '@/components/ui/badge';
import { Button, buttonVariants } from '@/components/ui/button';
import { IconBadge } from '@/components/ui/icon-badge';
import { Input } from '@/components/ui/input';
import { Spinner } from '@/components/ui/spinner';
import { useNavigationGuard } from '@/layouts/navigation-guard';
import { errorLabel, json, mutate } from '@/lib/catalog-ui';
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

export type GalleryItemSummary = {
    id: string;
    name: string;
    mime_type: string;
    size_bytes: string;
    favorite: boolean;
    created_at_unix: string;
    current_version?: number;
    sha256?: string;
    preview_url: string;
    download_url: string;
};

export type GalleryListResponse = {
    data: GalleryItemSummary[];
    total: number;
    page: number;
    per_page: number;
    has_more: boolean;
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

    const [items, setItems] = useState<GalleryItemSummary[]>([]);
    const [total, setTotal] = useState(0);
    const [loading, setLoading] = useState(true);
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState<string | null>(null);
    const [search, setSearch] = useState('');
    const [viewerIndex, setViewerIndex] = useState<number | null>(null);
    const [showMetadata, setShowMetadata] = useState(false);
    const [offlineRecords, setOfflineRecords] = useState<Map<string, OfflineFileView>>(() => new Map());
    const [offlineBusyId, setOfflineBusyId] = useState<string | null>(null);
    const [offlineThumbUrls, setOfflineThumbUrls] = useState<Map<string, string>>(() => new Map());
    const [viewerOfflineUrl, setViewerOfflineUrl] = useState<string | null>(null);
    const [viewerOfflineLoading, setViewerOfflineLoading] = useState(false);
    const offlineThumbUrlsRef = useRef<Map<string, string>>(new Map());
    const viewerRef = useRef<HTMLDivElement>(null);

    useNavigationGuard(busy);

    useEffect(() => {
        if (pageObj.props.offline_owner) setGalleryOwner(pageObj.props.offline_owner);
        else if (pageObj.props.playbackOwner) setGalleryOwner(pageObj.props.playbackOwner);
    }, [pageObj.props.offline_owner, pageObj.props.playbackOwner]);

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

    const loadGallery = useCallback(async () => {
        if (offlineOnly) {
            setLoading(true);
            setError(null);
            await loadOfflineRecords();
            setLoading(false);
            return;
        }
        setLoading(true);
        setError(null);
        try {
            const params = new URLSearchParams();
            if (kind) params.set('kind', kind);
            if (favoriteOnly) params.set('favorite', 'true');
            if (search.trim()) params.set('q', search.trim());
            params.set('per_page', '48');
            const res = await json<GalleryListResponse>(`/media/gallery?${params.toString()}`);
            setItems(res.data);
            setTotal(res.total);
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setLoading(false);
        }
    }, [favoriteOnly, kind, loadOfflineRecords, locale, offlineOnly, search]);

    useEffect(() => {
        void loadGallery();
    }, [loadGallery]);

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
            }));
    }, [offlineRecords, search]);

    const displayItems = offlineOnly ? offlineItems : items;
    const displayTotal = offlineOnly ? offlineItems.length : total;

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

    const heading = offlineOnly
        ? t('Offline gallery', 'گالری آفلاین')
        : favoriteOnly
          ? t('Favorite media', 'رسانه‌های مورد علاقه')
          : kind === 'image'
            ? t('Photos', 'تصاویر')
            : kind === 'video'
              ? t('Videos', 'ویدیوها')
              : t('Gallery', 'گالری');

    return (
        <main lang={locale} dir={locale === 'fa' ? 'rtl' : 'ltr'} className="min-h-full">
            <Head title={heading} />
            <div className="workspace-frame workspace-page">
                <header className="workspace-heading">
                    <div className="min-w-0 space-y-1">
                        <h1 className="page-title">{heading}</h1>
                        <p className="text-sm text-muted-foreground">
                            {t(
                                'Photos and videos from your verified storage library.',
                                'تصاویر و ویدیوهای تأییدشده در فضای ذخیره‌سازی شما.',
                            )}
                        </p>
                    </div>
                    <Button
                        type="button"
                        size="sm"
                        variant="outline"
                        disabled={loading || busy}
                        onClick={() => void loadGallery()}
                    >
                        <RefreshCw className={`size-3.5 ${loading ? 'animate-spin' : ''}`} aria-hidden="true" />
                        {t('Refresh', 'تازه‌سازی')}
                    </Button>
                </header>

                <nav aria-label={t('Gallery views', 'بخش‌های گالری')} className="flex flex-wrap items-center gap-1.5">
                    <Button
                        type="button"
                        size="sm"
                        variant={!kind && !favoriteOnly && !offlineOnly ? 'secondary' : 'outline'}
                        onClick={() => router.visit('/gallery')}
                    >
                        <Images className="size-3.5" aria-hidden="true" />
                        {t('All media', 'همه رسانه‌ها')}
                    </Button>
                    <Button
                        type="button"
                        size="sm"
                        variant={kind === 'image' && !favoriteOnly && !offlineOnly ? 'secondary' : 'outline'}
                        onClick={() => router.visit('/gallery?kind=image')}
                    >
                        <ImageIcon className="size-3.5" aria-hidden="true" />
                        {t('Photos', 'تصاویر')}
                    </Button>
                    <Button
                        type="button"
                        size="sm"
                        variant={kind === 'video' && !favoriteOnly && !offlineOnly ? 'secondary' : 'outline'}
                        onClick={() => router.visit('/gallery?kind=video')}
                    >
                        <Video className="size-3.5" aria-hidden="true" />
                        {t('Videos', 'ویدیوها')}
                    </Button>
                    <Button
                        type="button"
                        size="sm"
                        variant={favoriteOnly && !offlineOnly ? 'secondary' : 'outline'}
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

                <div className="flex flex-wrap items-center gap-2">
                    <Input
                        type="search"
                        className="min-w-[12rem] flex-1"
                        aria-label={t('Search gallery', 'جست‌وجو در گالری')}
                        placeholder={t('Filter by filename…', 'فیلتر بر اساس نام فایل…')}
                        value={search}
                        onChange={(e) => setSearch(e.target.value)}
                    />
                    <Badge variant="secondary" className="tabular-nums">
                        {displayTotal}
                    </Badge>
                </div>

                {error && (
                    <p
                        role="alert"
                        className="rounded-md border border-destructive/40 bg-destructive/10 p-3 text-sm text-danger-text"
                    >
                        {error}
                    </p>
                )}

                <section aria-label={t('Gallery items', 'آیتم‌های گالری')}>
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
                                    : t(
                                          'No photos or videos match this filter yet.',
                                          'هنوز تصویر یا ویدیویی با این فیلتر یافت نشد.',
                                      )}
                            </p>
                        </div>
                    ) : (
                        <div className="grid grid-cols-2 gap-3 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-6">
                            {displayItems.map((item, idx) => {
                                const isVideo = item.mime_type.startsWith('video/');
                                const isSavedOffline = offlineRecords.has(item.id);
                                const isOfflineBusy = offlineBusyId === item.id;
                                const canSaveOffline =
                                    offlineSupported &&
                                    Boolean(galleryOwner) &&
                                    (isSavedOffline || Boolean(item.sha256));
                                const thumbSrc = offlineOnly
                                    ? (offlineThumbUrls.get(item.id) ?? null)
                                    : item.preview_url;
                                return (
                                    <article
                                        key={item.id}
                                        data-gallery-item={item.id}
                                        className="group relative overflow-hidden rounded-xl border border-border/75 bg-card shadow-xs transition-all hover:border-primary/40 hover:shadow-sm"
                                    >
                                        {isSavedOffline && (
                                            <span
                                                data-gallery-offline="true"
                                                aria-label={t('Available offline', 'در دسترس آفلاین')}
                                                className="pointer-events-none absolute start-1.5 top-1.5 z-10 inline-flex items-center gap-0.5 rounded-full bg-emerald-600/90 px-1.5 py-0.5 text-[10px] font-medium text-white shadow-xs"
                                            >
                                                <HardDriveDownload className="size-2.5" aria-hidden="true" />
                                            </span>
                                        )}
                                        <button
                                            type="button"
                                            className="block aspect-square w-full overflow-hidden bg-muted/40 text-start focus-visible:outline-2 focus-visible:outline-ring"
                                            aria-label={t(`Open ${item.name}`, `باز کردن ${item.name}`)}
                                            onClick={() => {
                                                setShowMetadata(false);
                                                setViewerIndex(idx);
                                            }}
                                        >
                                            {isVideo ? (
                                                <div className="flex h-full w-full flex-col items-center justify-center gap-2 p-2 text-muted-foreground">
                                                    <IconBadge icon={Video} tone="rose" size="lg" />
                                                    <span className="max-w-full truncate text-[11px]">{item.name}</span>
                                                </div>
                                            ) : thumbSrc ? (
                                                <img
                                                    src={thumbSrc}
                                                    alt={item.name}
                                                    loading="lazy"
                                                    className="h-full w-full object-cover"
                                                />
                                            ) : (
                                                <div className="flex h-full w-full items-center justify-center text-muted-foreground">
                                                    <Spinner className="size-4 text-primary" aria-hidden="true" />
                                                </div>
                                            )}
                                        </button>
                                        <div className="flex items-center justify-between gap-1 px-2 py-1.5">
                                            <span className="min-w-0 flex-1 truncate text-xs font-medium">
                                                {item.name}
                                            </span>
                                            {canSaveOffline && (
                                                <Button
                                                    type="button"
                                                    size="icon"
                                                    variant="ghost"
                                                    className="size-7 shrink-0"
                                                    data-gallery-offline-btn={item.id}
                                                    disabled={busy || isOfflineBusy}
                                                    aria-label={
                                                        isSavedOffline
                                                            ? t(
                                                                  `Remove ${item.name} from offline`,
                                                                  `حذف ${item.name} از آفلاین`,
                                                              )
                                                            : t(
                                                                  `Save ${item.name} offline`,
                                                                  `ذخیره ${item.name} برای آفلاین`,
                                                              )
                                                    }
                                                    aria-pressed={isSavedOffline}
                                                    onClick={() => void handleToggleOffline(item)}
                                                >
                                                    {isOfflineBusy ? (
                                                        <Spinner className="size-3.5 text-primary" aria-hidden="true" />
                                                    ) : isSavedOffline && offlineOnly ? (
                                                        <Trash2
                                                            className="size-3.5 text-muted-foreground"
                                                            aria-hidden="true"
                                                        />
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
                                                    className="size-7 shrink-0"
                                                    disabled={busy}
                                                    aria-label={
                                                        item.favorite
                                                            ? t(
                                                                  `Unfavorite ${item.name}`,
                                                                  `حذف ${item.name} از علاقه‌مندی‌ها`,
                                                              )
                                                            : t(
                                                                  `Favorite ${item.name}`,
                                                                  `افزودن ${item.name} به علاقه‌مندی‌ها`,
                                                              )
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
                            })}
                        </div>
                    )}
                </section>
            </div>

            {viewerItem && (
                <div
                    ref={viewerRef}
                    role="dialog"
                    aria-modal="true"
                    aria-labelledby="gallery-viewer-heading"
                    className="fixed inset-0 z-50 flex flex-col bg-background/95 p-3 sm:p-5"
                >
                    <span className="sr-only" aria-live="polite">
                        {(viewerIndex ?? 0) + 1} / {displayItems.length}: {viewerItem.name}
                    </span>
                    <div className="flex flex-wrap items-center justify-between gap-2 border-b pb-2.5">
                        <div className="flex min-w-0 flex-1 items-center gap-2">
                            <h2 id="gallery-viewer-heading" className="min-w-0 truncate text-sm font-semibold">
                                {viewerItem.name}
                            </h2>
                            {viewerOfflineRecord && (
                                <Badge
                                    data-gallery-viewer-offline-badge="true"
                                    variant="secondary"
                                    className="shrink-0 gap-1 border-emerald-500/25 bg-emerald-500/12 text-emerald-700 dark:text-emerald-300"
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
                                variant="outline"
                                aria-label={t('Previous item', 'مورد قبلی')}
                                disabled={viewerIndex === 0}
                                onClick={() => setViewerIndex((i) => (i === null ? null : Math.max(0, i - 1)))}
                            >
                                <ChevronLeft className="size-4 rtl:rotate-180" aria-hidden="true" />
                            </Button>
                            <Button
                                type="button"
                                size="icon"
                                variant="outline"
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
                            {offlineSupported && galleryOwner && (viewerOfflineRecord || viewerItem.sha256) && (
                                <Button
                                    type="button"
                                    size="icon"
                                    variant="outline"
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
                                        <Spinner className="size-4 text-primary" aria-hidden="true" />
                                    ) : (
                                        <HardDriveDownload
                                            className={`size-4 ${viewerOfflineRecord ? 'text-emerald-600 dark:text-emerald-400' : ''}`}
                                            aria-hidden="true"
                                        />
                                    )}
                                </Button>
                            )}
                            <Button
                                type="button"
                                size="icon"
                                variant="outline"
                                aria-label={t('Toggle metadata', 'نمایش مشخصات')}
                                aria-pressed={showMetadata}
                                onClick={() => setShowMetadata((v) => !v)}
                            >
                                <Info className="size-4" aria-hidden="true" />
                            </Button>
                            <a
                                href={viewerOfflineUrl ?? viewerItem.download_url}
                                download={viewerOfflineUrl ? viewerItem.name : undefined}
                                className={buttonVariants({ variant: 'outline', size: 'icon' })}
                                aria-label={t('Download original', 'دانلود فایل اصلی')}
                            >
                                <Download className="size-4" aria-hidden="true" />
                            </a>
                            <Button
                                type="button"
                                size="icon"
                                variant="outline"
                                data-gallery-close
                                aria-label={t('Close viewer', 'بستن نمایشگر')}
                                onClick={() => setViewerIndex(null)}
                            >
                                <X className="size-4" aria-hidden="true" />
                            </Button>
                        </div>
                    </div>
                    <div className="flex min-h-0 flex-1 items-center justify-center gap-4 overflow-auto py-4">
                        {viewerOfflineLoading ? (
                            <div className="flex items-center gap-2 text-sm text-muted-foreground">
                                <Spinner className="size-4 text-primary" aria-hidden="true" />
                                {t('Opening verified offline copy…', 'در حال باز کردن نسخه تأییدشدهٔ آفلاین…')}
                            </div>
                        ) : viewerItem.mime_type.startsWith('video/') ? (
                            <video
                                key={viewerItem.id}
                                src={viewerOfflineUrl ?? viewerItem.preview_url}
                                controls
                                className="max-h-full max-w-full rounded-md border"
                            />
                        ) : (
                            <img
                                key={viewerItem.id}
                                src={viewerOfflineUrl ?? viewerItem.preview_url}
                                alt={viewerItem.name}
                                className="max-h-full max-w-full rounded-md border object-contain"
                            />
                        )}
                    </div>
                    {showMetadata && (
                        <dl className="grid gap-2 rounded-md border bg-card p-3 text-xs sm:grid-cols-4">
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
                        </dl>
                    )}
                </div>
            )}
        </main>
    );
}
