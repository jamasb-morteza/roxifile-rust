import { Head, Link } from '@inertiajs/react';
import { buttonVariants } from '@/components/ui/button';
import AppearanceControls from '@/components/account/AppearanceControls';
import { useLocale } from '../lib/ui-preferences';

interface Props {
    error: { status: number; message: string };
}
export default function Error({ error }: Props) {
    const locale = useLocale();
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const heading =
        error.status === 404
            ? t('Page not found', 'صفحه پیدا نشد')
            : error.status === 403
              ? t('Access denied', 'دسترسی مجاز نیست')
              : error.status === 419
                ? t('Session expired', 'نشست منقضی شده')
                : error.status === 429
                  ? t('Too many requests', 'تعداد درخواست‌ها بیش از حد مجاز است')
                  : t('Something went wrong', 'خطایی رخ داد');
    return (
        <div
            className="flex min-h-dvh flex-col bg-background text-foreground"
            lang={locale}
            dir={locale === 'fa' ? 'rtl' : 'ltr'}
        >
            <Head title={heading} />
            <header className="flex flex-wrap items-center justify-between gap-2 border-b px-4 py-3">
                <span className="font-semibold">RoxiFile</span>
                <AppearanceControls />
            </header>
            <main className="mx-auto flex w-full max-w-lg flex-1 flex-col items-start justify-center gap-3 p-6">
                <bdi className="text-sm font-medium text-muted-foreground">{error.status}</bdi>
                <h1 className="text-xl font-semibold">{heading}</h1>
                {error.message && (
                    <p className="max-w-full wrap-anywhere text-sm text-muted-foreground" dir="auto">
                        {error.message}
                    </p>
                )}
                <div className="mt-2 flex flex-wrap gap-2">
                    <Link href="/" className={buttonVariants()}>
                        {t('Home', 'صفحه اصلی')}
                    </Link>
                    <Link href="/files" className={buttonVariants({ variant: 'outline' })}>
                        {t('Open files', 'باز کردن فایل‌ها')}
                    </Link>
                </div>
            </main>
        </div>
    );
}
