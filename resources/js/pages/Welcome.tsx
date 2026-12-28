import { Head, Link, usePage } from '@inertiajs/react';
import { ArrowDownUp, ArrowUpRight, FolderOpen, Lock, LockOpen, Search, ShieldCheck, Sparkles } from 'lucide-react';
import { useState } from 'react';
import BrandMark from '@/components/account/BrandMark';
import PublicHeader from '@/components/account/PublicHeader';
import { Badge } from '@/components/ui/badge';
import { buttonVariants } from '@/components/ui/button';
import { IconBadge } from '@/components/ui/icon-badge';
import { Skeleton } from '@/components/ui/skeleton';
import { Switch } from '@/components/ui/switch';
import { InteractiveWorkspaceShowcase } from '@/components/welcome/InteractiveWorkspaceShowcase';
import { cn } from '@/lib/utils';
import { useLocale } from '../lib/ui-preferences';

export default function Welcome() {
    const { profileName } = usePage<{ profileName?: string | null }>().props;
    const locale = useLocale();
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);

    const [vaultLockedPreview, setVaultLockedPreview] = useState(true);
    const [activeFilterChip, setActiveFilterChip] = useState<'all' | 'audio' | 'media'>('all');

    return (
        <div
            className="welcome-page relative isolate flex min-h-dvh flex-col overflow-x-clip bg-background text-foreground"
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

            <main className="page-gutter mx-auto flex w-full max-w-6xl flex-1 flex-col gap-10 py-10 sm:gap-12 sm:py-14">
                {/* Hero Header */}
                <section className="welcome-intro grid items-center gap-8 lg:grid-cols-[1.05fr_0.95fr]">
                    <div className="space-y-5">
                        <div className="inline-flex items-center gap-2 rounded-full border border-primary/25 bg-card/90 px-3.5 py-1 text-xs font-medium text-foreground/90 shadow-2xs">
                            <span className="size-2 rounded-full bg-emerald-500" aria-hidden="true" />
                            {t('Private cloud · Telegram, S3 & Mesh', 'ابر شخصی · تلگرام، S3 و همگام‌سازی دستگاه‌ها')}
                        </div>
                        <h1 className="text-4xl font-semibold leading-[1.15] tracking-tight text-balance sm:text-5xl">
                            {t(
                                'Your personal cloud, built around privacy.',
                                'ابر شخصی شما، سریع، رمزنگاری‌شده و یکپارچه.',
                            )}
                        </h1>
                        <p className="max-w-xl text-sm leading-7 text-pretty text-muted-foreground sm:text-base">
                            {t(
                                'Organize files, stream music, and browse your gallery across Telegram private storage, S3 buckets, and paired devices — with optional end-to-end encrypted Private Vault.',
                                'فایل‌ها، موسیقی و گالری خود را روی تلگرام شخصی، فضای S3 و دستگاه‌های جفت‌شده مدیریت کنید؛ همراه با Vault خصوصی رمزنگاری‌شده سرتاسری (اختیاری) و تجربه کاربری یکدست.',
                            )}
                        </p>

                        <div className="flex flex-wrap items-center gap-2.5 pt-1">
                            {profileName ? (
                                <Link
                                    href="/files"
                                    className={buttonVariants({ className: 'h-10 rounded-xl px-5 shadow-xs' })}
                                >
                                    {t('Open workspace', 'ورود به فضای کاری')}
                                    <ArrowUpRight aria-hidden="true" className="rtl:-rotate-90" />
                                </Link>
                            ) : (
                                <>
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
                                            className: 'h-10 rounded-xl bg-card/80 px-4',
                                        })}
                                    >
                                        {t('Create account', 'ایجاد حساب')}
                                    </Link>
                                </>
                            )}
                            <a
                                href="#interactive-preview"
                                className={buttonVariants({
                                    variant: 'ghost',
                                    className: 'h-10 rounded-xl px-3.5 text-muted-foreground hover:text-foreground',
                                })}
                            >
                                <Sparkles className="size-4 text-primary" aria-hidden="true" />
                                {t('Try interactive preview', 'پیش‌نمایش تعاملی')}
                            </a>
                            <Link
                                href="/privacy"
                                className={buttonVariants({
                                    variant: 'ghost',
                                    className: 'h-10 rounded-xl px-3.5 text-muted-foreground hover:text-foreground',
                                })}
                            >
                                <ShieldCheck
                                    className="size-4 text-emerald-600 dark:text-emerald-400"
                                    aria-hidden="true"
                                />
                                {t('Security & privacy', 'امنیت و حریم خصوصی')}
                            </Link>
                        </div>
                    </div>

                    {/* Hero Architectural Card: Brand Identity + Live Skeleton Status */}
                    <div className="relative rounded-3xl border border-border/80 bg-card/85 p-5 shadow-xl backdrop-blur-md">
                        <div className="flex items-center justify-between gap-3 border-b border-border/60 pb-4">
                            <div className="flex items-center gap-3">
                                <BrandMark className="size-11 shrink-0 drop-shadow-sm" />
                                <div>
                                    <p className="text-sm font-semibold">RoxiFile Workspace</p>
                                    <p className="text-xs text-muted-foreground">
                                        {t('Encrypted multi-target storage OS', 'سیستم مدیریت فایل ابری چندمسیره')}
                                    </p>
                                </div>
                            </div>
                            <Badge
                                variant="outline"
                                className="border-emerald-500/30 bg-emerald-500/10 text-emerald-700 dark:text-emerald-300"
                            >
                                <ShieldCheck className="me-1 size-3.5" aria-hidden="true" />
                                E2EE Ready
                            </Badge>
                        </div>

                        <div className="mt-4 grid grid-cols-3 gap-2.5">
                            {[
                                [t('Files', 'فایل‌ها'), 'w-14', 'bg-amber-500/80'],
                                [t('Music', 'موزیک'), 'w-12', 'bg-indigo-500/80'],
                                [t('Gallery', 'گالری'), 'w-16', 'bg-emerald-500/80'],
                            ].map(([label, widthCls, barColor]) => (
                                <div
                                    key={label}
                                    className="space-y-2 rounded-2xl border border-border/65 bg-background/75 p-3"
                                >
                                    <div className="flex items-center justify-between">
                                        <span className="text-xs font-medium">{label}</span>
                                        <span className={cn('size-2 rounded-full', barColor)} aria-hidden="true" />
                                    </div>
                                    <Skeleton className={cn('h-2.5 rounded-full', widthCls)} />
                                    <Skeleton className="h-2 w-full rounded-full opacity-60" />
                                </div>
                            ))}
                        </div>

                        <div className="mt-3 space-y-2 rounded-2xl border border-border/65 bg-muted/30 p-3.5">
                            <div className="flex items-center justify-between text-xs">
                                <span className="font-medium text-muted-foreground">
                                    {t('Active storage topology', 'مسیر ذخیره‌سازی همگام')}
                                </span>
                                <span className="font-mono text-[11px] text-primary">MTProto · S3 · Mesh</span>
                            </div>
                            <div className="flex items-center gap-2">
                                <Skeleton className="h-2.5 flex-1 rounded-full" />
                                <Skeleton className="h-2.5 w-16 rounded-full opacity-80" />
                            </div>
                        </div>
                    </div>
                </section>

                {/* Interactive Skeleton Product Preview */}
                <section id="interactive-preview" className="welcome-intro space-y-3">
                    <div className="flex flex-wrap items-end justify-between gap-2">
                        <div>
                            <h2 className="text-lg font-semibold tracking-tight sm:text-xl">
                                {t(
                                    'Explore the interface in live skeleton mode',
                                    'محیط کار را به‌صورت تعاملی امتحان کنید',
                                )}
                            </h2>
                            <p className="text-xs text-muted-foreground sm:text-sm">
                                {t(
                                    'Clean wireframe representations of Files, Music, Gallery, and Mesh — switch views and interact directly.',
                                    'تصویرسازی تعاملی و اسکلتون از بخش‌های فایل‌ها، موزیک، گالری و شبکه — روی تب‌ها و دکمه‌ها کلیک کنید.',
                                )}
                            </p>
                        </div>
                    </div>
                    <InteractiveWorkspaceShowcase />
                </section>

                {/* Interactive Bento Highlights */}
                <section className="welcome-intro grid gap-3.5 sm:grid-cols-2 lg:grid-cols-4">
                    {/* Interactive Vault Toggle Card */}
                    <div className="flex flex-col justify-between gap-3 rounded-2xl border border-border/80 bg-card/85 p-4 shadow-xs transition-all hover:border-primary/35">
                        <div className="flex items-start justify-between gap-2">
                            <IconBadge icon={vaultLockedPreview ? Lock : LockOpen} tone="emerald" size="md" />
                            <Switch
                                checked={vaultLockedPreview}
                                onCheckedChange={setVaultLockedPreview}
                                aria-label={t('Toggle vault encryption preview', 'تغییر وضعیت پیش‌نمایش رمزنگاری')}
                            />
                        </div>
                        <div className="space-y-1">
                            <p className="text-sm font-semibold">{t('Zero-knowledge vault', 'گاوصندوق رمزنگاری‌شده')}</p>
                            <p className="text-xs leading-relaxed text-muted-foreground">
                                {vaultLockedPreview
                                    ? t(
                                          'Chunks locked client-side before upload.',
                                          'تکه‌ها پیش از ارسال در مرورگر رمزنگاری می‌شوند.',
                                      )
                                    : t('Preview toggled: plain metadata view.', 'پیش‌نمایش بدون قفل (حالت نمایشی).')}
                            </p>
                        </div>
                        <div className="flex gap-1.5 rounded-xl border border-border/60 bg-background/75 p-2">
                            {[1, 2, 3, 4].map((chunk) => (
                                <span
                                    key={chunk}
                                    className={cn(
                                        'h-2 flex-1 rounded-full transition-colors duration-300',
                                        vaultLockedPreview ? 'bg-emerald-500/80' : 'bg-muted-foreground/25',
                                    )}
                                />
                            ))}
                        </div>
                    </div>

                    {/* Structured Catalog */}
                    <div className="flex flex-col justify-between gap-3 rounded-2xl border border-border/80 bg-card/85 p-4 shadow-xs transition-all hover:border-primary/35">
                        <IconBadge icon={FolderOpen} tone="amber" size="md" />
                        <div className="space-y-1">
                            <p className="text-sm font-semibold">{t('Structured catalog', 'کاتالوگ منظم')}</p>
                            <p className="text-xs leading-relaxed text-muted-foreground">
                                {t(
                                    'Folders, file versions, favorites, and instant trash recovery.',
                                    'پوشه‌بندی دقیق، نسخه‌های فایل، علاقه‌مندی‌ها و سطل زباله امن.',
                                )}
                            </p>
                        </div>
                        <div className="space-y-1.5 rounded-xl border border-border/60 bg-background/75 p-2">
                            <Skeleton className="h-2 w-24 rounded-full" />
                            <Skeleton className="h-2 w-16 rounded-full opacity-70" />
                        </div>
                    </div>

                    {/* Interactive Quick Search Chips Card */}
                    <div className="flex flex-col justify-between gap-3 rounded-2xl border border-border/80 bg-card/85 p-4 shadow-xs transition-all hover:border-primary/35">
                        <IconBadge icon={Search} tone="indigo" size="md" />
                        <div className="space-y-1">
                            <p className="text-sm font-semibold">{t('Instant discovery', 'جست‌وجوی فوری')}</p>
                            <p className="text-xs leading-relaxed text-muted-foreground">
                                {t(
                                    'Jump anywhere with Ctrl+K or narrow down with clean filter chips.',
                                    'دسترسی سریع با Ctrl+K و فیلترهای ساده بدون پیچیدگی.',
                                )}
                            </p>
                        </div>
                        <div className="flex flex-wrap gap-1.5">
                            {(
                                [
                                    ['all', t('All', 'همه')],
                                    ['audio', t('Audio', 'صوت')],
                                    ['media', t('Media', 'رسانه')],
                                ] as const
                            ).map(([id, label]) => (
                                <button
                                    key={id}
                                    type="button"
                                    onClick={() => setActiveFilterChip(id)}
                                    className={cn(
                                        'cursor-pointer rounded-lg border px-2 py-0.5 text-[11px] font-medium transition-colors',
                                        activeFilterChip === id
                                            ? 'border-primary bg-primary text-primary-foreground'
                                            : 'border-border/70 bg-background/80 text-muted-foreground hover:text-foreground',
                                    )}
                                >
                                    {label}
                                </button>
                            ))}
                        </div>
                    </div>

                    {/* Resumable Transfers */}
                    <div className="flex flex-col justify-between gap-3 rounded-2xl border border-border/80 bg-card/85 p-4 shadow-xs transition-all hover:border-primary/35">
                        <IconBadge icon={ArrowDownUp} tone="sky" size="md" />
                        <div className="space-y-1">
                            <p className="text-sm font-semibold">{t('Resumable transfers', 'انتقال پایدار')}</p>
                            <p className="text-xs leading-relaxed text-muted-foreground">
                                {t(
                                    'Staged uploads with automatic recovery across network drops.',
                                    'آپلود و دانلود مرحله‌به‌مرحله با ادامه خودکار پس از قطع ارتباط.',
                                )}
                            </p>
                        </div>
                        <div className="space-y-1.5 rounded-xl border border-border/60 bg-background/75 p-2">
                            <div className="flex justify-between text-[10px] text-muted-foreground">
                                <span>Stage 2/2</span>
                                <span className="tabular-nums text-emerald-600 dark:text-emerald-400">100%</span>
                            </div>
                            <div className="h-1.5 w-full overflow-hidden rounded-full bg-muted">
                                <div className="h-full w-full rounded-full bg-sky-500/85" />
                            </div>
                        </div>
                    </div>
                </section>
            </main>
        </div>
    );
}
