import { useSyncExternalStore } from 'react';
import type { Locale } from './catalog-ui';
import { COLOR_THEMES, parseColorTheme, type ColorTheme, type ColorThemeMeta } from './color-themes';

export type Theme = 'light' | 'dark' | 'system';
export { COLOR_THEMES, parseColorTheme, type ColorTheme, type ColorThemeMeta };

const localeKey = 'roxifile.locale';
const themeKey = 'roxifile.theme';
const colorThemeKey = 'roxifile.color-theme';
const listeners = new Set<() => void>();
let locale: Locale = 'fa';
let theme: Theme = 'system';
let colorTheme: ColorTheme = 'ocean';
let initialized = false;

function read(key: string) {
    try {
        return localStorage.getItem(key);
    } catch {
        return null;
    }
}

function persist(key: string, value: string) {
    try {
        localStorage.setItem(key, value);
    } catch {
        // Preferences still work for this session without storage.
    }
}

function publish() {
    listeners.forEach((listener) => listener());
}

function subscribe(listener: () => void) {
    listeners.add(listener);
    return () => {
        listeners.delete(listener);
    };
}

function parseTheme(value: string | null): Theme {
    return value === 'light' || value === 'dark' ? value : 'system';
}

function resolveLocale(value: string | null): Locale {
    return value === 'en' ? 'en' : 'fa';
}

function syncLocale() {
    document.documentElement.lang = locale;
    document.documentElement.dir = locale === 'fa' ? 'rtl' : 'ltr';
}

function syncTheme() {
    const dark = theme === 'dark' || (theme === 'system' && window.matchMedia('(prefers-color-scheme: dark)').matches);
    document.documentElement.classList.toggle('dark', dark);
    document.documentElement.style.colorScheme = dark ? 'dark' : 'light';
}

function syncColorTheme() {
    document.documentElement.dataset.colorTheme = colorTheme;
}

export function initializePreferences() {
    if (typeof window === 'undefined' || initialized) return;
    initialized = true;
    locale = resolveLocale(read(localeKey));
    theme = parseTheme(read(themeKey));
    colorTheme = parseColorTheme(read(colorThemeKey));
    syncLocale();
    syncTheme();
    syncColorTheme();
    window.matchMedia('(prefers-color-scheme: dark)').addEventListener('change', syncTheme);
    window.addEventListener('storage', (event) => {
        if (event.key === localeKey || event.key === null) {
            locale = resolveLocale(read(localeKey));
            syncLocale();
        }
        if (event.key === themeKey || event.key === null) {
            theme = parseTheme(read(themeKey));
            syncTheme();
        }
        if (event.key === colorThemeKey || event.key === null) {
            colorTheme = parseColorTheme(read(colorThemeKey));
            syncColorTheme();
        }
        publish();
    });
}

export function useLocale() {
    return useSyncExternalStore(
        subscribe,
        () => locale,
        () => 'fa' as Locale,
    );
}

export function setLocale(next: Locale) {
    locale = next;
    persist(localeKey, next);
    if (typeof document !== 'undefined') syncLocale();
    publish();
}

export function useTheme() {
    return useSyncExternalStore(
        subscribe,
        () => theme,
        () => 'system' as Theme,
    );
}

export function setTheme(next: Theme) {
    theme = next;
    persist(themeKey, next);
    if (typeof document !== 'undefined') syncTheme();
    publish();
}

export function useColorTheme() {
    return useSyncExternalStore(
        subscribe,
        () => colorTheme,
        () => 'ocean' as ColorTheme,
    );
}

export function setColorTheme(next: ColorTheme) {
    colorTheme = next;
    persist(colorThemeKey, next);
    if (typeof document !== 'undefined') syncColorTheme();
    publish();
}
