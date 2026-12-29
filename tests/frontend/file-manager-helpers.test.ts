import assert from 'node:assert/strict';
import test from 'node:test';
import type { FileEntry } from '../../resources/js/lib/catalog-ui.ts';
import {
    availableKindFilters,
    buildAudioQueueFromFiles,
    fileEntryToMusicTrack,
    fileTrackId,
    filterAndSortCatalogEntries,
    formatBigIntBytes,
    humanFileTypeLabel,
    isPlayableAudioFile,
    isPreviewableImageFile,
    isPreviewableVideoFile,
    stripAudioExtension,
    summarizeCatalogEntries,
    type CatalogItem,
} from '../../resources/js/lib/file-manager-helpers.ts';

function makeFile(overrides: Partial<FileEntry> & { id: string; name: string }): FileEntry {
    return {
        original_name: overrides.name,
        size_bytes: '1024',
        mime_type: 'application/octet-stream',
        extension: null,
        sha256: 'a'.repeat(64),
        directory_id: null,
        trashed: false,
        tags: [],
        ...overrides,
    };
}

void test('isPlayableAudioFile and media predicates respect trashed and ROXIF001 encrypted files', () => {
    const mp3 = makeFile({ id: '1', name: 'Dawn.mp3', mime_type: 'audio/mpeg', extension: 'mp3' });
    const opusByExt = makeFile({
        id: '2',
        name: 'Voice.opus',
        mime_type: 'application/octet-stream',
        extension: 'opus',
    });
    const ogg = makeFile({ id: '3', name: 'Clip.ogg', mime_type: 'application/ogg' });
    const trashedAudio = makeFile({ id: '4', name: 'Old.mp3', mime_type: 'audio/mpeg', trashed: true });
    const encryptedAudio = makeFile({
        id: '5',
        name: 'secret.mp3.roxif',
        mime_type: 'application/x-roxifile-encrypted',
    });
    const png = makeFile({ id: '6', name: 'Photo.png', mime_type: 'image/png', extension: 'png' });
    const encryptedImg = makeFile({
        id: '7',
        name: 'secret.png.roxif',
        mime_type: 'application/x-roxifile-encrypted',
    });
    const mp4 = makeFile({ id: '8', name: 'Clip.mp4', mime_type: 'video/mp4', extension: 'mp4' });

    assert.equal(isPlayableAudioFile(mp3), true);
    assert.equal(isPlayableAudioFile(opusByExt), true);
    assert.equal(isPlayableAudioFile(ogg), true);
    assert.equal(isPlayableAudioFile(trashedAudio), false);
    assert.equal(isPlayableAudioFile(encryptedAudio), false);
    assert.equal(isPlayableAudioFile(png), false);

    assert.equal(isPreviewableImageFile(png), true);
    assert.equal(isPreviewableImageFile(encryptedImg), false);
    assert.equal(isPreviewableVideoFile(mp4), true);
    assert.equal(isPreviewableVideoFile(encryptedAudio), false);
});

void test('stripAudioExtension, fileEntryToMusicTrack, and buildAudioQueueFromFiles isolate IDs and pin versions', () => {
    assert.equal(stripAudioExtension('Midnight Echo.flac'), 'Midnight Echo');
    assert.equal(stripAudioExtension('track.MP3'), 'track');
    assert.equal(stripAudioExtension('.mp3'), '.mp3');
    assert.equal(stripAudioExtension('notes.txt'), 'notes.txt');

    const a1 = makeFile({ id: '10', name: 'First.mp3', mime_type: 'audio/mpeg', current_version: 3 });
    const txt = makeFile({ id: '11', name: 'Readme.txt', mime_type: 'text/plain' });
    const secret = makeFile({
        id: '12',
        name: 'vault.mp3.roxif',
        mime_type: 'application/x-roxifile-encrypted',
    });
    const a2 = makeFile({ id: '13', name: 'Second.m4a', mime_type: 'audio/mp4', extension: 'm4a' });

    assert.equal(fileTrackId('10'), 'file:10');
    const track = fileEntryToMusicTrack(a1, 'Ambient Folder');
    assert.deepEqual(track, {
        id: 'file:10',
        title: 'First',
        artist: 'Ambient Folder',
        album: 'Ambient Folder',
        duration: 0,
        source: '/files/10/preview?version=3',
    });

    const queue = buildAudioQueueFromFiles([a1, txt, secret, a2], 'Mixtape');
    assert.deepEqual(
        queue.map((t) => [t.id, t.title, t.source]),
        [
            ['file:10', 'First', '/files/10/preview?version=3'],
            ['file:13', 'Second', '/files/13/preview'],
        ],
    );
});

void test('filterAndSortCatalogEntries handles queries, tags, kinds, BigInt sizes, and default order', () => {
    const items: CatalogItem[] = [
        { kind: 'directory', id: 'd1', name: 'Projects', parent_id: null, trashed: false },
        {
            kind: 'file',
            ...makeFile({
                id: 'f1',
                name: 'Huge.bin',
                size_bytes: '9007199254740993',
                mime_type: 'application/octet-stream',
            }),
        },
        {
            kind: 'file',
            ...makeFile({
                id: 'f2',
                name: 'Song.mp3',
                size_bytes: '2048',
                mime_type: 'audio/mpeg',
                extension: 'mp3',
                tags: ['chill'],
                favorite: true,
            }),
        },
        {
            kind: 'file',
            ...makeFile({
                id: 'f3',
                name: 'secret.txt.roxif',
                size_bytes: '512',
                mime_type: 'application/x-roxifile-encrypted',
            }),
        },
        {
            kind: 'file',
            ...makeFile({
                id: 'f4',
                name: 'Report.pdf',
                size_bytes: '4096',
                mime_type: 'application/pdf',
                extension: 'pdf',
            }),
        },
    ];

    // Default preserves original sequence untouched.
    assert.deepEqual(
        filterAndSortCatalogEntries(items, { query: '', kindFilter: 'all', sortBy: 'default', sortDir: 'asc' }).map(
            (i) => i.id,
        ),
        ['d1', 'f1', 'f2', 'f3', 'f4'],
    );

    // Search matches tags case-insensitively.
    assert.deepEqual(
        filterAndSortCatalogEntries(items, {
            query: 'CHILL',
            kindFilter: 'all',
            sortBy: 'default',
            sortDir: 'asc',
        }).map((i) => i.id),
        ['f2'],
    );

    // Kind filters isolate protected, audio, documents, folders.
    assert.deepEqual(
        filterAndSortCatalogEntries(items, {
            query: '',
            kindFilter: 'protected',
            sortBy: 'default',
            sortDir: 'asc',
        }).map((i) => i.id),
        ['f3'],
    );
    assert.deepEqual(
        filterAndSortCatalogEntries(items, {
            query: '',
            kindFilter: 'documents',
            sortBy: 'default',
            sortDir: 'asc',
        }).map((i) => i.id),
        ['f4'],
    );

    // BigInt descending size sort orders Huge.bin (9007199254740993) strictly first.
    assert.deepEqual(
        filterAndSortCatalogEntries(items, { query: '', kindFilter: 'all', sortBy: 'size', sortDir: 'desc' }).map(
            (i) => i.id,
        ),
        ['f1', 'f4', 'f2', 'f3', 'd1'],
    );

    // Favorites sort keeps folders grouped ahead of files, with favorite file first.
    assert.deepEqual(
        filterAndSortCatalogEntries(items, {
            query: '',
            kindFilter: 'all',
            sortBy: 'favorites',
            sortDir: 'asc',
        }).map((i) => i.id),
        ['d1', 'f2', 'f1', 'f4', 'f3'],
    );

    assert.deepEqual(availableKindFilters(items), [
        { kind: 'folders', count: 1 },
        { kind: 'audio', count: 1 },
        { kind: 'documents', count: 1 },
        { kind: 'protected', count: 1 },
    ]);
});

void test('humanFileTypeLabel and summarizeCatalogEntries produce localized labels and BigInt totals', () => {
    const folder: CatalogItem = { kind: 'directory', id: 'd1', name: 'Docs', parent_id: null, trashed: false };
    const mp3: CatalogItem = {
        kind: 'file',
        ...makeFile({
            id: '1',
            name: 'Mix.mp3',
            mime_type: 'audio/mpeg',
            extension: 'mp3',
            size_bytes: '9007199254740993',
        }),
    };
    const secret: CatalogItem = {
        kind: 'file',
        ...makeFile({
            id: '2',
            name: 'enc.roxif',
            mime_type: 'application/x-roxifile-encrypted',
            size_bytes: '7',
        }),
    };

    assert.equal(humanFileTypeLabel(folder, 'en'), 'Folder');
    assert.equal(humanFileTypeLabel(folder, 'fa'), 'پوشه');
    assert.equal(humanFileTypeLabel(mp3, 'en'), 'Audio · MP3');
    assert.equal(humanFileTypeLabel(mp3, 'fa'), 'صدا · MP3');
    assert.equal(humanFileTypeLabel(secret, 'en'), 'Protected (E2EE)');
    assert.equal(humanFileTypeLabel(secret, 'fa'), 'محافظت‌شده (E2EE)');

    const summary = summarizeCatalogEntries([folder, mp3, secret]);
    assert.equal(summary.folderCount, 1);
    assert.equal(summary.fileCount, 2);
    assert.equal(summary.audioCount, 1);
    assert.equal(summary.totalBytes, 9007199254741000n);
    assert.equal(formatBigIntBytes(1024n), '1.0 KiB');
    assert.equal(formatBigIntBytes(512n), '512 B');
});
