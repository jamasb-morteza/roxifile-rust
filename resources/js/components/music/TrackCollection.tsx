import {
    ArrowDown,
    ArrowUp,
    BookOpen,
    Clock3,
    Copy,
    Ellipsis,
    HardDriveDownload,
    Heart,
    ListEnd,
    ListPlus,
    LoaderCircle,
    MessageSquare,
    Pause,
    Play,
    Star,
    Tag,
    Trash2,
} from 'lucide-react';
import { useAccountText } from '@/components/account/AccountFields';
import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { Spinner } from '@/components/ui/spinner';
import { cn } from '@/lib/utils';
import type { TrackSummary } from '@/pages/Music/Index';
import Artwork from './Artwork';
import { usePlayback } from './MusicPlayback';
import { timeLabel } from './player-state';

type Props = {
    tracks: TrackSummary[];
    grid?: boolean;
    busy: boolean;
    playlistId?: string;
    offlineIds?: ReadonlySet<string>;
    downloadingTrack?: { id: string; percent: number } | null;
    selectable?: boolean;
    selectedIds?: ReadonlySet<string>;
    onToggleSelect?: (trackId: string) => void;
    canReorder?: boolean;
    onMoveTrack?: (trackId: string, direction: 'up' | 'down') => void;
    canRemoveTrack?: (track: TrackSummary) => boolean;
    canCopyTrack?: (track: TrackSummary) => boolean;
    onCopyTrack?: (track: TrackSummary) => void;
    onPlay: (track: TrackSummary) => void;
    onFavorite?: (track: TrackSummary) => void;
    onManage?: (track: TrackSummary) => void;
    onAdd?: (track: TrackSummary) => void;
    onRemove?: (track: TrackSummary) => void;
    onSaveOffline?: (track: TrackSummary) => void;
    onRemoveOffline?: (track: TrackSummary) => void;
    onOpenDossier?: (track: TrackSummary) => void;
    onPlayNext?: (track: TrackSummary) => void;
};

export function TrackCollection({
    tracks,
    grid = false,
    busy,
    playlistId,
    offlineIds,
    downloadingTrack,
    selectable = false,
    selectedIds,
    onToggleSelect,
    canReorder = false,
    onMoveTrack,
    canRemoveTrack,
    canCopyTrack,
    onCopyTrack,
    onPlay,
    onFavorite,
    onManage,
    onAdd,
    onRemove,
    onSaveOffline,
    onRemoveOffline,
    onOpenDossier,
    onPlayNext,
}: Props) {
    const t = useAccountText();
    const player = usePlayback();
    const columns =
        'grid min-w-0 grid-cols-[minmax(0,1fr)_auto_auto] items-center gap-x-1 px-2.5 @min-[36rem]:grid-cols-[minmax(0,1.6fr)_minmax(0,1fr)_4rem_auto] @min-[36rem]:gap-x-3 @min-[36rem]:px-4';
    return (
        <div className="@container min-w-0" data-music-layout={grid ? 'grid' : 'list'}>
            <div
                className={
                    grid
                        ? 'grid grid-cols-[repeat(auto-fill,minmax(min(100%,9.5rem),1fr))] gap-3 max-[370px]:grid-cols-2'
                        : 'rounded-xl border border-border/75 bg-card shadow-2xs'
                }
            >
                {!grid && (
                    <div
                        aria-hidden="true"
                        className={cn(
                            columns,
                            'hidden rounded-t-xl border-b border-border/65 bg-muted/35 py-2.5 text-xs font-medium text-muted-foreground @min-[36rem]:grid',
                        )}
                    >
                        <span>{t('Track', 'قطعه')}</span>
                        <span>{t('Album', 'آلبوم')}</span>
                        <Clock3 className="size-3.5 justify-self-center" />
                    </div>
                )}
                {tracks.map((track, index) => {
                    const active =
                        player.track?.id === track.id &&
                        (playlistId === undefined || player.track.playlistId === playlistId);
                    const playing = active && (player.playing || player.loading);
                    const artist = track.artist || t('Unknown artist', 'هنرمند نامشخص');
                    const title = track.title || t('Untitled', 'بدون عنوان');
                    const cover = track.cover_file_id ? `/files/${track.cover_file_id}/preview` : undefined;
                    const rating = track.rating !== null && (
                        <span className="inline-flex shrink-0 items-center gap-0.5 text-[11px] tabular-nums text-muted-foreground">
                            <Star className="size-3 fill-amber-400 text-amber-500" aria-hidden="true" />
                            {track.rating}
                        </span>
                    );
                    const isSavedOffline = offlineIds?.has(track.id) ?? false;
                    const isDownloadingOffline = downloadingTrack?.id === track.id;
                    const canToggleOffline = Boolean(onSaveOffline || onRemoveOffline);
                    const hasSource = Boolean(track.file_id || track.telegram_document_id);
                    const allowRemove = Boolean(onRemove && (canRemoveTrack ? canRemoveTrack(track) : true));
                    const allowCopy = Boolean(onCopyTrack && (canCopyTrack ? canCopyTrack(track) : true));
                    const allowMoveUp = canReorder && Boolean(onMoveTrack) && index > 0;
                    const allowMoveDown = canReorder && Boolean(onMoveTrack) && index < tracks.length - 1;
                    const isSelected = selectedIds?.has(track.id) ?? false;
                    const showMenu = Boolean(
                        onManage ||
                        onAdd ||
                        onOpenDossier ||
                        onPlayNext ||
                        allowRemove ||
                        allowCopy ||
                        (canReorder && onMoveTrack) ||
                        onSaveOffline ||
                        onRemoveOffline,
                    );
                    const controls = (
                        <div className={cn('flex shrink-0 items-center', grid ? 'ms-auto' : 'justify-end')}>
                            {canReorder && onMoveTrack && !grid && (
                                <div className="hidden items-center @min-[36rem]:flex">
                                    <Button
                                        type="button"
                                        size="icon"
                                        variant="ghost"
                                        fx="upload"
                                        className="size-7 rounded-full"
                                        disabled={busy || !allowMoveUp}
                                        data-playlist-move-up-btn={track.id}
                                        aria-label={t(`Move ${title} up`, `انتقال ${title} به بالا`)}
                                        onClick={() => onMoveTrack(track.id, 'up')}
                                    >
                                        <ArrowUp className="size-3.5" aria-hidden="true" />
                                    </Button>
                                    <Button
                                        type="button"
                                        size="icon"
                                        variant="ghost"
                                        fx="download"
                                        className="size-7 rounded-full"
                                        disabled={busy || !allowMoveDown}
                                        data-playlist-move-down-btn={track.id}
                                        aria-label={t(`Move ${title} down`, `انتقال ${title} به پایین`)}
                                        onClick={() => onMoveTrack(track.id, 'down')}
                                    >
                                        <ArrowDown className="size-3.5" aria-hidden="true" />
                                    </Button>
                                </div>
                            )}
                            {canToggleOffline && (isSavedOffline ? onRemoveOffline : hasSource && onSaveOffline) && (
                                <Button
                                    type="button"
                                    size="icon"
                                    variant="ghost"
                                    fx="download"
                                    disabled={busy || isDownloadingOffline}
                                    data-track-offline-btn={track.id}
                                    className={cn('size-8 rounded-full', !grid && 'hidden @min-[36rem]:inline-flex')}
                                    aria-label={
                                        isDownloadingOffline
                                            ? t(
                                                  `Saving ${title} (${downloadingTrack.percent}%)`,
                                                  `در حال ذخیره ${title} (${downloadingTrack.percent}%)`,
                                              )
                                            : isSavedOffline
                                              ? t(`Remove ${title} from offline`, `حذف ${title} از آفلاین`)
                                              : t(`Save ${title} offline`, `ذخیره ${title} برای آفلاین`)
                                    }
                                    title={
                                        isDownloadingOffline
                                            ? `${downloadingTrack.percent}%`
                                            : isSavedOffline
                                              ? t('Saved offline — remove', 'ذخیره‌شده آفلاین — حذف')
                                              : t('Save offline', 'ذخیره برای آفلاین')
                                    }
                                    onClick={() => (isSavedOffline ? onRemoveOffline?.(track) : onSaveOffline?.(track))}
                                >
                                    {isDownloadingOffline ? (
                                        <Spinner className="size-3.5 text-primary" aria-hidden="true" />
                                    ) : (
                                        <HardDriveDownload
                                            className={cn(
                                                'size-4',
                                                isSavedOffline
                                                    ? 'text-emerald-600 dark:text-emerald-400'
                                                    : 'text-muted-foreground',
                                            )}
                                            aria-hidden="true"
                                        />
                                    )}
                                </Button>
                            )}
                            {onFavorite && (
                                <Button
                                    type="button"
                                    size="icon"
                                    variant="ghost"
                                    fx="heart"
                                    disabled={busy}
                                    className="size-8 rounded-full"
                                    aria-label={
                                        track.favorite
                                            ? t(`Remove ${title} from favorites`, `حذف ${title} از علاقه‌مندی‌ها`)
                                            : t(`Favorite ${title}`, `افزودن ${title} به علاقه‌مندی‌ها`)
                                    }
                                    aria-pressed={track.favorite}
                                    onClick={() => onFavorite(track)}
                                >
                                    <Heart
                                        className={cn(
                                            'size-4',
                                            track.favorite ? 'fill-rose-500 text-rose-500' : 'text-muted-foreground',
                                        )}
                                        aria-hidden="true"
                                    />
                                </Button>
                            )}
                            {showMenu && (
                                <DropdownMenu>
                                    <DropdownMenuTrigger
                                        render={
                                            <Button
                                                type="button"
                                                size="icon"
                                                variant="ghost"
                                                className="size-8 rounded-full"
                                            />
                                        }
                                        disabled={busy}
                                        data-music-actions={track.id}
                                        aria-label={t(`Actions for ${title}`, `گزینه‌های ${title}`)}
                                    >
                                        <Ellipsis aria-hidden="true" />
                                    </DropdownMenuTrigger>
                                    <DropdownMenuContent align="end">
                                        {isSavedOffline && onRemoveOffline ? (
                                            <DropdownMenuItem
                                                data-track-remove-offline={track.id}
                                                onSelect={() => onRemoveOffline(track)}
                                            >
                                                <HardDriveDownload />
                                                {t('Remove offline copy', 'حذف از آفلاین')}
                                            </DropdownMenuItem>
                                        ) : (
                                            hasSource &&
                                            onSaveOffline && (
                                                <DropdownMenuItem
                                                    disabled={isDownloadingOffline}
                                                    data-track-save-offline={track.id}
                                                    onSelect={() => onSaveOffline(track)}
                                                >
                                                    <HardDriveDownload />
                                                    {t('Save offline', 'ذخیره برای آفلاین')}
                                                </DropdownMenuItem>
                                            )
                                        )}
                                        {canReorder && onMoveTrack && (
                                            <>
                                                <DropdownMenuItem
                                                    disabled={busy || !allowMoveUp}
                                                    data-playlist-move-up={track.id}
                                                    onSelect={() => onMoveTrack(track.id, 'up')}
                                                >
                                                    <ArrowUp />
                                                    {t('Move up', 'انتقال به بالا')}
                                                </DropdownMenuItem>
                                                <DropdownMenuItem
                                                    disabled={busy || !allowMoveDown}
                                                    data-playlist-move-down={track.id}
                                                    onSelect={() => onMoveTrack(track.id, 'down')}
                                                >
                                                    <ArrowDown />
                                                    {t('Move down', 'انتقال به پایین')}
                                                </DropdownMenuItem>
                                            </>
                                        )}
                                        {allowCopy && onCopyTrack && (
                                            <DropdownMenuItem
                                                data-playlist-copy-track={track.id}
                                                onSelect={() => onCopyTrack(track)}
                                            >
                                                <Copy />
                                                {t('Copy to my library', 'کپی به کتابخانه من')}
                                            </DropdownMenuItem>
                                        )}
                                        {onPlayNext && hasSource && (
                                            <DropdownMenuItem
                                                data-track-play-next={track.id}
                                                onSelect={() => onPlayNext(track)}
                                            >
                                                <ListEnd />
                                                {t('Play next', 'پخش به عنوان بعدی')}
                                            </DropdownMenuItem>
                                        )}
                                        {onOpenDossier && (
                                            <DropdownMenuItem
                                                data-track-dossier={track.id}
                                                onSelect={() => onOpenDossier(track)}
                                            >
                                                <BookOpen />
                                                {t('Story, lyrics & comments', 'معرفی‌نامه، شعر و نظرات')}
                                            </DropdownMenuItem>
                                        )}
                                        {onAdd && (
                                            <DropdownMenuItem
                                                data-music-add-to={track.id}
                                                onSelect={() => onAdd(track)}
                                            >
                                                <ListPlus />
                                                {t('Add to playlist', 'افزودن به لیست پخش')}
                                            </DropdownMenuItem>
                                        )}
                                        {onManage && (
                                            <DropdownMenuItem
                                                data-track-manage={track.id}
                                                onSelect={() => onManage(track)}
                                            >
                                                <Tag />
                                                {t('Rating & tags', 'امتیاز و برچسب‌ها')}
                                            </DropdownMenuItem>
                                        )}
                                        {allowRemove && onRemove && (
                                            <DropdownMenuItem
                                                variant="destructive"
                                                data-playlist-remove={track.id}
                                                onSelect={() => onRemove(track)}
                                            >
                                                <Trash2 />
                                                {t('Remove from playlist', 'حذف از لیست پخش')}
                                            </DropdownMenuItem>
                                        )}
                                    </DropdownMenuContent>
                                </DropdownMenu>
                            )}
                        </div>
                    );
                    return (
                        <article
                            key={track.id}
                            tabIndex={-1}
                            data-music-track={track.id}
                            aria-current={active || undefined}
                            className={cn(
                                'group min-w-0 transition-colors focus-visible:outline-2 focus-visible:outline-ring',
                                grid
                                    ? 'rounded-xl border border-border/75 bg-card p-2 shadow-2xs hover:border-primary/40'
                                    : cn(
                                          columns,
                                          'border-b border-border/55 py-2 last:rounded-b-xl last:border-b-0 hover:bg-muted/40',
                                      ),
                                active && 'bg-primary/[0.08] hover:bg-primary/10 dark:bg-primary/[0.14]',
                            )}
                        >
                            <div
                                className={cn(
                                    'flex w-full min-w-0 items-center gap-2',
                                    grid && 'flex-col items-stretch',
                                )}
                            >
                                {selectable && onToggleSelect && (
                                    <Checkbox
                                        data-playlist-select={track.id}
                                        checked={isSelected}
                                        disabled={busy}
                                        aria-label={t(`Select ${title}`, `انتخاب ${title}`)}
                                        onCheckedChange={() => onToggleSelect(track.id)}
                                    />
                                )}
                                <button
                                    type="button"
                                    className={cn(
                                        'flex w-full min-w-0 flex-1 items-center gap-3 rounded-md text-start focus-visible:outline-2 focus-visible:outline-ring',
                                        grid && 'flex-col items-stretch gap-2',
                                    )}
                                    aria-label={
                                        playing
                                            ? t(`Pause ${title}`, `توقف ${title}`)
                                            : t(`Play ${title}`, `پخش ${title}`)
                                    }
                                    onClick={(event) => {
                                        const card =
                                            event.currentTarget.closest<HTMLElement>('article[data-music-track]');
                                        if (card) card.dataset.fxTick = card.dataset.fxTick === 'a' ? 'b' : 'a';
                                        onPlay(track);
                                    }}
                                >
                                    <span
                                        className={cn(
                                            'relative shrink-0 overflow-hidden rounded-lg',
                                            grid ? 'aspect-square w-full' : 'size-10',
                                        )}
                                    >
                                        <Artwork
                                            source={cover}
                                            seed={track.album || track.artist || title}
                                            className="size-full rounded-none"
                                        />
                                        {grid && rating && (
                                            <span className="absolute start-1.5 top-1.5 flex rounded-md bg-card/95 px-1.5 py-0.5 shadow-xs">
                                                {rating}
                                            </span>
                                        )}
                                        <span
                                            className={cn(
                                                'absolute flex items-center justify-center rounded-full text-white transition-opacity',
                                                grid
                                                    ? 'bottom-2 end-2 size-8 bg-black/65 shadow-sm'
                                                    : 'inset-0 rounded-none bg-black/55 opacity-0 group-hover:opacity-100 group-focus-within:opacity-100',
                                                active && 'bg-primary/85 opacity-100',
                                            )}
                                            aria-hidden="true"
                                        >
                                            {active && player.loading ? (
                                                <LoaderCircle className="size-4 animate-spin motion-reduce:animate-none" />
                                            ) : playing ? (
                                                <Pause className="size-4 fill-current" />
                                            ) : (
                                                <Play className="size-4 fill-current" />
                                            )}
                                        </span>
                                    </span>
                                    <span className="min-w-0 flex-1 space-y-0.5">
                                        <span
                                            className={cn(
                                                'flex items-center gap-1.5 text-sm font-medium',
                                                active && 'text-primary',
                                            )}
                                        >
                                            {active && (
                                                <span
                                                    className="music-eq-bars"
                                                    data-playing={playing && !player.loading ? 'true' : 'false'}
                                                    aria-hidden="true"
                                                >
                                                    <i />
                                                    <i />
                                                    <i />
                                                </span>
                                            )}
                                            <bdi className="truncate" title={title}>
                                                {title}
                                            </bdi>
                                            {isSavedOffline && (
                                                <HardDriveDownload
                                                    data-track-offline="true"
                                                    className="size-3.5 shrink-0 text-emerald-600 dark:text-emerald-400"
                                                    aria-label={t('Available offline', 'در دسترس آفلاین')}
                                                />
                                            )}
                                            {!grid && rating}
                                        </span>
                                        <span className="flex items-center gap-2 text-xs text-muted-foreground">
                                            <bdi className="truncate" title={artist}>
                                                {artist}
                                            </bdi>
                                            {!grid && track.tags.length > 0 && (
                                                <span
                                                    className="hidden max-w-[45%] truncate rounded bg-muted px-1.5 text-[11px] @min-[42rem]:inline"
                                                    title={track.tags.join(' · ')}
                                                >
                                                    {track.tags[0]}
                                                    {track.tags.length > 1 ? ` +${track.tags.length - 1}` : ''}
                                                </span>
                                            )}
                                            {!grid &&
                                                (track.has_dossier || track.has_lyrics || track.comment_count > 0) && (
                                                    <span className="hidden shrink-0 items-center gap-1 @min-[42rem]:inline-flex">
                                                        {track.has_dossier && (
                                                            <span
                                                                className="inline-flex items-center gap-0.5 rounded bg-amber-500/12 px-1 text-[10px] font-medium text-amber-700 dark:text-amber-300"
                                                                title={t('Has music guide story', 'دارای معرفی‌نامه')}
                                                            >
                                                                <BookOpen className="size-2.5" aria-hidden="true" />
                                                            </span>
                                                        )}
                                                        {track.has_lyrics && (
                                                            <span
                                                                className="inline-flex items-center gap-0.5 rounded bg-sky-500/12 px-1 text-[10px] font-medium text-sky-700 dark:text-sky-300"
                                                                title={t('Has lyrics', 'دارای متن شعر')}
                                                            >
                                                                LRC
                                                            </span>
                                                        )}
                                                        {track.comment_count > 0 && (
                                                            <span
                                                                className="inline-flex items-center gap-0.5 text-[10px] tabular-nums text-muted-foreground"
                                                                title={t('Comments', 'نظرات')}
                                                            >
                                                                <MessageSquare
                                                                    className="size-2.5"
                                                                    aria-hidden="true"
                                                                />
                                                                {track.comment_count}
                                                            </span>
                                                        )}
                                                    </span>
                                                )}
                                        </span>
                                    </span>
                                </button>
                            </div>
                            {!grid && (
                                <span
                                    className="hidden truncate text-xs text-muted-foreground @min-[36rem]:block"
                                    title={track.album}
                                >
                                    <bdi>{track.album || '—'}</bdi>
                                </span>
                            )}
                            <div
                                className={cn(
                                    'flex items-center gap-1 text-xs text-muted-foreground',
                                    grid ? 'mt-1' : 'justify-center',
                                )}
                            >
                                <bdi dir="ltr" className="tabular-nums">
                                    {timeLabel(track.duration_seconds || null)}
                                </bdi>
                                {grid && controls}
                            </div>
                            {!grid && controls}
                        </article>
                    );
                })}
            </div>
        </div>
    );
}
