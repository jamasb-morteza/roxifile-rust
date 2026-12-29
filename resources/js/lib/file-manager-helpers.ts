import { parseByteCount } from './byte-units.ts';
import type { FileEntry, Folder, Locale } from './catalog-ui.ts';
import { isEncryptedCatalogEntry } from './protected-transfer.ts';
import type { MusicTrack } from '../components/music/player-state.ts';

export type CatalogItem = (Folder & { kind: 'directory' }) | (FileEntry & { kind: 'file' });

export type FileKindFilter = 'all' | 'folders' | 'audio' | 'images' | 'video' | 'documents' | 'protected';
export type FileSortKey = 'default' | 'name' | 'size' | 'type' | 'favorites';
export type SortDirection = 'asc' | 'desc';

const AUDIO_EXTENSIONS = new Set(['mp3', 'flac', 'wav', 'ogg', 'opus', 'm4a', 'aac', 'oga']);
const IMAGE_EXTENSIONS = new Set(['png', 'jpg', 'jpeg', 'gif', 'webp', 'avif', 'bmp', 'svg']);
const VIDEO_EXTENSIONS = new Set(['mp4', 'webm', 'mkv', 'mov', 'm4v', 'avi']);
const DOCUMENT_EXTENSIONS = new Set([
    'pdf',
    'doc',
    'docx',
    'odt',
    'xls',
    'xlsx',
    'ods',
    'ppt',
    'pptx',
    'odp',
    'txt',
    'md',
    'csv',
    'json',
    'xml',
    'rtf',
]);

function normalizedExt(file: FileEntry): string {
    if (file.extension && file.extension.trim()) return file.extension.trim().toLowerCase().replace(/^\./, '');
    const dot = file.name.lastIndexOf('.');
    return dot > 0 ? file.name.slice(dot + 1).toLowerCase() : '';
}

export function isPlayableAudioFile(file: FileEntry): boolean {
    if (file.trashed || isEncryptedCatalogEntry(file)) return false;
    const mime = file.mime_type.toLowerCase();
    if (mime.startsWith('audio/') || mime === 'application/ogg') return true;
    return AUDIO_EXTENSIONS.has(normalizedExt(file));
}

export function isPreviewableImageFile(file: FileEntry): boolean {
    if (file.trashed || isEncryptedCatalogEntry(file)) return false;
    return file.mime_type.toLowerCase().startsWith('image/');
}

export function isPreviewableVideoFile(file: FileEntry): boolean {
    if (file.trashed || isEncryptedCatalogEntry(file)) return false;
    const mime = file.mime_type.toLowerCase();
    return mime.startsWith('video/') || mime === 'application/mp4';
}

export function stripAudioExtension(name: string): string {
    const dot = name.lastIndexOf('.');
    if (dot <= 0) return name;
    const ext = name.slice(dot + 1).toLowerCase();
    return AUDIO_EXTENSIONS.has(ext) ? name.slice(0, dot) : name;
}

export function fileTrackId(fileId: string): string {
    return `file:${fileId}`;
}

export function fileEntryToMusicTrack(file: FileEntry, folderLabel: string): MusicTrack {
    const versionPin = file.current_version === undefined ? '' : `?version=${file.current_version}`;
    return {
        id: fileTrackId(file.id),
        title: stripAudioExtension(file.name),
        artist: folderLabel,
        album: folderLabel,
        duration: 0,
        source: `/files/${file.id}/preview${versionPin}`,
    };
}

export function buildAudioQueueFromFiles(files: readonly FileEntry[], folderLabel: string): MusicTrack[] {
    return files.filter(isPlayableAudioFile).map((file) => fileEntryToMusicTrack(file, folderLabel));
}

export function isDocumentFile(file: FileEntry): boolean {
    if (isEncryptedCatalogEntry(file)) return false;
    const mime = file.mime_type.toLowerCase();
    if (mime === 'application/pdf' || mime.startsWith('text/')) return true;
    if (mime.includes('wordprocessingml') || mime.includes('spreadsheetml') || mime.includes('presentationml')) {
        return true;
    }
    return DOCUMENT_EXTENSIONS.has(normalizedExt(file));
}

export function matchesFileKindFilter(entry: CatalogItem, filter: FileKindFilter): boolean {
    if (filter === 'all') return true;
    if (filter === 'folders') return entry.kind === 'directory';
    if (entry.kind !== 'file') return false;
    switch (filter) {
        case 'protected':
            return isEncryptedCatalogEntry(entry);
        case 'audio':
            return isPlayableAudioFile(entry);
        case 'images':
            return (
                !isEncryptedCatalogEntry(entry) &&
                (entry.mime_type.toLowerCase().startsWith('image/') || IMAGE_EXTENSIONS.has(normalizedExt(entry)))
            );
        case 'video':
            return (
                !isEncryptedCatalogEntry(entry) &&
                (entry.mime_type.toLowerCase().startsWith('video/') ||
                    entry.mime_type.toLowerCase() === 'application/mp4' ||
                    VIDEO_EXTENSIONS.has(normalizedExt(entry)))
            );
        case 'documents':
            return isDocumentFile(entry);
    }
}

export function availableKindFilters(
    entries: readonly CatalogItem[],
): Array<{ kind: Exclude<FileKindFilter, 'all'>; count: number }> {
    const ordered: Exclude<FileKindFilter, 'all'>[] = ['folders', 'audio', 'images', 'video', 'documents', 'protected'];
    const out: Array<{ kind: Exclude<FileKindFilter, 'all'>; count: number }> = [];
    for (const kind of ordered) {
        let count = 0;
        for (const entry of entries) {
            if (matchesFileKindFilter(entry, kind)) count++;
        }
        if (count > 0) out.push({ kind, count });
    }
    return out;
}

export function filterAndSortCatalogEntries<T extends CatalogItem>(
    entries: readonly T[],
    options: {
        query: string;
        kindFilter: FileKindFilter;
        sortBy: FileSortKey;
        sortDir: SortDirection;
    },
): T[] {
    const needle = options.query.trim().toLocaleLowerCase();
    const filtered = entries.filter((entry) => {
        if (!matchesFileKindFilter(entry, options.kindFilter)) return false;
        if (!needle) return true;
        if (entry.name.toLocaleLowerCase().includes(needle)) return true;
        if (entry.kind === 'file') {
            if (entry.original_name.toLocaleLowerCase().includes(needle)) return true;
            if (entry.mime_type.toLocaleLowerCase().includes(needle)) return true;
            if (entry.tags.some((tag) => tag.toLocaleLowerCase().includes(needle))) return true;
        }
        return false;
    });

    const sortBy = options.sortBy;
    if (sortBy === 'default') return filtered;

    const dir = options.sortDir === 'desc' ? -1 : 1;
    return [...filtered].sort((a, b) => {
        // Keep folders grouped ahead of files for non-size sorts.
        if (sortBy !== 'size' && a.kind !== b.kind) {
            return a.kind === 'directory' ? -1 : 1;
        }
        switch (sortBy) {
            case 'name':
                return a.name.localeCompare(b.name, undefined, { numeric: true, sensitivity: 'base' }) * dir;
            case 'size': {
                const aBytes = a.kind === 'file' ? parseByteCount(a.size_bytes) : -1n;
                const bBytes = b.kind === 'file' ? parseByteCount(b.size_bytes) : -1n;
                if (aBytes === bBytes) {
                    return a.name.localeCompare(b.name, undefined, { numeric: true, sensitivity: 'base' });
                }
                return (aBytes < bBytes ? -1 : 1) * dir;
            }
            case 'type': {
                const aType = a.kind === 'directory' ? '' : a.mime_type;
                const bType = b.kind === 'directory' ? '' : b.mime_type;
                const cmp = aType.localeCompare(bType);
                if (cmp !== 0) return cmp * dir;
                return a.name.localeCompare(b.name, undefined, { numeric: true, sensitivity: 'base' });
            }
            case 'favorites': {
                const aFav = a.kind === 'file' && a.favorite ? 1 : 0;
                const bFav = b.kind === 'file' && b.favorite ? 1 : 0;
                if (aFav !== bFav) return (bFav - aFav) * dir;
                return a.name.localeCompare(b.name, undefined, { numeric: true, sensitivity: 'base' });
            }
        }
    });
}

export function humanFileTypeLabel(entry: CatalogItem, locale: Locale): string {
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    if (entry.kind === 'directory') return t('Folder', 'پوشه');
    if (isEncryptedCatalogEntry(entry)) return t('Protected (E2EE)', 'محافظت‌شده (E2EE)');
    const mime = entry.mime_type.toLowerCase();
    const ext = normalizedExt(entry).toUpperCase();
    if (mime.startsWith('audio/') || mime === 'application/ogg' || AUDIO_EXTENSIONS.has(ext.toLowerCase())) {
        return ext ? `${t('Audio', 'صدا')} · ${ext}` : t('Audio', 'صدا');
    }
    if (mime.startsWith('image/')) {
        return ext ? `${t('Image', 'تصویر')} · ${ext}` : t('Image', 'تصویر');
    }
    if (mime.startsWith('video/') || mime === 'application/mp4') {
        return ext ? `${t('Video', 'ویدیو')} · ${ext}` : t('Video', 'ویدیو');
    }
    if (mime === 'application/pdf' || ext === 'PDF') return 'PDF';
    if (['XLS', 'XLSX', 'ODS', 'CSV'].includes(ext) || mime.includes('spreadsheet')) {
        return ext ? `${t('Spreadsheet', 'جدول')} · ${ext}` : t('Spreadsheet', 'جدول');
    }
    if (['DOC', 'DOCX', 'ODT', 'RTF'].includes(ext) || mime.includes('wordprocessing')) {
        return ext ? `${t('Document', 'سند')} · ${ext}` : t('Document', 'سند');
    }
    if (['PPT', 'PPTX', 'ODP'].includes(ext) || mime.includes('presentation')) {
        return ext ? `${t('Slides', 'ارائه')} · ${ext}` : t('Slides', 'ارائه');
    }
    if (mime.includes('zip') || mime.includes('compressed') || ['ZIP', 'RAR', '7Z', 'TAR', 'GZ'].includes(ext)) {
        return ext ? `${t('Archive', 'آرشیو')} · ${ext}` : t('Archive', 'آرشیو');
    }
    if (mime.startsWith('text/') || ['TXT', 'MD', 'JSON', 'XML'].includes(ext)) {
        return ext ? `${t('Text', 'متن')} · ${ext}` : t('Text', 'متن');
    }
    return ext ? `${t('File', 'فایل')} · ${ext}` : t('File', 'فایل');
}

export function summarizeCatalogEntries(entries: readonly CatalogItem[]): {
    folderCount: number;
    fileCount: number;
    audioCount: number;
    totalBytes: bigint;
} {
    let folderCount = 0;
    let fileCount = 0;
    let audioCount = 0;
    let totalBytes = 0n;
    for (const entry of entries) {
        if (entry.kind === 'directory') {
            folderCount++;
        } else {
            fileCount++;
            totalBytes += parseByteCount(entry.size_bytes);
            if (isPlayableAudioFile(entry)) audioCount++;
        }
    }
    return { folderCount, fileCount, audioCount, totalBytes };
}

export function formatBigIntBytes(size: bigint): string {
    const units = ['B', 'KiB', 'MiB', 'GiB', 'TiB'];
    let divisor = 1n;
    let index = 0;
    while (index < units.length - 1 && size >= divisor * 1024n) {
        divisor *= 1024n;
        index++;
    }
    return index === 0
        ? `${size.toString()} B`
        : `${(size / divisor).toString()}.${(((size % divisor) * 10n) / divisor).toString()} ${units[index]}`;
}
