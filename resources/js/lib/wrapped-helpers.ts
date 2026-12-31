export interface WrappedStatItem {
    label: string;
    sublabel: string | null;
    plays: number;
}

export interface ListeningWrappedSummary {
    period_kind: 'monthly' | 'yearly';
    year: number;
    month: number | null;
    period_label: string;
    total_plays: number;
    total_listened_seconds: number;
    total_listened_minutes: number;
    unique_tracks: number;
    completion_rate_pct: number;
    peak_hour_utc: number | null;
    excluded_protected_count: number;
    top_artists: WrappedStatItem[];
    top_genres: WrappedStatItem[];
    top_tracks: WrappedStatItem[];
    card_svg: string;
}

export function buildWrappedShareText(wrapped: ListeningWrappedSummary, locale: 'en' | 'fa'): string {
    const topArtist = wrapped.top_artists[0]?.label;
    if (locale === 'fa') {
        const artistPart = topArtist ? ` · هنرمند برتر: ${topArtist}` : '';
        return `مرور شنیداری RoxiFile (${wrapped.period_label}): ${wrapped.total_plays} پخش، ${wrapped.total_listened_minutes} دقیقه${artistPart}`;
    }
    const artistPart = topArtist ? ` · Top artist: ${topArtist}` : '';
    return `RoxiFile Listening Wrapped (${wrapped.period_label}): ${wrapped.total_plays} plays, ${wrapped.total_listened_minutes} min${artistPart}`;
}

export function svgToDataImageUrl(svg: string): string {
    return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;
}

export function wrappedDownloadFilename(wrapped: ListeningWrappedSummary): string {
    const suffix = wrapped.month ? `${wrapped.year}-${String(wrapped.month).padStart(2, '0')}` : `${wrapped.year}`;
    return `roxifile-wrapped-${suffix}.svg`;
}
