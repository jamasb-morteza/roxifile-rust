/** A server observation, not an authorization to dispatch or change state. */
export type RetryObservation = {
    state: string;
    retry_remaining_ms: number | null;
    flood_remaining_ms: number | null;
    authentication_required?: boolean;
    invalid_session?: boolean;
    dc_migration_required?: boolean;
    expired?: boolean;
    terminated?: boolean;
};

export type RetryCountdown = { seconds: number; flood: boolean; automatic: boolean };

function remaining(value: number | null, elapsed: number): number | null {
    if (typeof value !== 'number' || !Number.isSafeInteger(value) || value < 0) return null;
    return Math.max(0, value - elapsed);
}

/** Conservative receive-time anchor: network delay can overestimate a wait,
 * never subtract an unmeasured one-way latency or use the wall clock. */
export function retryCountdown(
    row: RetryObservation,
    receivedAt: number,
    now: number,
    stale: boolean,
): RetryCountdown | null {
    if (
        stale ||
        !Number.isFinite(receivedAt) ||
        !Number.isFinite(now) ||
        now < receivedAt ||
        row.expired ||
        row.terminated ||
        row.authentication_required ||
        row.invalid_session ||
        row.dc_migration_required ||
        ![
            'queued',
            'transferring',
            'ready_to_publish',
            'retry_waiting',
            'paused',
            'needs_review',
            'publishing',
            'verifying',
        ].includes(row.state)
    )
        return null;
    const elapsed = now - receivedAt;
    const retry = row.state === 'retry_waiting' ? remaining(row.retry_remaining_ms, elapsed) : null;
    const flood = remaining(row.flood_remaining_ms, elapsed);
    // A terminal/paused/review row may have a provider wait but must never
    // suggest that an automatic retry will occur when the wait ends.
    if (retry === null && (flood === null || flood === 0)) return null;
    return {
        seconds: Math.ceil(Math.max(retry ?? 0, flood ?? 0) / 1000),
        flood: flood !== null && flood > 0,
        automatic: ['queued', 'transferring', 'ready_to_publish', 'retry_waiting'].includes(row.state),
    };
}
