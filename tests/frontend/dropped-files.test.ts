import assert from 'node:assert/strict';
import { test } from 'node:test';
import {
    MAX_DROPPED_DEPTH,
    MAX_DROPPED_ENTRIES,
    MAX_DROPPED_FILES,
    readDroppedFiles,
} from '../../resources/js/lib/dropped-files.ts';

type MockEntry = {
    name: string;
    isFile: boolean;
    isDirectory: boolean;
    file?: (success: (file: File) => void) => void;
    createReader?: () => { readEntries: (success: (entries: MockEntry[]) => void) => void };
};

function fileEntry(name: string): MockEntry {
    const file = new File(['data'], name);
    return { name, isFile: true, isDirectory: false, file: (success: (file: File) => void) => success(file) };
}

function directoryEntry(name: string, ...batches: MockEntry[][]): MockEntry {
    const queued = [...batches];
    return {
        name,
        isFile: false,
        isDirectory: true,
        createReader: () => ({
            readEntries: (success: (entries: MockEntry[]) => void) => success(queued.shift() ?? []),
        }),
    };
}

void test('dropped folders preserve nested relative paths and ignore empty folders', async () => {
    const nested = directoryEntry('album', [fileEntry('song.mp3')], []);
    const root = directoryEntry('Music', [nested, directoryEntry('empty', [])], []);
    const result = await readDroppedFiles([{ getAsFile: () => null, webkitGetAsEntry: () => root }]);
    assert.deepEqual(
        result.map(({ file, folders }) => [file.name, folders]),
        [['song.mp3', ['Music', 'album']]],
    );
});

void test('dropped folder traversal enforces path depth and file count before enqueue', async () => {
    let root = fileEntry('payload.bin');
    for (let i = 0; i < MAX_DROPPED_DEPTH + 1; i++) root = directoryEntry('d' + i, [root]);
    await assert.rejects(
        readDroppedFiles([{ getAsFile: () => null, webkitGetAsEntry: () => root }]),
        /depth limit: 32/,
    );

    const tooMany = Array.from({ length: MAX_DROPPED_FILES + 1 }, (_, i) => fileEntry('f' + i));
    const folder = directoryEntry('large', tooMany, []);
    await assert.rejects(
        readDroppedFiles([{ getAsFile: () => null, webkitGetAsEntry: () => folder }]),
        /Drop limit: 100 files/,
    );
});

void test('dropped empty directory trees have a bounded traversal budget', async () => {
    const empties = Array.from({ length: MAX_DROPPED_ENTRIES + 1 }, (_, i) => directoryEntry('empty-' + i, []));
    const root = directoryEntry('root', empties, []);
    await assert.rejects(
        readDroppedFiles([{ getAsFile: () => null, webkitGetAsEntry: () => root }]),
        /traversal limit: 1000 entries/,
    );
});

void test('flat dropped files work when directory-entry APIs are unavailable', async () => {
    const file = new File(['x'], 'plain.txt');
    const result = await readDroppedFiles([{ getAsFile: () => file }]);
    assert.deepEqual(
        result.map(({ file: value, folders }) => [value.name, folders]),
        [['plain.txt', []]],
    );
});

void test('unreadable dropped folders fail with a folder-picker fallback', async () => {
    await assert.rejects(
        readDroppedFiles([{ getAsFile: () => null }]),
        /cannot read dropped folders; use the folder picker/,
    );
});
