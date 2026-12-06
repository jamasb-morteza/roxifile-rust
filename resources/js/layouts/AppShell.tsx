import { Link, router, usePage } from '@inertiajs/react';
import { Clock, Folder, Menu, Search, Settings, Star, Trash2, X, type LucideIcon } from 'lucide-react';
import { useEffect, useRef, useState, type MouseEvent, type ReactNode } from 'react';
import {
    Breadcrumb,
    BreadcrumbList,
    BreadcrumbItem,
    BreadcrumbPage,
    BreadcrumbSeparator,
} from '../components/ui/breadcrumb';
import { SidebarGroup, SidebarGroupLabel, SidebarMenu, SidebarMenuItem } from '../components/ui/sidebar';
import { Button } from '../components/ui/button';
import TransferManager from '../components/transfers/TransferManager';
import { NavigationGuard } from './navigation-guard';
import { workspaces, type Workspace } from './workspaces';
import { useLocale } from '../lib/ui-preferences';
import AppearanceControls from '../components/account/AppearanceControls';

export type ShellLink = { href: string; label: string; icon: LucideIcon; active: boolean };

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
    const page = usePage<{ directory?: string | null; trash?: boolean; collection?: string | null }>();
    const locale = useLocale();
    const nav = useRef<HTMLDialogElement>(null);
    const trigger = useRef<HTMLButtonElement>(null);
    const [mobileOpen, setMobileOpen] = useState(false);
    const [navigationBlocked, setNavigationBlocked] = useState(false);
    const workspace = registry.find((item) => item.owns(page.component)) ?? registry[0];
    const WorkspaceIcon = workspace.icon;
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const inFiles = page.component === 'Files/Index';
    const direction = locale === 'fa' ? 'rtl' : 'ltr';
    const fileLinks: ShellLink[] = [
        {
            href: '/files',
            label: t('My files', 'فایل‌های من'),
            icon: Folder,
            active: inFiles && !page.props.trash && !page.props.collection,
        },
        {
            href: '/files?collection=recent',
            label: t('Recent additions', 'فایل‌های اخیر'),
            icon: Clock,
            active: inFiles && page.props.collection === 'recent',
        },
        {
            href: '/files?collection=favorites',
            label: t('Favorites', 'علاقه‌مندی‌ها'),
            icon: Star,
            active: inFiles && page.props.collection === 'favorites',
        },
        { href: '/search', label: t('Search', 'جستجو'), icon: Search, active: page.component === 'Search/Index' },
        {
            href: '/files?trash=1&trash_scope=all',
            label: t('Trash', 'سطل زباله'),
            icon: Trash2,
            active: inFiles && page.props.trash === true,
        },
        {
            href: '/account',
            label: t('Account', 'حساب کاربری'),
            icon: Settings,
            active: page.component === 'Auth/AccountSettings',
        },
    ];
    const links = workspaceNavigation?.(workspace, page.url, locale) ?? fileLinks;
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
    }, [page.url]);

    useEffect(() => {
        if (mobileOpen && nav.current && !nav.current.open) nav.current.showModal();
    }, [mobileOpen]);

    const currentLabel =
        links.find((link) => link.active)?.label ??
        (inFiles && page.props.collection
            ? t('Matching content', 'محتوای مشابه')
            : inFiles
              ? t('My files', 'فایل‌های من')
              : t('Account', 'حساب کاربری'));

    function guardNavigation(event: MouseEvent) {
        if (navigationBlocked) event.preventDefault();
    }

    function navigation(mobile = false) {
        return (
            <nav aria-label={t('Workspace navigation', 'ناوبری فضای کاری')}>
                <SidebarGroup className="p-0">
                    <SidebarGroupLabel>{t('Workspace', 'فضای کاری')}</SidebarGroupLabel>
                    <SidebarMenu>
                        {links.map(({ href, label, icon: Icon, active }) => (
                            <SidebarMenuItem key={href}>
                                <Link
                                    href={href}
                                    aria-current={active ? 'page' : undefined}
                                    aria-disabled={navigationBlocked || undefined}
                                    onClick={(event) => {
                                        guardNavigation(event);
                                        if (!event.defaultPrevented && mobile) nav.current?.close();
                                    }}
                                    className="flex items-center gap-3 rounded-md px-3 py-2 text-sm font-medium hover:bg-sidebar-accent focus-visible:outline-2 focus-visible:outline-ring aria-[current=page]:bg-sidebar-accent aria-[current=page]:text-sidebar-accent-foreground aria-disabled:opacity-50"
                                >
                                    <Icon className="size-4 shrink-0" aria-hidden="true" />
                                    {label}
                                </Link>
                            </SidebarMenuItem>
                        ))}
                    </SidebarMenu>
                </SidebarGroup>
            </nav>
        );
    }

    return (
        <div
            data-app-shell
            dir={direction}
            lang={locale}
            className="flex h-dvh min-h-0 flex-col overflow-hidden bg-background text-foreground"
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
            <header className="flex shrink-0 flex-wrap items-center gap-2 border-b px-3 py-2 sm:px-4">
                <Button
                    ref={trigger}
                    type="button"
                    variant="ghost"
                    size="icon"
                    className="lg:hidden"
                    aria-label={t('Open navigation', 'باز کردن ناوبری')}
                    aria-haspopup="dialog"
                    onClick={() => setMobileOpen(true)}
                >
                    <Menu aria-hidden="true" />
                </Button>
                <span className="font-semibold">RoxiFile</span>
                {registry.length > 1 ? (
                    <select
                        aria-label={t('Workspace', 'فضای کاری')}
                        value={workspace.id}
                        disabled={navigationBlocked}
                        className="rounded-md border bg-background px-2 py-1.5 text-sm"
                        onChange={(event) => {
                            const next = registry.find((item) => item.id === event.target.value);
                            if (next && next.id !== workspace.id) router.visit(next.href);
                        }}
                    >
                        {registry.map((item) => (
                            <option key={item.id} value={item.id}>
                                {t(...item.label)}
                            </option>
                        ))}
                    </select>
                ) : (
                    <span
                        aria-label={t('Active workspace', 'فضای کاری فعال')}
                        className="flex items-center gap-1.5 rounded-md bg-muted px-2 py-1 text-xs font-medium"
                    >
                        <WorkspaceIcon className="size-3.5" aria-hidden="true" />
                        {t(...workspace.label)}
                    </span>
                )}
                <div className="ms-auto">
                    <AppearanceControls />
                </div>
            </header>
            <div className="flex min-h-0 flex-1">
                <aside className="hidden w-56 shrink-0 overflow-auto border-e bg-sidebar p-3 text-sidebar-foreground lg:block">
                    {navigation()}
                </aside>
                <div className="flex min-h-0 min-w-0 flex-1 flex-col">
                    <div className="shrink-0 border-b px-4 py-2">
                        <Breadcrumb aria-label={t('Page path', 'مسیر صفحه')}>
                            <BreadcrumbList>
                                <BreadcrumbItem>
                                    <Link
                                        href={workspace.href}
                                        aria-disabled={navigationBlocked || undefined}
                                        onClick={guardNavigation}
                                        className="hover:text-foreground aria-disabled:opacity-50"
                                    >
                                        {t(...workspace.label)}
                                    </Link>
                                </BreadcrumbItem>
                                <BreadcrumbSeparator className="rtl:rotate-180" />
                                <BreadcrumbItem>
                                    <BreadcrumbPage>{currentLabel}</BreadcrumbPage>
                                </BreadcrumbItem>
                            </BreadcrumbList>
                        </Breadcrumb>
                    </div>
                    <div
                        id="shell-content"
                        data-shell-content
                        tabIndex={-1}
                        className="min-h-0 flex-1 overflow-auto"
                        scroll-region=""
                    >
                        <NavigationGuard.Provider value={setNavigationBlocked}>{children}</NavigationGuard.Provider>
                    </div>
                    <div data-player-slot className="shrink-0">
                        {player}
                    </div>
                    <div data-transfer-slot className="shrink-0 border-t bg-background">
                        <TransferManager
                            directory={inFiles ? (page.props.directory ?? null) : null}
                            trash={inFiles && (page.props.trash === true || !!page.props.collection)}
                            locale={locale}
                        />
                    </div>
                </div>
            </div>
            {mobileOpen && (
                <dialog
                    ref={nav}
                    aria-labelledby="shell-navigation-title"
                    onClose={() => {
                        setMobileOpen(false);
                        if (trigger.current?.getClientRects().length) trigger.current.focus();
                    }}
                    className="fixed inset-y-0 start-0 end-auto m-0 h-dvh max-h-none w-72 max-w-[85vw] overflow-auto border-e bg-sidebar p-3 text-sidebar-foreground backdrop:bg-black/40"
                >
                    <div className="mb-4 flex items-center justify-between gap-2">
                        <h2 id="shell-navigation-title" className="font-semibold">
                            {t('Navigation', 'ناوبری')}
                        </h2>
                        <Button
                            type="button"
                            variant="ghost"
                            size="icon"
                            aria-label={t('Close navigation', 'بستن ناوبری')}
                            onClick={() => nav.current?.close()}
                        >
                            <X aria-hidden="true" />
                        </Button>
                    </div>
                    {navigation(true)}
                </dialog>
            )}
        </div>
    );
}
