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
});
