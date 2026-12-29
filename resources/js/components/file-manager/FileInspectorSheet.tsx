import {
    AudioLines,
    Eye,
    HardDriveDownload,
    History,
    Info,
    ListEnd,
    LockKeyhole,
    Maximize2,
    Pause,
    Pencil,
    Play,
    RotateCcw,
    Trash2,
} from 'lucide-react';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Sheet, SheetContent, SheetDescription, SheetHeader, SheetTitle } from '@/components/ui/sheet';
import type { FileEntry, Locale } from '@/lib/catalog-ui';
import {
    fileTrackId,
    humanFileTypeLabel,
    isPlayableAudioFile,
    isPreviewableImageFile,
    isPreviewableVideoFile,
    stripAudioExtension,
    type CatalogItem,
} from '@/lib/file-manager-helpers';
import { ambientArtworkPalette } from '@/lib/media-player-engine';
import { isEncryptedCatalogEntry } from '@/lib/protected-transfer';
import { protectionBadgeCopy } from '@/lib/trust-privacy';
import CatalogIcon from './CatalogIcon';

export function FileInspectorSheet({
    item,
    locale,
    trash,
    offlineReady,
    isPinned,
    activeTrackId,
    isPlaying,
    sizeLabel,
    onClose,
    onPlayAudio,
    onPlayNextAudio,
    onOpenNowPlaying,
    onPreview,
    onProperties,
    onVersions,
    onOffline,
    onRename,
    onTrashOrRestore,
}: {
    item: CatalogItem | null;
    locale: Locale;
    trash: boolean;
    offlineReady: boolean;
    isPinned: boolean;
    activeTrackId: string | null;
    isPlaying: boolean;
    sizeLabel: (value: string) => string;
    onClose: () => void;
    onPlayAudio: (file: FileEntry) => void;
    onPlayNextAudio: (file: FileEntry) => void;
    onOpenNowPlaying: () => void;
    onPreview: (file: FileEntry) => void;
    onProperties: (file: FileEntry) => void;
    onVersions: (file: FileEntry) => void;
    onOffline: (file: FileEntry) => void;
    onRename: (entry: CatalogItem) => void;
    onTrashOrRestore: (entry: CatalogItem) => void;
}) {
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const isFile = item?.kind === 'file';
    const encrypted = isFile && isEncryptedCatalogEntry(item);
    const isAudio = isFile && isPlayableAudioFile(item);
    const isImage = isFile && isPreviewableImageFile(item);
    const isVideo = isFile && isPreviewableVideoFile(item);
    const versionPin = isFile && item.current_version !== undefined ? `?version=${item.current_version}` : '';
    const isActiveAudio = isAudio && activeTrackId === fileTrackId(item.id);
    const isAudioPlaying = isActiveAudio && isPlaying;
    const palette = ambientArtworkPalette(item?.name ?? 'roxifile');

    return (
        <Sheet
            side={locale === 'fa' ? 'left' : 'right'}
            open={!!item}
            onOpenChange={(next) => {
                if (!next) onClose();
            }}
        >
            <SheetContent className="p-0">
                {item && (
                    <div className="flex h-full flex-col overflow-auto p-4">
                        <SheetHeader className="border-b border-border/60 p-0 pb-3 pe-8">
                            <SheetTitle className="flex items-center gap-2.5 text-sm">
                                <CatalogIcon
                                    kind={item.kind}
                                    mime={isFile ? item.mime_type : null}
                                    size="sm"
                                    encrypted={encrypted}
                                />
                                <span className="truncate" dir="auto">
                                    {item.name}
                                </span>
                            </SheetTitle>
                            <SheetDescription className="text-xs">
                                {isFile
                                    ? `${humanFileTypeLabel(item, locale)} · ${sizeLabel(item.size_bytes)}`
                                    : t('Folder', 'پوشه')}
                            </SheetDescription>
                        </SheetHeader>

                        <div className="mt-4 space-y-4">
                            {/* Visual preview stage */}
                            {isImage ? (
                                <div className="flex min-h-40 items-center justify-center overflow-hidden rounded-2xl border border-border/75 bg-muted/35 p-2">
                                    <img
                                        src={`/files/${item.id}/preview${versionPin}`}
                                        alt={item.name}
                                        className="max-h-56 w-full rounded-xl object-contain"
                                    />
                                </div>
                            ) : isAudio ? (
                                <div
                                    className="space-y-3 overflow-hidden rounded-2xl border border-border/75 p-4 text-center"
                                    style={{
                                        background: `linear-gradient(140deg, ${palette.from}2e, ${palette.via}33, ${palette.accent}22)`,
                                    }}
                                >
                                    <div className="mx-auto flex size-16 items-center justify-center rounded-2xl bg-card/90 shadow-md ring-1 ring-black/10 dark:ring-white/10">
                                        <AudioLines
                                            className={
                                                isAudioPlaying
                                                    ? 'size-8 animate-pulse text-violet-600 dark:text-violet-300'
                                                    : 'size-8 text-violet-600 dark:text-violet-300'
                                            }
                                            aria-hidden="true"
                                        />
                                    </div>
                                    <div className="space-y-0.5">
                                        <p className="truncate text-sm font-semibold">
                                            {stripAudioExtension(item.name)}
                                        </p>
                                        <p className="text-xs text-muted-foreground">
                                            {humanFileTypeLabel(item, locale)}
                                        </p>
                                    </div>
                                    <div className="flex flex-wrap items-center justify-center gap-2">
                                        <Button type="button" size="sm" onClick={() => onPlayAudio(item)}>
                                            {isAudioPlaying ? (
                                                <Pause className="size-3.5 fill-current" aria-hidden="true" />
                                            ) : (
                                                <Play className="size-3.5 fill-current" aria-hidden="true" />
                                            )}
                                            {isAudioPlaying
                                                ? t('Pause', 'توقف پخش')
                                                : t('Play in player', 'پخش در موزیک‌پلیر')}
                                        </Button>
                                        <Button
                                            type="button"
                                            size="sm"
                                            variant="outline"
                                            onClick={() => onPlayNextAudio(item)}
                                        >
                                            <ListEnd className="size-3.5" aria-hidden="true" />
                                            {t('Play next', 'پخش بعدی')}
                                        </Button>
                                        {isActiveAudio && (
                                            <Button
                                                type="button"
                                                size="sm"
                                                variant="secondary"
                                                onClick={() => {
                                                    onClose();
                                                    onOpenNowPlaying();
                                                }}
                                            >
                                                <Maximize2 className="size-3.5" aria-hidden="true" />
                                                {t('Now Playing', 'صفحه پخش')}
                                            </Button>
                                        )}
                                    </div>
                                </div>
                            ) : isVideo ? (
                                <div className="flex min-h-40 items-center justify-center overflow-hidden rounded-2xl border border-border/75 bg-muted/35 p-2">
                                    <video
                                        controls
                                        preload="metadata"
                                        src={`/files/${item.id}/preview${versionPin}`}
                                        className="max-h-56 w-full rounded-xl"
                                    />
                                </div>
                            ) : encrypted ? (
                                <div className="space-y-2 rounded-2xl border border-emerald-500/30 bg-emerald-500/[0.08] p-4 text-center">
                                    <div className="mx-auto flex size-12 items-center justify-center rounded-2xl bg-emerald-500/15 text-emerald-700 dark:text-emerald-300">
                                        <LockKeyhole className="size-6" aria-hidden="true" />
                                    </div>
                                    <p className="text-xs font-semibold text-emerald-800 dark:text-emerald-200">
                                        {t('End-to-end encrypted (ROXIF001)', 'رمزنگاری سرتاسری (ROXIF001)')}
                                    </p>
                                    <p className="text-[11px] leading-5 text-muted-foreground">
                                        {t(
                                            'Open Full preview to decrypt this file locally inside your browser using your Vault password.',
                                            'برای رمزگشایی محلی این فایل در مرورگر با رمز Vault، پیش‌نمایش کامل را باز کنید.',
                                        )}
                                    </p>
                                </div>
                            ) : (
                                <div className="flex min-h-32 items-center justify-center rounded-2xl border border-border/75 bg-muted/30 p-4">
                                    <CatalogIcon kind={item.kind} mime={isFile ? item.mime_type : null} size="lg" />
                                </div>
                            )}

                            {/* Metadata summary */}
                            <dl className="space-y-2 rounded-2xl border border-border/75 bg-muted/20 p-3.5 text-xs">
                                <div className="flex items-center justify-between gap-2">
                                    <dt className="text-muted-foreground">{t('Kind', 'نوع')}</dt>
                                    <dd className="font-medium">{humanFileTypeLabel(item, locale)}</dd>
                                </div>
                                {isFile && (
                                    <div className="flex items-center justify-between gap-2">
                                        <dt className="text-muted-foreground">{t('Size', 'حجم')}</dt>
                                        <dd dir="ltr" className="font-mono font-medium tabular-nums">
                                            {sizeLabel(item.size_bytes)}
                                        </dd>
                                    </div>
                                )}
                                {isFile && item.original_name !== item.name && (
                                    <div className="flex items-start justify-between gap-2">
                                        <dt className="shrink-0 text-muted-foreground">
                                            {t('Original name', 'نام اصلی')}
                                        </dt>
                                        <dd className="min-w-0 break-all text-end font-medium">{item.original_name}</dd>
                                    </div>
                                )}
                                <div className="flex items-center justify-between gap-2">
                                    <dt className="text-muted-foreground">{t('Protection', 'حفاظت')}</dt>
                                    <dd>
                                        {encrypted ? (
                                            <Badge
                                                variant="outline"
                                                className="gap-1 border-emerald-500/30 bg-emerald-500/10 text-[10px] text-emerald-700 dark:text-emerald-300"
                                            >
                                                <LockKeyhole className="size-2.5" aria-hidden="true" />
                                                {protectionBadgeCopy('protected', locale).label}
                                            </Badge>
                                        ) : (
                                            <Badge variant="outline" className="text-[10px] font-normal">
                                                {
                                                    protectionBadgeCopy(
                                                        item.kind === 'directory' ? 'standard-folder' : 'standard',
                                                        locale,
                                                    ).label
                                                }
                                            </Badge>
                                        )}
                                    </dd>
                                </div>
                                {isFile && !trash && isPinned && (
                                    <div className="flex items-center justify-between gap-2">
                                        <dt className="text-muted-foreground">{t('Offline', 'آفلاین')}</dt>
                                        <dd className="inline-flex items-center gap-1 font-medium text-emerald-700 dark:text-emerald-300">
                                            <HardDriveDownload className="size-3.5" aria-hidden="true" />
                                            {t('Available offline', 'در دسترس آفلاین')}
                                        </dd>
                                    </div>
                                )}
                                {isFile && item.tags.length > 0 && (
                                    <div className="space-y-1.5 pt-1">
                                        <dt className="text-muted-foreground">{t('Tags', 'برچسب‌ها')}</dt>
                                        <dd className="flex flex-wrap gap-1">
                                            {item.tags.map((tag, idx) => (
                                                <Badge
                                                    key={idx}
                                                    variant="secondary"
                                                    className="px-1.5 py-0 text-[10px]"
                                                >
                                                    {tag}
                                                </Badge>
                                            ))}
                                        </dd>
                                    </div>
                                )}
                            </dl>

                            {/* Actions grid */}
                            <div className="grid grid-cols-2 gap-2">
                                {isFile && !trash && (
                                    <Button
                                        type="button"
                                        size="sm"
                                        variant="outline"
                                        onClick={() => {
                                            const current = item;
                                            onClose();
                                            onPreview(current);
                                        }}
                                    >
                                        <Eye className="size-3.5" aria-hidden="true" />
                                        {t('Full preview', 'پیش‌نمایش کامل')}
                                    </Button>
                                )}
                                {isFile && (
                                    <Button
                                        type="button"
                                        size="sm"
                                        variant="outline"
                                        onClick={() => {
                                            const current = item;
                                            onClose();
                                            onProperties(current);
                                        }}
                                    >
                                        <Info className="size-3.5" aria-hidden="true" />
                                        {t('Properties', 'مشخصات')}
                                    </Button>
                                )}
                                {isFile && (
                                    <Button
                                        type="button"
                                        size="sm"
                                        variant="outline"
                                        onClick={() => {
                                            const current = item;
                                            onClose();
                                            onVersions(current);
                                        }}
                                    >
                                        <History className="size-3.5" aria-hidden="true" />
                                        {t('Versions', 'نسخه‌ها')}
                                    </Button>
                                )}
                                {isFile && !trash && offlineReady && (
                                    <Button
                                        type="button"
                                        size="sm"
                                        variant="outline"
                                        onClick={() => {
                                            const current = item;
                                            onClose();
                                            onOffline(current);
                                        }}
                                    >
                                        <HardDriveDownload className="size-3.5" aria-hidden="true" />
                                        {t('Offline copies', 'نسخه‌های آفلاین')}
                                    </Button>
                                )}
                                {!trash && (
                                    <Button
                                        type="button"
                                        size="sm"
                                        variant="outline"
                                        onClick={() => {
                                            const current = item;
                                            onClose();
                                            onRename(current);
                                        }}
                                    >
                                        <Pencil className="size-3.5" aria-hidden="true" />
                                        {t('Rename', 'تغییر نام')}
                                    </Button>
                                )}
                                <Button
                                    type="button"
                                    size="sm"
                                    variant={trash ? 'outline' : 'destructive'}
                                    onClick={() => {
                                        const current = item;
                                        onClose();
                                        onTrashOrRestore(current);
                                    }}
                                >
                                    {trash ? (
                                        <RotateCcw className="size-3.5" aria-hidden="true" />
                                    ) : (
                                        <Trash2 className="size-3.5" aria-hidden="true" />
                                    )}
                                    {trash ? t('Restore', 'بازیابی') : t('Move to trash', 'انتقال به سطل زباله')}
                                </Button>
                            </div>
                        </div>
                    </div>
                )}
            </SheetContent>
        </Sheet>
    );
}
