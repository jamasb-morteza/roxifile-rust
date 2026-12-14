import { useSyncExternalStore } from 'react';
import { Languages, Monitor, Moon, Palette, Sun } from 'lucide-react';
import { Button } from '@/components/ui/button';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuLabel,
    DropdownMenuRadioGroup,
    DropdownMenuRadioItem,
    DropdownMenuSeparator,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import {
    COLOR_THEMES,
    setColorTheme,
    setLocale,
    setTheme,
    useColorTheme,
    useLocale,
    useTheme,
    type ColorTheme,
    type Theme,
} from '../../lib/ui-preferences';

function subscribeSystemTheme(listener: () => void) {
    const media = window.matchMedia('(prefers-color-scheme: dark)');
    media.addEventListener('change', listener);
    return () => media.removeEventListener('change', listener);
}

export default function AppearanceControls() {
    const locale = useLocale();
    const theme = useTheme();
    const colorTheme = useColorTheme();
    const systemDark = useSyncExternalStore(
        subscribeSystemTheme,
        () => window.matchMedia('(prefers-color-scheme: dark)').matches,
        () => false,
    );
    const dark = theme === 'dark' || (theme === 'system' && systemDark);
    const ThemeIcon = dark ? Moon : Sun;
    const activePalette = COLOR_THEMES.find((item) => item.id === colorTheme) ?? COLOR_THEMES[0];
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    return (
        <div className="flex items-center gap-1">
            <DropdownMenu>
                <DropdownMenuTrigger
                    render={<Button type="button" variant="ghost" size="icon" />}
                    className="size-8 rounded-lg hover:bg-accent/80"
                    aria-label={t('Language', 'زبان')}
                    title={t('Language', 'زبان')}
                    data-preferences="language"
                >
                    <Languages className="size-4 text-sky-600 dark:text-sky-300" aria-hidden="true" />
                </DropdownMenuTrigger>
                <DropdownMenuContent align="end">
                    <DropdownMenuRadioGroup
                        value={locale}
                        onValueChange={(value) => {
                            if (value === 'fa' || value === 'en') setLocale(value);
                        }}
                    >
                        <DropdownMenuRadioItem closeOnSelect value="fa" data-locale-choice="fa">
                            <span lang="fa">فارسی</span>
                        </DropdownMenuRadioItem>
                        <DropdownMenuRadioItem closeOnSelect value="en" data-locale-choice="en">
                            <span lang="en">English</span>
                        </DropdownMenuRadioItem>
                    </DropdownMenuRadioGroup>
                </DropdownMenuContent>
            </DropdownMenu>
            <DropdownMenu>
                <DropdownMenuTrigger
                    render={<Button type="button" variant="ghost" size="icon" />}
                    className="relative size-8 rounded-lg hover:bg-accent/80"
                    aria-label={t('Appearance', 'ظاهر')}
                    title={t('Appearance', 'ظاهر')}
                    data-preferences="theme"
                    data-theme={theme}
                    data-color-theme={colorTheme}
                >
                    <ThemeIcon
                        className={dark ? 'size-4 text-indigo-400' : 'size-4 text-amber-500'}
                        aria-hidden="true"
                    />
                    <span
                        aria-hidden="true"
                        className="absolute bottom-1 end-1 size-2 rounded-full ring-1 ring-background"
                        style={{ backgroundColor: activePalette.swatches[0] }}
                    />
                </DropdownMenuTrigger>
                <DropdownMenuContent align="end" className="min-w-48">
                    <DropdownMenuLabel className="text-xs font-medium text-muted-foreground">
                        {t('Display mode', 'حالت نمایش')}
                    </DropdownMenuLabel>
                    <DropdownMenuRadioGroup
                        value={theme}
                        onValueChange={(value) => {
                            if (value === 'light' || value === 'dark' || value === 'system') setTheme(value as Theme);
                        }}
                    >
                        <DropdownMenuRadioItem closeOnSelect value="light" data-theme-choice="light">
                            <Sun className="text-amber-500" aria-hidden="true" />
                            {t('Light', 'روشن')}
                        </DropdownMenuRadioItem>
                        <DropdownMenuRadioItem closeOnSelect value="dark" data-theme-choice="dark">
                            <Moon className="text-indigo-500 dark:text-indigo-300" aria-hidden="true" />
                            {t('Dark', 'تیره')}
                        </DropdownMenuRadioItem>
                        <DropdownMenuRadioItem closeOnSelect value="system" data-theme-choice="system">
                            <Monitor className="text-sky-600 dark:text-sky-300" aria-hidden="true" />
                            {t('System', 'سیستم')}
                        </DropdownMenuRadioItem>
                    </DropdownMenuRadioGroup>
                    <DropdownMenuSeparator />
                    <DropdownMenuLabel className="flex items-center gap-1.5 text-xs font-medium text-muted-foreground">
                        <Palette className="size-3.5 text-primary" aria-hidden="true" />
                        {t('Color theme', 'تم رنگی')}
                    </DropdownMenuLabel>
                    <DropdownMenuRadioGroup
                        value={colorTheme}
                        onValueChange={(value) => {
                            if (value === 'ocean' || value === 'emerald' || value === 'violet') {
                                setColorTheme(value as ColorTheme);
                            }
                        }}
                    >
                        {COLOR_THEMES.map((item) => (
                            <DropdownMenuRadioItem
                                key={item.id}
                                closeOnSelect
                                value={item.id}
                                data-color-theme-choice={item.id}
                            >
                                <span
                                    aria-hidden="true"
                                    className="size-3.5 shrink-0 rounded-full ring-1 ring-border/70"
                                    style={{
                                        background: `linear-gradient(135deg, ${item.swatches[0]} 0%, ${item.swatches[1]} 100%)`,
                                    }}
                                />
                                <span>{t(...item.label)}</span>
                            </DropdownMenuRadioItem>
                        ))}
                    </DropdownMenuRadioGroup>
                </DropdownMenuContent>
            </DropdownMenu>
        </div>
    );
}
