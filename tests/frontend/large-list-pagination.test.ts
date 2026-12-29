import assert from 'node:assert/strict';
import { test } from 'node:test';
import {
    PAGE_SIZE_OPTIONS,
    VIRTUALIZE_THRESHOLD,
    appendUniqueById,
    buildPageWindow,
    computePagination,
    normalizePageSize,
    parsePageInput,
    url,
} from '../../resources/js/lib/catalog-ui.ts';

void test('page size normalization and constants match contract', () => {
    assert.deepEqual([...PAGE_SIZE_OPTIONS], [25, 50, 100, 200]);
    assert.equal(VIRTUALIZE_THRESHOLD, 100);
    for (const opt of PAGE_SIZE_OPTIONS) {
        assert.equal(normalizePageSize(opt), opt);
        assert.equal(normalizePageSize(String(opt)), opt);
    }
    for (const invalid of [0, -1, 30, 201, 'abc', null, undefined]) {
        assert.equal(normalizePageSize(invalid), 50);
    }
});

void test('computePagination calculates page bounds and availability', () => {
    assert.deepEqual(computePagination(0, 1, 50), {
        total: 0,
        perPage: 50,
        totalPages: 1,
        currentPage: 1,
        hasPrev: false,
        hasNext: false,
        start: 0,
        end: 0,
    });
    assert.deepEqual(computePagination(150, 3, 25), {
        total: 150,
        perPage: 25,
        totalPages: 6,
        currentPage: 3,
        hasPrev: true,
        hasNext: true,
        start: 51,
        end: 75,
    });
    // Clamps out-of-range requested pages safely.
    assert.equal(computePagination(150, 99, 50).currentPage, 3);
    assert.equal(computePagination(150, 0, 50).currentPage, 1);
});

void test('parsePageInput rejects invalid and out-of-bounds numbers', () => {
    assert.equal(parsePageInput('1', 6), 1);
    assert.equal(parsePageInput(' 6 ', 6), 6);
    for (const bad of ['', '0', '-2', '7', '1.5', 'abc']) {
        assert.equal(parsePageInput(bad, 6), null);
    }
});

void test('url encodes per_page and page cleanly without colliding with before cursor', () => {
    assert.equal(url('/files/verified', null, false, undefined, false, 50, 1), '/files/verified');
    assert.equal(
        url('/files/verified', '12', false, undefined, false, 25, 3),
        '/files/verified?directory=12&page=3&per_page=25',
    );
    assert.equal(url('/files/verified', null, false, '44', false, 200, 3), '/files/verified?before=44&per_page=200');
});

void test('appendUniqueById merges pages without duplicates and buildPageWindow stays compact', () => {
    const merged = appendUniqueById(
        [
            { id: '1', name: 'a' },
            { id: '2', name: 'b' },
        ],
        [
            { id: '2', name: 'b-dup' },
            { id: '3', name: 'c' },
        ],
    );
    assert.deepEqual(merged, [
        { id: '1', name: 'a' },
        { id: '2', name: 'b' },
        { id: '3', name: 'c' },
    ]);

    assert.deepEqual(buildPageWindow(1, 1), []);
    assert.deepEqual(buildPageWindow(2, 4), [1, 2, 3, 4]);
    assert.deepEqual(buildPageWindow(1, 10), [1, 2, 'ellipsis', 10]);
    assert.deepEqual(buildPageWindow(5, 10), [1, 'ellipsis', 4, 5, 6, 'ellipsis', 10]);
    assert.deepEqual(buildPageWindow(10, 10), [1, 'ellipsis', 9, 10]);
});
