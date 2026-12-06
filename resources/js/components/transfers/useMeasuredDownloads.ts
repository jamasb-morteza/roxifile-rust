import { useEffect, useRef, useState } from 'react';
import { receiveDownload, savePicker, type DownloadTarget } from '../../lib/measured-download';
import { OFFLINE_OWNER_EVENT, OFFLINE_OWNER_KEY } from '../../lib/offline-pins';

export type BrowserDownload = DownloadTarget & {
    state: 'choosing' | 'receiving' | 'saving' | 'saved' | 'cancelled' | 'failed';
    bytes: bigint;
    rate: bigint;
};
type Active = { target: DownloadTarget; controller: AbortController; committing: boolean };
const MAX_RECORDS = 20;

export function useMeasuredDownloads() {
    const [records, setRecords] = useState<BrowserDownload[]>([]);
    const [supported, setSupported] = useState(false);
    const [authorizedOwner, setAuthorizedOwner] = useState<string | null>(null);
    const [locked, setLocked] = useState(false);
    const active = useRef<Active | null>(null);
    const mounted = useRef(false);
    const scope = useRef<string | null>(null);
    function reset(owner: string | null) {
        scope.current = owner;
        const old = active.current;
        old?.controller.abort();
        if (mounted.current) {
            setRecords([]);
            setAuthorizedOwner(owner);
        }
    }
    useEffect(() => {
        mounted.current = true;
        setSupported(!!savePicker());
        const invalidate = () => reset(null);
        const storage = (event: StorageEvent) => {
            if (event.key === null || event.key === OFFLINE_OWNER_KEY || event.key === 'roxifile.offline-epoch.v1')
                invalidate();
        };
        window.addEventListener(OFFLINE_OWNER_EVENT, invalidate);
        window.addEventListener('storage', storage);
        window.addEventListener('pagehide', invalidate);
        return () => {
            mounted.current = false;
            reset(null);
            window.removeEventListener(OFFLINE_OWNER_EVENT, invalidate);
            window.removeEventListener('storage', storage);
            window.removeEventListener('pagehide', invalidate);
        };
    }, []);
    function setOwner(owner: string | null) {
        if (scope.current !== owner) reset(owner);
    }
    async function start(target: DownloadTarget) {
        const picker = savePicker();
        if (!picker || active.current || scope.current !== target.owner) return;
        const job: Active = { target, controller: new AbortController(), committing: false };
        active.current = job;
        setLocked(true);
        const signal = job.controller.signal;
        const current = () => mounted.current && active.current === job && scope.current === target.owner;
        let record: BrowserDownload = { ...target, state: 'choosing', bytes: 0n, rate: 0n };
        const publish = (patch: Partial<BrowserDownload>) => {
            record = { ...record, ...patch };
            if (current()) {
                const next = record;
                setRecords((old) =>
                    [next, ...old.filter((item) => item.object_id !== target.object_id)].slice(0, MAX_RECORDS),
                );
            }
        };
        publish({});
        let last = performance.now(),
            lastBytes = 0n;
        try {
            // The picker must be invoked synchronously in the user's click handler.
            const handle = await picker({ suggestedName: target.name });
            signal.throwIfAborted();
            if (!current()) return;
            last = performance.now();
            publish({ state: 'receiving' });
            await receiveDownload(
                target,
                handle,
                signal,
                (bytes) => {
                    const now = performance.now();
                    const elapsed = Math.floor(now - last);
                    if (elapsed >= 250) {
                        const rate = ((bytes - lastBytes) * 1000n) / BigInt(elapsed);
                        last = now;
                        lastBytes = bytes;
                        publish({ bytes, rate });
                    } else {
                        record = { ...record, bytes };
                    }
                },
                () => {
                    job.committing = true;
                    publish({ state: 'saving', rate: 0n });
                },
            );
            publish({ state: 'saved', rate: 0n });
        } catch (error) {
            publish({
                state:
                    signal.aborted ||
                    (record.state === 'choosing' && error instanceof DOMException && error.name === 'AbortError')
                        ? 'cancelled'
                        : 'failed',
                rate: 0n,
            });
        } finally {
            if (active.current === job) {
                active.current = null;
                if (mounted.current) setLocked(false);
            }
        }
    }
    function cancel(object_id: string) {
        const job = active.current;
        if (job?.target.object_id === object_id && !job.committing) job.controller.abort();
    }
    return { records, supported, authorizedOwner, locked, setOwner, start, cancel };
}
