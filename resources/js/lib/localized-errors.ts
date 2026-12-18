import type { Locale } from './catalog-ui.ts';

const PERSIAN_SCRIPT = /[\u0600-\u06FF]/;
const HTTP_ONLY_LABEL = /^HTTP \d{3}$/i;

const TECHNICAL_PATTERNS: readonly RegExp[] = [
    /\bsqlx\b/i,
    /\bSELECT\s+.+\s+FROM\b/i,
    /\bINSERT\s+INTO\b/i,
    /\bUPDATE\s+\S+\s+SET\b/i,
    /\bDELETE\s+FROM\b/i,
    /\bpanicked at\b/i,
    /\bstack backtrace\b/i,
    /\bthread\s+'[^']+'/i,
    /\berror returned from database\b/i,
    /\bECONNREFUSED\b/i,
];

const FIELD_LABELS_FA: Record<string, string> = {
    email: 'ایمیل',
    password: 'رمز عبور',
    current_password: 'رمز عبور فعلی',
    password_confirmation: 'تکرار رمز عبور',
    name: 'نام',
    totp_code: 'کد تأیید دومرحله‌ای',
    code: 'کد تأیید',
    recipient: 'گیرنده تلگرام',
    identifier: 'شناسه حساب',
    token: 'توکن',
    reason: 'دلیل',
    title: 'عنوان',
    url: 'نشانی اینترنتی',
    query: 'عبارت جستجو',
    parent_id: 'پوشه مقصد',
    directory: 'پوشه',
    per_page: 'تعداد در صفحه',
    page: 'شماره صفحه',
};

const MESSAGE_MAP_FA: ReadonlyArray<readonly [RegExp, string]> = [
    [
        /these credentials do not match our records|invalid email or password|invalid credentials/i,
        'ایمیل یا رمز عبور نادرست است.',
    ],
    [/current password is incorrect|provided password does not match|current password/i, 'رمز عبور فعلی نادرست است.'],
    [/72 bytes|password is too long|exceeds 72/i, 'رمز عبور بیش از حد طولانی است (حداکثر ۷۲ بایت).'],
    [
        /invalid(?: or expired)? (?:two-factor|totp|recovery) code|two-factor.*invalid|totp.*invalid/i,
        'کد تأیید دومرحله‌ای یا کد بازیابی نامعتبر است.',
    ],
    [/account.*suspended|suspended account/i, 'این حساب کاربری مسدود شده است.'],
    [
        /too many (?:attempts|requests)|rate limit|try again in/i,
        'تعداد تلاش‌ها بیش از حد مجاز است. لطفاً کمی بعد دوباره تلاش کنید.',
    ],
    [
        /invalid or expired(?: reset)? link|reset link.*invalid|token.*expired/i,
        'پیوند یا توکن نامعتبر یا منقضی شده است.',
    ],
    [/webhook urls must use https/i, 'نشانی وب‌هوک باید از پروتکل HTTPS و بدون اطلاعات ورود باشد.'],
    [/webhook host cannot target local/i, 'نشانی وب‌هوک نمی‌تواند به آدرس‌های محلی اشاره کند.'],
    [/webhook host cannot target private/i, 'نشانی وب‌هوک نمی‌تواند به آدرس‌های شبکه خصوصی یا محلی اشاره کند.'],
    [/invalid webhook name/i, 'نام وب‌هوک نامعتبر است.'],
    [/invalid webhook url/i, 'نشانی وب‌هوک نامعتبر است.'],
    [/invalid api token name/i, 'نام توکن API نامعتبر است.'],
    [/invalid collaborator email/i, 'ایمیل همکار نامعتبر است.'],
    [/playlist unavailable/i, 'لیست پخش در دسترس نیست.'],
    [/playlist folder already exists/i, 'پوشه لیست پخش با این نام از قبل وجود دارد.'],
    [/smart playlists cannot be collaborative/i, 'لیست‌های پخش هوشمند نمی‌توانند مشترک باشند.'],
    [/cannot manually edit smart playlist/i, 'امکان ویرایش دستی قطعات لیست پخش هوشمند وجود ندارد.'],
    [
        /spool quota exceeded or configuration differs from the persisted budget/i,
        'سهمیه یا پیکربندی فضای موقت سرور (Spool) با وضعیت ذخیره‌شده همخوانی ندارد یا پر شده است.',
    ],
    [
        /telegram dialog scan timed out/i,
        'دریافت فهرست کانال‌ها و چت‌های تلگرام بیش از حد طول کشید. وضعیت پروکسی را بررسی و دوباره تلاش کنید.',
    ],
    [
        /authorize this telegram connection before browsing/i,
        'ابتدا این اتصال تلگرام را در تنظیمات حساب تأیید و فعال کنید.',
    ],
    [/storage quota exceeded|quota exceeded/i, 'سهمیه فضای ذخیره‌سازی پر شده است.'],
    [/invalid(?: [a-z_]+)? identifier/i, 'شناسه واردشده نامعتبر است.'],
    [/authentication required/i, 'برای انجام این عملیات باید وارد حساب کاربری شوید.'],
    [
        /telegram.*(?:code|recipient).*(?:invalid|expired)|invalid telegram/i,
        'کد یا شناسه تلگرام نامعتبر یا منقضی شده است.',
    ],
    [
        /only personal telegram accounts can create channels or groups automatically/i,
        'فقط حساب‌های شخصی تلگرام می‌توانند به‌صورت خودکار کانال یا گروه بسازند.',
    ],
    [
        /authorize this telegram connection before creating a channel or group/i,
        'ابتدا این اتصال تلگرام را تأیید و فعال کنید، سپس کانال یا گروه بسازید.',
    ],
    [
        /telegram connection is currently busy in another process/i,
        'این اتصال تلگرام هم‌اکنون در پردازش دیگری در حال انجام است؛ لحظاتی بعد دوباره تلاش کنید.',
    ],
    [
        /could not connect to telegram through the assigned proxy route/i,
        'اتصال به تلگرام از طریق پروکسی انتخاب‌شده برقرار نشد. سلامت پروکسی را بررسی کنید.',
    ],
    [
        /telegram did not respond in time over the assigned route|timed out connecting to telegram/i,
        'تلگرام از طریق مسیر فعلی در زمان مقرر پاسخ نداد. لطفاً وضعیت پروکسی را بررسی کنید.',
    ],
    [
        /live telegram (?:client runtime|authentication) (?:is disabled|requires)/i,
        'موتور زنده تلگرام در این بیلد سرور فعال نیست.',
    ],
    [
        /telegram account is already linked to another active connection/i,
        'این حساب تلگرام هم‌اکنون به اتصال فعال دیگری متصل است. ابتدا آن اتصال را قطع کنید.',
    ],
    [
        /telegram (?:authorization|qr) challenge (?:expired|ended)/i,
        'مهلت کد یا لینک ورود تلگرام به پایان رسید. لطفاً دوباره درخواست دهید.',
    ],
];

function fieldLabelFa(rawField: string): string {
    const normalized = rawField.trim().toLowerCase().replace(/\s+/g, '_');
    return FIELD_LABELS_FA[normalized] ?? rawField.trim();
}

export function isTechnicalInternalError(message: string): boolean {
    const trimmed = message.trim();
    if (!trimmed) return false;
    return TECHNICAL_PATTERNS.some((pattern) => pattern.test(trimmed));
}

export function extractFirstValidationError(payload: unknown): {
    message: string | null;
    errors: Record<string, string> | null;
} {
    if (!payload || typeof payload !== 'object') {
        return { message: null, errors: null };
    }
    const data = payload as Record<string, unknown>;
    const normalizedErrors: Record<string, string> = {};
    let firstFieldError: string | null = null;

    if (data.errors && typeof data.errors === 'object' && !Array.isArray(data.errors)) {
        for (const [key, value] of Object.entries(data.errors as Record<string, unknown>)) {
            if (typeof value === 'string' && value.trim()) {
                normalizedErrors[key] = value.trim();
                if (!firstFieldError) firstFieldError = value.trim();
            } else if (Array.isArray(value)) {
                const firstItem = value.find(
                    (entry): entry is string => typeof entry === 'string' && entry.trim().length > 0,
                );
                if (firstItem) {
                    normalizedErrors[key] = firstItem.trim();
                    if (!firstFieldError) firstFieldError = firstItem.trim();
                }
            }
        }
    }

    const errors = Object.keys(normalizedErrors).length > 0 ? normalizedErrors : null;
    const rawMessage = typeof data.message === 'string' && data.message.trim() ? data.message.trim() : null;
    return {
        message: firstFieldError ?? rawMessage,
        errors,
    };
}

export function localizeValidationMessage(raw: string, locale: Locale): string {
    const trimmed = raw.trim();
    const fa = locale === 'fa';
    if (!trimmed) {
        return fa ? 'مقدار واردشده نامعتبر است.' : 'Invalid input.';
    }
    if (isTechnicalInternalError(trimmed)) {
        return fa
            ? 'ورودی یا درخواست معتبر نیست. لطفاً دوباره بررسی کنید.'
            : 'Invalid input or request. Please review and try again.';
    }
    if (!fa) {
        return trimmed;
    }
    if (PERSIAN_SCRIPT.test(trimmed)) {
        return trimmed;
    }

    let match = trimmed.match(/^The ([a-z0-9_ ]+?) field is required\.?$/i);
    if (match) return `فیلد «${fieldLabelFa(match[1])}» الزامی است.`;

    match = trimmed.match(/^The ([a-z0-9_ ]+?) (?:field )?must be a valid email address\.?$/i);
    if (match) return 'نشانی ایمیل واردشده معتبر نیست.';

    match = trimmed.match(/^The ([a-z0-9_ ]+?) (?:field )?must be at least (\d+) characters\.?$/i);
    if (match) return `فیلد «${fieldLabelFa(match[1])}» باید حداقل ${match[2]} کاراکتر باشد.`;

    match = trimmed.match(/^The ([a-z0-9_ ]+?) (?:field )?must not be greater than (\d+) characters\.?$/i);
    if (match) return `فیلد «${fieldLabelFa(match[1])}» نباید بیشتر از ${match[2]} کاراکتر باشد.`;

    match = trimmed.match(/^The ([a-z0-9_ ]+?) (?:field )?confirmation does not match\.?$/i);
    if (match) return `تکرار «${fieldLabelFa(match[1])}» با مقدار اصلی مطابقت ندارد.`;

    match = trimmed.match(/^The ([a-z0-9_ ]+?) (?:field )?has already been taken\.?$/i);
    if (match) return `این «${fieldLabelFa(match[1])}» قبلاً ثبت شده است.`;

    match = trimmed.match(/^The ([a-z0-9_ ]+?) (?:field )?must be at least (\d+)\.?$/i);
    if (match) return `مقدار «${fieldLabelFa(match[1])}» باید حداقل ${match[2]} باشد.`;

    match = trimmed.match(/^The ([a-z0-9_ ]+?) (?:field )?must not be greater than (\d+)\.?$/i);
    if (match) return `مقدار «${fieldLabelFa(match[1])}» نباید بیشتر از ${match[2]} باشد.`;

    match = trimmed.match(/^The ([a-z0-9_ ]+?) (?:field )?is invalid\.?$/i);
    if (match) return `مقدار فیلد «${fieldLabelFa(match[1])}» نامعتبر است.`;

    for (const [pattern, translation] of MESSAGE_MAP_FA) {
        if (pattern.test(trimmed)) return translation;
    }

    return trimmed;
}

export function localizeServerError(
    status: number | null,
    serverMessage: string | null | undefined,
    locale: Locale,
): string {
    const fa = locale === 'fa';
    const cleaned = typeof serverMessage === 'string' ? serverMessage.trim() : '';

    if (cleaned && !HTTP_ONLY_LABEL.test(cleaned) && !isTechnicalInternalError(cleaned)) {
        if (fa) {
            const localized = localizeValidationMessage(cleaned, 'fa');
            if (localized !== cleaned || PERSIAN_SCRIPT.test(localized)) {
                return localized;
            }
        } else if (cleaned.length <= 240) {
            return cleaned;
        }
    }

    if (status === 400) {
        return fa ? 'درخواست نامعتبر است. ورودی‌ها را بررسی کنید.' : 'Invalid request. Please check your input.';
    }
    if (status === 401 || status === 419) {
        return fa ? 'نشست منقضی شده است. صفحه را دوباره بارگذاری کنید.' : 'Session expired. Reload the page.';
    }
    if (status === 403) {
        return fa ? 'شما مجوز انجام این عملیات را ندارید.' : 'You do not have permission for this action.';
    }
    if (status === 404) {
        return fa
            ? 'آیتم یا مقصد در دسترس نیست. صفحه را تازه‌سازی کنید.'
            : 'Entry or destination unavailable. Refresh the page.';
    }
    if (status === 409) {
        return fa
            ? 'تداخل نام، مقصد نامعتبر یا وضعیت غیرمجاز. هیچ تغییر گروهی ناقصی ثبت نشد.'
            : 'Name conflict, invalid destination, or unavailable state. No partial bulk changes were saved.';
    }
    if (status === 410) {
        return fa
            ? 'مهلت این درخواست به پایان رسیده است؛ لطفاً دوباره شروع کنید.'
            : 'This request has expired. Please start again.';
    }
    if (status === 413) {
        return fa ? 'حجم فایل یا درخواست بیش از حد مجاز است.' : 'Request or file exceeds the allowed size limit.';
    }
    if (status === 422) {
        return fa
            ? 'لطفاً مقادیر واردشده را بررسی کرده و دوباره تلاش کنید.'
            : 'Please check the highlighted fields and try again.';
    }
    if (status === 429) {
        return fa
            ? 'تعداد درخواست‌ها بیش از حد مجاز است. کمی صبر کنید و دوباره تلاش کنید.'
            : 'Too many requests. Please wait a moment and try again.';
    }
    if (status === 507) {
        return fa
            ? 'سهمیه فضای ذخیره‌سازی پر شده است. پیش از تلاش دوباره فضا آزاد کنید.'
            : 'Storage quota exceeded. Free space or adjust quota before retrying.';
    }
    if (status === 502 || status === 503 || status === 504) {
        return fa
            ? 'سرویس موقتاً در دسترس نیست (' + status + '). لطفاً کمی بعد دوباره تلاش کنید.'
            : 'Service temporarily unavailable (' + status + '). Please try again shortly.';
    }

    return fa
        ? 'عملیات انجام نشد' + (status ? ' (' + status + ')' : '') + '؛ قبل از تلاش دوباره وضعیت را بررسی کنید.'
        : 'Request failed' + (status ? ' (' + status + ')' : '') + '. Check the current state before retrying.';
}
