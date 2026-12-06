export type GalleryAsset = {
    id: string;
    name: string;
    kind: 'photo' | 'video';
    mime: string;
    sizeBytes: string;
    captureDate: string | null;
    addedDate: string | null;
    thumbnail: string | null;
    source: string;
    width?: number;
    height?: number;
    duration?: number;
};
export type GalleryAlbum = { id: string; name: string; assetIds: readonly string[] };
export type GalleryView = 'photos' | 'videos' | 'favorites' | 'albums' | 'album';
export type Day = { date: string | null; source: 'capture' | 'added' | 'unknown' };

export function validDay(value: string | null): value is string {
    if (!value || !/^\d{4}-\d{2}-\d{2}$/.test(value)) return false;
    const date = new Date(value + 'T00:00:00Z');
    return Number.isFinite(date.getTime()) && date.toISOString().slice(0, 10) === value;
}
export function assetDay(asset: GalleryAsset): Day {
    if (validDay(asset.captureDate)) return { date: asset.captureDate, source: 'capture' };
    if (validDay(asset.addedDate)) return { date: asset.addedDate, source: 'added' };
    return { date: null, source: 'unknown' };
}
export function groupAssets(assets: readonly GalleryAsset[]) {
    const groups = new Map<string | null, GalleryAsset[]>();
    for (const asset of assets) {
        const { date } = assetDay(asset);
        const group = groups.get(date);
        if (group) group.push(asset);
        else groups.set(date, [asset]);
    }
    return [...groups]
        .sort(([a], [b]) => (a === b ? 0 : a === null ? 1 : b === null ? -1 : b.localeCompare(a)))
        .map(([date, items]) => ({ date, items }));
}
export function dayLabel(date: string | null, locale: 'en' | 'fa') {
    return validDay(date)
        ? new Intl.DateTimeFormat(locale, { dateStyle: 'long', timeZone: 'UTC' }).format(new Date(date + 'T00:00:00Z'))
        : locale === 'fa'
          ? 'تاریخ نامشخص'
          : 'Unknown date';
}
export function filterAssets(
    assets: readonly GalleryAsset[],
    view: GalleryView,
    favorites: readonly string[],
    album: GalleryAlbum | undefined,
    query: string,
    type: 'all' | 'photo' | 'video',
    month: string,
) {
    const favored = new Set(favorites);
    const members = new Set(album?.assetIds ?? []);
    const q = query.trim().toLocaleLowerCase();
    return assets.filter((asset) => {
        if (view === 'videos' && asset.kind !== 'video') return false;
        if (view === 'favorites' && !favored.has(asset.id)) return false;
        if (view === 'album' && !members.has(asset.id)) return false;
        if (type !== 'all' && asset.kind !== type) return false;
        const day = assetDay(asset).date;
        if (month && (month === 'unknown' ? day !== null : day?.slice(0, 7) !== month)) return false;
        return !q || asset.name.toLocaleLowerCase().includes(q);
    });
}
export function adjacentAsset(assets: readonly GalleryAsset[], id: string, step: 1 | -1): GalleryAsset | undefined {
    const index = assets.findIndex((a) => a.id === id);
    return index < 0 ? undefined : assets[index + step];
}
export function updateAlbumMembers(
    album: GalleryAlbum,
    ids: readonly string[],
    action: 'add' | 'remove',
): GalleryAlbum {
    const affected = new Set(ids);
    return {
        ...album,
        assetIds:
            action === 'add'
                ? [...new Set([...album.assetIds, ...ids])]
                : album.assetIds.filter((id) => !affected.has(id)),
    };
}
