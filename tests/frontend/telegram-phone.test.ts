import assert from 'node:assert/strict';
import test from 'node:test';
import {
    countryFlag,
    editPhone,
    initialPhone,
    phoneCountry,
    telegramPhone,
} from '../../resources/js/lib/telegram-phone.ts';

void test('Iran has one international number with or without the domestic zero', () => {
    const empty = initialPhone('');
    assert.equal(phoneCountry(empty), 'IR');
    assert.equal(countryFlag('IR'), '🇮🇷');
    for (const number of ['9120000000', '09120000000', '۰۹۱۲ ۰۰۰ ۰۰۰۰', '٠٩١٢-٠٠٠-٠٠٠٠']) {
        assert.equal(telegramPhone(editPhone(empty, 'national', number)), '+989120000000');
    }
});

void test('a pasted international phone number replaces both fields and preserves meaningful zeros', () => {
    const current = initialPhone('+15550100000');
    for (const field of ['national', 'callingCode'] as const) {
        for (const value of ['+98 09120000000', '۰۰۹۸ ۹۱۲۰۰۰۰۰۰۰', '\u200e+۹۸ (۹۱۲) ۰۰۰ ۰۰۰۰']) {
            const fields = editPhone(current, field, value);
            assert.equal(fields.callingCode, '98');
            assert.equal(telegramPhone(fields), '+989120000000');
        }
    }
    assert.equal(telegramPhone(initialPhone('+39 06 12345678')), '+390612345678');
    assert.equal(telegramPhone(initialPhone('+44 (0)20 7946 0958')), '+442079460958');
});

void test('changing the prefix preserves the number and resolves shared country codes', () => {
    const current = initialPhone('+989120000000');
    const next = editPhone(current, 'callingCode', '+۴۴');
    assert.equal(next.national, current.national);
    assert.equal(phoneCountry(next), 'GB');
    assert.equal(phoneCountry(initialPhone('+1'), 'CA'), 'CA');
    assert.equal(phoneCountry(initialPhone('+1 416 555 0123')), 'CA');
    assert.equal(phoneCountry(initialPhone('+61')), 'AU');
});

void test('unknown, incomplete or malformed phone input cannot request a code', () => {
    for (const value of [
        '',
        '+98',
        '+999 9120000000',
        '+98 0912',
        '+98 009120000000',
        '+98 912AB000000',
        '+98 9120000000123',
        '+98 9120000000 ext. 4',
    ]) {
        assert.equal(telegramPhone(initialPhone(value)), '', value);
    }
    assert.equal(telegramPhone({ callingCode: '', national: '9120000000' }), '');
    assert.equal(telegramPhone({ callingCode: '989', national: '120000000' }), '');
});
