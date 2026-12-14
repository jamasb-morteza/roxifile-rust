import type { Locale } from './catalog-ui.ts';

export const FOCUSABLE_SELECTOR =
    'button:not([disabled]), [href], input:not([disabled]):not([type="hidden"]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

export function nextMenuFocusIndex(currentIndex: number, itemCount: number, key: string): number | null {
    if (itemCount <= 0) return null;
    switch (key) {
        case 'ArrowDown':
            return currentIndex < 0 ? 0 : (currentIndex + 1) % itemCount;
        case 'ArrowUp':
            return currentIndex <= 0 ? itemCount - 1 : currentIndex - 1;
        case 'Home':
            return 0;
        case 'End':
            return itemCount - 1;
        default:
            return null;
    }
}

export function nextTrappedFocusIndex(currentIndex: number, count: number, shiftKey: boolean): number | null {
    if (count <= 0) return null;
    if (shiftKey) {
        return currentIndex <= 0 || currentIndex >= count ? count - 1 : null;
    }
    return currentIndex < 0 || currentIndex >= count - 1 ? 0 : null;
}

function linearizeChannel(channel255: number): number {
    const clamped = Math.min(255, Math.max(0, channel255));
    const srgb = clamped / 255;
    return srgb <= 0.04045 ? srgb / 12.92 : ((srgb + 0.055) / 1.055) ** 2.4;
}

export function relativeLuminance(r: number, g: number, b: number): number {
    return 0.2126 * linearizeChannel(r) + 0.7152 * linearizeChannel(g) + 0.0722 * linearizeChannel(b);
}

export function contrastRatio(fg: readonly [number, number, number], bg: readonly [number, number, number]): number {
    const fgLum = relativeLuminance(fg[0], fg[1], fg[2]);
    const bgLum = relativeLuminance(bg[0], bg[1], bg[2]);
    const lighter = Math.max(fgLum, bgLum);
    const darker = Math.min(fgLum, bgLum);
    return (lighter + 0.05) / (darker + 0.05);
}

export function meetsWcagAA(ratio: number, kind: 'normal-text' | 'large-text' | 'ui-component'): boolean {
    if (!Number.isFinite(ratio)) return false;
    return ratio >= (kind === 'normal-text' ? 4.5 : 3.0);
}

export function formatRouteAnnouncement(pageLabel: string, workspaceLabel: string, locale: Locale): string {
    const page = pageLabel.trim();
    const workspace = workspaceLabel.trim();
    if (!page && !workspace) {
        return locale === 'fa' ? 'صفحه بارگذاری شد' : 'Page loaded';
    }
    if (!workspace || workspace === page) {
        return page;
    }
    if (!page) {
        return workspace;
    }
    return `${workspace} — ${page}`;
}
