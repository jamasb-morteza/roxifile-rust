import test from 'node:test';
import assert from 'node:assert/strict';
import {
    assignableRoles,
    canManageMember,
    permits,
    grantStatus,
    parseLimit,
    parseExpiry,
    type Workspace,
} from '../../resources/js/components/sharing/sharing-state.ts';
void test('legacy hierarchy and owner/manager delegation boundaries', () => {
    assert.equal(permits('uploader', 'downloader'), true);
    assert.equal(permits('viewer', 'downloader'), false);
    assert.deepEqual(assignableRoles('viewer'), []);
    assert.deepEqual(assignableRoles('manager'), ['viewer', 'downloader', 'uploader', 'editor']);
    assert.ok(assignableRoles('owner').includes('manager'));
    const w: Workspace = {
        id: 'w',
        name: 'W',
        description: '',
        role: 'manager',
        actorId: '1',
        members: [],
        files: [],
        invitations: [],
        activity: [],
    };
    assert.equal(canManageMember(w, { id: '2', name: 'Owner', role: 'owner' }), false);
    assert.equal(canManageMember(w, { id: '3', name: 'Manager', role: 'manager' }), false);
    assert.equal(canManageMember(w, { id: '1', name: 'Me', role: 'viewer' }), false);
    assert.equal(canManageMember(w, { id: '9007199254740993', name: 'Viewer', role: 'viewer' }), true);
});
void test('revocation, expiration and usage limit are distinct', () => {
    const now = Date.parse('2026-12-06T12:00:00Z'),
        g = { revoked: false, expires: null, limit: 10, used: 2 };
    assert.equal(grantStatus(g, now), 'active');
    assert.equal(grantStatus({ ...g, used: 10 }, now), 'exhausted');
    assert.equal(grantStatus({ ...g, expires: '2026-12-06T12:00:00Z' }, now), 'expired');
    assert.equal(grantStatus({ ...g, expires: 'invalid' }, now), 'expired');
    assert.equal(grantStatus({ ...g, revoked: true, used: 10 }, now), 'revoked');
});
void test('limit and expiration input reject invalid values', () => {
    assert.equal(parseLimit(''), null);
    assert.equal(parseLimit('100000'), 100000);
    for (const v of ['0', '01', '-1', '1.5', '1e2', '100001', ' 1']) assert.throws(() => parseLimit(v));
    const now = Date.parse('2026-12-06T12:00:00Z');
    assert.equal(parseExpiry('', now), null);
    assert.throws(() => parseExpiry('2026-12-01T00:00:00Z', now));
    assert.equal(parseExpiry('2026-12-07T12:00:00Z', now), '2026-12-07T12:00:00.000Z');
});
