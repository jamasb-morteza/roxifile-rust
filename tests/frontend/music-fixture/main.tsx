// Design fixture only. Never imported by resources/js/app.tsx or the Rust route registry.
import '../../../resources/css/app.css';
import { createInertiaApp, usePage } from '@inertiajs/react';
import { createRoot } from 'react-dom/client';
import { createContext, useContext, useEffect, useState, type ReactNode } from 'react';
import { Clock, Disc3, Folder, Heart, ListMusic, Music2, UserRound } from 'lucide-react';
import AppShell, { type ShellLink } from '../../../resources/js/layouts/AppShell';
import { workspaces, type Workspace } from '../../../resources/js/layouts/workspaces';
import { initializePreferences, useLocale } from '../../../resources/js/lib/ui-preferences';
import MusicLibrary, {
    type LibraryView,
    type MusicCollection,
} from '../../../resources/js/components/music/MusicLibrary';
import MusicPlayerBar from '../../../resources/js/components/music/MusicPlayerBar';
import { useMusicPlayer, type MusicPlayer } from '../../../resources/js/components/music/useMusicPlayer';
import type { MusicTrack } from '../../../resources/js/components/music/player-state';
import { GalleryFixture, galleryNavigation, galleryWorkspace, useGalleryFixture } from './gallery-fixture';
import { SharingFixture, sharingNavigation, useSharingFixture } from './sharing-fixture';
const tracks: MusicTrack[] = [
    {
        id: '1',
        title: 'Quiet morning',
        artist: 'Studio sample',
        album: 'First light',
        duration: 30,
        source: '/tones/1.wav',
    },
    {
        id: '2',
        title: 'Paper planes',
        artist: 'Studio sample',
        album: 'First light',
        duration: 30,
        source: '/tones/2.wav',
    },
    { id: '3', title: 'Northbound', artist: 'Field notes', album: 'Daybreak', duration: 30, source: '/tones/3.wav' },
    { id: '4', title: 'After hours', artist: 'Field notes', album: 'Daybreak', duration: 30, source: '/tones/4.wav' },
    ...Array.from({ length: 22 }, (_, i) => ({
        id: String(i + 5),
        title: 'Study ' + String(i + 1).padStart(2, '0'),
        artist: 'Studio sample',
        album: 'Studies',
        duration: 30,
        source: '/tones/' + (i + 5) + '.wav',
    })),
];
const collections: MusicCollection[] = [
    { id: 'desk', name: 'Desk mix', trackIds: ['1', '2', '3'] },
    { id: 'evening', name: 'Evening mix', trackIds: ['4', '2'] },
];
const registry: readonly Workspace[] = [
    ...workspaces.map((w) =>
        w.id === 'files'
            ? { ...w, owns: (component: string) => w.owns(component) || component.startsWith('SharingFixture/') }
            : w,
    ),
    galleryWorkspace,
    {
        id: 'music',
        label: ['Music', 'موسیقی'],
        href: '/music',
        icon: Music2,
        owns: (component) => component === 'MusicFixture/Library',
    },
];
function workspaceNavigation(workspace: Workspace, url: string, locale: 'en' | 'fa'): ShellLink[] | undefined {
    if (workspace.id === 'files') return sharingNavigation(url, locale);
    if (workspace.id === 'gallery') return galleryNavigation(url, locale);
    if (workspace.id !== 'music') return undefined;
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const query = new URL(url, window.location.origin).searchParams;
    const view = query.get('view') ?? 'all';
    return [
        { href: '/music', label: t('All tracks', 'همه قطعات'), icon: Music2, active: view === 'all' },
        { href: '/music?view=albums', label: t('Albums', 'آلبوم‌ها'), icon: Disc3, active: view === 'albums' },
        { href: '/music?view=artists', label: t('Artists', 'هنرمندان'), icon: UserRound, active: view === 'artists' },
        {
            href: '/music?view=favorites',
            label: t('Favorites', 'علاقه‌مندی‌ها'),
            icon: Heart,
            active: view === 'favorites',
        },
        {
            href: '/music?view=recent',
            label: t('Recently played', 'پخش‌شده‌های اخیر'),
            icon: Clock,
            active: view === 'recent',
        },
        ...collections.map((c) => ({
            href: '/music?view=playlist&collection=' + c.id,
            label: c.name,
            icon: ListMusic,
            active: view === 'playlist' && query.get('collection') === c.id,
        })),
        { href: '/files', label: t('My files', 'فایل‌های من'), icon: Folder, active: false },
    ];
}
const Context = createContext<{
    player: MusicPlayer;
    gallery: ReturnType<typeof useGalleryFixture>;
    sharing: ReturnType<typeof useSharingFixture>;
    favorites: string[];
    recent: string[];
    favorite: (id: string) => void;
} | null>(null);
function FixtureShell({ children }: { children: ReactNode }) {
    const player = useMusicPlayer();
    const gallery = useGalleryFixture();
    const sharing = useSharingFixture();
    const locale = useLocale();
    const [favorites, setFavorites] = useState<string[]>(['1']);
    const [recent, setRecent] = useState<string[]>([]);
    useEffect(() => {
        const id = player.track?.id;
        if (player.playing && id) setRecent((old) => [id, ...old.filter((i) => i !== id)].slice(0, 100));
    }, [player.playing, player.track?.id]);
    const favorite = (id: string) =>
        setFavorites((old) => (old.includes(id) ? old.filter((i) => i !== id) : [...old, id]));
    return (
        <Context.Provider value={{ player, favorites, recent, favorite, gallery, sharing }}>
            <AppShell
                registry={registry}
                workspaceNavigation={workspaceNavigation}
                player={<MusicPlayerBar player={player} locale={locale} />}
            >
                {children}
            </AppShell>
        </Context.Provider>
    );
}
function Library() {
    const context = useContext(Context);
    if (!context) throw new Error('Fixture shell missing');
    const page = usePage<{ view: LibraryView; collectionId?: string }>();
    const locale = useLocale();
    return (
        <MusicLibrary
            key={page.url}
            tracks={tracks}
            collections={collections}
            favorites={context.favorites}
            recent={context.recent}
            view={page.props.view}
            collectionId={page.props.collectionId}
            player={context.player}
            locale={locale}
            onFavorite={context.favorite}
        />
    );
}
function GalleryPage() {
    const context = useContext(Context);
    if (!context) throw new Error('Fixture shell missing');
    const page = usePage();
    return <GalleryFixture key={page.url} state={context.gallery} />;
}
function SharingPage() {
    const context = useContext(Context);
    if (!context) throw Error('Missing fixture');
    const page = usePage();
    return <SharingFixture key={page.url} state={context.sharing} />;
}
initializePreferences();
void createInertiaApp({
    resolve: (name) => {
        if (name === 'MusicFixture/Library') return Library;
        if (name === 'GalleryFixture/Library') return GalleryPage;
        if (name.startsWith('SharingFixture/')) return SharingPage;
        if (name === 'Files/Index')
            return import('../../../resources/js/pages/Files/Index').then((module) => module.default);
        throw new Error('Unknown fixture page ' + name);
    },
    layout: () => FixtureShell,
    setup: ({ el, App, props }) => {
        createRoot(el).render(<App {...props} />);
    },
});
