import { buttonVariants } from '@/components/ui/button';
import { useEffect, useRef, useState } from 'react';
import { mutate, type FileEntry, type Locale } from '../../lib/catalog-ui';
import {
    identity,
    status,
    pin,
    unpin,
    exportPin,
    OWNER_BUDGET,
    OFFLINE_OWNER_EVENT,
    OFFLINE_OWNER_KEY,
    type PinIdentity,
    type PinStatus,
} from '../../lib/offline-pins';

const button = buttonVariants({ variant: 'outline', size: 'sm' });

export default function OfflinePins({
    owner,
    file,
    locale,
    onBusy,
    onClose,
}: {
    owner: string;
    file: FileEntry;
    locale: Locale;
    onBusy: (v: boolean) => void;
    onClose: () => void;
}) {
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const [snapshot, setSnapshot] = useState<PinStatus | null>(null);
    const [busy, setBusy] = useState(false);
    const [notice, setNotice] = useState('');
    const [error, setError] = useState(false);
    const [progress, setProgress] = useState<{ phase: string; bytes: number; size: number } | null>(null);
    const active = useRef<AbortController | null>(null);
    const live = useRef(true);
    let p: PinIdentity | null = null;
    try {
        p = identity(file);
    } catch {
        /* unsupported size or identity */
    }
    const reload = async (signal: AbortSignal) => {
        const s = await status(owner, identity(file), signal);
        if (live.current && !signal.aborted) setSnapshot(s);
    };
    useEffect(() => {
        live.current = true;
        const c = new AbortController();
        const invalidate = () => {
            try {
                if (localStorage.getItem(OFFLINE_OWNER_KEY) === owner) return;
            } catch {
                /* fail closed */
            }
            c.abort();
            active.current?.abort();
            setSnapshot(null);
            setNotice('Account scope changed.');
            setError(true);
        };
        window.addEventListener('storage', invalidate);
        window.addEventListener(OFFLINE_OWNER_EVENT, invalidate);
        if (p)
            void reload(c.signal).catch(() => {
                if (!c.signal.aborted) {
                    setNotice(
                        t('Offline storage unavailable or busy.', 'فضای آفلاین در دسترس نیست یا در حال استفاده است.'),
                    );
                    setError(true);
                }
            });
        return () => {
            live.current = false;
            c.abort();
            active.current?.abort();
            window.removeEventListener('storage', invalidate);
            window.removeEventListener(OFFLINE_OWNER_EVENT, invalidate);
        };
        // This modal is mounted for a single immutable file snapshot.
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [owner, file.id, file.current_version, file.sha256, file.size_bytes]);
    async function run(task: (signal: AbortSignal) => Promise<void>) {
        if (!p || active.current) return;
        const c = new AbortController();
        active.current = c;
        setBusy(true);
        onBusy(true);
        setError(false);
        setNotice('');
        setProgress(null);
        try {
            await task(c.signal);
            await reload(c.signal);
        } catch (e) {
            if (live.current) {
                setError(true);
                setNotice(
                    c.signal.aborted
                        ? t('Cancelled.', 'لغو شد.')
                        : t(
                              'Operation failed. Check account, storage quota, server readiness and content integrity.',
                              'عملیات ناموفق بود؛ حساب، ظرفیت، آمادگی سرور و صحت محتوا را بررسی کنید.',
                          ),
                );
            }
            console.debug('Offline operation failed', e instanceof Error ? e.name : 'unknown');
        } finally {
            active.current = null;
            if (live.current) {
                setBusy(false);
                onBusy(false);
                setProgress(null);
            }
        }
    }
    function saveLocal(v: PinIdentity) {
        void run(async (signal) => {
            const blob = await exportPin(owner, v, signal, (bytes) =>
                setProgress({ phase: t('Verifying', 'اعتبارسنجی'), bytes, size: v.size }),
            );
            signal.throwIfAborted();
            const url = URL.createObjectURL(blob);
            const a = document.createElement('a');
            a.href = url;
            const safeName = Array.from(file.name, (c) =>
                c === '/' || c === '\\' || c.charCodeAt(0) < 32 ? '_' : c,
            ).join('');
            a.download = 'offline-v' + v.version + '-' + safeName;
            a.click();
            setTimeout(() => URL.revokeObjectURL(url), 30_000);
            setNotice(
                t('Verified local copy sent to browser download.', 'نسخه محلی تأییدشده به دانلود مرورگر ارسال شد.'),
            );
        });
    }
    return (
        <div className="space-y-3">
            <p className="text-sm">
                {t(
                    'Copies stay on this browser, unencrypted, after sign-out. Use only a trusted device. Offline access is limited to this loaded account view; a disconnected browser cannot enforce remote revocation.',
                    'نسخه‌ها بدون رمزگذاری در همین مرورگر حتی پس از خروج باقی می‌مانند. فقط روی دستگاه مورد اعتماد استفاده کنید. دسترسی آفلاین فعلاً محدود به نمای باز حساب است و در قطع اینترنت امکان اعمال لغو دسترسی سرور وجود ندارد.',
                )}
            </p>
            {!p && (
                <p role="alert">
                    {t(
                        'Offline pin supports verified versions up to 64 MiB.',
                        'پین آفلاین برای نسخه تأییدشده تا ۶۴ MiB پشتیبانی می‌شود.',
                    )}
                </p>
            )}
            {notice && (
                <p role={error ? 'alert' : 'status'} className="text-sm">
                    {notice}
                </p>
            )}
            {snapshot && (
                <p className="text-sm">
                    {t('Account storage', 'فضای حساب')}: {(snapshot.used / 1048576).toFixed(2)} /{' '}
                    {OWNER_BUDGET / 1048576} MiB
                </p>
            )}
            {p && (
                <p className="text-sm">
                    {t('Current version', 'نسخه جاری')}: {p.version} ·{' '}
                    {!snapshot
                        ? t('Status unavailable', 'وضعیت نامشخص')
                        : snapshot.present
                          ? snapshot.sizeMatches
                              ? t(
                                    'Local copy present — verify before export',
                                    'نسخه محلی موجود؛ پیش از دریافت اعتبارسنجی می‌شود',
                                )
                              : t('Incomplete copy — remove and retry', 'نسخه ناقص؛ حذف و تلاش مجدد')
                          : t('Not pinned', 'پین نشده')}
                </p>
            )}
            {progress && (
                <div>
                    <label className="text-sm">
                        {progress.phase} — {Math.floor((progress.bytes / progress.size) * 100)}%
                    </label>
                    <progress className="w-full" max={progress.size} value={progress.bytes} />
                </div>
            )}
            {p && (
                <div className="flex flex-wrap gap-2">
                    <button
                        className={button}
                        disabled={busy}
                        onClick={() =>
                            void run(async () => {
                                await mutate('/files/' + p.id + '/download-status?version=' + p.version, 'POST');
                                setNotice(
                                    t(
                                        'Server preparation requested; retry pin when ready.',
                                        'آماده‌سازی سرور درخواست شد؛ پس از آماده شدن پین کنید.',
                                    ),
                                );
                            })
                        }
                    >
                        {t('Prepare server download', 'آماده‌سازی دانلود سرور')}
                    </button>
                    <button
                        className={button}
                        disabled={busy || !snapshot || snapshot.present}
                        onClick={() =>
                            void run(async (signal) => {
                                if (
                                    !window.confirm(
                                        t(
                                            'Keep an unencrypted local copy on this device?',
                                            'نسخه رمزگذاری‌نشده روی این دستگاه نگهداری شود؟',
                                        ),
                                    )
                                )
                                    return;
                                await pin(owner, p, signal, (phase, bytes) =>
                                    setProgress({
                                        phase:
                                            phase === 'download'
                                                ? t('Downloading', 'دانلود')
                                                : t('Verifying', 'اعتبارسنجی'),
                                        bytes,
                                        size: p.size,
                                    }),
                                );
                                setNotice(t('Pinned and verified.', 'پین و اعتبارسنجی شد.'));
                            })
                        }
                    >
                        {t('Pin offline', 'پین آفلاین')}
                    </button>
                    <button className={button} disabled={busy} onClick={() => void run(async () => {})}>
                        {t('Refresh', 'تازه‌سازی')}
                    </button>
                </div>
            )}
            {snapshot?.versions.map((v) => (
                <div key={v.name} className="rounded border p-2 text-sm">
                    <div>
                        {t('Version', 'نسخه')} {v.identity.version} · {v.size} B{' '}
                        {v.size !== v.identity.size && t('Incomplete', 'ناقص')}
                    </div>
                    <div className="flex flex-wrap gap-2">
                        <button
                            className={button}
                            disabled={busy || v.size !== v.identity.size}
                            onClick={() => saveLocal(v.identity)}
                        >
                            {t('Download local copy', 'دریافت نسخه محلی')}
                        </button>
                        <button
                            className={button}
                            disabled={busy}
                            onClick={() =>
                                void run(async (signal) => {
                                    if (window.confirm(t('Remove only this local copy?', 'فقط این نسخه محلی حذف شود؟')))
                                        await unpin(owner, v.identity, signal);
                                })
                            }
                        >
                            {t('Unpin', 'حذف پین')}
                        </button>
                    </div>
                </div>
            ))}
            <div className="flex gap-2">
                {busy && (
                    <button className={button} onClick={() => active.current?.abort()}>
                        {t('Cancel', 'لغو')}
                    </button>
                )}
                <button className={button} disabled={busy} onClick={onClose}>
                    {t('Close', 'بستن')}
                </button>
            </div>
        </div>
    );
}
