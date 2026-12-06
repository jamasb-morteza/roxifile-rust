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

const MAX_PARTS = 32;
const MAX_TOTAL_XML = 8 * 1024 * 1024;
const MAX_OUTPUT = 200_000;
const MAX_LINES = 10_000;
const MAX_NODES = 100_000;
export const documentExtensions = ['docx', 'odt', 'xlsx', 'ods', 'pptx', 'odp'] as const;
type ZipEntry = { offset: number; packed: number; size: number; method: number; crc: number; flags: number };
const allowedMember = (name: string) =>
    ['word/document.xml', 'content.xml', 'xl/sharedStrings.xml', 'xl/workbook.xml', 'ppt/presentation.xml'].includes(
        name,
    ) || /^(xl\/worksheets\/sheet|ppt\/slides\/slide)[1-9][0-9]{0,8}\.xml$/.test(name);

// Only index bounded, explicitly allowlisted members. Never resolve package relationships.
function zipDirectory(data: Uint8Array<ArrayBuffer>) {
    if (data.length > MAX_ARCHIVE || data.length < 22) throw invalid();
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
    const entries = new Map<string, ZipEntry>();
    let cursor = start;
    for (let i = 0; i < count; i++) {
        if (cursor + 46 > end || u32(cursor) !== 0x02014b50 || u16(cursor + 34) !== 0) throw invalid();
        const len = u16(cursor + 28);
        const next = cursor + 46 + len + u16(cursor + 30) + u16(cursor + 32);
        if (next > end) throw invalid();
        const name = decoder.decode(data.subarray(cursor + 46, cursor + 46 + len));
        if (allowedMember(name)) {
            if (entries.has(name)) throw invalid();
            entries.set(name, {
                offset: u32(cursor + 42),
                packed: u32(cursor + 20),
                size: u32(cursor + 24),
                method: u16(cursor + 10),
                crc: u32(cursor + 16),
                flags: u16(cursor + 8),
            });
        }
        const lower = name.toLowerCase();
        if (lower.endsWith('vbaproject.bin') || lower.startsWith('basic/') || lower.startsWith('scripts/'))
            throw invalid();
        cursor = next;
    }
    if (cursor !== end) throw invalid();
    return { start, entries };
}

export async function zipXml(data: Uint8Array<ArrayBuffer>, member: string, signal: AbortSignal): Promise<string> {
    return extractXml(data, zipDirectory(data), member, signal);
}

async function extractXml(
    data: Uint8Array<ArrayBuffer>,
    directory: ReturnType<typeof zipDirectory>,
    member: string,
    signal: AbortSignal,
) {
    signal.throwIfAborted();
    const found = directory.entries.get(member);
    if (!found) throw invalid();
    const { start } = directory;
    const view = new DataView(data.buffer, data.byteOffset, data.byteLength);
    const u16 = (at: number) => view.getUint16(at, true);
    const u32 = (at: number) => view.getUint32(at, true);
    const decoder = new TextDecoder('utf-8', { fatal: true });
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

const WORD = 'http://schemas.openxmlformats.org/wordprocessingml/2006/main';
const SHEET = 'http://schemas.openxmlformats.org/spreadsheetml/2006/main';
const SLIDE = 'http://schemas.openxmlformats.org/presentationml/2006/main';
const DRAWING = 'http://schemas.openxmlformats.org/drawingml/2006/main';
const OFFICE = 'urn:oasis:names:tc:opendocument:xmlns:office:1.0';
const TEXT = 'urn:oasis:names:tc:opendocument:xmlns:text:1.0';
const TABLE = 'urn:oasis:names:tc:opendocument:xmlns:table:1.0';
const DRAW = 'urn:oasis:names:tc:opendocument:xmlns:drawing:1.0';

function parseXml(xml: string, ns: string, root: string): Element {
    const parsed = new DOMParser().parseFromString(xml, 'application/xml');
    const element = parsed.documentElement;
    if (
        parsed.doctype ||
        parsed.getElementsByTagNameNS('*', 'parsererror').length ||
        element.namespaceURI !== ns ||
        element.localName !== root ||
        element.getElementsByTagName('*').length > MAX_NODES
    )
        throw invalid();
    const stack: { node: Element; depth: number }[] = [{ node: element, depth: 1 }];
    while (stack.length) {
        const { node, depth } = stack.pop()!;
        if (depth > 64) throw invalid();
        for (const child of node.children) stack.push({ node: child, depth: depth + 1 });
    }
    return element;
}

const children = (element: Element, ns: string, name: string) =>
    Array.from(element.children).filter((child) => child.namespaceURI === ns && child.localName === name);
const first = (element: Element, ns: string, name: string) => children(element, ns, name)[0];
function boundedJoin(nodes: HTMLCollectionOf<Element>, separator: string, leaf = false) {
    const values: string[] = [];
    let length = 0;
    for (const node of nodes) {
        if (leaf && node.childElementCount) throw invalid();
        const value = node.textContent ?? '';
        length += value.length + separator.length;
        if (length > MAX_OUTPUT || values.length >= MAX_LINES) throw invalid();
        values.push(value);
    }
    return values.join(separator);
}
const richText = (element: Element, ns: string) => boundedJoin(element.getElementsByTagNameNS(ns, 't'), '', true);

export async function documentText(url: string, size: number, extension: string, signal: AbortSignal) {
    if (!documentExtensions.some((ext) => ext === extension)) throw invalid();
    const data = await boundedSource(url, size, 'application/octet-stream', MAX_ARCHIVE, signal);
    const directory = zipDirectory(data);
    let totalXml = 0;
    let parts = 0;
    const xml = async (member: string, ns: string, root: string) => {
        signal.throwIfAborted();
        const entry = directory.entries.get(member);
        if (!entry || ++parts > MAX_PARTS || (totalXml += entry.size) > MAX_TOTAL_XML) throw invalid();
        return parseXml(await extractXml(data, directory, member, signal), ns, root);
    };
    const lines: string[] = [];
    let length = 0;
    function line(value: string) {
        signal.throwIfAborted();
        if (value.length > MAX_OUTPUT - length) throw invalid();
        // Keep document output literal, and prevent invisible direction/control
        // characters from spoofing neighbouring labels.
        // eslint-disable-next-line no-control-regex -- deliberately sanitize untrusted document text
        value = value.replace(/[\x00-\x08\x0b\x0c\x0e-\x1f\x7f-\x9f\u202a-\u202e\u2066-\u2069]/g, '\ufffd');
        length += value.length + 1;
        if (lines.length >= MAX_LINES || length > MAX_OUTPUT) throw invalid();
        lines.push(value);
    }
    function paragraphs(element: Element, ns: string, rich: boolean) {
        const nodes = element.getElementsByTagNameNS(ns, 'p');
        if (nodes.length > MAX_LINES) throw invalid();
        for (const paragraph of nodes) line(rich ? richText(paragraph, ns) : (paragraph.textContent ?? ''));
    }
    function numbered(prefix: string) {
        const members = [...directory.entries.keys()].filter((name) => name.startsWith(prefix));
        if (!members.length || members.length > MAX_PARTS) throw invalid();
        return members.sort((a, b) => Number(a.slice(prefix.length, -4)) - Number(b.slice(prefix.length, -4)));
    }
    if (extension === 'docx') {
        const root = await xml('word/document.xml', WORD, 'document');
        const body = first(root, WORD, 'body');
        if (!body) throw invalid();
        paragraphs(body, WORD, true);
    } else if (extension === 'xlsx') {
        await xml('xl/workbook.xml', SHEET, 'workbook');
        const shared: string[] = [];
        if (directory.entries.has('xl/sharedStrings.xml')) {
            const strings = await xml('xl/sharedStrings.xml', SHEET, 'sst');
            for (const item of children(strings, SHEET, 'si')) {
                if (shared.length >= MAX_LINES) throw invalid();
                shared.push(richText(item, SHEET));
            }
        }
        for (const name of numbered('xl/worksheets/sheet')) {
            const root = await xml(name, SHEET, 'worksheet');
            const sheet = first(root, SHEET, 'sheetData');
            if (!sheet) throw invalid();
            line('Sheet part ' + name.slice('xl/worksheets/sheet'.length, -4));
            for (const row of children(sheet, SHEET, 'row')) {
                for (const cell of children(row, SHEET, 'c')) {
                    const address = cell.getAttribute('r');
                    if (address && !/^[A-Z]{1,3}[1-9][0-9]{0,6}$/.test(address)) throw invalid();
                    const type = cell.getAttribute('t');
                    let value = first(cell, SHEET, 'v')?.textContent ?? '';
                    if (type === 's') {
                        if (!/^(0|[1-9][0-9]{0,4})$/.test(value) || shared[Number(value)] === undefined)
                            throw invalid();
                        value = shared[Number(value)];
                    } else if (type === 'inlineStr') {
                        const inline = first(cell, SHEET, 'is');
                        if (!inline) throw invalid();
                        value = richText(inline, SHEET);
                    } else if (!value && first(cell, SHEET, 'f')) {
                        value = '[no cached value]';
                    }
                    // Cached literal values only; formulas never evaluated.
                    if (value) line((address ? address + ': ' : '') + value);
                }
            }
        }
    } else if (extension === 'pptx') {
        await xml('ppt/presentation.xml', SLIDE, 'presentation');
        for (const name of numbered('ppt/slides/slide')) {
            const root = await xml(name, SLIDE, 'sld');
            line('Slide part ' + name.slice('ppt/slides/slide'.length, -4));
            paragraphs(root, DRAWING, true);
        }
    } else {
        const root = await xml('content.xml', OFFICE, 'document-content');
        const body = first(root, OFFICE, 'body');
        const content =
            body &&
            first(body, OFFICE, extension === 'odt' ? 'text' : extension === 'ods' ? 'spreadsheet' : 'presentation');
        if (!content) throw invalid();
        if (extension === 'odt') paragraphs(content, TEXT, false);
        else if (extension === 'ods') {
            for (const table of children(content, TABLE, 'table')) {
                line('Sheet: ' + (table.getAttributeNS(TABLE, 'name') ?? ''));
                // Repeated rows/cells are shown once; no unbounded expansion.
                for (const row of table.getElementsByTagNameNS(TABLE, 'table-row')) {
                    for (const cell of children(row, TABLE, 'table-cell')) {
                        const value = boundedJoin(cell.getElementsByTagNameNS(TEXT, 'p'), ' ');
                        const cached =
                            cell.getAttributeNS(OFFICE, 'value') ??
                            cell.getAttributeNS(OFFICE, 'string-value') ??
                            cell.getAttributeNS(OFFICE, 'date-value') ??
                            cell.getAttributeNS(OFFICE, 'boolean-value') ??
                            '';
                        if (value || cached) line(value || cached);
                    }
                }
            }
        } else {
            for (const page of children(content, DRAW, 'page')) {
                line('Slide: ' + (page.getAttributeNS(DRAW, 'name') ?? ''));
                paragraphs(page, TEXT, false);
            }
        }
    }
    if (!lines.length) throw invalid();
    return lines.join('\n');
}
