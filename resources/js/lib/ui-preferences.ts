import { useSyncExternalStore } from 'react';
import type { Locale } from './catalog-ui';

export type Theme = 'light' | 'dark' | 'system';
const localeKey = 'roxifile.locale';
const themeKey = 'roxifile.theme';
const listeners = new Set<() => void>();
let locale: Locale = 'en';
let theme: Theme = 'system';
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

function syncLocale() {
    document.documentElement.lang = locale;
    document.documentElement.dir = locale === 'fa' ? 'rtl' : 'ltr';
}

function syncTheme() {
    const dark = theme === 'dark' || (theme === 'system' && window.matchMedia('(prefers-color-scheme: dark)').matches);
    document.documentElement.classList.toggle('dark', dark);
    document.documentElement.style.colorScheme = dark ? 'dark' : 'light';
}

export function initializePreferences() {
    if (typeof window === 'undefined' || initialized) return;
    initialized = true;
    locale = read(localeKey) === 'fa' ? 'fa' : 'en';
    theme = parseTheme(read(themeKey));
    syncLocale();
    syncTheme();
    window.matchMedia('(prefers-color-scheme: dark)').addEventListener('change', syncTheme);
    window.addEventListener('storage', (event) => {
        if (event.key === localeKey || event.key === null) {
            locale = read(localeKey) === 'fa' ? 'fa' : 'en';
            syncLocale();
        }
        if (event.key === themeKey || event.key === null) {
            theme = parseTheme(read(themeKey));
            syncTheme();
        }
        publish();
    });
}

export function useLocale() {
    return useSyncExternalStore(
        subscribe,
        () => locale,
        () => 'en' as Locale,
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
    syncTheme();
    publish();
}
