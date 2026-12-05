import assert from 'node:assert/strict';
import { test } from 'node:test';
import { createHash } from 'node:crypto';
import { identity, parsePinName, pinName, PIN_MAX_BYTES } from '../../resources/js/lib/offline-pins.ts';
import { sha256OfflineFile } from '../../resources/js/lib/offlineSha256.ts';

void test('offline identity preserves bigint IDs and rejects ambiguous or oversized versions', () => {
    const file = {
        id: '9007199254740993',
        current_version: 100,
        size_bytes: String(PIN_MAX_BYTES),
        sha256: 'a'.repeat(64),
    };
    const p = identity(file);
    assert.deepEqual(parsePinName(pinName(p)), p);
    for (const bad of [
        { id: '01' },
        { id: '1\n' },
        { id: '9223372036854775808' },
        { id: '../42' },
        { size_bytes: '0' },
        { size_bytes: String(PIN_MAX_BYTES + 1) },
        { current_version: 101 },
        { current_version: undefined },
        { sha256: 'a'.repeat(64) + '\n' },
    ]) {
        assert.throws(() => identity({ ...file, ...bad }));
    }
    for (const bad of [
        '../' + pinName(p),
        pinName(p) + '\n',
        pinName(p).replace('-v100-', '-v010-'),
        pinName(p).replace('.bin', '.html'),
    ]) {
        assert.equal(parsePinName(bad), null);
    }
});
void test('legacy incremental digest matches Node across chunk and padding boundaries', async () => {
    for (const length of [1, 55, 56, 64, 1024 * 1024 - 1, 1024 * 1024, 1024 * 1024 + 57, 2 * 1024 * 1024 + 64]) {
        const bytes = Uint8Array.from({ length }, (_, i) => i % 251);
        assert.equal(
            await sha256OfflineFile(new Blob([bytes]), () => {}),
            createHash('sha256').update(bytes).digest('hex'),
        );
    }
    let checks = 0;
    await assert.rejects(
        sha256OfflineFile(new Blob([new Uint8Array(2 * 1024 * 1024)]), () => {
            if (++checks > 2) throw new Error('cancel');
        }),
        /cancel/,
    );
});
