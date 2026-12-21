export type HelpGroupId = 'overview' | 'introduction' | 'howto';

export type HelpSectionId =
    | 'product'
    | 'mesh'
    | 'introduction'
    | 'howto-telegram'
    | 'howto-upload'
    | 'howto-music'
    | 'howto-devices'
    | 'faq';

export type HelpSectionMeta = {
    id: HelpSectionId;
    group: HelpGroupId;
    titleEn: string;
    titleFa: string;
    summaryEn: string;
    summaryFa: string;
    keywords: readonly string[];
};

export type HelpFaqItem = {
    id: string;
    questionEn: string;
    questionFa: string;
    answerEn: string;
    answerFa: string;
    keywords: readonly string[];
};

export const HELP_GROUPS: readonly { id: HelpGroupId; titleEn: string; titleFa: string }[] = [
    { id: 'overview', titleEn: 'Product Overview', titleFa: 'معرفی محصول' },
    { id: 'introduction', titleEn: 'Introduction', titleFa: 'آشنایی اولیه (Introduction)' },
    { id: 'howto', titleEn: 'How to use', titleFa: 'آموزش استفاده (How to use)' },
];

export const HELP_SECTIONS: readonly HelpSectionMeta[] = [
    {
        id: 'product',
        group: 'overview',
        titleEn: 'What is RoxiFile?',
        titleFa: 'روکسی‌فایل چیست؟',
        summaryEn: 'A simple, friendly personal space for your files, music, photos, and devices powered by Telegram.',
        summaryFa: 'یک فضای شخصی و ساده برای فایل‌ها، موسیقی، عکس‌ها و دستگاه‌های شما با تکیه بر تلگرام خودتان.',
        keywords: ['roxifile', 'overview', 'product', 'about', 'معرفی', 'محصول', 'روکسی', 'فایل', 'گالری', 'موزیک'],
    },
    {
        id: 'mesh',
        group: 'overview',
        titleEn: 'What is Storage Mesh?',
        titleFa: 'شبکه Mesh چیست؟',
        summaryEn:
            'Connect your phone, laptop, and desktop directly to share folders and copy files — no flash drive needed.',
        summaryFa:
            'گوشی، لپ‌تاپ و کامپیوتر خودتان را مستقیم به هم وصل کنید تا بدون فلش یا چت، پوشه‌ها و فایل‌ها را جابه‌جا کنید.',
        keywords: [
            'mesh',
            'network',
            'lan',
            'p2p',
            'relay',
            'devices',
            'direct',
            'شبکه',
            'مش',
            'مستقیم',
            'دستگاه',
            'انتقال',
        ],
    },
    {
        id: 'introduction',
        group: 'introduction',
        titleEn: 'Getting started checklist',
        titleFa: 'چک‌لیست شروع سریع',
        summaryEn: 'Understand how Telegram storage works and check which setup steps you have already completed.',
        summaryFa: 'ببینید ذخیره‌سازی تلگرام چطور کار می‌کند و کدام قدم‌های راه‌اندازی شما انجام شده است.',
        keywords: ['intro', 'introduction', 'start', 'checklist', 'ready', 'شروع', 'آشنایی', 'چک لیست', 'آماده'],
    },
    {
        id: 'howto-telegram',
        group: 'howto',
        titleEn: 'Connect Telegram & Drive',
        titleFa: 'اتصال تلگرام و ساخت درایو',
        summaryEn: 'Sign in with a phone code or quick link and create a private channel to keep files neat.',
        summaryFa: 'با کد ورود یا لینک سریع وارد تلگرام شوید و یک کانال خصوصی برای نگه‌داری مرتب فایل‌ها بسازید.',
        keywords: ['telegram', 'login', 'qr', 'code', 'drive', 'channel', 'saved', 'تلگرام', 'درایو', 'کانال', 'ورود'],
    },
    {
        id: 'howto-upload',
        group: 'howto',
        titleEn: 'Upload & organize files',
        titleFa: 'آپلود و مرتب‌سازی فایل‌ها',
        summaryEn: 'Watch a short walkthrough, drag & drop files or folders, and follow calm progress in Transfers.',
        summaryFa: 'آموزش کوتاه را ببینید، فایل‌ها را بکشید و رها کنید و پیشرفت آرام آن را در نوار پایین ببینید.',
        keywords: ['upload', 'drop', 'folder', 'transfer', 'resume', 'آپلود', 'بارگذاری', 'پوشه', 'انتقال', 'ادامه'],
    },
    {
        id: 'howto-music',
        group: 'howto',
        titleEn: 'Music channels & audio',
        titleFa: 'موسیقی و همگام‌سازی کانال',
        summaryEn: 'Sync any Telegram music channel automatically or add your own MP3 files to stream online.',
        summaryFa: 'کانال‌های موسیقی تلگرام را خودکار همگام‌سازی کنید یا فایل صوتی خودتان را برای پخش آنلاین اضافه کنید.',
        keywords: [
            'music',
            'audio',
            'mp3',
            'sync',
            'channel',
            'search',
            'playlist',
            'موزیک',
            'موسیقی',
            'کانال',
            'آهنگ',
        ],
    },
    {
        id: 'howto-devices',
        group: 'howto',
        titleEn: 'Mesh pairing & transfers',
        titleFa: 'جفت‌سازی Mesh و انتقال فایل',
        summaryEn: 'Pair devices with a QR code, grant folder access, and copy files between Mesh and Telegram.',
        summaryFa: 'دستگاه‌ها را با کد QR جفت کنید، دسترسی پوشه بدهید و فایل‌ها را بین Mesh و تلگرام کپی کنید.',
        keywords: [
            'mesh',
            'device',
            'phone',
            'computer',
            'qr',
            'pair',
            'copy',
            'transfer',
            'دستگاه',
            'گوشی',
            'کامپیوتر',
            'جفت',
            'انتقال',
        ],
    },
    {
        id: 'faq',
        group: 'howto',
        titleEn: 'Common questions',
        titleFa: 'سوال‌های پرتکرار',
        summaryEn: 'Simple everyday answers about privacy, internet drops, Mesh connections, and music search.',
        summaryFa: 'پاسخ‌های کوتاه و ساده درباره حریم خصوصی، قطع اینترنت، اتصال Mesh و جست‌وجوی کانال.',
        keywords: [
            'faq',
            'question',
            'help',
            'privacy',
            'safe',
            'offline',
            'سوال',
            'پرتکرار',
            'امنیت',
            'خصوصی',
            'اینترنت',
        ],
    },
];

export const HELP_FAQS: readonly HelpFaqItem[] = [
    {
        id: 'where-files-live',
        questionEn: 'Where are my files actually stored?',
        questionFa: 'فایل‌های من دقیقاً کجا ذخیره می‌شوند؟',
        answerEn:
            'Your files stay inside your own Telegram account — either in a private channel created just for you or in your Saved Messages. RoxiFile simply gives you a clean, organized view to browse, search, and play them.',
        answerFa:
            'فایل‌ها داخل حساب تلگرام خودتان می‌مانند؛ در یک کانال خصوصی که فقط خودتان می‌بینید یا در بخش پیام‌های ذخیره‌شده. روکسی‌فایل فقط ظاهر ساده و مرتب برای پیدا کردن، جست‌وجو و پخش آن‌ها می‌سازد.',
        keywords: ['storage', 'where', 'telegram', 'private', 'ذخیره', 'کجا', 'تلگرام', 'خصوصی'],
    },
    {
        id: 'mesh-direct-vs-relay',
        questionEn: 'How does Storage Mesh connect my devices if they are not on the same Wi-Fi?',
        questionFa: 'اگر گوشی و کامپیوتر روی یک وای‌فای نباشند، شبکه Mesh چطور وصل می‌شود؟',
        answerEn:
            'When both devices share the same Wi-Fi, Mesh sends files locally at full home-network speed. If they are on different networks, it tries a direct device-to-device connection first; if a strict firewall blocks that, it switches safely through an automatic relay so your file still arrives.',
        answerFa:
            'وقتی هر دو دستگاه روی یک وای‌فای باشند، فایل‌ها مستقیم و با سرعت بالای شبکه خانگی منتقل می‌شوند. اگر روی دو اینترنت جدا باشند، ابتدا اتصال مستقیم بین دو دستگاه امتحان می‌شود و اگر اینترنت محدود باشد، به‌طور خودکار از مسیر کمکی امن (Relay) رد می‌شود تا انتقال متوقف نشود.',
        keywords: ['mesh', 'wifi', 'lan', 'relay', 'direct', 'p2p', 'شبکه', 'مش', 'وای‌فای', 'اینترنت', 'مستقیم'],
    },
    {
        id: 'internet-drop',
        questionEn: 'What happens if my internet disconnects during an upload?',
        questionFa: 'اگر وسط آپلود اینترنت قطع شود چه می‌شود؟',
        answerEn:
            'Don’t worry — you won’t need to start from scratch. Once your connection comes back, open the bottom Transfers bar and select the exact same file again if asked, and RoxiFile will continue from where it stopped.',
        answerFa:
            'نگران نباشید؛ لازم نیست از صفر شروع کنید. بعد از وصل شدن اینترنت، از نوار پایین «انتقال‌ها» اگر نیاز بود همان فایل را دوباره انتخاب کنید تا ارسال از ادامه انجام شود.',
        keywords: ['internet', 'drop', 'disconnect', 'resume', 'upload', 'اینترنت', 'قطع', 'ادامه', 'آپلود'],
    },
    {
        id: 'channel-not-found',
        questionEn: 'Why don’t I see my Telegram music channel right away when searching?',
        questionFa: 'چرا وقتی اسم کانال موسیقی را می‌نویسم ممکن است اولش پیدا نشود؟',
        answerEn:
            'If you have many Telegram chats, RoxiFile keeps loading the remaining channels automatically in the background as soon as you open Telegram sync. Just wait a moment while it searches, or type the exact @channel_name.',
        answerFa:
            'اگر تعداد چت‌های تلگرام شما زیاد است، روکسی‌فایل بقیه کانال‌ها را به‌صورت خودکار در پس‌زمینه لود می‌کند تا جست‌وجو کامل شود. کافی است چند لحظه صبر کنید یا @آیدی دقیق کانال را بنویسید.',
        keywords: ['music', 'channel', 'search', 'load', 'کانال', 'جستجو', 'موسیقی', 'لود'],
    },
    {
        id: 'mp3-in-music',
        questionEn: 'I uploaded an MP3 to Files. Why isn’t it in Music yet?',
        questionFa: 'یک فایل MP3 در بخش فایل‌ها آپلود کردم؛ چطور در موسیقی نمایش داده شود؟',
        answerEn:
            'Open the Music page, click "Add audio file", and pick your uploaded song from the dropdown list. You can also give it a clean title or artist name before saving.',
        answerFa:
            'وارد بخش «موسیقی» شوید، روی «افزودن فایل صوتی» بزنید و فایل آپلودشده را از فهرست انتخاب کنید. می‌توانید نام یا خواننده را هم همان‌جا مرتب کنید.',
        keywords: ['mp3', 'music', 'add', 'audio', 'upload', 'آپلود', 'فایل صوتی', 'موسیقی'],
    },
    {
        id: 'who-can-see',
        questionEn: 'Can other people see the private channel Drive RoxiFile creates?',
        questionFa: 'آیا دیگران می‌توانند کانال خصوصی روکسی‌فایل را ببینند؟',
        answerEn:
            'No. A personal Drive created from your own Telegram account is a private channel with only you inside it. Nothing is shared unless you actively create a share link.',
        answerFa:
            'خیر. درایو شخصی شما یک کانال کاملاً خصوصی داخل تلگرام خودتان است و کسی به آن دسترسی ندارد، مگر اینکه خودتان آگاهانه لینک اشتراک‌گذاری بسازید.',
        keywords: ['privacy', 'channel', 'share', 'safe', 'حریم', 'خصوصی', 'کانال', 'امنیت'],
    },
    {
        id: 'offline-files',
        questionEn: 'How do I open files when my internet is disconnected?',
        questionFa: 'چطور وقتی اینترنت قطع است فایل‌هایم را باز کنم؟',
        answerEn:
            'Open Offline copies from any file menu and press Pin offline once. Saved files appear in the Offline page on the sidebar, where you can preview images, PDFs, audio, video, or text directly without internet.',
        answerFa:
            'از منوی هر فایل روی «نسخه‌های آفلاین» بزنید و یک‌بار «ذخیره برای آفلاین» را فشار دهید. فایل‌های ذخیره‌شده در صفحهٔ «آفلاین» سایدبار نمایش داده می‌شوند و حتی بدون اینترنت می‌توانید پیش‌نمایش آن‌ها را مستقیم باز کنید.',
        keywords: ['offline', 'no internet', 'saved', 'preview', 'آفلاین', 'بدون اینترنت', 'ذخیره', 'پیش‌نمایش'],
    },
    {
        id: 'storage-limit',
        questionEn: 'Do I have to delete old Telegram messages to use RoxiFile?',
        questionFa: 'آیا برای استفاده از روکسی‌فایل لازم است پیام‌های قبلی تلگرام را پاک کنم؟',
        answerEn:
            'No! RoxiFile never touches or deletes your ordinary chats. It works nicely alongside everything you already have in Telegram.',
        answerFa:
            'اصلاً! روکسی‌فایل به چت‌های معمولی شما دست نمی‌زند و هیچ پیامی را پاک نمی‌کند؛ همه‌چیز در کنار تلگرام فعلی‌تان کار می‌کند.',
        keywords: ['delete', 'chats', 'safe', 'پاک', 'چت', 'پیام'],
    },
];

export function resolveHelpSection(url: string): HelpSectionId {
    const queryString = url.split('#')[0].split('?')[1] ?? '';
    const raw = new URLSearchParams(queryString).get('section');
    if (HELP_SECTIONS.some((section) => section.id === raw)) {
        return raw as HelpSectionId;
    }
    return 'product';
}

export function adjacentHelpSections(id: HelpSectionId): {
    prev: HelpSectionMeta | null;
    next: HelpSectionMeta | null;
} {
    const index = HELP_SECTIONS.findIndex((section) => section.id === id);
    if (index < 0) return { prev: null, next: HELP_SECTIONS[0] ?? null };
    return {
        prev: index > 0 ? HELP_SECTIONS[index - 1] : null,
        next: index < HELP_SECTIONS.length - 1 ? HELP_SECTIONS[index + 1] : null,
    };
}

export type HelpSearchHit = { kind: 'section'; section: HelpSectionMeta } | { kind: 'faq'; faq: HelpFaqItem };

export function searchHelpTopics(query: string, locale: 'en' | 'fa'): HelpSearchHit[] {
    const normalized = query.trim().toLowerCase();
    if (!normalized) return [];
    const tokens = normalized.split(/\s+/).filter(Boolean);
    const hits: HelpSearchHit[] = [];
    for (const section of HELP_SECTIONS) {
        const haystack = [
            locale === 'fa' ? section.titleFa : section.titleEn,
            locale === 'fa' ? section.summaryFa : section.summaryEn,
            section.titleEn,
            section.titleFa,
            ...section.keywords,
        ]
            .join(' ')
            .toLowerCase();
        if (tokens.every((token) => haystack.includes(token))) {
            hits.push({ kind: 'section', section });
        }
    }
    for (const faq of HELP_FAQS) {
        const haystack = [faq.questionEn, faq.questionFa, faq.answerEn, faq.answerFa, ...faq.keywords]
            .join(' ')
            .toLowerCase();
        if (tokens.every((token) => haystack.includes(token))) {
            hits.push({ kind: 'faq', faq });
        }
    }
    return hits;
}
