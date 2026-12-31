import { Head, Link, usePage } from '@inertiajs/react';
import {
    ArrowDownUp,
    ArrowUpRight,
    Cloud,
    Download,
    FolderOpen,
    HardDrive,
    Image as ImageIcon,
    Lock,
    LockOpen,
    LogIn,
    Music,
    Search,
    Send,
    ShieldCheck,
    Smartphone,
    Sparkles,
} from 'lucide-react';
import { useState } from 'react';
import BrandMark from '@/components/account/BrandMark';
import PublicHeader from '@/components/account/PublicHeader';
import { Badge } from '@/components/ui/badge';
import { buttonVariants } from '@/components/ui/button';
import { IconBadge } from '@/components/ui/icon-badge';
import { Switch } from '@/components/ui/switch';
import {
    SketchArrow,
    SketchDivider,
    SketchFrame,
    SketchLoop,
    SketchSparkle,
    SketchTape,
    SketchUnderline,
} from '@/components/welcome/HandDrawn';
import { InteractiveWorkspaceShowcase } from '@/components/welcome/InteractiveWorkspaceShowcase';
import { cn } from '@/lib/utils';
import { useLocale } from '../lib/ui-preferences';

export default function Welcome() {
    const { profileName } = usePage<{ profileName?: string | null }>().props;
    const locale = useLocale();
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);

    const [vaultLockedPreview, setVaultLockedPreview] = useState(true);
    const [activeFilterChip, setActiveFilterChip] = useState<'all' | 'audio' | 'media'>('all');

    const deskPillars = [
        {
            icon: FolderOpen,
            tone: 'amber' as const,
            title: t('Files', 'فایل‌ها'),
            note: t('Even “final_really_final.pdf”', 'حتی فایل‌های «نهاییِ نهایی!»'),
        },
        {
            icon: ImageIcon,
            tone: 'emerald' as const,
            title: t('Gallery', 'گالری'),
            note: t('Trip shots, minus pocket pics', 'عکسای سفر، نه عکسای تصادفی جیب'),
        },
        {
            icon: Music,
            tone: 'indigo' as const,
            title: t('Music', 'موسیقی'),
            note: t('From Telegram chats to night mixes', 'از کانال تلگرام تا پلی‌لیست شب'),
        },
    ];

    const drives = [
        {
            id: 'telegram',
            icon: Send,
            tone: 'sky' as const,
            title: t('Telegram Drives', 'تلگرام شخصی و کانال'),
            tag: t('MTProto', 'MTProto'),
            desc: t(
                'Private channels and your own account, with proxy routes and safe streaming.',
                'کانال خصوصی و اکانت شخصی خودت؛ با مدیریت پروکسی و پخش امن.',
            ),
            cardClass: 'sketch-card',
        },
        {
            id: 's3',
            icon: Cloud,
            tone: 'emerald' as const,
            title: t('S3 / R2 / MinIO', 'فضای ابری S3'),
            tag: t('Bring your bucket', 'باکت خودت'),
            desc: t(
                'Plug in your own object storage for heavy archives and long-term peace of mind.',
                'فضای اختصاصی خودت رو وصل کن برای آرشیوهای سنگین و خیالِ راحت.',
            ),
            cardClass: 'sketch-card-alt',
        },
        {
            id: 'mesh',
            icon: Smartphone,
            tone: 'indigo' as const,
            title: t('Mesh P2P Devices', 'شبکه دستگاه‌ها (Mesh)'),
            tag: t('Direct transfer', 'انتقال مستقیم'),
            desc: t(
                'Move files straight between server, laptop, and phone — encrypted and middleman-free.',
                'جابه‌جایی مستقیم بین سرور، لپ‌تاپ و گوشی؛ رمزنگاری‌شده و بی‌واسطه.',
            ),
            cardClass: 'sketch-card',
        },
        {
            id: 'offline',
            icon: HardDrive,
            tone: 'amber' as const,
            title: t('Local & Offline', 'آفلاین و دستگاه خودت'),
            tag: t('No-Wi-Fi ready', 'بدون نیاز به نت'),
            desc: t(
                'Keep favorite tracks and must-have files cached locally for when the Wi-Fi sulks.',
                'آهنگ‌ها و فایل‌های مهمت رو محلی نگه دار؛ حتی وقتی اینترنت قهر کرده!',
            ),
            cardClass: 'sketch-card-alt',
        },
    ];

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

            <main className="page-gutter mx-auto flex w-full max-w-6xl flex-1 flex-col gap-10 py-8 sm:gap-12 sm:py-12">
                {/* Hero Header */}
                <section className="welcome-intro grid items-center gap-8 lg:grid-cols-[1.08fr_0.92fr] lg:gap-10">
                    <div className="space-y-5">
                        <div className="sketch-sticker inline-flex -rotate-1 items-center gap-2 bg-card/95 px-3.5 py-1.5 text-xs font-medium text-foreground/90 transition-transform hover:rotate-0">
                            <SketchSparkle className="size-3.5 shrink-0 text-amber-500" />
                            <span>
                                {t(
                                    'Bye-bye “New Folder (12)” and 10 lost tabs!',
                                    'خداحافظ پوشه‌ی «جدید (۱۲)» و ده‌تا تبِ گم‌شده!',
                                )}
                            </span>
                        </div>

                        <h1 className="text-3xl font-bold leading-[1.7] text-balance sm:text-5xl sm:leading-[1.68] ltr:leading-[1.22] ltr:tracking-tight">
                            <span className="relative inline-block pb-1">
                                {t('Tame your files,', 'فایل‌هاتو جمع‌وجور کن،')}
                                <SketchUnderline className="text-amber-500/80 dark:text-amber-400/75" />
                            </span>
                            <br />
                            <span>{t('tidy your gallery,', 'گالریت رو سر‌وسامون بده،')}</span>
                            <br />
                            <span>{t('vibe to your music — ', 'با موسیقی کیف کن — ')}</span>
                            <span className="relative ms-1 inline-block px-3 py-0.5 text-primary">
                                {t('all in one!', 'همه یکجا!')}
                                <SketchLoop className="text-primary/85" />
                            </span>
                        </h1>

                        <p className="max-w-xl text-sm leading-7 text-pretty text-muted-foreground sm:text-base sm:leading-8">
                            {t(
                                'No more hunting for a photo in Telegram, a PDF in S3, a track on your home box, and still forgetting where you dropped it. RoxiFile gathers all your drives — personal Telegram, S3 buckets, paired Mesh devices, and an optional E2EE Vault — onto one cheerful, drama-free desk.',
                                'دیگه برای یه عکس نرو تلگرام، برای یه PDF نگرد تو S3، برای یه آهنگ نرو سراغ هارد خونه و آخرشم یادت بره کجا گذاشتیش! روکسی‌فایل همه‌ی درایوهات — از تلگرام شخصی و فضای ابری S3 گرفته تا دستگاه‌های جفت‌شده (Mesh) و گاوصندوق رمزنگاری‌شده — رو توی یه میز کار خوش‌اخلاق و مرتب جمع کرده.',
                            )}
                        </p>

                        {/* Prominent Login CTA */}
                        <div className="flex flex-wrap items-center gap-3 pt-1">
                            {profileName ? (
                                <Link
                                    href="/files"
                                    className={buttonVariants({
                                        className: 'sketch-btn-primary h-12 gap-2 px-6 text-base font-bold',
                                    })}
                                >
                                    <span>{t('Jump into workspace!', 'بزن بریم تو فضای کاری!')}</span>
                                    <ArrowUpRight className="size-4.5 rtl:-rotate-90" aria-hidden="true" />
                                </Link>
                            ) : (
                                <>
                                    <Link
                                        href="/login"
                                        className={buttonVariants({
                                            className:
                                                'sketch-btn-primary sketch-login-pulse h-12 gap-2 px-6 text-base font-bold',
                                        })}
                                    >
                                        <LogIn className="size-4.5 rtl:rotate-180" aria-hidden="true" />
                                        <span>{t('Sign in to RoxiFile', 'ورود به روکسی‌فایل')}</span>
                                    </Link>
                                    <div
                                        className="hidden items-center gap-1.5 text-primary sm:inline-flex"
                                        aria-hidden="true"
                                    >
                                        <SketchArrow className="h-7 w-12" />
                                        <span className="rotate-2 text-xs font-bold">
                                            {t('Your seat is warm!', 'میزت آماده‌ست!')}
                                        </span>
                                    </div>
                                    <Link
                                        href="/register"
                                        className={buttonVariants({
                                            variant: 'outline',
                                            className: 'sketch-btn-outline h-12 bg-card/90 px-5 text-sm font-semibold',
                                        })}
                                    >
                                        {t('Create free account', 'ساخت حساب جدید')}
                                    </Link>
                                </>
                            )}
                        </div>

                        <div className="flex flex-wrap items-center gap-x-4 gap-y-2 pt-0.5 text-xs font-medium text-muted-foreground">
                            <a
                                href="#interactive-preview"
                                className="inline-flex items-center gap-1.5 rounded-md py-1 transition-colors hover:text-foreground"
                            >
                                <Sparkles className="size-3.5 text-primary" aria-hidden="true" />
                                {t('Peek inside first', 'یه سرک به داخل بکش')}
                            </a>
                            <Link
                                href="/privacy"
                                className="inline-flex items-center gap-1.5 rounded-md py-1 transition-colors hover:text-foreground"
                            >
                                <ShieldCheck
                                    className="size-3.5 text-emerald-600 dark:text-emerald-400"
                                    aria-hidden="true"
                                />
                                {t('Privacy & security', 'امنیت و حریم خصوصی')}
                            </Link>
                            <Link
                                href="/app"
                                className="inline-flex items-center gap-1.5 rounded-md py-1 transition-colors hover:text-foreground"
                            >
                                <Download className="size-3.5 text-sky-600 dark:text-sky-400" aria-hidden="true" />
                                {t('Get the app', 'دانلود اپلیکیشن')}
                            </Link>
                        </div>
                    </div>

                    {/* Hand-Drawn Desk Board */}
                    <div className="sketch-panel relative bg-card/92 p-5 backdrop-blur-md sm:p-6">
                        <SketchTape className="-rotate-2" />
                        <SketchFrame className="text-foreground/30" />
                        <SketchSparkle className="absolute end-4 top-3 size-4 text-primary/60" />

                        <div className="relative flex flex-wrap items-center justify-between gap-3 border-b border-dashed border-border/80 pb-4">
                            <div className="flex items-center gap-3">
                                <BrandMark className="size-11 shrink-0 drop-shadow-sm" />
                                <div>
                                    <p className="text-sm font-bold">{t('The Everything Desk', 'میز کار همه‌فن‌حریف')}</p>
                                    <p className="text-xs text-muted-foreground">
                                        {t('One calm home for chaotic drives', 'یه خونه‌ی مرتب برای درایوهای شلوغ')}
                                    </p>
                                </div>
                            </div>
                            <Badge
                                variant="outline"
                                className="sketch-pill rotate-1 border-emerald-500/40 bg-emerald-500/10 text-emerald-700 dark:text-emerald-300"
                            >
                                <ShieldCheck className="me-1 size-3.5" aria-hidden="true" />
                                {t('E2EE Ready', 'رمزنگاری آماده')}
                            </Badge>
                        </div>

                        <div className="relative mt-4 grid grid-cols-1 gap-2.5 sm:grid-cols-3">
                            {deskPillars.map((pillar, idx) => (
                                <div
                                    key={pillar.title}
                                    className={cn(
                                        'flex flex-col gap-2 bg-background/85 p-3',
                                        idx % 2 === 0 ? 'sketch-card' : 'sketch-card-alt',
                                    )}
                                >
                                    <div className="flex items-center justify-between gap-2">
                                        <span className="text-xs font-bold">{pillar.title}</span>
                                        <IconBadge icon={pillar.icon} tone={pillar.tone} size="sm" />
                                    </div>
                                    <p className="text-[11px] leading-5 text-muted-foreground">{pillar.note}</p>
                                </div>
                            ))}
                        </div>

                        <div className="relative mt-4 space-y-2.5 rounded-2xl border-[1.5px] border-dashed border-border/80 bg-muted/30 p-3.5">
                            <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
                                <span className="font-semibold text-foreground/85">
                                    {t('Drives hanging out together', 'درایوهایی که اینجا دور هم جمعن')}
                                </span>
                                <span className="font-mono text-[11px] text-primary">4×</span>
                            </div>
                            <div className="flex flex-wrap gap-1.5">
                                {[
                                    [t('Telegram', 'تلگرام'), 'text-sky-700 dark:text-sky-300'],
                                    [t('S3 Buckets', 'ابری S3'), 'text-emerald-700 dark:text-emerald-300'],
                                    [t('Mesh P2P', 'شبکه Mesh'), 'text-indigo-700 dark:text-indigo-300'],
                                    [t('Offline', 'آفلاین محلی'), 'text-amber-700 dark:text-amber-300'],
                                ].map(([label, cls]) => (
                                    <span
                                        key={label}
                                        className={cn(
                                            'sketch-pill bg-background/90 px-2.5 py-0.5 text-[11px] font-semibold',
                                            cls,
                                        )}
                                    >
                                        {label}
                                    </span>
                                ))}
                            </div>
                            <p className="text-[11px] text-muted-foreground">
                                {t(
                                    'Optional encryption · Zero snooping · Always within reach',
                                    'رمزنگاری اختیاری · بدون فضولی · همیشه دم دست',
                                )}
                            </p>
                        </div>
                    </div>
                </section>

                <SketchDivider />

                {/* Playful 4-Pillar Bento Highlights */}
                <section className="welcome-intro space-y-4">
                    <div className="flex flex-wrap items-end justify-between gap-2">
                        <div>
                            <h2 className="text-xl font-bold sm:text-2xl">
                                {t('Three daily joys & one serious lock', 'سه تا کار روزمره، به علاوه‌ی یه قفلِ جدی!')}
                            </h2>
                            <p className="text-xs text-muted-foreground sm:text-sm">
                                {t(
                                    'Because managing your stuff shouldn’t feel like filing taxes.',
                                    'چون مدیریت فایل‌ها قرار نیست مثل پر کردن فرم اداری حوصله‌سربر باشه.',
                                )}
                            </p>
                        </div>
                    </div>

                    <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
                        {/* Files */}
                        <div className="sketch-card flex flex-col justify-between gap-3 bg-card/90 p-4">
                            <IconBadge icon={FolderOpen} tone="amber" size="md" />
                            <div className="space-y-1">
                                <p className="text-sm font-bold">{t('Tidy files', 'کاتالوگ باحال')}</p>
                                <p className="text-xs leading-6 text-muted-foreground">
                                    {t(
                                        'Folders, versions, tags, and a forgiving trash bin — panic sold separately.',
                                        'پوشه‌بندی دقیق، نسخه‌های فایل، تگ و سطل زباله‌ی بخشنده — اشتباهی پاک کردی؟ قلبت نریزه!',
                                    )}
                                </p>
                            </div>
                            <div className="sketch-pill flex items-center justify-between bg-background/80 px-2.5 py-1.5 text-[11px] text-muted-foreground">
                                <span>{t('Version history', 'تاریخچه نسخه‌ها')}</span>
                                <span className="font-mono font-semibold text-amber-600 dark:text-amber-400">v3</span>
                            </div>
                        </div>

                        {/* Gallery */}
                        <div className="sketch-card-alt flex flex-col justify-between gap-3 bg-card/90 p-4">
                            <IconBadge icon={ImageIcon} tone="emerald" size="md" />
                            <div className="space-y-1">
                                <p className="text-sm font-bold">{t('Sorted gallery', 'گالریِ مرتب')}</p>
                                <p className="text-xs leading-6 text-muted-foreground">
                                    {t(
                                        'Photos and videos grouped by date and album, safely far from spreadsheets.',
                                        'عکس و ویدیو به ترتیب تاریخ و آلبوم؛ با فاصله‌ی امن از فایل‌های حسابداری و پی‌دی‌اف‌ها!',
                                    )}
                                </p>
                            </div>
                            <div className="flex gap-1.5" aria-hidden="true">
                                <span className="h-2 flex-1 rounded-full bg-emerald-500/45" />
                                <span className="h-2 flex-1 rounded-full bg-teal-500/40" />
                                <span className="h-2 flex-1 rounded-full bg-sky-500/35" />
                            </div>
                        </div>

                        {/* Music + Interactive Chips */}
                        <div className="sketch-card flex flex-col justify-between gap-3 bg-card/90 p-4">
                            <IconBadge icon={Music} tone="indigo" size="md" />
                            <div className="space-y-1">
                                <p className="text-sm font-bold">{t('Non-stop music', 'موزیکِ بی‌وقفه')}</p>
                                <p className="text-xs leading-6 text-muted-foreground">
                                    {t(
                                        'Gather scattered tracks with playlists, EQ, and instant search chips.',
                                        'آهنگ‌های پخش‌وپلات رو بیار یه جا؛ با پلی‌لیست، اکولایزر و فیلتر سریع (Ctrl+K).',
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
                                            'cursor-pointer rounded-lg border-[1.5px] px-2 py-0.5 text-[11px] font-semibold transition-colors',
                                            activeFilterChip === id
                                                ? 'border-primary bg-primary text-primary-foreground'
                                                : 'border-border/80 bg-background/85 text-muted-foreground hover:text-foreground',
                                        )}
                                    >
                                        <Search className="me-1 inline size-2.5" aria-hidden="true" />
                                        {label}
                                    </button>
                                ))}
                            </div>
                        </div>

                        {/* Interactive Vault Toggle */}
                        <div className="sketch-card-alt flex flex-col justify-between gap-3 bg-card/90 p-4">
                            <div className="flex items-start justify-between gap-2">
                                <IconBadge icon={vaultLockedPreview ? Lock : LockOpen} tone="sky" size="md" />
                                <Switch
                                    checked={vaultLockedPreview}
                                    onCheckedChange={setVaultLockedPreview}
                                    aria-label={t('Toggle vault encryption preview', 'تغییر وضعیت پیش‌نمایش رمزنگاری')}
                                />
                            </div>
                            <div className="space-y-1">
                                <p className="text-sm font-bold">{t('No-peeking vault', 'گاوصندوقِ واقعی')}</p>
                                <p className="text-xs leading-6 text-muted-foreground">
                                    {vaultLockedPreview
                                        ? t(
                                              'Chunks lock on your device first. Even we can’t peek inside!',
                                              'تکه‌ها قبل از خروج از دستگاه قفل می‌شن. حتی خود ما هم سر در نمی‌آریم!',
                                          )
                                        : t(
                                              'Demo switch flipped: unlocked preview.',
                                              'حالت نمایشی باز شد (فقط پیش‌نمایش).',
                                          )}
                                </p>
                            </div>
                            <div className="flex gap-1.5 rounded-xl border border-dashed border-border/80 bg-background/80 p-2">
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
                    </div>
                </section>

                {/* Hand-Drawn Multi-Drive Hub */}
                <section className="sketch-panel welcome-intro relative bg-card/75 p-5 backdrop-blur-sm sm:p-6">
                    <SketchTape className="rotate-1" />
                    <SketchFrame className="text-foreground/22" />

                    <div className="relative space-y-5">
                        <div className="flex flex-wrap items-end justify-between gap-3">
                            <div className="space-y-1">
                                <h2 className="text-xl font-bold sm:text-2xl">
                                    {t(
                                        'Wherever your drives live, they hang out here.',
                                        'درایوهات هر جا هستن، اینجا کنار همن!',
                                    )}
                                </h2>
                                <p className="text-xs text-muted-foreground sm:text-sm">
                                    {t(
                                        'Mix and match storage backends without juggling five apps or five moods.',
                                        'درایوهای مختلف رو با هم ترکیب کن؛ بدون نصب پنج تا اپ و کلی اعصاب‌خردی.',
                                    )}
                                </p>
                            </div>
                            <div className="sketch-pill flex items-center gap-2 bg-background/90 px-3 py-1.5 text-[11px] font-medium text-muted-foreground">
                                <ArrowDownUp className="size-3.5 text-sky-600 dark:text-sky-400" aria-hidden="true" />
                                <span>{t('Resumable transfers', 'انتقال پایدار با ادامه خودکار')}</span>
                                <span className="font-mono font-bold text-emerald-600 dark:text-emerald-400">100%</span>
                            </div>
                        </div>

                        <div className="grid gap-3.5 sm:grid-cols-2 lg:grid-cols-4">
                            {drives.map((drive) => (
                                <div
                                    key={drive.id}
                                    className={cn(
                                        'flex flex-col justify-between gap-2.5 bg-background/90 p-4',
                                        drive.cardClass,
                                    )}
                                >
                                    <div className="flex items-center justify-between gap-2">
                                        <IconBadge icon={drive.icon} tone={drive.tone} size="md" />
                                        <span className="sketch-pill bg-muted/60 px-2 py-0.5 text-[10px] font-semibold text-foreground/80">
                                            {drive.tag}
                                        </span>
                                    </div>
                                    <div className="space-y-1">
                                        <p className="text-sm font-bold">{drive.title}</p>
                                        <p className="text-xs leading-6 text-muted-foreground">{drive.desc}</p>
                                    </div>
                                </div>
                            ))}
                        </div>
                    </div>
                </section>

                <SketchDivider />

                {/* Interactive Skeleton Product Preview */}
                <section id="interactive-preview" className="welcome-intro space-y-3">
                    <div className="flex flex-wrap items-end justify-between gap-2">
                        <div>
                            <h2 className="text-xl font-bold sm:text-2xl">
                                {t('Peek inside before you sign in!', 'قبل از ورود، یه سرک به داخل بکش!')}
                            </h2>
                            <p className="text-xs text-muted-foreground sm:text-sm">
                                {t(
                                    'Click around, switch tabs, spin a track, simulate uploads — nothing breaks, we promise.',
                                    'کلیک کن، تب‌ها رو عوض کن، موزیک بزن و آپلود امن رو تست کن — قول می‌دیم چیزی خراب نمی‌شه!',
                                )}
                            </p>
                        </div>
                    </div>
                    <div className="sketch-panel relative p-1 sm:p-1.5">
                        <SketchFrame className="text-foreground/22" />
                        <div className="relative">
                            <InteractiveWorkspaceShowcase />
                        </div>
                    </div>
                </section>

                {/* Prominent Closing Login CTA Banner */}
                <section className="sketch-panel welcome-intro relative bg-gradient-to-br from-primary/[0.08] via-card/95 to-emerald-500/[0.08] p-6 text-center backdrop-blur-sm sm:p-9">
                    <SketchTape className="-rotate-1" />
                    <SketchFrame className="text-primary/40" />
                    <SketchSparkle className="absolute start-5 top-5 size-5 text-amber-500/80" />
                    <SketchSparkle className="absolute bottom-5 end-5 size-5 text-primary/70" />

                    <div className="relative mx-auto max-w-2xl space-y-4">
                        <h2 className="text-2xl font-bold text-balance sm:text-3xl">
                            {t(
                                'Tired of playing hide-and-seek with your own files?',
                                'حوصله‌ی قایم‌موشک‌بازی با فایل‌هاتو نداری؟',
                            )}
                        </h2>
                        <p className="text-sm leading-7 text-muted-foreground sm:text-base">
                            {t(
                                'Sign in once — your files, gallery, music, and every connected drive stay tidy, encrypted when you want, and right where you left them.',
                                'یه بار وارد شو؛ از این به بعد فایل‌ها، گالری، موزیک و همه‌ی درایوهات همیشه مرتب، در صورت نیاز رمزنگاری‌شده و دقیقاً همون‌جایی هستن که یادت هست.',
                            )}
                        </p>
                        <div className="flex flex-wrap items-center justify-center gap-3 pt-1">
                            {profileName ? (
                                <Link
                                    href="/files"
                                    className={buttonVariants({
                                        className: 'sketch-btn-primary h-12 gap-2 px-7 text-base font-bold',
                                    })}
                                >
                                    <span>{t('Open workspace', 'ورود به فضای کاری')}</span>
                                    <ArrowUpRight className="size-4.5 rtl:-rotate-90" aria-hidden="true" />
                                </Link>
                            ) : (
                                <>
                                    <Link
                                        href="/login"
                                        className={buttonVariants({
                                            className: 'sketch-btn-primary h-12 gap-2 px-7 text-base font-bold',
                                        })}
                                    >
                                        <LogIn className="size-4.5 rtl:rotate-180" aria-hidden="true" />
                                        <span>{t('Sign in now', 'همین الان وارد شو')}</span>
                                    </Link>
                                    <Link
                                        href="/register"
                                        className={buttonVariants({
                                            variant: 'outline',
                                            className: 'sketch-btn-outline h-12 bg-card px-6 text-sm font-semibold',
                                        })}
                                    >
                                        {t('Create free account', 'ساخت حساب رایگان')}
                                    </Link>
                                </>
                            )}
                            <Link
                                href="/app"
                                className={buttonVariants({
                                    variant: 'ghost',
                                    className: 'h-12 gap-1.5 px-4 text-sm text-muted-foreground hover:text-foreground',
                                })}
                            >
                                <Download className="size-4" aria-hidden="true" />
                                {t('Download app', 'دانلود نسخه موبایل')}
                            </Link>
                        </div>
                    </div>
                </section>
            </main>

            <footer className="page-gutter border-t border-dashed border-border/70 py-6">
                <div className="mx-auto flex max-w-6xl flex-wrap items-center justify-between gap-3 text-xs text-muted-foreground">
                    <div className="flex items-center gap-2">
                        <BrandMark className="size-5 shrink-0" />
                        <span>
                            {t(
                                'Built for folks with too many drives and zero patience for clutter.',
                                'ساخته شده برای آدم‌هایی که درایو زیاد دارن و حوصلهٔ شلوغی ندارن.',
                            )}
                        </span>
                    </div>
                    <div className="flex items-center gap-4">
                        <Link href="/app" className="hover:text-foreground">
                            {t('App', 'اپلیکیشن')}
                        </Link>
                        <Link href="/privacy" className="hover:text-foreground">
                            {t('Privacy', 'حریم خصوصی')}
                        </Link>
                        {!profileName && (
                            <Link href="/login" className="font-semibold text-primary hover:underline">
                                {t('Sign in', 'ورود')}
                            </Link>
                        )}
                    </div>
                </div>
            </footer>
        </div>
    );
}
