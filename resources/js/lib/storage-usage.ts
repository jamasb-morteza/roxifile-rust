export type Usage = {
    limit_bytes: string;
    charged_bytes: string;
    remaining_bytes: string;
    reserved_bytes: string;
    verified_bytes: string;
    retirement_pending_bytes: string;
    logical_file_bytes: string;
    logical_file_count: string;
};

// PostgreSQL aggregates are numeric, not BIGINT. Never round through Number.
export function storageCount(value: unknown): bigint {
    if (typeof value !== 'string' || value.length > 39 || !/^(0|[1-9][0-9]*)$/.test(value) || /[^0-9]/.test(value)) {
        throw new RangeError('Invalid storage count');
    }
    return BigInt(value);
}

export function parseStorageUsage(value: unknown): Record<keyof Usage, bigint> {
    if (!value || typeof value !== 'object') throw new RangeError('Invalid quota response');
    const usage = value as Usage;
    const parsed = {
        limit_bytes: storageCount(usage.limit_bytes),
        charged_bytes: storageCount(usage.charged_bytes),
        remaining_bytes: storageCount(usage.remaining_bytes),
        reserved_bytes: storageCount(usage.reserved_bytes),
        verified_bytes: storageCount(usage.verified_bytes),
        retirement_pending_bytes: storageCount(usage.retirement_pending_bytes),
        logical_file_bytes: storageCount(usage.logical_file_bytes),
        logical_file_count: storageCount(usage.logical_file_count),
    };
    if (
        parsed.charged_bytes !== parsed.reserved_bytes + parsed.verified_bytes + parsed.retirement_pending_bytes ||
        parsed.remaining_bytes !==
            (parsed.limit_bytes > parsed.charged_bytes ? parsed.limit_bytes - parsed.charged_bytes : 0n)
    ) {
        throw new RangeError('Inconsistent quota response');
    }
    return parsed;
}

export function quotaPercent(charged: bigint, limit: bigint) {
    return limit === 0n ? (charged > 0n ? 100 : 0) : Number(charged >= limit ? 100n : (charged * 100n) / limit);
}

export function storageSize(n: bigint) {
    const units = ['B', 'KiB', 'MiB', 'GiB', 'TiB', 'PiB', 'EiB'];
    let divisor = 1n,
        i = 0;
    while (i < units.length - 1 && n >= divisor * 1024n) {
        divisor *= 1024n;
        i++;
    }
    return (n / divisor).toString() + (i ? '.' + (((n % divisor) * 10n) / divisor).toString() : '') + ' ' + units[i];
}
