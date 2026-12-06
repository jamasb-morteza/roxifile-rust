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
            <p role="alert">
                {t(
                    'This document could not be displayed safely. Download the original.',
                    'نمایش امن این سند ممکن نیست. فایل اصلی را دانلود کنید.',
                )}
            </p>
        );
    if (text === null) return <p role="status">{t('Reading document…', 'در حال خواندن سند…')}</p>;
    return (
        <>
            <p className="text-xs text-muted-foreground">
                {t(
                    'Text only — formatting, images, links and macros are not loaded. Sheets/slides use package part order; formulas are not calculated and repeated cells are not expanded.',
                    'فقط متن — قالب‌بندی، تصاویر، پیوندها و ماکروها بارگذاری نمی‌شوند. ترتیب بخش‌های بسته نمایش داده می‌شود؛ فرمول‌ها محاسبه و سلول‌های تکراری گسترش داده نمی‌شوند.',
                )}
            </p>
            <pre dir="auto" className="max-h-[55vh] overflow-auto whitespace-pre-wrap wrap-anywhere text-sm">
                {text}
            </pre>
        </>
    );
}
