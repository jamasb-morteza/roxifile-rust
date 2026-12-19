import { useState } from 'react';
import {
    AudioWaveform,
    ChevronDown,
    ChevronUp,
    ListMusic,
    RefreshCw,
    Music2,
    Pause,
    Play,
    Repeat,
    Repeat1,
    Shuffle,
    SkipBack,
    SkipForward,
    Volume2,
    X,
} from 'lucide-react';
import { Button } from '../ui/button';
import Artwork from './Artwork';
import Waveform from './Waveform';
import { nextTrack, timeLabel } from './player-state';
import type { MusicPlayer } from './useMusicPlayer';
import type { Locale } from '../../lib/catalog-ui';

export default function MusicPlayerBar({ player: p, locale }: { player: MusicPlayer; locale: Locale }) {
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const [wave, setWave] = useState(false);
    const [waveError, setWaveError] = useState(false);
    const { track } = p;
    const ids = p.queue.map((item) => item.id);
    const canPrevious = track && nextTrack(ids, track.id, -1, p.repeat) !== null;
    const canNext = track && nextTrack(ids, track.id, 1, p.repeat) !== null;
    const rangeClass = 'min-w-0 flex-1 accent-primary focus-visible:outline-2 focus-visible:outline-ring';
    const transport = (
        <div className="flex shrink-0 items-center justify-center gap-1">
            <Button
                size="icon"
                variant="ghost"
                aria-label={t('Previous track', 'قطعه قبلی')}
                disabled={!canPrevious}
                onClick={() => p.step(-1)}
            >
                <SkipBack className="rtl:rotate-180" />
            </Button>
            <Button
                size="icon"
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
                {p.error ? <RefreshCw /> : p.playing || p.loading ? <Pause /> : <Play />}
            </Button>
            <Button
                size="icon"
                variant="ghost"
                aria-label={t('Next track', 'قطعه بعدی')}
                disabled={!canNext}
                onClick={() => p.step(1)}
            >
                <SkipForward className="rtl:rotate-180" />
            </Button>
        </div>
    );
    return (
        <div data-music-player className="min-w-0 border-t bg-background">
            <audio ref={p.audio} preload="metadata" {...p.events} />
            {track && p.panel && (
                <section
                    aria-label={p.panel === 'queue' ? t('Playback queue', 'صف پخش') : t('Now playing', 'در حال پخش')}
                    className="max-h-[22dvh] space-y-3 overflow-auto border-b p-3"
                >
                    <div className="flex items-center justify-between gap-2">
                        <h2 className="text-sm font-semibold">
                            {p.panel === 'queue' ? t('Playback queue', 'صف پخش') : t('Now playing', 'در حال پخش')}
                        </h2>
                        <Button
                            size="icon"
                            variant="ghost"
                            aria-label={t('Close panel', 'بستن پنل')}
                            onClick={() => p.setPanel(null)}
                        >
                            <X />
                        </Button>
                    </div>
                    {p.panel === 'queue' ? (
                        <ul className="divide-y rounded-md border">
                            {p.queue.map((item) => (
                                <li key={item.id}>
                                    <button
                                        className="flex w-full min-w-0 items-center gap-2 p-2 text-start hover:bg-accent focus-visible:outline-2 focus-visible:outline-ring"
                                        aria-current={item.id === track.id || undefined}
                                        onClick={() => (item.id === track.id ? p.togglePlay() : p.select(item))}
                                    >
                                        <Artwork source={item.artwork} className="size-8" />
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
                            <div className="flex flex-wrap items-center gap-2">
                                <Button size="sm" variant="ghost" onClick={p.reset}>
                                    <X />
                                    {t('Stop and close', 'توقف و بستن')}
                                </Button>
                                <Button variant="outline" size="sm" aria-pressed={p.shuffle} onClick={p.toggleShuffle}>
                                    <Shuffle />
                                    {t('Shuffle', 'تصادفی')}
                                </Button>
                                <Button
                                    variant="outline"
                                    size="sm"
                                    aria-pressed={p.repeat !== 'off'}
                                    onClick={p.cycleRepeat}
                                >
                                    {p.repeat === 'one' ? <Repeat1 /> : <Repeat />}
                                    {t('Repeat', 'تکرار')}:{' '}
                                    {p.repeat === 'one'
                                        ? t('One', 'یکی')
                                        : p.repeat === 'all'
                                          ? t('All', 'همه')
                                          : t('Off', 'خاموش')}
                                </Button>
                            </div>
                            <label className="flex items-center gap-2 text-xs">
                                <Volume2 className="size-4" />
                                {t('Volume', 'صدا')}
                                <input
                                    type="range"
                                    dir="ltr"
                                    className={rangeClass}
                                    min={0}
                                    max={1}
                                    step={0.01}
                                    value={p.volume}
                                    onChange={(e) => p.changeVolume(Number(e.target.value))}
                                />
                                <bdi>{Math.round(p.volume * 100)}%</bdi>
                            </label>
                            <Button
                                size="sm"
                                variant="ghost"
                                aria-expanded={wave}
                                onClick={() => {
                                    if (wave) {
                                        setWave(false);
                                        return;
                                    }
                                    void p.enableWaveform().then((ok) => {
                                        setWave(ok);
                                        setWaveError(!ok);
                                    });
                                }}
                            >
                                <AudioWaveform />
                                {t('Wave visualizer', 'نمایش موج صدا')}
                                {wave ? <ChevronUp /> : <ChevronDown />}
                            </Button>
                            {wave && p.analyser && (
                                <Waveform
                                    analyser={p.analyser}
                                    playing={p.playing}
                                    label={t('Live audio waveform', 'موج زنده صدا')}
                                />
                            )}
                            {waveError && (
                                <p role="status" className="text-xs text-muted-foreground">
                                    {t('Visualizer unavailable', 'نمایشگر موج در دسترس نیست')}
                                </p>
                            )}
                        </>
                    )}
                </section>
            )}
            <div className="grid min-w-0 grid-cols-[minmax(0,1fr)_auto] items-center gap-x-2 gap-y-1 px-2 py-2 sm:grid-cols-[minmax(0,1fr)_minmax(0,1.5fr)_auto] sm:gap-x-4 sm:px-4">
                <div className="flex min-w-0 items-center gap-2">
                    <Artwork source={track?.artwork} key={track?.id ?? 'empty'} />
                    <div className="min-w-0">
                        <p className="truncate text-sm font-medium">
                            {track?.title ?? t('Nothing playing', 'در حال حاضر پخشی نیست')}
                        </p>
                        <p className="truncate text-xs text-muted-foreground">
                            {track?.artist ?? t('Choose a track', 'یک قطعه انتخاب کنید')}
                        </p>
                        {p.error && track && (
                            <p role="alert" className="text-xs text-danger-text">
                                {t('Playback failed. Try again.', 'پخش ناموفق بود. دوباره تلاش کنید.')}
                            </p>
                        )}
                        {p.loading && track && (
                            <span role="status" className="text-xs text-muted-foreground">
                                {t('Loading…', 'در حال بارگذاری…')}
                            </span>
                        )}
                    </div>
                </div>
                <div className="contents sm:block">
                    {transport}
                    <div
                        className="order-last col-span-1 flex min-w-0 items-center gap-2 text-xs tabular-nums text-muted-foreground sm:order-none"
                        dir="ltr"
                    >
                        <bdi>{timeLabel(p.position)}</bdi>
                        <input
                            type="range"
                            aria-label={t('Seek', 'موقعیت پخش')}
                            className={rangeClass}
                            min={0}
                            max={p.duration ?? 1}
                            step={0.1}
                            value={Math.min(p.position, p.duration ?? 0)}
                            disabled={p.duration === null || p.duration <= 0}
                            onChange={(e) => p.seek(Number(e.target.value))}
                        />
                        <bdi>{timeLabel(p.duration)}</bdi>
                    </div>
                </div>
                <div className="order-last flex justify-end gap-1 sm:order-none sm:flex-wrap">
                    <Button
                        size="icon"
                        variant="ghost"
                        aria-label={t('Queue', 'صف پخش')}
                        aria-expanded={p.panel === 'queue'}
                        disabled={!track}
                        onClick={() => p.setPanel(p.panel === 'queue' ? null : 'queue')}
                    >
                        <ListMusic />
                    </Button>
                    <Button
                        size="icon"
                        variant="ghost"
                        aria-label={t('Player options', 'تنظیمات پخش')}
                        aria-expanded={p.panel === 'player'}
                        disabled={!track}
                        onClick={() => p.setPanel(p.panel === 'player' ? null : 'player')}
                    >
                        <ChevronUp className={p.panel === 'player' ? 'rotate-180' : ''} />
                    </Button>
                </div>
            </div>
        </div>
    );
}
