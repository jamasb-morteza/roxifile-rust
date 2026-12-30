import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Spinner } from '@/components/ui/spinner';
import { Check, Copy, LockKeyhole, Plus, RefreshCw, Shield, X } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import CatalogIcon from './CatalogIcon';
import { parseByteCount } from '../../lib/byte-units';
import { storageSize } from '../../lib/storage-usage';
import { errorLabel, json, mutate, type Locale } from '../../lib/catalog-ui';

function safeHumanSize(raw: string): string | null {
    try {
        return storageSize(parseByteCount(raw));
    } catch {
        return null;
    }
}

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
const field =
    'mt-1 w-full min-w-0 rounded-md border border-input bg-background px-2.5 py-2 text-sm shadow-2xs outline-none focus-visible:border-ring focus-visible:ring-ring/50 focus-visible:ring-[3px] disabled:opacity-50';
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
    const [copiedSha, setCopiedSha] = useState(false);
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
    const copySha = async (sha: string) => {
        try {
            await navigator.clipboard.writeText(sha);
            if (alive.current) {
                setCopiedSha(true);
                window.setTimeout(() => {
                    if (alive.current) setCopiedSha(false);
                }, 1500);
            }
        } catch {
            /* Clipboard unavailable in restricted contexts. */
        }
    };
    const humanSize = data ? safeHumanSize(data.size_bytes) : null;
    const isProtected = data?.encryption_status === 'protected';
    const providerLabel =
        data?.provider === 's3'
            ? t('S3-compatible', 'S3 سازگار')
            : data?.provider === 'local'
              ? t('Local', 'محلی')
              : 'Telegram';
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
            {notice && (
                <p
                    role="status"
                    className="rounded-lg border border-emerald-500/35 bg-emerald-500/10 px-3 py-2 text-sm text-emerald-800 dark:text-emerald-200"
                >
                    {notice}
                </p>
            )}
            {loading ? (
                <p
                    role="status"
                    className="flex items-center gap-2 rounded-lg border border-border/60 bg-muted/25 px-3 py-3 text-sm text-muted-foreground"
                >
                    <Spinner className="size-4 shrink-0" aria-hidden="true" />
                    <span>{t('Loading properties…', 'در حال بارگذاری مشخصات…')}</span>
                </p>
            ) : (
                data && (
                    <>
                        <div className="flex items-start gap-3 rounded-xl border border-border/75 bg-muted/25 p-3">
                            <CatalogIcon kind="file" mime={data.mime_type} size="md" encrypted={isProtected} />
                            <div className="min-w-0 flex-1 space-y-1.5">
                                <p dir="auto" className="break-all text-sm font-semibold leading-snug text-foreground">
                                    {data.name}
                                </p>
                                <div className="flex flex-wrap items-center gap-1.5">
                                    {humanSize && (
                                        <Badge variant="outline" className="font-mono tabular-nums">
                                            {humanSize}
                                        </Badge>
                                    )}
                                    <Badge variant="secondary">{providerLabel}</Badge>
                                    <Badge
                                        variant="outline"
                                        className={
                                            isProtected
                                                ? 'border-emerald-500/35 bg-emerald-500/12 text-emerald-700 dark:text-emerald-300'
                                                : 'text-muted-foreground'
                                        }
                                    >
                                        {isProtected ? (
                                            <LockKeyhole className="size-3" aria-hidden="true" />
                                        ) : (
                                            <Shield className="size-3" aria-hidden="true" />
                                        )}
                                        {isProtected
                                            ? t('Protected (E2EE)', 'محافظت‌شده (E2EE)')
                                            : t('Standard', 'معمولی')}
                                    </Badge>
                                </div>
                            </div>
                        </div>
                        <div className="space-y-3 rounded-xl border border-border/75 bg-muted/20 p-3.5">
                            <dl className="grid grid-cols-[minmax(0,1fr)_minmax(0,2fr)] gap-x-3 gap-y-2 text-xs">
                                {rows.map(([label, value]) => (
                                    <div key={label} className="contents">
                                        <dt className="self-center text-muted-foreground">{label}</dt>
                                        <dd
                                            dir={label === 'SHA-256' ? 'ltr' : 'auto'}
                                            className={
                                                label === 'SHA-256'
                                                    ? 'flex min-w-0 items-start justify-between gap-2 font-mono text-[11px] wrap-anywhere'
                                                    : 'min-w-0 wrap-anywhere text-foreground'
                                            }
                                        >
                                            <span className="min-w-0">{value}</span>
                                            {label === 'SHA-256' && (
                                                <Button
                                                    type="button"
                                                    variant="ghost"
                                                    size="icon"
                                                    className="size-6 shrink-0"
                                                    aria-label={t('Copy SHA-256', 'کپی SHA-256')}
                                                    onClick={() => void copySha(value)}
                                                >
                                                    {copiedSha ? (
                                                        <Check
                                                            className="size-3.5 text-emerald-600 dark:text-emerald-400"
                                                            aria-hidden="true"
                                                        />
                                                    ) : (
                                                        <Copy className="size-3.5" aria-hidden="true" />
                                                    )}
                                                </Button>
                                            )}
                                        </dd>
                                    </div>
                                ))}
                            </dl>
                            <p className="border-t border-border/60 pt-2.5 text-[11px] leading-relaxed text-muted-foreground">
                                {t(
                                    'Encryption status describes RoxiFile-managed encryption only; it does not inspect arbitrary encrypted input files.',
                                    'وضعیت رمزنگاری فقط مربوط به رمزنگاری تحت مدیریت RoxiFile است؛ محتوای فایل رمزنگاری‌شده توسط ابزارهای دیگر بررسی نمی‌شود.',
                                )}
                            </p>
                        </div>
                        <section className="space-y-3 rounded-xl border border-border/75 bg-card p-3.5">
                            <div className="space-y-0.5">
                                <h3 className="text-sm font-semibold">{t('Custom metadata', 'فراداده سفارشی')}</h3>
                                <p className="text-xs text-muted-foreground">
                                    {t(
                                        'Up to 16 text fields. Do not store passwords or secrets. Copies receive an independent snapshot.',
                                        'حداکثر ۱۶ فیلد متنی. رمز عبور یا اطلاعات محرمانه وارد نکنید. کپی‌ها فراداده مستقل دارند.',
                                    )}
                                </p>
                            </div>
                            <label className="block text-sm font-medium">
                                <span>{t('Description', 'توضیحات')}</span>
                                <textarea
                                    className={field}
                                    rows={2}
                                    maxLength={256}
                                    dir="auto"
                                    disabled={busy || data.trashed || (!description && entries.length >= 16)}
                                    value={description?.value ?? ''}
                                    onChange={(e) => changeReserved('description', e.target.value)}
                                />
                                <span className="mt-1 block text-xs font-normal text-muted-foreground">
                                    {t(
                                        'Single-line description, up to 256 UTF-8 bytes; searchable.',
                                        'توضیح تک‌خطی تا ۲۵۶ بایت UTF-8؛ قابل جست‌وجو.',
                                    )}
                                </span>
                            </label>
                            <label className="block text-sm font-medium">
                                <span>{t('Tags (labels)', 'برچسب‌ها')}</span>
                                <Input
                                    className="mt-1"
                                    maxLength={256}
                                    dir="auto"
                                    disabled={busy || data.trashed || (!tags && entries.length >= 16)}
                                    value={tags?.value ?? ''}
                                    onChange={(e) => changeReserved('tags', e.target.value)}
                                />
                                <span className="mt-1 block text-xs font-normal text-muted-foreground">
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
                                            className="grid grid-cols-[minmax(0,1fr)_minmax(0,2fr)_auto] items-end gap-2 rounded-lg border border-border/60 bg-muted/20 p-2.5"
                                        >
                                            <label className="space-y-1 text-xs font-medium">
                                                <span>
                                                    {t('Key', 'کلید')} {i + 1}
                                                </span>
                                                <Input
                                                    dir="ltr"
                                                    className="h-8 text-xs"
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
                                            <label className="space-y-1 text-xs font-medium">
                                                <span>
                                                    {t('Value', 'مقدار')} {i + 1}
                                                </span>
                                                <Input
                                                    className="h-8 text-xs"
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
                                                <Button
                                                    type="button"
                                                    variant="ghost"
                                                    size="icon"
                                                    className="size-8 shrink-0 text-muted-foreground hover:text-danger-text"
                                                    aria-label={t('Remove field ', 'حذف فیلد ') + (i + 1)}
                                                    disabled={busy}
                                                    onClick={() =>
                                                        setEntries((old) =>
                                                            old.filter((x) => x.localId !== entry.localId),
                                                        )
                                                    }
                                                >
                                                    <X className="size-3.5" aria-hidden="true" />
                                                </Button>
                                            )}
                                        </div>
                                    ))}
                            </div>
                            {!valid && (
                                <p
                                    role="alert"
                                    className="rounded-lg border border-destructive/35 bg-destructive/10 px-3 py-2 text-xs text-danger-text"
                                >
                                    {t(
                                        'Use unique ASCII keys starting with a letter, excluding description and tags; values up to 256 UTF-8 bytes and 4096 encoded bytes total.',
                                        'کلیدهای یکتا با حرف انگلیسی آغاز شوند و description و tags نباشند؛ مقدار حداکثر ۲۵۶ بایت و مجموع ۴۰۹۶ بایت.',
                                    )}
                                </p>
                            )}
                            {!data.trashed && (
                                <div className="flex flex-wrap gap-2 pt-1">
                                    <Button
                                        type="button"
                                        size="sm"
                                        variant="outline"
                                        disabled={busy || entries.length >= 16}
                                        onClick={() =>
                                            setEntries((old) => [
                                                ...old,
                                                { key: '', value: '', localId: serial.current++ },
                                            ])
                                        }
                                    >
                                        <Plus className="size-3.5" aria-hidden="true" />
                                        {t('Add field', 'افزودن فیلد')}
                                    </Button>
                                    <Button
                                        type="button"
                                        size="sm"
                                        disabled={busy || !valid}
                                        onClick={() => void save()}
                                    >
                                        {t('Save metadata', 'ذخیره فراداده')}
                                    </Button>
                                </div>
                            )}
                        </section>
                    </>
                )
            )}
            <div className="flex flex-wrap items-center justify-between gap-2 border-t border-border/60 pt-3">
                <Button
                    type="button"
                    size="sm"
                    variant="outline"
                    disabled={busy || loading}
                    onClick={() => setReload((n) => n + 1)}
                >
                    <RefreshCw className="size-3.5" aria-hidden="true" />
                    {t('Reload properties', 'بارگذاری مجدد مشخصات')}
                </Button>
                <Button type="button" size="sm" variant="outline" disabled={busy} onClick={onClose}>
                    {t('Close', 'بستن')}
                </Button>
            </div>
        </div>
    );
}
