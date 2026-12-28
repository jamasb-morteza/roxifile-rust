import assert from 'node:assert/strict';
import test from 'node:test';
import {
    OPEN_TRUST_LIMITATIONS,
    TRUST_BOUNDARY_ROWS,
    TRUST_GUIDING_PRINCIPLE,
    protectionBadgeCopy,
    vaultIrreversibleLossCopy,
} from '../../resources/js/lib/trust-privacy.ts';

void test('trust boundary table covers all five honest categories in EN and FA', () => {
    assert.equal(TRUST_BOUNDARY_ROWS.length, 5);
    const ids = TRUST_BOUNDARY_ROWS.map((row) => row.id);
    assert.deepEqual(ids, ['protected-files', 'standard-files', 'recovery-kit', 'admin-audit', 'web-delivery']);
    for (const row of TRUST_BOUNDARY_ROWS) {
        assert.ok(row.category.en.length > 0 && row.category.fa.length > 0);
        assert.ok(row.whereStored.en.length > 0 && row.whereStored.fa.length > 0);
        assert.ok(row.visibility.en.length > 0 && row.visibility.fa.length > 0);
    }
    assert.ok(TRUST_GUIDING_PRINCIPLE.en.includes('opt-in'));
    assert.ok(TRUST_GUIDING_PRINCIPLE.fa.includes('خصوصی'));
    assert.ok(OPEN_TRUST_LIMITATIONS.length >= 3);
});

void test('protection badges distinguish Protected (E2EE) from Standard and warn on Recovery Kit loss', () => {
    const protEn = protectionBadgeCopy('protected', 'en');
    const stdEn = protectionBadgeCopy('standard', 'en');
    const dirEn = protectionBadgeCopy('standard-folder', 'en');
    assert.equal(protEn.label, 'Protected (E2EE)');
    assert.equal(stdEn.label, 'Standard');
    assert.notEqual(protEn.label, stdEn.label);
    assert.match(dirEn.title, /Protected/i);

    const protFa = protectionBadgeCopy('protected', 'fa');
    const stdFa = protectionBadgeCopy('standard', 'fa');
    assert.equal(protFa.label, 'محافظت‌شده (E2EE)');
    assert.equal(stdFa.label, 'معمولی');
    assert.notEqual(protFa.label, stdFa.label);

    assert.match(vaultIrreversibleLossCopy('en'), /roxifile-recovery-v1/);
    assert.match(vaultIrreversibleLossCopy('fa'), /roxifile-recovery-v1/);
});
