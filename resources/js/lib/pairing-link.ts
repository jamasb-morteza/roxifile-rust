export interface ParsedPairingLink {
    server: string;
    code: string;
    name?: string;
}

export type ClientPlatformSlug = 'linux' | 'windows' | 'macos' | 'android' | 'ios';

export interface ClientArtifactVariant {
    arch: string;
    filename: string;
    download_url: string;
    sha256_url: string;
    hosted_locally: boolean;
    available: boolean;
    size_bytes: string | null;
    sha256: string | null;
}

export interface ClientPlatformCatalog {
    platform: string;
    supported: boolean;
    available: boolean;
    hosted_locally: boolean;
    install_script_url: string | null;
    download_url: string | null;
    sha256_url: string | null;
    recommended_install_command: string | null;
    default_arch: string | null;
    variants: ClientArtifactVariant[];
}

export interface ClientDownloadsCatalog {
    origin: string;
    platforms: ClientPlatformCatalog[];
}

export function normalizePairingOrigin(raw: string): string {
    return raw.trim().replace(/\/+$/, '');
}

export function normalizeClientPlatform(platform?: string): ClientPlatformSlug {
    switch (platform?.trim().toLowerCase()) {
        case 'windows':
            return 'windows';
        case 'macos':
            return 'macos';
        case 'android':
            return 'android';
        case 'ios':
            return 'ios';
        case 'linux':
        case 'nas':
        default:
            return 'linux';
    }
}

export function shellSingleQuote(value: string): string {
    return `'${value.replace(/'/g, "'\\''")}'`;
}

export function powershellSingleQuote(value: string): string {
    return `'${value.replace(/'/g, "''")}'`;
}

export function buildInstallCommand(origin: string, platform: string): string | null {
    const cleanOrigin = normalizePairingOrigin(origin);
    if (!cleanOrigin) return null;
    const normalized = normalizeClientPlatform(platform);
    switch (normalized) {
        case 'linux':
            return `curl -fsSL ${cleanOrigin}/clients/linux/install.sh | sh`;
        case 'macos':
            return `curl -fsSL ${cleanOrigin}/clients/macos/install.sh | sh`;
        case 'windows':
            return `irm ${cleanOrigin}/clients/windows/install.ps1 | iex`;
        case 'android':
        case 'ios':
            return null;
    }
}

export function buildInstallAndConnectCommand(origin: string, platform: string, deepLink: string): string | null {
    const cleanOrigin = normalizePairingOrigin(origin);
    if (!cleanOrigin) return null;
    const normalized = normalizeClientPlatform(platform);
    switch (normalized) {
        case 'linux':
            return `curl -fsSL ${cleanOrigin}/clients/linux/install.sh | sh -s -- --link ${shellSingleQuote(deepLink)}`;
        case 'macos':
            return `curl -fsSL ${cleanOrigin}/clients/macos/install.sh | sh -s -- --link ${shellSingleQuote(deepLink)}`;
        case 'windows':
            return `$env:ROXIFILE_PAIR_LINK=${powershellSingleQuote(deepLink)}; irm ${cleanOrigin}/clients/windows/install.ps1 | iex`;
        case 'android':
        case 'ios':
            return null;
    }
}

export function buildConnectCommand(platform: string, deepLink: string): string {
    const normalized = normalizeClientPlatform(platform);
    if (normalized === 'windows') {
        return `roxifile-mesh-agent.exe connect ${powershellSingleQuote(deepLink)} --folder "$env:USERPROFILE\\RoxiFile"`;
    }
    return `roxifile-mesh-agent connect ${shellSingleQuote(deepLink)} --folder ~/RoxiFile`;
}

export function buildClientDownloadUrl(origin: string, platform: string, arch?: string): string | null {
    const cleanOrigin = normalizePairingOrigin(origin);
    if (!cleanOrigin) return null;
    const normalized = normalizeClientPlatform(platform);
    if (normalized === 'ios') return null;
    const base = `${cleanOrigin}/clients/${normalized}/download`;
    if (arch && arch.trim().length > 0) {
        return `${base}?arch=${encodeURIComponent(arch.trim())}`;
    }
    return base;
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
