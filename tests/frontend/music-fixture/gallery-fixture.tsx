import { useMemo, useState } from 'react';
import { usePage, router } from '@inertiajs/react';
import { Folder, Heart, Image as ImageIcon, Images, Video } from 'lucide-react';
import GalleryLibrary from '../../../resources/js/components/gallery/GalleryLibrary';
import {
    updateAlbumMembers,
    type GalleryAlbum,
    type GalleryAsset,
    type GalleryView,
} from '../../../resources/js/components/gallery/gallery-state';
import { useLocale } from '../../../resources/js/lib/ui-preferences';
import type { ShellLink } from '../../../resources/js/layouts/AppShell';
import type { Workspace } from '../../../resources/js/layouts/workspaces';

export const galleryWorkspace: Workspace = {
    id: 'gallery',
    label: ['Gallery', 'گالری'],
    href: '/gallery',
    icon: Images,
    owns: (component) => component === 'GalleryFixture/Library',
};
export function galleryNavigation(url: string, locale: 'en' | 'fa'): ShellLink[] {
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const view = new URL(url, window.location.origin).searchParams.get('view') ?? 'photos';
    return [
        { href: '/gallery', label: t('Photos', 'تصاویر'), icon: ImageIcon, active: view === 'photos' },
        {
            href: '/gallery?view=albums',
            label: t('Albums', 'آلبوم‌ها'),
            icon: Images,
            active: view === 'albums' || view === 'album',
        },
        { href: '/gallery?view=videos', label: t('Videos', 'ویدیوها'), icon: Video, active: view === 'videos' },
        {
            href: '/gallery?view=favorites',
            label: t('Favorites', 'علاقه‌مندی‌ها'),
            icon: Heart,
            active: view === 'favorites',
        },
        { href: '/files', label: t('My files', 'فایل‌های من'), icon: Folder, active: false },
    ];
}
// Sample metadata belongs only to test assets, not a production catalog.
const asset = (
    id: string,
    name: string,
    date: string | null,
    addedDate: string | null,
    options: Partial<GalleryAsset> = {},
): GalleryAsset => ({
    id,
    name,
    kind: 'photo',
    mime: 'image/png',
    sizeBytes: '307200',
    captureDate: date,
    addedDate,
    thumbnail: '/gallery-media/' + id + '/thumb.png',
    source: '/gallery-media/' + id + '/original.png',
    width: 640,
    height: 480,
    ...options,
});
export const galleryAssets: GalleryAsset[] = [
    asset('1', 'Mountain light.png', '2026-12-05', '2026-12-06'),
    asset('2', 'Coastal morning.png', '2026-12-05', '2026-12-06'),
    asset('3', 'Moving patterns.mp4', '2026-12-05', '2026-12-06', {
        kind: 'video',
        mime: 'video/mp4',
        source: '/gallery-media/3/original.mp4',
        width: 320,
        height: 240,
        duration: 4,
        sizeBytes: '4096',
    }),
    asset('4', 'Forest layers.png', '2026-12-05', '2026-12-06'),
    asset('5', 'Dunes.png', '2026-12-05', '2026-12-06'),
    asset('6', 'City geometry.png', '2026-12-03', '2026-12-06'),
    asset('7', 'Water and stone.png', null, '2026-12-03'),
    asset('8', 'Evening sky.png', '2026-12-03', '2026-12-06'),
    ...Array.from({ length: 22 }, (_, i) =>
        asset(String(i + 9), 'Landscape ' + String(i + 1).padStart(2, '0') + '.png', '2026-11-18', '2026-12-06'),
    ),
    asset('31', 'Missing preview.png', null, null, {
        thumbnail: null,
        source: '/gallery-media/31/unavailable.png',
        width: undefined,
        height: undefined,
    }),
    asset('32', 'Broken preview.png', null, null, {
        thumbnail: '/gallery-media/32/unavailable.png',
        source: '/gallery-media/32/unavailable.png',
        width: undefined,
        height: undefined,
    }),
];
export function useGalleryFixture() {
    const [albums, setAlbums] = useState<GalleryAlbum[]>([
        { id: 'landscapes', name: 'Landscapes', assetIds: ['1', '2', '4', '5'] },
        { id: 'study', name: 'Visual studies', assetIds: ['6', '8', '3'] },
        { id: 'empty', name: 'Empty album', assetIds: [] },
    ]);
    const [favorites, setFavorites] = useState<string[]>(['1', '7']);
    return {
        albums,
        favorites,
        onFavorite: (id: string) =>
            setFavorites((old) => (old.includes(id) ? old.filter((x) => x !== id) : [...old, id])),
        onAlbumMembership: (id: string, ids: readonly string[], action: 'add' | 'remove') =>
            setAlbums((old) => old.map((a) => (a.id === id ? updateAlbumMembers(a, ids, action) : a))),
    };
}
export function GalleryFixture({ state }: { state: ReturnType<typeof useGalleryFixture> }) {
    const page = usePage<{
        view: GalleryView;
        albumId?: string;
        fixtureStatus?: 'loading' | 'error' | 'ready';
        sizes?: Record<string, string>;
    }>();
    const locale = useLocale();
    const [retried, setRetried] = useState(false);
    const assets = useMemo(
        () => galleryAssets.map((asset) => ({ ...asset, sizeBytes: page.props.sizes?.[asset.id] ?? asset.sizeBytes })),
        [page.props.sizes],
    );
    return (
        <GalleryLibrary
            key={page.url}
            assets={assets}
            {...state}
            view={page.props.view}
            albumId={page.props.albumId}
            locale={locale}
            status={retried ? 'ready' : (page.props.fixtureStatus ?? 'ready')}
            onRetry={() => setRetried(true)}
            onOpenAlbum={(id) => router.visit('/gallery?view=album&album=' + encodeURIComponent(id))}
            downloadHref={(item) => (item.id === '31' || item.id === '32' ? undefined : item.source + '?attachment=1')}
        />
    );
}
