import { useEffect, useState } from 'react';
import { useAccountText } from '@/components/account/AccountFields';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { errorLabel, json, mutate } from '@/lib/catalog-ui';
import { useLocale } from '@/lib/ui-preferences';

type TotpStatus = {
    enabled: boolean;
    pending: boolean;
    recovery_codes_remaining: number;
};

type TotpSetup = {
    secret_base32: string;
    otpauth_uri: string;
};

export function TwoFactorSection({ onPendingChange }: { onPendingChange?: (pending: boolean) => void }) {
    const t = useAccountText();
    const locale = useLocale();
    const [status, setStatus] = useState<TotpStatus | null>(null);
    const [setupData, setSetupData] = useState<TotpSetup | null>(null);
    const [recoveryCodes, setRecoveryCodes] = useState<string[] | null>(null);
    const [setupPassword, setSetupPassword] = useState('');
    const [confirmCode, setConfirmCode] = useState('');
    const [disablePassword, setDisablePassword] = useState('');
    const [disableCode, setDisableCode] = useState('');
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState<string | null>(null);
    const [notice, setNotice] = useState<string | null>(null);

    async function refreshStatus() {
        try {
            const next = await json<TotpStatus>('/account/two-factor');
            setStatus(next);
        } catch (err) {
            setError(errorLabel(err, locale));
        }
    }

    useEffect(() => {
        void refreshStatus();
    }, []);

    function markBusy(value: boolean) {
        setBusy(value);
        onPendingChange?.(value);
    }

    async function handleSetup(event: React.FormEvent) {
        event.preventDefault();
        setError(null);
        setNotice(null);
        markBusy(true);
        try {
            const res = await mutate<TotpSetup>('/account/two-factor/setup', 'POST', {
                current_password: setupPassword,
            });
            setSetupData(res);
            setRecoveryCodes(null);
            setSetupPassword('');
            await refreshStatus();
        } catch (err) {
            setSetupPassword('');
            setError(errorLabel(err, locale));
        } finally {
            markBusy(false);
        }
    }

    async function handleConfirm(event: React.FormEvent) {
        event.preventDefault();
        setError(null);
        setNotice(null);
        markBusy(true);
        try {
            const res = await mutate<{ enabled: boolean; recovery_codes: string[] }>(
                '/account/two-factor/confirm',
                'POST',
                { code: confirmCode },
            );
            setRecoveryCodes(res.recovery_codes);
            setSetupData(null);
            setConfirmCode('');
            setNotice(
                t(
                    'Two-factor authentication is now enabled. Store these recovery codes safely.',
                    'احراز هویت دومرحله‌ای فعال شد. کدهای بازیابی زیر را در جای امن نگه دارید.',
                ),
            );
            await refreshStatus();
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            markBusy(false);
        }
    }

    async function handleDisable(event: React.FormEvent) {
        event.preventDefault();
        setError(null);
        setNotice(null);
        markBusy(true);
        try {
            await mutate('/account/two-factor', 'DELETE', {
                current_password: disablePassword,
                code: disableCode,
            });
            setDisablePassword('');
            setDisableCode('');
            setRecoveryCodes(null);
            setSetupData(null);
            setNotice(t('Two-factor authentication disabled.', 'احراز هویت دومرحله‌ای غیرفعال شد.'));
            await refreshStatus();
        } catch (err) {
            setDisablePassword('');
            setError(errorLabel(err, locale));
        } finally {
            markBusy(false);
        }
    }

    return (
        <div className="space-y-4">
            <div className="flex flex-wrap items-center gap-2 text-sm">
                <span className="font-medium">{t('Authenticator app (TOTP)', 'برنامه احراز هویت (TOTP)')}</span>
                {status ? (
                    <Badge variant={status.enabled ? 'secondary' : 'outline'}>
                        {status.enabled
                            ? t('Enabled', 'فعال')
                            : status.pending
                              ? t('Pending confirmation', 'در انتظار تایید')
                              : t('Not enabled', 'غیرفعال')}
                    </Badge>
                ) : null}
                {status?.enabled && (
                    <span className="text-xs text-muted-foreground">
                        {t(
                            `${status.recovery_codes_remaining} recovery codes remaining`,
                            `${status.recovery_codes_remaining} کد بازیابی باقی‌مانده`,
                        )}
                    </span>
                )}
            </div>

            {error && (
                <p role="alert" className="text-sm text-danger-text">
                    {error}
                </p>
            )}
            {notice && (
                <p role="status" className="text-sm text-muted-foreground">
                    {notice}
                </p>
            )}

            {recoveryCodes && (
                <div className="space-y-2 rounded-md border bg-muted/40 p-3">
                    <p className="text-xs font-medium">
                        {t('One-time recovery codes (shown once):', 'کدهای بازیابی یک‌بارمصرف (فقط یک بار نمایش):')}
                    </p>
                    <ul dir="ltr" className="grid grid-cols-2 gap-1.5 font-mono text-xs sm:grid-cols-4">
                        {recoveryCodes.map((code) => (
                            <li key={code} className="rounded bg-background px-2 py-1 text-center">
                                {code}
                            </li>
                        ))}
                    </ul>
                </div>
            )}

            {!status?.enabled && (
                <form onSubmit={handleSetup} className="max-w-sm space-y-3">
                    <div className="space-y-1.5">
                        <Label htmlFor="totp-setup-password" className="text-xs">
                            {t('Confirm current password to enroll', 'تایید رمز عبور فعلی برای راه‌اندازی')}
                        </Label>
                        <Input
                            id="totp-setup-password"
                            type="password"
                            autoComplete="current-password"
                            value={setupPassword}
                            onChange={(e) => setSetupPassword(e.target.value)}
                            required
                        />
                    </div>
                    <Button type="submit" disabled={busy}>
                        {setupData || status?.pending
                            ? t('Regenerate TOTP secret', 'ساخت کلید جدید TOTP')
                            : t('Set up two-factor app', 'راه‌اندازی تایید دومرحله‌ای')}
                    </Button>
                </form>
            )}

            {setupData && !status?.enabled && (
                <form onSubmit={handleConfirm} className="space-y-3 rounded-md border bg-muted/20 p-3">
                    <div className="space-y-1">
                        <p className="text-xs font-medium">
                            {t(
                                'Enter this secret in your authenticator app:',
                                'این کلید را در برنامه Authenticator وارد کنید:',
                            )}
                        </p>
                        <pre dir="ltr" className="overflow-x-auto rounded bg-background p-2 font-mono text-xs">
                            {setupData.secret_base32}
                        </pre>
                        <p dir="ltr" className="break-all font-mono text-[11px] text-muted-foreground">
                            {setupData.otpauth_uri}
                        </p>
                    </div>
                    <div className="flex max-w-xs items-end gap-2">
                        <div className="flex-1 space-y-1">
                            <Label htmlFor="totp-confirm-code" className="text-xs">
                                {t('6-digit verification code', 'کد ۶ رقمی تایید')}
                            </Label>
                            <Input
                                id="totp-confirm-code"
                                dir="ltr"
                                inputMode="numeric"
                                maxLength={12}
                                value={confirmCode}
                                onChange={(e) => setConfirmCode(e.target.value)}
                                placeholder="123456"
                                required
                            />
                        </div>
                        <Button type="submit" disabled={busy}>
                            {t('Confirm', 'تایید و فعال‌سازی')}
                        </Button>
                    </div>
                </form>
            )}

            {status?.enabled && (
                <form onSubmit={handleDisable} className="max-w-sm space-y-3 border-t pt-4">
                    <p className="text-xs font-medium">
                        {t('Disable two-factor authentication', 'غیرفعال‌سازی تایید دومرحله‌ای')}
                    </p>
                    <div className="space-y-1.5">
                        <Label htmlFor="totp-disable-password" className="text-xs">
                            {t('Current password', 'رمز عبور فعلی')}
                        </Label>
                        <Input
                            id="totp-disable-password"
                            type="password"
                            autoComplete="current-password"
                            value={disablePassword}
                            onChange={(e) => setDisablePassword(e.target.value)}
                            required
                        />
                    </div>
                    <div className="space-y-1.5">
                        <Label htmlFor="totp-disable-code" className="text-xs">
                            {t('6-digit TOTP or recovery code', 'کد ۶ رقمی یا کد بازیابی')}
                        </Label>
                        <Input
                            id="totp-disable-code"
                            dir="ltr"
                            value={disableCode}
                            onChange={(e) => setDisableCode(e.target.value)}
                            placeholder="123456"
                            required
                        />
                    </div>
                    <Button type="submit" variant="destructive" disabled={busy}>
                        {t('Disable two-factor', 'غیرفعال‌سازی 2FA')}
                    </Button>
                </form>
            )}
        </div>
    );
}
