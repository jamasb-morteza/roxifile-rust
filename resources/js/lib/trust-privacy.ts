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
