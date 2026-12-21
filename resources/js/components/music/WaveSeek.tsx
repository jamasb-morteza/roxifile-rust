import { useEffect, useState, type PointerEvent } from 'react';
import type { Locale } from '@/lib/catalog-ui';
import { bufferedSegments, timeLabel } from './player-state';
import type { MusicPlayer } from './useMusicPlayer';
import Waveform from './Waveform';

export function WaveSeek({ player: p, locale }: { player: MusicPlayer; locale: Locale }) {
    const fa = locale === 'fa';
    const [ranges, setRanges] = useState<ReturnType<typeof bufferedSegments>>([]);
    const [hover, setHover] = useState<number | null>(null);
    const [keyboardFocus, setKeyboardFocus] = useState(false);
    const duration = p.duration ?? 0;
    const position = Math.max(0, Math.min(p.position, duration));
    const percent = duration > 0 ? (position / duration) * 100 : 0;
    const totalBuffered = ranges.reduce((sum, range) => sum + (range.end - range.start), 0);
    const loaded = Math.min(100, Math.floor(totalBuffered * 100 + 1e-7));
    const buffered = fa ? `${loaded}٪ بافر شده` : `${loaded}% buffered`;
    const preview = hover ?? (keyboardFocus ? percent / 100 : null);
    const analyser = p.visualizerPrefs.mode === 'off' ? null : p.analyser;
    function previewPosition(event: PointerEvent<HTMLInputElement>) {
        const rect = event.currentTarget.getBoundingClientRect();
        if (rect.width) setHover(Math.max(0, Math.min(1, (event.clientX - rect.left) / rect.width)));
    }

    useEffect(() => {
        const audio = p.audio.current;
        if (!audio) return;
        const update = () => {
            const next = bufferedSegments(audio.buffered, audio.duration);
            setRanges((prev) =>
                prev.length === next.length &&
                next.every((item, i) => item.start === prev[i].start && item.end === prev[i].end)
                    ? prev
                    : next,
            );
        };
        const events = [
            'progress',
            'durationchange',
            'loadedmetadata',
            'emptied',
            'loadstart',
            'seeked',
            'timeupdate',
            'error',
        ];
        update();
        for (const name of events) audio.addEventListener(name, update);
        return () => {
            for (const name of events) audio.removeEventListener(name, update);
        };
    }, [p.audio, p.track?.source]);

    return (
        <div
            data-wave-seek
            dir="ltr"
            className="flex min-w-0 flex-1 items-center gap-1.5 text-[10px] tabular-nums text-muted-foreground @min-[44rem]:gap-2 @min-[44rem]:text-[11px]"
        >
            <span className="shrink-0 font-medium text-foreground">{timeLabel(position)}</span>
            <div className="group/seek relative flex h-8 min-w-0 flex-1 items-center rounded-md focus-within:ring-2 focus-within:ring-ring">
                {analyser && (
                    <div
                        className="pointer-events-none absolute inset-x-0 top-0 bottom-1.5"
                        style={{ maskImage: `linear-gradient(to right,black ${percent}%,rgba(0,0,0,0.5) ${percent}%)` }}
                    >
                        <Waveform
                            analyser={analyser}
                            playing={p.playing}
                            fftSize={p.visualizerPrefs.fftSize}
                            mode={p.visualizerPrefs.mode}
                            label={fa ? 'موج زنده صدا' : 'Live audio waveform'}
                        />
                    </div>
                )}
                <div
                    className={`pointer-events-none absolute inset-x-0 h-[3px] rounded-full bg-foreground/10 ${analyser ? 'bottom-1' : 'top-1/2 -translate-y-1/2'}`}
                    data-buffered-percent={loaded}
                >
                    {ranges.map((range, i) => (
                        <span
                            key={i}
                            data-buffered-range
                            className="absolute inset-y-0 rounded-full bg-sky-500/45 dark:bg-sky-300/55"
                            style={{ left: `${range.start * 100}%`, width: `${(range.end - range.start) * 100}%` }}
                        />
                    ))}
                    <span
                        className="absolute inset-y-0 left-0 rounded-full bg-primary"
                        style={{ width: `${percent}%` }}
                    />
                    <span
                        className="absolute top-1/2 size-2.5 -translate-x-1/2 -translate-y-1/2 rounded-full border-2 border-card bg-primary shadow-sm ring-1 ring-primary/40 transition-transform group-hover/seek:scale-125"
                        style={{ left: `${percent}%` }}
                    />
                    {analyser && (
                        <span
                            className="absolute bottom-full h-5 w-[2px] -translate-x-1/2 rounded-full bg-primary"
                            style={{ left: `${percent}%` }}
                        />
                    )}
                </div>
                {preview !== null && duration > 0 && (
                    <div
                        dir={fa ? 'rtl' : 'ltr'}
                        className="pointer-events-none absolute bottom-full z-20 mb-11 flex @min-[44rem]:mb-2 -translate-x-1/2 items-center gap-2 whitespace-nowrap rounded-md bg-foreground px-2 py-1 text-xs text-background shadow-md"
                        style={{ left: `clamp(min(50%, 3rem), ${preview * 100}%, max(50%, 100% - 3rem))` }}
                    >
                        <bdi dir="ltr">{timeLabel(preview * duration)}</bdi>
                        <span className="opacity-80">{buffered}</span>
                    </div>
                )}
                <input
                    type="range"
                    aria-label={fa ? 'موقعیت پخش' : 'Seek'}
                    onKeyDown={(event) => {
                        if (event.key !== 'ArrowLeft' && event.key !== 'ArrowRight') return;
                        event.preventDefault();
                        setHover(null);
                        setKeyboardFocus(true);
                        p.seek(position + (event.key === 'ArrowLeft' ? -5 : 5));
                    }}
                    aria-valuetext={`${timeLabel(position)} / ${timeLabel(p.duration)} · ${buffered}`}
                    className="absolute inset-0 m-0 size-full min-w-0 cursor-pointer opacity-0 disabled:cursor-default"
                    min={0}
                    max={duration || 1}
                    step={0.1}
                    value={position}
                    disabled={duration <= 0}
                    onFocus={(event) => setKeyboardFocus(event.currentTarget.matches(':focus-visible'))}
                    onBlur={() => setKeyboardFocus(false)}
                    onPointerDown={previewPosition}
                    onPointerMove={previewPosition}
                    onPointerCancel={() => setHover(null)}
                    onPointerLeave={() => setHover(null)}
                    onPointerUp={(e) => {
                        if (e.pointerType !== 'mouse') setHover(null);
                    }}
                    onChange={(event) => p.seek(Number(event.target.value))}
                />
            </div>
            <span className="grid shrink-0 justify-items-end leading-3.5">
                {timeLabel(p.duration)}
                {duration > 0 && loaded < 100 && (
                    <span
                        title={buffered}
                        data-buffered-label
                        className="text-[10px] font-medium text-sky-700 dark:text-sky-300"
                        aria-hidden="true"
                    >
                        {loaded}
                        {fa ? '٪' : '%'}
                    </span>
                )}
            </span>
        </div>
    );
}
