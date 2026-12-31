import { Link, router, usePage } from '@inertiajs/react';
import {
    BarChart3,
    BookOpen,
    ChevronUp,
    CircleHelp,
    Clock,
    Folder,
    HardDrive,
    HardDriveDownload,
    Image as ImageIcon,
    Images,
    ListMusic,
    LogOut,
    Menu,
    Music,
    Plus,
    Radio,
    RefreshCw,
    Search,
    Settings,
    Share2,
    ShieldCheck,
    Sparkles,
    Star,
    Tag,
    Trash2,
    UserRound,
    Users,
    Video,
    WifiOff,
    X,
    type LucideIcon,
} from 'lucide-react';
import { useCallback, useEffect, useRef, useState, type MouseEvent, type ReactNode } from 'react';
import {
    Breadcrumb,
    BreadcrumbList,
    BreadcrumbItem,
    BreadcrumbPage,
    BreadcrumbSeparator,
} from '../components/ui/breadcrumb';
import { SidebarGroup, SidebarGroupLabel, SidebarMenu, SidebarMenuItem } from '../components/ui/sidebar';
import { Button } from '../components/ui/button';
import { Spinner } from '../components/ui/spinner';
import { MusicPlayback } from '../components/music/MusicPlayback';
import TransferManager from '../components/transfers/TransferManager';
import { TransferHistoryHostProvider } from '../components/transfers/TransferHistoryContext';
import { NavigationGuard } from './navigation-guard';
import { workspaces, type Workspace } from './workspaces';
import { useLocale } from '../lib/ui-preferences';
import AppearanceControls from '../components/account/AppearanceControls';
import BrandMark from '../components/account/BrandMark';
import { CommandPalette } from '../components/navigation/CommandPalette';
import { SidebarStorageMeter } from '../components/navigation/SidebarStorageMeter';
import { OnboardingGuide } from '../components/onboarding/OnboardingGuide';
import { OPEN_ONBOARDING_EVENT } from '../components/onboarding/onboarding-state';
import { TelegramWarningPopover } from '../components/telegram/TelegramWarningPopover';
import { Avatar, AvatarFallback } from '../components/ui/avatar';
import { IconBadge, type IconTone } from '../components/ui/icon-badge';
import { SegmentedControl, SegmentedControlItem } from '../components/ui/segmented-control';
import { toast } from '@ui-sdk/react/toast';
import { Toaster } from '../components/ui/sonner';
import { formatRouteAnnouncement } from '../lib/a11y';
import { clearCatalogClipboard } from '../lib/catalog-clipboard';
import { clearOfflineSessionOnLogout } from '../lib/offline-files';
import { PWA_UPDATE_EVENT } from '../lib/pwa-shell';
import {
    computeResizedSidebarWidth,
    DEFAULT_SIDEBAR_WIDTH,
    MAX_SIDEBAR_WIDTH,
    MIN_SIDEBAR_WIDTH,
    nextSidebarWidthForKey,
    readStoredSidebarWidth,
    writeStoredSidebarWidth,
} from '../lib/panel-resize';

import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuTrigger,
} from '../components/ui/dropdown-menu';

export type ShellLink = {
    href: string;
    label: string;
    icon: LucideIcon;
    active: boolean;
    tone?: IconTone;
    group?: 'primary' | 'organize' | 'connect';
};

export default function AppShell({
    children,
    player,
    registry = workspaces,
    workspaceNavigation,
}: {
    children: ReactNode;
    player?: ReactNode;
    registry?: readonly Workspace[];
    workspaceNavigation?: (workspace: Workspace, pageUrl: string, locale: 'en' | 'fa') => ShellLink[] | undefined;
}) {
    const page = usePage<{
        directory?: string | null;
        trash?: boolean;
        collection?: string | null;
        administrator?: boolean;
        profileName?: string | null;
        playbackOwner?: string | null;
        offline_shell?: boolean;
    }>();
    const locale = useLocale();
    const isOfflineShell = page.props.offline_shell === true;
    const [isOnline, setIsOnline] = useState<boolean>(() =>
        typeof navigator === 'undefined' ? true : navigator.onLine !== false,
    );
    const nav = useRef<HTMLDialogElement>(null);
    const [drawerContainer, setDrawerContainer] = useState<HTMLDialogElement | null>(null);
    const setDrawer = useCallback((element: HTMLDialogElement | null) => {
        nav.current = element;
        setDrawerContainer(element);
    }, []);
    const trigger = useRef<HTMLButtonElement>(null);
    const [mobileOpen, setMobileOpen] = useState(false);
    const [commandOpen, setCommandOpen] = useState(false);
    const [signingOut, setSigningOut] = useState(false);
    const [pendingHref, setPendingHref] = useState<string | null>(null);
    const [navigationBlocked, setNavigationBlocked] = useState(false);
    const [onboardingSummary, setOnboardingSummary] = useState({ completed: 0, total: 4, loaded: false });
    const [sidebarWidth, setSidebarWidth] = useState<number>(() => readStoredSidebarWidth());
    const [resizing, setResizing] = useState(false);
    useEffect(() => {
        writeStoredSidebarWidth(sidebarWidth);
    }, [sidebarWidth]);
    const workspace = registry.find((item) => item.owns(page.component)) ?? registry[0];
    const WorkspaceIcon = workspace.icon;
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const inFiles = page.component === 'Files/Index';
    const pageQuery = new URLSearchParams(page.url.split('#')[0].split('?')[1]);
    const historyRouteActive =
        page.component === 'Auth/AccountSettings' &&
        ['history', 'reports', 'transfers'].includes(pageQuery.get('section') ?? pageQuery.get('tab') ?? '');
    const direction = locale === 'fa' ? 'rtl' : 'ltr';
    const fileLinks: ShellLink[] = [
        {
            href: '/files',
            label: t('My files', 'فایل‌های من'),
            icon: Folder,
            tone: 'amber',
            group: 'primary',
            active: inFiles && !page.props.trash && !page.props.collection,
        },
        {
            href: '/files?collection=recent',
            label: t('Recent additions', 'فایل‌های اخیر'),
            icon: Clock,
            tone: 'sky',
            group: 'primary',
            active: inFiles && page.props.collection === 'recent',
        },
        {
            href: '/files?collection=favorites',
            label: t('Favorites', 'علاقه‌مندی‌ها'),
            icon: Star,
            tone: 'amber',
            group: 'primary',
            active: inFiles && page.props.collection === 'favorites',
        },
        {
            href: '/offline',
            label: t('Offline', 'آفلاین'),
            icon: HardDriveDownload,
            tone: 'emerald',
            group: 'primary',
            active: page.component === 'Offline/Index',
        },
        {
            href: '/search',
            label: t('Search', 'جستجو'),
            icon: Search,
            tone: 'indigo',
            group: 'organize',
            active: page.component === 'Search/Index',
        },
        {
            href: '/tags/explorer',
            label: t('Tags', 'برچسب‌ها'),
            icon: Tag,
            tone: 'violet',
            group: 'organize',
            active: page.component === 'Tags/Index',
        },
        {
            href: '/sharing',
            label: t('Sharing', 'اشتراک‌گذاری'),
            icon: Share2,
            tone: 'emerald',
            group: 'connect',
            active: page.component === 'Sharing/Index',
        },
        {
            href: '/sharing/workspaces',
            label: t('Workspaces', 'فضاهای کاری'),
            icon: Users,
            tone: 'teal',
            group: 'connect',
            active: page.component === 'Workspaces/Index',
        },
        {
            href: '/storage-network',
            label: t('Storage network', 'شبکه ذخیره‌سازی'),
            icon: HardDrive,
            tone: 'sky',
            group: 'connect',
            active: page.component === 'StorageNetwork/Index',
        },
        {
            href: '/files?trash=1&trash_scope=all',
            label: t('Trash', 'سطل زباله'),
            icon: Trash2,
            tone: 'rose',
            group: 'primary',
            active: inFiles && page.props.trash === true,
        },
    ];
    if (page.props.administrator) {
        fileLinks.push({
            href: '/admin',
            label: t('Administration', 'مدیریت سیستم'),
            icon: ShieldCheck,
            tone: 'orange',
            group: 'connect',
            active: page.component.startsWith('Admin/'),
        });
    }
    const musicView = new URLSearchParams(page.url.split('?')[1]).get('view');
    const musicLinks: ShellLink[] = [
        {
            href: '/music',
            label: t('Library', 'کتابخانه'),
            icon: Music,
            tone: 'violet',
            active: page.component === 'Music/Index' && !musicView,
        },
        {
            href: '/music?view=favorites',
            label: t('Favorites', 'علاقه‌مندی‌ها'),
            icon: Star,
            tone: 'amber',
            active: page.component === 'Music/Index' && musicView === 'favorites',
        },
        {
            href: '/music?view=recent',
            label: t('Recently played', 'پخش‌های اخیر'),
            icon: Clock,
            tone: 'sky',
            active: page.component === 'Music/Index' && musicView === 'recent',
        },
        {
            href: '/music?view=offline',
            label: t('Offline', 'آفلاین'),
            icon: HardDriveDownload,
            tone: 'emerald',
            active: page.component === 'Music/Index' && musicView === 'offline',
        },
        {
            href: '/music?view=playlists',
            label: t('Playlists', 'لیست‌های پخش'),
            icon: ListMusic,
            tone: 'indigo',
            active: page.component === 'Music/Index' && musicView === 'playlists',
        },
        {
            href: '/music?view=stats',
            label: t('Listening stats', 'آمار پخش'),
            icon: BarChart3,
            tone: 'emerald',
            active: page.component === 'Music/Index' && musicView === 'stats',
        },
        {
            href: '/music?view=showcase',
            label: t('Music guide', 'معرفی موسیقی'),
            icon: BookOpen,
            tone: 'amber',
            active: page.component === 'Music/Index' && musicView === 'showcase',
        },
    ];
    const galleryParams = new URLSearchParams(page.url.split('?')[1]);
    const galleryKind = galleryParams.get('kind');
    const galleryFav = galleryParams.get('favorite') === '1';
    const galleryView = galleryParams.get('view');
    const galleryAlbum = galleryParams.get('album');
    const galleryLinks: ShellLink[] = [
        {
            href: '/gallery',
            label: t('All media', 'همه رسانه‌ها'),
            icon: Images,
            tone: 'emerald',
            active:
                page.component === 'Gallery/Index' &&
                !galleryKind &&
                !galleryFav &&
                galleryView !== 'offline' &&
                galleryView !== 'albums' &&
                !galleryAlbum,
        },
        {
            href: '/gallery?view=albums',
            label: t('Albums', 'آلبوم‌ها'),
            icon: Folder,
            tone: 'amber',
            active: page.component === 'Gallery/Index' && (galleryView === 'albums' || Boolean(galleryAlbum)),
        },
        {
            href: '/gallery?kind=image',
            label: t('Photos', 'تصاویر'),
            icon: ImageIcon,
            tone: 'sky',
            active: page.component === 'Gallery/Index' && galleryKind === 'image',
        },
        {
            href: '/gallery?kind=video',
            label: t('Videos', 'ویدیوها'),
            icon: Video,
            tone: 'rose',
            active: page.component === 'Gallery/Index' && galleryKind === 'video',
        },
        {
            href: '/gallery?favorite=1',
            label: t('Favorites', 'علاقه‌مندی‌ها'),
            icon: Star,
            tone: 'amber',
            active: page.component === 'Gallery/Index' && galleryFav,
        },
        {
            href: '/gallery?view=offline',
            label: t('Offline', 'آفلاین'),
            icon: HardDriveDownload,
            tone: 'emerald',
            active: page.component === 'Gallery/Index' && galleryView === 'offline',
        },
    ];
    const defaultLinks = workspace.id === 'music' ? musicLinks : workspace.id === 'gallery' ? galleryLinks : fileLinks;
    const links = workspaceNavigation?.(workspace, page.url, locale) ?? defaultLinks;
    useEffect(() => {
        const desktop = window.matchMedia('(min-width: 64rem)');
        const closeOnDesktop = () => {
            if (desktop.matches) nav.current?.close();
        };
        desktop.addEventListener('change', closeOnDesktop);
        return () => desktop.removeEventListener('change', closeOnDesktop);
    }, []);
    useEffect(() => {
        nav.current?.close();
        setPendingHref(null);
    }, [page.url]);

    useEffect(() => {
        const stopStart = router.on('start', (event) => {
            const visit = event.detail.visit;
            if (visit.method !== 'get') return;
            const url = visit.url;
            setPendingHref(url.pathname + url.search);
        });
        const stopFinish = router.on('finish', () => {
            setPendingHref(null);
        });
        return () => {
            stopStart();
            stopFinish();
        };
    }, []);

    useEffect(() => {
        if (typeof window === 'undefined') return;
        const onOnline = () => setIsOnline(true);
        const onOffline = () => setIsOnline(false);
        window.addEventListener('online', onOnline);
        window.addEventListener('offline', onOffline);
        return () => {
            window.removeEventListener('online', onOnline);
            window.removeEventListener('offline', onOffline);
        };
    }, []);

    useEffect(() => {
        if (typeof window === 'undefined') return;
        const onUpdate = (event: Event) => {
            const detail = (event as CustomEvent<{ applyUpdate?: () => void }>).detail;
            toast(locale === 'fa' ? 'نسخه جدید RoxiFile آماده است.' : 'A newer version of RoxiFile is ready.', {
                duration: Infinity,
                action: {
                    label: locale === 'fa' ? 'به‌روزرسانی' : 'Refresh',
                    onAction: () => detail?.applyUpdate?.(),
                },
            });
        };
        window.addEventListener(PWA_UPDATE_EVENT, onUpdate);
        return () => window.removeEventListener(PWA_UPDATE_EVENT, onUpdate);
    }, [locale]);

    useEffect(() => {
        if (mobileOpen && nav.current && !nav.current.open) nav.current.showModal();
    }, [mobileOpen]);

    const currentLabel =
        links.find((link) => link.active)?.label ??
        (page.component === 'Help/Index'
            ? t('Help & guide', 'راهنما و مستندات')
            : inFiles && page.props.collection
              ? t('Matching content', 'محتوای مشابه')
              : inFiles
                ? t('My files', 'فایل‌های من')
                : t('Account', 'حساب کاربری'));

    function guardNavigation(event: MouseEvent) {
        if (navigationBlocked) event.preventDefault();
    }

    function renderLinkItem(link: ShellLink, mobile: boolean) {
        const { href, label, icon: Icon, active, tone = 'primary' } = link;
        return (
            <SidebarMenuItem key={href}>
                <Link
                    href={href}
                    aria-current={active ? 'page' : undefined}
                    aria-disabled={navigationBlocked || undefined}
                    onClick={(event) => {
                        guardNavigation(event);
                        if (!event.defaultPrevented && mobile) nav.current?.close();
                    }}
                    className="group flex items-center gap-2.5 rounded-lg px-2 py-1.5 text-[13px] font-medium text-sidebar-foreground/85 transition-all hover:bg-sidebar-accent/75 hover:text-sidebar-foreground focus-visible:outline-2 focus-visible:outline-ring aria-[current=page]:bg-primary/10 aria-[current=page]:text-foreground aria-[current=page]:shadow-2xs aria-[current=page]:ring-1 aria-[current=page]:ring-primary/25 dark:aria-[current=page]:bg-primary/18 aria-disabled:opacity-50"
                >
                    <IconBadge icon={Icon} tone={tone} size="xs" />
                    <span className="min-w-0 truncate">{label}</span>
                    {pendingHref === href && (
                        <Spinner className="ms-auto size-3.5 shrink-0 text-primary" aria-hidden="true" />
                    )}
                </Link>
            </SidebarMenuItem>
        );
    }

    function navigation(mobile = false) {
        const hasGroups = links.some((link) => link.group !== undefined);
        const sections = hasGroups
            ? (
                  [
                      [t('Files', 'فایل‌ها'), links.filter((l) => !l.group || l.group === 'primary')],
                      [t('Organize', 'دسته‌بندی'), links.filter((l) => l.group === 'organize')],
                      [t('Share & Connect', 'اشتراک و شبکه'), links.filter((l) => l.group === 'connect')],
                  ] as const
              ).filter(([, items]) => items.length > 0)
            : ([[t('Workspace', 'فضای کاری'), links]] as const);
        return (
            <nav aria-label={t('Workspace navigation', 'ناوبری فضای کاری')} className="space-y-3">
                {sections.map(([heading, sectionLinks]) => (
                    <SidebarGroup key={heading} className="p-0">
                        <SidebarGroupLabel className="h-6 px-2 text-[11px] font-medium tracking-wide text-muted-foreground/85">
                            {heading}
                        </SidebarGroupLabel>
                        <SidebarMenu className="gap-0.5">
                            {sectionLinks.map((link) => renderLinkItem(link, mobile))}
                        </SidebarMenu>
                    </SidebarGroup>
                ))}
                {workspace.id === 'music' && (
                    <SidebarGroup className="p-0">
                        <SidebarGroupLabel className="h-6 px-2 text-[11px] font-medium tracking-wide text-muted-foreground/85">
                            {t('Quick actions', 'عملیات سریع')}
                        </SidebarGroupLabel>
                        <SidebarMenu className="gap-0.5">
                            <SidebarMenuItem>
                                <button
                                    type="button"
                                    disabled={navigationBlocked}
                                    onClick={() => {
                                        if (mobile) nav.current?.close();
                                        if (page.component === 'Music/Index') {
                                            window.dispatchEvent(new Event('roxifile:music-add-audio'));
                                        } else {
                                            router.visit('/music?action=add-audio');
                                        }
                                    }}
                                    className="flex w-full items-center gap-2.5 rounded-lg px-2 py-1.5 text-start text-[13px] font-medium text-sidebar-foreground/85 transition-all hover:bg-sidebar-accent/75 hover:text-sidebar-foreground focus-visible:outline-2 focus-visible:outline-ring disabled:opacity-50"
                                >
                                    <IconBadge icon={Plus} tone="violet" size="xs" />
                                    <span className="min-w-0 truncate">{t('Add audio file', 'افزودن فایل صوتی')}</span>
                                </button>
                            </SidebarMenuItem>
                            <SidebarMenuItem>
                                <button
                                    type="button"
                                    disabled={navigationBlocked}
                                    onClick={() => {
                                        if (mobile) nav.current?.close();
                                        if (page.component === 'Music/Index') {
                                            window.dispatchEvent(new Event('roxifile:music-sync'));
                                        } else {
                                            router.visit('/music?action=sync');
                                        }
                                    }}
                                    className="flex w-full items-center gap-2.5 rounded-lg px-2 py-1.5 text-start text-[13px] font-medium text-sidebar-foreground/85 transition-all hover:bg-sidebar-accent/75 hover:text-sidebar-foreground focus-visible:outline-2 focus-visible:outline-ring disabled:opacity-50"
                                >
                                    <IconBadge icon={Radio} tone="sky" size="xs" />
                                    <span className="min-w-0 truncate">{t('Telegram sync', 'همگام‌سازی تلگرام')}</span>
                                </button>
                            </SidebarMenuItem>
                        </SidebarMenu>
                    </SidebarGroup>
                )}
            </nav>
        );
    }

    const profileInitial = page.props.profileName?.trim().charAt(0).toUpperCase();

    function profileMenu(mobile = false) {
        return (
            <div className="shrink-0 border-t border-sidebar-border/75 pt-2">
                <DropdownMenu>
                    <DropdownMenuTrigger
                        render={<Button type="button" size="sm" variant="ghost" />}
                        className="h-10 w-full justify-start gap-2.5 rounded-xl border border-sidebar-border/65 bg-card/70 px-2.5 shadow-2xs hover:bg-sidebar-accent/80"
                        aria-label={t('Profile menu', 'منوی پروفایل')}
                        disabled={navigationBlocked || signingOut}
                    >
                        <Avatar className="size-7 rounded-lg ring-1 ring-primary/20">
                            <AvatarFallback className="rounded-lg bg-primary/14 text-xs font-semibold text-primary">
                                {profileInitial || <UserRound className="size-3.5" />}
                            </AvatarFallback>
                        </Avatar>
                        <span className="min-w-0 flex-1 truncate text-start text-[13px] font-medium">
                            {page.props.profileName || t('Profile', 'پروفایل')}
                        </span>
                        {signingOut ? (
                            <Spinner className="size-3.5 shrink-0 text-primary" aria-hidden="true" />
                        ) : (
                            <ChevronUp className="size-3.5 shrink-0 text-muted-foreground" aria-hidden="true" />
                        )}
                    </DropdownMenuTrigger>
                    <DropdownMenuContent side="top" align="start" container={mobile ? drawerContainer : undefined}>
                        <DropdownMenuItem
                            onSelect={() => {
                                if (navigationBlocked) return;
                                if (page.component === 'Auth/AccountSettings') nav.current?.close();
                                else router.visit('/account');
                            }}
                        >
                            <Settings aria-hidden="true" />
                            {t('Account settings', 'تنظیمات حساب')}
                        </DropdownMenuItem>
                        <DropdownMenuItem
                            variant="destructive"
                            onSelect={() => {
                                if (navigationBlocked || signingOut) return;
                                setSigningOut(true);
                                clearCatalogClipboard();
                                void clearOfflineSessionOnLogout(page.props.playbackOwner ?? null).finally(() => {
                                    router.post(
                                        '/logout',
                                        {},
                                        {
                                            onFinish: () => setSigningOut(false),
                                        },
                                    );
                                });
                            }}
                        >
                            <LogOut aria-hidden="true" />
                            {t('Sign out', 'خروج')}
                        </DropdownMenuItem>
                    </DropdownMenuContent>
                </DropdownMenu>
            </div>
        );
    }

    if (isOfflineShell) {
        return (
            <div
                data-app-shell
                data-offline-shell
                dir={direction}
                lang={locale}
                className="relative flex h-dvh min-h-0 flex-col overflow-hidden bg-background text-foreground"
            >
                <header className="flex h-11 shrink-0 items-center justify-between gap-2 border-b border-border/75 bg-background page-gutter">
                    <span className="inline-flex items-center gap-2 text-sm font-semibold tracking-tight">
                        <BrandMark className="size-5 shrink-0" />
                        <span>RoxiFile</span>
                    </span>
                    <div className="flex items-center gap-2">
                        {isOnline ? (
                            <Button type="button" size="sm" variant="outline" onClick={() => window.location.reload()}>
                                <RefreshCw className="size-3.5" aria-hidden="true" />
                                {t('Back online — Reload', 'اتصال برقرار شد — بارگذاری')}
                            </Button>
                        ) : (
                            <span className="inline-flex items-center gap-1.5 rounded-full bg-amber-500/15 px-2.5 py-0.5 text-xs font-medium text-amber-800 dark:text-amber-200">
                                <WifiOff className="size-3.5" aria-hidden="true" />
                                {t('Offline mode', 'حالت آفلاین')}
                            </span>
                        )}
                    </div>
                </header>
                <div
                    id="shell-content"
                    data-shell-content
                    tabIndex={-1}
                    className="relative min-h-0 flex-1 overflow-auto [scrollbar-gutter:stable]"
                >
                    {children}
                </div>
                <Toaster className="bottom-4" />
            </div>
        );
    }

    return (
        <div
            data-app-shell
            dir={direction}
            lang={locale}
            className="relative flex h-dvh min-h-0 overflow-hidden bg-background text-foreground"
        >
            <a
                href="#shell-content"
                className="sr-only z-50 focus:not-sr-only focus:absolute focus:start-3 focus:top-3 focus:rounded-md focus:border focus:bg-background focus:px-3 focus:py-2 focus:text-foreground"
                onClick={(event) => {
                    event.preventDefault();
                    document.getElementById('shell-content')?.focus();
                }}
            >
                {t('Skip to content', 'رفتن به محتوا')}
            </a>
            <div role="status" aria-live="polite" aria-atomic="true" data-testid="route-announcer" className="sr-only">
                {formatRouteAnnouncement(currentLabel, t(...workspace.label), locale)}
            </div>
            <aside
                style={{ width: `${sidebarWidth}px` }}
                className="hidden min-h-0 shrink-0 flex-col border-e border-sidebar-border bg-sidebar text-sidebar-foreground lg:flex"
            >
                <div className="flex h-11 shrink-0 items-center gap-2 border-b border-sidebar-border/75 px-3">
                    <Link
                        href={workspace.href}
                        aria-disabled={navigationBlocked || undefined}
                        onClick={guardNavigation}
                        className="inline-flex min-w-0 items-center gap-2 rounded-md text-sm font-semibold tracking-tight hover:opacity-85 aria-disabled:opacity-50"
                    >
                        <BrandMark className="size-5 shrink-0" />
                        <span className="truncate">RoxiFile</span>
                    </Link>
                </div>
                <div className="relative min-h-0 flex-1 overflow-auto p-2">{navigation()}</div>
                <div className="px-2 pb-2">
                    {Boolean(page.props.playbackOwner) &&
                        !(onboardingSummary.loaded && onboardingSummary.completed >= onboardingSummary.total) && (
                            <Button
                                type="button"
                                variant="outline"
                                size="sm"
                                data-onboarding-trigger
                                disabled={navigationBlocked}
                                onClick={() => window.dispatchEvent(new Event(OPEN_ONBOARDING_EVENT))}
                                className="mb-2 h-8 w-full justify-between rounded-xl border-border/75 bg-card/70 px-2.5 text-xs font-medium shadow-2xs"
                            >
                                <span className="inline-flex min-w-0 items-center gap-1.5">
                                    <Sparkles
                                        className="size-3.5 shrink-0 text-sky-600 dark:text-sky-300"
                                        aria-hidden="true"
                                    />
                                    <span className="truncate">{t('Quick start', 'شروع سریع')}</span>
                                </span>
                                {onboardingSummary.loaded && (
                                    <span className="rounded-full bg-muted px-1.5 py-0.5 text-[10px] tabular-nums text-muted-foreground">
                                        {onboardingSummary.completed}/{onboardingSummary.total}
                                    </span>
                                )}
                            </Button>
                        )}
                    <SidebarStorageMeter disabled={navigationBlocked} />
                    <Link
                        href="/help"
                        data-sidebar-help
                        aria-current={page.component === 'Help/Index' ? 'page' : undefined}
                        aria-disabled={navigationBlocked || undefined}
                        onClick={guardNavigation}
                        className="mb-1 flex h-8 w-full items-center gap-2 rounded-xl border border-transparent px-2 text-xs font-medium text-sidebar-foreground/85 transition-all hover:bg-sidebar-accent/75 hover:text-sidebar-foreground focus-visible:outline-2 focus-visible:outline-ring aria-[current=page]:border-primary/25 aria-[current=page]:bg-primary/10 aria-[current=page]:text-foreground aria-disabled:opacity-50"
                    >
                        <IconBadge icon={CircleHelp} tone="indigo" size="xs" />
                        <span className="truncate">{t('Help', 'راهنما')}</span>
                        {pendingHref === '/help' && (
                            <Spinner className="ms-auto size-3.5 shrink-0 text-primary" aria-hidden="true" />
                        )}
                    </Link>
                    <Link
                        href="/privacy"
                        data-sidebar-privacy
                        aria-disabled={navigationBlocked || undefined}
                        onClick={guardNavigation}
                        className="mb-2 flex h-7 w-full items-center gap-2 rounded-xl border border-transparent px-2 text-[11px] font-medium text-muted-foreground transition-all hover:bg-sidebar-accent/75 hover:text-sidebar-foreground focus-visible:outline-2 focus-visible:outline-ring aria-disabled:opacity-50"
                    >
                        <ShieldCheck className="size-3.5 shrink-0" aria-hidden="true" />
                        <span className="truncate">{t('Security & privacy', 'امنیت و حریم خصوصی')}</span>
                    </Link>
                    {profileMenu()}
                </div>
            </aside>
            <div
                role="separator"
                aria-orientation="vertical"
                aria-label={t('Resize navigation sidebar', 'تغییر عرض نوار ناوبری')}
                aria-valuemin={MIN_SIDEBAR_WIDTH}
                aria-valuemax={MAX_SIDEBAR_WIDTH}
                aria-valuenow={sidebarWidth}
                tabIndex={0}
                data-testid="sidebar-resizer"
                data-resizing={resizing ? 'true' : undefined}
                onDoubleClick={() => setSidebarWidth(DEFAULT_SIDEBAR_WIDTH)}
                onKeyDown={(event) => {
                    if (nextSidebarWidthForKey(sidebarWidth, event.key, direction) !== null) {
                        event.preventDefault();
                        setSidebarWidth((current) => nextSidebarWidthForKey(current, event.key, direction) ?? current);
                    }
                }}
                onPointerDown={(event) => {
                    if (event.button !== 0) return;
                    event.preventDefault();
                    const startX = event.clientX;
                    const startWidth = sidebarWidth;
                    setResizing(true);
                    const onMove = (moveEvent: PointerEvent) => {
                        setSidebarWidth(computeResizedSidebarWidth(startWidth, moveEvent.clientX - startX, direction));
                    };
                    const onEnd = () => {
                        setResizing(false);
                        window.removeEventListener('pointermove', onMove);
                        window.removeEventListener('pointerup', onEnd);
                        window.removeEventListener('pointercancel', onEnd);
                    };
                    window.addEventListener('pointermove', onMove);
                    window.addEventListener('pointerup', onEnd);
                    window.addEventListener('pointercancel', onEnd);
                }}
                className="hidden lg:flex w-1.5 -ms-0.5 shrink-0 cursor-col-resize select-none items-center justify-center bg-transparent transition-colors hover:bg-primary/20 focus-visible:bg-primary/30 focus-visible:outline-none data-[resizing=true]:bg-primary/35"
            />
            <div className="flex min-h-0 min-w-0 flex-1 flex-col">
                <header className="flex h-11 shrink-0 items-center gap-1 min-[390px]:gap-2 border-b border-border/75 bg-background page-gutter">
                    <Button
                        ref={trigger}
                        type="button"
                        variant="ghost"
                        size="icon"
                        className="size-8 lg:hidden"
                        aria-label={t('Open navigation', 'باز کردن ناوبری')}
                        aria-haspopup="dialog"
                        onClick={() => setMobileOpen(true)}
                    >
                        <Menu aria-hidden="true" />
                    </Button>
                    <span className="inline-flex items-center gap-1.5 text-sm font-semibold tracking-tight lg:hidden">
                        <BrandMark className="size-5 shrink-0" />
                        <span className="max-[390px]:sr-only">RoxiFile</span>
                    </span>
                    {registry.length > 1 ? (
                        <SegmentedControl
                            className="shrink-0 flex-nowrap"
                            aria-label={t('Workspace', 'فضای کاری')}
                            value={workspace.id}
                            disabled={navigationBlocked}
                            onValueChange={(nextId) => {
                                const next = registry.find((item) => item.id === nextId);
                                if (next && next.id !== workspace.id) router.visit(next.href);
                            }}
                        >
                            {registry.map((item) => {
                                const ItemIcon = item.icon;
                                return (
                                    <SegmentedControlItem
                                        key={item.id}
                                        value={item.id}
                                        data-workspace-id={item.id}
                                        aria-label={t(...item.label)}
                                    >
                                        <ItemIcon className="size-3.5 shrink-0" aria-hidden="true" />
                                        <span className="hidden sm:inline">{t(...item.label)}</span>
                                    </SegmentedControlItem>
                                );
                            })}
                        </SegmentedControl>
                    ) : (
                        <span
                            aria-label={t('Active workspace', 'فضای کاری فعال')}
                            className="inline-flex items-center gap-1.5 rounded-lg border border-border/70 bg-muted/40 px-2 py-0.5 text-xs font-medium text-foreground/85"
                        >
                            <WorkspaceIcon className="size-3.5 text-primary" aria-hidden="true" />
                            {t(...workspace.label)}
                        </span>
                    )}
                    <div className="ms-auto flex items-center gap-2">
                        {page.props.playbackOwner && <TelegramWarningPopover variant="header" locale={locale} />}
                        <Button
                            type="button"
                            variant="outline"
                            size="sm"
                            disabled={navigationBlocked}
                            onClick={() => setCommandOpen(true)}
                            aria-label={t('Quick command search', 'دسترسی و جستجوی سریع')}
                            className="h-8 gap-1.5 px-2.5 text-xs text-muted-foreground"
                        >
                            <Search className="size-3.5" aria-hidden="true" />
                            <span className="hidden md:inline">{t('Quick jump…', 'دسترسی سریع…')}</span>
                            <kbd className="hidden rounded border border-border/80 bg-muted/60 px-1 py-0.5 font-mono text-[10px] sm:inline">
                                ⌘K
                            </kbd>
                        </Button>
                        <AppearanceControls />
                    </div>
                </header>
                <div
                    data-shell-breadcrumb
                    className="shrink-0 overflow-hidden border-b border-border/50 bg-muted/20 [scrollbar-gutter:stable]"
                >
                    <Breadcrumb className="workspace-frame py-1.5" aria-label={t('Page path', 'مسیر صفحه')}>
                        <BreadcrumbList className="text-xs">
                            <BreadcrumbItem>
                                <Link
                                    href={workspace.href}
                                    aria-disabled={navigationBlocked || undefined}
                                    onClick={guardNavigation}
                                    className="text-muted-foreground hover:text-foreground aria-disabled:opacity-50"
                                >
                                    {t(...workspace.label)}
                                </Link>
                            </BreadcrumbItem>
                            <BreadcrumbSeparator className="rtl:rotate-180" />
                            <BreadcrumbItem>
                                <BreadcrumbPage className="font-medium text-foreground">{currentLabel}</BreadcrumbPage>
                            </BreadcrumbItem>
                        </BreadcrumbList>
                    </Breadcrumb>
                </div>
                <TransferHistoryHostProvider historyRouteActive={historyRouteActive}>
                    <MusicPlayback
                        locale={locale}
                        ownerKey={page.props.playbackOwner ?? null}
                        player={player}
                        key={page.props.playbackOwner ?? 'guest'}
                    >
                        {!isOnline && (
                            <div
                                data-offline-banner
                                role="status"
                                className="flex shrink-0 flex-wrap items-center justify-between gap-2 border-b border-amber-500/30 bg-amber-500/12 px-3 py-1.5 text-xs text-amber-950 dark:text-amber-100"
                            >
                                <span className="inline-flex items-center gap-1.5 font-medium">
                                    <WifiOff className="size-3.5 shrink-0" aria-hidden="true" />
                                    {t(
                                        'You are offline — saved files remain available.',
                                        'اینترنت قطع است — فایل‌های آفلاین شما همچنان در دسترس‌اند.',
                                    )}
                                </span>
                                {page.component !== 'Offline/Index' && (
                                    <Link
                                        href="/offline"
                                        className="font-semibold underline underline-offset-2 hover:opacity-85"
                                    >
                                        {t('Open Offline files', 'باز کردن فایل‌های آفلاین')}
                                    </Link>
                                )}
                            </div>
                        )}
                        <div
                            id="shell-content"
                            data-shell-content
                            tabIndex={-1}
                            className="relative min-h-0 flex-1 overflow-auto [scrollbar-gutter:stable]"
                            scroll-region=""
                        >
                            <NavigationGuard.Provider value={setNavigationBlocked}>
                                <div
                                    key={[
                                        page.component,
                                        page.props.collection ?? '',
                                        page.props.trash ? '1' : '0',
                                        page.props.directory ?? '',
                                    ].join(':')}
                                    className="page-enter min-h-full"
                                >
                                    {children}
                                </div>
                            </NavigationGuard.Provider>
                        </div>
                    </MusicPlayback>
                    <div data-transfer-slot className="h-0 shrink-0">
                        <TransferManager
                            directory={inFiles ? (page.props.directory ?? null) : null}
                            trash={inFiles && (page.props.trash === true || !!page.props.collection)}
                            locale={locale}
                        />
                    </div>
                </TransferHistoryHostProvider>
                <nav
                    aria-label={t('Mobile quick navigation', 'ناوبری سریع موبایل')}
                    className="flex shrink-0 items-center justify-around border-t border-border/75 bg-background/95 px-2 py-1 lg:hidden"
                >
                    <Link
                        href="/files"
                        aria-current={inFiles && !page.props.trash ? 'page' : undefined}
                        aria-disabled={navigationBlocked || undefined}
                        onClick={guardNavigation}
                        className="flex min-w-0 flex-1 flex-col items-center gap-0.5 rounded-lg px-1 py-1 text-[11px] font-medium text-muted-foreground transition-colors aria-[current=page]:text-primary"
                    >
                        <Folder className="size-4" aria-hidden="true" />
                        <span className="truncate">{t('Files', 'فایل‌ها')}</span>
                    </Link>
                    <Link
                        href="/search"
                        aria-current={page.component === 'Search/Index' ? 'page' : undefined}
                        aria-disabled={navigationBlocked || undefined}
                        onClick={guardNavigation}
                        className="flex min-w-0 flex-1 flex-col items-center gap-0.5 rounded-lg px-1 py-1 text-[11px] font-medium text-muted-foreground transition-colors aria-[current=page]:text-primary"
                    >
                        <Search className="size-4" aria-hidden="true" />
                        <span className="truncate">{t('Search', 'جستجو')}</span>
                    </Link>
                    <button
                        type="button"
                        disabled={navigationBlocked}
                        aria-label={t('Quick upload', 'آپلود سریع')}
                        onClick={() => {
                            if (typeof window !== 'undefined' && window.location.pathname === '/files') {
                                window.dispatchEvent(new CustomEvent('roxifile:quick-upload'));
                            } else {
                                router.visit('/files?action=upload');
                            }
                        }}
                        className="flex size-10 shrink-0 items-center justify-center rounded-full bg-primary text-primary-foreground shadow-sm transition-transform active:scale-95 disabled:opacity-50"
                    >
                        <Plus className="size-5" aria-hidden="true" />
                    </button>
                    <Link
                        href="/gallery"
                        aria-current={page.component === 'Gallery/Index' ? 'page' : undefined}
                        aria-disabled={navigationBlocked || undefined}
                        onClick={guardNavigation}
                        className="flex min-w-0 flex-1 flex-col items-center gap-0.5 rounded-lg px-1 py-1 text-[11px] font-medium text-muted-foreground transition-colors aria-[current=page]:text-primary"
                    >
                        <Images className="size-4" aria-hidden="true" />
                        <span className="truncate">{t('Gallery', 'گالری')}</span>
                    </Link>
                    <Link
                        href="/music"
                        aria-current={page.component === 'Music/Index' ? 'page' : undefined}
                        aria-disabled={navigationBlocked || undefined}
                        onClick={guardNavigation}
                        className="flex min-w-0 flex-1 flex-col items-center gap-0.5 rounded-lg px-1 py-1 text-[11px] font-medium text-muted-foreground transition-colors aria-[current=page]:text-primary"
                    >
                        <Music className="size-4" aria-hidden="true" />
                        <span className="truncate">{t('Music', 'موزیک')}</span>
                    </Link>
                </nav>
            </div>
            <CommandPalette
                open={commandOpen}
                onOpenChange={setCommandOpen}
                administrator={Boolean(page.props.administrator)}
                disabled={navigationBlocked}
            />
            {page.props.playbackOwner && (
                <OnboardingGuide
                    owner={page.props.playbackOwner}
                    pageComponent={page.component}
                    pageUrl={page.url}
                    onSummaryChange={setOnboardingSummary}
                />
            )}
            <Toaster side="top" align="end" />
            {mobileOpen && (
                <dialog
                    ref={setDrawer}
                    data-mobile-drawer
                    aria-modal="true"
                    aria-labelledby="shell-navigation-title"
                    onClose={() => {
                        setMobileOpen(false);
                        if (trigger.current?.getClientRects().length) trigger.current.focus();
                    }}
                    className="fixed inset-y-0 start-0 end-auto m-0 h-dvh max-h-none w-68 max-w-[85vw] overflow-hidden border-e border-sidebar-border bg-sidebar p-2.5 text-sidebar-foreground shadow-xl open:flex open:flex-col backdrop:bg-black/45"
                >
                    <div className="mb-2 flex items-center justify-between gap-2 border-b border-sidebar-border/75 px-1 pb-2">
                        <h2
                            id="shell-navigation-title"
                            className="inline-flex items-center gap-2 text-sm font-semibold"
                        >
                            <BrandMark className="size-5 shrink-0" />
                            {t('Navigation', 'ناوبری')}
                        </h2>
                        <Button
                            type="button"
                            variant="ghost"
                            size="icon"
                            className="size-8"
                            aria-label={t('Close navigation', 'بستن ناوبری')}
                            onClick={() => nav.current?.close()}
                        >
                            <X aria-hidden="true" />
                        </Button>
                    </div>
                    <div className="flex min-h-0 flex-1 flex-col gap-2">
                        <div className="relative min-h-0 flex-1 overflow-auto">{navigation(true)}</div>
                        {Boolean(page.props.playbackOwner) &&
                            !(onboardingSummary.loaded && onboardingSummary.completed >= onboardingSummary.total) && (
                                <Button
                                    type="button"
                                    variant="outline"
                                    size="sm"
                                    data-onboarding-trigger
                                    disabled={navigationBlocked}
                                    onClick={() => {
                                        nav.current?.close();
                                        window.dispatchEvent(new Event(OPEN_ONBOARDING_EVENT));
                                    }}
                                    className="h-8 w-full justify-between rounded-xl border-border/75 bg-card/70 px-2.5 text-xs font-medium shadow-2xs"
                                >
                                    <span className="inline-flex min-w-0 items-center gap-1.5">
                                        <Sparkles
                                            className="size-3.5 shrink-0 text-sky-600 dark:text-sky-300"
                                            aria-hidden="true"
                                        />
                                        <span className="truncate">{t('Quick start', 'شروع سریع')}</span>
                                    </span>
                                    {onboardingSummary.loaded && (
                                        <span className="rounded-full bg-muted px-1.5 py-0.5 text-[10px] tabular-nums text-muted-foreground">
                                            {onboardingSummary.completed}/{onboardingSummary.total}
                                        </span>
                                    )}
                                </Button>
                            )}
                        <SidebarStorageMeter disabled={navigationBlocked} onNavigate={() => nav.current?.close()} />
                        <Link
                            href="/help"
                            data-sidebar-help
                            aria-current={page.component === 'Help/Index' ? 'page' : undefined}
                            aria-disabled={navigationBlocked || undefined}
                            onClick={(event) => {
                                guardNavigation(event);
                                if (!event.defaultPrevented) nav.current?.close();
                            }}
                            className="flex h-8 w-full items-center gap-2 rounded-xl border border-transparent px-2 text-xs font-medium text-sidebar-foreground/85 transition-all hover:bg-sidebar-accent/75 hover:text-sidebar-foreground focus-visible:outline-2 focus-visible:outline-ring aria-[current=page]:border-primary/25 aria-[current=page]:bg-primary/10 aria-[current=page]:text-foreground aria-disabled:opacity-50"
                        >
                            <IconBadge icon={CircleHelp} tone="indigo" size="xs" />
                            <span className="truncate">{t('Help', 'راهنما')}</span>
                            {pendingHref === '/help' && (
                                <Spinner className="ms-auto size-3.5 shrink-0 text-primary" aria-hidden="true" />
                            )}
                        </Link>
                        {profileMenu(true)}
                    </div>
                </dialog>
            )}
        </div>
    );
}
