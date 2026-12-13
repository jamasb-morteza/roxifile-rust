export type PlaybackSample = { buffer_ms: number; wait_ms: number };
const MAX_MS = 60_000;
const clamp = (n: number) => (Number.isFinite(n) ? Math.min(MAX_MS, Math.max(0, Math.round(n))) : 0);

export function bufferedMs(
    media: Pick<HTMLMediaElement, 'buffered' | 'currentTime' | 'duration' | 'playbackRate'>,
): number {
    for (let i = 0; i < media.buffered.length; i++) {
        const start = media.buffered.start(i);
        const end = media.buffered.end(i);
        if (start <= media.currentTime && end >= media.currentTime) {
            // A fully buffered tail cannot starve just because the song is short.
            if (Number.isFinite(media.duration) && end >= media.duration - 0.05) return MAX_MS;
            return clamp(((end - media.currentTime) / Math.max(0.1, media.playbackRate)) * 1000);
        }
    }
    return 0;
}

/** One bounded reporter per mounted native player. No listening history or retry queue. */
export function watchPlayback(
    media: HTMLAudioElement,
    report: (sample: PlaybackSample, signal: AbortSignal) => Promise<unknown>,
): () => void {
    const controller = new AbortController();
    let waitingSince: number | null = null;
    let lastWait = 0;
    let lastSent = -Infinity;
    let pending = false;
    const active = () => !media.paused && !media.ended && !media.error;
    const send = () => {
        if (!active() || pending || controller.signal.aborted) return;
        const now = performance.now();
        if (now - lastSent < 2000) return;
        lastSent = now;
        const wait = Math.max(lastWait, waitingSince === null ? 0 : now - waitingSince);
        lastWait = 0;
        pending = true;
        void report({ buffer_ms: bufferedMs(media), wait_ms: clamp(wait) }, controller.signal)
            .catch(() => undefined)
            .finally(() => {
                pending = false;
            });
    };
    const waiting = () => {
        if (!active()) return;
        waitingSince ??= performance.now();
        send();
    };
    const playing = () => {
        if (waitingSince !== null) lastWait = Math.max(lastWait, performance.now() - waitingSince);
        waitingSince = null;
        send();
    };
    // A stalled network fetch may occur while buffered audio is still playing.
    // A seek within the buffer can finish without a new playing event.
    const stalled = () => {
        if (media.readyState < 3) waiting();
    };
    const seeked = () => {
        if (active() && media.readyState >= 3) playing();
    };
    const stop = () => {
        waitingSince = null;
        lastWait = 0;
        // Don't clear a different player's lease; Redis expires this hint.
    };
    const events = [
        ['play', waiting],
        ['waiting', waiting],
        ['stalled', stalled],
        ['seeking', waiting],
        ['seeked', seeked],
        ['playing', playing],
        ['pause', stop],
        ['ended', stop],
        ['error', stop],
    ] as const;
    for (const [name, handler] of events) media.addEventListener(name, handler);
    const timer = window.setInterval(send, 4000);
    if (active()) waiting();
    return () => {
        controller.abort();
        window.clearInterval(timer);
        for (const [name, handler] of events) media.removeEventListener(name, handler);
    };
}

/** Only same-origin storage previews may emit owner-scoped pressure. */
export function feedbackPath(source: string): string | null {
    if (!/^\/files\/[1-9][0-9]*\/preview(?:\?[^#]*)?$/.test(source)) return null;
    return source.replace('/preview', '/playback-feedback');
}

export function watchStoragePlayback(media: HTMLAudioElement, source: string): () => void {
    const path = feedbackPath(source);
    if (!path) return () => {};
    const controller = new AbortController();
    let stop: (() => void) | undefined;
    // The existing server opt-in header also confirms that the preview is authorized.
    void fetch(source, { method: 'HEAD', credentials: 'same-origin', cache: 'no-store', signal: controller.signal })
        .then((response) => {
            if (
                controller.signal.aborted ||
                !response.ok ||
                response.redirected ||
                response.headers.get('X-Roxi-Music-Aware') !== '1'
            )
                return;
            stop = watchPlayback(media, async (sample, signal) => {
                const token = document.querySelector<HTMLMetaElement>('meta[name="csrf-token"]')?.content;
                if (!token || new URL(source, window.location.origin).href !== media.src) return;
                await fetch(path, {
                    method: 'POST',
                    credentials: 'same-origin',
                    headers: { 'X-CSRF-TOKEN': token, 'Content-Type': 'application/json', Accept: 'application/json' },
                    body: JSON.stringify(sample),
                    signal,
                });
            });
        })
        .catch(() => undefined);
    return () => {
        controller.abort();
        stop?.();
    };
}
