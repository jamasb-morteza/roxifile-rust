import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { useToastAlert } from '@/hooks/use-toast-feedback';
import { type ComponentProps } from 'react';
import { useLocale } from '../../lib/ui-preferences';
import { localizeValidationMessage } from '../../lib/localized-errors';

export function useAccountText() {
    const locale = useLocale();
    return (en: string, fa: string) => (locale === 'fa' ? fa : en);
}

const statuses: Record<string, string> = {
    'If that email has an account, a reset link has been sent.':
        'اگر حسابی با این ایمیل وجود داشته باشد، پیوند بازیابی ارسال شده است.',
    'Your password has been reset.': 'رمز عبور بازنشانی شد.',
    'Verification link requested.': 'درخواست پیوند تأیید ثبت شد.',
    'User updated.': 'کاربر به‌روزرسانی شد.',
    'Pending Telegram connection created. Complete authorization from the local CLI.':
        'اتصال در انتظار احراز هویت ایجاد شد. احراز هویت را با CLI محلی تکمیل کنید.',
    'Profile updated.': 'پروفایل به‌روزرسانی شد.',
    'Password updated.': 'رمز عبور به‌روزرسانی شد.',
    'Other sessions revoked.': 'نشست‌های دیگر لغو شدند.',
    'Password confirmed for five minutes.': 'رمز عبور برای پنج دقیقه تأیید شد.',
    'If a linked Telegram account matches, a verification code has been sent.':
        'اگر حساب تلگرام متصلی یافت شود، کد تأیید ارسال خواهد شد.',
    'Telegram account linked.': 'حساب تلگرام با موفقیت متصل شد.',
    'Telegram verification code sent.': 'کد تأیید به تلگرام ارسال شد.',
    'If a linked Telegram account matches, a recovery code has been sent.':
        'اگر حساب تلگرام متصلی یافت شود، کد بازیابی ارسال خواهد شد.',
    'Telegram verification link refreshed.': 'لینک جدید تأیید تلگرام ساخته شد.',
    'Account verified via Telegram.': 'حساب شما با موفقیت از طریق تلگرام تأیید شد.',
};

export function AccountStatus({ status }: { status: unknown }) {
    const locale = useLocale();
    const message = typeof status === 'string' ? (locale === 'fa' ? (statuses[status] ?? status) : status) : null;
    useToastAlert(message, { id: 'account-status', type: 'success', duration: 5500 });
    return null;
}

type FieldProps = ComponentProps<typeof Input> & {
    id: string;
    label: string;
    error?: string;
};

export function AccountField({ id, label, error, ...props }: FieldProps) {
    const locale = useLocale();
    return (
        <div className="space-y-2">
            <Label htmlFor={id}>{label}</Label>
            <Input
                id={id}
                {...props}
                aria-invalid={!!error || undefined}
                aria-describedby={error ? id + '-error' : undefined}
            />
            {error && (
                <p id={id + '-error'} role="alert" className="text-sm text-danger-text wrap-break-word">
                    {localizeValidationMessage(error, locale)}
                </p>
            )}
        </div>
    );
}
