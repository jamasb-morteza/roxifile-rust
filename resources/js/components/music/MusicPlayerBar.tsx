import { Link } from '@inertiajs/react';
import { useEffect, useRef, useState } from 'react';
import {
    AudioWaveform,
    Blend,
    BookOpen,
    ChevronDown,
    ChevronUp,
    HardDriveDownload,
    Heart,
    ListMusic,
    LoaderCircle,
    LocateFixed,
    Maximize2,
    Music2,
    Pause,
    Play,
    RefreshCw,
    Repeat,
    Repeat1,
    Shuffle,
    SkipBack,
    SkipForward,
    Volume2,
    VolumeX,
    X,
} from 'lucide-react';
import { toast } from '@ui-sdk/react/toast';
import { errorLabel, mutate, type Locale } from '../../lib/catalog-ui';
import type { VisualizerMode } from '../../lib/media-player-engine';
import { Button } from '../ui/button';
import { AppSelect } from '../ui/select';
import { TelegramWarningPopover } from '../telegram/TelegramWarningPopover';
import { TELEGRAM_ATTENTION_EVENT } from '../telegram/telegram-warning-helpers';
import Artwork from './Artwork';
import type { NowPlayingTab } from './NowPlayingDrawer';
import { nextTrack, timeLabel } from './player-state';
import type { MusicPlayer } from './useMusicPlayer';
import { WaveSample } from './Waveform';
import { WaveSeek } from './WaveSeek';

const CROSSFADE_OPTIONS = [0, 2, 4, 6, 8] as const;
const FFT_OPTIONS = [512, 1024, 2048] as const;

function PlaybackError({ source, locale, onRetry }: { source: string; locale: Locale; onRetry: () => void }) {
    const telegram = /^\/telegram\/documents\/[1-9]\d*\/stream$/.test(source);
    const [diagnostic, setDiagnostic] = useState<
        { connection: string | null; connectionId: string | null; state: string | null } | undefined
    >(telegram ? undefined : { connection: null, connectionId: null, state: null });

    useEffect(() => {
        if (!telegram) return;
        // Native audio errors hide HTTP headers. HEAD checks the local session without opening Telegram.
        const controller = new AbortController();
        async function checkConnection() {
            try {
                const response = await fetch(source, {
                    method: 'HEAD',
                    headers: { Accept: 'application/json', 'X-Roxi-Playback-Check': '1' },
                    cache: 'no-store',
                    redirect: 'error',
                    signal: AbortSignal.any([controller.signal, AbortSignal.timeout(5000)]),
                });
                const raw = response.status === 409 ? response.headers.get('X-Roxi-Telegram-Sign-In') : null;
                const id = raw && /^[1-9]\d*$/.test(raw) ? raw : null;
                const rawConn = response.status === 409 ? response.headers.get('X-Roxi-Telegram-Connection') : null;
                const connectionId = rawConn && /^[1-9]\d*$/.test(rawConn) ? rawConn : id;
                const state =
                    response.status === 409
                        ? response.headers.get('X-Roxi-Telegram-State')
                        : response.status === 404
                          ? 'missing'
                          : null;
                if (!controller.signal.aborted) {
                    setDiagnostic({ connection: id, connectionId, state });
                    if (
                        id ||
                        state === 'sign-in' ||
                        state === 'authentication' ||
                        state === 'migration' ||
                        state === 'busy'
                    ) {
                        window.dispatchEvent(
                            new CustomEvent(TELEGRAM_ATTENTION_EVENT, {
                                detail: { connectionId, state: state ?? (id ? 'sign-in' : null) },
                            }),
                        );
                    }
                }
            } catch {
                if (!controller.signal.aborted) setDiagnostic({ connection: null, connectionId: null, state: null });
            }
        }
        void checkConnection();
        return () => controller.abort();
    }, [source, telegram]);

    if (diagnostic === undefined) {
        return (
            <span role="status" className="text-xs text-muted-foreground">
                {locale === 'fa' ? 'در حال بررسی اتصال تلگرام…' : 'Checking Telegram connection…'}
            </span>
        );
    }
    const showPopover = Boolean(
        diagnostic.connection ||
        diagnostic.state === 'authentication' ||
        diagnostic.state === 'sign-in' ||
        diagnostic.state === 'migration' ||
        diagnostic.state === 'busy',
    );
    return (
        <div className="flex flex-wrap items-center justify-between gap-2">
            <p role="alert" className="text-xs text-danger-text">
                {diagnostic.connection ? (
                    <Link
                        className="underline underline-offset-2"
                        href={`/account?section=connections#telegram-connection-${diagnostic.connection}`}
                    >
                        {locale === 'fa' ? 'برای پخش، وارد تلگرام شوید' : 'Sign in to Telegram to play'}{' '}
                        <bdi dir="ltr">#{diagnostic.connection}</bdi>
                    </Link>
                ) : diagnostic.state === 'missing' ? (
                    locale === 'fa' ? (
                        'فایل تلگرام پیدا نشد. منبع موسیقی را همگام‌سازی کنید.'
                    ) : (
                        'Telegram file unavailable. Sync the music source.'
                    )
                ) : diagnostic.state === 'busy' ? (
                    locale === 'fa' ? (
                        'اتصال تلگرام مشغول است. کمی بعد دوباره تلاش کنید.'
                    ) : (
                        'Telegram is busy. Try again shortly.'
                    )
                ) : diagnostic.state === 'migration' ? (
                    locale === 'fa' ? (
                        'تغییر مرکز دادهٔ تلگرام نیاز به بررسی مدیر دارد.'
                    ) : (
                        'A Telegram data center change needs administrator review.'
                    )
                ) : diagnostic.state === 'authentication' ? (
                    locale === 'fa' ? (
                        'ورود تلگرام نیاز به بررسی دارد. تنظیمات اتصال را ببینید.'
                    ) : (
                        'Telegram sign-in needs attention. Check connection settings.'
                    )
                ) : locale === 'fa' ? (
                    'پخش ناموفق بود. دوباره تلاش کنید.'
                ) : (
                    'Playback failed. Try again.'
                )}
            </p>
            {showPopover && (
                <TelegramWarningPopover
                    variant="player"
                    locale={locale}
                    targetConnectionId={diagnostic.connectionId}
                    playbackState={diagnostic.state ?? (diagnostic.connection ? 'sign-in' : null)}
                    onRetryPlayback={onRetry}
                />
            )}
        </div>
    );
}

export default function MusicPlayerBar({
    player: p,
    locale,
    onFocusCurrent,
    onOpenNowPlaying,
}: {
    player: MusicPlayer;
    locale: Locale;
    onFocusCurrent?: () => void;
    onOpenNowPlaying?: (tab?: NowPlayingTab) => void;
}) {
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const [waveError, setWaveError] = useState(false);
    const [liking, setLiking] = useState(false);
    const { track } = p;
    const isRealTrack = Boolean(track && /^[1-9]\d*$/.test(track.id));
    const toggleTrackLike = async () => {
        if (!track || !isRealTrack || liking) return;
        const nextFav = !track.favorite;
        setLiking(true);
        try {
            await mutate(`/media/tracks/${track.id}/preferences`, 'PATCH', { favorite: nextFav });
            p.updateTrackMeta(track.id, { favorite: nextFav });
        } catch (err) {
            toast.error(errorLabel(err, locale));
        } finally {
            setLiking(false);
        }
    };
    const ids = p.queue.map((item) => item.id);
    const canPrevious = track && nextTrack(ids, track.id, -1, p.repeat) !== null;
    const canNext = track && nextTrack(ids, track.id, 1, p.repeat) !== null;
    const rangeClass = 'min-w-0 flex-1 accent-primary focus-visible:outline-2 focus-visible:outline-ring';

    const [advanced, setAdvanced] = useState(false);
    const root = useRef<HTMLDivElement>(null);
    const queueButton = useRef<HTMLButtonElement>(null);
    const settingsButton = useRef<HTMLButtonElement>(null);
    const { panel, setPanel } = p;
    const panelRoot = useRef<HTMLElement>(null);
    useEffect(() => {
        if (!panel) return;
        panelRoot.current?.focus({ preventScroll: true });
        const keyDown = (event: KeyboardEvent) => {
            if (event.key !== 'Escape' || event.defaultPrevented) return;
            setPanel(null);
            (panel === 'queue' ? queueButton : settingsButton).current?.focus();
        };
        const outside = (event: PointerEvent) => {
            if (
                event.target instanceof Element &&
                event.target.closest('[data-slot="select-content"], [data-slot="popover-content"]')
            )
                return;
            if (event.target instanceof Node && !root.current?.contains(event.target)) setPanel(null);
        };
        document.addEventListener('keydown', keyDown);
        document.addEventListener('pointerdown', outside);
        return () => {
            document.removeEventListener('keydown', keyDown);
            document.removeEventListener('pointerdown', outside);
        };
    }, [panel, setPanel]);

    const icon =
        'size-8 shrink-0 rounded-full text-muted-foreground hover:text-foreground aria-pressed:bg-primary/10 aria-pressed:text-primary aria-expanded:bg-primary/10 aria-expanded:text-primary';
    const repeatLabel =
        t('Repeat: ', 'تکرار: ') +
        (p.repeat === 'one' ? t('One', 'یکی') : p.repeat === 'all' ? t('All', 'همه') : t('Off', 'خاموش'));
    const crossfadeLabel =
        t('Crossfade', 'محو تدریجی') +
        ' · ' +
        (p.crossfadeSeconds
            ? t(String(p.crossfadeSeconds) + 's', String(p.crossfadeSeconds) + ' ثانیه')
            : t('Off', 'خاموش'));
    const modes: [VisualizerMode, string][] = [
        ['wave', t('Wave', 'موج نرم')],
        ['pulse', t('Pulse', 'ضربان')],
        ['bars', t('Spectrum', 'طیف')],
        ['mirror', t('Mirror', 'آینه‌ای')],
        ['dots', t('Dots', 'نقطه‌ای')],
        ['off', t('Off', 'خاموش')],
    ];
    const volume = (
        <div className="flex items-center gap-1 text-xs">
            <Button
                type="button"
                size="icon"
                variant="ghost"
                fx="pop"
                className="size-7 shrink-0"
                aria-label={p.muted ? t('Unmute', 'وصل صدا') : t('Mute', 'بی‌صدا')}
                aria-pressed={p.muted}
                data-player-mute
                onClick={p.toggleMute}
            >
                {p.muted || p.volume === 0 ? <VolumeX className="size-4" /> : <Volume2 className="size-4" />}
            </Button>
            <label className="flex min-w-0 flex-1 items-center gap-2">
                <span className="sr-only">{t('Volume', 'صدا')}</span>
                <input
                    type="range"
                    dir="ltr"
                    className={rangeClass}
                    min={0}
                    max={1}
                    step={0.01}
                    value={p.muted ? 0 : p.volume}
                    onChange={(e) => p.changeVolume(Number(e.target.value))}
                />
                <bdi className="@min-[55rem]:sr-only">{p.muted ? '0%' : `${Math.round(p.volume * 100)}%`}</bdi>
            </label>
        </div>
    );
    const transport = (
        <div className="flex shrink-0 items-center justify-center gap-0.5">
            <Button
                size="icon"
                variant="ghost"
                fx="prev"
                className="size-8 rounded-full"
                aria-label={t('Previous track', 'قطعه قبلی')}
                disabled={!canPrevious}
                onClick={() => p.step(-1)}
            >
                <SkipBack className="rtl:rotate-180" />
            </Button>
            <Button
                size="icon"
                fx="play"
                className="size-9 rounded-full shadow-sm"
                data-playback-retry={p.error || undefined}
                aria-label={
                    p.error
                        ? t('Retry playback', 'تلاش دوباره برای پخش')
                        : p.playing || p.loading
                          ? t('Pause', 'توقف پخش')
                          : t('Play', 'پخش')
                }
                disabled={!track}
                onClick={p.togglePlay}
            >
                {p.error ? (
                    <RefreshCw />
                ) : p.loading ? (
                    <LoaderCircle className="animate-spin motion-reduce:animate-none" />
                ) : p.playing ? (
                    <Pause className="fill-current" />
                ) : (
                    <Play className="translate-x-px fill-current" />
                )}
            </Button>
            <Button
                size="icon"
                variant="ghost"
                fx="next"
                className="size-8 rounded-full"
                aria-label={t('Next track', 'قطعه بعدی')}
                disabled={!canNext}
                onClick={() => p.step(1)}
            >
                <SkipForward className="rtl:rotate-180" />
            </Button>
        </div>
    );

    return (
        <div
            ref={root}
            data-music-player
            className="@container relative min-w-0 border-t bg-card/95 backdrop-blur-md shadow-[0_-6px_24px_-12px_rgba(0,0,0,0.14)]"
        >
            <audio ref={p.audio} preload="metadata" {...p.events} />
            <audio ref={p.crossfadeAudio} data-crossfade-deck preload="auto" />

            <div className="grid grid-cols-[minmax(0,1fr)_auto_auto] items-center gap-x-1 px-2 py-1 @min-[44rem]:grid-cols-[minmax(8rem,0.75fr)_auto_minmax(0,1.5fr)_auto] @min-[44rem]:gap-x-3 @min-[44rem]:px-4 @min-[44rem]:py-1.5">
                <div className="flex min-w-0 items-center gap-1.5">
                    <button
                        type="button"
                        disabled={!track || !onOpenNowPlaying}
                        data-open-now-playing
                        aria-label={t('Expand Now Playing', 'باز کردن صفحه پخش')}
                        onClick={() => onOpenNowPlaying?.('lyrics')}
                        className="flex min-w-0 flex-1 items-center gap-2 rounded-lg p-0.5 text-start transition-colors hover:bg-muted/60 focus-visible:outline-2 focus-visible:outline-ring disabled:pointer-events-none"
                    >
                        <Artwork
                            source={track?.artwork}
                            seed={track?.album || track?.artist || track?.title}
                            className="size-8 shrink-0 rounded-lg shadow-xs @min-[44rem]:size-9"
                        />
                        <span className="min-w-0 flex-1">
                            <span title={track?.title} className="block truncate text-[13px] leading-5 font-semibold">
                                <bdi>{track?.title ?? t('Nothing playing', 'در حال حاضر پخشی نیست')}</bdi>
                            </span>
                            <span className="flex items-center gap-1.5 truncate text-xs leading-4 text-muted-foreground">
                                {p.loading ? (
                                    <span role="status">{t('Loading…', 'در حال بارگذاری…')}</span>
                                ) : (
                                    <>
                                        <bdi className="truncate">
                                            {track?.artist || track?.album || t('Unknown artist', 'هنرمند نامشخص')}
                                        </bdi>
                                        {p.playingOffline && (
                                            <span
                                                data-playing-offline="true"
                                                className="inline-flex shrink-0 items-center gap-0.5 rounded bg-emerald-500/15 px-1 text-[10px] font-medium text-emerald-700 dark:text-emerald-300"
                                            >
                                                <HardDriveDownload className="size-2.5 shrink-0" aria-hidden="true" />
                                                {t('Offline', 'آفلاین')}
                                            </span>
                                        )}
                                        {p.playbackRate !== 1 && (
                                            <span className="hidden shrink-0 rounded bg-primary/12 px-1 font-mono text-[10px] font-medium text-primary @min-[44rem]:inline">
                                                {p.playbackRate}×
                                            </span>
                                        )}
                                    </>
                                )}
                            </span>
                        </span>
                    </button>
                    {isRealTrack && (
                        <Button
                            type="button"
                            size="icon"
                            variant="ghost"
                            fx="heart"
                            disabled={liking}
                            aria-pressed={Boolean(track?.favorite)}
                            aria-label={
                                track?.favorite
                                    ? t('Remove from favorites', 'حذف از علاقه‌مندی‌ها')
                                    : t('Favorite track', 'افزودن به علاقه‌مندی‌ها')
                            }
                            onClick={() => void toggleTrackLike()}
                            className="hidden size-7 shrink-0 rounded-full @min-[44rem]:inline-flex"
                        >
                            <Heart
                                className={
                                    track?.favorite
                                        ? 'size-3.5 fill-rose-500 text-rose-500'
                                        : 'size-3.5 text-muted-foreground'
                                }
                                aria-hidden="true"
                            />
                        </Button>
                    )}
                </div>
                {transport}
                <div className="order-last col-span-full flex min-w-0 items-center gap-1 @min-[44rem]:order-none @min-[44rem]:col-span-1 @min-[44rem]:gap-2">
                    <WaveSeek player={p} locale={locale} />
                    <div className="flex shrink-0 items-center">
                        <Button
                            size="icon"
                            variant="ghost"
                            fx="shuffle"
                            className={icon}
                            aria-label={t('Shuffle', 'تصادفی')}
                            title={t('Shuffle', 'تصادفی')}
                            aria-pressed={p.shuffle}
                            onClick={p.toggleShuffle}
                        >
                            <Shuffle />
                        </Button>
                        <Button
                            size="icon"
                            variant="ghost"
                            fx="repeat"
                            className={icon}
                            aria-label={repeatLabel}
                            title={repeatLabel}
                            aria-pressed={p.repeat !== 'off'}
                            onClick={p.cycleRepeat}
                        >
                            {p.repeat === 'one' ? <Repeat1 /> : <Repeat />}
                        </Button>
                        <div
                            title={crossfadeLabel}
                            className="relative flex h-8 items-center gap-1 rounded-full px-1 text-muted-foreground data-[active=true]:text-primary"
                            data-active={p.crossfadeSeconds > 0}
                        >
                            <Blend aria-hidden="true" className="size-4 shrink-0" />
                            <AppSelect
                                data-player-crossfade
                                aria-label={t('Crossfade duration', 'مدت محو تدریجی')}
                                size="sm"
                                side="top"
                                align="end"
                                className="h-7 w-22 gap-1 px-2 text-xs text-foreground"
                                value={String(p.crossfadeSeconds)}
                                onValueChange={(val) => p.setCrossfadeSeconds(Number(val))}
                                options={CROSSFADE_OPTIONS.map((sec) => ({
                                    value: String(sec),
                                    label: sec === 0 ? t('Off', 'خاموش') : t(`${sec}s`, `${sec} ثانیه`),
                                }))}
                            />
                        </div>
                    </div>
                </div>
                <div className="flex shrink-0 items-center">
                    <div className="me-2 hidden w-28 @min-[55rem]:block">{volume}</div>
                    {onOpenNowPlaying && (
                        <>
                            <Button
                                size="icon"
                                variant="ghost"
                                className={`${icon} hidden @min-[50rem]:inline-flex`}
                                aria-label={t('Lyrics & story', 'متن شعر و معرفی‌نامه')}
                                title={t('Lyrics & story', 'متن شعر و معرفی‌نامه')}
                                disabled={!track}
                                onClick={() => onOpenNowPlaying('story')}
                            >
                                <BookOpen className="size-4" />
                            </Button>
                            <Button
                                size="icon"
                                variant="ghost"
                                className={icon}
                                aria-label={t('Full-screen Now Playing', 'نمای کامل پخش')}
                                title={t('Full-screen Now Playing', 'نمای کامل پخش')}
                                disabled={!track}
                                onClick={() => onOpenNowPlaying('lyrics')}
                            >
                                <Maximize2 className="size-3.5" />
                            </Button>
                        </>
                    )}
                    {onFocusCurrent && (
                        <Button
                            size="icon"
                            variant="ghost"
                            className={icon}
                            data-focus-current-track
                            aria-label={t('Current track', 'قطعه فعلی')}
                            title={t('Current track', 'قطعه فعلی')}
                            disabled={!track}
                            onClick={onFocusCurrent}
                        >
                            <LocateFixed className="size-4" />
                        </Button>
                    )}
                    <Button
                        ref={queueButton}
                        size="icon"
                        variant="ghost"
                        fx="pop"
                        className={icon}
                        aria-label={t('Queue', 'صف پخش')}
                        title={t('Queue', 'صف پخش')}
                        aria-expanded={panel === 'queue'}
                        disabled={!track}
                        onClick={() => setPanel(panel === 'queue' ? null : 'queue')}
                    >
                        <ListMusic />
                    </Button>
                    <Button
                        ref={settingsButton}
                        size="icon"
                        variant="ghost"
                        fx="pop"
                        className={icon}
                        aria-label={t('Player options', 'تنظیمات پخش')}
                        title={t('Player options', 'تنظیمات پخش')}
                        aria-expanded={panel === 'player'}
                        disabled={!track}
                        onClick={() => setPanel(panel === 'player' ? null : 'player')}
                    >
                        <AudioWaveform />
                    </Button>
                </div>
            </div>
            {p.error && track && (
                <div className="px-3 pb-1.5">
                    <PlaybackError key={track.source} source={track.source} locale={locale} onRetry={p.togglePlay} />
                </div>
            )}
            {track && p.panel && (
                <section
                    ref={panelRoot}
                    tabIndex={-1}
                    aria-label={
                        p.panel === 'queue' ? t('Playback queue', 'صف پخش') : t('Player options', 'تنظیمات پخش')
                    }
                    className="absolute end-2 bottom-full z-40 mb-2 max-h-[min(26rem,54dvh)] w-[min(24rem,calc(100%-1rem))] space-y-2 overflow-y-auto overscroll-contain rounded-2xl border bg-popover p-3 text-popover-foreground shadow-xl outline-none"
                >
                    <div className="sticky -top-3 z-10 flex items-center justify-between gap-2 bg-popover">
                        <h2 className="text-sm font-semibold">
                            {p.panel === 'queue' ? t('Playback queue', 'صف پخش') : t('Player options', 'تنظیمات پخش')}
                        </h2>
                        <Button
                            size="icon"
                            variant="ghost"
                            aria-label={t('Close panel', 'بستن پنل')}
                            onClick={() => {
                                setPanel(null);
                                (panel === 'queue' ? queueButton : settingsButton).current?.focus();
                            }}
                        >
                            <X />
                        </Button>
                    </div>
                    {p.panel === 'queue' ? (
                        <ul className="divide-y rounded-md border">
                            {p.queue.map((item) => (
                                <li key={item.id}>
                                    <button
                                        className="flex w-full min-w-0 items-center gap-2 p-2 text-start hover:bg-accent aria-current:bg-primary/10 focus-visible:outline-2 focus-visible:outline-ring"
                                        aria-current={item.id === track.id || undefined}
                                        onClick={() => (item.id === track.id ? p.togglePlay() : p.select(item))}
                                    >
                                        <Artwork
                                            source={item.artwork}
                                            seed={item.album || item.artist || item.title}
                                            className="size-8"
                                        />
                                        <span className="min-w-0 flex-1 truncate text-sm">
                                            {item.title}
                                            <span className="block truncate text-xs text-muted-foreground">
                                                {item.artist}
                                            </span>
                                        </span>
                                        {item.id === track.id && <Music2 className="size-4 shrink-0" />}
                                        <bdi className="text-xs text-muted-foreground">{timeLabel(item.duration)}</bdi>
                                    </button>
                                </li>
                            ))}
                        </ul>
                    ) : (
                        <>
                            <div className="@min-[55rem]:hidden">{volume}</div>
                            <div className="grid grid-cols-3 gap-1.5">
                                {modes.map(([mode, label]) => (
                                    <button
                                        type="button"
                                        key={mode}
                                        data-visualizer-mode={mode}
                                        aria-pressed={p.visualizerPrefs.mode === mode}
                                        className="flex min-w-0 flex-col items-center gap-1 rounded-xl border px-2 py-2 text-xs text-muted-foreground hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring aria-pressed:border-primary/50 aria-pressed:bg-primary/5 aria-pressed:font-semibold aria-pressed:text-primary"
                                        onClick={() => {
                                            p.updateVisualizerPrefs({ mode });
                                            setWaveError(false);
                                            if (mode !== 'off') void p.enableWaveform().then((ok) => setWaveError(!ok));
                                        }}
                                    >
                                        <WaveSample mode={mode} />
                                        {label}
                                    </button>
                                ))}
                            </div>
                            {waveError && (
                                <p role="status" className="text-xs text-muted-foreground">
                                    {t('Visualizer unavailable', 'نمایشگر موج در دسترس نیست')}
                                </p>
                            )}

                            <Button
                                size="sm"
                                variant="ghost"
                                data-wave-settings
                                aria-expanded={advanced}
                                className="w-full justify-between text-muted-foreground"
                                onClick={() => setAdvanced(!advanced)}
                            >
                                {t('Advanced waveform settings', 'تنظیمات پیشرفتهٔ موج صدا')}
                                {advanced ? <ChevronUp /> : <ChevronDown />}
                            </Button>
                            {advanced && (
                                <div className="flex flex-wrap items-center justify-between gap-2 rounded-lg bg-muted/50 p-2 text-xs">
                                    <div className="flex items-center gap-1.5 text-muted-foreground">
                                        <span>FFT</span>
                                        <AppSelect
                                            data-visualizer-fft
                                            aria-label={t('Visualizer FFT size', 'اندازه FFT نمایشگر')}
                                            size="sm"
                                            side="top"
                                            className="h-7 w-20 px-2 text-xs text-foreground"
                                            value={String(p.visualizerPrefs.fftSize)}
                                            onValueChange={(val) =>
                                                p.updateVisualizerPrefs({
                                                    fftSize: Number(val) as 512 | 1024 | 2048,
                                                })
                                            }
                                            options={FFT_OPTIONS.map((size) => ({
                                                value: String(size),
                                                label: String(size),
                                            }))}
                                        />
                                    </div>
                                    <label className="flex min-w-32 items-center gap-1.5 text-muted-foreground">
                                        <span>{t('Smoothing', 'نرمی')}</span>
                                        <input
                                            type="range"
                                            dir="ltr"
                                            className="w-20 accent-primary"
                                            min={0.1}
                                            max={0.95}
                                            step={0.05}
                                            value={p.visualizerPrefs.smoothing}
                                            onChange={(e) =>
                                                p.updateVisualizerPrefs({
                                                    smoothing: Number(e.target.value),
                                                })
                                            }
                                        />
                                    </label>
                                </div>
                            )}
                            <div className="flex flex-wrap items-center justify-end gap-1 border-t pt-2">
                                <Button size="sm" variant="ghost" onClick={p.reset}>
                                    <X />
                                    {t('Stop and close', 'توقف و بستن')}
                                </Button>
                            </div>
                        </>
                    )}
                </section>
            )}
        </div>
    );
}
