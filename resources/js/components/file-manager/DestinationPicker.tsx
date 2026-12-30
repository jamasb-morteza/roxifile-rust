import { Button } from '@/components/ui/button';
import { Spinner } from '@/components/ui/spinner';
import { ChevronRight, Folder as FolderIcon, FolderOpen, Home } from 'lucide-react';
import { useEffect, useState } from 'react';
import { empty, errorLabel, json, url, type Folder, type Crumb, type Locale, type Page } from '../../lib/catalog-ui';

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
            <nav
                aria-label={t('Destination path', 'مسیر مقصد')}
                className="flex flex-wrap items-center gap-1 rounded-xl border border-border/70 bg-muted/30 px-2 py-1.5 text-xs"
            >
                <Button
                    type="button"
                    size="sm"
                    variant={path.length === 0 ? 'secondary' : 'ghost'}
                    className="h-7 px-2 text-xs"
                    disabled={loading || busy}
                    onClick={() => go(-1)}
                >
                    <Home className="size-3.5" aria-hidden="true" />
                    {t('My files', 'فایل‌های من')}
                </Button>
                {path.map((c, i) => (
                    <span key={c.id} className="inline-flex items-center gap-1">
                        <ChevronRight
                            className="size-3.5 shrink-0 text-muted-foreground rtl:rotate-180"
                            aria-hidden="true"
                        />
                        <Button
                            type="button"
                            size="sm"
                            variant={i === path.length - 1 ? 'secondary' : 'ghost'}
                            className="h-7 max-w-[12rem] truncate px-2 text-xs"
                            disabled={loading || busy}
                            onClick={() => go(i)}
                        >
                            {c.name}
                        </Button>
                    </span>
                ))}
            </nav>
            {error && (
                <div
                    role="alert"
                    className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-destructive/35 bg-destructive/10 px-3 py-2 text-sm text-danger-text"
                >
                    <span>{error}</span>
                    <Button type="button" size="sm" variant="outline" onClick={() => setRevision((n) => n + 1)}>
                        {t('Retry', 'تلاش دوباره')}
                    </Button>
                </div>
            )}
            <div className="max-h-64 space-y-0.5 overflow-auto rounded-xl border border-border/75 bg-muted/20 p-1.5">
                {loading ? (
                    <p role="status" className="flex items-center gap-2 p-3 text-sm text-muted-foreground">
                        <Spinner className="size-4 shrink-0" aria-hidden="true" />
                        <span>{t('Loading…', 'در حال بارگذاری…')}</span>
                    </p>
                ) : (
                    page.data.length === 0 && (
                        <div className="flex flex-col items-center gap-1.5 py-6 text-center text-sm text-muted-foreground">
                            <FolderOpen className="size-6 opacity-50" aria-hidden="true" />
                            <p>{t('No subfolders', 'زیرپوشه‌ای وجود ندارد')}</p>
                        </div>
                    )
                )}
                {page.data.map((f) => (
                    <button
                        key={f.id}
                        type="button"
                        disabled={loading || busy || blocked || forbidden.has(f.id)}
                        className="flex w-full items-center gap-2.5 rounded-lg px-2.5 py-2 text-start text-sm hover:bg-accent/70 disabled:opacity-40"
                        onClick={() => {
                            setPath([...path, f]);
                            setParent(f.id);
                        }}
                    >
                        <FolderIcon className="size-4 shrink-0 text-amber-500" aria-hidden="true" />
                        <span className="min-w-0 flex-1 truncate">{f.name}</span>
                        <ChevronRight
                            className="size-3.5 shrink-0 text-muted-foreground rtl:rotate-180"
                            aria-hidden="true"
                        />
                    </button>
                ))}
                {page.next_cursor && (
                    <div className="pt-1.5">
                        <Button
                            type="button"
                            size="sm"
                            variant="outline"
                            className="w-full"
                            disabled={loading || busy}
                            onClick={() => void more()}
                        >
                            {t('More folders', 'پوشه‌های بیشتر')}
                        </Button>
                    </div>
                )}
            </div>
            <div className="flex flex-wrap items-center justify-end gap-2 border-t border-border/60 pt-3">
                <Button type="button" size="sm" variant="outline" disabled={busy} onClick={onCancel}>
                    {t('Cancel', 'انصراف')}
                </Button>
                <Button
                    type="button"
                    size="sm"
                    disabled={busy || loading || !!error || blocked || invalidName}
                    onClick={() => onChoose(parent, path.at(-1)?.name ?? t('My files', 'فایل‌های من'))}
                >
                    {t('Choose this folder', 'انتخاب این پوشه')}
                </Button>
            </div>
        </div>
    );
}
