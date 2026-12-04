const MAX_ARCHIVE = 8 * 1024 * 1024;
const MAX_XML = 2 * 1024 * 1024;
const MAX_ENTRIES = 2048;
const invalid = () => new Error('Unsupported or malformed document');

export async function boundedSource(url: string, size: number, mime: string, max: number, signal: AbortSignal) {
    if (!Number.isSafeInteger(size) || size < 1 || size > max) throw invalid();
    const response = await fetch(url, { credentials: 'same-origin', redirect: 'error', signal });
    if (
        response.status !== 200 ||
        response.headers.get('content-type')?.split(';')[0] !== mime ||
        Number(response.headers.get('content-length')) !== size ||
        !response.body
    )
        throw invalid();
    const data = new Uint8Array(size);
    const reader = response.body.getReader();
    let offset = 0;
    try {
        for (;;) {
            const { done, value } = await reader.read();
            if (done) break;
            if (offset + value.length > size) throw invalid();
            data.set(value, offset);
            offset += value.length;
        }
    } finally {
        await reader.cancel().catch(() => undefined);
        reader.releaseLock();
    }
    if (offset !== size) throw invalid();
    return data;
}

function crc32(data: Uint8Array) {
    let crc = -1;
    for (const byte of data) {
        crc ^= byte;
        for (let bit = 0; bit < 8; bit++) crc = (crc >>> 1) ^ (crc & 1 ? 0xedb88320 : 0);
    }
    return (crc ^ -1) >>> 0;
}

// Read only one explicitly allowlisted member; never extract to disk or resolve ZIP relationships.
export async function zipXml(data: Uint8Array<ArrayBuffer>, member: string, signal: AbortSignal): Promise<string> {
    if (!['word/document.xml', 'content.xml'].includes(member) || data.length > MAX_ARCHIVE || data.length < 22)
        throw invalid();
    const view = new DataView(data.buffer, data.byteOffset, data.byteLength);
    const u16 = (at: number) => view.getUint16(at, true);
    const u32 = (at: number) => view.getUint32(at, true);
    if (u32(0) !== 0x04034b50) throw invalid();
    let end = data.length - 22;
    const min = Math.max(0, end - 65535);
    while (end >= min && !(u32(end) === 0x06054b50 && end + 22 + u16(end + 20) === data.length)) end--;
    if (end < min || u16(end + 4) !== 0 || u16(end + 6) !== 0 || u16(end + 8) !== u16(end + 10)) throw invalid();
    const count = u16(end + 10);
    const start = u32(end + 16);
    if (count < 1 || count > MAX_ENTRIES || start + u32(end + 12) !== end) throw invalid();
    const decoder = new TextDecoder('utf-8', { fatal: true });
    let cursor = start;
    let found: { offset: number; packed: number; size: number; method: number; crc: number; flags: number } | undefined;
    for (let i = 0; i < count; i++) {
        if (cursor + 46 > end || u32(cursor) !== 0x02014b50 || u16(cursor + 34) !== 0) throw invalid();
        const len = u16(cursor + 28);
        const next = cursor + 46 + len + u16(cursor + 30) + u16(cursor + 32);
        if (next > end) throw invalid();
        const name = decoder.decode(data.subarray(cursor + 46, cursor + 46 + len));
        if (name === member) {
            if (found) throw invalid();
            found = {
                offset: u32(cursor + 42),
                packed: u32(cursor + 20),
                size: u32(cursor + 24),
                method: u16(cursor + 10),
                crc: u32(cursor + 16),
                flags: u16(cursor + 8),
            };
        }
        // Macro-bearing packages are not document preview candidates.
        if (name.toLowerCase().endsWith('vbaproject.bin')) throw invalid();
        cursor = next;
    }
    if (cursor !== end || !found) throw invalid();
    const { offset, packed, size, method, crc, flags } = found;
    if (
        size < 1 ||
        size > MAX_XML ||
        packed < 1 ||
        packed > MAX_ARCHIVE ||
        (flags & ~0x808) !== 0 ||
        ![0, 8].includes(method) ||
        offset + 30 > start ||
        u32(offset) !== 0x04034b50 ||
        u16(offset + 6) !== flags ||
        u16(offset + 8) !== method
    )
        throw invalid();
    const nameEnd = offset + 30 + u16(offset + 26);
    const body = nameEnd + u16(offset + 28);
    if (body + packed > start || decoder.decode(data.subarray(offset + 30, nameEnd)) !== member) throw invalid();
    if (!(flags & 8) && (u32(offset + 14) !== crc || u32(offset + 18) !== packed || u32(offset + 22) !== size))
        throw invalid();
    const compressed = data.subarray(body, body + packed);
    let output: Uint8Array;
    if (method === 0) {
        if (packed !== size) throw invalid();
        output = compressed;
    } else {
        const stream = new Blob([compressed]).stream().pipeThrough(new DecompressionStream('deflate-raw'));
        const reader = stream.getReader();
        const abort = () => {
            void reader.cancel().catch(() => undefined);
        };
        signal.addEventListener('abort', abort, { once: true });
        output = new Uint8Array(size);
        let written = 0;
        try {
            for (;;) {
                signal.throwIfAborted();
                const { done, value } = await reader.read();
                if (done) break;
                if (written + value.length > size) throw invalid();
                output.set(value, written);
                written += value.length;
            }
            if (written !== size) throw invalid();
        } finally {
            signal.removeEventListener('abort', abort);
            await reader.cancel().catch(() => undefined);
            reader.releaseLock();
        }
    }
    signal.throwIfAborted();
    if (crc32(output) !== crc) throw invalid();
    const xml = decoder.decode(output);
    if (/<!\s*(DOCTYPE|ENTITY)/i.test(xml)) throw invalid();
    return xml;
}

export async function documentText(url: string, size: number, extension: string, signal: AbortSignal) {
    const data = await boundedSource(url, size, 'application/octet-stream', MAX_ARCHIVE, signal);
    const docx = extension === 'docx';
    const xml = await zipXml(data, docx ? 'word/document.xml' : 'content.xml', signal);
    const parsed = new DOMParser().parseFromString(xml, 'application/xml');
    const ns = docx
        ? 'http://schemas.openxmlformats.org/wordprocessingml/2006/main'
        : 'urn:oasis:names:tc:opendocument:xmlns:text:1.0';
    if (
        parsed.doctype ||
        parsed.getElementsByTagNameNS('*', 'parsererror').length ||
        (docx
            ? parsed.documentElement.namespaceURI !== ns || parsed.documentElement.localName !== 'document'
            : parsed.documentElement.namespaceURI !== 'urn:oasis:names:tc:opendocument:xmlns:office:1.0' ||
              parsed.documentElement.localName !== 'document-content')
    )
        throw invalid();
    const paragraphs = parsed.getElementsByTagNameNS(ns, 'p');
    if (paragraphs.length > 10_000) throw invalid();
    const lines: string[] = [];
    let length = 0;
    for (const paragraph of paragraphs) {
        const value = docx
            ? Array.from(paragraph.getElementsByTagNameNS(ns, 't'), (n) => n.textContent ?? '').join('')
            : (paragraph.textContent ?? '');
        length += value.length + 1;
        if (length > 200_000) throw invalid();
        lines.push(value);
    }
    if (!lines.length) throw invalid();
    return lines.join('\n');
}
