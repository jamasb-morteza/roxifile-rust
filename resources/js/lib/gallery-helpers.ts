export type GalleryExifSummary = {
    width: number | null;
    height: number | null;
    orientation: number | null;
    taken_at_unix: string | null;
    camera_make: string | null;
    camera_model: string | null;
    lens_model: string | null;
    iso: number | null;
    f_number: number | null;
    exposure_time: string | null;
    focal_length_mm: number | null;
    gps_latitude: number | null;
    gps_longitude: number | null;
};

export type GalleryItemSummary = {
    id: string;
    name: string;
    mime_type: string;
    size_bytes: string;
    favorite: boolean;
    created_at_unix: string;
    taken_at_unix?: string | null;
    current_version?: number;
    sha256?: string;
    preview_url: string;
    download_url: string;
    exif?: GalleryExifSummary | null;
    album_ids?: string[];
};

export type GalleryAlbumSummary = {
    id: string;
    name: string;
    description: string;
    cover_file_id: string | null;
    cover_preview_url: string | null;
    item_count: number;
    created_at_unix: string;
    updated_at_unix: string;
};

export type GalleryDateGroup<T extends GalleryItemSummary = GalleryItemSummary> = {
    key: string;
    items: T[];
};

export type GalleryDensity = 'cozy' | 'compact';

export function normalizeGalleryDensity(value: unknown, fallback: GalleryDensity = 'cozy'): GalleryDensity {
    return value === 'compact' || value === 'cozy' ? value : fallback;
}

function parsePositiveUnix(raw: string | null | undefined): number | null {
    if (!raw) return null;
    const secs = Number(raw);
    if (!Number.isFinite(secs) || secs <= 0) return null;
    return secs;
}

export function galleryItemTimestamp(item: Pick<GalleryItemSummary, 'taken_at_unix' | 'created_at_unix'>): {
    unix: string | null;
    source: 'captured' | 'added';
} {
    if (parsePositiveUnix(item.taken_at_unix) !== null) {
        return { unix: item.taken_at_unix ?? null, source: 'captured' };
    }
    return {
        unix: parsePositiveUnix(item.created_at_unix) !== null ? item.created_at_unix : null,
        source: 'added',
    };
}

export function galleryDayKey(unixSeconds: string | null | undefined): string | null {
    const secs = parsePositiveUnix(unixSeconds);
    if (secs === null) return null;
    return new Date(secs * 1000).toISOString().slice(0, 10);
}

export function galleryMonthKey(unixSeconds: string | null | undefined): string | null {
    const day = galleryDayKey(unixSeconds);
    return day ? day.slice(0, 7) : null;
}

export function groupGalleryItemsByDate<T extends GalleryItemSummary>(items: readonly T[]): GalleryDateGroup<T>[] {
    const groups = new Map<string, T[]>();
    for (const item of items) {
        const { unix } = galleryItemTimestamp(item);
        const key = galleryDayKey(unix) ?? 'unknown';
        const bucket = groups.get(key);
        if (bucket) bucket.push(item);
        else groups.set(key, [item]);
    }
    return [...groups.entries()]
        .sort(([a], [b]) => {
            if (a === b) return 0;
            if (a === 'unknown') return 1;
            if (b === 'unknown') return -1;
            return b.localeCompare(a);
        })
        .map(([key, grouped]) => ({ key, items: grouped }));
}

export function formatGalleryDayHeading(dayKey: string, locale: string): string {
    if (dayKey === 'unknown' || !/^\d{4}-\d{2}-\d{2}$/.test(dayKey)) {
        return locale === 'fa' ? 'تاریخ نامشخص' : 'Unknown date';
    }
    const date = new Date(`${dayKey}T00:00:00Z`);
    if (!Number.isFinite(date.getTime())) {
        return locale === 'fa' ? 'تاریخ نامشخص' : 'Unknown date';
    }
    return new Intl.DateTimeFormat(locale === 'fa' ? 'fa-IR' : 'en-US', {
        dateStyle: 'long',
        timeZone: 'UTC',
    }).format(date);
}

export function formatExifCamera(exif: GalleryExifSummary | null | undefined): string | null {
    if (!exif) return null;
    const make = exif.camera_make?.trim() || '';
    const model = exif.camera_model?.trim() || '';
    if (!make && !model) return null;
    if (!make) return model;
    if (!model) return make;
    if (model.toLowerCase().startsWith(make.toLowerCase())) return model;
    return `${make} ${model}`;
}

export function formatExifExposure(exif: GalleryExifSummary | null | undefined): string | null {
    if (!exif) return null;
    const parts: string[] = [];
    if (typeof exif.f_number === 'number' && Number.isFinite(exif.f_number) && exif.f_number > 0) {
        parts.push(`f/${exif.f_number}`);
    }
    if (exif.exposure_time?.trim()) {
        parts.push(exif.exposure_time.trim());
    }
    if (typeof exif.iso === 'number' && Number.isFinite(exif.iso) && exif.iso > 0) {
        parts.push(`ISO ${exif.iso}`);
    }
    if (typeof exif.focal_length_mm === 'number' && Number.isFinite(exif.focal_length_mm) && exif.focal_length_mm > 0) {
        parts.push(`${exif.focal_length_mm} mm`);
    }
    return parts.length > 0 ? parts.join(' · ') : null;
}

export function formatExifDimensions(exif: GalleryExifSummary | null | undefined): string | null {
    if (!exif || !exif.width || !exif.height || exif.width <= 0 || exif.height <= 0) return null;
    return `${exif.width} × ${exif.height}`;
}

export function formatExifCoordinates(exif: GalleryExifSummary | null | undefined): string | null {
    if (
        !exif ||
        typeof exif.gps_latitude !== 'number' ||
        typeof exif.gps_longitude !== 'number' ||
        !Number.isFinite(exif.gps_latitude) ||
        !Number.isFinite(exif.gps_longitude)
    ) {
        return null;
    }
    return `${exif.gps_latitude.toFixed(5)}, ${exif.gps_longitude.toFixed(5)}`;
}
