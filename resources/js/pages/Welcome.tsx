import { Head, Link, usePage } from '@inertiajs/react';
import { ArrowUpRight, FolderOpen, Search, ArrowDownUp } from 'lucide-react';
import { buttonVariants } from '@/components/ui/button';
import { IconBadge, type IconTone } from '@/components/ui/icon-badge';
import PublicHeader from '@/components/account/PublicHeader';
import { useLocale } from '../lib/ui-preferences';

export default function Welcome() {
    const { profileName } = usePage<{ profileName?: string | null }>().props;
    const locale = useLocale();
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const highlights: ReadonlyArray<readonly [typeof FolderOpen, IconTone, string, string]> = [
        [
            FolderOpen,
            'amber',
            t('Structured catalog', 'کاتالوگ منظم و روشن'),
            t(
                'Folders, versions, favorites, and safe trash recovery.',
                'پوشه‌بندی ساده، نسخه‌های فایل، علاقه‌مندی‌ها و بازیابی امن.',
            ),
        ],
        [
            Search,
            'indigo',
            t('Precision discovery', 'جست‌وجوی سریع و دقیق'),
            t(
                'Filter by name, metadata, size, and saved smart views.',
                'پیدا کردن آسان فایل‌ها با برچسب، تاریخ، حجم و پوشه‌های هوشمند.',
            ),
        ],
        [
            ArrowDownUp,
            'emerald',
            t('Resumable transfers', 'انتقال‌های مطمئن و قابل ادامه'),
            t(
                'Dual-stage verified uploads and cached downloads.',
                'آپلودهای تأییدشده مرحله‌به‌مرحله با قابلیت توقف و ادامه.',
            ),
        ],
    ];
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
                    <div className="inline-flex items-center gap-2 rounded-full border border-primary/25 bg-card/90 px-3.5 py-1 text-xs font-medium text-foreground/85 shadow-2xs">
                        <span className="size-2 rounded-full bg-emerald-500" aria-hidden="true" />
                        {t('Private cloud · Effortless file management', 'ابر شخصی · مدیریت ساده و امن فایل‌ها')}
                    </div>
                    <h1 className="text-4xl font-semibold leading-[1.15] tracking-tight text-balance sm:text-5xl">
                        {t('Your files, in one place.', 'فایل‌های شما، در یک مکان.')}
                    </h1>
                    <p className="max-w-lg text-sm leading-7 text-pretty text-muted-foreground sm:text-base">
                        {t(
                            'Your personal cloud for files, music, and photos — organized, encrypted, and easy to use anywhere.',
                            'فضای ابری شخصی شما برای فایل‌ها، موسیقی و گالری؛ مرتب، ایمن و همیشه در دسترس با تجربه‌ای ساده و دلپذیر.',
                        )}
                    </p>
                    {profileName ? (
                        <Link href="/files" className={buttonVariants({ className: 'h-10 rounded-xl px-5 shadow-xs' })}>
                            {t('Open files', 'باز کردن فایل‌ها')}
                            <ArrowUpRight aria-hidden="true" className="rtl:-rotate-90" />
                        </Link>
                    ) : (
                        <div className="flex flex-wrap items-center gap-2.5">
                            <Link
                                href="/login"
                                className={buttonVariants({ className: 'h-10 rounded-xl px-5 shadow-xs' })}
                            >
                                {t('Sign in', 'ورود')}
                                <ArrowUpRight aria-hidden="true" className="rtl:-rotate-90" />
                            </Link>
                            <Link
                                href="/register"
                                className={buttonVariants({
                                    variant: 'outline',
                                    className: 'h-10 rounded-xl px-4 bg-card/80',
                                })}
                            >
                                {t('Create account', 'ایجاد حساب')}
                            </Link>
                        </div>
                    )}
                </div>
                <div className="welcome-intro grid max-w-3xl gap-3.5 sm:grid-cols-3">
                    {highlights.map(([Icon, tone, title, description]) => (
                        <div
                            key={title}
                            className="space-y-2.5 rounded-2xl border border-border/80 bg-card/85 p-4 shadow-xs transition-all hover:border-primary/35 hover:shadow-sm"
                        >
                            <IconBadge icon={Icon} tone={tone} size="md" />
                            <p className="text-sm font-semibold">{title}</p>
                            <p className="text-xs leading-relaxed text-muted-foreground">{description}</p>
                        </div>
                    ))}
                </div>
            </main>
        </div>
    );
}
