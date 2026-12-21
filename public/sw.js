const CACHE_VERSION = 'roxifile-static-v2';

const STATIC_ALLOWLIST = new Set(['/manifest.webmanifest', '/favicon.ico', '/offline-shell']);
const OFFLINE_SHELL_PATH = '/offline-shell';

function isStaticAssetPath(pathname) {
    return STATIC_ALLOWLIST.has(pathname) || pathname.startsWith('/build/assets/');
}

function isSensitiveDynamicPath(pathname) {
    return (
        pathname.startsWith('/api/') ||
        pathname.startsWith('/tus') ||
        pathname.startsWith('/files/') ||
        pathname.startsWith('/search') ||
        pathname.startsWith('/sharing') ||
        pathname.startsWith('/workspaces') ||
        pathname.startsWith('/media') ||
        pathname.startsWith('/admin') ||
        pathname.startsWith('/account') ||
        pathname.startsWith('/protection')
    );
}

function extractShellAssets(html) {
    const urls = new Set();
    const re = /\b(?:href|src)=["'](\/build\/assets\/[A-Za-z0-9._/-]+)["']/g;
    let match;
    while ((match = re.exec(html)) !== null) {
        const candidate = match[1];
        if (!candidate.includes('..')) urls.add(candidate);
    }
    return Array.from(urls);
}

async function precacheOfflineShell(cache) {
    await Promise.allSettled(['/manifest.webmanifest', '/favicon.ico'].map((path) => cache.add(path)));
    try {
        const shellResponse = await fetch(new Request(OFFLINE_SHELL_PATH, { credentials: 'omit', cache: 'no-cache' }));
        if (!shellResponse.ok || shellResponse.type !== 'basic') return;
        const html = await shellResponse.text();
        await cache.put(
            OFFLINE_SHELL_PATH,
            new Response(html, {
                status: 200,
                headers: { 'Content-Type': 'text/html; charset=utf-8' },
            }),
        );
        const assets = extractShellAssets(html);
        await Promise.allSettled(assets.map((path) => cache.add(path)));
    } catch {
        // Install still succeeds if shell precache is transiently unreachable.
    }
}

self.addEventListener('install', (event) => {
    event.waitUntil(caches.open(CACHE_VERSION).then((cache) => precacheOfflineShell(cache)));
});

self.addEventListener('activate', (event) => {
    event.waitUntil(
        caches
            .keys()
            .then((keys) => Promise.all(keys.filter((k) => k !== CACHE_VERSION).map((k) => caches.delete(k))))
            .then(() => self.clients.claim()),
    );
});

self.addEventListener('message', (event) => {
    if (event.data && event.data.type === 'SKIP_WAITING') {
        void self.skipWaiting();
    }
});

self.addEventListener('fetch', (event) => {
    const request = event.request;
    if (request.method !== 'GET' || request.headers.has('Authorization')) return;
    const url = new URL(request.url);
    if (url.origin !== self.location.origin) return;

    if (request.mode === 'navigate') {
        event.respondWith(
            fetch(request).catch(async () => {
                const cache = await caches.open(CACHE_VERSION);
                const shell = await cache.match(OFFLINE_SHELL_PATH);
                if (shell) return shell;
                throw new Error('Offline shell unavailable.');
            }),
        );
        return;
    }

    if (isSensitiveDynamicPath(url.pathname) || !isStaticAssetPath(url.pathname) || url.pathname === OFFLINE_SHELL_PATH)
        return;

    event.respondWith(
        caches.open(CACHE_VERSION).then(async (cache) => {
            const cached = await cache.match(request);
            if (cached) return cached;
            const response = await fetch(request);
            if (response.ok && response.type === 'basic') {
                void cache.put(request, response.clone());
            }
            return response;
        }),
    );
});
