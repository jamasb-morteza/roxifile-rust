import { buttonVariants } from '@/components/ui/button';
import { AppSelect } from '@/components/ui/select';
import { useEffect, useRef, useState } from 'react';
import { errorLabel, json, mutate, type FileEntry, type Locale } from '../../lib/catalog-ui';

const button = buttonVariants({ variant: 'outline', size: 'sm' });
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
        <div className="space-y-3">
            {error && (
                <p role="alert" className="text-sm text-danger-text">
                    {error}
                </p>
            )}
            {!data && !error && <p role="status">{t('Loading version history…', 'در حال بارگذاری نسخه‌ها…')}</p>}
            {data && (
                <>
                    <p className="text-sm">
                        {t('Current version', 'نسخه جاری')}: {data.current_version} / 100
                    </p>
                    <div className="max-h-[45vh] space-y-2 overflow-auto">
                        {data.versions.map((v) => (
                            <div key={v.number} className="rounded-md border border-border p-2 text-sm ">
                                <div className="flex flex-wrap items-center justify-between gap-2">
                                    <strong>
                                        {t('Version', 'نسخه')} {v.number}
                                        {v.number === data.current_version ? ' · ' + t('Current', 'جاری') : ''}
                                    </strong>
                                    {!data.trashed && v.number !== data.current_version && (
                                        <button
                                            className={button}
                                            disabled={busy || data.current_version >= 100}
                                            onClick={() => void apply({ restore_version: v.number })}
                                        >
                                            {t('Restore as new version', 'بازیابی به‌عنوان نسخه جدید')}
                                        </button>
                                    )}
                                </div>
                                <p className="wrap-anywhere">{v.original_name}</p>
                                <p dir="ltr" className="text-xs">
                                    {v.size_bytes} B · {v.mime_type}
                                </p>
                                <p dir="ltr" className="wrap-anywhere font-mono text-xs">
                                    {v.sha256}
                                </p>
                                <p className="text-xs">
                                    {new Date(Number(v.created_at_unix) * 1000).toLocaleString(
                                        locale === 'fa' ? 'fa-IR' : 'en',
                                    )}
                                </p>
                            </div>
                        ))}
                    </div>
                    {!data.trashed && (
                        <section className="space-y-2 border-t border-border pt-3 ">
                            <div className="block text-sm">
                                <span>
                                    {t('New version from another verified file', 'نسخه جدید از فایل تأییدشده دیگر')}
                                </span>
                                <AppSelect
                                    aria-label={t(
                                        'New version from another verified file',
                                        'نسخه جدید از فایل تأییدشده دیگر',
                                    )}
                                    className="mt-1"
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
                            <p className="text-xs text-muted-foreground">
                                {t(
                                    'Upload a replacement first, then select it here. Only files in the loaded view are offered. No new Telegram upload is performed.',
                                    'ابتدا فایل جایگزین را آپلود کنید، سپس اینجا انتخاب کنید. فقط فایل‌های نمای بارگذاری‌شده نمایش داده می‌شوند. آپلود مجدد تلگرام انجام نمی‌شود.',
                                )}
                            </p>
                            <button
                                className={button}
                                disabled={!source || busy || data.current_version >= 100}
                                onClick={() =>
                                    void apply({
                                        source_file_id: source,
                                        source_version: sources.find((f) => f.id === source)?.current_version ?? 1,
                                    })
                                }
                            >
                                {t('Add version', 'افزودن نسخه')}
                            </button>
                        </section>
                    )}
                </>
            )}
            <div className="flex gap-2">
                <button className={button} disabled={busy} onClick={() => setReload((n) => n + 1)}>
                    {t('Refresh', 'تازه‌سازی')}
                </button>
                <button className={button} disabled={busy} onClick={onClose}>
                    {t('Close', 'بستن')}
                </button>
            </div>
        </div>
    );
}
