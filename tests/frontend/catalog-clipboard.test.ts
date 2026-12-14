import assert from 'node:assert/strict';
import { test } from 'node:test';
import {
    canPasteClipboard,
    CATALOG_CLIPBOARD_STORAGE_KEY,
    clearCatalogClipboard,
    isClipboardCutItem,
    loadCatalogClipboard,
    saveCatalogClipboard,
    stageCatalogClipboard,
} from '../../resources/js/lib/catalog-clipboard.ts';

function memoryStorage() {
    const map = new Map<string, string>();
    return {
        map,
        getItem: (k: string) => map.get(k) ?? null,
        setItem: (k: string, v: string) => {
            map.set(k, v);
        },
        removeItem: (k: string) => {
            map.delete(k);
        },
    };
}

void test('stageCatalogClipboard deduplicates items, enforces cap, and ignores empty input', () => {
    assert.equal(stageCatalogClipboard('copy', [], null, 'user-1'), null);

    const staged = stageCatalogClipboard(
        'copy',
        [
            { kind: 'file', id: '1', name: 'A.txt' },
            { kind: 'file', id: '1', name: 'A.txt' },
            { kind: 'directory', id: '1', name: 'Folder 1' },
            { kind: 'file', id: '2', name: 'B.txt' },
        ],
        '10',
        'user-1',
        3,
    );
    assert.ok(staged);
    assert.equal(staged.mode, 'copy');
    assert.equal(staged.sourceDirectory, '10');
    assert.equal(staged.items.length, 3);
    assert.deepEqual(
        staged.items.map((i) => `${i.kind}:${i.id}`),
        ['file:1', 'directory:1', 'file:2'],
    );
});

void test('save/load/clear enforce owner scoping and survive storage serialization', () => {
    const storage = memoryStorage();
    const staged = stageCatalogClipboard('cut', [{ kind: 'file', id: '7', name: 'Notes.txt' }], null, 'owner-a');
    assert.ok(staged);
    saveCatalogClipboard(staged, storage);
    assert.ok(storage.map.has(CATALOG_CLIPBOARD_STORAGE_KEY));

    const loadedSame = loadCatalogClipboard('owner-a', storage);
    assert.ok(loadedSame);
    assert.equal(loadedSame.mode, 'cut');
    assert.equal(loadedSame.items[0].name, 'Notes.txt');

    assert.equal(loadCatalogClipboard('owner-b', storage), null);

    clearCatalogClipboard(storage);
    assert.equal(loadCatalogClipboard('owner-a', storage), null);
});

void test('canPasteClipboard prevents invalid targets and same-folder cut no-ops', () => {
    const cutRoot = stageCatalogClipboard(
        'cut',
        [
            { kind: 'file', id: '7', name: 'Notes.txt' },
            { kind: 'directory', id: '20', name: 'Docs' },
        ],
        null,
        'owner-a',
    );
    assert.equal(canPasteClipboard(cutRoot, null, { trash: false }), false);
    assert.equal(canPasteClipboard(cutRoot, '20', { trash: false }), false);
    assert.equal(canPasteClipboard(cutRoot, '30', { trash: true }), false);
    assert.equal(canPasteClipboard(cutRoot, '30', { trash: false, collection: 'favorites' }), false);
    assert.equal(canPasteClipboard(cutRoot, '30', { trash: false, unavailable: true }), false);
    assert.equal(canPasteClipboard(cutRoot, '30', { trash: false }), true);

    const copyRoot = stageCatalogClipboard('copy', [{ kind: 'file', id: '7', name: 'Notes.txt' }], null, 'owner-a');
    assert.equal(canPasteClipboard(copyRoot, null, { trash: false }), true);
    assert.equal(canPasteClipboard(copyRoot, '30', { trash: false }), true);

    assert.equal(isClipboardCutItem(cutRoot, 'file', '7'), true);
    assert.equal(isClipboardCutItem(cutRoot, 'file', '99'), false);
    assert.equal(isClipboardCutItem(copyRoot, 'file', '7'), false);
});
