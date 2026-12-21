import assert from 'node:assert/strict';
import test from 'node:test';
import {
    buildPlaylistQueryString,
    canAddPlaylistTracks,
    canCopyPlaylistTrack,
    canEditPlaylistMeta,
    canRemovePlaylistTrack,
    isSafeImageFile,
    moveTrackId,
} from '../../resources/js/components/music/playlist-helpers.ts';

void test('moveTrackId reorders items up and down without mutating input', () => {
    const initial = ['10', '20', '30'];
    assert.deepEqual(moveTrackId(initial, '20', 'up'), ['20', '10', '30']);
    assert.deepEqual(moveTrackId(initial, '20', 'down'), ['10', '30', '20']);
    assert.equal(moveTrackId(initial, '10', 'up'), initial);
    assert.equal(moveTrackId(initial, '30', 'down'), initial);
    assert.equal(moveTrackId(initial, '99', 'up'), initial);
    assert.deepEqual(initial, ['10', '20', '30']);
});

void test('playlist permission helpers enforce owner/editor/contributor/viewer rules', () => {
    const base = {
        kind: 'manual',
        collaborative: true,
        allow_contributor_copy: true,
        encrypted: false,
    };
    const meta = [
        { track_id: '1', added_by_user_id: '10', copy_authorized: false },
        { track_id: '2', added_by_user_id: '20', copy_authorized: true },
        { track_id: '3', added_by_user_id: '20', copy_authorized: false },
    ];

    assert.equal(canEditPlaylistMeta({ role: 'owner' }), true);
    assert.equal(canEditPlaylistMeta({ role: 'editor' }), true);
    assert.equal(canEditPlaylistMeta({ role: 'contributor' }), false);
    assert.equal(canEditPlaylistMeta({ role: 'viewer' }), false);

    assert.equal(canAddPlaylistTracks({ role: 'contributor', playlist: base }), true);
    assert.equal(canAddPlaylistTracks({ role: 'contributor', playlist: { ...base, collaborative: false } }), false);
    assert.equal(canAddPlaylistTracks({ role: 'owner', playlist: { ...base, kind: 'smart' } }), false);

    assert.equal(canRemovePlaylistTrack({ role: 'owner', playlist: base, track_meta: meta }, '10', '2'), true);
    assert.equal(canRemovePlaylistTrack({ role: 'editor', playlist: base, track_meta: meta }, '30', '2'), true);
    assert.equal(canRemovePlaylistTrack({ role: 'contributor', playlist: base, track_meta: meta }, '20', '2'), true);
    assert.equal(canRemovePlaylistTrack({ role: 'contributor', playlist: base, track_meta: meta }, '20', '1'), false);
    assert.equal(canRemovePlaylistTrack({ role: 'viewer', playlist: base, track_meta: meta }, '40', '2'), false);

    assert.equal(canCopyPlaylistTrack({ role: 'owner', playlist: base, track_meta: meta }, '10', '2'), true);
    assert.equal(canCopyPlaylistTrack({ role: 'owner', playlist: base, track_meta: meta }, '10', '3'), false);
    assert.equal(canCopyPlaylistTrack({ role: 'contributor', playlist: base, track_meta: meta }, '20', '2'), false);
    assert.equal(
        canCopyPlaylistTrack({ role: 'owner', playlist: { ...base, encrypted: true }, track_meta: meta }, '10', '2'),
        false,
    );
    assert.equal(
        canCopyPlaylistTrack(
            { role: 'owner', playlist: { ...base, allow_contributor_copy: false }, track_meta: meta },
            '10',
            '2',
        ),
        false,
    );
    assert.equal(canCopyPlaylistTrack({ role: null, playlist: base, track_meta: meta }, null, '2'), false);
});

void test('isSafeImageFile rejects SVG, trashed, and non-image files', () => {
    assert.equal(isSafeImageFile({ trashed: false, mime_type: 'image/png', extension: 'png' }), true);
    assert.equal(isSafeImageFile({ trashed: false, mime_type: 'image/webp', extension: 'webp' }), true);
    assert.equal(isSafeImageFile({ trashed: false, mime_type: '', extension: 'jpg' }), true);
    assert.equal(isSafeImageFile({ trashed: false, mime_type: 'image/svg+xml', extension: 'svg' }), false);
    assert.equal(isSafeImageFile({ trashed: true, mime_type: 'image/png', extension: 'png' }), false);
    assert.equal(isSafeImageFile({ trashed: false, mime_type: 'audio/mpeg', extension: 'mp3' }), false);
});

void test('buildPlaylistQueryString omits empty values and preserves filters', () => {
    assert.equal(buildPlaylistQueryString({}), '');
    assert.equal(
        buildPlaylistQueryString({ q: ' focus ', folderId: '12', kind: 'smart', tag: 'Chill' }),
        '?q=focus&folder_id=12&kind=smart&tag=Chill',
    );
    assert.equal(buildPlaylistQueryString({ kind: 'invalid', q: '   ' }), '');
});
