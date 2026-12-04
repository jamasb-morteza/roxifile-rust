import '../css/app.css';
import { createInertiaApp, router } from '@inertiajs/react';
import TransferLayout from './components/transfers/TransferLayout';

void createInertiaApp({
    serverHead: true,
    layout: (name) => name.startsWith('Files/') || name.startsWith('Search/') || name === 'Auth/AccountSettings' ? TransferLayout : undefined,
    progress: {
        color: '#F53003',
    },
});

if (import.meta.env.DEV && typeof document !== 'undefined') {
    document.addEventListener('laravel:restarted', (event) => {
        event.preventDefault();
        router.reload();
    });
}
