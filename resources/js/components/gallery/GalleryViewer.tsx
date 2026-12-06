import { useEffect, useRef, useState } from 'react';
import { ChevronLeft, ChevronRight, Download, Heart, ImageOff, Info, Minus, Plus, X } from 'lucide-react';
import { Button, buttonVariants } from '../ui/button';
import { assetDay, dayLabel, adjacentAsset, type GalleryAsset } from './gallery-state';
import { parseByteCount } from '../../lib/byte-units';
import { storageSize } from '../../lib/storage-usage';
import { timeLabel } from '../music/player-state';

export default function GalleryViewer({
    assets,
    asset,
    onChange,
    onClose,
    favorite,
    onFavorite,
    locale,
    downloadHref,
}: {
    assets: readonly GalleryAsset[];
    asset: GalleryAsset;
    onChange: (id: string) => void;
    onClose: () => void;
    favorite: boolean;
    onFavorite: () => void;
    locale: 'en' | 'fa';
    downloadHref?: string;
}) {
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const dialog = useRef<HTMLDialogElement>(null);
    const closeButton = useRef<HTMLButtonElement>(null);
    const [info, setInfo] = useState(false);
    const previous = adjacentAsset(assets, asset.id, -1),
        next = adjacentAsset(assets, asset.id, 1);
    useEffect(() => {
        const el = dialog.current;
        if (!el) return;
        const prior = document.activeElement instanceof HTMLElement ? document.activeElement : null;
        el.showModal();
        closeButton.current?.focus();
        return () => {
            el.close();
            if (prior?.isConnected) prior.focus();
        };
    }, []);
    function move(step: 1 | -1) {
        const target = step === 1 ? next : previous;
        if (target) onChange(target.id);
    }
    const day = assetDay(asset);
    return (
        <dialog
            ref={dialog}
            data-gallery-viewer
            aria-labelledby="gallery-viewer-title"
            className="fixed inset-0 m-0 h-dvh max-h-none w-screen max-w-none overflow-hidden border-0 bg-background text-foreground backdrop:bg-black/70"
            onCancel={(e) => {
                e.preventDefault();
                onClose();
            }}
            onKeyDown={(e) => {
                if (
                    e.target instanceof HTMLVideoElement ||
                    e.target instanceof HTMLInputElement ||
                    e.altKey ||
                    e.ctrlKey ||
                    e.metaKey
                )
                    return;
                if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') {
                    e.preventDefault();
                    move((e.key === 'ArrowRight') !== (locale === 'fa') ? 1 : -1);
                }
            }}
        >
            <div className="flex h-full min-h-0 flex-col">
                <header className="flex shrink-0 flex-wrap items-center gap-1 border-b px-2 py-2 sm:gap-2 sm:px-4">
                    <Button
                        ref={closeButton}
                        variant="ghost"
                        size="icon"
                        aria-label={t('Close viewer', 'بستن نمایشگر')}
                        onClick={onClose}
                    >
                        <X />
                    </Button>
                    <div className="min-w-0 flex-1">
                        <h2 id="gallery-viewer-title" className="truncate text-sm font-medium">
                            {asset.name}
                        </h2>
                        <p className="text-xs text-muted-foreground">
                            <bdi dir="ltr">
                                {assets.findIndex((a) => a.id === asset.id) + 1} / {assets.length}
                            </bdi>
                        </p>
                    </div>
                    <Button
                        size="icon"
                        variant="ghost"
                        aria-label={t('Previous asset', 'رسانه قبلی')}
                        disabled={!previous}
                        onClick={() => move(-1)}
                    >
                        {locale === 'fa' ? <ChevronRight /> : <ChevronLeft />}
                    </Button>
                    <Button
                        size="icon"
                        variant="ghost"
                        aria-label={t('Next asset', 'رسانه بعدی')}
                        disabled={!next}
                        onClick={() => move(1)}
                    >
                        {locale === 'fa' ? <ChevronLeft /> : <ChevronRight />}
                    </Button>
                    <Button
                        size="icon"
                        variant="ghost"
                        aria-label={t('Favorite asset', 'رسانه محبوب')}
                        aria-pressed={favorite}
                        onClick={onFavorite}
                    >
                        <Heart className={favorite ? 'fill-current' : ''} />
                    </Button>
                    <Button
                        size="icon"
                        variant="ghost"
                        aria-label={t('Metadata', 'مشخصات رسانه')}
                        aria-expanded={info}
                        onClick={() => setInfo((v) => !v)}
                    >
                        <Info />
                    </Button>
                    {downloadHref && (
                        <a
                            href={downloadHref}
                            download={asset.name}
                            className={buttonVariants({ size: 'icon', variant: 'ghost' })}
                            aria-label={t('Download original', 'دانلود اصل فایل')}
                        >
                            <Download />
                        </a>
                    )}
                </header>
                <div className="flex min-h-0 flex-1 flex-col md:flex-row">
                    <MediaSurface key={asset.id + ':' + asset.source} asset={asset} locale={locale} />
                    {info && (
                        <aside
                            aria-label={t('Media details', 'جزئیات رسانه')}
                            className="max-h-[34dvh] w-full shrink-0 overflow-auto border-t bg-background p-4 md:max-h-none md:w-72 md:border-s md:border-t-0"
                        >
                            <div className="mb-3 flex items-center justify-between gap-2">
                                <h3 className="text-sm font-semibold">{t('Media details', 'جزئیات رسانه')}</h3>
                                <Button
                                    size="icon"
                                    variant="ghost"
                                    aria-label={t('Close details', 'بستن جزئیات')}
                                    onClick={() => setInfo(false)}
                                >
                                    <X />
                                </Button>
                            </div>
                            <dl className="space-y-3 text-sm">
                                <div>
                                    <dt className="text-xs text-muted-foreground">{t('File name', 'نام فایل')}</dt>
                                    <dd className="wrap-anywhere">{asset.name}</dd>
                                </div>
                                <div>
                                    <dt className="text-xs text-muted-foreground">
                                        {day.source === 'capture'
                                            ? t('Capture date', 'تاریخ ثبت تصویر')
                                            : day.source === 'added'
                                              ? t('Added date (capture unknown)', 'تاریخ افزودن (زمان ثبت نامشخص)')
                                              : t('Date', 'تاریخ')}
                                    </dt>
                                    <dd>{dayLabel(day.date, locale)}</dd>
                                </div>
                                <div>
                                    <dt className="text-xs text-muted-foreground">{t('Format', 'فرمت')}</dt>
                                    <dd>
                                        <bdi>{asset.mime}</bdi>
                                    </dd>
                                </div>
                                <div>
                                    <dt className="text-xs text-muted-foreground">{t('Size', 'حجم')}</dt>
                                    <dd>
                                        <bdi title={asset.sizeBytes + ' B'}>
                                            {storageSize(parseByteCount(asset.sizeBytes))}
                                        </bdi>
                                    </dd>
                                </div>
                                {asset.width && asset.height ? (
                                    <div>
                                        <dt className="text-xs text-muted-foreground">{t('Dimensions', 'ابعاد')}</dt>
                                        <dd>
                                            <bdi>
                                                {asset.width} × {asset.height}
                                            </bdi>
                                        </dd>
                                    </div>
                                ) : null}
                                {asset.kind === 'video' && asset.duration !== undefined && (
                                    <div>
                                        <dt className="text-xs text-muted-foreground">{t('Duration', 'مدت')}</dt>
                                        <dd>
                                            <bdi>{timeLabel(asset.duration)}</bdi>
                                        </dd>
                                    </div>
                                )}
                            </dl>
                        </aside>
                    )}
                </div>
            </div>
        </dialog>
    );
}
function MediaSurface({ asset, locale }: { asset: GalleryAsset; locale: 'en' | 'fa' }) {
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const [zoom, setZoom] = useState(1);
    const [error, setError] = useState(false);
    const [revision, setRevision] = useState(0);
    const [ready, setReady] = useState(false);
    const video = useRef<HTMLVideoElement>(null);
    useEffect(() => {
        const element = video.current;
        return () => {
            if (element) {
                element.pause();
                element.removeAttribute('src');
                element.load();
            }
        };
    }, [revision]);
    return (
        <section className="relative flex min-h-0 min-w-0 flex-1 flex-col bg-black text-white">
            <div className="min-h-0 flex-1 overflow-auto">
                {error ? (
                    <div
                        role="alert"
                        className="flex h-full min-h-24 flex-col items-center justify-center gap-2 p-4 text-center text-sm"
                    >
                        <ImageOff />
                        <span>{t('Media cannot be displayed', 'نمایش رسانه امکان‌پذیر نیست')}</span>
                        <button
                            className="rounded border border-white/50 px-3 py-1"
                            onClick={() => {
                                setError(false);
                                setReady(false);
                                setRevision((v) => v + 1);
                            }}
                        >
                            {t('Retry', 'تلاش مجدد')}
                        </button>
                    </div>
                ) : asset.kind === 'photo' ? (
                    <div
                        className="flex items-center justify-center"
                        style={{ width: zoom * 100 + '%', height: zoom * 100 + '%' }}
                        data-gallery-zoom={zoom}
                    >
                        <img
                            key={revision}
                            src={asset.source}
                            alt={asset.name}
                            className="size-full object-contain"
                            onLoad={() => setReady(true)}
                            onError={() => setError(true)}
                        />
                    </div>
                ) : (
                    <video
                        ref={video}
                        key={revision}
                        src={asset.source}
                        controls
                        playsInline
                        preload="metadata"
                        className="size-full object-contain"
                        onLoadedMetadata={() => setReady(true)}
                        onError={() => setError(true)}
                    />
                )}
                {!ready && !error && (
                    <span role="status" className="absolute start-3 top-3 rounded bg-black/70 px-2 py-1 text-xs">
                        {t('Loading media…', 'در حال بارگذاری رسانه…')}
                    </span>
                )}
            </div>
            {asset.kind === 'photo' && !error && (
                <div className="flex shrink-0 items-center justify-center gap-2 border-t border-white/15 p-1.5">
                    <button
                        type="button"
                        className="rounded p-2 hover:bg-white/15 disabled:opacity-40"
                        aria-label={t('Zoom out', 'کوچک‌نمایی')}
                        disabled={zoom <= 1}
                        onClick={() => setZoom((z) => Math.max(1, z - 0.25))}
                    >
                        <Minus className="size-4" />
                    </button>
                    <button
                        type="button"
                        className="rounded px-2 py-1 text-xs hover:bg-white/15"
                        onClick={() => setZoom(1)}
                        aria-label={t('Reset zoom', 'بازنشانی بزرگ‌نمایی')}
                    >
                        <bdi>{Math.round(zoom * 100)}%</bdi>
                    </button>
                    <button
                        type="button"
                        className="rounded p-2 hover:bg-white/15 disabled:opacity-40"
                        aria-label={t('Zoom in', 'بزرگ‌نمایی')}
                        disabled={zoom >= 3}
                        onClick={() => setZoom((z) => Math.min(3, z + 0.25))}
                    >
                        <Plus className="size-4" />
                    </button>
                </div>
            )}
        </section>
    );
}
