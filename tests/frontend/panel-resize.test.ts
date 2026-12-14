import assert from 'node:assert/strict';
import { test } from 'node:test';
import {
    clampSidebarWidth,
    computeResizedSidebarWidth,
    DEFAULT_SIDEBAR_WIDTH,
    MAX_SIDEBAR_WIDTH,
    MIN_SIDEBAR_WIDTH,
    nextSidebarWidthForKey,
    readStoredSidebarWidth,
    SIDEBAR_KEYBOARD_STEP,
    SIDEBAR_WIDTH_STORAGE_KEY,
    writeStoredSidebarWidth,
} from '../../resources/js/lib/panel-resize.ts';

void test('clampSidebarWidth bounds values and rejects non-finite input', () => {
    assert.equal(clampSidebarWidth(240), 240);
    assert.equal(clampSidebarWidth(120), MIN_SIDEBAR_WIDTH);
    assert.equal(clampSidebarWidth(900), MAX_SIDEBAR_WIDTH);
    assert.equal(clampSidebarWidth('272.6'), 273);
    assert.equal(clampSidebarWidth('not-a-number'), DEFAULT_SIDEBAR_WIDTH);
    assert.equal(clampSidebarWidth(Number.NaN), DEFAULT_SIDEBAR_WIDTH);
});

void test('computeResizedSidebarWidth respects LTR and RTL pointer delta', () => {
    assert.equal(computeResizedSidebarWidth(240, 32, 'ltr'), 272);
    assert.equal(computeResizedSidebarWidth(240, -32, 'ltr'), 208);
    assert.equal(computeResizedSidebarWidth(240, -32, 'rtl'), 272);
    assert.equal(computeResizedSidebarWidth(240, 32, 'rtl'), 208);
    assert.equal(computeResizedSidebarWidth(MAX_SIDEBAR_WIDTH, 100, 'ltr'), MAX_SIDEBAR_WIDTH);
    assert.equal(computeResizedSidebarWidth(MIN_SIDEBAR_WIDTH, -100, 'ltr'), MIN_SIDEBAR_WIDTH);
});

void test('nextSidebarWidthForKey handles arrows, bounds, reset, and unknown keys', () => {
    assert.equal(nextSidebarWidthForKey(240, 'ArrowRight', 'ltr'), 240 + SIDEBAR_KEYBOARD_STEP);
    assert.equal(nextSidebarWidthForKey(240, 'ArrowLeft', 'ltr'), 240 - SIDEBAR_KEYBOARD_STEP);
    assert.equal(nextSidebarWidthForKey(240, 'ArrowLeft', 'rtl'), 240 + SIDEBAR_KEYBOARD_STEP);
    assert.equal(nextSidebarWidthForKey(240, 'ArrowRight', 'rtl'), 240 - SIDEBAR_KEYBOARD_STEP);
    assert.equal(nextSidebarWidthForKey(280, 'Home', 'ltr'), MIN_SIDEBAR_WIDTH);
    assert.equal(nextSidebarWidthForKey(240, 'End', 'rtl'), MAX_SIDEBAR_WIDTH);
    assert.equal(nextSidebarWidthForKey(300, 'Enter', 'ltr'), DEFAULT_SIDEBAR_WIDTH);
    assert.equal(nextSidebarWidthForKey(300, '0', 'ltr'), DEFAULT_SIDEBAR_WIDTH);
    assert.equal(nextSidebarWidthForKey(240, 'Space', 'ltr'), null);
});

void test('readStoredSidebarWidth and writeStoredSidebarWidth handle storage and errors safely', () => {
    const store = new Map<string, string>();
    const storage = {
        getItem: (key: string) => store.get(key) ?? null,
        setItem: (key: string, val: string) => {
            store.set(key, val);
        },
    };
    assert.equal(readStoredSidebarWidth(storage), DEFAULT_SIDEBAR_WIDTH);
    writeStoredSidebarWidth(500, storage);
    assert.equal(store.get(SIDEBAR_WIDTH_STORAGE_KEY), String(MAX_SIDEBAR_WIDTH));
    assert.equal(readStoredSidebarWidth(storage), MAX_SIDEBAR_WIDTH);

    const broken = {
        getItem: () => {
            throw new Error('blocked');
        },
        setItem: () => {
            throw new Error('blocked');
        },
    };
    assert.equal(readStoredSidebarWidth(broken), DEFAULT_SIDEBAR_WIDTH);
    writeStoredSidebarWidth(260, broken);
});
