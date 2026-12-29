import assert from 'node:assert/strict';
import test from 'node:test';
import {
    formatExifCamera,
    formatExifCoordinates,
    formatExifDimensions,
    formatExifExposure,
    formatGalleryDayHeading,
    galleryDayKey,
    galleryItemTimestamp,
    groupGalleryItemsByDate,
    normalizeGalleryDensity,
    type GalleryExifSummary,
    type GalleryItemSummary,
} from '../../resources/js/lib/gallery-helpers.ts';

function item(id: string, createdAtUnix: string, takenAtUnix?: string | null): GalleryItemSummary {
    return {
        id,
        name: `photo-${id}.jpg`,
        mime_type: 'image/jpeg',
        size_bytes: '1024',
        favorite: false,
        created_at_unix: createdAtUnix,
        taken_at_unix: takenAtUnix ?? null,
        preview_url: `/files/${id}/preview`,
        download_url: `/files/${id}/download`,
    };
}

void test('galleryItemTimestamp prefers valid capture time over catalog upload time', () => {
    assert.deepEqual(galleryItemTimestamp(item('1', '1700000000', '1650000000')), {
        unix: '1650000000',
        source: 'captured',
    });
    assert.deepEqual(galleryItemTimestamp(item('2', '1700000000', null)), {
        unix: '1700000000',
        source: 'added',
    });
    assert.deepEqual(galleryItemTimestamp(item('3', '0', '0')), {
        unix: null,
        source: 'added',
    });
});

void test('groupGalleryItemsByDate groups by UTC day descending and puts unknown dates last', () => {
    const groups = groupGalleryItemsByDate([
        item('1', '1704067200'), // 2024-01-01
        item('2', '1704067200', '1735689600'), // captured 2025-01-01
        item('3', '1704153600'), // 2024-01-02
        item('4', '1704157200'), // 2024-01-02
        item('5', 'invalid'),
    ]);
    assert.deepEqual(
        groups.map((g) => [g.key, g.items.map((x) => x.id)]),
        [
            ['2025-01-01', ['2']],
            ['2024-01-02', ['3', '4']],
            ['2024-01-01', ['1']],
            ['unknown', ['5']],
        ],
    );
    assert.equal(galleryDayKey('1735689600'), '2025-01-01');
    assert.equal(formatGalleryDayHeading('unknown', 'en'), 'Unknown date');
    assert.equal(formatGalleryDayHeading('unknown', 'fa'), 'تاریخ نامشخص');
    assert.ok(formatGalleryDayHeading('2025-01-01', 'en').includes('2025'));
});

void test('EXIF formatters deduplicate make/model and omit absent fields', () => {
    const full: GalleryExifSummary = {
        width: 4000,
        height: 3000,
        orientation: 1,
        taken_at_unix: '1735689600',
        camera_make: 'Canon',
        camera_model: 'Canon EOS R6',
        lens_model: 'RF 50mm',
        iso: 400,
        f_number: 2.8,
        exposure_time: '1/250s',
        focal_length_mm: 50,
        gps_latitude: 35.688889,
        gps_longitude: 51.388889,
    };
    assert.equal(formatExifCamera(full), 'Canon EOS R6');
    assert.equal(formatExifCamera({ ...full, camera_model: 'EOS R6' }), 'Canon EOS R6');
    assert.equal(formatExifExposure(full), 'f/2.8 · 1/250s · ISO 400 · 50 mm');
    assert.equal(formatExifDimensions(full), '4000 × 3000');
    assert.equal(formatExifCoordinates(full), '35.68889, 51.38889');

    const empty: GalleryExifSummary = {
        width: null,
        height: null,
        orientation: null,
        taken_at_unix: null,
        camera_make: null,
        camera_model: null,
        lens_model: null,
        iso: null,
        f_number: null,
        exposure_time: null,
        focal_length_mm: null,
        gps_latitude: null,
        gps_longitude: null,
    };
    assert.equal(formatExifCamera(empty), null);
    assert.equal(formatExifExposure(empty), null);
    assert.equal(formatExifDimensions(empty), null);
    assert.equal(formatExifCoordinates(empty), null);
});

void test('normalizeGalleryDensity accepts cozy/compact and falls back safely', () => {
    assert.equal(normalizeGalleryDensity('compact'), 'compact');
    assert.equal(normalizeGalleryDensity('cozy'), 'cozy');
    assert.equal(normalizeGalleryDensity('dense'), 'cozy');
    assert.equal(normalizeGalleryDensity(null, 'compact'), 'compact');
});
