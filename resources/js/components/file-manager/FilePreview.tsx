import { buttonVariants } from '@/components/ui/button';
import { lazy, Suspense, useEffect, useRef, useState } from 'react';
import { watchPlayback } from '../../lib/playback-feedback';
const PdfPreview = lazy(() => import('./PdfPreview'));
const DocumentPreview = lazy(() => import('./DocumentPreview'));
import { errorLabel, json, mutate, type DownloadStatus, type FileEntry, type Locale } from '../../lib/catalog-ui';

const button = buttonVariants({ variant: 'outline', size: 'sm' });
type Kind = 'image' | 'audio' | 'video' | 'pdf' | 'text' | 'document' | 'unsupported';
function kind(file: FileEntry): Kind {
    const size = BigInt(file.size_bytes);
    const mime = file.mime_type;
    if (['image/png', 'image/jpeg', 'image/gif', 'image/webp', 'image/avif'].includes(mime))
        return size <= 32n * 1024n * 1024n ? 'image' : 'unsupported';
    if (mime === 'application/pdf') return size <= 32n * 1024n * 1024n ? 'pdf' : 'unsupported';
    if (['audio/mpeg', 'audio/flac', 'audio/wav', 'application/ogg'].includes(mime)) return 'audio';
    if (mime === 'application/mp4') return 'video';
    if (
        mime === 'application/zip' &&
        ['docx', 'odt', 'xlsx', 'ods', 'pptx', 'odp'].includes(file.extension ?? '') &&
        size <= 8n * 1024n * 1024n
    )
        return 'document';
    return size <= 1024n * 1024n && ['application/octet-stream', 'text/plain'].includes(mime) ? 'text' : 'unsupported';
}

export default function FilePreview({
    file,
    locale,
    busy,
    onBusy,
    onClose,
}: {
    file: FileEntry;
    locale: Locale;
    busy: boolean;
    onBusy: (busy: boolean) => void;
    onClose: () => void;
}) {
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const mode = kind(file);
    const base = '/files/' + file.id;
    const pin = file.current_version === undefined ? '' : '?version=' + file.current_version;
    const [status, setStatus] = useState<DownloadStatus | null>(null);
    const [error, setError] = useState('');
    const [loading, setLoading] = useState(mode !== 'unsupported');
    const [checking, setChecking] = useState(false);
    const [text, setText] = useState<string | null>(null);
    const [ready, setReady] = useState(false);
    const [musicAware, setMusicAware] = useState(false);
    const audio = useRef<HTMLAudioElement>(null);
    const [reload, setReload] = useState(0);
    const locked = useRef(false);
    const mounted = useRef(true);
    const available = status?.state === 'local' || status?.state === 'ready';
    useEffect(() => {
        mounted.current = true;
        return () => {
            mounted.current = false;
        };
    }, []);
    useEffect(() => {
        if (mode === 'unsupported') return;
        const c = new AbortController();
        setLoading(true);
        setError('');
        setStatus(null);
        setReady(false);
        setMusicAware(false);
        setText(null);
        void json<DownloadStatus>(base + '/download-status' + pin, { signal: c.signal })
            .then((s) => {
                if (!c.signal.aborted) setStatus(s);
            })
            .catch((e: unknown) => {
                if (!c.signal.aborted) setError(errorLabel(e, locale));
            })
            .finally(() => {
                if (!c.signal.aborted) setLoading(false);
            });
        return () => c.abort();
    }, [base, pin, mode, reload, locale]);
    useEffect(() => {
        if (!status || !['queued', 'retry_waiting', 'removing'].includes(status.state) || busy) return;
        const c = new AbortController();
        const timer = window.setTimeout(() => {
            void json<DownloadStatus>(base + '/download-status' + pin, { signal: c.signal })
                .then((s) => {
                    if (!c.signal.aborted) setStatus(s);
                })
                .catch((e: unknown) => {
                    if (!c.signal.aborted) setError(errorLabel(e, locale));
                });
        }, 2000);
        return () => {
            c.abort();
            window.clearTimeout(timer);
        };
    }, [base, pin, status, busy, locale]);
    useEffect(() => {
        if (!available || mode === 'unsupported') return;
        const c = new AbortController();
        setChecking(true);
        setError('');
        setReady(false);
        setText(null);
        const load = async () => {
            if (mode === 'text') {
                const result = await json<{ text: string }>(base + '/preview-text' + pin, { signal: c.signal });
                if (!c.signal.aborted) {
                    setText(result.text);
                    setReady(true);
                }
            } else {
                const r = await fetch(base + (mode === 'document' ? '/download' : '/preview') + pin, {
                    method: 'HEAD',
                    credentials: 'same-origin',
                    signal: c.signal,
                    headers: { Accept: '*/*' },
                });
                const mime = r.headers.get('content-type')?.split(';')[0];
                const expected =
                    mode === 'document'
                        ? 'application/octet-stream'
                        : file.mime_type === 'application/mp4'
                          ? 'video/mp4'
                          : file.mime_type;
                if (!r.ok || mime !== expected || r.redirected) throw new Error('Preview unavailable');
                if (!c.signal.aborted) {
                    setMusicAware(mode === 'audio' && r.headers.get('X-Roxi-Music-Aware') === '1');
                    setReady(true);
                }
            }
        };
        void load()
            .catch(() => {
                if (!c.signal.aborted)
                    setError(
                        t(
                            'Preview unavailable. The format, size or verified source may not be supported.',
                            'پیش‌نمایش در دسترس نیست؛ ممکن است نوع، حجم یا منبع تأییدشده پشتیبانی نشود.',
                        ),
                    );
            })
            .finally(() => {
                if (!c.signal.aborted) setChecking(false);
            });
        return () => c.abort();
    }, [available, base, pin, mode, locale, reload, file.mime_type]);
    useEffect(() => {
        if (!musicAware || !ready || !available || mode !== 'audio' || !audio.current) return;
        return watchPlayback(audio.current, (sample, signal) => {
            const token = document.querySelector<HTMLMetaElement>('meta[name="csrf-token"]')?.content;
            if (!token) return Promise.resolve();
            return json<void>(base + '/playback-feedback' + pin, {
                method: 'POST',
                headers: { 'X-CSRF-TOKEN': token, 'Content-Type': 'application/json' },
                body: JSON.stringify(sample),
                signal,
            });
        });
    }, [musicAware, ready, available, mode, base, pin]);
    async function prepare() {
        if (locked.current || busy || loading || checking) return;
        locked.current = true;
        onBusy(true);
        setError('');
        try {
            const s = await mutate<DownloadStatus>(base + '/download-status' + pin, 'POST');
            if (mounted.current) setStatus(s);
        } catch (e: unknown) {
            if (mounted.current) setError(errorLabel(e, locale));
        } finally {
            locked.current = false;
            onBusy(false);
        }
    }
    const fail = () =>
        setError(
            t(
                'The browser could not decode this media. Download the file or retry when ready.',
                'مرورگر نتوانست رسانه را نمایش دهد. فایل را دانلود کنید یا دوباره تلاش کنید.',
            ),
        );
    const statusLabel = status
        ? {
              local: t('Local', 'محلی'),
              ready: t('Ready', 'آماده'),
              missing: t('Not cached', 'بدون کش'),
              queued: t('Queued', 'در صف'),
              retry_waiting: t('Waiting to retry', 'در انتظار تلاش'),
              paused: t('Paused', 'متوقف'),
              failed: t('Failed', 'ناموفق'),
              removing: t('Removing cache', 'در حال حذف کش'),
          }[status.state]
        : null;
    return (
        <div className="space-y-3">
            <p className="break-all font-medium">{file.name}</p>
            <p dir="ltr" className="text-xs text-muted-foreground">
                {file.mime_type} · {file.size_bytes} B
            </p>
            {mode === 'unsupported' && (
                <p className="text-sm">
                    {t(
                        'This format or size is not supported for preview. Download the original file.',
                        'پیش‌نمایش این نوع یا حجم فایل پشتیبانی نمی‌شود. فایل اصلی را دانلود کنید.',
                    )}
                </p>
            )}
            {error && (
                <p role="alert" className="text-sm text-danger-text">
                    {error}
                </p>
            )}
            {(loading || checking) && (
                <p role="status">{t('Checking verified source…', 'در حال بررسی منبع تأییدشده…')}</p>
            )}
            {statusLabel && (
                <p role="status" className="text-sm">
                    {statusLabel} ·{' '}
                    <span dir="ltr">
                        {status?.confirmed_bytes} / {status?.total_bytes} B
                    </span>
                </p>
            )}
            {!available && status && ['missing', 'failed'].includes(status.state) && (
                <button className={button} disabled={busy || loading || checking} onClick={() => void prepare()}>
                    {t('Prepare preview', 'آماده‌سازی پیش‌نمایش')}
                </button>
            )}
            {status?.state === 'paused' && (
                <p className="text-sm">
                    {t(
                        'Resume the cache from the file manager download controls.',
                        'کش را از کنترل‌های دانلود مدیریت فایل ادامه دهید.',
                    )}
                </p>
            )}
            {ready && available && (
                <div className="rounded-lg border border-border p-2 ">
                    {mode === 'image' && (
                        <img
                            src={base + '/preview' + pin}
                            alt={file.name}
                            className="mx-auto max-h-[60vh] max-w-full object-contain"
                            onError={fail}
                        />
                    )}
                    {mode === 'audio' && (
                        <audio
                            ref={audio}
                            controls
                            preload="metadata"
                            src={base + '/preview' + pin}
                            className="w-full"
                            onError={fail}
                        />
                    )}
                    {mode === 'video' && (
                        <video
                            controls
                            preload="metadata"
                            src={base + '/preview' + pin}
                            className="max-h-[60vh] w-full"
                            onError={fail}
                        />
                    )}
                    {mode === 'pdf' && (
                        <Suspense
                            fallback={<p role="status">{t('Loading PDF viewer…', 'در حال بارگذاری نمایشگر PDF…')}</p>}
                        >
                            <PdfPreview
                                key={base + ':' + reload}
                                url={base + '/preview' + pin}
                                size={file.size_bytes}
                                locale={locale}
                            />
                        </Suspense>
                    )}
                    {mode === 'document' && (
                        <Suspense
                            fallback={
                                <p role="status">{t('Loading document viewer…', 'در حال بارگذاری نمایشگر سند…')}</p>
                            }
                        >
                            <DocumentPreview
                                key={base + ':' + reload}
                                url={base + '/download' + pin}
                                size={file.size_bytes}
                                extension={file.extension ?? ''}
                                locale={locale}
                            />
                        </Suspense>
                    )}
                    {mode === 'text' && (
                        <pre
                            dir="auto"
                            className="max-h-[55vh] overflow-auto whitespace-pre-wrap wrap-anywhere text-sm"
                        >
                            {text}
                        </pre>
                    )}
                </div>
            )}
            <p className="text-xs text-muted-foreground">
                {t(
                    'Preview uses the verified local source or download cache. Preparing it may transfer the full file; closing the dialog does not cancel the cache job.',
                    'پیش‌نمایش از منبع محلی تأییدشده یا کش دانلود استفاده می‌کند؛ آماده‌سازی ممکن است کل فایل را دریافت کند و بستن پنجره کش را لغو نمی‌کند.',
                )}
            </p>
            <div className="flex flex-wrap gap-2">
                {mode !== 'unsupported' && (
                    <button
                        className={button}
                        disabled={busy || loading || checking}
                        onClick={() => setReload((n) => n + 1)}
                    >
                        {t('Retry / refresh', 'تلاش دوباره / تازه‌سازی')}
                    </button>
                )}
                <a className={button} href={base + '/download' + pin} download={file.name}>
                    {t('Download original', 'دانلود فایل اصلی')}
                </a>
                <button className={button} disabled={busy} onClick={onClose}>
                    {t('Close', 'بستن')}
                </button>
            </div>
        </div>
    );
}
