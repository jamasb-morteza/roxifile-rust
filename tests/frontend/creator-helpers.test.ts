import assert from 'node:assert/strict';
import test from 'node:test';
import {
    computeCreatorFeePreview,
    CREATOR_PACK_FEE_BPS,
    CURATOR_SUPPORT_FEE_BPS,
    formatCreatorPrice,
    validateCuratorHandleClient,
} from '../../resources/js/lib/creator-helpers.ts';

void test('computeCreatorFeePreview matches server integer rounding for packs and curator support', () => {
    const pack = computeCreatorFeePreview(1_000_000, CREATOR_PACK_FEE_BPS);
    assert.equal(pack.platformFeeMinor, 75_000);
    assert.equal(pack.creatorNetMinor, 925_000);

    const tip = computeCreatorFeePreview(1_000, CURATOR_SUPPORT_FEE_BPS);
    assert.equal(tip.platformFeeMinor, 120);
    assert.equal(tip.creatorNetMinor, 880);

    const odd = computeCreatorFeePreview(333, CREATOR_PACK_FEE_BPS);
    assert.equal(odd.platformFeeMinor, 25);
    assert.equal(odd.creatorNetMinor, 308);
});

void test('formatCreatorPrice formats IRR in Toman and USD/EUR in major units', () => {
    assert.equal(formatCreatorPrice('IRR', 1_990_000), '199,000 Toman');
    assert.equal(formatCreatorPrice('USD', 499), '$4.99');
    assert.equal(formatCreatorPrice('EUR', 1250), 'EUR 12.50');
});

void test('validateCuratorHandleClient enforces bounds and reserved names', () => {
    assert.equal(validateCuratorHandleClient('nima_beats'), null);
    assert.notEqual(validateCuratorHandleClient('ab'), null);
    assert.notEqual(validateCuratorHandleClient('-bad'), null);
    assert.notEqual(validateCuratorHandleClient('bad--name'), null);
    assert.notEqual(validateCuratorHandleClient('admin'), null);
    assert.notEqual(validateCuratorHandleClient('roxifile'), null);
});
