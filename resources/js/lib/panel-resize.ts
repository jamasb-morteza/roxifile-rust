export const SIDEBAR_WIDTH_STORAGE_KEY = 'roxifile.shell.sidebar_width';
export const MIN_SIDEBAR_WIDTH = 200;
export const MAX_SIDEBAR_WIDTH = 360;
export const DEFAULT_SIDEBAR_WIDTH = 240;
export const SIDEBAR_KEYBOARD_STEP = 16;

export function clampSidebarWidth(value: unknown): number {
    const parsed = typeof value === 'number' ? value : Number(value);
    if (!Number.isFinite(parsed)) return DEFAULT_SIDEBAR_WIDTH;
    return Math.min(MAX_SIDEBAR_WIDTH, Math.max(MIN_SIDEBAR_WIDTH, Math.round(parsed)));
}

export function computeResizedSidebarWidth(startWidth: number, deltaX: number, direction: 'ltr' | 'rtl'): number {
    const signedDelta = direction === 'rtl' ? -deltaX : deltaX;
    return clampSidebarWidth(startWidth + signedDelta);
}

export function nextSidebarWidthForKey(current: number, key: string, direction: 'ltr' | 'rtl'): number | null {
    switch (key) {
        case 'ArrowRight':
            return computeResizedSidebarWidth(current, SIDEBAR_KEYBOARD_STEP, direction);
        case 'ArrowLeft':
            return computeResizedSidebarWidth(current, -SIDEBAR_KEYBOARD_STEP, direction);
        case 'Home':
            return MIN_SIDEBAR_WIDTH;
        case 'End':
            return MAX_SIDEBAR_WIDTH;
        case 'Enter':
        case '0':
            return DEFAULT_SIDEBAR_WIDTH;
        default:
            return null;
    }
}

export function readStoredSidebarWidth(storage?: Pick<Storage, 'getItem'> | null): number {
    try {
        const target = storage === undefined ? (typeof window !== 'undefined' ? window.localStorage : null) : storage;
        if (!target) return DEFAULT_SIDEBAR_WIDTH;
        const raw = target.getItem(SIDEBAR_WIDTH_STORAGE_KEY);
        if (raw === null) return DEFAULT_SIDEBAR_WIDTH;
        return clampSidebarWidth(raw);
    } catch {
        return DEFAULT_SIDEBAR_WIDTH;
    }
}

export function writeStoredSidebarWidth(width: number, storage?: Pick<Storage, 'setItem'> | null): void {
    try {
        const target = storage === undefined ? (typeof window !== 'undefined' ? window.localStorage : null) : storage;
        if (!target) return;
        target.setItem(SIDEBAR_WIDTH_STORAGE_KEY, String(clampSidebarWidth(width)));
    } catch {
        // Ignore storage errors (private mode / quota restrictions).
    }
}
