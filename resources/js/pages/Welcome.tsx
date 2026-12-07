import { Head, Link, usePage } from '@inertiajs/react';
import { ArrowUpRight, FolderOpen, Search, ArrowDownUp } from 'lucide-react';
import { buttonVariants } from '@/components/ui/button';
import PublicHeader from '@/components/account/PublicHeader';
import { useLocale } from '../lib/ui-preferences';

export default function Welcome() {
    const { profileName } = usePage<{ profileName?: string | null }>().props;
    const locale = useLocale();
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    return (
        <div
            className="welcome-page relative isolate flex min-h-dvh flex-col overflow-hidden bg-background text-foreground"
            lang={locale}
            dir={locale === 'fa' ? 'rtl' : 'ltr'}
        >
            <Head title="RoxiFile" />
            <div
                className="welcome-atmosphere pointer-events-none absolute inset-0 -z-10 overflow-hidden"
                aria-hidden="true"
            >
                <div className="welcome-orbit welcome-orbit-one" />
                <div className="welcome-orbit welcome-orbit-two" />
                <div className="welcome-grid absolute inset-0" />
            </div>
            <PublicHeader />
            <main className="page-gutter mx-auto flex w-full max-w-5xl flex-1 flex-col justify-center gap-8 py-10 sm:py-16">
                <div className="welcome-intro max-w-2xl space-y-5">
                    <div className="inline-flex items-center gap-2 rounded-full border border-border/80 bg-background/80 px-3 py-1 text-xs font-medium text-muted-foreground shadow-2xs">
                        <span className="size-1.5 rounded-full bg-emerald-500" aria-hidden="true" />
                        {t('Private cloud · Durable transfers', 'ابر شخصی · انتقال‌های پایدار')}
                    </div>
                    <h1 className="text-4xl font-semibold leading-[1.12] tracking-tight text-balance sm:text-5xl">
                        {t('Your files, in one place.', 'فایل‌های شما، در یک مکان.')}
                    </h1>
                    <p className="max-w-lg text-sm leading-7 text-pretty text-muted-foreground sm:text-base">
                        {t(
                            'Fast, sovereign file storage with structured folders, instant discovery, and resumable transfers.',
                            'فضای ذخیره‌سازی سریع و اختصاصی با پوشه‌بندی منظم، جست‌وجوی دقیق و انتقال‌های قابل ادامه.',
                        )}
                    </p>
                    {profileName ? (
                        <Link href="/files" className={buttonVariants({ className: 'h-10 px-5' })}>
                            {t('Open files', 'باز کردن فایل‌ها')}
                            <ArrowUpRight aria-hidden="true" className="rtl:-rotate-90" />
                        </Link>
                    ) : (
                        <div className="flex flex-wrap items-center gap-2">
                            <Link href="/login" className={buttonVariants({ className: 'h-10 px-5' })}>
                                {t('Sign in', 'ورود')}
                                <ArrowUpRight aria-hidden="true" className="rtl:-rotate-90" />
                            </Link>
                            <Link
                                href="/register"
                                className={buttonVariants({ variant: 'outline', className: 'h-10 px-4' })}
                            >
                                {t('Create account', 'ایجاد حساب')}
                            </Link>
                        </div>
                    )}
                </div>
                <div className="welcome-intro grid max-w-3xl gap-3 sm:grid-cols-3">
                    {(
                        [
                            [
                                FolderOpen,
                                t('Structured catalog', 'کاتالوگ منظم'),
                                t(
                                    'Folders, versions, favorites, and safe trash recovery.',
                                    'پوشه‌ها، نسخه‌ها، علاقه‌مندی‌ها و بازیابی امن.',
                                ),
                            ],
                            [
                                Search,
                                t('Precision discovery', 'جست‌وجوی دقیق'),
                                t(
                                    'Filter by name, metadata, size, and saved smart views.',
                                    'فیلتر بر اساس نام، فراداده، حجم و نماهای هوشمند.',
                                ),
                            ],
                            [
                                ArrowDownUp,
                                t('Resumable transfers', 'انتقال‌های پایدار'),
                                t(
                                    'Dual-stage verified uploads and cached downloads.',
                                    'بارگذاری تأییدشده دومرحله‌ای و دانلود کش‌شده.',
                                ),
                            ],
                        ] as const
                    ).map(([Icon, title, description]) => {
                        return (
                            <div
                                key={title}
                                className="space-y-1.5 rounded-xl border border-border/75 bg-card/80 p-4 shadow-2xs"
                            >
                                <span className="inline-flex size-8 items-center justify-center rounded-lg border border-border/70 bg-muted/50 text-foreground/85">
                                    <Icon className="size-4" aria-hidden="true" />
                                </span>
                                <p className="text-sm font-medium">{title}</p>
                                <p className="text-xs leading-relaxed text-muted-foreground">{description}</p>
                            </div>
                        );
                    })}
                </div>
            </main>
        </div>
    );
}
