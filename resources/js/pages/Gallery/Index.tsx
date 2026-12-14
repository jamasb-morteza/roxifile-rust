import { Head, router, usePage } from '@inertiajs/react';
import {
    ChevronLeft,
    ChevronRight,
    Download,
    Heart,
    Image as ImageIcon,
    Images,
    Info,
    RefreshCw,
    Video,
    X,
} from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { FOCUSABLE_SELECTOR, nextTrappedFocusIndex } from '@/lib/a11y';
import { useAccountText } from '@/components/account/AccountFields';
import { Badge } from '@/components/ui/badge';
import { Button, buttonVariants } from '@/components/ui/button';
import { IconBadge } from '@/components/ui/icon-badge';
import { Input } from '@/components/ui/input';
import { useNavigationGuard } from '@/layouts/navigation-guard';
import { errorLabel, json, mutate } from '@/lib/catalog-ui';
import { storageSize } from '@/lib/storage-usage';
import { useLocale } from '@/lib/ui-preferences';

export type GalleryItemSummary = {
    id: string;
    name: string;
    mime_type: string;
    size_bytes: string;
    favorite: boolean;
    created_at_unix: string;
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
    const { url } = usePage();
    const queryParams = new URLSearchParams(url.split('?')[1]);
    const kindParam = queryParams.get('kind');
    const kind: 'image' | 'video' | null = kindParam === 'image' || kindParam === 'video' ? kindParam : null;
    const favoriteOnly = queryParams.get('favorite') === '1' || queryParams.get('favorite') === 'true';

    const [items, setItems] = useState<GalleryItemSummary[]>([]);
    const [total, setTotal] = useState(0);
    const [loading, setLoading] = useState(true);
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState<string | null>(null);
    const [search, setSearch] = useState('');
    const [viewerIndex, setViewerIndex] = useState<number | null>(null);
    const [showMetadata, setShowMetadata] = useState(false);
    const viewerRef = useRef<HTMLDivElement>(null);

    useNavigationGuard(busy);

    const loadGallery = useCallback(async () => {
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
    }, [favoriteOnly, kind, locale, search]);

    useEffect(() => {
        void loadGallery();
    }, [loadGallery]);

    const viewerItem =
        viewerIndex !== null && viewerIndex >= 0 && viewerIndex < items.length ? items[viewerIndex] : null;
    const isViewerOpen = viewerIndex !== null;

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
                    i === null ? null : Math.max(0, Math.min(items.length - 1, i + (locale === 'fa' ? -1 : 1))),
                );
            } else if (event.key === 'ArrowLeft') {
                event.preventDefault();
                setViewerIndex((i) =>
                    i === null ? null : Math.max(0, Math.min(items.length - 1, i + (locale === 'fa' ? 1 : -1))),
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
    }, [isViewerOpen, items.length, locale]);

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

    const heading = favoriteOnly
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
                        variant={!kind && !favoriteOnly ? 'secondary' : 'outline'}
                        onClick={() => router.visit('/gallery')}
                    >
                        <Images className="size-3.5" aria-hidden="true" />
                        {t('All media', 'همه رسانه‌ها')}
                    </Button>
                    <Button
                        type="button"
                        size="sm"
                        variant={kind === 'image' && !favoriteOnly ? 'secondary' : 'outline'}
                        onClick={() => router.visit('/gallery?kind=image')}
                    >
                        <ImageIcon className="size-3.5" aria-hidden="true" />
                        {t('Photos', 'تصاویر')}
                    </Button>
                    <Button
                        type="button"
                        size="sm"
                        variant={kind === 'video' && !favoriteOnly ? 'secondary' : 'outline'}
                        onClick={() => router.visit('/gallery?kind=video')}
                    >
                        <Video className="size-3.5" aria-hidden="true" />
                        {t('Videos', 'ویدیوها')}
                    </Button>
                    <Button
                        type="button"
                        size="sm"
                        variant={favoriteOnly ? 'secondary' : 'outline'}
                        onClick={() => router.visit('/gallery?favorite=1')}
                    >
                        <Heart className="size-3.5" aria-hidden="true" />
                        {t('Favorites', 'علاقه‌مندی‌ها')}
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
                        {total}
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
                    {loading && items.length === 0 ? (
                        <p role="status" className="text-sm text-muted-foreground">
                            {t('Loading media…', 'در حال بارگذاری رسانه‌ها…')}
                        </p>
                    ) : items.length === 0 ? (
                        <div className="rounded-xl border border-border/75 bg-card p-6 text-center text-sm text-muted-foreground shadow-xs">
                            <IconBadge icon={Images} tone="emerald" size="lg" className="mx-auto mb-2.5" />
                            <p>
                                {t(
                                    'No photos or videos match this filter yet.',
                                    'هنوز تصویر یا ویدیویی با این فیلتر یافت نشد.',
                                )}
                            </p>
                        </div>
                    ) : (
                        <div className="grid grid-cols-2 gap-3 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-6">
                            {items.map((item, idx) => {
                                const isVideo = item.mime_type.startsWith('video/');
                                return (
                                    <article
                                        key={item.id}
                                        data-gallery-item={item.id}
                                        className="group relative overflow-hidden rounded-xl border border-border/75 bg-card shadow-xs transition-all hover:border-primary/40 hover:shadow-sm"
                                    >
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
                                            ) : (
                                                <img
                                                    src={item.preview_url}
                                                    alt={item.name}
                                                    loading="lazy"
                                                    className="h-full w-full object-cover"
                                                />
                                            )}
                                        </button>
                                        <div className="flex items-center justify-between gap-1 px-2 py-1.5">
                                            <span className="min-w-0 truncate text-xs font-medium">{item.name}</span>
                                            <Button
                                                type="button"
                                                size="icon"
                                                variant="ghost"
                                                className="size-7 shrink-0"
                                                disabled={busy}
                                                aria-label={
                                                    item.favorite
                                                        ? t(`Unfavorite ${item.name}`, `حذف ${item.name} از علاقه‌مندی‌ها`)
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
                        {(viewerIndex ?? 0) + 1} / {items.length}: {viewerItem.name}
                    </span>
                    <div className="flex flex-wrap items-center justify-between gap-2 border-b pb-2.5">
                        <h2 id="gallery-viewer-heading" className="min-w-0 flex-1 truncate text-sm font-semibold">
                            {viewerItem.name}
                        </h2>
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
                                disabled={viewerIndex === items.length - 1}
                                onClick={() =>
                                    setViewerIndex((i) => (i === null ? null : Math.min(items.length - 1, i + 1)))
                                }
                            >
                                <ChevronRight className="size-4 rtl:rotate-180" aria-hidden="true" />
                            </Button>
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
                                href={viewerItem.download_url}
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
                        {viewerItem.mime_type.startsWith('video/') ? (
                            <video
                                key={viewerItem.id}
                                src={viewerItem.preview_url}
                                controls
                                className="max-h-full max-w-full rounded-md border"
                            />
                        ) : (
                            <img
                                key={viewerItem.id}
                                src={viewerItem.preview_url}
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
