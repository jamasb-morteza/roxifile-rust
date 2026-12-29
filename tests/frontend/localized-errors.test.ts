import assert from 'node:assert/strict';
import { test } from 'node:test';
import { errorLabel, RequestError } from '../../resources/js/lib/catalog-ui.ts';
import {
    extractFirstValidationError,
    isTechnicalInternalError,
    localizeServerError,
    localizeValidationMessage,
} from '../../resources/js/lib/localized-errors.ts';

void test('isTechnicalInternalError detects SQL and stack traces without flagging user text', () => {
    assert.equal(isTechnicalInternalError('sqlx error returned from database: relation missing'), true);
    assert.equal(isTechnicalInternalError("thread 'tokio-runtime-worker' panicked at src/main.rs:10"), true);
    assert.equal(isTechnicalInternalError('These credentials do not match our records.'), false);
    assert.equal(isTechnicalInternalError('The password field is required.'), false);
});

void test('extractFirstValidationError normalizes arrays and scalar errors cleanly', () => {
    assert.deepEqual(
        extractFirstValidationError({
            message: 'Validation failed',
            errors: {
                current_password: ['Current password is incorrect.'],
                name: 'The name field is required.',
            },
        }),
        {
            message: 'Current password is incorrect.',
            errors: {
                current_password: 'Current password is incorrect.',
                name: 'The name field is required.',
            },
        },
    );
    assert.deepEqual(extractFirstValidationError({ message: 'Playlist unavailable.' }), {
        message: 'Playlist unavailable.',
        errors: null,
    });
    assert.deepEqual(extractFirstValidationError(null), { message: null, errors: null });
});

void test('localizeValidationMessage translates Laravel Rust rules and auth messages to Persian', () => {
    assert.equal(localizeValidationMessage('The email field is required.', 'fa'), 'فیلد «ایمیل» الزامی است.');
    assert.equal(
        localizeValidationMessage('The email must be a valid email address.', 'fa'),
        'نشانی ایمیل واردشده معتبر نیست.',
    );
    assert.equal(
        localizeValidationMessage('The password field must be at least 10 characters.', 'fa'),
        'فیلد «رمز عبور» باید حداقل 10 کاراکتر باشد.',
    );
    assert.equal(
        localizeValidationMessage('The password confirmation does not match.', 'fa'),
        'تکرار «رمز عبور» با مقدار اصلی مطابقت ندارد.',
    );
    assert.equal(
        localizeValidationMessage('These credentials do not match our records.', 'fa'),
        'ایمیل یا رمز عبور نادرست است.',
    );
    assert.equal(localizeValidationMessage('Current password is incorrect.', 'fa'), 'رمز عبور فعلی نادرست است.');
    assert.equal(localizeValidationMessage('The email field is required.', 'en'), 'The email field is required.');
    assert.equal(
        localizeValidationMessage('error returned from database: SELECT * FROM users', 'fa'),
        'ورودی یا درخواست معتبر نیست. لطفاً دوباره بررسی کنید.',
    );
});

void test('localizeServerError and errorLabel handle HTTP statuses and safe server messages', () => {
    assert.equal(
        localizeServerError(409, null, 'fa'),
        'تداخل نام، مقصد نامعتبر یا وضعیت غیرمجاز. هیچ تغییر گروهی ناقصی ثبت نشد.',
    );
    assert.equal(
        localizeServerError(507, null, 'fa'),
        'سهمیه فضای ذخیره‌سازی پر شده است. پیش از تلاش دوباره فضا آزاد کنید.',
    );
    assert.equal(localizeServerError(429, null, 'en'), 'Too many requests. Please wait a moment and try again.');
    assert.equal(
        localizeServerError(422, 'Webhook URLs must use HTTPS without credentials.', 'fa'),
        'نشانی وب‌هوک باید از پروتکل HTTPS و بدون اطلاعات ورود باشد.',
    );
    assert.equal(
        localizeServerError(500, 'sqlx panicked at SELECT id FROM files', 'en'),
        'Request failed (500). Check the current state before retrying.',
    );

    const err = new RequestError(422, 'Current password is incorrect.', {
        current_password: 'Current password is incorrect.',
    });
    assert.equal(errorLabel(err, 'fa'), 'رمز عبور فعلی نادرست است.');
    assert.equal(errorLabel(err, 'en'), 'Current password is incorrect.');
    assert.equal(
        localizeServerError(503, 'Spool quota exceeded or configuration differs from the persisted budget.', 'fa'),
        'سهمیه یا پیکربندی فضای موقت سرور (Spool) با وضعیت ذخیره‌شده همخوانی ندارد یا پر شده است.',
    );
    assert.equal(
        localizeServerError(504, 'Telegram dialog scan timed out before receiving dialogs.', 'fa'),
        'دریافت فهرست کانال‌ها و چت‌های تلگرام بیش از حد طول کشید. وضعیت پروکسی را بررسی و دوباره تلاش کنید.',
    );
    assert.equal(
        localizeServerError(409, 'Authorize this Telegram connection before browsing its chats and channels.', 'fa'),
        'ابتدا این اتصال تلگرام را در تنظیمات حساب تأیید و فعال کنید.',
    );
    assert.match(localizeServerError(409, 'Telegram sign-in needs a data center change.', 'fa'), /همین اتصال/);
});

void test('Telegram proxy configuration errors explain how to recover in Persian', () => {
    assert.match(
        localizeServerError(422, 'No enabled proxy is available for this Telegram connection.', 'fa'),
        /پروکسی فعال/,
    );
    assert.match(localizeServerError(422, 'Invalid Telegram proxy selection.', 'fa'), /تعداد تلاش/);
    assert.match(
        localizeServerError(409, 'A selected proxy is unavailable or the Telegram connection changed.', 'fa'),
        /پروکسی/,
    );
});

void test('Telegram and Mesh recovery messages distinguish review, capacity and changed content', () => {
    assert.match(
        localizeServerError(null, 'Telegram needs review before this copy can finish.', 'fa'),
        /دوباره نفرستید/,
    );
    assert.match(
        localizeServerError(null, 'Device copies paused while the Mesh fleet limit is active.', 'fa'),
        /پهنای باند/,
    );
    assert.match(
        localizeServerError(null, 'Source verification failed. Nothing was published to Telegram.', 'fa'),
        /منتشر نشد/,
    );
});

void test('Telegram auth and connection 409 errors map to accurate Persian guidance', () => {
    const cases: ReadonlyArray<readonly [string, RegExp]> = [
        [
            'This connection belongs to a different Telegram account. Add a new connection to link another account.',
            /حساب تلگرام دیگری/,
        ],
        ['No code was requested. Use Telegram QR sign-in or change the account on this connection.', /کدی درخواست نشد/],
        [
            'This connection has account-specific data or settings. Use a separate connection to keep them intact.',
            /اتصال جداگانه/,
        ],
        ['Only pending Telegram connections can be authorized.', /حالت انتظار برای ورود نیست/],
        ['Only disconnected Telegram connections can be reconnected.', /هم‌اکنون قطع نیست/],
        [
            'Another Telegram authorization is already in progress. Complete or cancel it first.',
            /فرایند ورود تلگرام دیگر/,
        ],
        [
            'Telegram sign-in was interrupted. Restart sign-in on this connection after the recovery wait.',
            /نیمه‌کاره متوقف شد/,
        ],
        ['Connection limit reached.', /سقف مجاز تعداد اتصال‌های تلگرام/],
        ['Telegram session data is invalid; please reconnect.', /اطلاعات این نشست تلگرام نامعتبر شده/],
        ['Active authorization challenge is not a QR login.', /روش ورود فعال/],
    ];
    for (const [raw, pattern] of cases) {
        const localized = localizeServerError(409, raw, 'fa');
        assert.match(localized, pattern);
        assert.doesNotMatch(localized, /هیچ تغییر گروهی ناقصی/);
    }
});

void test('Telegram dynamic conflict errors preserve exact account names, usernames and IDs in Persian', () => {
    const mismatch = localizeServerError(
        409,
        'You signed in with Telegram account Morteza (@m_jamasb, ID 353112509), but this connection belongs to Telegram ID 258696319. Sign in with ID 258696319 or create a separate connection.',
        'fa',
    );
    assert.match(mismatch, /Morteza \(@m_jamasb, ID 353112509\)/);
    assert.match(mismatch, /258696319/);
    assert.match(mismatch, /اتصال جداگانه/);

    const ownActive = localizeServerError(
        409,
        'Telegram account Morteza (@m_jamasb, ID 353112509) is already active on your connection "تلگرام من" (#2). Use that connection or disconnect it first.',
        'fa',
    );
    assert.match(ownActive, /Morteza \(@m_jamasb, ID 353112509\)/);
    assert.match(ownActive, /تلگرام من/);
    assert.match(ownActive, /#2/);

    const genericLinked = localizeServerError(
        409,
        'Telegram account Morteza (@m_jamasb, ID 353112509) is already linked to another active connection on your account. Disconnect the other connection first.',
        'fa',
    );
    assert.match(genericLinked, /Morteza \(@m_jamasb, ID 353112509\)/);
    assert.match(genericLinked, /اتصال فعال دیگری/);

    const longEn =
        'You signed in with Telegram account ' +
        'A'.repeat(120) +
        ' (@long_user, ID 353112509), but this connection belongs to Telegram ID 258696319. Sign in with ID 258696319 or create a separate connection.';
    assert.equal(localizeServerError(409, longEn, 'en'), longEn);
});

void test('Telegram bot verification errors map to accurate Persian guidance', () => {
    assert.match(
        localizeServerError(422, 'Invalid or expired Telegram verification code.', 'fa'),
        /کد تأیید تلگرام نامعتبر/,
    );
    assert.match(localizeServerError(503, 'Telegram verification is not configured.', 'fa'), /پیکربندی نشده است/);
    assert.match(
        localizeServerError(409, 'Telegram account is already linked to another user.', 'fa'),
        /RoxiFile دیگر استفاده شده/,
    );
    assert.match(
        localizeServerError(409, 'Another Telegram account is already linked to this user.', 'fa'),
        /حساب تلگرام دیگر متصل شده/,
    );
    assert.match(localizeServerError(503, 'Email verification is disabled.', 'fa'), /تأیید ایمیل فعلاً غیرفعال است/);
});

void test('Local volume storage errors map to accurate Persian guidance', () => {
    assert.match(localizeServerError(409, 'Local volume storage is disabled.', 'fa'), /حجم محلی غیرفعال است/);
    assert.match(localizeServerError(409, 'Local volume storage is read-only.', 'fa'), /فقط‌خواندنی/);
    assert.match(
        localizeServerError(503, 'Persistent volume marker missing; mount not verified.', 'fa'),
        /نشانگر حجم پایدار پیدا نشد/,
    );
    assert.match(
        localizeServerError(409, 'Persistent volume marker does not match this object.', 'fa'),
        /همخوانی ندارد/,
    );
    assert.match(localizeServerError(507, 'Local volume storage quota exceeded.', 'fa'), /سهمیهٔ حجم ذخیره‌سازی محلی/);
    assert.match(localizeServerError(404, 'Local volume object not found.', 'fa'), /حجم ذخیره‌سازی محلی پیدا نشد/);
    assert.match(
        localizeServerError(422, 'Only verified unprotected catalog files can be stored on the local volume.', 'fa'),
        /تأییدشده و رمزنشدهٔ کاتالوگ/,
    );
    assert.match(localizeServerError(409, 'Local volume integrity verification failed.', 'fa'), /تأیید یکپارچگی فایل/);
    assert.match(
        localizeServerError(422, 'Empty objects cannot be uploaded to Telegram.', 'fa'),
        /فایل‌های خالی را نمی‌توان/,
    );
    assert.match(localizeServerError(409, 'Source S3 object changed during transfer.', 'fa'), /محتوای فایل مبدأ در S3/);
    assert.match(
        localizeServerError(409, 'Verified on Telegram, but deleting source S3 object failed; retry settlement.', 'fa'),
        /حذف نسخهٔ مبدأ از S3 ناموفق بود/,
    );
    assert.match(
        localizeServerError(422, 'Type DELETE to confirm permanent account deletion.', 'fa'),
        /عبارت DELETE را وارد کنید/,
    );
    assert.match(
        localizeServerError(
            409,
            'You are the last administrator; assign another administrator before deleting this account.',
            'fa',
        ),
        /آخرین مدیر سیستم/,
    );
    assert.match(
        localizeServerError(409, 'Active managed Telegram drives for other users depend on this account.', 'fa'),
        /درایوهای مدیریت‌شدهٔ تلگرام سایر کاربران/,
    );
    assert.match(
        localizeServerError(409, 'Finish or cancel active transfers before deleting your account.', 'fa'),
        /انتقال‌های فعال را تمام یا لغو کنید/,
    );
    assert.match(localizeServerError(422, 'Unknown consent purpose.', 'fa'), /موضوع رضایت نامعتبر/);
    assert.match(
        localizeServerError(
            409,
            'Policy version is outdated; review the current version before granting consent.',
            'fa',
        ),
        /نسخهٔ سیاست قدیمی است/,
    );
    assert.match(
        localizeServerError(
            422,
            'Protected (ROXIF001) files cannot be contributed or shared with optional programs.',
            'fa',
        ),
        /فایل‌های محافظت‌شده \(ROXIF001\)/,
    );
    assert.match(
        localizeServerError(403, 'Grant the separate AI model training consent before enabling model training.', 'fa'),
        /مجوز جداگانهٔ آموزش مدل/,
    );
    assert.match(localizeServerError(403, 'This MCP token is read-only.', 'fa'), /فقط‌خواندنی/);
});

void test('Music dossier and showcase errors map to accurate Persian guidance', () => {
    assert.match(
        localizeServerError(422, 'Protected (ROXIF001) tracks cannot be published to the public music showcase.', 'fa'),
        /ROXIF001/,
    );
    assert.match(
        localizeServerError(422, 'Protected (ROXIF001) tracks cannot be sent to AI drafting.', 'fa'),
        /پیش‌نویس هوش مصنوعی/,
    );
    assert.match(
        localizeServerError(
            403,
            'Enable AI processing in Consent Center or AI preferences before generating a music story draft.',
            'fa',
        ),
        /مرکز رضایت/,
    );
    assert.match(localizeServerError(422, 'Release year must be between 1850 and 2100.', 'fa'), /۱۸۵۰/);
    assert.match(localizeServerError(422, 'Lyrics format must be plain or lrc.', 'fa'), /plain یا lrc/);
    assert.match(localizeServerError(422, 'Comment cannot be empty.', 'fa'), /دیدگاه/);
});
