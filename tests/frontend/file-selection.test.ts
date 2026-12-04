import assert from 'node:assert/strict';
import { test } from 'node:test';
import {
    allLoaded,
    allowedDrop,
    itemKey,
    MAX_SELECTION,
    selectedItems,
    selectItems,
} from '../../resources/js/lib/file-selection.ts';

const keys = ['directory:7', 'file:7', 'file:9007199254740993', 'file:9223372036854775807'];
void test('selection preserves separate namespaces and BIGINT identity', () => {
    const entries = [
        { kind: 'file' as const, id: '7' },
        { kind: 'directory' as const, id: '7' },
        { kind: 'file' as const, id: '9007199254740993' },
    ];
    const a = selectItems(keys, new Set(), null, keys[0], false, false);
    const b = selectItems(keys, a, keys[0], keys[1], true, false);
    assert.deepEqual([...b], keys.slice(0, 2));
    assert.deepEqual(selectedItems(entries, b).map(itemKey), ['file:7', 'directory:7']);
    assert.deepEqual([...selectItems(keys, b, keys[1], keys[0], true, false)], ['file:7']);
});
void test('shift range follows visual ordering, including reversed range', () => {
    assert.deepEqual([...selectItems(keys, new Set(), keys[2], keys[0], false, true)], keys.slice(0, 3));
    assert.deepEqual(
        [...selectItems(keys, new Set([keys[3]]), keys[0], keys[1], true, true)],
        [keys[3], keys[0], keys[1]],
    );
    assert.deepEqual([...selectItems(keys, new Set(), null, keys[2], false, true)], [keys[2]]);
});
void test('selection cap is enforced on toggle, range and select loaded', () => {
    const large = Array.from({ length: 150 }, (_, i) => 'file:' + String(i + 1));
    const all = allLoaded(large);
    assert.equal(all.size, MAX_SELECTION);
    assert.deepEqual(selectItems(large, all, large[0], large[149], true, false), all);
    assert.equal(selectItems(large, new Set(), large[0], large[149], false, true).size, MAX_SELECTION);
    assert.equal(selectItems(large, all, large[0], large[0], true, false).size, 99);
});
void test('internal move drop rejects same folder and selected folder targets', () => {
    const items = [
        { kind: 'directory' as const, id: '7' },
        { kind: 'file' as const, id: '8' },
    ];
    assert.equal(allowedDrop(items, '7', null), false);
    assert.equal(allowedDrop(items, null, null), false);
    assert.equal(allowedDrop(items, '8', null), true);
    assert.equal(allowedDrop(items, null, '9'), true);
    assert.equal(allowedDrop([], null, '9'), false);
});
