import { useSyncExternalStore } from 'react';
import { Languages, Monitor, Moon, Sun } from 'lucide-react';
import { Button } from '@/components/ui/button';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuRadioGroup,
    DropdownMenuRadioItem,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { useLocale, setLocale, useTheme, setTheme, type Theme } from '../../lib/ui-preferences';

function subscribeSystemTheme(listener: () => void) {
    const media = window.matchMedia('(prefers-color-scheme: dark)');
    media.addEventListener('change', listener);
    return () => media.removeEventListener('change', listener);
}

export default function AppearanceControls() {
    const locale = useLocale();
    const theme = useTheme();
    const systemDark = useSyncExternalStore(
        subscribeSystemTheme,
        () => window.matchMedia('(prefers-color-scheme: dark)').matches,
        () => false,
    );
    const dark = theme === 'dark' || (theme === 'system' && systemDark);
    const ThemeIcon = dark ? Moon : Sun;
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    return (
        <div className="flex items-center gap-1">
            <DropdownMenu>
                <DropdownMenuTrigger
                    render={<Button type="button" variant="ghost" size="icon" />}
                    className="size-8"
                    aria-label={t('Language', 'زبان')}
                    title={t('Language', 'زبان')}
                    data-preferences="language"
                >
                    <Languages aria-hidden="true" />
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
                    className="size-8"
                    aria-label={t('Appearance', 'ظاهر')}
                    title={t('Appearance', 'ظاهر')}
                    data-preferences="theme"
                    data-theme={theme}
                >
                    <ThemeIcon aria-hidden="true" />
                </DropdownMenuTrigger>
                <DropdownMenuContent align="end">
                    <DropdownMenuRadioGroup
                        value={theme}
                        onValueChange={(value) => {
                            if (value === 'light' || value === 'dark' || value === 'system') setTheme(value as Theme);
                        }}
                    >
                        <DropdownMenuRadioItem closeOnSelect value="light" data-theme-choice="light">
                            <Sun aria-hidden="true" />
                            {t('Light', 'روشن')}
                        </DropdownMenuRadioItem>
                        <DropdownMenuRadioItem closeOnSelect value="dark" data-theme-choice="dark">
                            <Moon aria-hidden="true" />
                            {t('Dark', 'تیره')}
                        </DropdownMenuRadioItem>
                        <DropdownMenuRadioItem closeOnSelect value="system" data-theme-choice="system">
                            <Monitor aria-hidden="true" />
                            {t('System', 'سیستم')}
                        </DropdownMenuRadioItem>
                    </DropdownMenuRadioGroup>
                </DropdownMenuContent>
            </DropdownMenu>
        </div>
    );
}
