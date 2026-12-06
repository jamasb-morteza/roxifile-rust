import test from 'node:test';
import assert from 'node:assert/strict';
import {
    validDay,
    assetDay,
    groupAssets,
    dayLabel,
    filterAssets,
    adjacentAsset,
    updateAlbumMembers,
    type GalleryAsset,
} from '../../resources/js/components/gallery/gallery-state.ts';
const sample = (
    id: string,
    captureDate: string | null,
    addedDate: string | null,
    kind: 'photo' | 'video' = 'photo',
): GalleryAsset => ({
    id,
    name: 'Sample ' + id,
    kind,
    mime: 'image/png',
    sizeBytes: '1',
    captureDate,
    addedDate,
    thumbnail: null,
    source: '/fixture',
});
void test('gallery day grouping prefers capture date and never invents missing dates', () => {
    assert.equal(validDay('2026-02-29'), false);
    assert.equal(validDay('2024-02-29'), true);
    assert.equal(validDay('2026-12-01T10:00:00Z'), false);
    const a = sample('1', '2026-12-01', '2026-12-06');
    const b = sample('2', '2026-02-30', '2026-12-02');
    const c = sample('3', null, null);
    assert.deepEqual(assetDay(a), { date: '2026-12-01', source: 'capture' });
    assert.deepEqual(assetDay(b), { date: '2026-12-02', source: 'added' });
    assert.deepEqual(assetDay(c), { date: null, source: 'unknown' });
    assert.deepEqual(
        groupAssets([a, c, b]).map((g) => g.date),
        ['2026-12-02', '2026-12-01', null],
    );
    assert.equal(dayLabel('2026-12-01', 'en'), 'December 1, 2026');
    assert.equal(dayLabel(null, 'fa'), 'تاریخ نامشخص');
});
void test('gallery filtering combines type, view, album membership, month and search', () => {
    const a = sample('9007199254740993', '2026-12-01', null);
    const b = sample('9007199254740995', null, '2026-12-02', 'video');
    const c = sample('3', null, null);
    const data = [a, b, c];
    const album = { id: 'a', name: 'Album', assetIds: [a.id, b.id] };
    assert.deepEqual(filterAssets(data, 'album', [], album, 'sample', 'video', '2026-12'), [b]);
    assert.deepEqual(filterAssets(data, 'favorites', [a.id], undefined, '', 'all', ''), [a]);
    assert.deepEqual(filterAssets(data, 'photos', [], undefined, '', 'all', 'unknown'), [c]);
    assert.deepEqual(filterAssets(data, 'videos', [], undefined, '', 'photo', ''), []);
});
void test('album mutations affect membership only, retain exact IDs and do not duplicate originals', () => {
    const album = { id: 'a', name: 'Album', assetIds: ['9007199254740993'] };
    const updated = updateAlbumMembers(album, ['9007199254740993', '9007199254740995'], 'add');
    assert.deepEqual(updated.assetIds, ['9007199254740993', '9007199254740995']);
    assert.deepEqual(updateAlbumMembers(updated, ['9007199254740993'], 'remove').assetIds, ['9007199254740995']);
    assert.deepEqual(album.assetIds, ['9007199254740993']);
});
void test('viewer navigation stops at boundaries and retains asset identity', () => {
    const a = sample('1', null, null),
        b = sample('2', null, null);
    assert.equal(adjacentAsset([a, b], '1', -1), undefined);
    assert.equal(adjacentAsset([a, b], '1', 1), b);
    assert.equal(adjacentAsset([a, b], '2', 1), undefined);
    assert.equal(adjacentAsset([a, b], 'missing', 1), undefined);
});
