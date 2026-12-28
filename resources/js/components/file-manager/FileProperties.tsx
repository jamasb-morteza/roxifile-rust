import { buttonVariants } from '@/components/ui/button';
import { useEffect, useRef, useState } from 'react';
import { errorLabel, json, mutate, type Locale } from '../../lib/catalog-ui';

const button = buttonVariants({ variant: 'outline', size: 'sm' });
type Properties = {
    id: string;
    name: string;
    original_name: string;
    directory_id: string | null;
    extension: string | null;
    mime_type: string;
    mime_source: string;
    size_bytes: string;
    sha256: string;
    created_at_unix: string;
    updated_at_unix: string;
    verified_at_unix: string;
    provider: 'telegram' | 's3' | 'local';
    connection_id: string;
    connection_kind: string;
    connection_state: string;
    encryption_status: string;
    trashed: boolean;
    tags: string[];
    custom_metadata: Record<string, string>;
    metadata_revision: string;
};
type Entry = { key: string; value: string; localId: number; reserved?: boolean };
const reserved = (key: string) => key === 'description' || key === 'tags';
const field = 'w-full min-w-0 rounded-md border border-border bg-transparent p-2 text-sm ';
function validText(value: string): boolean {
    for (const c of value) {
        const n = c.codePointAt(0) ?? 0;
        if (n < 32 || (n >= 127 && n <= 159) || (n >= 0x202a && n <= 0x202e) || (n >= 0x2066 && n <= 0x2069))
            return false;
    }
    return true;
}
export default function FileProperties({
    id,
    locale,
    busy,
    onBusy,
    onSnapshot,
    onClose,
}: {
    id: string;
    locale: Locale;
    busy: boolean;
    onBusy: (busy: boolean) => void;
    onSnapshot: (snapshot: Pick<Properties, 'id' | 'metadata_revision' | 'tags'>) => void;
    onClose: () => void;
}) {
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const [data, setData] = useState<Properties | null>(null);
    const [entries, setEntries] = useState<Entry[]>([]);
    const [error, setError] = useState('');
    const [notice, setNotice] = useState('');
    const [reload, setReload] = useState(0);
    const [loading, setLoading] = useState(true);
    const locked = useRef(false);
    const serial = useRef(0);
    const alive = useRef(true);
    useEffect(() => {
        alive.current = true;
        return () => {
            alive.current = false;
        };
    }, []);
    useEffect(() => {
        const c = new AbortController();
        setLoading(true);
        setData(null);
        setError('');
        setNotice('');
        void json<Properties>('/files/' + id + '/properties', { signal: c.signal })
            .then((p) => {
                if (!c.signal.aborted) {
                    setData(p);
                    onSnapshot(p);
                    setEntries(
                        Object.entries(p.custom_metadata).map(([key, value]) => ({
                            key,
                            value,
                            localId: serial.current++,
                            reserved: reserved(key),
                        })),
                    );
                }
            })
            .catch((e: unknown) => {
                if (!c.signal.aborted) setError(errorLabel(e, locale));
            })
            .finally(() => {
                if (!c.signal.aborted) setLoading(false);
            });
        return () => c.abort();
    }, [id, locale, reload, onSnapshot]);
    const description = entries.find((e) => e.reserved && e.key === 'description');
    const tags = entries.find((e) => e.reserved && e.key === 'tags');
    function changeReserved(key: string, value: string) {
        setEntries((old) => {
            const existing = old.find((e) => e.reserved && e.key === key);
            const other = old.filter((e) => !(e.reserved && e.key === key));
            return value
                ? [...other, { key, value, localId: existing?.localId ?? serial.current++, reserved: true }]
                : other;
        });
    }
    const encoder = new TextEncoder();
    const keys = entries.map((e) => e.key);
    const valid =
        entries.length <= 16 &&
        new Set(keys).size === keys.length &&
        entries.every(
            (e) =>
                /^[A-Za-z][A-Za-z0-9_.-]{0,63}$/.test(e.key) &&
                (e.reserved || !reserved(e.key)) &&
                encoder.encode(e.value).length <= 256 &&
                validText(e.value),
        ) &&
        encoder.encode(JSON.stringify(Object.fromEntries(entries.map((e) => [e.key, e.value])))).length <= 4096;
    async function save() {
        if (!data || data.trashed || !valid || locked.current || busy || loading) return;
        locked.current = true;
        onBusy(true);
        setError('');
        setNotice('');
        try {
            const next = await mutate<Properties>('/files/' + id + '/metadata', 'PATCH', {
                revision: data.metadata_revision,
                entries: entries.map(({ key, value }) => ({ key, value })),
            });
            if (alive.current) {
                setData(next);
                onSnapshot(next);
                setEntries(
                    Object.entries(next.custom_metadata).map(([key, value]) => ({
                        key,
                        value,
                        localId: serial.current++,
                        reserved: reserved(key),
                    })),
                );
                setNotice(t('Metadata saved.', 'فراداده ذخیره شد.'));
            }
        } catch (e: unknown) {
            if (alive.current) setError(errorLabel(e, locale));
        } finally {
            locked.current = false;
            onBusy(false);
        }
    }
    const date = (v: string) => new Date(Number(v) * 1000).toLocaleString(locale === 'fa' ? 'fa-IR' : 'en');
    const connectionState = (s: string) =>
        ({
            authorized: t('Authorized (not a live health check)', 'مجاز (نه بررسی زنده اتصال)'),
            invalidated: t('Invalidated', 'باطل‌شده'),
            pending: t('Pending', 'در انتظار'),
        })[s] ?? s;
    const rows = data
        ? [
              [t('Name', 'نام'), data.name],
              [t('Original name', 'نام اصلی'), data.original_name],
              [t('Size (bytes)', 'حجم (بایت)'), data.size_bytes],
              [t('Extension', 'پسوند'), data.extension ?? '—'],
              [t('MIME type', 'نوع MIME'), data.mime_type],
              [t('MIME evidence', 'شواهد MIME'), data.mime_source],
              [t('Provider', 'ارائه‌دهنده'), data.provider === 's3' ? t('S3-compatible', 'S3 سازگار') : 'Telegram'],
              [t('Storage connection', 'اتصال ذخیره‌سازی'), '#' + data.connection_id + ' · ' + data.connection_kind],
              [t('Connection status', 'وضعیت اتصال'), connectionState(data.connection_state)],
              [
                  t('Encryption', 'رمزنگاری'),
                  data.encryption_status === 'not_managed'
                      ? t('Standard (server-searchable)', 'معمولی (قابل جستجو در سرور)')
                      : data.encryption_status === 'protected'
                        ? t('Protected (ROXIF001 E2EE)', 'محافظت‌شده (ROXIF001 E2EE)')
                        : t('Unknown', 'نامشخص'),
              ],
              [t('SHA-256', 'SHA-256'), data.sha256],
              [t('Created', 'ایجاد'), date(data.created_at_unix)],
              [t('Updated', 'به‌روزرسانی'), date(data.updated_at_unix)],
              [t('Verified', 'تأیید محتوا'), date(data.verified_at_unix)],
          ]
        : [];
    return (
        <div className="space-y-4">
            {error && (
                <p role="alert" className="text-sm text-danger-text">
                    {error}
                </p>
            )}
            {notice && (
                <p role="status" className="text-sm">
                    {notice}
                </p>
            )}
            {loading ? (
                <p role="status">{t('Loading properties…', 'در حال بارگذاری مشخصات…')}</p>
            ) : (
                data && (
                    <>
                        <dl className="grid grid-cols-[minmax(0,1fr)_minmax(0,2fr)] gap-x-3 gap-y-2 text-sm">
                            {rows.map(([label, value]) => (
                                <div key={label} className="contents">
                                    <dt className="text-muted-foreground">{label}</dt>
                                    <dd dir="auto" className="min-w-0 wrap-anywhere">
                                        {value}
                                    </dd>
                                </div>
                            ))}
                        </dl>
                        <p className="text-xs text-muted-foreground">
                            {t(
                                'Encryption status describes RoxiFile-managed encryption only; it does not inspect arbitrary encrypted input files.',
                                'وضعیت رمزنگاری فقط مربوط به رمزنگاری تحت مدیریت RoxiFile است؛ محتوای فایل رمزنگاری‌شده توسط ابزارهای دیگر بررسی نمی‌شود.',
                            )}
                        </p>
                        <section className="border-t border-border pt-3 ">
                            <h3 className="font-medium">{t('Custom metadata', 'فراداده سفارشی')}</h3>
                            <p className="my-2 text-xs text-muted-foreground">
                                {t(
                                    'Up to 16 text fields. Do not store passwords or secrets. Copies receive an independent snapshot.',
                                    'حداکثر ۱۶ فیلد متنی. رمز عبور یا اطلاعات محرمانه وارد نکنید. کپی‌ها فراداده مستقل دارند.',
                                )}
                            </p>
                            <label className="mb-3 block text-sm">
                                {t('Description', 'توضیحات')}
                                <textarea
                                    className={field}
                                    rows={2}
                                    maxLength={256}
                                    dir="auto"
                                    disabled={busy || data.trashed || (!description && entries.length >= 16)}
                                    value={description?.value ?? ''}
                                    onChange={(e) => changeReserved('description', e.target.value)}
                                />
                                <span className="text-xs text-muted-foreground">
                                    {t(
                                        'Single-line description, up to 256 UTF-8 bytes; searchable.',
                                        'توضیح تک‌خطی تا ۲۵۶ بایت UTF-8؛ قابل جست‌وجو.',
                                    )}
                                </span>
                            </label>
                            <label className="mb-3 block text-sm">
                                {t('Tags (labels)', 'برچسب‌ها')}
                                <input
                                    className={field}
                                    maxLength={256}
                                    dir="auto"
                                    disabled={busy || data.trashed || (!tags && entries.length >= 16)}
                                    value={tags?.value ?? ''}
                                    onChange={(e) => changeReserved('tags', e.target.value)}
                                />
                                <span className="text-xs text-muted-foreground">
                                    {t(
                                        'Comma-separated labels, 256 UTF-8 bytes total. Dedicated tag filters are not yet available.',
                                        'برچسب‌های جداشده با ویرگول، حداکثر ۲۵۶ بایت UTF-8. فیلتر اختصاصی هنوز آماده نیست.',
                                    )}
                                </span>
                            </label>
                            <div className="space-y-2">
                                {entries
                                    .filter((e) => !e.reserved)
                                    .map((entry, i) => (
                                        <div
                                            key={entry.localId}
                                            className="grid grid-cols-[minmax(0,1fr)_minmax(0,2fr)_auto] items-end gap-2"
                                        >
                                            <label className="text-xs">
                                                {t('Key', 'کلید')} {i + 1}
                                                <input
                                                    dir="ltr"
                                                    className={field}
                                                    disabled={busy || data.trashed}
                                                    value={entry.key}
                                                    maxLength={64}
                                                    onChange={(e) =>
                                                        setEntries((old) =>
                                                            old.map((x) =>
                                                                x.localId === entry.localId
                                                                    ? {
                                                                          ...x,
                                                                          key: e.target.value,
                                                                      }
                                                                    : x,
                                                            ),
                                                        )
                                                    }
                                                />
                                            </label>
                                            <label className="text-xs">
                                                {t('Value', 'مقدار')} {i + 1}
                                                <input
                                                    className={field}
                                                    disabled={busy || data.trashed}
                                                    value={entry.value}
                                                    maxLength={256}
                                                    onChange={(e) =>
                                                        setEntries((old) =>
                                                            old.map((x) =>
                                                                x.localId === entry.localId
                                                                    ? { ...x, value: e.target.value }
                                                                    : x,
                                                            ),
                                                        )
                                                    }
                                                />
                                            </label>
                                            {!data.trashed && (
                                                <button
                                                    className={button}
                                                    aria-label={t('Remove field ', 'حذف فیلد ') + (i + 1)}
                                                    disabled={busy}
                                                    onClick={() =>
                                                        setEntries((old) =>
                                                            old.filter((x) => x.localId !== entry.localId),
                                                        )
                                                    }
                                                >
                                                    ×
                                                </button>
                                            )}
                                        </div>
                                    ))}
                            </div>
                            {!valid && (
                                <p role="alert" className="mt-2 text-xs text-danger-text">
                                    {t(
                                        'Use unique ASCII keys starting with a letter, excluding description and tags; values up to 256 UTF-8 bytes and 4096 encoded bytes total.',
                                        'کلیدهای یکتا با حرف انگلیسی آغاز شوند و description و tags نباشند؛ مقدار حداکثر ۲۵۶ بایت و مجموع ۴۰۹۶ بایت.',
                                    )}
                                </p>
                            )}
                            {!data.trashed && (
                                <div className="mt-3 flex flex-wrap gap-2">
                                    <button
                                        className={button}
                                        disabled={busy || entries.length >= 16}
                                        onClick={() =>
                                            setEntries((old) => [
                                                ...old,
                                                { key: '', value: '', localId: serial.current++ },
                                            ])
                                        }
                                    >
                                        {t('Add field', 'افزودن فیلد')}
                                    </button>
                                    <button className={button} disabled={busy || !valid} onClick={() => void save()}>
                                        {t('Save metadata', 'ذخیره فراداده')}
                                    </button>
                                </div>
                            )}
                        </section>
                    </>
                )
            )}
            <div className="flex flex-wrap gap-2">
                <button className={button} disabled={busy || loading} onClick={() => setReload((n) => n + 1)}>
                    {t('Reload properties', 'بارگذاری مجدد مشخصات')}
                </button>
                <button className={button} disabled={busy} onClick={onClose}>
                    {t('Close', 'بستن')}
                </button>
            </div>
        </div>
    );
}
