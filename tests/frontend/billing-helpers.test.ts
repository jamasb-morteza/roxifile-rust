import assert from 'node:assert/strict';
import test from 'node:test';
import { formatMinorCurrency, labelForRail, labelForTier } from '../../resources/js/lib/billing-helpers.ts';

void test('formatMinorCurrency formats integer IRR/Toman, USD, and EUR accurately', () => {
    assert.equal(formatMinorCurrency('IRR', 1_990_000, 'en'), '199,000 Toman');
    assert.equal(formatMinorCurrency('USD', 499, 'en'), '$4.99');
    assert.equal(formatMinorCurrency('EUR', 1205, 'en'), 'EUR 12.05');
    assert.equal(formatMinorCurrency('IRR', -500, 'en'), '0 Toman');
});

void test('labelForTier and labelForRail localize EN and FA cleanly', () => {
    assert.equal(labelForTier('free', 'en'), 'Free');
    assert.equal(labelForTier('plus_pro', 'fa'), 'پلاس / پرو');
    assert.equal(labelForTier('workspaces', 'en'), 'Workspaces');
    assert.equal(labelForRail('zarinpal', 'fa'), 'زرین‌پال');
    assert.equal(labelForRail('stripe_checkout', 'en'), 'Stripe');
});
