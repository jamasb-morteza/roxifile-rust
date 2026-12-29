export type MusicTrack = {
    id: string;
    title: string;
    artist: string;
    album: string;
    duration: number | null;
    source: string;
    artwork?: string;
    playlistId?: string | null;
    genre?: string;
    favorite?: boolean;
    rating?: number | null;
    hasLyrics?: boolean;
    hasDossier?: boolean;
    commentCount?: number;
};
export type RepeatMode = 'off' | 'all' | 'one';
export function nextTrack(
    queue: readonly string[],
    current: string,
    direction: 1 | -1,
    repeat: RepeatMode,
    ended = false,
): string | null {
    if (!queue.length) return null;
    if (ended && repeat === 'one' && queue.includes(current)) return current;
    const index = queue.indexOf(current);
    if (index < 0) return queue[0];
    const next = index + direction;
    if (next >= 0 && next < queue.length) return queue[next];
    return repeat === 'all' ? queue[(next + queue.length) % queue.length] : null;
}
export function timeLabel(seconds: number | null): string {
    if (seconds === null || !Number.isFinite(seconds) || seconds < 0) return '—';
    const n = Math.floor(seconds);
    return Math.floor(n / 60) + ':' + String(n % 60).padStart(2, '0');
}
export function shuffleQueue(ids: readonly string[], current: string, random = Math.random): string[] {
    const rest = ids.filter((id) => id !== current);
    for (let i = rest.length - 1; i > 0; i--) {
        const j = Math.floor(random() * (i + 1));
        [rest[i], rest[j]] = [rest[j], rest[i]];
    }
    return ids.includes(current) ? [current, ...rest] : rest;
}

export function bufferedSegments(ranges: TimeRanges, duration: number) {
    if (!Number.isFinite(duration) || duration <= 0) return [];
    const segments: { start: number; end: number }[] = [];
    for (let i = 0; i < ranges.length; i++) {
        const start = Math.max(0, ranges.start(i));
        const end = Math.min(duration, ranges.end(i));
        if (end > start) segments.push({ start: start / duration, end: end / duration });
    }
    return segments;
}
