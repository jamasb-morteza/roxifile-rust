import { useCallback, useEffect, useRef, useState } from 'react';
import { watchStoragePlayback } from '../../lib/playback-feedback';
import { nextTrack, shuffleQueue, type MusicTrack, type RepeatMode } from './player-state';

export function useMusicPlayer() {
    const audio = useRef<HTMLAudioElement>(null);
    const graph = useRef<{ context: AudioContext; analyser: AnalyserNode } | null>(null);
    const sequence = useRef(0);
    const [track, setTrack] = useState<MusicTrack | null>(null);
    const [queue, setQueue] = useState<MusicTrack[]>([]);
    const original = useRef<MusicTrack[]>([]);
    const [playing, setPlaying] = useState(false);
    const [loading, setLoading] = useState(false);
    const [error, setError] = useState(false);
    const [position, setPosition] = useState(0);
    const [duration, setDuration] = useState<number | null>(null);
    const [volume, setVolume] = useState(0.7);
    const [repeat, setRepeat] = useState<RepeatMode>('off');
    const [shuffle, setShuffle] = useState(false);
    const [panel, setPanel] = useState<'queue' | 'player' | null>(null);
    const [analyser, setAnalyser] = useState<AnalyserNode | null>(null);

    const source = track?.source;
    useEffect(() => {
        if (!source || !audio.current) return;
        return watchStoragePlayback(audio.current, source);
    }, [source]);

    const reset = useCallback(() => {
        sequence.current++;
        const element = audio.current;
        if (element) {
            element.pause();
            element.removeAttribute('src');
            element.load();
        }
        setTrack(null);
        setQueue([]);
        original.current = [];
        setPlaying(false);
        setLoading(false);
        setError(false);
        setPosition(0);
        setDuration(null);
        setPanel(null);
        setRepeat('off');
        setShuffle(false);
    }, []);
    useEffect(() => {
        const element = audio.current;
        const clear = () => reset();
        const scopeChanged = (event: StorageEvent) => {
            if (
                event.key === null ||
                event.key === 'roxifile.offline-owner.v1' ||
                event.key === 'roxifile.offline-epoch.v1'
            )
                reset();
        };
        window.addEventListener('roxifile:offline-owner-change', clear);
        window.addEventListener('pagehide', clear);
        window.addEventListener('storage', scopeChanged);
        return () => {
            window.removeEventListener('roxifile:offline-owner-change', clear);
            window.removeEventListener('pagehide', clear);
            window.removeEventListener('storage', scopeChanged);
            sequence.current++;
            if (element) {
                element.pause();
                element.removeAttribute('src');
                element.load();
            }
            if (graph.current) {
                void graph.current.context.close().catch(() => {});
                graph.current = null;
            }
        };
    }, [reset]);
    const play = useCallback((element: HTMLAudioElement, token: number) => {
        if (graph.current?.context.state === 'suspended') void graph.current.context.resume().catch(() => {});
        void element.play().catch((err) => {
            if (err instanceof DOMException && err.name === 'AbortError') return;
            if (sequence.current === token) {
                setPlaying(false);
                setLoading(false);
                setError(true);
            }
        });
    }, []);
    const select = useCallback(
        (item: MusicTrack, items?: readonly MusicTrack[]) => {
            const element = audio.current;
            if (!element) return;
            if (items) {
                const unique = [...new Map(items.map((t) => [t.id, t])).values()];
                const base = unique.some((t) => t.id === item.id) ? unique : [item, ...unique];
                original.current = base;
                const byId = new Map(base.map((t) => [t.id, t]));
                const order = shuffle ? shuffleQueue([...byId.keys()], item.id).map((id) => byId.get(id)!) : base;
                setQueue(order);
            }
            const token = ++sequence.current;
            element.pause();
            setTrack(item);
            setPosition(0);
            setDuration(null);
            setError(false);
            setLoading(true);
            setPlaying(false);
            element.src = item.source;
            element.volume = volume;
            play(element, token);
        },
        [play, shuffle, volume],
    );
    function step(direction: 1 | -1, ended = false) {
        if (!track) return;
        const id = nextTrack(
            queue.map((t) => t.id),
            track.id,
            direction,
            repeat,
            ended,
        );
        const item = queue.find((t) => t.id === id);
        if (item) select(item);
        else {
            setPlaying(false);
            setLoading(false);
        }
    }
    const togglePlay = useCallback(() => {
        const element = audio.current;
        if (!element || !track) return;
        if (error || element.error) {
            select(track);
            return;
        }
        if (!element.paused) {
            element.pause();
            return;
        }
        setError(false);
        setLoading(true);
        play(element, sequence.current);
    }, [track, error, select, play]);
    function seek(value: number) {
        const element = audio.current;
        if (!element || !Number.isFinite(element.duration) || !Number.isFinite(value)) return;
        element.currentTime = Math.max(0, Math.min(element.duration, value));
        setPosition(element.currentTime);
    }
    function changeVolume(value: number) {
        if (!Number.isFinite(value)) return;
        const next = Math.max(0, Math.min(1, value));
        if (audio.current) audio.current.volume = next;
        setVolume(next);
    }
    function toggleShuffle() {
        if (!track) return;
        if (shuffle) setQueue(original.current);
        else {
            const byId = new Map(original.current.map((t) => [t.id, t]));
            setQueue(shuffleQueue([...byId.keys()], track.id).map((id) => byId.get(id)!));
        }
        setShuffle(!shuffle);
    }
    async function enableWaveform() {
        const element = audio.current;
        if (!element || typeof AudioContext === 'undefined') return false;
        try {
            if (!graph.current) {
                const context = new AudioContext();
                const node = context.createMediaElementSource(element);
                const analyser = context.createAnalyser();
                analyser.fftSize = 1024;
                node.connect(analyser);
                analyser.connect(context.destination);
                graph.current = { context, analyser };
            }
            await graph.current.context.resume();
            setAnalyser(graph.current.analyser);
            return true;
        } catch {
            return false;
        }
    }
    // Read authoritative media events rather than estimating playback time.
    const events = {
        onPlaying: () => {
            setPlaying(true);
            setLoading(false);
            setError(false);
        },
        onPause: () => {
            if (!audio.current?.paused) return;
            setPlaying(false);
            setLoading(false);
        },
        onWaiting: () => {
            if (audio.current && !audio.current.paused) setLoading(true);
        },
        onLoadedMetadata: () => {
            const d = audio.current?.duration;
            setDuration(d !== undefined && Number.isFinite(d) ? d : null);
        },
        onTimeUpdate: () => setPosition(audio.current?.currentTime ?? 0),
        onEnded: () => step(1, true),
        onError: () => {
            if (audio.current?.getAttribute('src')) {
                setPlaying(false);
                setLoading(false);
                setError(true);
            }
        },
    };
    return {
        audio,
        track,
        queue,
        playing,
        loading,
        error,
        position,
        duration,
        volume,
        repeat,
        shuffle,
        panel,
        analyser,
        events,
        select,
        togglePlay,
        seek,
        step,
        changeVolume,
        toggleShuffle,
        setPanel,
        enableWaveform,
        cycleRepeat: () => setRepeat((v) => (v === 'off' ? 'all' : v === 'all' ? 'one' : 'off')),
        reset,
    };
}
export type MusicPlayer = ReturnType<typeof useMusicPlayer>;
