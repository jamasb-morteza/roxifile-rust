const STATIC_SHELL_FILES = new Set(['/manifest.webmanifest', '/favicon.ico']);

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

export function isCacheableStaticAsset(pathname: string, method = 'GET', hasAuthorization = false): boolean {
    if (method.toUpperCase() !== 'GET' || hasAuthorization) return false;
    if (SENSITIVE_DYNAMIC_PREFIXES.some((prefix) => pathname.startsWith(prefix))) {
        return false;
    }
    return STATIC_SHELL_FILES.has(pathname) || pathname.startsWith('/build/assets/');
}

export type ServiceWorkerContainerLike = {
    register(scriptURL: string, options?: { scope?: string }): Promise<ServiceWorkerRegistrationLike>;
};

export type ServiceWorkerRegistrationLike = {
    waiting?: { postMessage(message: unknown): void } | null;
    update?: () => Promise<void>;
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
