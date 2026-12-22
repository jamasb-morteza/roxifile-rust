import { Head, Link } from '@inertiajs/react';
import {
    ArrowLeft,
    ArrowLeftRight,
    ArrowRight,
    BookOpen,
    CheckCircle2,
    ChevronDown,
    Circle,
    CircleHelp,
    Compass,
    Folder,
    Globe,
    HardDrive,
    Images,
    Music,
    Network,
    QrCode,
    Radio,
    Search,
    Send,
    Share2,
    ShieldCheck,
    Smartphone,
    Sparkles,
    Upload,
    UploadCloud,
    Wifi,
    type LucideIcon,
} from 'lucide-react';
import { useEffect, useMemo, useState } from 'react';
import { usePage } from '@inertiajs/react';
import {
    HELP_FAQS,
    HELP_GROUPS,
    HELP_SECTIONS,
    adjacentHelpSections,
    resolveHelpSection,
    searchHelpTopics,
    type HelpSectionId,
} from '@/components/help/help-sections';
import { OnboardingTutorialClip } from '@/components/onboarding/OnboardingTutorialClip';
import { OPEN_ONBOARDING_EVENT } from '@/components/onboarding/onboarding-state';
import { Button } from '@/components/ui/button';
import { IconBadge, type IconTone } from '@/components/ui/icon-badge';
import { Input } from '@/components/ui/input';
import { SegmentedControl, SegmentedControlItem } from '@/components/ui/segmented-control';
import { usePendingVisit } from '@/hooks/use-pending-visit';
import { json } from '@/lib/catalog-ui';
import { useLocale } from '@/lib/ui-preferences';

type ConnectionProbe = {
    connections?: Array<{
        state: string;
        drives?: Array<{ id: string }>;
    }>;
};

type ReadinessState = {
    loaded: boolean;
    hasTelegram: boolean;
    hasDrive: boolean;
    hasFile: boolean;
    hasMusic: boolean;
};

const SECTION_ICONS: Record<HelpSectionId, LucideIcon> = {
    product: Compass,
    mesh: Network,
    introduction: CheckCircle2,
    'howto-telegram': Send,
    'howto-upload': UploadCloud,
    'howto-music': Music,
    'howto-devices': Smartphone,
    faq: CircleHelp,
};

const PRODUCT_FEATURES: readonly {
    id: string;
    icon: LucideIcon;
    tone: IconTone;
    titleEn: string;
    titleFa: string;
    shortEn: string;
    shortFa: string;
    exampleEn: string;
    exampleFa: string;
    href: string;
    ctaEn: string;
    ctaFa: string;
}[] = [
    {
        id: 'files',
        icon: Folder,
        tone: 'amber',
        titleEn: 'Files',
        titleFa: 'فایل‌ها',
        shortEn: 'Folders, search & private storage in your Telegram.',
        shortFa: 'پوشه‌بندی، جست‌وجو و نگه‌داری خصوصی داخل تلگرام شما.',
        exampleEn:
            'Drop receipts, PDFs, or backups in one place, pin important ones for offline access, and find any file in seconds.',
        exampleFa:
            'مدارک، فایل‌های PDF یا پشتیبان‌ها را در پوشه‌های مرتب نگه دارید، فایل‌های مهم را برای دسترسی آفلاین ذخیره کنید و در چند ثانیه پیدا کنید.',
        href: '/files',
        ctaEn: 'Open Files',
        ctaFa: 'باز کردن فایل‌ها',
    },
    {
        id: 'music',
        icon: Music,
        tone: 'violet',
        titleEn: 'Music',
        titleFa: 'موسیقی',
        shortEn: 'Listen to Telegram music channels & MP3s online.',
        shortFa: 'پخش آنلاین کانال‌های موسیقی تلگرام و فایل‌های صوتی.',
        exampleEn: 'Pick your favorite music channel once and press play — no waiting for downloads.',
        exampleFa: 'کانال موسیقی محبوبتان را یک بار اضافه کنید و مستقیم گوش دهید، بدون انتظار برای دانلود.',
        href: '/music',
        ctaEn: 'Open Music',
        ctaFa: 'باز کردن موسیقی',
    },
    {
        id: 'gallery',
        icon: Images,
        tone: 'emerald',
        titleEn: 'Gallery',
        titleFa: 'گالری',
        shortEn: 'Browse photos & videos cleanly on a timeline.',
        shortFa: 'مرور ساده و مرتب عکس‌ها و ویدیوها در یک جا.',
        exampleEn: 'View photos full-screen, mark favorites, and enjoy videos right in the browser.',
        exampleFa: 'عکس‌ها را تمام‌صفحه ببینید، علاقه‌مندی بزنید و ویدیوها را مستقیم پخش کنید.',
        href: '/gallery',
        ctaEn: 'Open Gallery',
        ctaFa: 'باز کردن گالری',
    },
    {
        id: 'devices',
        icon: HardDrive,
        tone: 'sky',
        titleEn: 'Storage Mesh',
        titleFa: 'شبکه Mesh دستگاه‌ها',
        shortEn: 'Connect your phone & computer with a quick QR scan.',
        shortFa: 'اتصال گوشی و کامپیوتر با اسکن یک کد QR.',
        exampleEn: 'Copy files straight between your own devices without sending them through chat.',
        exampleFa: 'فایل‌ها را مستقیم بین گوشی و کامپیوتر خودتان جابه‌جا کنید.',
        href: '/storage-network',
        ctaEn: 'Open Storage network',
        ctaFa: 'باز کردن شبکه ذخیره‌سازی',
    },
    {
        id: 'sharing',
        icon: Share2,
        tone: 'teal',
        titleEn: 'Sharing',
        titleFa: 'اشتراک‌گذاری',
        shortEn: 'Send safe links when you want to share something.',
        shortFa: 'ساخت لینک امن فقط وقتی خودتان بخواهید چیزی بفرستید.',
        exampleEn: 'Everything stays private by default. Add an expiry or password anytime.',
        exampleFa: 'همه‌چیز به‌طور پیش‌فرض خصوصی است و هر وقت بخواهید می‌توانید رمز یا تاریخ انقضا بگذارید.',
        href: '/sharing',
        ctaEn: 'Open Sharing',
        ctaFa: 'باز کردن اشتراک‌گذاری',
    },
];

export default function HelpIndex() {
    const page = usePage();
    const locale = useLocale();
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const { pendingKey, visit } = usePendingVisit();

    const [activeSection, setActiveSection] = useState<HelpSectionId>(() => resolveHelpSection(page.url));
    const [searchQuery, setSearchQuery] = useState('');
    const [selectedFeature, setSelectedFeature] = useState<string>('files');
    const [meshMode, setMeshMode] = useState<'lan' | 'p2p' | 'relay'>('lan');
    const [devicesTab, setDevicesTab] = useState<'pair' | 'copy'>('pair');
    const [introStep, setIntroStep] = useState<0 | 1 | 2>(0);
    const [loginTab, setLoginTab] = useState<'phone' | 'qr'>('phone');
    const [musicTab, setMusicTab] = useState<'sync' | 'upload'>('sync');
    const [openFaqId, setOpenFaqId] = useState<string | null>(HELP_FAQS[0]?.id ?? null);
    const [readiness, setReadiness] = useState<ReadinessState>({
        loaded: false,
        hasTelegram: false,
        hasDrive: false,
        hasFile: false,
        hasMusic: false,
    });

    useEffect(() => {
        setActiveSection(resolveHelpSection(page.url));
    }, [page.url]);

    useEffect(() => {
        const controller = new AbortController();
        void Promise.all([
            json<ConnectionProbe>('/account/telegram-connections', { signal: controller.signal }),
            json<{ data?: unknown[]; total?: number }>('/files/verified?per_page=1', { signal: controller.signal }),
            json<{ data?: unknown[] }>('/media/chats', { signal: controller.signal }),
        ])
            .then(([connRes, filesRes, chatsRes]) => {
                if (controller.signal.aborted) return;
                const connections = Array.isArray(connRes.connections) ? connRes.connections : [];
                const authorized = connections.some((c) => c.state === 'authorized');
                const hasDrive = connections.some((c) => Array.isArray(c.drives) && c.drives.length > 0);
                const hasFile =
                    (typeof filesRes.total === 'number' && filesRes.total > 0) ||
                    (Array.isArray(filesRes.data) && filesRes.data.length > 0);
                const hasMusic = Array.isArray(chatsRes.data) && chatsRes.data.length > 0;
                setReadiness({ loaded: true, hasTelegram: authorized, hasDrive, hasFile, hasMusic });
            })
            .catch(() => {
                // Keep checklist helpful even if optional probes are unavailable.
            });
        return () => controller.abort();
    }, []);

    function selectSection(id: HelpSectionId) {
        setActiveSection(id);
        setSearchQuery('');
        if (typeof window !== 'undefined') {
            const next = new URL(window.location.href);
            next.searchParams.set('section', id);
            window.history.replaceState(window.history.state, '', next.pathname + next.search + next.hash);
        }
    }

    const searchHits = useMemo(() => searchHelpTopics(searchQuery, locale), [searchQuery, locale]);
    const currentMeta = HELP_SECTIONS.find((section) => section.id === activeSection) ?? HELP_SECTIONS[0];
    const { prev, next } = adjacentHelpSections(activeSection);
    const activeFeature = PRODUCT_FEATURES.find((item) => item.id === selectedFeature) ?? PRODUCT_FEATURES[0];

    const PrevIcon = locale === 'fa' ? ArrowRight : ArrowLeft;
    const NextIcon = locale === 'fa' ? ArrowLeft : ArrowRight;

    const meshModes = [
        {
            id: 'lan' as const,
            icon: Wifi,
            tone: 'emerald' as IconTone,
            titleEn: 'Same Wi-Fi (Fastest)',
            titleFa: 'یک وای‌فای مشترک (سریع‌ترین)',
            badgeEn: 'Local',
            badgeFa: 'محلی',
            bodyEn: 'When your phone and laptop are at home on the same Wi-Fi, files travel directly across your router at top speed without using internet data.',
            bodyFa: 'وقتی گوشی و لپ‌تاپتان در خانه روی یک وای‌فای هستند، فایل‌ها مستقیم و با سرعت بالای شبکه خانگی منتقل می‌شوند و اصلاً از حجم اینترنت مصرف نمی‌شود.',
        },
        {
            id: 'p2p' as const,
            icon: Globe,
            tone: 'sky' as IconTone,
            titleEn: 'Direct over internet',
            titleFa: 'اتصال مستقیم از اینترنت',
            badgeEn: 'P2P',
            badgeFa: 'مستقیم',
            bodyEn: 'When one device is away from home, RoxiFile connects your two devices straight to each other securely so your file moves smoothly.',
            bodyFa: 'وقتی یکی از دستگاه‌ها بیرون از خانه باشد، روکسی‌فایل سعی می‌کند دو دستگاه را مستقیم و امن به هم وصل کند تا انتقال راحت انجام شود.',
        },
        {
            id: 'relay' as const,
            icon: ShieldCheck,
            tone: 'violet' as IconTone,
            titleEn: 'Safe automatic relay',
            titleFa: 'مسیر کمکی خودکار و امن',
            badgeEn: 'Fallback',
            badgeFa: 'پشتیبان',
            bodyEn: 'If a strict office or mobile network blocks direct links, Mesh quietly switches to an encrypted relay so your file still arrives without starting over.',
            bodyFa: 'اگر اینترنت محل کار یا موبایل اتصال مستقیم را ببندد، شبکه Mesh بی‌صدا از مسیر کمکی رمزگذاری‌شده عبور می‌کند تا انتقال متوقف نشود.',
        },
    ];
    const activeMeshMode = meshModes.find((item) => item.id === meshMode) ?? meshModes[0];

    const introSteps = [
        {
            titleEn: '1. Connect your Telegram',
            titleFa: '۱. حساب تلگرام خودتان را وصل کنید',
            bodyEn: 'You sign in once with your own phone code or quick link. Your ordinary chats are never touched.',
            bodyFa: 'یک‌بار با کد ورود یا لینک سریع وارد می‌شوید. هیچ تغییری در چت‌های عادی تلگرام شما ایجاد نمی‌شود.',
            icon: Send,
            tone: 'sky' as IconTone,
        },
        {
            titleEn: '2. Create a private Drive',
            titleFa: '۲. یک درایو خصوصی بسازید',
            bodyEn: 'A Drive is just a private channel only you can see (or Saved Messages). It keeps all your files neat.',
            bodyFa: 'درایو همان کانال خصوصی است که فقط خودتان می‌بینید (یا پیام‌های ذخیره‌شده). همه فایل‌ها همان‌جا مرتب می‌مانند.',
            icon: HardDrive,
            tone: 'amber' as IconTone,
        },
        {
            titleEn: '3. Upload, connect Mesh & listen',
            titleFa: '۳. آپلود کنید، Mesh وصل کنید و گوش دهید',
            bodyEn: 'Drop files anytime, sync music channels automatically, or pair your own phone and computer directly.',
            bodyFa: 'هر وقت خواستید فایل بگذارید، کانال‌های موسیقی را اضافه کنید یا گوشی و کامپیوترتان را مستقیم به هم وصل کنید.',
            icon: Sparkles,
            tone: 'emerald' as IconTone,
        },
    ];

    const readinessItems = [
        {
            id: 'tg',
            done: readiness.hasTelegram,
            labelEn: 'Connect your Telegram account',
            labelFa: 'اتصال حساب تلگرام',
            ctaEn: 'Start guide',
            ctaFa: 'شروع سریع',
            loading: false,
            onAction: () => window.dispatchEvent(new Event(OPEN_ONBOARDING_EVENT)),
        },
        {
            id: 'drive',
            done: readiness.hasDrive,
            labelEn: 'Create your first private Drive',
            labelFa: 'ساخت اولین درایو خصوصی',
            ctaEn: 'Create Drive',
            ctaFa: 'ساخت درایو',
            loading: false,
            onAction: () => window.dispatchEvent(new Event(OPEN_ONBOARDING_EVENT)),
        },
        {
            id: 'file',
            done: readiness.hasFile,
            labelEn: 'Upload your first file',
            labelFa: 'آپلود اولین فایل',
            ctaEn: 'Upload now',
            ctaFa: 'آپلود فایل',
            loading: false,
            onAction: () => window.dispatchEvent(new Event('roxifile:open-upload')),
        },
        {
            id: 'music',
            done: readiness.hasMusic,
            labelEn: 'Sync a Telegram music channel',
            labelFa: 'همگام‌سازی یک کانال موسیقی',
            ctaEn: 'Open Music sync',
            ctaFa: 'انتخاب کانال',
            loading: pendingKey === 'check-music',
            onAction: () => visit('check-music', '/music?action=sync'),
        },
    ];

    return (
        <main dir={locale === 'fa' ? 'rtl' : 'ltr'} lang={locale} className="min-h-full">
            <Head title={t('Help & Guide — RoxiFile', 'راهنما و مستندات — RoxiFile')} />
            <div className="workspace-frame workspace-page gap-4">
                <header className="flex flex-col gap-3 rounded-2xl border border-border/75 bg-card p-4 shadow-2xs sm:flex-row sm:items-center sm:justify-between">
                    <div className="flex min-w-0 items-start gap-3">
                        <IconBadge icon={BookOpen} tone="indigo" size="md" />
                        <div className="min-w-0 space-y-0.5">
                            <h1 className="page-title">{t('RoxiFile Help & Guide', 'راهنما و مستندات روکسی‌فایل')}</h1>
                            <p className="text-xs leading-6 text-muted-foreground">
                                {t(
                                    'Plain, step-by-step explanations — no technical knowledge needed.',
                                    'توضیحات خیلی ساده و قدم‌به‌قدم، بدون نیاز به هیچ دانش فنی.',
                                )}
                            </p>
                        </div>
                    </div>
                    <div className="relative w-full sm:max-w-xs">
                        <Search
                            className="pointer-events-none absolute start-2.5 top-1/2 size-4 -translate-y-1/2 text-muted-foreground"
                            aria-hidden="true"
                        />
                        <Input
                            type="search"
                            data-help-search
                            value={searchQuery}
                            onChange={(e) => setSearchQuery(e.target.value)}
                            aria-label={t('Search help guide', 'جست‌وجو در راهنما')}
                            placeholder={t('Search topics or questions…', 'جست‌وجوی آموزش یا سوال…')}
                            className="h-9 bg-background ps-8 text-xs"
                        />
                    </div>
                </header>

                {searchQuery.trim() && (
                    <section
                        data-help-search-results
                        aria-label={t('Search results', 'نتایج جست‌وجو')}
                        className="rounded-2xl border border-border/75 bg-card p-3 shadow-2xs"
                    >
                        {searchHits.length === 0 ? (
                            <p className="px-2 py-3 text-center text-xs text-muted-foreground">
                                {t(
                                    'No matching guide found. Try words like "upload", "mesh", "music", or "telegram".',
                                    'نتیجه‌ای پیدا نشد. کلماتی مثل «آپلود»، «Mesh»، «موسیقی» یا «تلگرام» را امتحان کنید.',
                                )}
                            </p>
                        ) : (
                            <div className="grid gap-1.5 sm:grid-cols-2">
                                {searchHits.map((hit) =>
                                    hit.kind === 'section' ? (
                                        <button
                                            key={`sec:${hit.section.id}`}
                                            type="button"
                                            onClick={() => selectSection(hit.section.id)}
                                            className="flex cursor-pointer flex-col items-start gap-0.5 rounded-xl border border-border/60 bg-muted/20 px-3 py-2 text-start hover:border-primary/40 hover:bg-accent/50"
                                        >
                                            <span className="text-xs font-semibold text-foreground">
                                                {t(hit.section.titleEn, hit.section.titleFa)}
                                            </span>
                                            <span className="text-[11px] text-muted-foreground">
                                                {t(hit.section.summaryEn, hit.section.summaryFa)}
                                            </span>
                                        </button>
                                    ) : (
                                        <button
                                            key={`faq:${hit.faq.id}`}
                                            type="button"
                                            onClick={() => {
                                                setOpenFaqId(hit.faq.id);
                                                selectSection('faq');
                                            }}
                                            className="flex cursor-pointer flex-col items-start gap-0.5 rounded-xl border border-border/60 bg-muted/20 px-3 py-2 text-start hover:border-primary/40 hover:bg-accent/50"
                                        >
                                            <span className="text-[10px] font-medium text-primary">
                                                {t('Common question', 'سوال پرتکرار')}
                                            </span>
                                            <span className="text-xs font-semibold text-foreground">
                                                {t(hit.faq.questionEn, hit.faq.questionFa)}
                                            </span>
                                        </button>
                                    ),
                                )}
                            </div>
                        )}
                    </section>
                )}

                <div className="grid min-w-0 gap-4 lg:grid-cols-[16rem_minmax(0,1fr)]">
                    <nav
                        aria-label={t('Help sections', 'بخش‌های راهنما')}
                        className="flex min-w-0 gap-3 overflow-x-auto pb-1 lg:sticky lg:top-4 lg:flex-col lg:self-start lg:gap-0 lg:overflow-visible lg:rounded-2xl lg:border lg:border-border/75 lg:bg-card/80 lg:p-3 lg:shadow-2xs"
                    >
                        {HELP_GROUPS.map((group, groupIndex) => {
                            const items = HELP_SECTIONS.filter((section) => section.group === group.id);
                            return (
                                <div
                                    key={group.id}
                                    className={
                                        'flex shrink-0 items-center gap-1.5 lg:flex-col lg:items-stretch lg:gap-1 ' +
                                        (groupIndex > 0
                                            ? 'border-s border-border/65 ps-3 lg:mt-3 lg:border-s-0 lg:border-t lg:ps-0 lg:pt-3'
                                            : '')
                                    }
                                >
                                    <div
                                        role="heading"
                                        aria-level={3}
                                        data-help-group={group.id}
                                        className="pointer-events-none shrink-0 cursor-default select-none whitespace-nowrap px-1 text-[10px] font-bold uppercase tracking-wider text-muted-foreground/70 lg:mb-1 lg:px-2 lg:text-[11px]"
                                    >
                                        {t(group.titleEn, group.titleFa)}
                                    </div>
                                    <div className="flex shrink-0 gap-1.5 lg:ms-2 lg:flex-col lg:gap-1 lg:border-s lg:border-border/70 lg:ps-2">
                                        {items.map((section) => {
                                            const selected = activeSection === section.id;
                                            const ItemIcon = SECTION_ICONS[section.id];
                                            return (
                                                <button
                                                    key={section.id}
                                                    type="button"
                                                    data-help-nav={section.id}
                                                    aria-current={selected ? 'page' : undefined}
                                                    onClick={() => selectSection(section.id)}
                                                    className={
                                                        'flex shrink-0 cursor-pointer items-center gap-2 whitespace-nowrap rounded-xl border px-3 py-1.5 text-start text-xs transition-colors lg:w-full lg:whitespace-normal ' +
                                                        (selected
                                                            ? 'border-primary/35 bg-primary/12 font-semibold text-primary shadow-2xs'
                                                            : 'border-border/55 bg-background/85 font-medium text-foreground/85 hover:border-primary/30 hover:bg-accent hover:text-foreground lg:border-transparent lg:bg-transparent')
                                                    }
                                                >
                                                    <ItemIcon
                                                        className={
                                                            'size-3.5 shrink-0 ' +
                                                            (selected ? 'text-primary' : 'text-muted-foreground')
                                                        }
                                                        aria-hidden="true"
                                                    />
                                                    <span>{t(section.titleEn, section.titleFa)}</span>
                                                </button>
                                            );
                                        })}
                                    </div>
                                </div>
                            );
                        })}
                    </nav>

                    <article className="min-w-0 space-y-5 rounded-2xl border border-border/75 bg-card p-4 shadow-2xs sm:p-6 tab-panel-arrive">
                        <div className="space-y-1 border-b border-border/60 pb-3">
                            <h2 className="text-base font-semibold tracking-tight text-foreground sm:text-lg">
                                {t(currentMeta.titleEn, currentMeta.titleFa)}
                            </h2>
                            <p className="text-xs leading-6 text-muted-foreground">
                                {t(currentMeta.summaryEn, currentMeta.summaryFa)}
                            </p>
                        </div>

                        {activeSection === 'product' && (
                            <div className="space-y-4">
                                <p className="text-sm leading-7 text-foreground/90">
                                    {t(
                                        'Think of RoxiFile as a clean, easy home for everything you keep in Telegram and on your own devices. Instead of digging through messy chats, your files, songs, and photos live in neat sections you can open from anywhere.',
                                        'روکسی‌فایل مثل یک خانهٔ مرتب و ساده برای چیزهایی است که در تلگرام و روی دستگاه‌های خودتان دارید. به‌جای گشتن بین چت‌های شلوغ، همه فایل‌ها، آهنگ‌ها و عکس‌هایتان در بخش‌های جدا و مرتب همیشه در دسترس شما هستند.',
                                    )}
                                </p>
                                <div className="grid gap-2.5 sm:grid-cols-2 lg:grid-cols-3">
                                    {PRODUCT_FEATURES.map((feature) => {
                                        const isSelected = activeFeature.id === feature.id;
                                        return (
                                            <button
                                                key={feature.id}
                                                type="button"
                                                onClick={() => setSelectedFeature(feature.id)}
                                                aria-pressed={isSelected}
                                                className={
                                                    'interactive-card flex cursor-pointer flex-col items-start gap-2 rounded-xl border p-3.5 text-start ' +
                                                    (isSelected
                                                        ? 'border-primary/45 bg-primary/8 shadow-xs'
                                                        : 'border-border/75 bg-muted/15 hover:border-primary/30')
                                                }
                                            >
                                                <IconBadge icon={feature.icon} tone={feature.tone} size="sm" />
                                                <span className="text-xs font-semibold text-foreground">
                                                    {t(feature.titleEn, feature.titleFa)}
                                                </span>
                                                <span className="text-[11px] leading-5 text-muted-foreground">
                                                    {t(feature.shortEn, feature.shortFa)}
                                                </span>
                                            </button>
                                        );
                                    })}
                                </div>
                                <div className="flex flex-col gap-3 rounded-xl border border-primary/25 bg-primary/5 p-4 sm:flex-row sm:items-center sm:justify-between">
                                    <div className="min-w-0 space-y-1">
                                        <p className="text-xs font-semibold text-foreground">
                                            {t(activeFeature.titleEn, activeFeature.titleFa)}
                                        </p>
                                        <p className="text-xs leading-6 text-muted-foreground">
                                            {t(activeFeature.exampleEn, activeFeature.exampleFa)}
                                        </p>
                                    </div>
                                    <Button
                                        type="button"
                                        size="sm"
                                        loading={pendingKey === `feature:${activeFeature.id}`}
                                        onClick={() => visit(`feature:${activeFeature.id}`, activeFeature.href)}
                                        className="shrink-0"
                                    >
                                        {t(activeFeature.ctaEn, activeFeature.ctaFa)}
                                    </Button>
                                </div>
                            </div>
                        )}

                        {activeSection === 'mesh' && (
                            <div className="space-y-5">
                                <p className="text-sm leading-7 text-foreground/90">
                                    {t(
                                        'Storage Mesh links your own devices — phone, laptop, or desktop — into one private network. Pick the folder you want to share on each device, and grab or copy files anytime without flash drives or uploading them to random websites.',
                                        'شبکه Mesh دستگاه‌های خودتان (گوشی، لپ‌تاپ یا کامپیوتر) را مثل یک شبکهٔ خصوصی ساده به هم وصل می‌کند. روی هر دستگاه فقط پوشه‌ای که می‌خواهید را انتخاب می‌کنید و هر وقت لازم شد فایل‌ها را بدون فلش یا سایت‌های واسطه بین آن‌ها جابه‌جا می‌کنید.',
                                    )}
                                </p>

                                <div className="space-y-2.5">
                                    <p className="text-xs font-semibold text-foreground">
                                        {t(
                                            'How your devices connect automatically',
                                            'دستگاه‌ها چطور خودکار به هم وصل می‌شوند؟',
                                        )}
                                    </p>
                                    <div className="grid gap-2.5 sm:grid-cols-3">
                                        {meshModes.map((mode) => {
                                            const active = meshMode === mode.id;
                                            return (
                                                <button
                                                    key={mode.id}
                                                    type="button"
                                                    data-mesh-mode={mode.id}
                                                    aria-pressed={active}
                                                    onClick={() => setMeshMode(mode.id)}
                                                    className={
                                                        'interactive-card flex cursor-pointer flex-col items-start gap-2 rounded-xl border p-3.5 text-start ' +
                                                        (active
                                                            ? 'border-primary/45 bg-primary/8 shadow-xs'
                                                            : 'border-border/75 bg-muted/15 hover:border-primary/30')
                                                    }
                                                >
                                                    <div className="flex w-full items-center justify-between gap-2">
                                                        <IconBadge icon={mode.icon} tone={mode.tone} size="xs" />
                                                        <span className="rounded-full bg-muted px-2 py-0.5 text-[10px] font-medium text-muted-foreground">
                                                            {t(mode.badgeEn, mode.badgeFa)}
                                                        </span>
                                                    </div>
                                                    <span className="text-xs font-semibold text-foreground">
                                                        {t(mode.titleEn, mode.titleFa)}
                                                    </span>
                                                </button>
                                            );
                                        })}
                                    </div>
                                    <p className="rounded-xl border border-primary/20 bg-primary/5 p-3.5 text-xs leading-6 text-foreground/90">
                                        {t(activeMeshMode.bodyEn, activeMeshMode.bodyFa)}
                                    </p>
                                </div>

                                <div className="grid gap-2.5 sm:grid-cols-3">
                                    <div className="space-y-1 rounded-xl border border-border/75 bg-muted/20 p-3.5 text-xs">
                                        <p className="font-semibold text-foreground">
                                            {t('Telegram Cloud Drive', 'درایو ابری تلگرام')}
                                        </p>
                                        <p className="leading-6 text-muted-foreground">
                                            {t(
                                                'Best for backups, music, and files you want available even when your computer is turned off.',
                                                'عالی برای پشتیبان‌گیری، موسیقی و فایل‌هایی که حتی وقتی کامپیوتر خاموش است می‌خواهید در دسترس باشند.',
                                            )}
                                        </p>
                                    </div>
                                    <div className="space-y-1 rounded-xl border border-border/75 bg-muted/20 p-3.5 text-xs">
                                        <p className="font-semibold text-foreground">
                                            {t('Storage Mesh', 'شبکه Mesh')}
                                        </p>
                                        <p className="leading-6 text-muted-foreground">
                                            {t(
                                                'Best for big files and quick transfers straight between your phone, laptop, and home PC.',
                                                'عالی برای فایل‌های حجیم و ارسال سریع مستقیم بین گوشی، لپ‌تاپ و کامپیوتر خانه.',
                                            )}
                                        </p>
                                    </div>
                                    <div className="space-y-1 rounded-xl border border-border/75 bg-muted/20 p-3.5 text-xs">
                                        <p className="font-semibold text-foreground">
                                            {t('Telegram ↔ Mesh copy', 'کپی بین تلگرام و Mesh')}
                                        </p>
                                        <p className="leading-6 text-muted-foreground">
                                            {t(
                                                'Save a Telegram file straight to your PC folder, or back up a folder from your PC to Telegram — with safe resume if interrupted.',
                                                'فایل تلگرام را مستقیم داخل پوشه کامپیوترتان ذخیره کنید یا فایل کامپیوتر را به تلگرام بفرستید؛ با ادامهٔ خودکار پس از قطعی.',
                                            )}
                                        </p>
                                    </div>
                                </div>

                                <div className="flex flex-wrap items-center gap-2">
                                    <Button
                                        type="button"
                                        size="sm"
                                        loading={pendingKey === 'mesh-open'}
                                        onClick={() => visit('mesh-open', '/storage-network')}
                                    >
                                        <Network className="size-3.5" aria-hidden="true" />
                                        {t('Open Storage network', 'باز کردن شبکه ذخیره‌سازی')}
                                    </Button>
                                    <Button
                                        type="button"
                                        size="sm"
                                        variant="outline"
                                        onClick={() => selectSection('howto-devices')}
                                    >
                                        {t('How to pair & transfer', 'آموزش جفت‌سازی و انتقال')}
                                    </Button>
                                </div>
                            </div>
                        )}

                        {activeSection === 'introduction' && (
                            <div className="space-y-5">
                                <div className="space-y-3">
                                    <p className="text-xs font-semibold text-foreground">
                                        {t('How it works in 3 simple steps', 'روکسی‌فایل در ۳ قدم ساده چطور کار می‌کند؟')}
                                    </p>
                                    <div className="grid gap-2 sm:grid-cols-3">
                                        {introSteps.map((item, idx) => {
                                            const active = introStep === idx;
                                            return (
                                                <button
                                                    key={item.titleEn}
                                                    type="button"
                                                    onClick={() => setIntroStep(idx as 0 | 1 | 2)}
                                                    aria-pressed={active}
                                                    className={
                                                        'flex cursor-pointer flex-col items-start gap-2 rounded-xl border p-3 text-start transition-colors ' +
                                                        (active
                                                            ? 'border-primary/45 bg-primary/8'
                                                            : 'border-border/75 bg-muted/15 hover:bg-accent/50')
                                                    }
                                                >
                                                    <IconBadge icon={item.icon} tone={item.tone} size="xs" />
                                                    <span className="text-xs font-semibold text-foreground">
                                                        {t(item.titleEn, item.titleFa)}
                                                    </span>
                                                </button>
                                            );
                                        })}
                                    </div>
                                    <p className="rounded-xl border border-border/70 bg-muted/20 p-3.5 text-xs leading-6 text-foreground/90">
                                        {t(introSteps[introStep].bodyEn, introSteps[introStep].bodyFa)}
                                    </p>
                                </div>

                                <div className="space-y-2.5">
                                    <div className="flex flex-wrap items-center justify-between gap-2">
                                        <p className="text-xs font-semibold text-foreground">
                                            {t('Your live setup checklist', 'وضعیت فعلی راه‌اندازی شما')}
                                        </p>
                                        <Button
                                            type="button"
                                            size="sm"
                                            variant="outline"
                                            className="h-7 gap-1.5 text-[11px]"
                                            onClick={() => window.dispatchEvent(new Event(OPEN_ONBOARDING_EVENT))}
                                        >
                                            <Sparkles className="size-3.5" aria-hidden="true" />
                                            {t('Open Quick start', 'باز کردن راهنمای شروع سریع')}
                                        </Button>
                                    </div>
                                    <div className="divide-y divide-border/60 rounded-xl border border-border/75 bg-background/60">
                                        {readinessItems.map((item) => (
                                            <div
                                                key={item.id}
                                                className="flex flex-wrap items-center justify-between gap-2 px-3.5 py-2.5 text-xs"
                                            >
                                                <span className="inline-flex min-w-0 items-center gap-2">
                                                    {item.done ? (
                                                        <CheckCircle2
                                                            className="size-4 shrink-0 text-emerald-600 dark:text-emerald-400"
                                                            aria-hidden="true"
                                                        />
                                                    ) : (
                                                        <Circle
                                                            className="size-4 shrink-0 text-muted-foreground"
                                                            aria-hidden="true"
                                                        />
                                                    )}
                                                    <span
                                                        className={
                                                            item.done
                                                                ? 'font-medium text-emerald-800 dark:text-emerald-200'
                                                                : 'text-foreground'
                                                        }
                                                    >
                                                        {t(item.labelEn, item.labelFa)}
                                                    </span>
                                                </span>
                                                <Button
                                                    type="button"
                                                    size="sm"
                                                    variant={item.done ? 'ghost' : 'outline'}
                                                    loading={item.loading}
                                                    className="h-7 px-2.5 text-[11px]"
                                                    onClick={item.onAction}
                                                >
                                                    {t(item.ctaEn, item.ctaFa)}
                                                </Button>
                                            </div>
                                        ))}
                                    </div>
                                </div>
                            </div>
                        )}

                        {activeSection === 'howto-telegram' && (
                            <div className="space-y-4">
                                <SegmentedControl
                                    aria-label={t('Sign-in method guide', 'روش ورود به تلگرام')}
                                    value={loginTab}
                                    onValueChange={(next) => {
                                        if (next === 'phone' || next === 'qr') setLoginTab(next);
                                    }}
                                    className="w-full sm:w-fit"
                                >
                                    <SegmentedControlItem value="phone" className="gap-1.5">
                                        <Smartphone className="size-3.5" aria-hidden="true" />
                                        {t('Phone code', 'کد تلگرام')}
                                    </SegmentedControlItem>
                                    <SegmentedControlItem value="qr" className="gap-1.5">
                                        <QrCode className="size-3.5" aria-hidden="true" />
                                        {t('Quick link', 'لینک سریع')}
                                    </SegmentedControlItem>
                                </SegmentedControl>

                                <ol className="space-y-2 rounded-xl border border-border/75 bg-muted/20 p-4 text-xs leading-6 text-foreground/90">
                                    {loginTab === 'phone' ? (
                                        <>
                                            <li>
                                                {t(
                                                    '1. Choose your country or enter its calling code, then enter your Telegram number. For Iran, you can include or omit the leading zero.',
                                                    '۱. کشور را انتخاب کنید یا پیش‌شماره را بنویسید، سپس شمارهٔ تلگرام را وارد کنید. برای ایران، شماره را با صفر اول یا بدون آن می‌توانید وارد کنید.',
                                                )}
                                            </li>
                                            <li>
                                                {t(
                                                    '2. Type the login code Telegram sends to your app.',
                                                    '۲. کدی که تلگرام داخل اپلیکیشن می‌فرستد را وارد کنید.',
                                                )}
                                            </li>
                                            <li>
                                                {t(
                                                    '3. If you have a two-step password, enter it — then click Create first Drive.',
                                                    '۳. اگر رمز دومرحله‌ای دارید وارد کنید و در قدم بعدی روی «ساخت اولین درایو» بزنید.',
                                                )}
                                            </li>
                                        </>
                                    ) : (
                                        <>
                                            <li>
                                                {t(
                                                    '1. Tap "Create login link" inside Quick start.',
                                                    '۱. داخل «شروع سریع» روی «ساخت لینک ورود» بزنید.',
                                                )}
                                            </li>
                                            <li>
                                                {t(
                                                    '2. Scan the QR or open the link in Telegram to approve sign-in. Keep the link private.',
                                                    '۲. برای تأیید ورود، QR را اسکن کنید یا لینک را در تلگرام باز کنید. لینک را به کسی ندهید.',
                                                )}
                                            </li>
                                            <li>
                                                {t(
                                                    '3. Select "Check approval" to finish. The QR and link refresh automatically when they expire. Copy the new link if needed.',
                                                    '۳. «بررسی تأیید» را بزنید. بعد از انقضا، QR و لینک خودکار تازه می‌شوند. در صورت نیاز لینک تازه را دوباره کپی کنید.',
                                                )}
                                            </li>
                                        </>
                                    )}
                                </ol>

                                <div className="flex flex-wrap items-center gap-2">
                                    <Button
                                        type="button"
                                        size="sm"
                                        onClick={() => window.dispatchEvent(new Event(OPEN_ONBOARDING_EVENT))}
                                    >
                                        <Sparkles className="size-3.5" aria-hidden="true" />
                                        {t('Open Quick start', 'باز کردن راهنمای شروع سریع')}
                                    </Button>
                                    <Link
                                        href="/account?section=connections"
                                        className="inline-flex h-8 items-center rounded-lg border border-border bg-background px-3 text-xs font-medium hover:bg-accent"
                                    >
                                        {t('Manage connections', 'مدیریت اتصال‌ها')}
                                    </Link>
                                </div>
                            </div>
                        )}

                        {activeSection === 'howto-upload' && (
                            <div className="space-y-4">
                                <OnboardingTutorialClip mode="upload" locale={locale} />
                                <ol className="space-y-2 rounded-xl border border-border/75 bg-muted/20 p-4 text-xs leading-6 text-foreground/90">
                                    <li>
                                        {t(
                                            '1. Click Upload in Files (or drag any file straight onto the Files page).',
                                            '۱. روی «بارگذاری» در فایل‌ها بزنید یا هر فایلی را مستقیم روی صفحه بکشید و رها کنید.',
                                        )}
                                    </li>
                                    <li>
                                        {t(
                                            '2. Pick your Drive card visually — your default Drive is already selected.',
                                            '۲. کارت درایو مورد نظرتان را انتخاب کنید؛ درایو پیش‌فرض از قبل انتخاب شده است.',
                                        )}
                                    </li>
                                    <li>
                                        {t(
                                            '3. Keep working! Progress sits calmly in the bottom Transfers bar until Telegram confirms it.',
                                            '۳. به کارتان ادامه دهید! پیشرفت خیلی آرام در نوار «انتقال‌ها» پایین صفحه دیده می‌شود تا تلگرام آن را تأیید کند.',
                                        )}
                                    </li>
                                </ol>
                                <div className="flex flex-wrap items-center gap-2">
                                    <Button
                                        type="button"
                                        size="sm"
                                        onClick={() => window.dispatchEvent(new Event('roxifile:open-upload'))}
                                    >
                                        <UploadCloud className="size-3.5" aria-hidden="true" />
                                        {t('Upload a file now', 'همین الان فایل آپلود کن')}
                                    </Button>
                                    <Button
                                        type="button"
                                        size="sm"
                                        variant="outline"
                                        loading={pendingKey === 'goto-files'}
                                        onClick={() => visit('goto-files', '/files')}
                                    >
                                        {t('Go to My files', 'رفتن به فایل‌های من')}
                                    </Button>
                                </div>
                            </div>
                        )}

                        {activeSection === 'howto-music' && (
                            <div className="space-y-4">
                                <OnboardingTutorialClip mode="music" locale={locale} />
                                <SegmentedControl
                                    aria-label={t('Music setup method', 'روش افزودن موسیقی')}
                                    value={musicTab}
                                    onValueChange={(next) => {
                                        if (next === 'sync' || next === 'upload') setMusicTab(next);
                                    }}
                                    className="w-full sm:w-fit"
                                >
                                    <SegmentedControlItem value="sync" className="gap-1.5">
                                        <Radio className="size-3.5" aria-hidden="true" />
                                        {t('Sync Telegram channel', 'همگام‌سازی کانال تلگرام')}
                                    </SegmentedControlItem>
                                    <SegmentedControlItem value="upload" className="gap-1.5">
                                        <Upload className="size-3.5" aria-hidden="true" />
                                        {t('Upload audio file', 'آپلود و افزودن فایل صوتی')}
                                    </SegmentedControlItem>
                                </SegmentedControl>

                                <ol className="space-y-2 rounded-xl border border-border/75 bg-muted/20 p-4 text-xs leading-6 text-foreground/90">
                                    {musicTab === 'sync' ? (
                                        <>
                                            <li>
                                                {t(
                                                    '1. Open Music and click "Telegram sync".',
                                                    '۱. وارد بخش موسیقی شوید و روی «همگام‌سازی تلگرام» بزنید.',
                                                )}
                                            </li>
                                            <li>
                                                {t(
                                                    '2. RoxiFile keeps loading your channels automatically in the background — just type the name or @handle to find yours.',
                                                    '۲. بقیه کانال‌هایتان خودکار در پس‌زمینه لود می‌شوند؛ کافی است نام یا @آیدی کانال را جست‌وجو کنید.',
                                                )}
                                            </li>
                                            <li>
                                                {t(
                                                    '3. Check the channel and click Sync. Songs appear ready to stream without downloading them first.',
                                                    '۳. کانال را تیک بزنید و همگام‌سازی را شروع کنید تا آهنگ‌ها بدون نیاز به دانلود قبلی پخش شوند.',
                                                )}
                                            </li>
                                        </>
                                    ) : (
                                        <>
                                            <li>
                                                {t(
                                                    '1. Upload your MP3 or audio file inside Files.',
                                                    '۱. فایل صوتی یا MP3 خود را در بخش «فایل‌ها» آپلود کنید.',
                                                )}
                                            </li>
                                            <li>
                                                {t(
                                                    '2. Open Music and click "Add audio file".',
                                                    '۲. به بخش «موسیقی» بروید و روی «افزودن فایل صوتی» بزنید.',
                                                )}
                                            </li>
                                            <li>
                                                {t(
                                                    '3. Pick your file from the list, add a title or artist if you like, and save.',
                                                    '۳. فایل را از فهرست انتخاب کنید، اگر دوست داشتید نام و خواننده را بنویسید و ذخیره کنید.',
                                                )}
                                            </li>
                                        </>
                                    )}
                                </ol>

                                <div className="flex flex-wrap items-center gap-2">
                                    <Button
                                        type="button"
                                        size="sm"
                                        loading={pendingKey === 'music-sync'}
                                        onClick={() => visit('music-sync', '/music?action=sync')}
                                    >
                                        <Radio className="size-3.5" aria-hidden="true" />
                                        {t('Sync a music channel', 'همگام‌سازی کانال موسیقی')}
                                    </Button>
                                    <Button
                                        type="button"
                                        size="sm"
                                        variant="outline"
                                        onClick={() => window.dispatchEvent(new Event('roxifile:open-upload'))}
                                    >
                                        <UploadCloud className="size-3.5" aria-hidden="true" />
                                        {t('Upload audio file', 'آپلود فایل صوتی')}
                                    </Button>
                                    <Button
                                        type="button"
                                        size="sm"
                                        variant="ghost"
                                        loading={pendingKey === 'music-add'}
                                        onClick={() => visit('music-add', '/music?action=add-audio')}
                                    >
                                        {t('Add existing audio', 'افزودن از فایل‌های آپلودشده')}
                                    </Button>
                                </div>
                            </div>
                        )}

                        {activeSection === 'howto-devices' && (
                            <div className="space-y-4">
                                <SegmentedControl
                                    aria-label={t('Mesh guide mode', 'بخش آموزش Mesh')}
                                    value={devicesTab}
                                    onValueChange={(next) => {
                                        if (next === 'pair' || next === 'copy') setDevicesTab(next);
                                    }}
                                    className="w-full sm:w-fit"
                                >
                                    <SegmentedControlItem value="pair" className="gap-1.5">
                                        <QrCode className="size-3.5" aria-hidden="true" />
                                        {t('Pair a device (QR)', 'جفت‌سازی با QR')}
                                    </SegmentedControlItem>
                                    <SegmentedControlItem value="copy" className="gap-1.5">
                                        <ArrowLeftRight className="size-3.5" aria-hidden="true" />
                                        {t('Telegram ↔ Mesh copy', 'کپی بین تلگرام و Mesh')}
                                    </SegmentedControlItem>
                                </SegmentedControl>

                                <ol className="space-y-2 rounded-xl border border-border/75 bg-muted/20 p-4 text-xs leading-6 text-foreground/90">
                                    {devicesTab === 'pair' ? (
                                        <>
                                            <li>
                                                {t(
                                                    '1. Open Storage network and click "Pair new device".',
                                                    '۱. وارد «شبکه ذخیره‌سازی» شوید و روی «جفت‌سازی دستگاه جدید» بزنید.',
                                                )}
                                            </li>
                                            <li>
                                                {t(
                                                    '2. Scan the QR code with the RoxiFile app on your phone or other computer.',
                                                    '۲. کد QR نمایش داده‌شده را با برنامه روکسی‌فایل روی گوشی یا کامپیوتر دوم اسکن کنید.',
                                                )}
                                            </li>
                                            <li>
                                                {t(
                                                    '3. Choose which folder to share and toggle Read, Write, or Delete permissions whenever you like.',
                                                    '۳. مشخص کنید کدام پوشه در دسترس باشد و مجوز خواندن، نوشتن یا حذف را هر وقت خواستید تغییر دهید.',
                                                )}
                                            </li>
                                        </>
                                    ) : (
                                        <>
                                            <li>
                                                {t(
                                                    '1. Go to Storage network → Transfers tab.',
                                                    '۱. به «شبکه ذخیره‌سازی» و سپس تب «انتقال‌ها» بروید.',
                                                )}
                                            </li>
                                            <li>
                                                {t(
                                                    '2. Pick the direction: Telegram → Mesh (save to your device) or Mesh → Telegram (back up a file).',
                                                    '۲. جهت را انتخاب کنید: تلگرام به Mesh (ذخیره روی دستگاه) یا Mesh به تلگرام (پشتیبان‌گیری).',
                                                )}
                                            </li>
                                            <li>
                                                {t(
                                                    '3. Start the copy. If the connection drops or restarts, RoxiFile checks what arrived and continues safely.',
                                                    '۳. انتقال را شروع کنید. اگر اتصال قطع شود یا برنامه ری‌استارت شود، از ادامهٔ بخش تأییدشده دنبال می‌شود.',
                                                )}
                                            </li>
                                        </>
                                    )}
                                </ol>
                                <div className="flex flex-wrap items-center gap-2">
                                    <Button
                                        type="button"
                                        size="sm"
                                        loading={pendingKey === 'mesh-pair'}
                                        onClick={() => visit('mesh-pair', '/storage-network?action=pair')}
                                    >
                                        <QrCode className="size-3.5" aria-hidden="true" />
                                        {t('Pair a device', 'جفت‌سازی دستگاه')}
                                    </Button>
                                    <Button
                                        type="button"
                                        size="sm"
                                        variant="outline"
                                        loading={pendingKey === 'mesh-network'}
                                        onClick={() => visit('mesh-network', '/storage-network')}
                                    >
                                        {t('Open Storage network', 'باز کردن شبکه ذخیره‌سازی')}
                                    </Button>
                                </div>
                            </div>
                        )}

                        {activeSection === 'faq' && (
                            <div className="divide-y divide-border/70 rounded-xl border border-border/75">
                                {HELP_FAQS.map((item) => {
                                    const expanded = openFaqId === item.id;
                                    return (
                                        <div key={item.id}>
                                            <button
                                                type="button"
                                                data-help-faq={item.id}
                                                aria-expanded={expanded}
                                                onClick={() => setOpenFaqId(expanded ? null : item.id)}
                                                className="flex w-full cursor-pointer items-center justify-between gap-3 px-4 py-3 text-start text-xs font-semibold text-foreground hover:bg-muted/30"
                                            >
                                                <span>{t(item.questionEn, item.questionFa)}</span>
                                                <ChevronDown
                                                    className={
                                                        'size-4 shrink-0 text-muted-foreground transition-transform ' +
                                                        (expanded ? 'rotate-180' : '')
                                                    }
                                                    aria-hidden="true"
                                                />
                                            </button>
                                            {expanded && (
                                                <p className="border-t border-border/50 bg-muted/15 px-4 py-3 text-xs leading-7 text-muted-foreground">
                                                    {t(item.answerEn, item.answerFa)}
                                                </p>
                                            )}
                                        </div>
                                    );
                                })}
                            </div>
                        )}

                        <div className="flex flex-wrap items-center justify-between gap-2 border-t border-border/60 pt-4">
                            {prev ? (
                                <Button
                                    type="button"
                                    size="sm"
                                    variant="outline"
                                    className="gap-1.5 text-xs"
                                    onClick={() => selectSection(prev.id)}
                                >
                                    <PrevIcon className="size-3.5" aria-hidden="true" />
                                    {t(prev.titleEn, prev.titleFa)}
                                </Button>
                            ) : (
                                <span />
                            )}
                            {next && (
                                <Button
                                    type="button"
                                    size="sm"
                                    variant="outline"
                                    className="gap-1.5 text-xs"
                                    onClick={() => selectSection(next.id)}
                                >
                                    {t(next.titleEn, next.titleFa)}
                                    <NextIcon className="size-3.5" aria-hidden="true" />
                                </Button>
                            )}
                        </div>
                    </article>
                </div>
            </div>
        </main>
    );
}
