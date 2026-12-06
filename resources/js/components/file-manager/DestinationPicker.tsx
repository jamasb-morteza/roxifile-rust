import { buttonVariants } from '@/components/ui/button';
import { useEffect, useState } from 'react';
import { empty, errorLabel, json, url, type Folder, type Crumb, type Locale, type Page } from '../../lib/catalog-ui';

const button = buttonVariants({ variant: 'outline', size: 'sm' });

type Props = {
    initial: string | null;
    initialCrumbs: Crumb[];
    forbidden: ReadonlySet<string>;
    locale: Locale;
    busy: boolean;
    invalidName?: boolean;
    onChoose: (id: string | null, name: string) => void;
    onCancel: () => void;
};
export default function DestinationPicker({
    initial,
    initialCrumbs,
    forbidden,
    locale,
    busy,
    invalidName,
    onChoose,
    onCancel,
}: Props) {
    const [path, setPath] = useState(initial ? initialCrumbs : []);
    const [parent, setParent] = useState(initial);
    const [page, setPage] = useState<Page<Folder>>(empty);
    const [loading, setLoading] = useState(true);
    const [error, setError] = useState('');
    const [revision, setRevision] = useState(0);
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const blocked = path.some((c) => forbidden.has(c.id)) || (parent !== null && forbidden.has(parent));
    useEffect(() => {
        const c = new AbortController();
        setLoading(true);
        setError('');
        setPage(empty());
        void json<Page<Folder>>(url('/directories', parent), { signal: c.signal })
            .then((result) => {
                if (!c.signal.aborted) setPage(result);
            })
            .catch((e: unknown) => {
                if (!c.signal.aborted) setError(errorLabel(e, locale));
            })
            .finally(() => {
                if (!c.signal.aborted) setLoading(false);
            });
        return () => c.abort();
    }, [parent, locale, revision]);
    async function more() {
        if (loading || !page.next_cursor) return;
        setLoading(true);
        try {
            const result = await json<Page<Folder>>(url('/directories', parent, false, page.next_cursor));
            setPage((old) => ({ data: [...old.data, ...result.data], next_cursor: result.next_cursor }));
        } catch (e: unknown) {
            setError(errorLabel(e, locale));
        } finally {
            setLoading(false);
        }
    }
    function go(index: number) {
        setPath(path.slice(0, index + 1));
        setParent(index < 0 ? null : path[index].id);
    }
    return (
        <div className="space-y-3">
            <nav aria-label={t('Destination path', 'مسیر مقصد')} className="flex flex-wrap gap-2 text-sm">
                <button type="button" className={button} disabled={loading || busy} onClick={() => go(-1)}>
                    {t('My files', 'فایل‌های من')}
                </button>
                {path.map((c, i) => (
                    <button
                        type="button"
                        className={button}
                        key={c.id}
                        disabled={loading || busy}
                        onClick={() => go(i)}
                    >
                        {c.name}
                    </button>
                ))}
            </nav>
            {error && (
                <div role="alert" className="text-sm text-danger-text">
                    {error}{' '}
                    <button type="button" className={button} onClick={() => setRevision((n) => n + 1)}>
                        {t('Retry', 'تلاش دوباره')}
                    </button>
                </div>
            )}
            <div className="max-h-64 overflow-auto rounded-md border border-border p-2 ">
                {loading ? (
                    <p role="status">{t('Loading…', 'در حال بارگذاری…')}</p>
                ) : (
                    page.data.length === 0 && (
                        <p className="p-3 text-sm text-muted-foreground">
                            {t('No subfolders', 'زیرپوشه‌ای وجود ندارد')}
                        </p>
                    )
                )}
                {page.data.map((f) => (
                    <button
                        key={f.id}
                        type="button"
                        disabled={loading || busy || blocked || forbidden.has(f.id)}
                        className="block w-full rounded-md p-2 text-start hover:bg-muted disabled:opacity-40 dark:hover:bg-zinc-800"
                        onClick={() => {
                            setPath([...path, f]);
                            setParent(f.id);
                        }}
                    >
                        📁 {f.name}
                    </button>
                ))}
                {page.next_cursor && (
                    <button className={button} type="button" disabled={loading || busy} onClick={() => void more()}>
                        {t('More folders', 'پوشه‌های بیشتر')}
                    </button>
                )}
            </div>
            <div className="flex flex-wrap gap-2">
                <button
                    className={button}
                    type="button"
                    disabled={busy || loading || !!error || blocked || invalidName}
                    onClick={() => onChoose(parent, path.at(-1)?.name ?? t('My files', 'فایل‌های من'))}
                >
                    {t('Choose this folder', 'انتخاب این پوشه')}
                </button>
                <button className={button} type="button" disabled={busy} onClick={onCancel}>
                    {t('Cancel', 'انصراف')}
                </button>
            </div>
        </div>
    );
}
