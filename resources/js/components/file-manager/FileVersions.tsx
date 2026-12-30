import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { AppSelect } from '@/components/ui/select';
import { Spinner } from '@/components/ui/spinner';
import { History as HistoryIcon, Plus, RefreshCw, RotateCcw } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { parseByteCount } from '../../lib/byte-units';
import { storageSize } from '../../lib/storage-usage';
import { errorLabel, json, mutate, type FileEntry, type Locale } from '../../lib/catalog-ui';

function safeHumanSize(raw: string): string | null {
    try {
        return storageSize(parseByteCount(raw));
    } catch {
        return null;
    }
}

type Version = {
    number: number;
    original_name: string;
    mime_type: string;
    size_bytes: string;
    sha256: string;
    created_at_unix: string;
};
type History = { current_version: number; versions: Version[]; trashed: boolean };

export default function FileVersions({
    id,
    sources,
    locale,
    busy,
    onBusy,
    onChanged,
    onClose,
}: {
    id: string;
    sources: FileEntry[];
    locale: Locale;
    busy: boolean;
    onBusy: (v: boolean) => void;
    onChanged: () => void;
    onClose: () => void;
}) {
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const path = '/files/' + id + '/versions';
    const [data, setData] = useState<History | null>(null);
    const [source, setSource] = useState('');
    const [error, setError] = useState('');
    const [reload, setReload] = useState(0);
    const locked = useRef(false);
    useEffect(() => {
        const c = new AbortController();
        setData(null);
        setError('');
        void json<History>(path, { signal: c.signal })
            .then((d) => {
                if (!c.signal.aborted) setData(d);
            })
            .catch((e: unknown) => {
                if (!c.signal.aborted) setError(errorLabel(e, locale));
            });
        return () => c.abort();
    }, [path, locale, reload]);
    async function apply(input: { source_file_id: string; source_version: number } | { restore_version: number }) {
        if (!data || data.trashed || data.current_version >= 100 || busy || locked.current) return;
        if (
            !window.confirm(
                t(
                    'Create a new current version while retaining all previous versions?',
                    'نسخه جاری جدید ایجاد شود و همه نسخه‌های قبلی حفظ شوند؟',
                ),
            )
        )
            return;
        locked.current = true;
        onBusy(true);
        setError('');
        try {
            await mutate<History>(path, 'POST', { expected_version: data.current_version, ...input });
            onChanged();
        } catch (e: unknown) {
            setError(errorLabel(e, locale));
        } finally {
            locked.current = false;
            onBusy(false);
        }
    }
    return (
        <div className="space-y-4">
            {error && (
                <p
                    role="alert"
                    className="rounded-lg border border-destructive/35 bg-destructive/10 px-3 py-2 text-sm text-danger-text"
                >
                    {error}
                </p>
            )}
            {!data && !error && (
                <p
                    role="status"
                    className="flex items-center gap-2 rounded-lg border border-border/60 bg-muted/25 px-3 py-3 text-sm text-muted-foreground"
                >
                    <Spinner className="size-4 shrink-0" aria-hidden="true" />
                    <span>{t('Loading version history…', 'در حال بارگذاری نسخه‌ها…')}</span>
                </p>
            )}
            {data && (
                <>
                    <div className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-border/75 bg-muted/25 px-3 py-2">
                        <span className="inline-flex items-center gap-2 text-sm font-medium text-foreground">
                            <HistoryIcon className="size-4 text-primary" aria-hidden="true" />
                            <span>
                                {t('Current version', 'نسخه جاری')}: {data.current_version} / 100
                            </span>
                        </span>
                        <Badge variant="outline" className="tabular-nums">
                            {data.versions.length} {t('saved', 'ذخیره‌شده')}
                        </Badge>
                    </div>
                    <div className="max-h-[45vh] space-y-2 overflow-auto">
                        {data.versions.map((v) => {
                            const isCurrent = v.number === data.current_version;
                            const humanSize = safeHumanSize(v.size_bytes);
                            return (
                                <div
                                    key={v.number}
                                    className={
                                        isCurrent
                                            ? 'space-y-1.5 rounded-xl border border-primary/45 bg-primary/[0.04] p-3 text-sm'
                                            : 'space-y-1.5 rounded-xl border border-border/75 bg-card p-3 text-sm'
                                    }
                                >
                                    <div className="flex flex-wrap items-center justify-between gap-2">
                                        <div className="flex flex-wrap items-center gap-1.5">
                                            <Badge
                                                variant={isCurrent ? 'default' : 'secondary'}
                                                className="tabular-nums"
                                            >
                                                {t('Version', 'نسخه')} {v.number}
                                            </Badge>
                                            {isCurrent && (
                                                <Badge variant="outline" className="border-primary/40 text-primary">
                                                    {t('Current', 'جاری')}
                                                </Badge>
                                            )}
                                        </div>
                                        {!data.trashed && !isCurrent && (
                                            <Button
                                                type="button"
                                                size="sm"
                                                variant="outline"
                                                disabled={busy || data.current_version >= 100}
                                                onClick={() => void apply({ restore_version: v.number })}
                                            >
                                                <RotateCcw className="size-3.5" aria-hidden="true" />
                                                {t('Restore as new version', 'بازیابی به‌عنوان نسخه جدید')}
                                            </Button>
                                        )}
                                    </div>
                                    <p dir="auto" className="wrap-anywhere font-medium text-foreground">
                                        {v.original_name}
                                    </p>
                                    <p
                                        dir="ltr"
                                        className="flex flex-wrap items-center gap-x-2 text-xs text-muted-foreground"
                                    >
                                        {humanSize && (
                                            <span className="font-medium text-foreground/85 tabular-nums">
                                                {humanSize}
                                            </span>
                                        )}
                                        <span className="font-mono tabular-nums">{v.size_bytes} B</span>
                                        <span aria-hidden="true">·</span>
                                        <span>{v.mime_type}</span>
                                    </p>
                                    <p dir="ltr" className="wrap-anywhere font-mono text-[11px] text-muted-foreground">
                                        {v.sha256}
                                    </p>
                                    <p className="text-xs text-muted-foreground">
                                        {new Date(Number(v.created_at_unix) * 1000).toLocaleString(
                                            locale === 'fa' ? 'fa-IR' : 'en',
                                        )}
                                    </p>
                                </div>
                            );
                        })}
                    </div>
                    {!data.trashed && (
                        <section className="space-y-2.5 rounded-xl border border-border/75 bg-muted/20 p-3.5">
                            <div className="block space-y-1.5 text-sm">
                                <span className="font-medium">
                                    {t('New version from another verified file', 'نسخه جدید از فایل تأییدشده دیگر')}
                                </span>
                                <AppSelect
                                    aria-label={t(
                                        'New version from another verified file',
                                        'نسخه جدید از فایل تأییدشده دیگر',
                                    )}
                                    value={source}
                                    disabled={busy || data.current_version >= 100}
                                    onValueChange={setSource}
                                    options={[
                                        {
                                            value: '',
                                            label: t('Choose a loaded file', 'یک فایل بارگذاری‌شده را انتخاب کنید'),
                                        },
                                        ...sources.map((f) => ({
                                            value: f.id,
                                            label: `${f.name} (#${f.id})`,
                                        })),
                                    ]}
                                />
                            </div>
                            <p className="text-xs leading-relaxed text-muted-foreground">
                                {t(
                                    'Upload a replacement first, then select it here. Only files in the loaded view are offered. No new Telegram upload is performed.',
                                    'ابتدا فایل جایگزین را آپلود کنید، سپس اینجا انتخاب کنید. فقط فایل‌های نمای بارگذاری‌شده نمایش داده می‌شوند. آپلود مجدد تلگرام انجام نمی‌شود.',
                                )}
                            </p>
                            <Button
                                type="button"
                                size="sm"
                                disabled={!source || busy || data.current_version >= 100}
                                onClick={() =>
                                    void apply({
                                        source_file_id: source,
                                        source_version: sources.find((f) => f.id === source)?.current_version ?? 1,
                                    })
                                }
                            >
                                <Plus className="size-3.5" aria-hidden="true" />
                                {t('Add version', 'افزودن نسخه')}
                            </Button>
                        </section>
                    )}
                </>
            )}
            <div className="flex flex-wrap items-center justify-between gap-2 border-t border-border/60 pt-3">
                <Button
                    type="button"
                    size="sm"
                    variant="outline"
                    disabled={busy}
                    onClick={() => setReload((n) => n + 1)}
                >
                    <RefreshCw className="size-3.5" aria-hidden="true" />
                    {t('Refresh', 'تازه‌سازی')}
                </Button>
                <Button type="button" size="sm" variant="outline" disabled={busy} onClick={onClose}>
                    {t('Close', 'بستن')}
                </Button>
            </div>
        </div>
    );
}
