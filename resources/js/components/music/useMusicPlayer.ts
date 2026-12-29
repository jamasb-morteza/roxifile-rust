import { useCallback, useEffect, useRef, useState } from 'react';
import {
    clearPlaybackResume,
    computeCrossfadeGains,
    DEFAULT_VISUALIZER_PREFERENCES,
    EQUALIZER_BAND_FREQUENCIES,
    EQUALIZER_PRESETS,
    loadEqualizerPreset,
    loadPlaybackResume,
    loadVisualizerPreferences,
    saveEqualizerPreset,
    savePlaybackResume,
    saveVisualizerPreferences,
    syncMediaSession,
    parsePlaybackSyncEvent,
    type EqualizerPresetId,
    type MediaSessionLike,
    type VisualizerPreferences,
} from '../../lib/media-player-engine';
import { isOfflineMusicSupported, readVerifiedOfflineTrackBlob } from '../../lib/offline-music';
import { watchStoragePlayback } from '../../lib/playback-feedback';
import { nextTrack, shuffleQueue, type MusicTrack, type RepeatMode } from './player-state';

export type PlayEventReport = {
    track: MusicTrack;
    listenedSeconds: number;
    completed: boolean;
    skipped: boolean;
};

export type UseMusicPlayerOptions = {
    ownerKey?: string | null;
    onPlayReport?: (report: PlayEventReport) => void;
};

const OWNER_EVENT = 'roxifile:offline-owner-change';
export const TRACK_META_UPDATED_EVENT = 'roxifile:music-track-updated';

export type TrackMetaPatch = {
    favorite?: boolean;
    rating?: number | null;
    hasLyrics?: boolean;
    hasDossier?: boolean;
    commentCount?: number;
};

export type SleepTimerMode = 'off' | 'minutes' | 'end_of_track';

function safeStorage(): Storage | null {
    try {
        return typeof window !== 'undefined' ? window.localStorage : null;
    } catch {
        return null;
    }
}

export function useMusicPlayer(options?: UseMusicPlayerOptions) {
    const ownerKey = options?.ownerKey ?? null;
    const onPlayReportRef = useRef(options?.onPlayReport);
    onPlayReportRef.current = options?.onPlayReport;

    const audio = useRef<HTMLAudioElement>(null);
    const crossfadeAudio = useRef<HTMLAudioElement>(null);
    const graph = useRef<{ context: AudioContext; analyser: AnalyserNode; eqFilters: BiquadFilterNode[] } | null>(null);
    const sequence = useRef(0);
    const tabId = useRef(
        typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function'
            ? crypto.randomUUID()
            : `tab-${Math.random().toString(36).slice(2)}`,
    );
    const original = useRef<MusicTrack[]>([]);
    const pendingSeekRef = useRef<number | null>(null);
    const lastSavedAtRef = useRef(0);
    const crossfadeTimerRef = useRef<number | null>(null);
    const crossfadeActiveRef = useRef(false);
    const blobUrlRef = useRef<string | null>(null);

    const [track, setTrack] = useState<MusicTrack | null>(null);
    const [queue, setQueue] = useState<MusicTrack[]>([]);
    const [playing, setPlaying] = useState(false);
    const [playingOffline, setPlayingOffline] = useState(false);
    const [loading, setLoading] = useState(false);
    const [error, setError] = useState(false);
    const [position, setPosition] = useState(0);
    const [duration, setDuration] = useState<number | null>(null);
    const [volume, setVolume] = useState(0.7);
    const [muted, setMuted] = useState(false);
    const [repeat, setRepeat] = useState<RepeatMode>('off');
    const [shuffle, setShuffle] = useState(false);
    const [crossfadeSeconds, setCrossfadeSecondsState] = useState(0);
    const [playbackRate, setPlaybackRateState] = useState(1);
    const [eqPreset, setEqPresetState] = useState<EqualizerPresetId>(() => {
        const storage = safeStorage();
        return ownerKey && storage ? loadEqualizerPreset(storage, ownerKey) : 'flat';
    });
    const [sleepTimerMode, setSleepTimerMode] = useState<SleepTimerMode>('off');
    const [sleepTimerEndsAtMs, setSleepTimerEndsAtMs] = useState<number | null>(null);
    const [sleepTimerRemainingSeconds, setSleepTimerRemainingSeconds] = useState<number | null>(null);
    const [panel, setPanel] = useState<'queue' | 'player' | null>(null);
    const [analyser, setAnalyser] = useState<AnalyserNode | null>(null);
    const [visualizerPrefs, setVisualizerPrefs] = useState<VisualizerPreferences>(() => {
        const storage = safeStorage();
        return ownerKey && storage ? loadVisualizerPreferences(storage, ownerKey) : DEFAULT_VISUALIZER_PREFERENCES;
    });

    const trackRef = useRef<MusicTrack | null>(null);
    const queueRef = useRef<MusicTrack[]>([]);
    const playingRef = useRef(false);
    const positionRef = useRef(0);
    const durationRef = useRef<number | null>(null);
    const volumeRef = useRef(0.7);
    const mutedRef = useRef(false);
    const repeatRef = useRef<RepeatMode>('off');
    const shuffleRef = useRef(false);
    const crossfadeRef = useRef(0);
    const playbackRateRef = useRef(1);
    const eqPresetRef = useRef<EqualizerPresetId>(eqPreset);
    const sleepTimerModeRef = useRef<SleepTimerMode>('off');

    trackRef.current = track;
    queueRef.current = queue;
    playingRef.current = playing;
    positionRef.current = position;
    durationRef.current = duration;
    volumeRef.current = volume;
    mutedRef.current = muted;
    repeatRef.current = repeat;
    shuffleRef.current = shuffle;
    crossfadeRef.current = crossfadeSeconds;
    playbackRateRef.current = playbackRate;
    eqPresetRef.current = eqPreset;
    sleepTimerModeRef.current = sleepTimerMode;

    const effectiveVolume = useCallback(() => (mutedRef.current ? 0 : volumeRef.current), []);

    const persistSnapshot = useCallback(
        (overrides?: {
            track?: MusicTrack | null;
            positionSeconds?: number;
            volume?: number;
            repeat?: RepeatMode;
            shuffle?: boolean;
            crossfadeSeconds?: number;
            isPlaying?: boolean;
        }) => {
            if (!ownerKey) return;
            const storage = safeStorage();
            const current = overrides?.track !== undefined ? overrides.track : trackRef.current;
            if (!storage || !current) return;
            try {
                savePlaybackResume(storage, {
                    ownerKey,
                    trackId: current.id,
                    positionSeconds: overrides?.positionSeconds ?? positionRef.current,
                    volume: overrides?.volume ?? volumeRef.current,
                    repeat: overrides?.repeat ?? repeatRef.current,
                    shuffle: overrides?.shuffle ?? shuffleRef.current,
                    crossfadeSeconds: overrides?.crossfadeSeconds ?? crossfadeRef.current,
                    updatedAtMs: Date.now(),
                    tabId: tabId.current,
                    isPlaying: overrides?.isPlaying ?? playingRef.current,
                    track: {
                        id: current.id,
                        title: current.title,
                        artist: current.artist,
                        album: current.album,
                        duration: current.duration,
                        source: current.source,
                        ...(current.artwork ? { artwork: current.artwork } : {}),
                        ...(current.playlistId ? { playlistId: current.playlistId } : {}),
                    },
                });
                lastSavedAtRef.current = Date.now();
            } catch {
                // Ignore storage quota or private-mode errors.
            }
        },
        [ownerKey],
    );

    const cancelCrossfade = useCallback(() => {
        if (crossfadeTimerRef.current !== null) {
            window.clearInterval(crossfadeTimerRef.current);
            crossfadeTimerRef.current = null;
        }
        crossfadeActiveRef.current = false;
        const secondary = crossfadeAudio.current;
        if (secondary) {
            secondary.pause();
            secondary.removeAttribute('src');
            secondary.load();
            secondary.volume = 0;
        }
        if (audio.current) {
            audio.current.volume = volumeRef.current;
            audio.current.muted = mutedRef.current;
        }
    }, []);

    const revokeBlobUrl = useCallback(() => {
        if (blobUrlRef.current) {
            URL.revokeObjectURL(blobUrlRef.current);
            blobUrlRef.current = null;
        }
    }, []);

    const source = playingOffline ? undefined : track?.source;
    useEffect(() => {
        if (!source || !audio.current) return;
        return watchStoragePlayback(audio.current, source);
    }, [source]);

    const reset = useCallback(() => {
        sequence.current++;
        cancelCrossfade();
        revokeBlobUrl();
        pendingSeekRef.current = null;
        const element = audio.current;
        if (element) {
            element.pause();
            element.removeAttribute('src');
            element.load();
        }
        if (ownerKey) {
            const storage = safeStorage();
            if (storage) {
                try {
                    clearPlaybackResume(storage, ownerKey);
                } catch {
                    // Ignore storage errors on clear.
                }
            }
        }
        setTrack(null);
        setQueue([]);
        original.current = [];
        setPlaying(false);
        setPlayingOffline(false);
        setLoading(false);
        setError(false);
        setPosition(0);
        setDuration(null);
        setPanel(null);
        setRepeat('off');
        setShuffle(false);
        setSleepTimerMode('off');
        setSleepTimerEndsAtMs(null);
        setSleepTimerRemainingSeconds(null);
    }, [cancelCrossfade, ownerKey, revokeBlobUrl]);

    useEffect(() => {
        if (sleepTimerMode !== 'minutes' || sleepTimerEndsAtMs === null) {
            setSleepTimerRemainingSeconds(null);
            return;
        }
        const tick = () => {
            const left = Math.max(0, Math.ceil((sleepTimerEndsAtMs - Date.now()) / 1000));
            setSleepTimerRemainingSeconds(left);
            if (left <= 0) {
                cancelCrossfade();
                audio.current?.pause();
                setPlaying(false);
                setLoading(false);
                setSleepTimerMode('off');
                setSleepTimerEndsAtMs(null);
                persistSnapshot({ isPlaying: false });
            }
        };
        tick();
        const id = window.setInterval(tick, 1000);
        return () => window.clearInterval(id);
    }, [cancelCrossfade, persistSnapshot, sleepTimerEndsAtMs, sleepTimerMode]);

    useEffect(() => {
        const storage = safeStorage();
        if (!ownerKey || !storage) return;
        setVisualizerPrefs(loadVisualizerPreferences(storage, ownerKey));
        setEqPresetState(loadEqualizerPreset(storage, ownerKey));
        const snapshot = loadPlaybackResume(storage, ownerKey);
        if (!snapshot) return;
        setVolume(snapshot.volume);
        volumeRef.current = snapshot.volume;
        setRepeat(snapshot.repeat);
        repeatRef.current = snapshot.repeat;
        setShuffle(snapshot.shuffle);
        shuffleRef.current = snapshot.shuffle;
        setCrossfadeSecondsState(snapshot.crossfadeSeconds);
        crossfadeRef.current = snapshot.crossfadeSeconds;
        if (audio.current) audio.current.volume = snapshot.volume;
        if (snapshot.track) {
            const restored: MusicTrack = {
                id: snapshot.track.id,
                title: snapshot.track.title,
                artist: snapshot.track.artist,
                album: snapshot.track.album ?? '',
                duration: snapshot.track.duration ?? null,
                source: snapshot.track.source,
                ...(snapshot.track.artwork ? { artwork: snapshot.track.artwork } : {}),
                ...(snapshot.track.playlistId ? { playlistId: snapshot.track.playlistId } : {}),
            };
            original.current = [restored];
            setQueue([restored]);
            setTrack(restored);
            setPosition(snapshot.positionSeconds);
            positionRef.current = snapshot.positionSeconds;
            pendingSeekRef.current = snapshot.positionSeconds;
            if (audio.current) {
                audio.current.src = restored.source;
                audio.current.volume = snapshot.volume;
            }
        }
    }, [ownerKey]);

    useEffect(() => {
        const element = audio.current;
        const secondary = crossfadeAudio.current;
        const onOwnerClear = () => reset();
        const onPageHide = () => {
            persistSnapshot({ isPlaying: false });
            cancelCrossfade();
            element?.pause();
        };
        const onStorage = (event: StorageEvent) => {
            if (
                event.key === null ||
                event.key === 'roxifile.offline-owner.v1' ||
                event.key === 'roxifile.offline-epoch.v1'
            ) {
                reset();
                return;
            }
            if (!ownerKey) return;
            const synced = parsePlaybackSyncEvent(event.key, event.newValue, ownerKey);
            if (!synced || !synced.tabId || synced.tabId === tabId.current) return;
            setVolume(synced.volume);
            volumeRef.current = synced.volume;
            setRepeat(synced.repeat);
            repeatRef.current = synced.repeat;
            setShuffle(synced.shuffle);
            shuffleRef.current = synced.shuffle;
            setCrossfadeSecondsState(synced.crossfadeSeconds);
            crossfadeRef.current = synced.crossfadeSeconds;
            if (audio.current) audio.current.volume = synced.volume;
            if (synced.isPlaying) {
                cancelCrossfade();
                audio.current?.pause();
                setPlaying(false);
                setLoading(false);
            } else if (audio.current?.paused !== false && synced.track && synced.track.id !== trackRef.current?.id) {
                const next: MusicTrack = {
                    id: synced.track.id,
                    title: synced.track.title,
                    artist: synced.track.artist,
                    album: synced.track.album ?? '',
                    duration: synced.track.duration ?? null,
                    source: synced.track.source,
                    ...(synced.track.artwork ? { artwork: synced.track.artwork } : {}),
                    ...(synced.track.playlistId ? { playlistId: synced.track.playlistId } : {}),
                };
                revokeBlobUrl();
                setPlayingOffline(false);
                original.current = [next];
                setQueue([next]);
                setTrack(next);
                setPosition(synced.positionSeconds);
                positionRef.current = synced.positionSeconds;
                pendingSeekRef.current = synced.positionSeconds;
                if (audio.current) {
                    audio.current.src = next.source;
                    audio.current.volume = synced.volume;
                }
            }
        };
        window.addEventListener(OWNER_EVENT, onOwnerClear);
        window.addEventListener('pagehide', onPageHide);
        window.addEventListener('storage', onStorage);
        return () => {
            window.removeEventListener(OWNER_EVENT, onOwnerClear);
            window.removeEventListener('pagehide', onPageHide);
            window.removeEventListener('storage', onStorage);
            sequence.current++;
            revokeBlobUrl();
            if (crossfadeTimerRef.current !== null) {
                window.clearInterval(crossfadeTimerRef.current);
                crossfadeTimerRef.current = null;
            }
            if (element) {
                element.pause();
                element.removeAttribute('src');
                element.load();
            }
            if (secondary) {
                secondary.pause();
                secondary.removeAttribute('src');
                secondary.load();
            }
            if (graph.current) {
                void graph.current.context.close().catch(() => {});
                graph.current = null;
            }
        };
    }, [cancelCrossfade, ownerKey, persistSnapshot, reset, revokeBlobUrl]);

    const resolvePlaybackSrc = useCallback(
        async (item: MusicTrack, token: number): Promise<{ src: string; offline: boolean } | null> => {
            if (ownerKey && isOfflineMusicSupported()) {
                const cached = await readVerifiedOfflineTrackBlob(ownerKey, item.id);
                if (sequence.current !== token) return null;
                if (cached) {
                    revokeBlobUrl();
                    const url = URL.createObjectURL(cached.blob);
                    blobUrlRef.current = url;
                    return { src: url, offline: true };
                }
            }
            if (sequence.current !== token) return null;
            revokeBlobUrl();
            return { src: item.source, offline: false };
        },
        [ownerKey, revokeBlobUrl],
    );

    const enableWaveform = useCallback(async () => {
        const element = audio.current;
        if (!element || typeof AudioContext === 'undefined') return false;
        let pending: AudioContext | undefined;
        try {
            if (!graph.current) {
                // Leave native playback intact if the browser cannot activate Web Audio.
                pending = new AudioContext();
                await pending.resume();
                if (element !== audio.current || graph.current) {
                    void pending.close();
                    return Boolean(graph.current);
                }
                const node = pending.createAnalyser();
                node.fftSize = visualizerPrefs.fftSize;
                node.smoothingTimeConstant = visualizerPrefs.smoothing;
                const gains = EQUALIZER_PRESETS[eqPresetRef.current].gains;
                const eqFilters = EQUALIZER_BAND_FREQUENCIES.map((freq, idx) => {
                    const filter = pending!.createBiquadFilter();
                    filter.type =
                        idx === 0
                            ? 'lowshelf'
                            : idx === EQUALIZER_BAND_FREQUENCIES.length - 1
                              ? 'highshelf'
                              : 'peaking';
                    filter.frequency.value = freq;
                    filter.Q.value = 1.0;
                    filter.gain.value = gains[idx];
                    return filter;
                });
                for (let i = 0; i < eqFilters.length - 1; i++) {
                    eqFilters[i].connect(eqFilters[i + 1]);
                }
                eqFilters[eqFilters.length - 1].connect(node);
                node.connect(pending.destination);
                pending.createMediaElementSource(element).connect(eqFilters[0]);
                graph.current = { context: pending, analyser: node, eqFilters };
                setAnalyser(node);
                if (crossfadeAudio.current)
                    pending.createMediaElementSource(crossfadeAudio.current).connect(eqFilters[0]);
            } else {
                await graph.current.context.resume();
            }
            return true;
        } catch {
            if (pending && pending !== graph.current?.context) void pending.close().catch(() => {});
            return false;
        }
    }, [visualizerPrefs.fftSize, visualizerPrefs.smoothing]);

    const play = useCallback(
        (element: HTMLAudioElement, token: number) => {
            if (graph.current?.context.state === 'suspended' || (!graph.current && visualizerPrefs.mode !== 'off')) {
                void enableWaveform();
            }
            void element.play().catch((err) => {
                if (err instanceof DOMException && err.name === 'AbortError') return;
                if (sequence.current === token) {
                    setPlaying(false);
                    setLoading(false);
                    setError(true);
                }
            });
        },
        [enableWaveform, visualizerPrefs.mode],
    );

    const reportSkipIfNeeded = useCallback((incomingId: string) => {
        const current = trackRef.current;
        const pos = positionRef.current;
        const dur = durationRef.current;
        if (current && current.id !== incomingId && pos >= 3 && dur !== null && dur > 0 && pos < dur * 0.85) {
            onPlayReportRef.current?.({
                track: current,
                listenedSeconds: Math.max(1, Math.round(pos)),
                completed: false,
                skipped: true,
            });
        }
    }, []);

    const select = useCallback(
        (item: MusicTrack, items?: readonly MusicTrack[], options?: { skipReport?: boolean }) => {
            const element = audio.current;
            if (!element) return;
            cancelCrossfade();
            if (!options?.skipReport) reportSkipIfNeeded(item.id);
            pendingSeekRef.current = null;
            if (items) {
                const unique = [...new Map(items.map((t) => [t.id, t])).values()];
                const base = unique.some((t) => t.id === item.id) ? unique : [item, ...unique];
                original.current = base;
                const byId = new Map(base.map((t) => [t.id, t]));
                const order = shuffleRef.current
                    ? shuffleQueue([...byId.keys()], item.id).map((id) => byId.get(id)!)
                    : base;
                setQueue(order);
            }
            const token = ++sequence.current;
            element.pause();
            setTrack(item);
            setPosition(0);
            positionRef.current = 0;
            setDuration(null);
            durationRef.current = null;
            setError(false);
            setLoading(true);
            setPlaying(false);
            setPlayingOffline(false);
            persistSnapshot({ track: item, positionSeconds: 0, isPlaying: true });
            void resolvePlaybackSrc(item, token).then((resolved) => {
                if (!resolved || !audio.current || sequence.current !== token) return;
                setPlayingOffline(resolved.offline);
                audio.current.src = resolved.src;
                audio.current.volume = volumeRef.current;
                audio.current.muted = mutedRef.current;
                audio.current.playbackRate = playbackRateRef.current;
                play(audio.current, token);
            });
        },
        [cancelCrossfade, persistSnapshot, play, reportSkipIfNeeded, resolvePlaybackSrc],
    );

    const step = useCallback(
        (direction: 1 | -1, ended = false) => {
            const current = trackRef.current;
            if (!current) return;
            const id = nextTrack(
                queueRef.current.map((t) => t.id),
                current.id,
                direction,
                repeatRef.current,
                ended,
            );
            const item = queueRef.current.find((t) => t.id === id);
            if (item) select(item, undefined, { skipReport: ended });
            else {
                cancelCrossfade();
                setPlaying(false);
                setLoading(false);
                persistSnapshot({ isPlaying: false });
            }
        },
        [cancelCrossfade, persistSnapshot, select],
    );

    const togglePlay = useCallback(() => {
        const element = audio.current;
        const current = trackRef.current;
        if (!element || !current) return;
        if (error || element.error) {
            select(current, undefined, { skipReport: true });
            return;
        }
        if (!element.paused) {
            cancelCrossfade();
            element.pause();
            persistSnapshot({ isPlaying: false });
            return;
        }
        setError(false);
        setLoading(true);
        persistSnapshot({ isPlaying: true });
        if (
            !playingOffline &&
            ownerKey &&
            isOfflineMusicSupported() &&
            ((typeof navigator !== 'undefined' && navigator.onLine === false) || element.readyState === 0)
        ) {
            const token = ++sequence.current;
            void resolvePlaybackSrc(current, token).then((resolved) => {
                if (!resolved || !audio.current || sequence.current !== token) return;
                setPlayingOffline(resolved.offline);
                if (resolved.offline || audio.current.getAttribute('src') !== resolved.src) {
                    audio.current.src = resolved.src;
                }
                audio.current.volume = volumeRef.current;
                audio.current.muted = mutedRef.current;
                play(audio.current, token);
            });
            return;
        }
        play(element, sequence.current);
    }, [cancelCrossfade, error, ownerKey, persistSnapshot, play, playingOffline, resolvePlaybackSrc, select]);

    const seek = useCallback(
        (value: number) => {
            const element = audio.current;
            if (!element || !Number.isFinite(element.duration) || !Number.isFinite(value)) return;
            cancelCrossfade();
            const target = Math.max(0, Math.min(element.duration, value));
            element.currentTime = target;
            setPosition(target);
            positionRef.current = target;
            persistSnapshot({ positionSeconds: target });
        },
        [cancelCrossfade, persistSnapshot],
    );

    const changeVolume = useCallback(
        (value: number) => {
            if (!Number.isFinite(value)) return;
            const next = Math.max(0, Math.min(1, value));
            if (audio.current && !crossfadeActiveRef.current) audio.current.volume = next;
            setVolume(next);
            volumeRef.current = next;
            if (next > 0 && mutedRef.current) {
                setMuted(false);
                mutedRef.current = false;
                if (audio.current) audio.current.muted = false;
                if (crossfadeAudio.current) crossfadeAudio.current.muted = false;
            }
            persistSnapshot({ volume: next });
        },
        [persistSnapshot],
    );

    const toggleMute = useCallback(() => {
        const next = !mutedRef.current;
        setMuted(next);
        mutedRef.current = next;
        if (audio.current) audio.current.muted = next;
        if (crossfadeAudio.current) crossfadeAudio.current.muted = next;
    }, []);

    const toggleShuffle = useCallback(() => {
        const current = trackRef.current;
        if (!current) return;
        const next = !shuffleRef.current;
        if (!next) setQueue(original.current);
        else {
            const byId = new Map(original.current.map((t) => [t.id, t]));
            setQueue(shuffleQueue([...byId.keys()], current.id).map((id) => byId.get(id)!));
        }
        setShuffle(next);
        shuffleRef.current = next;
        persistSnapshot({ shuffle: next });
    }, [persistSnapshot]);

    const cycleRepeat = useCallback(() => {
        const next: RepeatMode = repeatRef.current === 'off' ? 'all' : repeatRef.current === 'all' ? 'one' : 'off';
        setRepeat(next);
        repeatRef.current = next;
        persistSnapshot({ repeat: next });
    }, [persistSnapshot]);

    const setCrossfadeSeconds = useCallback(
        (seconds: number) => {
            const next = Math.max(0, Math.min(12, Math.round(seconds)));
            if (next === 0) cancelCrossfade();
            setCrossfadeSecondsState(next);
            crossfadeRef.current = next;
            persistSnapshot({ crossfadeSeconds: next });
        },
        [cancelCrossfade, persistSnapshot],
    );

    const updateVisualizerPrefs = useCallback(
        (patch: Partial<VisualizerPreferences>) => {
            setVisualizerPrefs((prev) => {
                const next: VisualizerPreferences = {
                    mode: patch.mode ?? prev.mode,
                    fftSize: patch.fftSize ?? prev.fftSize,
                    smoothing:
                        patch.smoothing !== undefined && Number.isFinite(patch.smoothing)
                            ? Math.max(0.1, Math.min(0.95, patch.smoothing))
                            : prev.smoothing,
                    reducedMotionFallback: patch.reducedMotionFallback ?? prev.reducedMotionFallback,
                };
                if (graph.current) {
                    graph.current.analyser.fftSize = next.fftSize;
                    graph.current.analyser.smoothingTimeConstant = next.smoothing;
                }
                if (ownerKey) {
                    const storage = safeStorage();
                    if (storage) {
                        try {
                            saveVisualizerPreferences(storage, ownerKey, next);
                        } catch {
                            // Ignore storage errors.
                        }
                    }
                }
                return next;
            });
        },
        [ownerKey],
    );

    const maybeStartCrossfade = useCallback(() => {
        const cf = crossfadeRef.current;
        const current = trackRef.current;
        const primary = audio.current;
        const secondary = crossfadeAudio.current;
        const dur = durationRef.current;
        if (
            cf <= 0 ||
            !current ||
            !primary ||
            !secondary ||
            !playingRef.current ||
            repeatRef.current === 'one' ||
            crossfadeActiveRef.current ||
            dur === null ||
            dur <= cf + 1
        ) {
            return;
        }
        const remaining = dur - primary.currentTime;
        if (remaining > cf || remaining <= 0.1) return;

        const nextId = nextTrack(
            queueRef.current.map((t) => t.id),
            current.id,
            1,
            repeatRef.current,
            true,
        );
        const incoming = queueRef.current.find((t) => t.id === nextId);
        if (!incoming || incoming.id === current.id) return;

        crossfadeActiveRef.current = true;
        secondary.src = incoming.source;
        secondary.volume = 0;
        secondary.muted = mutedRef.current;
        secondary.playbackRate = playbackRateRef.current;
        const startedAt = Date.now();

        void secondary
            .play()
            .then(() => {
                if (!crossfadeActiveRef.current) return;
                crossfadeTimerRef.current = window.setInterval(() => {
                    if (!crossfadeActiveRef.current || !audio.current || !crossfadeAudio.current) {
                        cancelCrossfade();
                        return;
                    }
                    const elapsed = (Date.now() - startedAt) / 1000;
                    const gains = computeCrossfadeGains(elapsed, cf);
                    const base = effectiveVolume();
                    audio.current.volume = base * gains.outgoing;
                    crossfadeAudio.current.volume = base * gains.incoming;
                    if (elapsed >= cf) {
                        const resumePos = crossfadeAudio.current.currentTime;
                        const completedTrack = trackRef.current;
                        const completedDuration = durationRef.current;
                        if (completedTrack) {
                            onPlayReportRef.current?.({
                                track: completedTrack,
                                listenedSeconds: Math.max(
                                    1,
                                    Math.round(completedDuration || completedTrack.duration || 1),
                                ),
                                completed: true,
                                skipped: false,
                            });
                        }
                        cancelCrossfade();
                        const token = ++sequence.current;
                        pendingSeekRef.current = resumePos;
                        setTrack(incoming);
                        setPosition(resumePos);
                        positionRef.current = resumePos;
                        setDuration(null);
                        durationRef.current = null;
                        setError(false);
                        setLoading(true);
                        audio.current.src = incoming.source;
                        audio.current.volume = volumeRef.current;
                        audio.current.muted = mutedRef.current;
                        audio.current.playbackRate = playbackRateRef.current;
                        persistSnapshot({ track: incoming, positionSeconds: resumePos, isPlaying: true });
                        play(audio.current, token);
                    }
                }, 50);
            })
            .catch(() => {
                cancelCrossfade();
            });
    }, [cancelCrossfade, effectiveVolume, persistSnapshot, play]);

    useEffect(() => {
        const session = (
            typeof navigator !== 'undefined'
                ? (navigator as Navigator & { mediaSession?: MediaSessionLike }).mediaSession
                : undefined
        ) as MediaSessionLike | undefined;
        syncMediaSession(
            session,
            track
                ? {
                      title: track.title,
                      artist: track.artist,
                      album: track.album,
                      artworkUrl: track.artwork,
                  }
                : null,
            playing,
            {
                onPlay: () => {
                    if (audio.current?.paused) togglePlay();
                },
                onPause: () => {
                    if (audio.current && !audio.current.paused) togglePlay();
                },
                onPrevious: () => step(-1),
                onNext: () => step(1),
                onSeekTo: (seconds) => seek(seconds),
            },
        );
    }, [track, playing, togglePlay, step, seek]);

    useEffect(() => {
        return () => {
            const session = (
                typeof navigator !== 'undefined'
                    ? (navigator as Navigator & { mediaSession?: MediaSessionLike }).mediaSession
                    : undefined
            ) as MediaSessionLike | undefined;
            syncMediaSession(session, null, false);
        };
    }, []);

    const setPlaybackRate = useCallback((rate: number) => {
        if (!Number.isFinite(rate)) return;
        const clamped = Math.max(0.5, Math.min(2.5, Math.round(rate * 100) / 100));
        setPlaybackRateState(clamped);
        playbackRateRef.current = clamped;
        if (audio.current) audio.current.playbackRate = clamped;
        if (crossfadeAudio.current) crossfadeAudio.current.playbackRate = clamped;
    }, []);

    const setEqPreset = useCallback(
        (preset: EqualizerPresetId) => {
            setEqPresetState(preset);
            eqPresetRef.current = preset;
            const gains = EQUALIZER_PRESETS[preset].gains;
            if (graph.current) {
                graph.current.eqFilters.forEach((filter, idx) => {
                    filter.gain.value = gains[idx];
                });
            } else if (preset !== 'flat') {
                void enableWaveform();
            }
            if (ownerKey) {
                const storage = safeStorage();
                if (storage) {
                    try {
                        saveEqualizerPreset(storage, ownerKey, preset);
                    } catch {
                        // Ignore storage errors.
                    }
                }
            }
        },
        [enableWaveform, ownerKey],
    );

    const setSleepTimerMinutes = useCallback((minutes: number) => {
        if (!Number.isFinite(minutes) || minutes <= 0) {
            setSleepTimerMode('off');
            setSleepTimerEndsAtMs(null);
            setSleepTimerRemainingSeconds(null);
            return;
        }
        const mins = Math.min(240, Math.round(minutes));
        setSleepTimerMode('minutes');
        setSleepTimerEndsAtMs(Date.now() + mins * 60_000);
        setSleepTimerRemainingSeconds(mins * 60);
    }, []);

    const setSleepTimerEndOfTrack = useCallback(() => {
        setSleepTimerMode('end_of_track');
        setSleepTimerEndsAtMs(null);
        setSleepTimerRemainingSeconds(null);
    }, []);

    const playNextInQueue = useCallback((item: MusicTrack) => {
        setQueue((prev) => {
            const current = trackRef.current;
            if (!current) {
                original.current = [item];
                return [item];
            }
            if (item.id === current.id) return prev;
            const without = prev.filter((t) => t.id !== item.id);
            const idx = without.findIndex((t) => t.id === current.id);
            const next =
                idx >= 0 ? [...without.slice(0, idx + 1), item, ...without.slice(idx + 1)] : [...without, item];
            original.current = next;
            return next;
        });
    }, []);

    const removeFromQueue = useCallback((trackId: string) => {
        if (trackRef.current?.id === trackId) return;
        setQueue((prev) => {
            const next = prev.filter((t) => t.id !== trackId);
            original.current = original.current.filter((t) => t.id !== trackId);
            return next;
        });
    }, []);

    const moveInQueue = useCallback((trackId: string, direction: 'up' | 'down') => {
        setQueue((prev) => {
            const idx = prev.findIndex((t) => t.id === trackId);
            if (idx < 0) return prev;
            const swap = direction === 'up' ? idx - 1 : idx + 1;
            if (swap < 0 || swap >= prev.length) return prev;
            const next = [...prev];
            [next[idx], next[swap]] = [next[swap], next[idx]];
            original.current = next;
            return next;
        });
    }, []);

    const clearUpcomingQueue = useCallback(() => {
        const current = trackRef.current;
        if (!current) return;
        setQueue([current]);
        original.current = [current];
    }, []);

    const updateTrackMeta = useCallback((trackId: string, patch: TrackMetaPatch) => {
        setTrack((prev) => (prev && prev.id === trackId ? { ...prev, ...patch } : prev));
        setQueue((prev) => prev.map((t) => (t.id === trackId ? { ...t, ...patch } : t)));
        original.current = original.current.map((t) => (t.id === trackId ? { ...t, ...patch } : t));
        if (typeof window !== 'undefined') {
            window.dispatchEvent(new CustomEvent(TRACK_META_UPDATED_EVENT, { detail: { trackId, ...patch } }));
        }
    }, []);

    // Read authoritative media events rather than estimating playback time.
    const events = {
        onPlaying: () => {
            setPlaying(true);
            setLoading(false);
            setError(false);
            persistSnapshot({ isPlaying: true });
        },
        onPause: () => {
            if (!audio.current?.paused) return;
            setPlaying(false);
            setLoading(false);
            persistSnapshot({ isPlaying: false });
        },
        onWaiting: () => {
            if (audio.current && !audio.current.paused) setLoading(true);
        },
        onLoadedMetadata: () => {
            const element = audio.current;
            const d = element?.duration;
            const valid = d !== undefined && Number.isFinite(d) ? d : null;
            setDuration(valid);
            durationRef.current = valid;
            if (element && valid !== null && pendingSeekRef.current !== null) {
                const target = Math.max(0, Math.min(valid, pendingSeekRef.current));
                pendingSeekRef.current = null;
                element.currentTime = target;
                setPosition(target);
                positionRef.current = target;
            }
        },
        onTimeUpdate: () => {
            const currentPos = audio.current?.currentTime ?? 0;
            setPosition(currentPos);
            positionRef.current = currentPos;
            if (Date.now() - lastSavedAtRef.current >= 2000) {
                persistSnapshot({ positionSeconds: currentPos });
            }
            maybeStartCrossfade();
        },
        onEnded: () => {
            if (crossfadeActiveRef.current) return;
            const current = trackRef.current;
            if (current) {
                onPlayReportRef.current?.({
                    track: current,
                    listenedSeconds: Math.max(1, Math.round(durationRef.current || current.duration || 1)),
                    completed: true,
                    skipped: false,
                });
            }
            if (sleepTimerModeRef.current === 'end_of_track') {
                cancelCrossfade();
                setPlaying(false);
                setLoading(false);
                setSleepTimerMode('off');
                setSleepTimerEndsAtMs(null);
                persistSnapshot({ isPlaying: false });
                return;
            }
            step(1, true);
        },
        onError: () => {
            if (audio.current?.getAttribute('src')) {
                cancelCrossfade();
                setPlaying(false);
                setLoading(false);
                setError(true);
            }
        },
    };

    return {
        audio,
        crossfadeAudio,
        track,
        queue,
        playing,
        playingOffline,
        loading,
        error,
        position,
        duration,
        volume,
        muted,
        repeat,
        shuffle,
        crossfadeSeconds,
        playbackRate,
        eqPreset,
        sleepTimerMode,
        sleepTimerRemainingSeconds,
        panel,
        analyser,
        visualizerPrefs,
        events,
        select,
        togglePlay,
        seek,
        step,
        changeVolume,
        toggleMute,
        toggleShuffle,
        setCrossfadeSeconds,
        setPlaybackRate,
        setEqPreset,
        setSleepTimerMinutes,
        setSleepTimerEndOfTrack,
        playNextInQueue,
        removeFromQueue,
        moveInQueue,
        clearUpcomingQueue,
        updateTrackMeta,
        updateVisualizerPrefs,
        setPanel,
        enableWaveform,
        cycleRepeat,
        reset,
    };
}
export type MusicPlayer = ReturnType<typeof useMusicPlayer>;
