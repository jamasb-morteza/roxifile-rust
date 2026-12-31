import { router } from '@inertiajs/react';
import {
    Command,
    CommandEmpty,
    CommandGroup,
    CommandGroupLabel,
    CommandInput,
    CommandItem,
    CommandItemIcon,
    CommandItemText,
    CommandList,
} from '@ui-sdk/react/command';
import {
    Clock,
    CircleHelp,
    Folder,
    FolderPlus,
    HardDrive,
    HardDriveDownload,
    History,
    Images,
    Languages,
    Moon,
    Music,
    Search,
    Send,
    Settings,
    Share2,
    ShieldCheck,
    Smartphone,
    Sparkles,
    Star,
    Sun,
    Tag,
    Trash2,
    Upload,
    Users,
} from 'lucide-react';
import { useEffect, useState } from 'react';
import CatalogIcon from '@/components/file-manager/CatalogIcon';
import { OPEN_ONBOARDING_EVENT } from '@/components/onboarding/onboarding-state';
import { Dialog, DialogContent, DialogDescription, DialogTitle } from '@/components/ui/dialog';
import { json, type Page } from '@/lib/catalog-ui';
import { setLocale, setTheme, useLocale, useTheme } from '@/lib/ui-preferences';

type QuickEntry = {
    id: string;
    kind: 'file' | 'directory';
    name: string;
    directory_id: string | null;
    size_bytes: string | null;
    mime_type: string | null;
    trashed: boolean;
};

export function CommandPalette({
    open,
    onOpenChange,
    administrator = false,
    disabled = false,
}: {
    open: boolean;
    onOpenChange: (next: boolean) => void;
    administrator?: boolean;
    disabled?: boolean;
}) {
    const locale = useLocale();
    const theme = useTheme();
    const [query, setQuery] = useState('');
    const [liveHits, setLiveHits] = useState<QuickEntry[]>([]);
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);

    useEffect(() => {
        const onKeyDown = (event: KeyboardEvent) => {
            if (disabled) return;
            if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'k') {
                event.preventDefault();
                onOpenChange(!open);
            }
        };
        window.addEventListener('keydown', onKeyDown);
        return () => window.removeEventListener('keydown', onKeyDown);
    }, [open, onOpenChange, disabled]);

    useEffect(() => {
        if (!open) {
            setQuery('');
            setLiveHits([]);
            return;
        }
        const q = query.trim();
        if (q.length < 2) {
            setLiveHits([]);
            return;
        }
        const controller = new AbortController();
        const timer = window.setTimeout(async () => {
            try {
                const spec = JSON.stringify({
                    version: 1,
                    q,
                    mode: 'contains',
                    sort: 'updated',
                    direction: 'desc',
                });
                const res = await json<Page<QuickEntry>>('/search/results?spec=' + encodeURIComponent(spec), {
                    signal: controller.signal,
                    redirect: 'error',
                });
                if (!controller.signal.aborted) {
                    setLiveHits(res.data.slice(0, 6));
                }
            } catch {
                if (!controller.signal.aborted) setLiveHits([]);
            }
        }, 220);
        return () => {
            controller.abort();
            window.clearTimeout(timer);
        };
    }, [open, query]);

    function runAction(value: string) {
        onOpenChange(false);
        if (value === 'action:onboarding') {
            window.dispatchEvent(new Event(OPEN_ONBOARDING_EVENT));
            return;
        }
        if (value === 'action:upload') {
            if (typeof window !== 'undefined' && window.location.pathname === '/files') {
                window.dispatchEvent(new CustomEvent('roxifile:quick-upload'));
            } else {
                router.visit('/files?action=upload');
            }
            return;
        }
        if (value === 'action:new-folder') {
            if (typeof window !== 'undefined' && window.location.pathname === '/files') {
                window.dispatchEvent(new CustomEvent('roxifile:quick-new-folder'));
            } else {
                router.visit('/files?action=new-folder');
            }
            return;
        }
        if (value === 'action:pair-device') {
            router.visit('/storage-network?action=pair');
            return;
        }
        if (value === 'action:connect-telegram') {
            router.visit('/account?section=connections&action=connect');
            return;
        }
        if (value === 'action:toggle-locale') {
            setLocale(locale === 'fa' ? 'en' : 'fa');
            return;
        }
        if (value === 'action:toggle-theme') {
            setTheme(theme === 'dark' ? 'light' : 'dark');
            return;
        }
        if (value.startsWith('hit:')) {
            const payload = value.slice(4);
            const [kind, id, dirId] = payload.split(':');
            const folder = kind === 'directory' ? id : dirId;
            router.visit('/files' + (folder ? `?directory=${encodeURIComponent(folder)}` : ''));
            return;
        }
        if (value.startsWith('search:')) {
            const q = value.slice('search:'.length).trim();
            router.visit(q ? `/search?q=${encodeURIComponent(q)}` : '/search');
            return;
        }
        if (value.startsWith('/')) {
            router.visit(value);
        }
    }

    const navItems = [
        {
            value: '/files',
            label: t('My files', 'فایل‌های من'),
            keywords: ['files', 'folder', 'فایل', 'پوشه'],
            icon: Folder,
        },
        {
            value: '/files?collection=recent',
            label: t('Recent additions', 'فایل‌های اخیر'),
            keywords: ['recent', 'اخیر'],
            icon: Clock,
        },
        {
            value: '/files?collection=favorites',
            label: t('Favorites', 'علاقه‌مندی‌ها'),
            keywords: ['favorites', 'star', 'علاقه‌مندی'],
            icon: Star,
        },
        {
            value: '/offline',
            label: t('Offline files', 'فایل‌های آفلاین'),
            keywords: ['offline', 'saved', 'local', 'pin', 'آفلاین', 'ذخیره', 'محلی'],
            icon: HardDriveDownload,
        },
        {
            value: '/search',
            label: t('Search & AI Assistant', 'جستجو و دستیار هوشمند'),
            keywords: ['search', 'ai', 'ollama', 'جستجو', 'هوشمند'],
            icon: Search,
        },
        {
            value: '/tags/explorer',
            label: t('Tags explorer', 'مدیریت برچسب‌ها'),
            keywords: ['tags', 'برچسب'],
            icon: Tag,
        },
        {
            value: '/music',
            label: t('Music library', 'موزیک و کتابخانه'),
            keywords: ['music', 'audio', 'موزیک', 'آهنگ'],
            icon: Music,
        },
        {
            value: '/music?view=offline',
            label: t('Offline music', 'موسیقی آفلاین'),
            keywords: ['offline', 'music', 'saved', 'آفلاین', 'موسیقی', 'آهنگ'],
            icon: HardDriveDownload,
        },
        {
            value: '/gallery',
            label: t('Gallery media', 'گالری تصاویر و ویدیو'),
            keywords: ['gallery', 'photos', 'گالری', 'تصویر'],
            icon: Images,
        },
        {
            value: '/gallery?view=albums',
            label: t('Gallery albums', 'آلبوم‌های گالری'),
            keywords: ['albums', 'gallery', 'photos', 'آلبوم', 'گالری'],
            icon: Folder,
        },
        {
            value: '/gallery?view=offline',
            label: t('Offline gallery', 'گالری آفلاین'),
            keywords: ['offline', 'gallery', 'photos', 'آفلاین', 'گالری', 'عکس'],
            icon: HardDriveDownload,
        },
        {
            value: '/sharing',
            label: t('Sharing links & requests', 'اشتراک‌گذاری'),
            keywords: ['sharing', 'links', 'اشتراک'],
            icon: Share2,
        },
        {
            value: '/sharing/workspaces',
            label: t('Workspaces', 'فضاهای کاری'),
            keywords: ['workspaces', 'team', 'فضای کاری'],
            icon: Users,
        },
        {
            value: '/storage-network',
            label: t('Storage network & Mesh', 'شبکه ذخیره‌سازی و Mesh'),
            keywords: ['storage', 'mesh', 's3', 'qr', 'شبکه', 'ذخیره‌سازی'],
            icon: HardDrive,
        },
        {
            value: '/files?trash=1&trash_scope=all',
            label: t('Trash', 'سطل زباله'),
            keywords: ['trash', 'delete', 'زباله'],
            icon: Trash2,
        },
        {
            value: '/account?section=history',
            label: t('Transfer history & reports', 'تاریخچه و گزارشات انتقال'),
            keywords: ['history', 'reports', 'transfers', 'uploads', 'تاریخچه', 'گزارش', 'انتقال', 'آپلود'],
            icon: History,
        },
        {
            value: '/account',
            label: t('Account settings & Telegram', 'تنظیمات حساب و تلگرام'),
            keywords: ['account', 'telegram', 'settings', 'حساب', 'تلگرام'],
            icon: Settings,
        },
        {
            value: '/help',
            label: t('Help & documentation', 'راهنما و مستندات'),
            keywords: ['help', 'docs', 'guide', 'tutorial', 'faq', 'راهنما', 'آموزش', 'مستندات', 'سوال'],
            icon: CircleHelp,
        },
    ];

    if (administrator) {
        navItems.push({
            value: '/admin',
            label: t('Administration', 'مدیریت سیستم'),
            keywords: ['admin', 'users', 'مدیریت'],
            icon: ShieldCheck,
        });
    }

    const itemClass =
        'flex cursor-pointer items-center gap-2.5 rounded-lg px-2.5 py-2 text-sm text-foreground outline-none transition-colors data-highlighted:bg-accent data-highlighted:text-accent-foreground';

    return (
        <Dialog open={open} onOpenChange={onOpenChange}>
            <DialogContent className="max-w-lg gap-0 overflow-hidden p-0">
                <DialogTitle className="sr-only">{t('Quick command palette', 'جستجو و دسترسی سریع')}</DialogTitle>
                <DialogDescription className="sr-only">
                    {t(
                        'Jump to workspaces, settings, actions, or search your files.',
                        'جابه‌جایی سریع بین بخش‌ها، اکشن‌ها و جستجوی فوری فایل‌ها',
                    )}
                </DialogDescription>
                <Command
                    query={query}
                    onQueryChange={setQuery}
                    onAction={(value) => runAction(String(value))}
                    className="flex flex-col"
                    dir={locale === 'fa' ? 'rtl' : 'ltr'}
                >
                    <div className="flex items-center gap-2 border-b border-border/75 px-3">
                        <Search className="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
                        <CommandInput
                            autoFocus
                            aria-label={t('Type a command or file name...', 'عبارت، اکشن یا نام فایل را بنویسید...')}
                            placeholder={t(
                                'Search files, upload, create folder, pair device…',
                                'جستجوی فایل، آپلود، ساخت پوشه، جفت‌سازی گوشی…',
                            )}
                            className="h-11 w-full bg-transparent text-sm outline-none placeholder:text-muted-foreground"
                        />
                    </div>
                    <CommandList className="max-h-88 overflow-y-auto p-2">
                        {liveHits.length > 0 && (
                            <CommandGroup className="mb-1 border-b border-border/60 pb-1">
                                <CommandGroupLabel className="px-2 py-1 text-[11px] font-medium text-muted-foreground">
                                    {t('Matching files & folders', 'فایل‌ها و پوشه‌های مطابق')}
                                </CommandGroupLabel>
                                {liveHits.map((hit) => (
                                    <CommandItem
                                        key={`hit:${hit.kind}:${hit.id}`}
                                        value={`hit:${hit.kind}:${hit.id}:${hit.directory_id ?? ''}`}
                                        label={hit.name}
                                        keywords={[hit.name, query.trim()]}
                                        className={itemClass}
                                    >
                                        <CatalogIcon kind={hit.kind} mime={hit.mime_type} />
                                        <CommandItemText className="flex-1 truncate" />
                                    </CommandItem>
                                ))}
                            </CommandGroup>
                        )}
                        <CommandGroup>
                            <CommandGroupLabel className="px-2 py-1 text-[11px] font-medium text-muted-foreground">
                                {t('Quick actions', 'عملیات سریع')}
                            </CommandGroupLabel>
                            <CommandItem
                                value="action:onboarding"
                                label={t('Quick start guide', 'راهنمای شروع سریع')}
                                keywords={['onboarding', 'guide', 'start', 'tutorial', 'راهنما', 'شروع']}
                                className={itemClass}
                            >
                                <CommandItemIcon className="flex size-5 items-center justify-center text-sky-600 dark:text-sky-400">
                                    <Sparkles className="size-4" aria-hidden="true" />
                                </CommandItemIcon>
                                <CommandItemText className="flex-1 truncate" />
                            </CommandItem>
                            <CommandItem
                                value="action:upload"
                                label={t('Upload files', 'آپلود فایل')}
                                keywords={['upload', 'add', 'آپلود', 'بارگذاری', 'فایل']}
                                className={itemClass}
                            >
                                <CommandItemIcon className="flex size-5 items-center justify-center text-primary">
                                    <Upload className="size-4" aria-hidden="true" />
                                </CommandItemIcon>
                                <CommandItemText className="flex-1 truncate" />
                            </CommandItem>
                            <CommandItem
                                value="action:new-folder"
                                label={t('Create new folder', 'ساخت پوشه جدید')}
                                keywords={['folder', 'mkdir', 'پوشه', 'جدید']}
                                className={itemClass}
                            >
                                <CommandItemIcon className="flex size-5 items-center justify-center text-amber-600 dark:text-amber-400">
                                    <FolderPlus className="size-4" aria-hidden="true" />
                                </CommandItemIcon>
                                <CommandItemText className="flex-1 truncate" />
                            </CommandItem>
                            <CommandItem
                                value="action:pair-device"
                                label={t('Pair phone or device (QR)', 'جفت‌سازی گوشی یا دستگاه (QR)')}
                                keywords={['pair', 'qr', 'phone', 'android', 'جفت‌سازی', 'گوشی']}
                                className={itemClass}
                            >
                                <CommandItemIcon className="flex size-5 items-center justify-center text-emerald-600 dark:text-emerald-400">
                                    <Smartphone className="size-4" aria-hidden="true" />
                                </CommandItemIcon>
                                <CommandItemText className="flex-1 truncate" />
                            </CommandItem>
                            <CommandItem
                                value="action:connect-telegram"
                                label={t('Connect Telegram account', 'اتصال تلگرام جدید')}
                                keywords={['telegram', 'connect', 'bot', 'تلگرام', 'اتصال']}
                                className={itemClass}
                            >
                                <CommandItemIcon className="flex size-5 items-center justify-center text-sky-600 dark:text-sky-400">
                                    <Send className="size-4" aria-hidden="true" />
                                </CommandItemIcon>
                                <CommandItemText className="flex-1 truncate" />
                            </CommandItem>
                            {query.trim().length > 0 && (
                                <CommandItem
                                    value={`search:${query}`}
                                    label={t(
                                        `Open full search for "${query.trim()}"`,
                                        `باز کردن جستجوی کامل برای «${query.trim()}»`,
                                    )}
                                    keywords={[query.trim()]}
                                    className={itemClass}
                                >
                                    <CommandItemIcon className="flex size-5 items-center justify-center text-primary">
                                        <Search className="size-4" aria-hidden="true" />
                                    </CommandItemIcon>
                                    <CommandItemText className="flex-1 truncate" />
                                </CommandItem>
                            )}
                            <CommandItem
                                value="action:toggle-theme"
                                label={
                                    theme === 'dark'
                                        ? t('Switch to Light mode', 'تغییر به حالت روشن')
                                        : t('Switch to Dark mode', 'تغییر به حالت تاریک')
                                }
                                keywords={['theme', 'dark', 'light', 'تم', 'تاریک', 'روشن']}
                                className={itemClass}
                            >
                                <CommandItemIcon className="flex size-5 items-center justify-center text-muted-foreground">
                                    {theme === 'dark' ? (
                                        <Sun className="size-4" aria-hidden="true" />
                                    ) : (
                                        <Moon className="size-4" aria-hidden="true" />
                                    )}
                                </CommandItemIcon>
                                <CommandItemText className="flex-1 truncate" />
                            </CommandItem>
                            <CommandItem
                                value="action:toggle-locale"
                                label={locale === 'fa' ? 'Switch language to English' : 'تغییر زبان به فارسی'}
                                keywords={['language', 'locale', 'english', 'persian', 'زبان', 'فارسی']}
                                className={itemClass}
                            >
                                <CommandItemIcon className="flex size-5 items-center justify-center text-muted-foreground">
                                    <Languages className="size-4" aria-hidden="true" />
                                </CommandItemIcon>
                                <CommandItemText className="flex-1 truncate" />
                            </CommandItem>
                        </CommandGroup>
                        <CommandGroup className="mt-1 border-t border-border/60 pt-1">
                            <CommandGroupLabel className="px-2 py-1 text-[11px] font-medium text-muted-foreground">
                                {t('Navigation', 'مسیرها و فضاهای کاری')}
                            </CommandGroupLabel>
                            {navItems.map((item) => {
                                const Icon = item.icon;
                                return (
                                    <CommandItem
                                        key={item.value}
                                        value={item.value}
                                        label={item.label}
                                        keywords={item.keywords}
                                        className={itemClass}
                                    >
                                        <CommandItemIcon className="flex size-5 items-center justify-center text-muted-foreground">
                                            <Icon className="size-4" aria-hidden="true" />
                                        </CommandItemIcon>
                                        <CommandItemText className="flex-1 truncate" />
                                    </CommandItem>
                                );
                            })}
                        </CommandGroup>
                    </CommandList>
                    <CommandEmpty className="px-4 py-6 text-center text-xs text-muted-foreground">
                        {t('No matching commands or files found.', 'موردی پیدا نشد.')}
                    </CommandEmpty>
                </Command>
            </DialogContent>
        </Dialog>
    );
}
