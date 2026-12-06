export const MAX_BYTE_COUNT = 9223372036854775807n;

/** JSON uses decimal strings; never pass byte counts through Number. */
export function parseByteCount(value: unknown): bigint {
    if (
        typeof value !== 'string' ||
        value.length === 0 ||
        value.length > 19 ||
        !/^(0|[1-9][0-9]*)$/.test(value) ||
        /[^0-9]/.test(value)
    ) {
        throw new RangeError('Invalid byte count');
    }
    const count = BigInt(value);
    if (count > MAX_BYTE_COUNT) {
        throw new RangeError('Byte count exceeds PostgreSQL BIGINT');
    }
    return count;
}

export function formatByteCount(value: bigint): string {
    if (typeof value !== 'bigint' || value < 0n || value > MAX_BYTE_COUNT) {
        throw new RangeError('Invalid byte count');
    }
    return value.toString(10);
}

export function checkedRangeEnd(start: bigint, length: bigint, size: bigint): bigint {
    formatByteCount(start);
    formatByteCount(length);
    formatByteCount(size);
    const end = start + length;
    if (end > size) {
        throw new RangeError('Range exceeds file size');
    }
    return end;
}
