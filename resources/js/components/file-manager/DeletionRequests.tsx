import { buttonVariants } from '@/components/ui/button';
import { useCallback, useEffect, useRef, useState } from 'react';
import { empty, errorLabel, json, type Locale, type Page } from '../../lib/catalog-ui';

const button = buttonVariants({ variant: 'outline', size: 'sm' });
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
    return (
        <section className="mt-4 rounded-lg border border-border bg-card p-3  ">
            <div className="flex flex-wrap items-center justify-between gap-2">
                <button className={button} aria-expanded={open} onClick={() => setOpen((v) => !v)}>
                    {t('Deletion requests', 'درخواست‌های حذف')}
                </button>
                {open && (
                    <button className={button} disabled={loading} onClick={() => setReload((n) => n + 1)}>
                        {t('Refresh status', 'تازه‌سازی وضعیت')}
                    </button>
                )}
            </div>
            {open && (
                <div className="mt-3 space-y-2">
                    <p className="text-xs text-muted-foreground">
                        {t(
                            'All folders · Read-only provider deletion history. Message absence does not guarantee physical erasure.',
                            'همه پوشه‌ها؛ تاریخچه حذف فقط خواندنی است. نبودن پیام تضمین پاک‌سازی فیزیکی نیست.',
                        )}
                    </p>
                    {error && (
                        <p role="alert" className="text-sm text-danger-text">
                            {error}
                        </p>
                    )}
                    {loading && (
                        <p role="status" className="text-sm">
                            {t('Loading…', 'در حال بارگذاری…')}
                        </p>
                    )}
                    {!loading && !error && !page.data.length && (
                        <p className="text-sm text-muted-foreground">
                            {t('No deletion requests', 'درخواستی وجود ندارد')}
                        </p>
                    )}
                    {page.data.map((r) => (
                        <div
                            key={r.object_id}
                            className="flex flex-wrap justify-between gap-2 border-t border-border pt-2 text-sm "
                        >
                            <span dir="ltr">#{r.object_id}</span>
                            <span>{status(r.state)}</span>
                            <span dir="ltr" className="break-all text-xs tabular-nums text-muted-foreground">
                                {r.size_bytes} B
                            </span>
                        </div>
                    ))}
                    {page.next_cursor && (
                        <button
                            className={button}
                            disabled={loading}
                            onClick={() => void load(page.next_cursor ?? undefined)}
                        >
                            {t('More requests', 'درخواست‌های بیشتر')}
                        </button>
                    )}
                </div>
            )}
        </section>
    );
}
