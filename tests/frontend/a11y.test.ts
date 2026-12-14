import assert from 'node:assert/strict';
import { test } from 'node:test';
import {
    contrastRatio,
    formatRouteAnnouncement,
    meetsWcagAA,
    nextMenuFocusIndex,
    nextTrappedFocusIndex,
    relativeLuminance,
} from '../../resources/js/lib/a11y.ts';

void test('nextMenuFocusIndex navigates vertically with wrapping and Home/End', () => {
    assert.equal(nextMenuFocusIndex(0, 0, 'ArrowDown'), null);
    assert.equal(nextMenuFocusIndex(-1, 4, 'ArrowDown'), 0);
    assert.equal(nextMenuFocusIndex(1, 4, 'ArrowDown'), 2);
    assert.equal(nextMenuFocusIndex(3, 4, 'ArrowDown'), 0);
    assert.equal(nextMenuFocusIndex(0, 4, 'ArrowUp'), 3);
    assert.equal(nextMenuFocusIndex(2, 4, 'ArrowUp'), 1);
    assert.equal(nextMenuFocusIndex(2, 4, 'Home'), 0);
    assert.equal(nextMenuFocusIndex(0, 4, 'End'), 3);
    assert.equal(nextMenuFocusIndex(1, 4, 'Enter'), null);
});

void test('nextTrappedFocusIndex wraps only at modal focus boundaries', () => {
    assert.equal(nextTrappedFocusIndex(0, 0, false), null);
    assert.equal(nextTrappedFocusIndex(-1, 3, false), 0);
    assert.equal(nextTrappedFocusIndex(1, 3, false), null);
    assert.equal(nextTrappedFocusIndex(2, 3, false), 0);
    assert.equal(nextTrappedFocusIndex(0, 3, true), 2);
    assert.equal(nextTrappedFocusIndex(2, 3, true), null);
    assert.equal(nextTrappedFocusIndex(1, 3, true), null);
});

void test('WCAG 2.1 luminance, contrastRatio, and threshold checks match spec', () => {
    assert.equal(relativeLuminance(0, 0, 0), 0);
    assert.equal(Math.round(relativeLuminance(255, 255, 255) * 1000) / 1000, 1);
    assert.equal(Math.round(contrastRatio([0, 0, 0], [255, 255, 255]) * 10) / 10, 21);
    assert.equal(Math.round(contrastRatio([118, 118, 118], [255, 255, 255]) * 100) / 100 >= 4.5, true);
    assert.equal(meetsWcagAA(4.5, 'normal-text'), true);
    assert.equal(meetsWcagAA(4.49, 'normal-text'), false);
    assert.equal(meetsWcagAA(3.0, 'ui-component'), true);
    assert.equal(meetsWcagAA(2.99, 'large-text'), false);
    assert.equal(meetsWcagAA(Number.NaN, 'normal-text'), false);
});

void test('formatRouteAnnouncement builds concise locale-safe announcements', () => {
    assert.equal(formatRouteAnnouncement('Files', 'Files', 'en'), 'Files');
    assert.equal(formatRouteAnnouncement('Search', 'Files', 'en'), 'Files — Search');
    assert.equal(formatRouteAnnouncement('', '', 'en'), 'Page loaded');
    assert.equal(formatRouteAnnouncement('', '', 'fa'), 'صفحه بارگذاری شد');
    assert.equal(formatRouteAnnouncement('جستجو', 'فایل‌ها', 'fa'), 'فایل‌ها — جستجو');
});
