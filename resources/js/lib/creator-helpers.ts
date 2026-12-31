export const CREATOR_PACK_FEE_BPS = 750;
export const CURATOR_SUPPORT_FEE_BPS = 1200;

const RESERVED_HANDLES = new Set([
    'admin',
    'api',
    'app',
    'auth',
    'billing',
    'curator',
    'curators',
    'files',
    'gallery',
    'help',
    'login',
    'media',
    'music',
    'offline',
    'packs',
    'privacy',
    'register',
    'roxifile',
    'settings',
    'share',
    'sharing',
    'storage',
    'support',
    'system',
    'verify',
    'workspaces',
]);

export interface CreatorFeePreview {
    grossMinor: number;
    feeBps: number;
    platformFeeMinor: number;
    creatorNetMinor: number;
}

export function computeCreatorFeePreview(grossMinor: number, feeBps: number): CreatorFeePreview {
    const gross = Math.max(0, Math.floor(grossMinor));
    const bps = Math.max(0, Math.min(5000, Math.floor(feeBps)));
    const platformFeeMinor = Math.min(gross, Math.floor((gross * bps + 5000) / 10000));
    return {
        grossMinor: gross,
        feeBps: bps,
        platformFeeMinor,
        creatorNetMinor: Math.max(0, gross - platformFeeMinor),
    };
}

export function formatCreatorPrice(currency: string, amountMinor: number): string {
    const safe = Math.max(0, Math.floor(amountMinor));
    const code = currency.trim().toUpperCase();
    if (code === 'IRR') {
        const toman = Math.floor(safe / 10);
        return `${toman.toLocaleString('en-US')} Toman`;
    }
    const major = (safe / 100).toFixed(2);
    if (code === 'USD') {
        return `$${major}`;
    }
    return `${code} ${major}`;
}

export function validateCuratorHandleClient(raw: string): string | null {
    const clean = raw.trim().toLowerCase();
    if (clean.length < 3 || clean.length > 40) return 'Handle must be 3 to 40 characters.';
    if (!/^[a-z0-9][a-z0-9_-]*[a-z0-9]$/.test(clean)) {
        return 'Use lowercase letters, digits, hyphens, or underscores.';
    }
    if (clean.includes('--') || clean.includes('__')) {
        return 'Avoid consecutive hyphens or underscores.';
    }
    if (RESERVED_HANDLES.has(clean)) {
        return 'This handle is reserved.';
    }
    return null;
}
