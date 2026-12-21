const STATIC_SHELL_FILES = new Set(['/manifest.webmanifest', '/favicon.ico', '/offline-shell']);

const SENSITIVE_DYNAMIC_PREFIXES = [
    '/api/',
    '/tus',
    '/files/',
    '/search',
    '/sharing',
    '/workspaces',
    '/media',
    '/admin',
    '/account',
    '/protection',
];

export const PWA_UPDATE_EVENT = 'roxifile:pwa-update-available';

export function isCacheableStaticAsset(pathname: string, method = 'GET', hasAuthorization = false): boolean {
    if (method.toUpperCase() !== 'GET' || hasAuthorization) return false;
    if (SENSITIVE_DYNAMIC_PREFIXES.some((prefix) => pathname.startsWith(prefix))) {
        return false;
    }
    return STATIC_SHELL_FILES.has(pathname) || pathname.startsWith('/build/assets/');
}

export function extractStaticAssetUrlsFromShellHtml(html: string): string[] {
    const urls = new Set<string>();
    const attrRe = /\b(?:href|src)=["'](\/build\/assets\/[A-Za-z0-9._/-]+)["']/g;
    for (const match of html.matchAll(attrRe)) {
        const candidate = match[1];
        if (!candidate.includes('..') && isCacheableStaticAsset(candidate)) {
            urls.add(candidate);
        }
    }
    return Array.from(urls);
}

export type ServiceWorkerContainerLike = {
    register(scriptURL: string, options?: { scope?: string }): Promise<ServiceWorkerRegistrationLike>;
    addEventListener?: (type: string, listener: EventListenerOrEventListenerObject) => void;
    controller?: unknown;
};

export type ServiceWorkerRegistrationLike = {
    waiting?: { postMessage(message: unknown): void } | null;
    installing?: {
        state?: string;
        addEventListener?: (type: string, listener: EventListenerOrEventListenerObject) => void;
    } | null;
    update?: () => Promise<unknown>;
    addEventListener?: (type: string, listener: EventListenerOrEventListenerObject) => void;
};

export async function registerPwaServiceWorker(
    container: ServiceWorkerContainerLike | null | undefined,
    swUrl = '/sw.js',
): Promise<ServiceWorkerRegistrationLike | null> {
    if (!container || typeof container.register !== 'function') return null;
    try {
        return await container.register(swUrl, { scope: '/' });
    } catch {
        return null;
    }
}

export function requestServiceWorkerUpdate(registration: ServiceWorkerRegistrationLike | null | undefined): boolean {
    if (!registration?.waiting) return false;
    registration.waiting.postMessage({ type: 'SKIP_WAITING' });
    return true;
}

let pwaInstalled = false;

export function installPwaLifecycle(swUrl = '/sw.js'): void {
    if (pwaInstalled || typeof window === 'undefined' || !globalThis.isSecureContext) return;
    const container = navigator.serviceWorker;
    if (!container || typeof container.register !== 'function') return;
    pwaInstalled = true;

    let reloading = false;
    const notifyUpdate = (registration: ServiceWorkerRegistrationLike) => {
        const applyUpdate = () => {
            if (!requestServiceWorkerUpdate(registration)) {
                window.location.reload();
                return;
            }
            const onControllerChange = () => {
                if (reloading) return;
                reloading = true;
                window.location.reload();
            };
            container.addEventListener?.('controllerchange', onControllerChange);
        };
        window.dispatchEvent(new CustomEvent(PWA_UPDATE_EVENT, { detail: { applyUpdate } }));
    };

    const run = async () => {
        const registration = await registerPwaServiceWorker(container, swUrl);
        if (!registration) return;
        if (registration.waiting && container.controller) {
            notifyUpdate(registration);
        }
        registration.addEventListener?.('updatefound', () => {
            const installing = registration.installing;
            if (!installing) return;
            installing.addEventListener?.('statechange', () => {
                if (installing.state === 'installed' && container.controller && registration.waiting) {
                    notifyUpdate(registration);
                }
            });
        });
    };

    if (document.readyState === 'complete') {
        void run();
    } else {
        window.addEventListener('load', () => void run(), { once: true });
    }
}
