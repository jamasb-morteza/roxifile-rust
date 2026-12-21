import { buttonVariants } from '@/components/ui/button';
import { useEffect, useRef, useState } from 'react';
import { AnnotationMode, getDocument, PDFWorker, type PDFDocumentProxy, type RenderTask } from 'pdfjs-dist';
import workerUrl from 'pdfjs-dist/build/pdf.worker.min.mjs?url';
import { type Locale } from '../../lib/catalog-ui';

const button = buttonVariants({ variant: 'outline', size: 'sm' });

const MAX_BYTES = 32 * 1024 * 1024;
const MAX_PIXELS = 4_000_000;
const MAX_PAGES = 1000;
const TIMEOUT = 15_000;

async function verifiedBytes(url: string, expected: number, signal: AbortSignal) {
    if (!Number.isSafeInteger(expected) || expected < 5 || expected > MAX_BYTES) throw new Error('Size');
    const response = await fetch(url, { credentials: 'same-origin', redirect: 'error', signal });
    if (
        response.status !== 200 ||
        response.headers.get('content-type')?.split(';')[0] !== 'application/pdf' ||
        Number(response.headers.get('content-length')) !== expected ||
        !response.body
    )
        throw new Error('Source');
    const data = new Uint8Array(expected);
    const reader = response.body.getReader();
    let offset = 0;
    try {
        for (;;) {
            const { done, value } = await reader.read();
            if (done) break;
            if (offset + value.length > expected) throw new Error('Size');
            data.set(value, offset);
            offset += value.length;
        }
    } finally {
        await reader.cancel().catch(() => undefined);
        reader.releaseLock();
    }
    if (offset !== expected || new TextDecoder().decode(data.subarray(0, 5)) !== '%PDF-') throw new Error('PDF');
    return data;
}

export default function PdfPreview({
    url,
    bytes,
    size,
    locale,
}: {
    url?: string;
    bytes?: Uint8Array;
    size: string;
    locale: Locale;
}) {
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const canvas = useRef<HTMLCanvasElement>(null);
    const [doc, setDoc] = useState<PDFDocumentProxy | null>(null);
    const [page, setPage] = useState(1);
    const [zoom, setZoom] = useState(1);
    const [loading, setLoading] = useState(true);
    const [failed, setFailed] = useState(false);
    const stop = useRef<() => void>(() => undefined);

    useEffect(() => {
        const controller = new AbortController();
        let port: Worker | undefined;
        let worker: PDFWorker | undefined;
        let task: ReturnType<typeof getDocument> | undefined;
        let closed = false;
        const dispose = () => {
            if (closed) return;
            closed = true;
            controller.abort();
            if (task) void task.destroy().catch(() => undefined);
            worker?.destroy();
            port?.terminate();
        };
        stop.current = dispose;
        const timeout = window.setTimeout(() => {
            setFailed(true);
            setLoading(false);
            dispose();
        }, TIMEOUT);
        void (async () => {
            let data: Uint8Array;
            if (bytes) {
                if (
                    bytes.byteLength < 5 ||
                    bytes.byteLength > MAX_BYTES ||
                    new TextDecoder().decode(bytes.subarray(0, 5)) !== '%PDF-'
                ) {
                    throw new Error('PDF');
                }
                data = new Uint8Array(bytes.byteLength);
                data.set(bytes);
            } else if (url) {
                data = await verifiedBytes(url, Number(size), controller.signal);
            } else {
                throw new Error('Source');
            }
            if (closed) return;
            port = new Worker(workerUrl, { type: 'module' });
            worker = PDFWorker.create({ port });
            task = getDocument({
                data,
                worker,
                stopAtErrors: true,
                enableXfa: false,
                useWorkerFetch: false,
                useWasm: false,
                disableFontFace: true,
                useSystemFonts: false,
                maxImageSize: MAX_PIXELS,
                canvasMaxAreaInBytes: MAX_PIXELS * 4,
            });
            const loaded = await task.promise;
            if (closed) return;
            if (loaded.numPages < 1 || loaded.numPages > MAX_PAGES) throw new Error('Page limit');
            setDoc(loaded);
        })()
            .catch(() => {
                if (!closed) {
                    setFailed(true);
                    setLoading(false);
                    dispose();
                }
            })
            .finally(() => window.clearTimeout(timeout));
        return () => {
            window.clearTimeout(timeout);
            dispose();
        };
    }, [url, bytes, size]);

    useEffect(() => {
        if (!doc || !canvas.current || failed) return;
        const target = canvas.current;
        let cancelled = false;
        let render: RenderTask | undefined;
        let pdfPage: Awaited<ReturnType<PDFDocumentProxy['getPage']>> | undefined;
        setLoading(true);
        const timeout = window.setTimeout(() => {
            if (cancelled) return;
            render?.cancel();
            setFailed(true);
            setLoading(false);
            stop.current();
        }, TIMEOUT);
        void (async () => {
            pdfPage = await doc.getPage(page);
            if (cancelled) return;
            const original = pdfPage.getViewport({ scale: 1 });
            const scale = Math.min(
                zoom * 1.3,
                2400 / Math.max(original.width, original.height),
                Math.sqrt(MAX_PIXELS / (original.width * original.height)),
            );
            const viewport = pdfPage.getViewport({ scale });
            if (
                !Number.isFinite(scale) ||
                scale <= 0 ||
                !Number.isFinite(viewport.width) ||
                !Number.isFinite(viewport.height) ||
                viewport.width < 1 ||
                viewport.height < 1 ||
                Math.ceil(viewport.width) * Math.ceil(viewport.height) > MAX_PIXELS
            )
                throw new Error('Page bounds');
            target.width = Math.ceil(viewport.width);
            target.height = Math.ceil(viewport.height);
            render = pdfPage.render({ canvas: target, viewport, annotationMode: AnnotationMode.DISABLE });
            await render.promise;
            if (!cancelled) setLoading(false);
        })()
            .catch(() => {
                if (!cancelled) {
                    setFailed(true);
                    setLoading(false);
                    stop.current();
                }
            })
            .finally(() => {
                window.clearTimeout(timeout);
                pdfPage?.cleanup();
            });
        return () => {
            cancelled = true;
            window.clearTimeout(timeout);
            render?.cancel();
            target.width = 0;
            target.height = 0;
        };
    }, [doc, page, zoom, failed]);

    return (
        <section className="space-y-2">
            {failed && (
                <p role="alert">
                    {t(
                        'PDF cannot be displayed safely. Download the original.',
                        'نمایش امن PDF ممکن نیست. فایل اصلی را دانلود کنید.',
                    )}
                </p>
            )}
            {loading && !failed && <p role="status">{t('Rendering PDF…', 'در حال نمایش PDF…')}</p>}
            {doc && !failed && (
                <div className="flex flex-wrap items-center gap-2">
                    <button className={button} disabled={loading || page === 1} onClick={() => setPage((p) => p - 1)}>
                        {t('Previous page', 'صفحه قبل')}
                    </button>
                    <span dir="ltr" aria-live="polite">
                        {page} / {doc.numPages}
                    </span>
                    <button
                        className={button}
                        disabled={loading || page === doc.numPages}
                        onClick={() => setPage((p) => p + 1)}
                    >
                        {t('Next page', 'صفحه بعد')}
                    </button>
                    <button
                        className={button}
                        disabled={loading || zoom <= 0.5}
                        onClick={() => setZoom((z) => z - 0.25)}
                    >
                        {t('Zoom out', 'کوچک‌نمایی')}
                    </button>
                    <span dir="ltr">{Math.round(zoom * 100)}%</span>
                    <button className={button} disabled={loading || zoom >= 2} onClick={() => setZoom((z) => z + 0.25)}>
                        {t('Zoom in', 'بزرگ‌نمایی')}
                    </button>
                </div>
            )}
            <div className="max-h-[55vh] overflow-auto" hidden={failed || loading}>
                <canvas ref={canvas} aria-label={t('PDF page', 'صفحه PDF')} className="mx-auto bg-card" />
            </div>
        </section>
    );
}
