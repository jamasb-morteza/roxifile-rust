import type { Locale } from './catalog-ui';

export interface BilingualText {
    en: string;
    fa: string;
}

export interface TrustBoundaryRow {
    id: string;
    category: BilingualText;
    whereStored: BilingualText;
    visibility: BilingualText;
}

export const TRUST_GUIDING_PRINCIPLE: BilingualText = {
    en: 'Do not ask users for blind trust; make privacy verifiable and keep every optional share strictly opt-in.',
    fa: 'پیش‌فرض همه چیز خصوصی است. هر زمان خودت خواستی، فقط برای قابلیت‌هایی که انتخاب می‌کنی و فقط در حد نیاز، اجازه می‌دهی — و هر لحظه می‌توانی آن اجازه را پس بگیری.',
};

export const TRUST_BOUNDARY_ROWS: readonly TrustBoundaryRow[] = [
    {
        id: 'protected-files',
        category: {
            en: 'Protected files (ROXIF001 contents & metadata)',
            fa: 'فایل‌های محافظت‌شده (محتوا و فرادادهٔ ROXIF001)',
        },
        whereStored: {
            en: 'Underlying storage provider (ciphertext only) + opaque DB reference',
            fa: 'ارائه‌دهندهٔ ذخیره‌سازی (فقط متن رمزشده) + مرجع مبهم در دیتابیس',
        },
        visibility: {
            en: 'Cannot read contents, filename, MIME, tags, or description. Password, vault root key, and private device keys never leave the browser.',
            fa: 'محتوا، نام فایل، MIME، برچسب‌ها و توضیحات قابل خواندن نیستند. رمز، کلید ریشهٔ Vault و کلیدهای خصوصی دستگاه هرگز از مرورگر خارج نمی‌شوند.',
        },
    },
    {
        id: 'standard-files',
        category: {
            en: 'Standard (non-protected) files & catalog metadata',
            fa: 'فایل‌های معمولی (رمزنشده) و فرادادهٔ کاتالوگ',
        },
        whereStored: {
            en: 'Underlying storage provider + PostgreSQL',
            fa: 'ارائه‌دهندهٔ ذخیره‌سازی + PostgreSQL',
        },
        visibility: {
            en: 'Technically readable by the server and provider as required for server search, previews, Music indexing, and playback.',
            fa: 'برای جستجوی سرور، پیش‌نمایش، نمایه‌سازی موزیک و پخش، به‌صورت فنی برای سرور و ارائه‌دهنده قابل خواندن است.',
        },
    },
    {
        id: 'recovery-kit',
        category: {
            en: 'Vault Recovery Kit (roxifile-recovery-v1)',
            fa: 'کیت بازیابی Vault (roxifile-recovery-v1)',
        },
        whereStored: {
            en: 'User-held portable JSON downloaded locally',
            fa: 'فایل JSON قابل حمل که نزد کاربر ذخیره می‌شود',
        },
        visibility: {
            en: 'Never stored in plaintext on the server. If you lose both your Vault password and Recovery Kit, even RoxiFile cannot recover encrypted files.',
            fa: 'هرگز به‌صورت متن ساده روی سرور ذخیره نمی‌شود. اگر هم رمز Vault و هم کیت بازیابی را از دست بدهید، حتی RoxiFile هم نمی‌تواند فایل‌های رمزشده را بازیابی کند.',
        },
    },
    {
        id: 'admin-audit',
        category: {
            en: 'Admin & security operations',
            fa: 'عملیات مدیریتی و امنیتی',
        },
        whereStored: {
            en: 'account_security_audit_logs (PostgreSQL)',
            fa: 'account_security_audit_logs (PostgreSQL)',
        },
        visibility: {
            en: 'Role-gated, current-password confirmed, and logged; administrators have no direct access to client encryption keys.',
            fa: 'محدود به نقش مدیر، نیازمند تأیید رمز فعلی و ثبت‌شده در گزارش؛ مدیران هیچ دسترسی مستقیمی به کلیدهای رمزنگاری کلاینت ندارند.',
        },
    },
    {
        id: 'web-delivery',
        category: {
            en: 'Web application code delivery',
            fa: 'تحویل کد برنامهٔ وب',
        },
        whereStored: {
            en: 'Delivered by the RoxiFile web server',
            fa: 'از طریق وب‌سرور RoxiFile ارسال می‌شود',
        },
        visibility: {
            en: 'Inherent web-app trust boundary: mitigate through auditable client crypto, independent security review, self-hosting, and future signed native releases.',
            fa: 'محدودیت ذاتی برنامه‌های وب: با رمزنگاری قابل ممیزی کلاینت، بررسی امنیتی مستقل، میزبانی شخصی (Self-Hosting) و نسخه‌های امضاشدهٔ آینده کاهش می‌یابد.',
        },
    },
];

export const OPEN_TRUST_LIMITATIONS: readonly BilingualText[] = [
    {
        en: 'Independent third-party cryptographic review of ROXIF001 and web/API penetration testing have not yet been completed.',
        fa: 'بررسی رمزنگاری مستقل توسط شخص ثالث روی ROXIF001 و تست نفوذ وب/API هنوز انجام نشده است.',
    },
    {
        en: 'Connected personal MTProto sessions are encrypted at rest with the server APP_KEY (not zero-knowledge while active) because the runtime executes Telegram RPCs on your behalf.',
        fa: 'نشست‌های متصل MTProto شخصی با APP_KEY سرور در حالت سکون رمزنگاری می‌شوند (در حین فعالیت zero-knowledge نیستند) چون سرور باید از طرف شما درخواست‌های تلگرام را اجرا کند.',
    },
    {
        en: 'Live external S3/R2/MinIO bucket QA, multi-browser Firefox/Safari offline reload QA, and physical multi-host Mesh WAN tests remain open release gates.',
        fa: 'آزمون زندهٔ باکت خارجی S3/R2/MinIO، بررسی آفلاین چندمرورگرهٔ Firefox/Safari و آزمون فیزیکی Mesh در WAN هنوز به‌عنوان دروازهٔ انتشار باز هستند.',
    },
];

export type ProtectionBadgeMode = 'protected' | 'standard' | 'standard-folder';

export function protectionBadgeCopy(mode: ProtectionBadgeMode, locale: Locale): { label: string; title: string } {
    if (mode === 'protected') {
        return locale === 'fa'
            ? {
                  label: 'محافظت‌شده (E2EE)',
                  title: 'رمزنگاری سرتاسری ROXIF001؛ سرور محتوا یا فراداده را نمی‌خواند.',
              }
            : {
                  label: 'Protected (E2EE)',
                  title: 'End-to-end encrypted ROXIF001; server cannot read contents or metadata.',
              };
    }
    if (mode === 'standard-folder') {
        return locale === 'fa'
            ? {
                  label: 'معمولی',
                  title: 'نام و ساختار پوشه برای سرور قابل جستجو است؛ فایل‌های آپلودشده داخل آن می‌توانند محافظت‌شده باشند.',
              }
            : {
                  label: 'Standard',
                  title: 'Folder metadata is server-searchable; files uploaded inside can still use Protected (ROXIF001) mode.',
              };
    }
    return locale === 'fa'
        ? {
              label: 'معمولی',
              title: 'قابل جستجو و پیش‌نمایش در سرور (رمزنگاری‌نشده توسط Vault).',
          }
        : {
              label: 'Standard',
              title: 'Server-searchable and previewable (not encrypted with Private Vault).',
          };
}

export function vaultIrreversibleLossCopy(locale: Locale): string {
    return locale === 'fa'
        ? 'هشدار بازیابی‌ناپذیری: اگر هم رمز Vault و هم کیت بازیابی (roxifile-recovery-v1) را از دست بدهید، حتی RoxiFile هم نمی‌تواند فایل‌های محافظت‌شده را بازیابی کند.'
        : 'Irreversible loss warning: if you lose both your Vault password and Recovery Kit (roxifile-recovery-v1), even RoxiFile cannot recover your Protected files.';
}

export const TELEGRAM_SESSION_DEVICE_NAME = 'RoxiFile Web';

export type TelegramConnectionTierId = 'managed' | 'bot' | 'personal';

export interface TelegramConnectionTier {
    id: TelegramConnectionTierId;
    order: 1 | 2 | 3;
    title: BilingualText;
    badge: BilingualText;
    description: BilingualText;
}

export const TELEGRAM_CONNECTION_TIERS: readonly TelegramConnectionTier[] = [
    {
        id: 'managed',
        order: 1,
        title: {
            en: 'Managed Telegram (Quick Drive / Private Channel Drive)',
            fa: 'تلگرام مدیریت‌شده (درایو سریع / کانال خصوصی)',
        },
        badge: {
            en: 'Tier 1 · Lowest access',
            fa: 'سطح ۱ · کمترین دسترسی',
        },
        description: {
            en: 'No phone number, OTP code, or 2FA password required. Uses ROXI-MTG service storage instead of logging into your personal Telegram account.',
            fa: 'نیازی به شماره تلفن، کد تأیید یا رمز دومرحله‌ای ندارد. به‌جای ورود به حساب شخصی شما از سرویس ROXI-MTG استفاده می‌کند.',
        },
    },
    {
        id: 'bot',
        order: 2,
        title: {
            en: 'Personal Bot Token (@BotFather)',
            fa: 'توکن ربات شخصی (@BotFather)',
        },
        badge: {
            en: 'Tier 2 · Channel/group only',
            fa: 'سطح ۲ · محدود به کانال یا گروه',
        },
        description: {
            en: 'Scoped strictly to private channels or groups where you add your own bot. Zero access to your personal chats or contacts.',
            fa: 'فقط به کانال‌ها یا گروه‌های خصوصی‌ای محدود است که خودتان ربات را به آن‌ها اضافه می‌کنید. هیچ دسترسی به چت‌های شخصی یا مخاطبین ندارد.',
        },
    },
    {
        id: 'personal',
        order: 3,
        title: {
            en: 'Personal Account Login (MTProto)',
            fa: 'ورود با حساب شخصی (MTProto)',
        },
        badge: {
            en: 'Tier 3 · Full account access',
            fa: 'سطح ۳ · دسترسی کامل حساب',
        },
        description: {
            en: 'Enables Saved Messages, zero-reupload import, and Music sync. Prefer QR login, consider a secondary account, and pair sensitive files with ROXIF001 encryption.',
            fa: 'امکان استفاده از پیام‌های ذخیره‌شده، افزودن بدون آپلود مجدد و همگام‌سازی موزیک را می‌دهد. ورود با QR، استفاده از حساب دوم و رمزنگاری ROXIF001 برای فایل‌های حساس پیشنهاد می‌شود.',
        },
    },
];

export const TELEGRAM_MTPROTO_DISCLOSURES: readonly BilingualText[] = [
    {
        en: 'Server-side encryption at rest (not zero-knowledge while active): your encrypted session key is protected with APP_KEY in PostgreSQL, because the server runtime must hold it in memory to run Telegram RPCs for you.',
        fa: 'رمزنگاری سمت سرور در حالت سکون (در حین فعالیت zero-knowledge نیست): کلید نشست شما با APP_KEY در PostgreSQL رمزنگاری می‌شود، زیرا سرور برای اجرای درخواست‌های تلگرام باید آن را در حافظه داشته باشد.',
    },
    {
        en: 'Your two-step verification (2FA) password is never stored — it is used only in memory for the active login challenge and cleared immediately afterward.',
        fa: 'رمز تأیید دومرحله‌ای (2FA) شما هرگز ذخیره نمی‌شود و فقط برای همان چالش ورود در حافظه استفاده و بلافاصله پاک می‌شود.',
    },
    {
        en: 'RPC-only mode: no background chat monitoring, no unsolicited messages, and no contact or chat dumping. Requests run only for chats you pick and actions you trigger.',
        fa: 'حالت فقط RPC: بدون پایش پس‌زمینهٔ چت‌ها، بدون ارسال پیام ناخواسته و بدون استخراج مخاطبین. درخواست‌ها فقط برای چت‌ها و عملیات انتخاب‌شدهٔ شما اجرا می‌شوند.',
    },
    {
        en: `QR login is preferred over phone codes. This session appears as "${TELEGRAM_SESSION_DEVICE_NAME}" under Telegram → Settings → Devices so you can revoke it anytime.`,
        fa: `ورود با QR بر کد پیامکی ارجحیت دارد. این نشست با نام «${TELEGRAM_SESSION_DEVICE_NAME}» در Telegram → Settings → Devices نمایش داده می‌شود تا هر زمان خواستید آن را قطع کنید.`,
    },
    {
        en: 'For sensitive setups, use a secondary Telegram account, a Bot Token, Managed Quick Drive, or pair uploads with Private Vault (ROXIF001) end-to-end encryption.',
        fa: 'برای داده‌های حساس، از حساب تلگرام دوم، توکن ربات، درایو سریع مدیریت‌شده یا رمزنگاری سرتاسری Vault خصوصی (ROXIF001) استفاده کنید.',
    },
];

export type DisconnectStatusKind = 'remote_signed_out' | 'local_only' | 'disconnected';

export interface DisconnectStatusPresentation {
    kind: DisconnectStatusKind;
    shortLabel: string;
    badgeLabel: string;
    summary: string;
    tone: 'positive' | 'warning' | 'neutral';
    requiresManualDeviceCheck: boolean;
    deviceSteps: string;
}

export function disconnectStatusPresentation(
    reasonCode: string | null | undefined,
    locale: Locale,
    sessionName: string = TELEGRAM_SESSION_DEVICE_NAME,
): DisconnectStatusPresentation {
    if (reasonCode === 'user_disconnected_remote_signed_out') {
        return locale === 'fa'
            ? {
                  kind: 'remote_signed_out',
                  shortLabel: 'خروج از تلگرام تأیید شد',
                  badgeLabel: 'خروج از تلگرام تأیید شد',
                  summary: 'نشست در تلگرام نیز بسته شد و نسخهٔ رمزنگاری‌شدهٔ محلی روی سرور پاک گردید.',
                  tone: 'positive',
                  requiresManualDeviceCheck: false,
                  deviceSteps: `برای اطمینان نهایی می‌توانید در مسیر Telegram → Settings → Devices بررسی کنید که نشست «${sessionName}» دیگر در فهرست نیست.`,
              }
            : {
                  kind: 'remote_signed_out',
                  shortLabel: 'Remotely signed out',
                  badgeLabel: 'Remotely signed out',
                  summary:
                      'The session was signed out remotely in Telegram and its local encrypted snapshot was erased.',
                  tone: 'positive',
                  requiresManualDeviceCheck: false,
                  deviceSteps: `You can confirm under Telegram → Settings → Devices that "${sessionName}" is no longer listed.`,
              };
    }
    if (reasonCode === 'user_disconnected_local_only') {
        return locale === 'fa'
            ? {
                  kind: 'local_only',
                  shortLabel: 'قطع محلی (خروج تأیید نشد)',
                  badgeLabel: 'قطع اتصال محلی (خروج از تلگرام تأیید نشد)',
                  summary:
                      'نسخهٔ رمزنگاری‌شدهٔ نشست روی سرور پاک و همهٔ درخواست‌ها متوقف شدند، اما خروج از سمت تلگرام قابل تأیید نبود.',
                  tone: 'warning',
                  requiresManualDeviceCheck: true,
                  deviceSteps: `برای بستن کامل دسترسی در تلگرام، به مسیر Telegram → Settings → Devices → Terminate Session بروید و نشست «${sessionName}» را پایان دهید.`,
              }
            : {
                  kind: 'local_only',
                  shortLabel: 'Disconnected locally (unconfirmed)',
                  badgeLabel: 'Disconnected locally (remote sign-out unconfirmed)',
                  summary:
                      'The local encrypted session snapshot was erased and all future requests are blocked, but remote Telegram sign-out could not be confirmed.',
                  tone: 'warning',
                  requiresManualDeviceCheck: true,
                  deviceSteps: `Open Telegram → Settings → Devices → Terminate Session and end "${sessionName}" to revoke it directly in Telegram.`,
              };
    }
    return locale === 'fa'
        ? {
              kind: 'disconnected',
              shortLabel: 'قطع‌شده',
              badgeLabel: 'قطع‌شده',
              summary: 'نسخهٔ محلی نشست غیرفعال و پاک شده است. تا ورود دوباره، هیچ درخواستی به تلگرام ارسال نمی‌شود.',
              tone: 'neutral',
              requiresManualDeviceCheck: false,
              deviceSteps: `در صورت نیاز می‌توانید از مسیر Telegram → Settings → Devices → Terminate Session نشست «${sessionName}» را در تلگرام بررسی یا حذف کنید.`,
          }
        : {
              kind: 'disconnected',
              shortLabel: 'Disconnected',
              badgeLabel: 'Disconnected',
              summary:
                  'The local session checkpoint is cleared and invalidated. No requests will be sent to Telegram until you sign in again.',
              tone: 'neutral',
              requiresManualDeviceCheck: false,
              deviceSteps: `If needed, review or end "${sessionName}" via Telegram → Settings → Devices → Terminate Session.`,
          };
}

export type ConsentPurposeKey =
    | 'music_taste_insights'
    | 'selected_file_contributions'
    | 'ai_processing'
    | 'ai_model_training'
    | 'mcp_external_tools';

export interface ConsentPurposeCardMeta {
    purposeKey: ConsentPurposeKey;
    title: BilingualText;
    whatShared: BilingualText;
    neverShared: BilingualText;
    whyUsed: BilingualText;
    howToDisable: BilingualText;
}

export const CONSENT_PURPOSE_CARDS: readonly ConsentPurposeCardMeta[] = [
    {
        purposeKey: 'music_taste_insights',
        title: {
            en: 'Music tastes & recommendations',
            fa: 'سلیقهٔ موسیقی و پیشنهادها',
        },
        whatShared: {
            en: 'Pseudonymized genre, artist, play counts, and completion ratios only.',
            fa: 'فقط سبک، نام هنرمند، تعداد پخش و نسبت تکمیل به‌صورت شبه‌ناشناس.',
        },
        neverShared: {
            en: 'Audio bytes, Protected (ROXIF001) tracks, Telegram IDs, phone numbers, or chat names.',
            fa: 'بایت‌های صوتی، فایل‌های محافظت‌شده (ROXIF001)، شناسه/شماره تلگرام یا نام چت‌ها.',
        },
        whyUsed: {
            en: 'Generates personalized music taste insights and non-identifiable aggregate charts.',
            fa: 'برای تحلیل سلیقهٔ موسیقی و آمار تجمیعی غیرقابل‌شناسایی استفاده می‌شود.',
        },
        howToDisable: {
            en: 'Turn this switch off or click Withdraw to delete personal signals immediately; aggregates stay non-identifiable.',
            fa: 'با خاموش‌کردن کلید یا دکمهٔ لغو، رکوردهای شخصی بلافاصله حذف می‌شوند؛ آمار تجمیعی بی‌نام می‌ماند.',
        },
    },
    {
        purposeKey: 'selected_file_contributions',
        title: {
            en: 'Selected file contributions & rewards',
            fa: 'مشارکت انتخابی فایل‌ها و امتیازها',
        },
        whatShared: {
            en: 'Only standard files or metadata you explicitly pick one by one.',
            fa: 'فقط فایل‌های معمولی یا فراداده‌ای که خودتان تک‌به‌تک انتخاب می‌کنید.',
        },
        neverShared: {
            en: 'Whole-account scans, Protected (ROXIF001) files, Telegram sessions, or encryption keys.',
            fa: 'اسکن کل حساب، فایل‌های محافظت‌شده (ROXIF001)، نشست‌های تلگرام یا کلیدهای رمزنگاری.',
        },
        whyUsed: {
            en: 'Supports voluntary community curation with optional points and badges (no privacy penalty).',
            fa: 'برای مشارکت داوطلبانه با امتیاز و نشان‌های اختیاری (بدون هیچ جریمهٔ حریم خصوصی).',
        },
        howToDisable: {
            en: 'Remove individual items or toggle this off to revoke all active contributions immediately.',
            fa: 'هر مورد را جداگانه حذف کنید یا کلید را خاموش کنید تا همهٔ مشارکت‌های فعال فوراً لغو شوند.',
        },
    },
    {
        purposeKey: 'ai_processing',
        title: {
            en: 'AI processing (per-task & folder-scoped)',
            fa: 'پردازش هوش مصنوعی (موردی و محدود به پوشه)',
        },
        whatShared: {
            en: 'Standard file metadata inside tasks or folders you explicitly allow.',
            fa: 'فرادادهٔ فایل‌های معمولی در وظایف یا پوشه‌هایی که صریحاً مجاز کرده‌اید.',
        },
        neverShared: {
            en: 'Protected (ROXIF001) items, Vault keys, Telegram session keys, or unrelated folders.',
            fa: 'فایل‌های محافظت‌شده (ROXIF001)، کلیدهای Vault، نشست‌های تلگرام یا پوشه‌های خارج از مجوز.',
        },
        whyUsed: {
            en: 'Powers opt-in AI organization and scoped assistant tokens under your control.',
            fa: 'برای سازمان‌دهی اختیاری هوش مصنوعی و توکن‌های محدود دستیار با کنترل کامل شما.',
        },
        howToDisable: {
            en: 'Toggle off to disable AI preferences and immediately revoke all active AI tokens.',
            fa: 'با خاموش‌کردن کلید، تنظیمات AI غیرفعال و همهٔ توکن‌های AI فوراً باطل می‌شوند.',
        },
    },
    {
        purposeKey: 'ai_model_training',
        title: {
            en: 'AI model training opt-in (separate)',
            fa: 'موافقت جداگانه برای آموزش مدل هوش مصنوعی',
        },
        whatShared: {
            en: 'Eligible non-protected signals only when an AI token explicitly enables training.',
            fa: 'فقط داده‌های مجاز غیرمحافظت‌شده، آن هم وقتی در توکن AI صریحاً فعال شده باشد.',
        },
        neverShared: {
            en: 'Never enabled by default; never includes Protected files, keys, or Telegram credentials.',
            fa: 'به‌صورت پیش‌فرض هرگز فعال نیست و فایل‌های محافظت‌شده، کلیدها و اطلاعات تلگرام را شامل نمی‌شود.',
        },
        whyUsed: {
            en: 'Kept strictly separate so granting AI processing never grants model-training rights.',
            fa: 'کاملاً جدا از پردازش AI نگه داشته شده تا اجازهٔ پردازش به‌معنای اجازهٔ آموزش مدل نباشد.',
        },
        howToDisable: {
            en: 'Turn off anytime to clear training flags on all existing AI tokens immediately.',
            fa: 'هر زمان خاموش کنید، پرچم آموزش مدل از همهٔ توکن‌های فعلی فوراً پاک می‌شود.',
        },
    },
    {
        purposeKey: 'mcp_external_tools',
        title: {
            en: 'MCP & external tool connections',
            fa: 'اتصال ابزارهای خارجی و MCP',
        },
        whatShared: {
            en: 'Only standard items in selected folders using expiring read or read/write MCP tokens.',
            fa: 'فقط فایل‌های معمولی پوشه‌های انتخاب‌شده از طریق توکن‌های محدود و منقضی‌شوندهٔ MCP.',
        },
        neverShared: {
            en: 'Protected (ROXIF001) files, standard REST API scopes, Telegram sessions, or encryption keys.',
            fa: 'فایل‌های محافظت‌شده (ROXIF001)، مجوزهای REST عادی، نشست‌های تلگرام یا کلیدهای رمزنگاری.',
        },
        whyUsed: {
            en: 'Allows external MCP tools to read or organize chosen folders with per-call audit logs.',
            fa: 'به ابزارهای خارجی MCP اجازه می‌دهد پوشه‌های منتخب را با ثبت گزارش هر فراخوانی مدیریت کنند.',
        },
        howToDisable: {
            en: 'Revoke individual tokens or turn this off to invalidate every MCP token immediately.',
            fa: 'توکن‌ها را تکی باطل کنید یا کلید را خاموش کنید تا همهٔ توکن‌های MCP فوراً غیرفعال شوند.',
        },
    },
];

export const VOLUNTARY_BADGE_META: Record<string, { label: BilingualText; description: BilingualText }> = {
    first_contributor: {
        label: { en: 'First Contributor', fa: 'اولین مشارکت‌کننده' },
        description: {
            en: 'Shared at least 1 selected standard item voluntarily.',
            fa: 'حداقل ۱ مورد معمولی را داوطلبانه به اشتراک گذاشته‌اید.',
        },
    },
    helpful_curator: {
        label: { en: 'Helpful Curator', fa: 'گردآورندهٔ یاری‌رسان' },
        description: {
            en: 'Reached 3+ active contributions or 50+ points.',
            fa: 'به ۳ مشارکت فعال یا ۵۰ امتیاز رسیده‌اید.',
        },
    },
    community_guide: {
        label: { en: 'Community Guide', fa: 'راهنمای جامعه' },
        description: {
            en: 'Reached 10+ active contributions or 200+ points.',
            fa: 'به ۱۰ مشارکت فعال یا ۲۰۰ امتیاز رسیده‌اید.',
        },
    },
};

export type AiMcpAccessMode = 'ai_per_task' | 'ai_folder_scoped' | 'mcp_read' | 'mcp_read_write';

export const AI_MCP_ACCESS_MODE_LABELS: Record<AiMcpAccessMode, BilingualText> = {
    ai_per_task: {
        en: 'AI · Per-task (single use default)',
        fa: 'AI · موردی (پیش‌فرض یک‌بارمصرف)',
    },
    ai_folder_scoped: {
        en: 'AI · Folder-scoped read',
        fa: 'AI · خواندن محدود به پوشه',
    },
    mcp_read: {
        en: 'MCP · Folder-scoped read-only',
        fa: 'MCP · فقط‌خواندنی محدود به پوشه',
    },
    mcp_read_write: {
        en: 'MCP · Folder-scoped read & create folders',
        fa: 'MCP · خواندن و ساخت پوشه در محدوده',
    },
};
