import '../css/app.css';
import { createInertiaApp, router } from '@inertiajs/react';
import AppShell from './layouts/AppShell';
import { usesAppShell } from './layouts/workspaces';
import { initializePreferences } from './lib/ui-preferences';
import { installPwaLifecycle } from './lib/pwa-shell';

initializePreferences();

if (!import.meta.env.DEV && typeof window !== 'undefined') {
    installPwaLifecycle();
}

void createInertiaApp({
    serverHead: true,
    layout: (name) => (usesAppShell(name) ? AppShell : undefined),
    progress: {
        color: 'var(--primary)',
        delay: 40,
        showSpinner: false,
    },
});

if (import.meta.env.DEV && typeof document !== 'undefined') {
    document.addEventListener('laravel:restarted', (event) => {
        event.preventDefault();
        router.reload();
    });
}
