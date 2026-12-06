import { Head, Link } from '@inertiajs/react';
import { FolderClosed } from 'lucide-react';
import { buttonVariants } from '@/components/ui/button';
import AppearanceControls from '@/components/account/AppearanceControls';
import { useLocale } from '../lib/ui-preferences';

export default function Welcome() {
    const locale = useLocale();
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    return (
        <div
            className="flex min-h-dvh flex-col bg-background text-foreground"
            lang={locale}
            dir={locale === 'fa' ? 'rtl' : 'ltr'}
        >
            <Head title="RoxiFile" />
            <header className="flex flex-wrap items-center justify-between gap-2 border-b px-4 py-3 sm:px-6">
                <span className="flex items-center gap-2 font-semibold">
                    <FolderClosed className="size-5" aria-hidden="true" />
                    RoxiFile
                </span>
                <AppearanceControls />
            </header>
            <main className="mx-auto flex w-full max-w-lg flex-1 flex-col items-start justify-center gap-4 p-6">
                <h1 className="text-2xl font-semibold tracking-tight">
                    {t('Your files, in one place.', 'فایل‌های شما، در یک مکان.')}
                </h1>
                <p className="text-sm leading-relaxed text-muted-foreground">
                    {t(
                        'Organize files, search your library and manage transfers from a single workspace.',
                        'فایل‌ها را مرتب کنید، در کتابخانه جست‌وجو کنید و انتقال‌ها را از یک فضای کاری مدیریت کنید.',
                    )}
                </p>
                <div className="flex flex-wrap gap-2">
                    <Link href="/files" className={buttonVariants()}>
                        {t('Open files', 'باز کردن فایل‌ها')}
                    </Link>
                    <Link href="/login" className={buttonVariants({ variant: 'outline' })}>
                        {t('Sign in', 'ورود')}
                    </Link>
                    <Link href="/register" className={buttonVariants({ variant: 'ghost' })}>
                        {t('Create account', 'ایجاد حساب')}
                    </Link>
                </div>
            </main>
            <footer className="border-t px-4 py-3 text-xs text-muted-foreground">RoxiFile</footer>
        </div>
    );
}
