export interface ParsedPairingLink {
    server: string;
    code: string;
    name?: string;
}

export function normalizePairingOrigin(raw: string): string {
    return raw.trim().replace(/\/+$/, '');
}

export function buildPairingDeepLink(origin: string, code: string, deviceName?: string): string {
    const cleanOrigin = normalizePairingOrigin(origin);
    const cleanCode = code.trim();
    const params = new URLSearchParams();
    params.set('server', cleanOrigin);
    params.set('code', cleanCode);
    if (deviceName && deviceName.trim().length > 0) {
        params.set('name', deviceName.trim());
    }
    return `roxifile://pair?${params.toString()}`;
}

export function parsePairingDeepLink(raw: string): ParsedPairingLink | null {
    const match = raw.match(/roxifile:\/\/pair\?[^\s"'<>]+/i);
    const candidate = (match ? match[0] : raw).trim();
    if (!candidate.toLowerCase().startsWith('roxifile://pair?')) {
        return null;
    }

    const queryPart = candidate.slice('roxifile://pair?'.length);
    const params = new URLSearchParams(queryPart);
    const server = normalizePairingOrigin(params.get('server') ?? '');
    const code = (params.get('code') ?? '').trim();
    const name = params.get('name')?.trim();

    if (!server || !code.startsWith('rxp_')) {
        return null;
    }
    if (!/^https?:\/\/[^/\s]+/i.test(server)) {
        return null;
    }

    return name ? { server, code, name } : { server, code };
}
