import test from 'node:test';
import assert from 'node:assert/strict';
import { parseStorageUsage, quotaPercent, storageCount, storageSize } from '../../resources/js/lib/storage-usage.ts';

const valid = {
    limit_bytes: '100',
    charged_bytes: '80',
    remaining_bytes: '20',
    reserved_bytes: '10',
    verified_bytes: '60',
    retirement_pending_bytes: '10',
    logical_file_bytes: '18446744073709551614',
    logical_file_count: '3',
};
void test('storage quota parses exact aggregate numeric strings, including totals beyond BIGINT', () => {
    const result = parseStorageUsage(valid);
    assert.equal(result.logical_file_bytes, 18446744073709551614n);
    assert.equal(quotaPercent(result.charged_bytes, result.limit_bytes), 80);
    assert.equal(storageSize(1024n), '1.0 KiB');
});
void test('rejects malformed or internally inconsistent storage quota', () => {
    for (const value of ['01', '-1', '1\n', '1.0', '1e3', 10, null, '1'.repeat(40)])
        assert.throws(() => storageCount(value));
    assert.throws(() => parseStorageUsage({ ...valid, charged_bytes: '81' }));
    assert.throws(() => parseStorageUsage({ ...valid, remaining_bytes: '21' }));
});
void test('quota above limit and zero quota do not produce invalid progress', () => {
    assert.equal(quotaPercent(101n, 100n), 100);
    assert.equal(quotaPercent(0n, 0n), 0);
    assert.equal(quotaPercent(1n, 0n), 100);
    assert.equal(parseStorageUsage({ ...valid, limit_bytes: '70', remaining_bytes: '0' }).remaining_bytes, 0n);
});
