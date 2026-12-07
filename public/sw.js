const CACHE_VERSION = 'roxifile-static-v1';

const STATIC_ALLOWLIST = new Set(['/manifest.webmanifest', '/favicon.ico']);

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

self.addEventListener('install', (event) => {
    event.waitUntil(
        caches
            .open(CACHE_VERSION)
            .then((cache) => cache.addAll(['/manifest.webmanifest']))
            .then(() => self.skipWaiting()),
    );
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
    if (isSensitiveDynamicPath(url.pathname) || !isStaticAssetPath(url.pathname)) return;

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
