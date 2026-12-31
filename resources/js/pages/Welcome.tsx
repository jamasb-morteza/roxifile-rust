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
import { Switch } from '@/components/ui/switch';
import {
    PencilArrow,
    PencilCheck,
    PencilDivider,
    PencilFrame,
    PencilLoop,
    PencilNote,
    PencilPlane,
    PencilStar,
    PencilStrike,
    PencilUnderline,
    SketchTape,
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
            title: t('Files', 'فایل‌ها'),
            note: t('Even “final_really_final.pdf”', 'حتی فایل‌های «نهاییِ نهایی!»'),
            accent: 'text-[var(--pencil-yellow)]',
        },
        {
            icon: ImageIcon,
            title: t('Gallery', 'گالری'),
            note: t('Trip shots, minus pocket pics', 'عکسای سفر، نه عکسای تصادفی جیب'),
            accent: 'text-[var(--pencil-green)]',
        },
        {
            icon: Music,
            title: t('Music', 'موسیقی'),
            note: t('From Telegram chats to night mixes', 'از کانال تلگرام تا پلی‌لیست شب'),
            accent: 'text-[var(--pencil-blue)]',
        },
    ];

    const drives = [
        {
            id: 'telegram',
            icon: Send,
            title: t('Telegram Drives', 'تلگرام شخصی و کانال'),
            tag: 'MTProto',
            desc: t(
                'Private channels and your own account, with proxy routes and safe streaming.',
                'کانال خصوصی و اکانت شخصی خودت؛ با مدیریت پروکسی و پخش امن.',
            ),
            cardClass: 'pencil-card',
            iconAccent: 'text-[var(--pencil-blue)]',
        },
        {
            id: 's3',
            icon: Cloud,
            title: t('S3 / R2 / MinIO', 'فضای ابری S3'),
            tag: t('Bring your bucket', 'باکت خودت'),
            desc: t(
                'Plug in your own object storage for heavy archives and long-term peace of mind.',
                'فضای اختصاصی خودت رو وصل کن برای آرشیوهای سنگین و خیالِ راحت.',
            ),
            cardClass: 'pencil-card-alt',
            iconAccent: 'text-[var(--sketch-ink)]',
        },
        {
            id: 'mesh',
            icon: Smartphone,
            title: t('Mesh P2P Devices', 'شبکه دستگاه‌ها (Mesh)'),
            tag: t('Direct transfer', 'انتقال مستقیم'),
            desc: t(
                'Move files straight between server, laptop, and phone — encrypted and middleman-free.',
                'جابه‌جایی مستقیم بین سرور، لپ‌تاپ و گوشی؛ رمزنگاری‌شده و بی‌واسطه.',
            ),
            cardClass: 'pencil-card',
            iconAccent: 'text-[var(--sketch-ink)]',
        },
        {
            id: 'offline',
            icon: HardDrive,
            title: t('Local & Offline', 'آفلاین و دستگاه خودت'),
            tag: t('No-Wi-Fi ready', 'بدون نیاز به نت'),
            desc: t(
                'Keep favorite tracks and must-have files cached locally for when the Wi-Fi sulks.',
                'آهنگ‌ها و فایل‌های مهمت رو محلی نگه دار؛ حتی وقتی اینترنت قهر کرده!',
            ),
            cardClass: 'pencil-card-alt',
            iconAccent: 'text-[var(--pencil-yellow)]',
        },
    ];

    return (
        <div
            className="welcome-page relative isolate flex min-h-dvh flex-col overflow-x-clip"
            lang={locale}
            dir={locale === 'fa' ? 'rtl' : 'ltr'}
        >
            <Head title="RoxiFile" />
            <PublicHeader sketch />

            <main className="page-gutter mx-auto flex w-full max-w-6xl flex-1 flex-col gap-10 py-8 sm:gap-12 sm:py-12">
                {/* Hero Header */}
                <section className="welcome-intro grid items-center gap-9 lg:grid-cols-[1.08fr_0.92fr] lg:gap-10">
                    <div className="space-y-5">
                        <div className="pencil-sticker inline-flex -rotate-1 items-center gap-2 px-3.5 py-1.5 text-xs font-medium transition-transform hover:rotate-0">
                            <PencilStar className="size-3.5 shrink-0 text-[var(--pencil-yellow)]" />
                            <span>
                                {t('Bye-bye ', 'خداحافظ ')}
                                <span className="relative inline-block px-0.5 text-[var(--sketch-muted)]">
                                    {t('“New Folder (12)”', 'پوشه‌ی «جدید (۱۲)»')}
                                    <PencilStrike className="text-[var(--pencil-red)]" />
                                </span>
                                {t(' and 10 lost tabs!', ' و ده‌تا تبِ گم‌شده!')}
                            </span>
                        </div>

                        <h1 className="text-3xl font-bold leading-[1.7] text-balance text-[var(--sketch-ink)] sm:text-5xl sm:leading-[1.68] ltr:leading-[1.22] ltr:tracking-tight">
                            <span className="relative inline-block pb-1">
                                {t('Tame your files,', 'فایل‌هاتو جمع‌وجور کن،')}
                                <PencilUnderline className="text-[var(--pencil-yellow)]" />
                            </span>
                            <br />
                            <span>{t('tidy your gallery,', 'گالریت رو سر‌وسامون بده،')}</span>
                            <br />
                            <span>{t('vibe to your music — ', 'با موسیقی کیف کن — ')}</span>
                            <span className="relative ms-1 inline-block px-3 py-0.5 text-[var(--pencil-red)]">
                                {t('all in one!', 'همه یکجا!')}
                                <PencilLoop className="text-[var(--pencil-red)]" />
                            </span>
                        </h1>

                        <p className="max-w-xl text-sm leading-7 text-pretty text-[var(--sketch-muted)] sm:text-base sm:leading-8">
                            {t(
                                'No more hunting for a photo in Telegram, a PDF in S3, a track on your home box, and still forgetting where you dropped it. RoxiFile gathers all your drives — personal Telegram, S3 buckets, paired Mesh devices, and an optional E2EE Vault — onto one cheerful, drama-free desk.',
                                'دیگه برای یه عکس نرو تلگرام، برای یه PDF نگرد تو S3، برای یه آهنگ نرو سراغ هارد خونه و آخرشم یادت بره کجا گذاشتیش! روکسی‌فایل همه‌ی درایوهات — از تلگرام شخصی و فضای ابری S3 گرفته تا دستگاه‌های جفت‌شده (Mesh) و گاوصندوق رمزنگاری‌شده — رو توی یه میز کار خوش‌اخلاق و مرتب جمع کرده.',
                            )}
                        </p>

                        {/* Prominent Colored-Pencil Login CTA */}
                        <div className="flex flex-wrap items-center gap-3 pt-1">
                            {profileName ? (
                                <Link
                                    href="/files"
                                    className="pencil-btn-login inline-flex h-12 items-center justify-center gap-2 px-6 text-base font-bold"
                                >
                                    <span>{t('Jump into workspace!', 'بزن بریم تو فضای کاری!')}</span>
                                    <ArrowUpRight className="size-4.5 rtl:-rotate-90" aria-hidden="true" />
                                </Link>
                            ) : (
                                <>
                                    <Link
                                        href="/login"
                                        className="pencil-btn-login sketch-login-pulse inline-flex h-12 items-center justify-center gap-2 px-6 text-base font-bold"
                                    >
                                        <LogIn className="size-4.5 rtl:rotate-180" aria-hidden="true" />
                                        <span>{t('Sign in to RoxiFile', 'ورود به روکسی‌فایل')}</span>
                                    </Link>
                                    <div
                                        className="hidden items-center gap-1.5 text-[var(--pencil-blue)] sm:inline-flex"
                                        aria-hidden="true"
                                    >
                                        <PencilArrow className="h-8 w-13" />
                                        <span className="rotate-2 text-xs font-bold">
                                            {t('Your seat is warm!', 'میزت آماده‌ست!')}
                                        </span>
                                    </div>
                                    <Link
                                        href="/register"
                                        className="pencil-btn-outline inline-flex h-12 items-center justify-center px-5 text-sm font-semibold"
                                    >
                                        {t('Create free account', 'ساخت حساب جدید')}
                                    </Link>
                                </>
                            )}
                        </div>

                        <div className="flex flex-wrap items-center gap-x-5 gap-y-2 pt-0.5 text-xs font-medium text-[var(--sketch-muted)]">
                            <a
                                href="#interactive-preview"
                                className="inline-flex items-center gap-1.5 rounded-md py-1 transition-colors hover:text-[var(--sketch-ink)]"
                            >
                                <Sparkles className="size-3.5 text-[var(--sketch-ink)]" aria-hidden="true" />
                                {t('Peek inside first', 'یه سرک به داخل بکش')}
                            </a>
                            <Link
                                href="/privacy"
                                className="inline-flex items-center gap-1.5 rounded-md py-1 transition-colors hover:text-[var(--sketch-ink)]"
                            >
                                <ShieldCheck className="size-3.5 text-[var(--pencil-green)]" aria-hidden="true" />
                                {t('Privacy & security', 'امنیت و حریم خصوصی')}
                            </Link>
                            <Link
                                href="/app"
                                className="inline-flex items-center gap-1.5 rounded-md py-1 transition-colors hover:text-[var(--sketch-ink)]"
                            >
                                <Download className="size-3.5 text-[var(--sketch-ink)]" aria-hidden="true" />
                                {t('Get the app', 'دانلود اپلیکیشن')}
                            </Link>
                        </div>
                    </div>

                    {/* Graphite Sketchbook Desk Board */}
                    <div className="pencil-box p-5 sm:p-6">
                        <SketchTape className="-rotate-2" />
                        <PencilFrame variant="a" dashedAccent />
                        <PencilPlane className="absolute -bottom-3 end-3 size-7 -rotate-12 text-[var(--pencil-blue)] opacity-80" />
                        <PencilNote className="absolute -top-3 start-4 size-6 rotate-12 text-[var(--sketch-ink)] opacity-65" />

                        <div className="relative flex flex-wrap items-center justify-between gap-3 border-b-[1.5px] border-dashed border-[var(--sketch-ink)]/35 pb-4">
                            <div className="flex items-center gap-3">
                                <BrandMark className="size-11 shrink-0 rounded-xl border-[1.5px] border-[var(--sketch-ink)]/70 p-0.5" />
                                <div>
                                    <p className="text-sm font-bold text-[var(--sketch-ink)]">
                                        {t('The Everything Desk', 'میز کار همه‌فن‌حریف')}
                                    </p>
                                    <p className="text-xs text-[var(--sketch-muted)]">
                                        {t('One calm home for chaotic drives', 'یه خونه‌ی مرتب برای درایوهای شلوغ')}
                                    </p>
                                </div>
                            </div>
                            <span className="pencil-pill inline-flex rotate-1 items-center gap-1 border-[var(--pencil-green)] px-2.5 py-0.5 text-[11px] font-semibold text-[var(--pencil-green)]">
                                <PencilCheck className="size-3.5" />
                                {t('E2EE Ready', 'رمزنگاری آماده')}
                            </span>
                        </div>

                        <div className="relative mt-4 grid grid-cols-1 gap-3 sm:grid-cols-3">
                            {deskPillars.map((pillar, idx) => {
                                const Icon = pillar.icon;
                                return (
                                    <div
                                        key={pillar.title}
                                        className={cn(
                                            'flex flex-col gap-2 p-3',
                                            idx % 2 === 0 ? 'pencil-card' : 'pencil-card-alt',
                                        )}
                                    >
                                        <div className="flex items-center justify-between gap-2">
                                            <span className="text-xs font-bold text-[var(--sketch-ink)]">
                                                {pillar.title}
                                            </span>
                                            <Icon className={cn('size-4 shrink-0', pillar.accent)} aria-hidden="true" />
                                        </div>
                                        <p className="text-[11px] leading-5 text-[var(--sketch-muted)]">
                                            {pillar.note}
                                        </p>
                                    </div>
                                );
                            })}
                        </div>

                        <div className="relative mt-4 space-y-2.5 border-t-[1.5px] border-dashed border-[var(--sketch-ink)]/30 pt-3.5">
                            <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
                                <span className="font-semibold text-[var(--sketch-ink)]">
                                    {t('Drives hanging out together', 'درایوهایی که اینجا دور هم جمعن')}
                                </span>
                                <span className="font-mono text-[11px] font-bold text-[var(--sketch-ink)]">4×</span>
                            </div>
                            <div className="flex flex-wrap gap-1.5">
                                {[
                                    t('Telegram', 'تلگرام'),
                                    t('S3 Buckets', 'ابری S3'),
                                    t('Mesh P2P', 'شبکه Mesh'),
                                    t('Offline', 'آفلاین محلی'),
                                ].map((label) => (
                                    <span key={label} className="pencil-pill px-2.5 py-0.5 text-[11px] font-semibold">
                                        {label}
                                    </span>
                                ))}
                            </div>
                            <p className="text-[11px] text-[var(--sketch-muted)]">
                                {t(
                                    'Optional encryption · Zero snooping · Always within reach',
                                    'رمزنگاری اختیاری · بدون فضولی · همیشه دم دست',
                                )}
                            </p>
                        </div>
                    </div>
                </section>

                <PencilDivider />

                {/* Playful 4-Pillar Sketchbook Cards */}
                <section className="welcome-intro space-y-4">
                    <div className="flex flex-wrap items-end justify-between gap-2">
                        <div>
                            <h2 className="text-xl font-bold text-[var(--sketch-ink)] sm:text-2xl">
                                {t('Three daily joys & one serious lock', 'سه تا کار روزمره، به علاوه‌ی یه قفلِ جدی!')}
                            </h2>
                            <p className="text-xs text-[var(--sketch-muted)] sm:text-sm">
                                {t(
                                    'Because managing your stuff shouldn’t feel like filing taxes.',
                                    'چون مدیریت فایل‌ها قرار نیست مثل پر کردن فرم اداری حوصله‌سربر باشه.',
                                )}
                            </p>
                        </div>
                    </div>

                    <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
                        {/* Files */}
                        <div className="pencil-card flex flex-col justify-between gap-3 p-4">
                            <span className="pencil-pill inline-flex size-9 items-center justify-center">
                                <FolderOpen className="size-4.5 text-[var(--sketch-ink)]" aria-hidden="true" />
                            </span>
                            <div className="space-y-1">
                                <p className="text-sm font-bold text-[var(--sketch-ink)]">
                                    {t('Tidy files', 'کاتالوگ باحال')}
                                </p>
                                <p className="text-xs leading-6 text-[var(--sketch-muted)]">
                                    {t(
                                        'Folders, versions, tags, and a forgiving trash bin — panic sold separately.',
                                        'پوشه‌بندی دقیق، نسخه‌های فایل، تگ و سطل زباله‌ی بخشنده — اشتباهی پاک کردی؟ قلبت نریزه!',
                                    )}
                                </p>
                            </div>
                            <div className="pencil-pill flex items-center justify-between px-2.5 py-1.5 text-[11px] text-[var(--sketch-muted)]">
                                <span>{t('Version history', 'تاریخچه نسخه‌ها')}</span>
                                <span className="font-mono font-bold text-[var(--sketch-ink)]">v3</span>
                            </div>
                        </div>

                        {/* Gallery */}
                        <div className="pencil-card-alt flex flex-col justify-between gap-3 p-4">
                            <span className="pencil-pill inline-flex size-9 items-center justify-center">
                                <ImageIcon className="size-4.5 text-[var(--sketch-ink)]" aria-hidden="true" />
                            </span>
                            <div className="space-y-1">
                                <p className="text-sm font-bold text-[var(--sketch-ink)]">
                                    {t('Sorted gallery', 'گالریِ مرتب')}
                                </p>
                                <p className="text-xs leading-6 text-[var(--sketch-muted)]">
                                    {t(
                                        'Photos and videos grouped by date and album, safely far from spreadsheets.',
                                        'عکس و ویدیو به ترتیب تاریخ و آلبوم؛ با فاصله‌ی امن از فایل‌های حسابداری و پی‌دی‌اف‌ها!',
                                    )}
                                </p>
                            </div>
                            <div className="flex gap-1.5" aria-hidden="true">
                                <span className="h-2 flex-1 border border-[var(--sketch-ink)]/55 bg-[var(--sketch-ink)]/18" />
                                <span className="h-2 flex-1 border border-[var(--sketch-ink)]/55 bg-[var(--sketch-ink)]/35" />
                                <span className="h-2 flex-1 border border-[var(--sketch-ink)]/55 bg-[var(--sketch-ink)]/12" />
                            </div>
                        </div>

                        {/* Music + Interactive Chips */}
                        <div className="pencil-card flex flex-col justify-between gap-3 p-4">
                            <span className="pencil-pill inline-flex size-9 items-center justify-center">
                                <Music className="size-4.5 text-[var(--sketch-ink)]" aria-hidden="true" />
                            </span>
                            <div className="space-y-1">
                                <p className="text-sm font-bold text-[var(--sketch-ink)]">
                                    {t('Non-stop music', 'موزیکِ بی‌وقفه')}
                                </p>
                                <p className="text-xs leading-6 text-[var(--sketch-muted)]">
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
                                            'cursor-pointer border-[1.4px] px-2 py-0.5 text-[11px] font-semibold transition-colors',
                                            activeFilterChip === id
                                                ? 'border-[var(--sketch-ink)] bg-[var(--sketch-ink)] text-[var(--sketch-paper)]'
                                                : 'border-[var(--sketch-ink)]/45 bg-transparent text-[var(--sketch-muted)] hover:border-[var(--sketch-ink)] hover:text-[var(--sketch-ink)]',
                                        )}
                                    >
                                        <Search className="me-1 inline size-2.5" aria-hidden="true" />
                                        {label}
                                    </button>
                                ))}
                            </div>
                        </div>

                        {/* Interactive Vault Toggle */}
                        <div className="pencil-card-alt flex flex-col justify-between gap-3 p-4">
                            <div className="flex items-start justify-between gap-2">
                                <span
                                    className={cn(
                                        'pencil-pill inline-flex size-9 items-center justify-center',
                                        vaultLockedPreview && 'border-[var(--pencil-green)]',
                                    )}
                                >
                                    {vaultLockedPreview ? (
                                        <Lock className="size-4.5 text-[var(--pencil-green)]" aria-hidden="true" />
                                    ) : (
                                        <LockOpen className="size-4.5 text-[var(--sketch-ink)]" aria-hidden="true" />
                                    )}
                                </span>
                                <Switch
                                    checked={vaultLockedPreview}
                                    onCheckedChange={setVaultLockedPreview}
                                    aria-label={t('Toggle vault encryption preview', 'تغییر وضعیت پیش‌نمایش رمزنگاری')}
                                />
                            </div>
                            <div className="space-y-1">
                                <p className="text-sm font-bold text-[var(--sketch-ink)]">
                                    {t('No-peeking vault', 'گاوصندوقِ واقعی')}
                                </p>
                                <p className="text-xs leading-6 text-[var(--sketch-muted)]">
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
                            <div className="flex gap-1.5 border border-dashed border-[var(--sketch-ink)]/45 p-2">
                                {[1, 2, 3, 4].map((chunk) => (
                                    <span
                                        key={chunk}
                                        className={cn(
                                            'h-2 flex-1 border transition-colors duration-300',
                                            vaultLockedPreview
                                                ? 'border-[var(--pencil-green)] bg-[var(--pencil-green)]/70'
                                                : 'border-[var(--sketch-ink)]/35 bg-transparent',
                                        )}
                                    />
                                ))}
                            </div>
                        </div>
                    </div>
                </section>

                {/* Hand-Drawn Multi-Drive Hub */}
                <section className="welcome-intro">
                    <div className="pencil-box-soft relative p-5 sm:p-6">
                        <SketchTape className="rotate-1" />
                        <PencilFrame variant="b" dashedAccent />

                        <div className="relative space-y-5">
                            <div className="flex flex-wrap items-end justify-between gap-3">
                                <div className="space-y-1">
                                    <h2 className="text-xl font-bold text-[var(--sketch-ink)] sm:text-2xl">
                                        {t(
                                            'Wherever your drives live, they hang out here.',
                                            'درایوهات هر جا هستن، اینجا کنار همن!',
                                        )}
                                    </h2>
                                    <p className="text-xs text-[var(--sketch-muted)] sm:text-sm">
                                        {t(
                                            'Mix and match storage backends without juggling five apps or five moods.',
                                            'درایوهای مختلف رو با هم ترکیب کن؛ بدون نصب پنج تا اپ و کلی اعصاب‌خردی.',
                                        )}
                                    </p>
                                </div>
                                <div className="pencil-pill flex items-center gap-2 px-3 py-1.5 text-[11px] font-medium text-[var(--sketch-muted)]">
                                    <ArrowDownUp className="size-3.5 text-[var(--sketch-ink)]" aria-hidden="true" />
                                    <span>{t('Resumable transfers', 'انتقال پایدار با ادامه خودکار')}</span>
                                    <span className="font-mono font-bold text-[var(--pencil-green)]">100%</span>
                                </div>
                            </div>

                            <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
                                {drives.map((drive) => {
                                    const Icon = drive.icon;
                                    return (
                                        <div
                                            key={drive.id}
                                            className={cn('flex flex-col justify-between gap-2.5 p-4', drive.cardClass)}
                                        >
                                            <div className="flex items-center justify-between gap-2">
                                                <span className="pencil-pill inline-flex size-9 items-center justify-center">
                                                    <Icon
                                                        className={cn('size-4.5', drive.iconAccent)}
                                                        aria-hidden="true"
                                                    />
                                                </span>
                                                <span className="pencil-sticker px-2 py-0.5 text-[10px] font-semibold">
                                                    {drive.tag}
                                                </span>
                                            </div>
                                            <div className="space-y-1">
                                                <p className="text-sm font-bold text-[var(--sketch-ink)]">
                                                    {drive.title}
                                                </p>
                                                <p className="text-xs leading-6 text-[var(--sketch-muted)]">
                                                    {drive.desc}
                                                </p>
                                            </div>
                                        </div>
                                    );
                                })}
                            </div>
                        </div>
                    </div>
                </section>

                <PencilDivider />

                {/* Interactive Skeleton Product Preview */}
                <section id="interactive-preview" className="welcome-intro space-y-3">
                    <div className="flex flex-wrap items-end justify-between gap-2">
                        <div>
                            <h2 className="text-xl font-bold text-[var(--sketch-ink)] sm:text-2xl">
                                {t('Peek inside before you sign in!', 'قبل از ورود، یه سرک به داخل بکش!')}
                            </h2>
                            <p className="text-xs text-[var(--sketch-muted)] sm:text-sm">
                                {t(
                                    'Click around, switch tabs, spin a track, simulate uploads — nothing breaks, we promise.',
                                    'کلیک کن، تب‌ها رو عوض کن، موزیک بزن و آپلود امن رو تست کن — قول می‌دیم چیزی خراب نمی‌شه!',
                                )}
                            </p>
                        </div>
                    </div>
                    <div className="pencil-box relative p-2 sm:p-2.5">
                        <PencilFrame variant="a" dashedAccent />
                        <div className="relative">
                            <InteractiveWorkspaceShowcase />
                        </div>
                    </div>
                </section>

                {/* Prominent Closing Login CTA Banner */}
                <section className="welcome-intro">
                    <div className="pencil-box relative p-6 text-center sm:p-10">
                        <SketchTape className="-rotate-1" />
                        <PencilFrame variant="b" />
                        <PencilStar className="absolute start-5 top-5 size-5 text-[var(--pencil-yellow)]" />
                        <PencilStar className="absolute bottom-5 end-5 size-5 text-[var(--sketch-ink)] opacity-70" />

                        <div className="relative mx-auto max-w-2xl space-y-4">
                            <h2 className="text-2xl font-bold text-balance text-[var(--sketch-ink)] sm:text-3xl">
                                {t(
                                    'Tired of playing hide-and-seek with your own files?',
                                    'حوصله‌ی قایم‌موشک‌بازی با فایل‌هاتو نداری؟',
                                )}
                            </h2>
                            <p className="text-sm leading-7 text-[var(--sketch-muted)] sm:text-base">
                                {t(
                                    'Sign in once — your files, gallery, music, and every connected drive stay tidy, encrypted when you want, and right where you left them.',
                                    'یه بار وارد شو؛ از این به بعد فایل‌ها، گالری، موزیک و همه‌ی درایوهات همیشه مرتب، در صورت نیاز رمزنگاری‌شده و دقیقاً همون‌جایی هستن که یادت هست.',
                                )}
                            </p>
                            <div className="flex flex-wrap items-center justify-center gap-3 pt-1">
                                {profileName ? (
                                    <Link
                                        href="/files"
                                        className="pencil-btn-login inline-flex h-12 items-center justify-center gap-2 px-7 text-base font-bold"
                                    >
                                        <span>{t('Open workspace', 'ورود به فضای کاری')}</span>
                                        <ArrowUpRight className="size-4.5 rtl:-rotate-90" aria-hidden="true" />
                                    </Link>
                                ) : (
                                    <>
                                        <Link
                                            href="/login"
                                            className="pencil-btn-login inline-flex h-12 items-center justify-center gap-2 px-7 text-base font-bold"
                                        >
                                            <LogIn className="size-4.5 rtl:rotate-180" aria-hidden="true" />
                                            <span>{t('Sign in now', 'همین الان وارد شو')}</span>
                                        </Link>
                                        <Link
                                            href="/register"
                                            className="pencil-btn-outline inline-flex h-12 items-center justify-center px-6 text-sm font-semibold"
                                        >
                                            {t('Create free account', 'ساخت حساب رایگان')}
                                        </Link>
                                    </>
                                )}
                                <Link
                                    href="/app"
                                    className="inline-flex h-12 items-center justify-center gap-1.5 px-4 text-sm font-medium text-[var(--sketch-muted)] transition-colors hover:text-[var(--sketch-ink)]"
                                >
                                    <Download className="size-4" aria-hidden="true" />
                                    {t('Download app', 'دانلود نسخه موبایل')}
                                </Link>
                            </div>
                        </div>
                    </div>
                </section>
            </main>

            <footer className="page-gutter border-t-[1.5px] border-dashed border-[var(--sketch-ink)]/30 py-6">
                <div className="mx-auto flex max-w-6xl flex-wrap items-center justify-between gap-3 text-xs text-[var(--sketch-muted)]">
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
                        <Link href="/app" className="hover:text-[var(--sketch-ink)]">
                            {t('App', 'اپلیکیشن')}
                        </Link>
                        <Link href="/privacy" className="hover:text-[var(--sketch-ink)]">
                            {t('Privacy', 'حریم خصوصی')}
                        </Link>
                        {!profileName && (
                            <Link href="/login" className="font-bold text-[var(--pencil-blue)] hover:underline">
                                {t('Sign in', 'ورود')}
                            </Link>
                        )}
                    </div>
                </div>
            </footer>
        </div>
    );
}
