import { Link } from '@inertiajs/react';
import { AudioLines, Ellipsis, HardDriveDownload, Info, LockKeyhole, Pause, Play, Star } from 'lucide-react';
import type { DragEvent, HTMLAttributes, MouseEvent } from 'react';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import { IconButton } from '@/components/ui/icon-button';
import { url, type FileEntry, type Locale } from '@/lib/catalog-ui';
import { isClipboardCutItem, type CatalogClipboardState } from '@/lib/catalog-clipboard';
import {
    fileTrackId,
    humanFileTypeLabel,
    isPlayableAudioFile,
    isPreviewableImageFile,
    isPreviewableVideoFile,
    type CatalogItem,
} from '@/lib/file-manager-helpers';
import { itemKey, MAX_SELECTION } from '@/lib/file-selection';
import { ambientArtworkPalette } from '@/lib/media-player-engine';
import { isEncryptedCatalogEntry } from '@/lib/protected-transfer';
import { protectionBadgeCopy } from '@/lib/trust-privacy';
import { cn } from '@/lib/utils';
import CatalogIcon from './CatalogIcon';

const interactive = (target: EventTarget | null) =>
    target instanceof Element && !!target.closest('button,a,input,textarea,select,[contenteditable="true"]');

type Props = {
    entries: CatalogItem[];
    locale: Locale;
    loading: boolean;
    showLoading: boolean;
    trash: boolean;
    collection?: string | null;
    unavailable: boolean;
    selected: ReadonlySet<string>;
    selectionCount: number;
    pinnedFileIds: ReadonlySet<string>;
    clipboard: CatalogClipboardState | null;
    dropTarget: string | null;
    activeTrackId: string | null;
    isPlaying: boolean;
    sizeLabel: (value: string) => string;
    onChoose: (entry: CatalogItem, toggle: boolean, range: boolean) => void;
    onOpenFolder: (id: string) => void;
    onPreview: (entry: FileEntry) => void;
    onPlayAudio: (entry: FileEntry) => void;
    onToggleFavorite: (entry: FileEntry) => void;
    onInspect: (entry: CatalogItem) => void;
    onOpenMenu: (event: MouseEvent<HTMLElement>, entry: CatalogItem, buttonMenu?: boolean) => void;
    onStartDrag: (event: DragEvent, entry: CatalogItem) => void;
    onEndDrag: () => void;
    dropProps: (target: string | null, name: string) => HTMLAttributes<HTMLElement>;
};

export function FileGridView({
    entries,
    locale,
    loading,
    showLoading,
    trash,
    collection,
    unavailable,
    selected,
    selectionCount,
    pinnedFileIds,
    clipboard,
    dropTarget,
    activeTrackId,
    isPlaying,
    sizeLabel,
    onChoose,
    onOpenFolder,
    onPreview,
    onPlayAudio,
    onToggleFavorite,
    onInspect,
    onOpenMenu,
    onStartDrag,
    onEndDrag,
    dropProps,
}: Props) {
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const folders = entries.filter((e): e is Extract<CatalogItem, { kind: 'directory' }> => e.kind === 'directory');
    const files = entries.filter((e): e is Extract<CatalogItem, { kind: 'file' }> => e.kind === 'file');

    return (
        <div
            data-updating={loading && !showLoading}
            className="space-y-5 p-4 transition-opacity duration-200 data-[updating=true]:opacity-60"
        >
            {folders.length > 0 && (
                <section aria-label={t('Folders', 'پوشه‌ها')} className="space-y-2">
                    <h2 className="px-0.5 text-[11px] font-semibold uppercase tracking-wider text-muted-foreground">
                        {t('Folders', 'پوشه‌ها')} ({folders.length})
                    </h2>
                    <div className="grid grid-cols-1 gap-2.5 sm:grid-cols-2 md:grid-cols-3 lg:grid-cols-4 xl:grid-cols-5">
                        {folders.map((entry) => {
                            const key = itemKey(entry);
                            const checked = selected.has(key);
                            return (
                                <div
                                    key={key}
                                    data-entry={key}
                                    tabIndex={0}
                                    draggable={!trash && !collection && !unavailable}
                                    onDragStart={(e) => onStartDrag(e, entry)}
                                    onDragEnd={onEndDrag}
                                    {...dropProps(entry.id, entry.name)}
                                    onClick={(e) => {
                                        if (!interactive(e.target)) onChoose(entry, e.ctrlKey || e.metaKey, e.shiftKey);
                                    }}
                                    onDoubleClick={(e) => {
                                        if (!interactive(e.target) && !trash) onOpenFolder(entry.id);
                                    }}
                                    onContextMenu={(e) => onOpenMenu(e, entry)}
                                    className={cn(
                                        'group flex min-w-0 items-center gap-2.5 rounded-xl border px-3 py-2.5 shadow-2xs transition-all outline-none focus-visible:ring-2 focus-visible:ring-ring',
                                        checked
                                            ? 'border-primary bg-primary/[0.06] ring-2 ring-primary/20 dark:bg-primary/[0.12]'
                                            : 'border-border/75 bg-card/90 hover:border-primary/35 hover:bg-muted/35',
                                        isClipboardCutItem(clipboard, 'directory', entry.id) && 'opacity-60',
                                        dropTarget === entry.id && 'ring-2 ring-sky-500',
                                    )}
                                >
                                    <Checkbox
                                        checked={checked}
                                        disabled={unavailable || (!checked && selectionCount >= MAX_SELECTION)}
                                        aria-label={t('Select ', 'انتخاب ') + entry.name}
                                        onCheckedChange={() => onChoose(entry, true, false)}
                                    />
                                    <CatalogIcon kind="directory" size="sm" />
                                    <div className="min-w-0 flex-1">
                                        {!trash ? (
                                            <Link
                                                href={url('/files', entry.id)}
                                                onClick={(e) => {
                                                    if (unavailable) e.preventDefault();
                                                }}
                                                className="block truncate text-[13px] font-medium hover:underline"
                                            >
                                                {entry.name}
                                            </Link>
                                        ) : (
                                            <p className="truncate text-[13px] font-medium">{entry.name}</p>
                                        )}
                                        <span
                                            data-protection-badge="standard-folder"
                                            title={protectionBadgeCopy('standard-folder', locale).title}
                                            className="block truncate text-[10px] text-muted-foreground"
                                        >
                                            {t('Folder', 'پوشه')}
                                        </span>
                                    </div>
                                    <Button
                                        type="button"
                                        variant="ghost"
                                        size="icon"
                                        disabled={unavailable}
                                        aria-label={t('Actions for ', 'عملیات ') + entry.name}
                                        onClick={(e) => onOpenMenu(e, entry, true)}
                                        className="size-7 shrink-0 opacity-70 hover:opacity-100"
                                    >
                                        <Ellipsis className="size-4" aria-hidden="true" />
                                    </Button>
                                </div>
                            );
                        })}
                    </div>
                </section>
            )}

            {files.length > 0 && (
                <section aria-label={t('Files', 'فایل‌ها')} className="space-y-2">
                    {folders.length > 0 && (
                        <h2 className="px-0.5 text-[11px] font-semibold uppercase tracking-wider text-muted-foreground">
                            {t('Files', 'فایل‌ها')} ({files.length})
                        </h2>
                    )}
                    <div className="grid grid-cols-2 gap-3 sm:grid-cols-3 md:grid-cols-4 xl:grid-cols-5">
                        {files.map((entry) => {
                            const key = itemKey(entry);
                            const checked = selected.has(key);
                            const encrypted = isEncryptedCatalogEntry(entry);
                            const isImage = isPreviewableImageFile(entry);
                            const isAudio = isPlayableAudioFile(entry);
                            const isVideo = isPreviewableVideoFile(entry);
                            const trackId = fileTrackId(entry.id);
                            const isActiveAudio = activeTrackId === trackId;
                            const isAudioPlaying = isActiveAudio && isPlaying;
                            const palette = ambientArtworkPalette(entry.name);
                            const ext = entry.extension?.toUpperCase() || '';

                            return (
                                <div
                                    key={key}
                                    data-entry={key}
                                    tabIndex={0}
                                    draggable={!trash && !collection && !unavailable}
                                    onDragStart={(e) => onStartDrag(e, entry)}
                                    onDragEnd={onEndDrag}
                                    onClick={(e) => {
                                        if (!interactive(e.target)) onChoose(entry, e.ctrlKey || e.metaKey, e.shiftKey);
                                    }}
                                    onDoubleClick={(e) => {
                                        if (!interactive(e.target) && !trash) onPreview(entry);
                                    }}
                                    onContextMenu={(e) => onOpenMenu(e, entry)}
                                    className={cn(
                                        'group relative flex flex-col gap-2.5 rounded-2xl border p-2.5 shadow-2xs transition-all outline-none focus-visible:ring-2 focus-visible:ring-ring',
                                        checked
                                            ? 'border-primary bg-primary/[0.06] ring-2 ring-primary/20 dark:bg-primary/[0.12]'
                                            : isActiveAudio
                                              ? 'border-violet-500/50 bg-violet-500/[0.05] ring-1 ring-violet-500/20'
                                              : 'border-border/75 bg-card/90 hover:border-primary/40 hover:shadow-sm',
                                        isClipboardCutItem(clipboard, 'file', entry.id) && 'opacity-60',
                                    )}
                                >
                                    <div className="flex items-center justify-between gap-1 px-0.5">
                                        <Checkbox
                                            checked={checked}
                                            disabled={unavailable || (!checked && selectionCount >= MAX_SELECTION)}
                                            aria-label={t('Select ', 'انتخاب ') + entry.name}
                                            onCheckedChange={() => onChoose(entry, true, false)}
                                        />
                                        <div className="flex items-center gap-0.5">
                                            {!trash && (
                                                <IconButton
                                                    icon={Star}
                                                    className={cn(
                                                        'size-6',
                                                        entry.favorite
                                                            ? 'text-amber-500 [&_svg]:fill-current'
                                                            : 'text-muted-foreground opacity-65 group-hover:opacity-100',
                                                    )}
                                                    aria-pressed={!!entry.favorite}
                                                    label={t('Toggle favorite', 'علاقه‌مندی')}
                                                    onClick={() => onToggleFavorite(entry)}
                                                />
                                            )}
                                            <IconButton
                                                icon={Info}
                                                className="size-6 text-muted-foreground opacity-65 group-hover:opacity-100"
                                                label={t('Inspect', 'جزئیات')}
                                                onClick={() => onInspect(entry)}
                                            />
                                            <Button
                                                type="button"
                                                variant="ghost"
                                                size="icon"
                                                disabled={unavailable}
                                                aria-label={t('Actions for ', 'عملیات ') + entry.name}
                                                onClick={(e) => onOpenMenu(e, entry, true)}
                                                className="size-6 text-muted-foreground opacity-70 hover:opacity-100"
                                            >
                                                <Ellipsis className="size-3.5" aria-hidden="true" />
                                            </Button>
                                        </div>
                                    </div>

                                    <div className="relative flex h-28 items-center justify-center overflow-hidden rounded-xl bg-muted/40">
                                        {isImage ? (
                                            <img
                                                src={`/files/${entry.id}/preview${entry.current_version === undefined ? '' : '?version=' + entry.current_version}`}
                                                alt={entry.name}
                                                loading="lazy"
                                                className="h-full w-full object-cover transition-transform duration-300 group-hover:scale-[1.03]"
                                            />
                                        ) : isAudio ? (
                                            <div
                                                className="relative flex h-full w-full items-center justify-center"
                                                style={{
                                                    background: `linear-gradient(135deg, ${palette.from}33, ${palette.via}44, ${palette.accent}2e)`,
                                                }}
                                            >
                                                <button
                                                    type="button"
                                                    data-file-play={entry.id}
                                                    aria-label={
                                                        isAudioPlaying
                                                            ? t(`Pause ${entry.name}`, `توقف ${entry.name}`)
                                                            : t(`Play ${entry.name}`, `پخش ${entry.name}`)
                                                    }
                                                    onClick={() => onPlayAudio(entry)}
                                                    className="flex size-12 items-center justify-center rounded-full bg-card/90 text-foreground shadow-md ring-1 ring-black/10 backdrop-blur-sm transition-transform hover:scale-105 focus-visible:outline-2 focus-visible:outline-ring dark:ring-white/15"
                                                >
                                                    {isAudioPlaying ? (
                                                        <Pause className="size-5 fill-current text-violet-600 dark:text-violet-300" />
                                                    ) : (
                                                        <Play className="size-5 translate-x-px fill-current text-violet-600 dark:text-violet-300" />
                                                    )}
                                                </button>
                                                {isAudioPlaying && (
                                                    <span className="absolute start-2 top-2 inline-flex items-center gap-1 rounded-full bg-violet-600/90 px-1.5 py-0.5 text-[9px] font-medium text-white shadow-xs">
                                                        <AudioLines
                                                            className="size-2.5 animate-pulse"
                                                            aria-hidden="true"
                                                        />
                                                        {t('Playing', 'در حال پخش')}
                                                    </span>
                                                )}
                                            </div>
                                        ) : (
                                            <div className="flex flex-col items-center gap-1.5">
                                                <CatalogIcon
                                                    kind="file"
                                                    mime={entry.mime_type}
                                                    size="lg"
                                                    encrypted={encrypted}
                                                />
                                                {(isVideo || ext) && !encrypted && (
                                                    <span className="rounded-md bg-background/80 px-1.5 py-0.5 font-mono text-[10px] font-semibold uppercase tracking-wide text-muted-foreground ring-1 ring-border/60">
                                                        {isVideo ? ext || 'VIDEO' : ext}
                                                    </span>
                                                )}
                                            </div>
                                        )}
                                        {!trash && pinnedFileIds.has(entry.id) && (
                                            <span
                                                data-offline-pinned="true"
                                                title={t('Available offline', 'در دسترس آفلاین')}
                                                className="absolute bottom-1.5 end-1.5 flex size-6 items-center justify-center rounded-full bg-background/90 text-emerald-600 shadow-xs ring-1 ring-emerald-500/25 dark:text-emerald-400"
                                            >
                                                <HardDriveDownload className="size-3" aria-hidden="true" />
                                            </span>
                                        )}
                                    </div>

                                    <div className="min-w-0 space-y-1 px-0.5">
                                        <p className="truncate text-xs font-semibold leading-snug" title={entry.name}>
                                            {entry.name}
                                        </p>
                                        <div className="flex items-center justify-between gap-1.5 text-[10px] text-muted-foreground">
                                            <span className="truncate">{humanFileTypeLabel(entry, locale)}</span>
                                            <span dir="ltr" className="shrink-0 font-mono tabular-nums">
                                                {sizeLabel(entry.size_bytes)}
                                            </span>
                                        </div>
                                        <div className="flex items-center justify-between gap-1 pt-0.5">
                                            {encrypted ? (
                                                <Badge
                                                    variant="outline"
                                                    data-encrypted-badge="true"
                                                    data-protection-badge="protected"
                                                    title={protectionBadgeCopy('protected', locale).title}
                                                    className="gap-1 border-emerald-500/30 bg-emerald-500/10 px-1.5 py-0 text-[9px] text-emerald-700 dark:text-emerald-300"
                                                >
                                                    <LockKeyhole className="size-2.5" aria-hidden="true" />
                                                    {protectionBadgeCopy('protected', locale).label}
                                                </Badge>
                                            ) : (
                                                <Badge
                                                    variant="outline"
                                                    data-protection-badge="standard"
                                                    title={protectionBadgeCopy('standard', locale).title}
                                                    className="px-1.5 py-0 text-[9px] font-normal text-muted-foreground"
                                                >
                                                    {protectionBadgeCopy('standard', locale).label}
                                                </Badge>
                                            )}
                                        </div>
                                    </div>
                                </div>
                            );
                        })}
                    </div>
                </section>
            )}
        </div>
    );
}
