import { Spinner } from '@/components/ui/spinner';
import { useEffect, useState } from 'react';
import { documentText } from '../../lib/document-preview';
import type { Locale } from '../../lib/catalog-ui';

export default function DocumentPreview({
    url,
    size,
    extension,
    locale,
}: {
    url: string;
    size: string;
    extension: string;
    locale: Locale;
}) {
    const [text, setText] = useState<string | null>(null);
    const [failed, setFailed] = useState(false);
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    useEffect(() => {
        const controller = new AbortController();
        const timeout = window.setTimeout(() => {
            setFailed(true);
            controller.abort();
        }, 15000);
        void documentText(url, Number(size), extension, controller.signal)
            .then((result) => {
                if (!controller.signal.aborted) setText(result);
            })
            .catch(() => {
                if (!controller.signal.aborted) setFailed(true);
            })
            .finally(() => window.clearTimeout(timeout));
        return () => {
            controller.abort();
            window.clearTimeout(timeout);
        };
    }, [url, size, extension]);
    if (failed)
        return (
            <p
                role="alert"
                className="rounded-lg border border-destructive/35 bg-destructive/10 px-3 py-2 text-sm text-danger-text"
            >
                {t(
                    'This document could not be displayed safely. Download the original.',
                    'نمایش امن این سند ممکن نیست. فایل اصلی را دانلود کنید.',
                )}
            </p>
        );
    if (text === null)
        return (
            <p
                role="status"
                className="flex items-center gap-2 rounded-lg border border-border/60 bg-muted/25 px-3 py-2 text-xs text-muted-foreground"
            >
                <Spinner className="size-3.5 shrink-0" aria-hidden="true" />
                <span>{t('Reading document…', 'در حال خواندن سند…')}</span>
            </p>
        );
    return (
        <div className="space-y-2.5">
            <p className="rounded-lg border border-border/60 bg-muted/30 px-3 py-2 text-xs leading-relaxed text-muted-foreground">
                {t(
                    'Text only — formatting, images, links and macros are not loaded. Sheets/slides use package part order; formulas are not calculated and repeated cells are not expanded.',
                    'فقط متن — قالب‌بندی، تصاویر، پیوندها و ماکروها بارگذاری نمی‌شوند. ترتیب بخش‌های بسته نمایش داده می‌شود؛ فرمول‌ها محاسبه و سلول‌های تکراری گسترش داده نمی‌شوند.',
                )}
            </p>
            <pre
                dir="auto"
                className="max-h-[55vh] overflow-auto whitespace-pre-wrap wrap-anywhere rounded-xl border border-border/75 bg-muted/20 p-3 font-mono text-xs leading-relaxed"
            >
                {text}
            </pre>
        </div>
    );
}
