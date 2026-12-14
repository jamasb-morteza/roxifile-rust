import assert from 'node:assert/strict';
import test from 'node:test';
import {
    buildPairingDeepLink,
    normalizePairingOrigin,
    parsePairingDeepLink,
} from '../../resources/js/lib/pairing-link.ts';

void test('buildPairingDeepLink and parsePairingDeepLink roundtrip cleanly', () => {
    assert.equal(normalizePairingOrigin('  https://files.example.com/// '), 'https://files.example.com');
    const url = buildPairingDeepLink('https://files.example.com/', 'rxp_abc123', 'Pixel 9');
    assert.equal(url, 'roxifile://pair?server=https%3A%2F%2Ffiles.example.com&code=rxp_abc123&name=Pixel+9');
    const parsed = parsePairingDeepLink(url);
    assert.deepEqual(parsed, {
        server: 'https://files.example.com',
        code: 'rxp_abc123',
        name: 'Pixel 9',
    });
});

void test('parsePairingDeepLink extracts embedded link and rejects invalid inputs', () => {
    const pasted =
        'Tap this link on phone: roxifile://pair?server=http%3A%2F%2F192.168.1.10%3A8000&code=rxp_token99 thanks';
    assert.deepEqual(parsePairingDeepLink(pasted), {
        server: 'http://192.168.1.10:8000',
        code: 'rxp_token99',
    });

    assert.equal(parsePairingDeepLink('https://example.com'), null);
    assert.equal(parsePairingDeepLink('roxifile://pair?server=https://x.test&code=wrong'), null);
    assert.equal(parsePairingDeepLink('roxifile://pair?server=ftp://x.test&code=rxp_abc'), null);
});
