import { Link } from '@inertiajs/react';
import { HardDrive } from 'lucide-react';
import { useEffect, useState } from 'react';
import { Badge } from '@/components/ui/badge';
import { Progress } from '@/components/ui/progress';
import { json } from '@/lib/catalog-ui';
import { parseStorageUsage, quotaPercent, storageSize } from '@/lib/storage-usage';
import { useLocale } from '@/lib/ui-preferences';

type QuotaUsage = ReturnType<typeof parseStorageUsage>;

const CACHE_TTL_MS = 5000;
let cachedRevision = -1;
let cachedAt = 0;
let cachedUsage: QuotaUsage | null = null;
let inFlightRevision: number | null = null;
let inFlightPromise: Promise<QuotaUsage | null> | null = null;

function loadSharedQuota(revision: number): Promise<QuotaUsage | null> {
    const now = Date.now();
    if (cachedRevision === revision && cachedUsage && now - cachedAt < CACHE_TTL_MS) {
        return Promise.resolve(cachedUsage);
    }
    if (inFlightRevision === revision && inFlightPromise) {
        return inFlightPromise;
    }

    inFlightRevision = revision;
    const request = json<unknown>('/files/quota', { redirect: 'error' })
        .then((raw) => {
            const parsed = parseStorageUsage(raw);
            cachedRevision = revision;
            cachedAt = Date.now();
            cachedUsage = parsed;
            return parsed;
        })
        .catch(() => null)
        .finally(() => {
            if (inFlightPromise === request) {
                inFlightPromise = null;
                inFlightRevision = null;
            }
        });
    inFlightPromise = request;
    return request;
}

export function SidebarStorageMeter({ disabled = false, onNavigate }: { disabled?: boolean; onNavigate?: () => void }) {
    const locale = useLocale();
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const [usage, setUsage] = useState<QuotaUsage | null>(() => cachedUsage);
    const [revision, setRevision] = useState(0);

    useEffect(() => {
        const refresh = () => setRevision((v) => v + 1);
        window.addEventListener('roxifile:upload-published', refresh);
        window.addEventListener('roxifile:quota-refresh', refresh);
        return () => {
            window.removeEventListener('roxifile:upload-published', refresh);
            window.removeEventListener('roxifile:quota-refresh', refresh);
        };
    }, []);

    useEffect(() => {
        let cancelled = false;
        void loadSharedQuota(revision).then((next) => {
            if (!cancelled && next) {
                setUsage(next);
            }
        });
        return () => {
            cancelled = true;
        };
    }, [revision]);

    if (!usage) return null;

    const pct = quotaPercent(usage.charged_bytes, usage.limit_bytes);

    return (
        <Link
            href="/account?section=storage"
            aria-disabled={disabled || undefined}
            onClick={(event) => {
                if (disabled) {
                    event.preventDefault();
                    return;
                }
                onNavigate?.();
            }}
            className="interactive-card mb-2 block rounded-xl border border-sidebar-border/75 bg-card/75 p-2.5 text-xs shadow-2xs hover:bg-card focus-visible:outline-2 focus-visible:outline-ring aria-disabled:opacity-50"
        >
            <div className="mb-1.5 flex items-center justify-between gap-1.5">
                <span className="inline-flex min-w-0 items-center gap-1.5 font-medium text-foreground">
                    <HardDrive className="size-3.5 shrink-0 text-primary" aria-hidden="true" />
                    <span className="truncate">{t('Storage', 'فضای مصرفی')}</span>
                </span>
                <Badge variant="secondary" className="h-4 px-1.5 text-[10px] tabular-nums">
                    {pct}%
                </Badge>
            </div>
            <Progress
                aria-label={t('Account storage meter', 'نوار مصرف فضا')}
                max={100}
                value={pct}
                className="h-1.5"
            />
            <p className="mt-1.5 truncate text-[11px] text-muted-foreground tabular-nums">
                <bdi dir="ltr">
                    {storageSize(usage.charged_bytes)} / {storageSize(usage.limit_bytes)}
                </bdi>
            </p>
        </Link>
    );
}
