import { parseByteCount } from './byte-units.ts';

export type TransferStatusTone = 'active' | 'waiting' | 'complete' | 'danger' | 'neutral';

const EXTENSION_MIME_MAP: Record<string, string> = {
    mp3: 'audio/mpeg',
    flac: 'audio/mpeg',
    wav: 'audio/mpeg',
    ogg: 'audio/mpeg',
    opus: 'audio/mpeg',
    m4a: 'audio/mpeg',
    aac: 'audio/mpeg',
    png: 'image/jpeg',
    jpg: 'image/jpeg',
    jpeg: 'image/jpeg',
    gif: 'image/jpeg',
    webp: 'image/jpeg',
    avif: 'image/jpeg',
    svg: 'image/jpeg',
    mp4: 'video/mp4',
    webm: 'video/mp4',
    mkv: 'video/mp4',
    mov: 'video/mp4',
    pdf: 'application/pdf',
    zip: 'application/zip',
    rar: 'application/zip',
    '7z': 'application/zip',
    tar: 'application/zip',
    gz: 'application/zip',
    csv: 'text/csv',
    xls: 'text/csv',
    xlsx: 'text/csv',
    ods: 'text/csv',
    doc: 'text/plain',
    docx: 'text/plain',
    odt: 'text/plain',
    txt: 'text/plain',
    md: 'text/plain',
    json: 'application/json',
    xml: 'application/json',
    html: 'application/json',
    js: 'application/json',
    ts: 'application/json',
};

export function inferTransferMime(filename: string): string | null {
    const trimmed = filename.trim();
    const dot = trimmed.lastIndexOf('.');
    if (dot <= 0 || dot === trimmed.length - 1) return null;
    const ext = trimmed.slice(dot + 1).toLowerCase();
    return EXTENSION_MIME_MAP[ext] ?? null;
}

export function transferToneForState(state: string, expired = false): TransferStatusTone {
    if (expired && state !== 'completed' && state !== 'cancelled' && state !== 'failed') {
        return 'danger';
    }
    switch (state) {
        case 'completed':
        case 'ready':
            return 'complete';
        case 'failed':
        case 'expired':
            return 'danger';
        case 'paused':
        case 'retry_waiting':
        case 'needs_review':
        case 'reselect':
        case 'review':
        case 'offline':
            return 'waiting';
        case 'transferring':
        case 'publishing':
        case 'verifying':
        case 'ready_to_publish':
        case 'ingress':
        case 'encrypt':
        case 'create':
        case 'fingerprint':
            return 'active';
        default:
            return 'neutral';
    }
}

export function transferProgressPercent(transferred: string, total: string, completed = false): number {
    let size = 0n;
    let done = 0n;
    try {
        size = parseByteCount(total);
        done = parseByteCount(transferred);
    } catch {
        return completed ? 100 : 0;
    }
    if (size === 0n) return completed ? 100 : 0;
    if (done >= size) return 100;
    return Number((done * 100n) / size);
}

export function sumBigIntRates(rates: Iterable<bigint>): bigint {
    let sum = 0n;
    for (const rate of rates) {
        if (rate > 0n) sum += rate;
    }
    return sum;
}
