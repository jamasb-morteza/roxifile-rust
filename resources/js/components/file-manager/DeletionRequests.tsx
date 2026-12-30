import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Spinner } from '@/components/ui/spinner';
import { ChevronDown, RefreshCw, Trash2 } from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { parseByteCount } from '../../lib/byte-units';
import { storageSize } from '../../lib/storage-usage';
import { empty, errorLabel, json, type Locale, type Page } from '../../lib/catalog-ui';

function safeHumanSize(raw: string): string | null {
    try {
        return storageSize(parseByteCount(raw));
    } catch {
        return null;
    }
}

type Receipt = {
    object_id: string;
    size_bytes: string;
    state: 'pending_provider_deletion' | 'needs_review' | 'verified' | 'reclaimed';
};
export default function DeletionRequests({ locale, revision }: { locale: Locale; revision: number }) {
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const [open, setOpen] = useState(false);
    const [page, setPage] = useState<Page<Receipt>>(empty);
    const [loading, setLoading] = useState(false);
    const [error, setError] = useState('');
    const [reload, setReload] = useState(0);
    const request = useRef<AbortController | null>(null);
    const load = useCallback(
        async (after?: string) => {
            request.current?.abort();
            const controller = new AbortController();
            request.current = controller;
            setLoading(true);
            setError('');
            try {
                const result = await json<Page<Receipt>>(
                    '/files/deletion-requests' + (after ? '?after=' + encodeURIComponent(after) : ''),
                    { signal: controller.signal },
                );
                if (!controller.signal.aborted)
                    setPage((old) =>
                        after
                            ? {
                                  data: [
                                      ...old.data,
                                      ...result.data.filter((r) => !old.data.some((x) => x.object_id === r.object_id)),
                                  ],
                                  next_cursor: result.next_cursor,
                              }
                            : result,
                    );
            } catch (e: unknown) {
                if (!controller.signal.aborted) setError(errorLabel(e, locale));
            } finally {
                if (!controller.signal.aborted) setLoading(false);
            }
        },
        [locale],
    );
    useEffect(() => {
        if (open) void load();
        return () => request.current?.abort();
    }, [open, revision, reload, load]);
    const status = (state: Receipt['state']) =>
        ({
            pending_provider_deletion: t('Pending provider deletion', 'در انتظار حذف از فضای ذخیره‌سازی'),
            needs_review: t('Needs review — not confirmed', 'نیازمند بررسی؛ حذف تأیید نشده'),
            verified: t('Provider absence verified', 'نبودن پیام تأیید شد'),
            reclaimed: t('Local storage reclaimed', 'فضای محلی آزاد شد'),
        })[state] ?? t('Unknown', 'نامشخص');
    const badgeClass = (state: Receipt['state']) =>
        ({
            pending_provider_deletion: 'border-amber-500/35 bg-amber-500/12 text-amber-800 dark:text-amber-200',
            needs_review: 'border-destructive/35 bg-destructive/12 text-danger-text',
            verified: 'border-emerald-500/35 bg-emerald-500/12 text-emerald-700 dark:text-emerald-300',
            reclaimed: 'border-emerald-500/35 bg-emerald-500/12 text-emerald-700 dark:text-emerald-300',
        })[state] ?? 'text-muted-foreground';
    return (
        <section className="mt-4 rounded-xl border border-border/75 bg-card p-3.5 shadow-2xs">
            <div className="flex flex-wrap items-center justify-between gap-2">
                <Button
                    type="button"
                    size="sm"
                    variant="outline"
                    aria-expanded={open}
                    onClick={() => setOpen((v) => !v)}
                >
                    <Trash2 className="size-3.5 text-muted-foreground" aria-hidden="true" />
                    {t('Deletion requests', 'درخواست‌های حذف')}
                    <ChevronDown
                        className={`size-3.5 text-muted-foreground transition-transform ${open ? 'rotate-180' : ''}`}
                        aria-hidden="true"
                    />
                </Button>
                {open && (
                    <Button
                        type="button"
                        size="sm"
                        variant="outline"
                        disabled={loading}
                        onClick={() => setReload((n) => n + 1)}
                    >
                        <RefreshCw className={`size-3.5 ${loading ? 'animate-spin' : ''}`} aria-hidden="true" />
                        {t('Refresh status', 'تازه‌سازی وضعیت')}
                    </Button>
                )}
            </div>
            {open && (
                <div className="mt-3 space-y-2.5">
                    <p className="rounded-lg border border-border/60 bg-muted/30 px-3 py-2 text-xs leading-relaxed text-muted-foreground">
                        {t(
                            'All folders · Read-only provider deletion history. Message absence does not guarantee physical erasure.',
                            'همه پوشه‌ها؛ تاریخچه حذف فقط خواندنی است. نبودن پیام تضمین پاک‌سازی فیزیکی نیست.',
                        )}
                    </p>
                    {error && (
                        <p
                            role="alert"
                            className="rounded-lg border border-destructive/35 bg-destructive/10 px-3 py-2 text-sm text-danger-text"
                        >
                            {error}
                        </p>
                    )}
                    {loading && (
                        <p
                            role="status"
                            className="flex items-center gap-2 rounded-lg border border-border/60 bg-muted/25 px-3 py-2 text-sm text-muted-foreground"
                        >
                            <Spinner className="size-3.5 shrink-0" aria-hidden="true" />
                            <span>{t('Loading…', 'در حال بارگذاری…')}</span>
                        </p>
                    )}
                    {!loading && !error && !page.data.length && (
                        <p className="rounded-lg border border-dashed border-border/75 py-4 text-center text-sm text-muted-foreground">
                            {t('No deletion requests', 'درخواستی وجود ندارد')}
                        </p>
                    )}
                    {page.data.length > 0 && (
                        <div className="space-y-1.5">
                            {page.data.map((r) => {
                                const humanSize = safeHumanSize(r.size_bytes);
                                return (
                                    <div
                                        key={r.object_id}
                                        className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-border/65 bg-muted/20 px-3 py-2 text-sm"
                                    >
                                        <span dir="ltr" className="font-mono text-xs font-medium text-foreground">
                                            #{r.object_id}
                                        </span>
                                        <Badge variant="outline" className={badgeClass(r.state)}>
                                            {status(r.state)}
                                        </Badge>
                                        <span
                                            dir="ltr"
                                            className="flex items-center gap-1.5 break-all text-xs tabular-nums text-muted-foreground"
                                        >
                                            {humanSize && (
                                                <span className="font-medium text-foreground/85">{humanSize}</span>
                                            )}
                                            <span className="font-mono">{r.size_bytes} B</span>
                                        </span>
                                    </div>
                                );
                            })}
                        </div>
                    )}
                    {page.next_cursor && (
                        <Button
                            type="button"
                            size="sm"
                            variant="outline"
                            disabled={loading}
                            onClick={() => void load(page.next_cursor ?? undefined)}
                        >
                            {t('More requests', 'درخواست‌های بیشتر')}
                        </Button>
                    )}
                </div>
            )}
        </section>
    );
}
