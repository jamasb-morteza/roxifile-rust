import {
    Activity,
    Download,
    Fingerprint,
    KeyRound,
    Link2,
    ShieldAlert,
    ShieldCheck,
    Trash2,
    UserCheck,
} from 'lucide-react';
import { useCallback, useEffect, useState } from 'react';
import { Link } from '@inertiajs/react';
import { AccountField, useAccountText } from '@/components/account/AccountFields';
import { Badge } from '@/components/ui/badge';
import { Button, buttonVariants } from '@/components/ui/button';
import { errorLabel, json, mutate } from '@/lib/catalog-ui';
import { clearOfflineSessionOnLogout } from '@/lib/offline-files';
import { useLocale } from '@/lib/ui-preferences';

interface SecurityAuditItem {
    id: string;
    event_type: string;
    summary: string;
    created_at_unix: string;
    actor_is_self: boolean;
}

interface ActiveShareSummary {
    id: string;
    target_kind: string;
    target_id: string;
    audience: string;
    allow_download: boolean;
    download_count: number;
    max_downloads: number | null;
    expires_at_unix: string | null;
    created_at_unix: string;
}

interface TrustedRecipientSummary {
    id: string;
    recipient_user_id: string;
    recipient_device_id: string;
    verified_fingerprint: string;
    label: string | null;
    trusted_at_unix: string;
}

interface ProtectionDeviceSummary {
    id: string;
    name: string;
    fingerprint: string;
    algorithm: string;
    status: string;
    verified_at_unix: string | null;
    created_at_unix: string;
}

interface TelegramConnectionItem {
    id: string;
    kind: string;
    label?: string;
    state: string;
}

interface SecurityOverviewResponse {
    session_inventory_supported: boolean;
    telegram_connections: TelegramConnectionItem[];
    active_shares: ActiveShareSummary[];
    trusted_recipients: TrustedRecipientSummary[];
    protection_devices: ProtectionDeviceSummary[];
    audit_events: SecurityAuditItem[];
    deletion_blockers: string[];
}

export function SecurityOverviewSection({
    ownerId,
    onPendingChange,
}: {
    ownerId?: string;
    onPendingChange?: (pending: boolean) => void;
}) {
    const t = useAccountText();
    const locale = useLocale();
    const [data, setData] = useState<SecurityOverviewResponse | null>(null);
    const [loading, setLoading] = useState(true);
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState('');
    const [notice, setNotice] = useState('');
    const [deletePassword, setDeletePassword] = useState('');
    const [deleteConfirm, setDeleteConfirm] = useState('');

    const setWorking = useCallback(
        (next: boolean) => {
            setBusy(next);
            onPendingChange?.(next);
        },
        [onPendingChange],
    );

    const load = useCallback(async () => {
        setLoading(true);
        setError('');
        try {
            const payload = await json<SecurityOverviewResponse>('/account/security-overview');
            setData(payload);
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setLoading(false);
        }
    }, [locale]);

    useEffect(() => {
        void load();
    }, [load]);

    const formatDate = (unix: string) => new Date(Number(unix) * 1000).toLocaleString(locale === 'fa' ? 'fa-IR' : 'en');

    async function revokeItem(endpoint: string, successMessage: string) {
        setWorking(true);
        setError('');
        setNotice('');
        try {
            await mutate(endpoint, 'DELETE');
            setNotice(successMessage);
            await load();
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setWorking(false);
        }
    }

    async function handleDeleteAccount(event: React.FormEvent) {
        event.preventDefault();
        setWorking(true);
        setError('');
        setNotice('');
        try {
            await mutate('/account', 'DELETE', {
                password: deletePassword,
                confirmation: deleteConfirm.trim(),
            });
            await clearOfflineSessionOnLogout(ownerId ?? null);
            window.location.assign('/');
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setWorking(false);
            setDeletePassword('');
        }
    }

    return (
        <div className="space-y-6" data-security-overview>
            <div className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-border/75 bg-muted/20 p-3.5">
                <div className="space-y-0.5 text-sm">
                    <p className="font-medium">{t('Privacy & security transparency', 'شفافیت امنیت و حریم خصوصی')}</p>
                    <p className="text-xs text-muted-foreground">
                        {t(
                            'Review security activity, active shares, trusted fingerprints, export your data, or permanently delete your account.',
                            'رویدادهای امنیتی، اشتراک‌های فعال، اثر انگشت‌های مورد اعتماد را بررسی کنید، از داده‌هایتان خروجی بگیرید یا حساب را برای همیشه حذف کنید.',
                        )}
                    </p>
                </div>
                <div className="flex flex-wrap items-center gap-2">
                    <Link href="/privacy" className={buttonVariants({ variant: 'outline', size: 'sm' })}>
                        <ShieldCheck className="size-3.5" aria-hidden="true" />
                        {t('Privacy policy', 'سیاست حریم خصوصی')}
                    </Link>
                    <a
                        href="/account/data-export?download=1"
                        data-account-export-link
                        className={buttonVariants({ variant: 'outline', size: 'sm' })}
                    >
                        <Download className="size-3.5" aria-hidden="true" />
                        {t('Export data (JSON)', 'خروجی داده‌ها (JSON)')}
                    </a>
                </div>
            </div>

            {error && (
                <p
                    role="alert"
                    className="rounded-lg border border-destructive/40 bg-destructive/10 p-3 text-sm text-destructive"
                >
                    {error}
                </p>
            )}
            {notice && (
                <p
                    role="status"
                    className="rounded-lg border border-emerald-500/30 bg-emerald-500/10 p-3 text-sm text-foreground"
                >
                    {notice}
                </p>
            )}

            {loading && (
                <p className="text-sm text-muted-foreground">
                    {t('Loading security overview…', 'در حال بارگذاری وضعیت امنیتی…')}
                </p>
            )}

            {!loading && data && (
                <>
                    <section className="space-y-2.5" aria-labelledby="sec-activity-heading">
                        <h3 id="sec-activity-heading" className="flex items-center gap-2 text-sm font-semibold">
                            <Activity className="size-4 text-sky-600 dark:text-sky-400" aria-hidden="true" />
                            {t('Recent security activity', 'فعالیت‌های امنیتی اخیر')}
                        </h3>
                        {data.audit_events.length === 0 ? (
                            <p className="text-xs text-muted-foreground">
                                {t('No security events recorded yet.', 'هنوز رویداد امنیتی ثبت نشده است.')}
                            </p>
                        ) : (
                            <ul className="divide-y divide-border/60 rounded-xl border border-border/75 bg-card">
                                {data.audit_events.slice(0, 15).map((event) => (
                                    <li
                                        key={event.id}
                                        className="flex flex-wrap items-center justify-between gap-2 px-3.5 py-2.5 text-xs"
                                    >
                                        <div className="min-w-0 space-y-0.5">
                                            <p className="font-medium">{event.summary}</p>
                                            <p className="font-mono text-[11px] text-muted-foreground">
                                                {event.event_type}
                                            </p>
                                        </div>
                                        <span className="text-[11px] text-muted-foreground">
                                            {formatDate(event.created_at_unix)}
                                        </span>
                                    </li>
                                ))}
                            </ul>
                        )}
                    </section>

                    <section className="space-y-2.5" aria-labelledby="sec-shares-heading">
                        <h3 id="sec-shares-heading" className="flex items-center gap-2 text-sm font-semibold">
                            <Link2 className="size-4 text-emerald-600 dark:text-emerald-400" aria-hidden="true" />
                            {t('Active share links', 'لینک‌های اشتراک فعال')} ({data.active_shares.length})
                        </h3>
                        {data.active_shares.length === 0 ? (
                            <p className="text-xs text-muted-foreground">
                                {t('No active share links.', 'لینک اشتراک فعالی وجود ندارد.')}
                            </p>
                        ) : (
                            <ul className="space-y-2">
                                {data.active_shares.map((share) => (
                                    <li
                                        key={share.id}
                                        data-active-share={share.id}
                                        className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-border/75 bg-card p-3 text-xs"
                                    >
                                        <div className="space-y-0.5">
                                            <p className="font-medium">
                                                {share.target_kind} #{share.target_id} ·{' '}
                                                <Badge variant="outline">{share.audience}</Badge>
                                            </p>
                                            <p className="text-muted-foreground">
                                                {t('Downloads:', 'دانلودها:')} {share.download_count}
                                                {share.max_downloads ? ` / ${share.max_downloads}` : ''} ·{' '}
                                                {formatDate(share.created_at_unix)}
                                            </p>
                                        </div>
                                        <Button
                                            type="button"
                                            size="sm"
                                            variant="outline"
                                            disabled={busy}
                                            onClick={() =>
                                                void revokeItem(
                                                    `/sharing/links/${share.id}`,
                                                    t('Share link revoked.', 'لینک اشتراک لغو شد.'),
                                                )
                                            }
                                        >
                                            {t('Revoke', 'لغو دسترسی')}
                                        </Button>
                                    </li>
                                ))}
                            </ul>
                        )}
                    </section>

                    <div className="grid gap-4 md:grid-cols-2">
                        <section className="space-y-2.5" aria-labelledby="sec-trusted-heading">
                            <h3 id="sec-trusted-heading" className="flex items-center gap-2 text-sm font-semibold">
                                <UserCheck className="size-4 text-violet-600 dark:text-violet-400" aria-hidden="true" />
                                {t('Trusted recipient fingerprints', 'اثر انگشت گیرندگان مورد اعتماد')} (
                                {data.trusted_recipients.length})
                            </h3>
                            {data.trusted_recipients.length === 0 ? (
                                <p className="text-xs text-muted-foreground">
                                    {t('No trusted recipients pinned.', 'گیرندهٔ مورد اعتمادی ثبت نشده است.')}
                                </p>
                            ) : (
                                <ul className="space-y-2">
                                    {data.trusted_recipients.map((item) => (
                                        <li
                                            key={item.id}
                                            className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-border/75 bg-card p-3 text-xs"
                                        >
                                            <div className="min-w-0 space-y-0.5">
                                                <p className="font-medium">
                                                    {item.label ||
                                                        t('Recipient', 'گیرنده') + ` #${item.recipient_user_id}`}
                                                </p>
                                                <p
                                                    className="truncate font-mono text-[11px] text-muted-foreground"
                                                    dir="ltr"
                                                >
                                                    {item.verified_fingerprint.slice(0, 20)}…
                                                </p>
                                            </div>
                                            <Button
                                                type="button"
                                                size="sm"
                                                variant="outline"
                                                disabled={busy}
                                                onClick={() =>
                                                    void revokeItem(
                                                        `/protection/trusted-recipients/${item.id}`,
                                                        t('Trusted recipient revoked.', 'اعتماد به گیرنده لغو شد.'),
                                                    )
                                                }
                                            >
                                                {t('Revoke', 'لغو')}
                                            </Button>
                                        </li>
                                    ))}
                                </ul>
                            )}
                        </section>

                        <section className="space-y-2.5" aria-labelledby="sec-devices-heading">
                            <h3 id="sec-devices-heading" className="flex items-center gap-2 text-sm font-semibold">
                                <Fingerprint
                                    className="size-4 text-indigo-600 dark:text-indigo-400"
                                    aria-hidden="true"
                                />
                                {t('Active E2EE device keys', 'کلیدهای فعال رمزنگاری دستگاه')} (
                                {data.protection_devices.length})
                            </h3>
                            {data.protection_devices.length === 0 ? (
                                <p className="text-xs text-muted-foreground">
                                    {t('No active E2EE devices.', 'کلید دستگاه فعالی وجود ندارد.')}
                                </p>
                            ) : (
                                <ul className="space-y-2">
                                    {data.protection_devices.map((dev) => (
                                        <li
                                            key={dev.id}
                                            className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-border/75 bg-card p-3 text-xs"
                                        >
                                            <div className="min-w-0 space-y-0.5">
                                                <p className="font-medium">
                                                    {dev.name} <Badge variant="outline">{dev.status}</Badge>
                                                </p>
                                                <p
                                                    className="truncate font-mono text-[11px] text-muted-foreground"
                                                    dir="ltr"
                                                >
                                                    {dev.fingerprint.slice(0, 20)}…
                                                </p>
                                            </div>
                                            <Button
                                                type="button"
                                                size="sm"
                                                variant="outline"
                                                disabled={busy}
                                                onClick={() =>
                                                    void revokeItem(
                                                        `/protection/devices/${dev.id}`,
                                                        t('Device key revoked.', 'کلید دستگاه باطل شد.'),
                                                    )
                                                }
                                            >
                                                {t('Revoke', 'ابطال')}
                                            </Button>
                                        </li>
                                    ))}
                                </ul>
                            )}
                        </section>
                    </div>

                    <section className="space-y-2" aria-labelledby="sec-tg-heading">
                        <h3 id="sec-tg-heading" className="flex items-center gap-2 text-sm font-semibold">
                            <KeyRound className="size-4 text-amber-600 dark:text-amber-400" aria-hidden="true" />
                            {t('Connected Telegram sessions', 'نشست‌های متصل تلگرام')} (
                            {data.telegram_connections.length})
                        </h3>
                        <p className="text-xs text-muted-foreground">
                            {t(
                                'Manage or disconnect individual Telegram accounts under the Telegram connections tab.',
                                'حساب‌های تلگرام را در تب اتصالات تلگرام مدیریت یا قطع کنید.',
                            )}
                        </p>
                    </section>

                    <section
                        data-delete-account-section
                        className="space-y-3 rounded-xl border border-destructive/40 bg-destructive/5 p-4"
                        aria-labelledby="delete-account-heading"
                    >
                        <div className="flex items-center gap-2 text-sm font-semibold text-destructive">
                            <Trash2 className="size-4" aria-hidden="true" />
                            <h3 id="delete-account-heading">
                                {t('Delete account permanently', 'حذف دائمی حساب کاربری')}
                            </h3>
                        </div>
                        <p className="text-xs leading-6 text-muted-foreground">
                            {t(
                                'Export your data first. Deleting your account permanently erases your profile, sessions, Telegram snapshots, catalog metadata, shares, device keys, and local spool files from RoxiFile. This cannot be undone.',
                                'ابتدا از داده‌هایتان خروجی بگیرید. حذف حساب، پروفایل، نشست‌ها، کلیدهای نشست تلگرام، فرادادهٔ کاتالوگ، اشتراک‌ها، کلیدهای دستگاه و فایل‌های محلی spool را برای همیشه از RoxiFile پاک می‌کند و قابل بازگشت نیست.',
                            )}
                        </p>
                        {data.deletion_blockers.length > 0 && (
                            <div className="space-y-1 rounded-lg border border-amber-500/35 bg-amber-500/10 p-3 text-xs">
                                <p className="flex items-center gap-1.5 font-medium">
                                    <ShieldAlert
                                        className="size-3.5 text-amber-600 dark:text-amber-400"
                                        aria-hidden="true"
                                    />
                                    {t('Account deletion is currently blocked:', 'حذف حساب در حال حاضر مجاز نیست:')}
                                </p>
                                <ul className="list-disc space-y-0.5 ps-5">
                                    {data.deletion_blockers.map((blocker, idx) => (
                                        <li key={idx}>{errorLabel(new Error(blocker), locale)}</li>
                                    ))}
                                </ul>
                            </div>
                        )}
                        <form className="max-w-sm space-y-3" onSubmit={(e) => void handleDeleteAccount(e)}>
                            <AccountField
                                id="delete-account-password"
                                label={t('Current password', 'رمز عبور فعلی')}
                                name="password"
                                type="password"
                                autoComplete="current-password"
                                required
                                value={deletePassword}
                                onChange={(e) => setDeletePassword(e.target.value)}
                            />
                            <AccountField
                                id="delete-account-confirm"
                                label={t('Type DELETE to confirm', 'برای تأیید عبارت DELETE را بنویسید')}
                                name="confirmation"
                                required
                                maxLength={16}
                                autoComplete="off"
                                value={deleteConfirm}
                                onChange={(e) => setDeleteConfirm(e.target.value)}
                            />
                            <Button
                                type="submit"
                                variant="destructive"
                                disabled={
                                    busy ||
                                    data.deletion_blockers.length > 0 ||
                                    deleteConfirm.trim() !== 'DELETE' ||
                                    !deletePassword
                                }
                            >
                                <Trash2 className="size-3.5" aria-hidden="true" />
                                {t('Permanently delete account', 'حذف دائمی حساب')}
                            </Button>
                        </form>
                    </section>
                </>
            )}
        </div>
    );
}
