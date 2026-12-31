import {
    ArrowDown,
    ArrowUp,
    BookOpen,
    ChevronDown,
    Clock,
    Gauge,
    HardDriveDownload,
    Heart,
    Lightbulb,
    ListMusic,
    LoaderCircle,
    MessageSquare,
    Moon,
    Music2,
    Pause,
    Pencil,
    Play,
    Repeat,
    Repeat1,
    Send,
    Shuffle,
    SkipBack,
    SkipForward,
    Sliders,
    Trash2,
    UserRound,
    Volume2,
    VolumeX,
    X,
} from 'lucide-react';
import { useEffect, useMemo, useRef, useState } from 'react';
import { router } from '@inertiajs/react';
import { toast } from '@ui-sdk/react/toast';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import { Input } from '@/components/ui/input';
import { SegmentedControl, SegmentedControlItem } from '@/components/ui/segmented-control';
import { AppSelect } from '@/components/ui/select';
import { errorLabel, json, mutate, type Locale } from '@/lib/catalog-ui';
import {
    activeLrcLineIndex,
    ambientArtworkPalette,
    EQUALIZER_PRESETS,
    equalizerPresetIds,
    parseLrcLyrics,
    PLAYBACK_SPEEDS,
    SLEEP_TIMER_OPTIONS,
    type VisualizerMode,
} from '@/lib/media-player-engine';
import { cn } from '@/lib/utils';
import Artwork from './Artwork';
import { nextTrack, timeLabel } from './player-state';
import { StarRatingControl } from './StarRatingControl';
import { TrackDossierSheet, type TrackCommentSummary, type TrackDossierDetailResponse } from './TrackDossierSheet';
import type { MusicPlayer } from './useMusicPlayer';
import { WaveSample } from './Waveform';
import { WaveSeek } from './WaveSeek';

export type NowPlayingTab = 'lyrics' | 'story' | 'comments' | 'queue' | 'audio';

const CROSSFADE_OPTIONS = [0, 2, 4, 6, 8] as const;
const FFT_OPTIONS = [512, 1024, 2048] as const;

export function NowPlayingDrawer({
    open,
    initialTab = 'lyrics',
    player: p,
    locale,
    onClose,
}: {
    open: boolean;
    initialTab?: NowPlayingTab;
    player: MusicPlayer;
    locale: Locale;
    onClose: () => void;
}) {
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const [tab, setTab] = useState<NowPlayingTab>(initialTab);
    const [detail, setDetail] = useState<TrackDossierDetailResponse | null>(null);
    const [loadingDetail, setLoadingDetail] = useState(false);
    const [editorOpen, setEditorOpen] = useState(false);
    const [savingMeta, setSavingMeta] = useState(false);
    const [commentBody, setCommentBody] = useState('');
    const [pinToTime, setPinToTime] = useState(true);
    const [postingComment, setPostingComment] = useState(false);
    const activeLyricRef = useRef<HTMLButtonElement | null>(null);
    const dialogRef = useRef<HTMLDialogElement | null>(null);

    const { track } = p;
    const isRealTrack = Boolean(track && /^[1-9]\d*$/.test(track.id));

    useEffect(() => {
        if (open && !isRealTrack && initialTab === 'lyrics') setTab('audio');
        else setTab(initialTab);
    }, [initialTab, open, isRealTrack]);

    useEffect(() => {
        const el = dialogRef.current;
        if (!el) return;
        if (open && !el.open) el.showModal();
        else if (!open && el.open) el.close();
    }, [open]);

    useEffect(() => {
        if (!open || !track || !isRealTrack) {
            setDetail(null);
            return;
        }
        let cancelled = false;
        setLoadingDetail(true);
        void json<TrackDossierDetailResponse>(`/media/tracks/${track.id}/dossier`)
            .then((res) => {
                if (!cancelled) setDetail(res);
            })
            .catch(() => {
                if (!cancelled) setDetail(null);
            })
            .finally(() => {
                if (!cancelled) setLoadingDetail(false);
            });
        return () => {
            cancelled = true;
        };
    }, [open, track, isRealTrack]);

    const lrcLines = useMemo(() => {
        const raw = detail?.dossier.lyrics ?? '';
        if (!raw) return [];
        return detail?.dossier.lyrics_format === 'lrc' ? parseLrcLyrics(raw) : [];
    }, [detail?.dossier.lyrics, detail?.dossier.lyrics_format]);

    const activeLine = useMemo(
        () => (lrcLines.length > 0 ? activeLrcLineIndex(lrcLines, p.position) : -1),
        [lrcLines, p.position],
    );

    useEffect(() => {
        if (open && tab === 'lyrics' && activeLyricRef.current) {
            activeLyricRef.current.scrollIntoView({ behavior: 'smooth', block: 'center' });
        }
    }, [open, tab, activeLine]);

    if (!track) return null;

    const palette = ambientArtworkPalette(track.album || track.artist || track.title);
    const ids = p.queue.map((item) => item.id);
    const canPrevious = nextTrack(ids, track.id, -1, p.repeat) !== null;
    const canNext = nextTrack(ids, track.id, 1, p.repeat) !== null;
    const favorite = detail?.dossier.actor_liked ?? track.favorite ?? false;
    const rating = detail?.dossier.actor_rating ?? track.rating ?? null;

    const handleToggleFavorite = async () => {
        if (!isRealTrack || savingMeta) return;
        const nextFav = !favorite;
        setSavingMeta(true);
        try {
            await mutate(`/media/tracks/${track.id}/preferences`, 'PATCH', { favorite: nextFav });
            p.updateTrackMeta(track.id, { favorite: nextFav });
            setDetail((prev) =>
                prev
                    ? {
                          ...prev,
                          dossier: {
                              ...prev.dossier,
                              actor_liked: nextFav,
                              like_count: Math.max(0, prev.dossier.like_count + (nextFav ? 1 : -1)),
                          },
                      }
                    : prev,
            );
        } catch (err) {
            toast.error(errorLabel(err, locale));
        } finally {
            setSavingMeta(false);
        }
    };

    const handleSetRating = async (nextRating: number | null) => {
        if (!isRealTrack || savingMeta) return;
        setSavingMeta(true);
        try {
            const payload = nextRating === null ? { clear_rating: true } : { rating: nextRating };
            await mutate(`/media/tracks/${track.id}/preferences`, 'PATCH', payload);
            p.updateTrackMeta(track.id, { rating: nextRating });
            setDetail((prev) => (prev ? { ...prev, dossier: { ...prev.dossier, actor_rating: nextRating } } : prev));
        } catch (err) {
            toast.error(errorLabel(err, locale));
        } finally {
            setSavingMeta(false);
        }
    };

    const handlePostComment = async () => {
        if (!isRealTrack || !commentBody.trim() || postingComment) return;
        setPostingComment(true);
        try {
            const ts = pinToTime && p.position >= 1 ? Math.floor(p.position) : null;
            const created = await mutate<TrackCommentSummary>(`/media/tracks/${track.id}/comments`, 'POST', {
                body: commentBody.trim(),
                timestamp_seconds: ts,
            });
            setCommentBody('');
            setDetail((prev) =>
                prev
                    ? {
                          dossier: { ...prev.dossier, comment_count: prev.dossier.comment_count + 1 },
                          comments: [created, ...prev.comments],
                      }
                    : prev,
            );
            p.updateTrackMeta(track.id, { commentCount: (detail?.dossier.comment_count ?? 0) + 1 });
        } catch (err) {
            toast.error(errorLabel(err, locale));
        } finally {
            setPostingComment(false);
        }
    };

    const handleDeleteComment = async (commentId: string) => {
        if (!isRealTrack) return;
        try {
            await mutate(`/media/tracks/${track.id}/comments/${commentId}`, 'DELETE', {});
            setDetail((prev) =>
                prev
                    ? {
                          dossier: {
                              ...prev.dossier,
                              comment_count: Math.max(0, prev.dossier.comment_count - 1),
                          },
                          comments: prev.comments.filter((c) => c.id !== commentId),
                      }
                    : prev,
            );
        } catch (err) {
            toast.error(errorLabel(err, locale));
        }
    };

    const visualizerModes: [VisualizerMode, string][] = [
        ['wave', t('Wave', 'موج نرم')],
        ['pulse', t('Pulse', 'ضربان')],
        ['bars', t('Spectrum', 'طیف')],
        ['mirror', t('Mirror', 'آینه‌ای')],
        ['dots', t('Dots', 'نقطه‌ای')],
        ['off', t('Off', 'خاموش')],
    ];

    const dossier = detail?.dossier;

    return (
        <>
            <dialog
                ref={dialogRef}
                dir={locale === 'fa' ? 'rtl' : 'ltr'}
                lang={locale}
                data-now-playing-drawer
                onClose={onClose}
                aria-label={t('Now Playing', 'در حال پخش')}
                className="fixed inset-0 m-0 h-dvh max-h-none w-screen max-w-none overflow-hidden border-0 bg-background p-0 text-foreground"
            >
                <div
                    className="flex h-full flex-col overflow-hidden"
                    style={{
                        background: `radial-gradient(ellipse 85% 65% at 22% 18%, ${palette.from}38, transparent 62%), radial-gradient(ellipse 75% 60% at 85% 80%, ${palette.via}32, transparent 60%), var(--background)`,
                    }}
                >
                    {/* Header bar */}
                    <header className="flex shrink-0 items-center justify-between gap-2 border-b border-border/50 bg-background/55 px-4 py-2.5 backdrop-blur-md">
                        <div className="flex min-w-0 items-center gap-2">
                            <Button
                                type="button"
                                size="icon"
                                variant="ghost"
                                className="size-8 rounded-full"
                                aria-label={t('Close Now Playing', 'بستن صفحه پخش')}
                                onClick={onClose}
                            >
                                <ChevronDown className="size-5" aria-hidden="true" />
                            </Button>
                            <div className="min-w-0">
                                <p className="text-[11px] font-medium uppercase tracking-wider text-muted-foreground">
                                    {t('Now Playing', 'در حال پخش')}
                                </p>
                                <p className="truncate text-xs font-medium">
                                    {track.album || track.artist || 'RoxiFile'}
                                </p>
                            </div>
                        </div>
                        <div className="flex items-center gap-1.5">
                            {isRealTrack && (
                                <Button
                                    type="button"
                                    size="sm"
                                    variant="outline"
                                    className="h-8 gap-1.5 rounded-full bg-card/75 text-xs"
                                    onClick={() => setEditorOpen(true)}
                                >
                                    <Pencil className="size-3.5" aria-hidden="true" />
                                    <span className="max-sm:sr-only">
                                        {t('Edit story & lyrics', 'ویرایش معرفی و شعر')}
                                    </span>
                                </Button>
                            )}
                            <Button
                                type="button"
                                size="icon"
                                variant="ghost"
                                className="size-8 rounded-full"
                                aria-label={t('Close', 'بستن')}
                                onClick={onClose}
                            >
                                <X className="size-4" aria-hidden="true" />
                            </Button>
                        </div>
                    </header>

                    {/* Split desktop stage / stacked mobile */}
                    <div className="grid min-h-0 flex-1 overflow-hidden lg:grid-cols-[minmax(20rem,0.9fr)_minmax(0,1.1fr)]">
                        {/* Left: Artwork + Track Meta + Controls */}
                        <section className="flex flex-col items-center justify-center gap-4 overflow-y-auto px-6 py-6 lg:border-e lg:border-border/45">
                            <div className="relative w-48 max-w-full sm:w-64 lg:w-72">
                                <Artwork
                                    source={track.artwork}
                                    seed={track.album || track.artist || track.title}
                                    className="aspect-square size-full rounded-2xl shadow-2xl ring-1 ring-black/10 dark:ring-white/10"
                                />
                                {p.playingOffline && (
                                    <Badge className="absolute end-2.5 top-2.5 gap-1 bg-emerald-600/90 text-white shadow-sm">
                                        <HardDriveDownload className="size-3" aria-hidden="true" />
                                        {t('Offline', 'آفلاین')}
                                    </Badge>
                                )}
                            </div>

                            <div className="w-full max-w-md space-y-2 text-center">
                                <h2 className="text-xl font-bold tracking-tight sm:text-2xl">
                                    <bdi>{track.title}</bdi>
                                </h2>
                                <p className="text-sm text-muted-foreground">
                                    <bdi>{track.artist || t('Unknown artist', 'هنرمند نامشخص')}</bdi>
                                    {track.album ? ` · ${track.album}` : ''}
                                </p>
                                <div className="flex flex-wrap items-center justify-center gap-2 pt-1">
                                    {isRealTrack && (
                                        <>
                                            <Button
                                                type="button"
                                                size="icon"
                                                variant="ghost"
                                                fx="heart"
                                                className="size-8 rounded-full"
                                                disabled={savingMeta}
                                                aria-pressed={favorite}
                                                aria-label={
                                                    favorite ? t('Unlike', 'حذف پسندیدن') : t('Like', 'پسندیدن')
                                                }
                                                onClick={() => void handleToggleFavorite()}
                                            >
                                                <Heart
                                                    className={cn(
                                                        'size-4.5',
                                                        favorite
                                                            ? 'fill-rose-500 text-rose-500'
                                                            : 'text-muted-foreground',
                                                    )}
                                                    aria-hidden="true"
                                                />
                                            </Button>
                                            <div className="rounded-full border border-border/60 bg-card/70 px-2.5 py-1 backdrop-blur-xs">
                                                <StarRatingControl
                                                    value={rating}
                                                    disabled={savingMeta}
                                                    locale={locale}
                                                    onChange={(val) => void handleSetRating(val)}
                                                />
                                            </div>
                                        </>
                                    )}
                                    {(dossier?.genre || track.genre) && (
                                        <Badge variant="outline" className="bg-card/65">
                                            {dossier?.genre || track.genre}
                                        </Badge>
                                    )}
                                    {dossier?.release_year && (
                                        <Badge variant="secondary" className="tabular-nums">
                                            {dossier.release_year}
                                        </Badge>
                                    )}
                                </div>
                            </div>

                            <div className="w-full max-w-md space-y-3">
                                <WaveSeek player={p} locale={locale} />
                                <div className="flex items-center justify-center gap-3">
                                    <Button
                                        size="icon"
                                        variant="ghost"
                                        fx="shuffle"
                                        aria-pressed={p.shuffle}
                                        aria-label={t('Shuffle', 'تصادفی')}
                                        className="size-9 rounded-full aria-pressed:bg-primary/15 aria-pressed:text-primary"
                                        onClick={p.toggleShuffle}
                                    >
                                        <Shuffle className="size-4" />
                                    </Button>
                                    <Button
                                        size="icon"
                                        variant="ghost"
                                        fx="prev"
                                        disabled={!canPrevious}
                                        aria-label={t('Previous track', 'قطعه قبلی')}
                                        className="size-10 rounded-full"
                                        onClick={() => p.step(-1)}
                                    >
                                        <SkipBack className="size-5 rtl:rotate-180" />
                                    </Button>
                                    <Button
                                        size="icon"
                                        fx="play"
                                        className="size-14 rounded-full shadow-lg"
                                        aria-label={p.playing ? t('Pause', 'توقف') : t('Play', 'پخش')}
                                        onClick={p.togglePlay}
                                    >
                                        {p.loading ? (
                                            <LoaderCircle className="size-6 animate-spin motion-reduce:animate-none" />
                                        ) : p.playing ? (
                                            <Pause className="size-6 fill-current" />
                                        ) : (
                                            <Play className="size-6 translate-x-0.5 fill-current" />
                                        )}
                                    </Button>
                                    <Button
                                        size="icon"
                                        variant="ghost"
                                        fx="next"
                                        disabled={!canNext}
                                        aria-label={t('Next track', 'قطعه بعدی')}
                                        className="size-10 rounded-full"
                                        onClick={() => p.step(1)}
                                    >
                                        <SkipForward className="size-5 rtl:rotate-180" />
                                    </Button>
                                    <Button
                                        size="icon"
                                        variant="ghost"
                                        fx="repeat"
                                        aria-pressed={p.repeat !== 'off'}
                                        aria-label={t('Repeat', 'تکرار')}
                                        className="size-9 rounded-full aria-pressed:bg-primary/15 aria-pressed:text-primary"
                                        onClick={p.cycleRepeat}
                                    >
                                        {p.repeat === 'one' ? (
                                            <Repeat1 className="size-4" />
                                        ) : (
                                            <Repeat className="size-4" />
                                        )}
                                    </Button>
                                </div>
                                <div className="flex items-center gap-2 px-2">
                                    <Button
                                        type="button"
                                        size="icon"
                                        variant="ghost"
                                        className="size-8 rounded-full"
                                        aria-label={p.muted ? t('Unmute', 'وصل صدا') : t('Mute', 'بی‌صدا')}
                                        onClick={p.toggleMute}
                                    >
                                        {p.muted || p.volume === 0 ? (
                                            <VolumeX className="size-4" />
                                        ) : (
                                            <Volume2 className="size-4" />
                                        )}
                                    </Button>
                                    <input
                                        type="range"
                                        dir="ltr"
                                        min={0}
                                        max={1}
                                        step={0.01}
                                        value={p.muted ? 0 : p.volume}
                                        aria-label={t('Volume', 'صدا')}
                                        onChange={(e) => p.changeVolume(Number(e.target.value))}
                                        className="min-w-0 flex-1 accent-primary"
                                    />
                                    <span className="w-8 text-end font-mono text-[11px] tabular-nums text-muted-foreground">
                                        {p.muted ? '0%' : `${Math.round(p.volume * 100)}%`}
                                    </span>
                                </div>
                                {(p.playbackRate !== 1 || p.eqPreset !== 'flat' || p.sleepTimerMode !== 'off') && (
                                    <div className="flex flex-wrap items-center justify-center gap-1.5 text-[11px]">
                                        {p.playbackRate !== 1 && (
                                            <Badge variant="secondary" className="gap-1 tabular-nums">
                                                <Gauge className="size-3" aria-hidden="true" />
                                                {p.playbackRate}×
                                            </Badge>
                                        )}
                                        {p.eqPreset !== 'flat' && (
                                            <Badge variant="secondary" className="gap-1">
                                                <Sliders className="size-3" aria-hidden="true" />
                                                {t(
                                                    EQUALIZER_PRESETS[p.eqPreset].labelEn,
                                                    EQUALIZER_PRESETS[p.eqPreset].labelFa,
                                                )}
                                            </Badge>
                                        )}
                                        {p.sleepTimerMode !== 'off' && (
                                            <Badge variant="secondary" className="gap-1 tabular-nums">
                                                <Moon className="size-3" aria-hidden="true" />
                                                {p.sleepTimerMode === 'end_of_track'
                                                    ? t('Stop after track', 'توقف پس از قطعه')
                                                    : timeLabel(p.sleepTimerRemainingSeconds)}
                                            </Badge>
                                        )}
                                    </div>
                                )}
                            </div>
                        </section>

                        {/* Right: 5 Interactive Panels */}
                        <section className="flex min-h-0 flex-col bg-card/65 backdrop-blur-md">
                            <div className="shrink-0 overflow-x-auto border-b border-border/55 px-4 py-2">
                                <SegmentedControl value={tab} onValueChange={(next) => setTab(next as NowPlayingTab)}>
                                    <SegmentedControlItem value="lyrics" data-np-tab="lyrics">
                                        <Music2 className="size-3.5" aria-hidden="true" />
                                        {t('Lyrics', 'متن شعر')}
                                    </SegmentedControlItem>
                                    <SegmentedControlItem value="story" data-np-tab="story">
                                        <BookOpen className="size-3.5" aria-hidden="true" />
                                        {t('Story', 'معرفی‌نامه')}
                                    </SegmentedControlItem>
                                    <SegmentedControlItem value="comments" data-np-tab="comments">
                                        <MessageSquare className="size-3.5" aria-hidden="true" />
                                        {t('Comments', 'نظرات')}
                                        {detail && detail.comments.length > 0 && (
                                            <span className="tabular-nums opacity-75">({detail.comments.length})</span>
                                        )}
                                    </SegmentedControlItem>
                                    <SegmentedControlItem value="queue" data-np-tab="queue">
                                        <ListMusic className="size-3.5" aria-hidden="true" />
                                        {t('Queue', 'صف پخش')}
                                    </SegmentedControlItem>
                                    <SegmentedControlItem value="audio" data-np-tab="audio">
                                        <Sliders className="size-3.5" aria-hidden="true" />
                                        {t('Audio', 'صدا و اکولایزر')}
                                    </SegmentedControlItem>
                                </SegmentedControl>
                            </div>

                            <div className="min-h-0 flex-1 overflow-y-auto p-5">
                                {tab === 'lyrics' && (
                                    <div className="space-y-4">
                                        {loadingDetail && !detail ? (
                                            <p
                                                role="status"
                                                className="py-12 text-center text-sm text-muted-foreground"
                                            >
                                                {t('Loading lyrics…', 'در حال بارگذاری متن شعر…')}
                                            </p>
                                        ) : lrcLines.length > 0 ? (
                                            <div className="space-y-2 py-4">
                                                {lrcLines.map((line, idx) => {
                                                    const isCurrent = idx === activeLine;
                                                    return (
                                                        <button
                                                            key={`${line.timeSeconds}-${idx}`}
                                                            ref={isCurrent ? activeLyricRef : null}
                                                            type="button"
                                                            onClick={() => p.seek(line.timeSeconds)}
                                                            className={cn(
                                                                'block w-full rounded-xl px-3 py-2 text-start transition-all focus-visible:outline-2 focus-visible:outline-ring',
                                                                isCurrent
                                                                    ? 'bg-primary/12 text-xl font-bold leading-relaxed text-foreground sm:text-2xl'
                                                                    : 'text-base leading-relaxed text-muted-foreground/75 hover:bg-muted/40 hover:text-foreground sm:text-lg',
                                                            )}
                                                        >
                                                            <bdi>{line.text}</bdi>
                                                        </button>
                                                    );
                                                })}
                                            </div>
                                        ) : dossier?.lyrics ? (
                                            <pre className="whitespace-pre-wrap font-sans text-base leading-9 text-foreground/95">
                                                {dossier.lyrics}
                                            </pre>
                                        ) : (
                                            <div className="flex flex-col items-center justify-center gap-3 rounded-2xl border border-dashed py-14 text-center">
                                                <Music2
                                                    className="size-8 text-muted-foreground/60"
                                                    aria-hidden="true"
                                                />
                                                <p className="max-w-xs text-sm text-muted-foreground">
                                                    {isRealTrack
                                                        ? t(
                                                              'No lyrics saved yet. Add plain or time-synced LRC lyrics so you can tap any line to jump.',
                                                              'هنوز متن شعری ثبت نشده است. می‌توانید متن ساده یا زمان‌بندی‌شده (LRC) اضافه کنید.',
                                                          )
                                                        : t(
                                                              'Playing directly from Files. Add this audio file to your Music library to save lyrics, ratings, stories, and comments.',
                                                              'این فایل مستقیماً از بخش فایل‌ها پخش می‌شود. برای ثبت متن شعر، امتیاز، معرفی‌نامه و نظرات آن را به کتابخانه موسیقی اضافه کنید.',
                                                          )}
                                                </p>
                                                {isRealTrack ? (
                                                    <Button
                                                        size="sm"
                                                        variant="outline"
                                                        onClick={() => setEditorOpen(true)}
                                                    >
                                                        <Pencil className="size-3.5" aria-hidden="true" />
                                                        {t('Add lyrics', 'افزودن متن شعر')}
                                                    </Button>
                                                ) : (
                                                    <Button
                                                        size="sm"
                                                        variant="outline"
                                                        onClick={() => {
                                                            onClose();
                                                            router.visit('/music?action=add-audio');
                                                        }}
                                                    >
                                                        <Music2 className="size-3.5" aria-hidden="true" />
                                                        {t('Add to Music library', 'افزودن به کتابخانه موسیقی')}
                                                    </Button>
                                                )}
                                            </div>
                                        )}
                                    </div>
                                )}

                                {tab === 'story' && (
                                    <div className="space-y-5">
                                        {dossier &&
                                        (dossier.headline ||
                                            dossier.story ||
                                            dossier.fun_facts.length > 0 ||
                                            dossier.artist_bio ||
                                            dossier.credits.length > 0) ? (
                                            <>
                                                {dossier.headline && (
                                                    <h3 className="text-lg font-bold leading-snug">
                                                        {dossier.headline}
                                                    </h3>
                                                )}
                                                {dossier.story && (
                                                    <p className="whitespace-pre-line text-sm leading-8 text-foreground/90">
                                                        {dossier.story}
                                                    </p>
                                                )}
                                                {dossier.fun_facts.length > 0 && (
                                                    <div className="space-y-2">
                                                        <h4 className="flex items-center gap-1.5 text-xs font-semibold uppercase tracking-wide text-muted-foreground">
                                                            <Lightbulb
                                                                className="size-3.5 text-amber-500"
                                                                aria-hidden="true"
                                                            />
                                                            {t('Fun facts & listening notes', 'نکات جالب و دانستنی‌ها')}
                                                        </h4>
                                                        <div className="grid gap-2 sm:grid-cols-2">
                                                            {dossier.fun_facts.map((fact, idx) => (
                                                                <div
                                                                    key={idx}
                                                                    className="rounded-xl border border-amber-500/25 bg-amber-500/[0.07] p-3 text-xs leading-6"
                                                                >
                                                                    <span className="me-1 font-semibold text-amber-700 dark:text-amber-300">
                                                                        {idx + 1}.
                                                                    </span>
                                                                    {fact}
                                                                </div>
                                                            ))}
                                                        </div>
                                                    </div>
                                                )}
                                                {dossier.artist_bio && (
                                                    <div className="space-y-1.5 rounded-xl border bg-muted/25 p-3.5">
                                                        <h4 className="flex items-center gap-1.5 text-xs font-semibold uppercase tracking-wide text-muted-foreground">
                                                            <UserRound className="size-3.5" aria-hidden="true" />
                                                            {t('Artist bio', 'دربارهٔ هنرمند')}
                                                        </h4>
                                                        <p className="whitespace-pre-line text-xs leading-7 text-foreground/90">
                                                            {dossier.artist_bio}
                                                        </p>
                                                    </div>
                                                )}
                                                {(dossier.credits.length > 0 || dossier.instruments) && (
                                                    <div className="space-y-2">
                                                        <h4 className="text-xs font-semibold uppercase tracking-wide text-muted-foreground">
                                                            {t('Credits & instruments', 'عوامل و سازبندی')}
                                                        </h4>
                                                        {dossier.instruments && (
                                                            <p className="text-xs text-muted-foreground">
                                                                {dossier.instruments}
                                                            </p>
                                                        )}
                                                        <div className="flex flex-wrap gap-1.5">
                                                            {dossier.credits.map((c, idx) => (
                                                                <button
                                                                    key={idx}
                                                                    type="button"
                                                                    onClick={() => {
                                                                        onClose();
                                                                        router.visit(
                                                                            `/music?q=${encodeURIComponent(c.name)}`,
                                                                        );
                                                                    }}
                                                                    className="inline-flex items-center gap-1 rounded-full border bg-card px-2.5 py-1 text-xs hover:border-primary/40"
                                                                >
                                                                    <span className="text-muted-foreground">
                                                                        {c.role}:
                                                                    </span>
                                                                    <span className="font-medium">{c.name}</span>
                                                                </button>
                                                            ))}
                                                        </div>
                                                    </div>
                                                )}
                                            </>
                                        ) : (
                                            <div className="flex flex-col items-center justify-center gap-3 rounded-2xl border border-dashed py-14 text-center">
                                                <BookOpen
                                                    className="size-8 text-muted-foreground/60"
                                                    aria-hidden="true"
                                                />
                                                <p className="max-w-sm text-sm text-muted-foreground">
                                                    {isRealTrack
                                                        ? t(
                                                              'Capture the story behind this song, artist bio, credits, and trivia—optionally published to «Music Guide».',
                                                              'داستان ساخت آهنگ، معرفی هنرمند، عوامل و نکات جالب آن را ثبت کنید و در صورت تمایل در «معرفی موسیقی» منتشر نمایید.',
                                                          )
                                                        : t(
                                                              'Playing directly from Files. Add this track to your Music library to write liner notes, artist bios, and fun facts.',
                                                              'این قطعه مستقیماً از فایل‌ها پخش می‌شود. برای ثبت داستان آهنگ، معرفی هنرمند و نکات جالب آن را به کتابخانه موسیقی اضافه کنید.',
                                                          )}
                                                </p>
                                                {isRealTrack ? (
                                                    <Button size="sm" onClick={() => setEditorOpen(true)}>
                                                        <Pencil className="size-3.5" aria-hidden="true" />
                                                        {t('Write music story', 'نگارش معرفی‌نامه')}
                                                    </Button>
                                                ) : (
                                                    <Button
                                                        size="sm"
                                                        variant="outline"
                                                        onClick={() => {
                                                            onClose();
                                                            router.visit('/music?action=add-audio');
                                                        }}
                                                    >
                                                        <Music2 className="size-3.5" aria-hidden="true" />
                                                        {t('Add to Music library', 'افزودن به کتابخانه موسیقی')}
                                                    </Button>
                                                )}
                                            </div>
                                        )}
                                    </div>
                                )}

                                {tab === 'comments' && (
                                    <div className="space-y-4">
                                        {isRealTrack && (
                                            <div className="space-y-2 rounded-xl border bg-muted/20 p-3">
                                                <div className="flex gap-2">
                                                    <Input
                                                        value={commentBody}
                                                        maxLength={1000}
                                                        placeholder={t(
                                                            'Add a note or comment on this track…',
                                                            'یادداشت یا نظری دربارهٔ این قطعه بنویسید…',
                                                        )}
                                                        onChange={(e) => setCommentBody(e.target.value)}
                                                    />
                                                    <Button
                                                        type="button"
                                                        size="sm"
                                                        loading={postingComment}
                                                        fx="upload"
                                                        disabled={postingComment || !commentBody.trim()}
                                                        onClick={() => void handlePostComment()}
                                                    >
                                                        <Send className="size-3.5" aria-hidden="true" />
                                                        {t('Post', 'ثبت')}
                                                    </Button>
                                                </div>
                                                <label className="flex items-center gap-2 text-xs text-muted-foreground">
                                                    <Checkbox
                                                        checked={pinToTime}
                                                        onCheckedChange={(checked) => setPinToTime(checked === true)}
                                                    />
                                                    <span>
                                                        {t(
                                                            `Pin to current time (${timeLabel(p.position)})`,
                                                            `سنجاق به زمان فعلی (${timeLabel(p.position)})`,
                                                        )}
                                                    </span>
                                                </label>
                                            </div>
                                        )}
                                        {(detail?.comments ?? []).length === 0 ? (
                                            <div className="flex flex-col items-center gap-3 py-8 text-center">
                                                <p className="max-w-sm text-xs text-muted-foreground">
                                                    {isRealTrack
                                                        ? t('No comments yet.', 'هنوز نظری ثبت نشده است.')
                                                        : t(
                                                              'Playing directly from Files. Add this audio file to your Music library to post timestamped notes and comments.',
                                                              'این فایل مستقیماً از فایل‌ها پخش می‌شود. برای ثبت یادداشت و دیدگاه زمان‌بندی‌شده، آن را به کتابخانه موسیقی اضافه کنید.',
                                                          )}
                                                </p>
                                                {!isRealTrack && (
                                                    <Button
                                                        size="sm"
                                                        variant="outline"
                                                        onClick={() => {
                                                            onClose();
                                                            router.visit('/music?action=add-audio');
                                                        }}
                                                    >
                                                        <Music2 className="size-3.5" aria-hidden="true" />
                                                        {t('Add to Music library', 'افزودن به کتابخانه موسیقی')}
                                                    </Button>
                                                )}
                                            </div>
                                        ) : (
                                            <ul className="space-y-2">
                                                {detail!.comments.map((comment) => (
                                                    <li
                                                        key={comment.id}
                                                        className="flex items-start justify-between gap-2 rounded-xl border bg-card/80 p-3 text-xs"
                                                    >
                                                        <div className="min-w-0 space-y-1">
                                                            <div className="flex flex-wrap items-center gap-1.5">
                                                                <strong className="font-semibold">
                                                                    {comment.author_name}
                                                                </strong>
                                                                {comment.timestamp_seconds !== null && (
                                                                    <button
                                                                        type="button"
                                                                        onClick={() =>
                                                                            p.seek(comment.timestamp_seconds!)
                                                                        }
                                                                        className="inline-flex items-center gap-0.5 rounded-full bg-primary/12 px-2 py-0.5 font-mono text-[10px] font-medium text-primary hover:bg-primary/20"
                                                                    >
                                                                        <Clock
                                                                            className="size-2.5"
                                                                            aria-hidden="true"
                                                                        />
                                                                        {timeLabel(comment.timestamp_seconds)}
                                                                    </button>
                                                                )}
                                                            </div>
                                                            <p className="whitespace-pre-line leading-6">
                                                                {comment.body}
                                                            </p>
                                                        </div>
                                                        {comment.can_delete && (
                                                            <Button
                                                                type="button"
                                                                size="icon"
                                                                variant="ghost"
                                                                className="size-7 text-muted-foreground hover:text-destructive"
                                                                aria-label={t('Delete comment', 'حذف نظر')}
                                                                onClick={() => void handleDeleteComment(comment.id)}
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

                                {tab === 'queue' && (
                                    <div className="space-y-3">
                                        <div className="flex items-center justify-between gap-2">
                                            <p className="text-xs text-muted-foreground">
                                                {p.queue.length} {t('track(s) in queue', 'قطعه در صف')}
                                            </p>
                                            {p.queue.length > 1 && (
                                                <Button
                                                    type="button"
                                                    size="sm"
                                                    variant="ghost"
                                                    className="h-7 text-xs"
                                                    onClick={p.clearUpcomingQueue}
                                                >
                                                    {t('Clear upcoming', 'پاک‌کردن صف بعدی')}
                                                </Button>
                                            )}
                                        </div>
                                        <ul className="divide-y rounded-xl border bg-card/75">
                                            {p.queue.map((item, idx) => {
                                                const active = item.id === track.id;
                                                return (
                                                    <li
                                                        key={item.id}
                                                        className={cn(
                                                            'flex items-center gap-2 p-2',
                                                            active && 'bg-primary/10',
                                                        )}
                                                    >
                                                        <button
                                                            type="button"
                                                            onClick={() => (active ? p.togglePlay() : p.select(item))}
                                                            className="flex min-w-0 flex-1 items-center gap-2.5 text-start"
                                                        >
                                                            <Artwork
                                                                source={item.artwork}
                                                                seed={item.album || item.artist || item.title}
                                                                className="size-9 rounded-lg"
                                                            />
                                                            <span className="min-w-0 flex-1">
                                                                <span
                                                                    className={cn(
                                                                        'block truncate text-xs font-medium',
                                                                        active && 'text-primary',
                                                                    )}
                                                                >
                                                                    {item.title}
                                                                </span>
                                                                <span className="block truncate text-[11px] text-muted-foreground">
                                                                    {item.artist}
                                                                </span>
                                                            </span>
                                                        </button>
                                                        <div className="flex shrink-0 items-center gap-0.5">
                                                            <Button
                                                                type="button"
                                                                size="icon"
                                                                variant="ghost"
                                                                className="size-7"
                                                                disabled={idx === 0}
                                                                aria-label={t('Move up', 'بالا')}
                                                                onClick={() => p.moveInQueue(item.id, 'up')}
                                                            >
                                                                <ArrowUp className="size-3.5" />
                                                            </Button>
                                                            <Button
                                                                type="button"
                                                                size="icon"
                                                                variant="ghost"
                                                                className="size-7"
                                                                disabled={idx === p.queue.length - 1}
                                                                aria-label={t('Move down', 'پایین')}
                                                                onClick={() => p.moveInQueue(item.id, 'down')}
                                                            >
                                                                <ArrowDown className="size-3.5" />
                                                            </Button>
                                                            {!active && (
                                                                <Button
                                                                    type="button"
                                                                    size="icon"
                                                                    variant="ghost"
                                                                    className="size-7 text-muted-foreground hover:text-destructive"
                                                                    aria-label={t('Remove from queue', 'حذف از صف')}
                                                                    onClick={() => p.removeFromQueue(item.id)}
                                                                >
                                                                    <X className="size-3.5" />
                                                                </Button>
                                                            )}
                                                        </div>
                                                    </li>
                                                );
                                            })}
                                        </ul>
                                    </div>
                                )}

                                {tab === 'audio' && (
                                    <div className="space-y-5">
                                        <div className="space-y-2">
                                            <h4 className="flex items-center gap-1.5 text-xs font-semibold uppercase tracking-wide text-muted-foreground">
                                                <Sliders className="size-3.5" aria-hidden="true" />
                                                {t('5-Band Equalizer', 'اکولایزر ۵ بانده')}
                                            </h4>
                                            <div className="grid grid-cols-2 gap-2 sm:grid-cols-3">
                                                {equalizerPresetIds.map((presetId) => {
                                                    const preset = EQUALIZER_PRESETS[presetId];
                                                    const selected = p.eqPreset === presetId;
                                                    return (
                                                        <button
                                                            key={presetId}
                                                            type="button"
                                                            aria-pressed={selected}
                                                            data-eq-preset={presetId}
                                                            onClick={() => p.setEqPreset(presetId)}
                                                            className={cn(
                                                                'rounded-xl border px-3 py-2 text-start text-xs transition-colors',
                                                                selected
                                                                    ? 'border-primary bg-primary/12 font-semibold text-primary'
                                                                    : 'bg-card/80 text-muted-foreground hover:border-primary/40 hover:text-foreground',
                                                            )}
                                                        >
                                                            {t(preset.labelEn, preset.labelFa)}
                                                        </button>
                                                    );
                                                })}
                                            </div>
                                        </div>

                                        <div className="grid gap-4 sm:grid-cols-2">
                                            <div className="space-y-2">
                                                <h4 className="flex items-center gap-1.5 text-xs font-semibold uppercase tracking-wide text-muted-foreground">
                                                    <Gauge className="size-3.5" aria-hidden="true" />
                                                    {t('Playback speed', 'سرعت پخش')}
                                                </h4>
                                                <div className="flex flex-wrap gap-1.5">
                                                    {PLAYBACK_SPEEDS.map((speed) => (
                                                        <Button
                                                            key={speed}
                                                            type="button"
                                                            size="sm"
                                                            variant={p.playbackRate === speed ? 'default' : 'outline'}
                                                            className="h-8 tabular-nums"
                                                            onClick={() => p.setPlaybackRate(speed)}
                                                        >
                                                            {speed}×
                                                        </Button>
                                                    ))}
                                                </div>
                                            </div>

                                            <div className="space-y-2">
                                                <h4 className="flex items-center gap-1.5 text-xs font-semibold uppercase tracking-wide text-muted-foreground">
                                                    <Moon className="size-3.5" aria-hidden="true" />
                                                    {t('Sleep timer', 'تایمر خواب')}
                                                </h4>
                                                <div className="flex flex-wrap gap-1.5">
                                                    {SLEEP_TIMER_OPTIONS.map((mins) => (
                                                        <Button
                                                            key={mins}
                                                            type="button"
                                                            size="sm"
                                                            variant={
                                                                (mins === 0 && p.sleepTimerMode === 'off') ||
                                                                (p.sleepTimerMode === 'minutes' &&
                                                                    mins > 0 &&
                                                                    p.sleepTimerRemainingSeconds !== null &&
                                                                    Math.abs(p.sleepTimerRemainingSeconds - mins * 60) <
                                                                        60)
                                                                    ? 'default'
                                                                    : 'outline'
                                                            }
                                                            className="h-8 text-xs tabular-nums"
                                                            onClick={() => p.setSleepTimerMinutes(mins)}
                                                        >
                                                            {mins === 0
                                                                ? t('Off', 'خاموش')
                                                                : t(`${mins}m`, `${mins} د`)}
                                                        </Button>
                                                    ))}
                                                    <Button
                                                        type="button"
                                                        size="sm"
                                                        variant={
                                                            p.sleepTimerMode === 'end_of_track' ? 'default' : 'outline'
                                                        }
                                                        className="h-8 text-xs"
                                                        onClick={p.setSleepTimerEndOfTrack}
                                                    >
                                                        {t('End of track', 'پایان قطعه')}
                                                    </Button>
                                                </div>
                                            </div>
                                        </div>

                                        <div className="space-y-2">
                                            <h4 className="text-xs font-semibold uppercase tracking-wide text-muted-foreground">
                                                {t('Visualizer style', 'نمای موج صدا')}
                                            </h4>
                                            <div className="grid grid-cols-3 gap-2">
                                                {visualizerModes.map(([mode, label]) => (
                                                    <button
                                                        key={mode}
                                                        type="button"
                                                        aria-pressed={p.visualizerPrefs.mode === mode}
                                                        onClick={() => {
                                                            p.updateVisualizerPrefs({ mode });
                                                            if (mode !== 'off') void p.enableWaveform();
                                                        }}
                                                        className={cn(
                                                            'flex flex-col items-center gap-1 rounded-xl border px-2 py-2 text-xs',
                                                            p.visualizerPrefs.mode === mode
                                                                ? 'border-primary bg-primary/10 font-semibold text-primary'
                                                                : 'text-muted-foreground hover:bg-muted/40',
                                                        )}
                                                    >
                                                        <WaveSample mode={mode} />
                                                        {label}
                                                    </button>
                                                ))}
                                            </div>
                                        </div>

                                        <div className="grid gap-3 rounded-xl border bg-muted/20 p-3 sm:grid-cols-2">
                                            <div className="space-y-1">
                                                <span className="text-xs text-muted-foreground">
                                                    {t('Crossfade duration', 'محو تدریجی (Crossfade)')}
                                                </span>
                                                <AppSelect
                                                    value={String(p.crossfadeSeconds)}
                                                    onValueChange={(val) => p.setCrossfadeSeconds(Number(val))}
                                                    options={CROSSFADE_OPTIONS.map((sec) => ({
                                                        value: String(sec),
                                                        label:
                                                            sec === 0
                                                                ? t('Off', 'خاموش')
                                                                : t(`${sec}s`, `${sec} ثانیه`),
                                                    }))}
                                                />
                                            </div>
                                            <div className="space-y-1">
                                                <span className="text-xs text-muted-foreground">
                                                    {t('Visualizer FFT size', 'دقت FFT')}
                                                </span>
                                                <AppSelect
                                                    value={String(p.visualizerPrefs.fftSize)}
                                                    onValueChange={(val) =>
                                                        p.updateVisualizerPrefs({
                                                            fftSize: Number(val) as 512 | 1024 | 2048,
                                                        })
                                                    }
                                                    options={FFT_OPTIONS.map((s) => ({
                                                        value: String(s),
                                                        label: String(s),
                                                    }))}
                                                />
                                            </div>
                                        </div>
                                    </div>
                                )}
                            </div>
                        </section>
                    </div>
                </div>
            </dialog>

            {editorOpen && isRealTrack && (
                <TrackDossierSheet
                    trackId={track.id}
                    initialMode="edit"
                    onClose={() => setEditorOpen(false)}
                    onSaved={(updated) => {
                        setDetail(updated);
                        p.updateTrackMeta(track.id, {
                            hasLyrics: updated.dossier.has_lyrics,
                            hasDossier: Boolean(
                                updated.dossier.headline ||
                                updated.dossier.story ||
                                updated.dossier.artist_bio ||
                                updated.dossier.fun_facts.length > 0,
                            ),
                            commentCount: updated.dossier.comment_count,
                        });
                    }}
                    onSeekTimestamp={(sec) => p.seek(sec)}
                />
            )}
        </>
    );
}
