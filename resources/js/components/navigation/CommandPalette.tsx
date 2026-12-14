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
    Folder,
    HardDrive,
    Images,
    Languages,
    Moon,
    Music,
    Search,
    Settings,
    Share2,
    ShieldCheck,
    Star,
    Sun,
    Tag,
    Trash2,
    Users,
} from 'lucide-react';
import { useEffect, useState } from 'react';
import { Dialog, DialogContent, DialogDescription, DialogTitle } from '@/components/ui/dialog';
import { setLocale, setTheme, useLocale, useTheme } from '@/lib/ui-preferences';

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
        if (!open) setQuery('');
    }, [open]);

    function runAction(value: string) {
        onOpenChange(false);
        if (value === 'action:toggle-locale') {
            setLocale(locale === 'fa' ? 'en' : 'fa');
            return;
        }
        if (value === 'action:toggle-theme') {
            const next = theme === 'dark' ? 'light' : 'dark';
            setTheme(next);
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
            value: '/gallery',
            label: t('Gallery media', 'گالری تصاویر و ویدیو'),
            keywords: ['gallery', 'photos', 'گالری', 'تصویر'],
            icon: Images,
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
            value: '/account',
            label: t('Account settings & Telegram', 'تنظیمات حساب و تلگرام'),
            keywords: ['account', 'telegram', 'settings', 'حساب', 'تلگرام'],
            icon: Settings,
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
                        'Jump to workspaces, settings, or search your files.',
                        'جابه‌جایی سریع بین بخش‌ها و جستجوی فایل‌ها',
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
                            aria-label={t('Type a command or search...', 'عبارت یا نام بخش را بنویسید...')}
                            placeholder={t(
                                'Jump to section, toggle theme, or search...',
                                'پرش به بخش‌ها، تغییر تم یا جستجو...',
                            )}
                            className="h-11 w-full bg-transparent text-sm outline-none placeholder:text-muted-foreground"
                        />
                    </div>
                    <CommandList className="max-h-80 overflow-y-auto p-2">
                        <CommandGroup>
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
                        <CommandGroup className="mt-1 border-t border-border/60 pt-1">
                            <CommandGroupLabel className="px-2 py-1 text-[11px] font-medium text-muted-foreground">
                                {t('Quick actions', 'تنظیمات سریع')}
                            </CommandGroupLabel>
                            {query.trim().length > 0 && (
                                <CommandItem
                                    value={`search:${query}`}
                                    label={t(
                                        `Search files for "${query.trim()}"`,
                                        `جستجوی فایل‌ها برای «${query.trim()}»`,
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
                    </CommandList>
                    <CommandEmpty className="px-4 py-6 text-center text-xs text-muted-foreground">
                        {t('No matching commands found.', 'موردی پیدا نشد.')}
                    </CommandEmpty>
                </Command>
            </DialogContent>
        </Dialog>
    );
}
