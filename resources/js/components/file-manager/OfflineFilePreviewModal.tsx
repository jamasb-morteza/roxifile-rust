import { Download, FileWarning, ShieldCheck } from 'lucide-react';
import { lazy, Suspense, useEffect, useRef, useState } from 'react';
import { Button } from '@/components/ui/button';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import { Progress } from '@/components/ui/progress';
import { Spinner } from '@/components/ui/spinner';
import type { Locale } from '@/lib/catalog-ui';
import { formatOfflineError, readVerifiedOfflineFile, type OfflinePreviewKind } from '@/lib/offline-files';
import type { OfflineCatalogRecord } from '@/lib/offline-storage-arch';

const PdfPreview = lazy(() => import('./PdfPreview'));

function safeDownloadFilename(name: string, version: number): string {
    const cleaned = Array.from(name, (c) => (c === '/' || c === '\\' || c.charCodeAt(0) < 32 ? '_' : c)).join('');
    return `offline-v${version}-${cleaned}`;
}

export function OfflineFilePreviewModal({
    open,
    onOpenChange,
    owner,
    record,
    locale,
}: {
    open: boolean;
    onOpenChange: (open: boolean) => void;
    owner: string;
    record: OfflineCatalogRecord | null;
    locale: Locale;
}) {
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const [loading, setLoading] = useState(false);
    const [progressBytes, setProgressBytes] = useState(0);
    const [error, setError] = useState('');
    const [previewUrl, setPreviewUrl] = useState<string | null>(null);
    const [previewKind, setPreviewKind] = useState<OfflinePreviewKind>('unsupported');
    const [pdfBytes, setPdfBytes] = useState<Uint8Array | null>(null);
    const [textContent, setTextContent] = useState<string | null>(null);
    const downloadBlobRef = useRef<Blob | null>(null);

    useEffect(() => {
        if (!open || !record) {
            setPreviewUrl(null);
            setPdfBytes(null);
            setTextContent(null);
            setError('');
            setLoading(false);
            downloadBlobRef.current = null;
            return;
        }
        const controller = new AbortController();
        let activeObjectUrl: string | null = null;
        setLoading(true);
        setProgressBytes(0);
        setError('');
        setPreviewUrl(null);
        setPdfBytes(null);
        setTextContent(null);
        downloadBlobRef.current = null;

        void readVerifiedOfflineFile(owner, record, controller.signal, (bytes) => {
            if (!controller.signal.aborted) setProgressBytes(bytes);
        })
            .then(({ bytes, previewBlob, downloadBlob, previewKind: kind }) => {
                if (controller.signal.aborted) return;
                downloadBlobRef.current = downloadBlob;
                setPreviewKind(kind);
                if (kind === 'pdf') {
                    setPdfBytes(bytes);
                } else if (kind === 'text') {
                    setTextContent(new TextDecoder('utf-8', { fatal: false }).decode(bytes));
                } else if (kind === 'image' || kind === 'audio' || kind === 'video') {
                    activeObjectUrl = URL.createObjectURL(previewBlob);
                    setPreviewUrl(activeObjectUrl);
                }
            })
            .catch((err: unknown) => {
                if (!controller.signal.aborted) {
                    setError(formatOfflineError(err, locale));
                }
            })
            .finally(() => {
                if (!controller.signal.aborted) setLoading(false);
            });

        return () => {
            controller.abort();
            if (activeObjectUrl) URL.revokeObjectURL(activeObjectUrl);
        };
    }, [open, owner, record, locale]);

    function handleExport() {
        if (!record || !downloadBlobRef.current) return;
        const url = URL.createObjectURL(downloadBlobRef.current);
        const anchor = document.createElement('a');
        anchor.href = url;
        anchor.download = safeDownloadFilename(record.name, record.version);
        anchor.click();
        setTimeout(() => URL.revokeObjectURL(url), 30_000);
    }

    const percent = record && record.size > 0 ? Math.min(100, Math.round((progressBytes / record.size) * 100)) : 0;

    return (
        <Dialog open={open} onOpenChange={onOpenChange}>
            <DialogContent
                data-offline-preview-dialog
                dir={locale === 'fa' ? 'rtl' : 'ltr'}
                lang={locale}
                className="max-h-[90dvh] grid-cols-[minmax(0,1fr)] overflow-y-auto p-4 sm:max-w-3xl sm:p-6"
            >
                <DialogHeader className="pe-6 text-start">
                    <DialogTitle className="break-all text-base">
                        {record?.name ?? t('Offline preview', 'پیش‌نمایش آفلاین')}
                    </DialogTitle>
                    <DialogDescription className="inline-flex items-center gap-1.5 text-xs">
                        <ShieldCheck
                            className="size-3.5 shrink-0 text-emerald-600 dark:text-emerald-400"
                            aria-hidden="true"
                        />
                        {t(
                            'Opening directly from your verified copy on this device.',
                            'باز کردن مستقیم از نسخه تأییدشدهٔ روی این دستگاه.',
                        )}
                    </DialogDescription>
                </DialogHeader>

                {loading && (
                    <div className="space-y-3 rounded-xl border border-border/75 bg-muted/20 p-5 text-xs">
                        <div className="flex items-center gap-2 text-muted-foreground">
                            <Spinner className="size-4 text-primary" aria-hidden="true" />
                            <span>
                                {t('Checking file integrity…', 'در حال بررسی سلامت فایل…')} ({percent}%)
                            </span>
                        </div>
                        <Progress value={percent} max={100} />
                    </div>
                )}

                {!loading && error && (
                    <div
                        role="alert"
                        className="flex items-start gap-2.5 rounded-xl border border-destructive/40 bg-destructive/10 p-4 text-xs text-danger-text"
                    >
                        <FileWarning className="mt-0.5 size-4 shrink-0" aria-hidden="true" />
                        <p>{error}</p>
                    </div>
                )}

                {!loading && !error && record && (
                    <div className="min-w-0">
                        {previewKind === 'image' && previewUrl && (
                            <div className="flex justify-center overflow-hidden rounded-xl border border-border/75 bg-muted/25 p-2">
                                <img
                                    src={previewUrl}
                                    alt={record.name}
                                    className="max-h-[60dvh] w-auto max-w-full rounded-lg object-contain"
                                />
                            </div>
                        )}
                        {previewKind === 'audio' && previewUrl && (
                            <div className="rounded-xl border border-border/75 bg-muted/20 p-4">
                                <audio controls src={previewUrl} className="w-full" />
                            </div>
                        )}
                        {previewKind === 'video' && previewUrl && (
                            <div className="overflow-hidden rounded-xl border border-border/75 bg-black">
                                <video controls src={previewUrl} className="max-h-[60dvh] w-full" />
                            </div>
                        )}
                        {previewKind === 'pdf' && pdfBytes && (
                            <Suspense
                                fallback={
                                    <div className="flex items-center justify-center gap-2 p-6 text-xs text-muted-foreground">
                                        <Spinner className="size-4 text-primary" aria-hidden="true" />
                                        {t('Loading PDF viewer…', 'در حال باز کردن PDF…')}
                                    </div>
                                }
                            >
                                <PdfPreview bytes={pdfBytes} size={String(record.size)} locale={locale} />
                            </Suspense>
                        )}
                        {previewKind === 'text' && textContent !== null && (
                            <pre className="max-h-[60dvh] overflow-auto rounded-xl border border-border/75 bg-muted/20 p-4 font-mono text-xs leading-relaxed whitespace-pre-wrap wrap-anywhere text-foreground">
                                {textContent}
                            </pre>
                        )}
                        {previewKind === 'unsupported' && (
                            <div className="rounded-xl border border-border/75 bg-muted/20 p-5 text-center text-xs text-muted-foreground">
                                {t(
                                    'This file type cannot be previewed inline, but your verified offline copy is ready to save.',
                                    'این نوع فایل پیش‌نمایش داخلی ندارد، اما نسخه تأییدشدهٔ آن برای ذخیره در سیستم آماده است.',
                                )}
                            </div>
                        )}
                    </div>
                )}

                <DialogFooter className="flex-row flex-wrap items-center justify-between gap-2 border-t border-border/60 pt-3">
                    <Button
                        type="button"
                        variant="outline"
                        size="sm"
                        disabled={loading || !downloadBlobRef.current}
                        onClick={handleExport}
                    >
                        <Download className="size-3.5" aria-hidden="true" />
                        {t('Save copy', 'ذخیره در سیستم')}
                    </Button>
                    <Button type="button" size="sm" onClick={() => onOpenChange(false)}>
                        {t('Close', 'بستن')}
                    </Button>
                </DialogFooter>
            </DialogContent>
        </Dialog>
    );
}
