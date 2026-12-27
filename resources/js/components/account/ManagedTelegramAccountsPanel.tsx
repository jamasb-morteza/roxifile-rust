import { AlertTriangle, CheckCircle2, LoaderCircle, Plus, RefreshCw, Save, ShieldCheck } from 'lucide-react';
import { useCallback, useEffect, useId, useState } from 'react';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import {
    Dialog,
    DialogClose,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { AppSelect } from '@/components/ui/select';
import { errorLabel, json, mutate, RequestError } from '@/lib/catalog-ui';
import type { Locale } from '@/lib/catalog-ui';
import { storageSize } from '@/lib/storage-usage';

type Account = {
    id: string;
    session_id: string;
    telegram_account_id: string;
    state: 'paused' | 'pairing';
    label: string;
    username: string;
    quota_mib: number;
    max_file_mib: number;
    max_users: number;
    allow_channel_drives: boolean;
    allow_group_drives: boolean;
    allow_inbox: boolean;
    healthy: boolean;
    username_verified: boolean;
};
type Candidate = { id: string; kind: string; label: string; state: string; shared_enabled: boolean };
type Draft = Pick<
    Account,
    | 'label'
    | 'username'
    | 'quota_mib'
    | 'max_file_mib'
    | 'max_users'
    | 'state'
    | 'allow_channel_drives'
    | 'allow_group_drives'
    | 'allow_inbox'
>;
const draftOf = (account: Account): Draft => ({
    label: account.label,
    username: account.username,
    quota_mib: account.quota_mib,
    max_file_mib: account.max_file_mib,
    max_users: account.max_users,
    state: account.state,
    allow_channel_drives: Boolean(account.allow_channel_drives),
    allow_group_drives: Boolean(account.allow_group_drives),
    allow_inbox: Boolean(account.allow_inbox),
});

type AccountCapacity = {
    id: string;
    label: string;
    state: string;
    healthy: boolean;
    username_verified: boolean;
    used_bytes: string;
    pending_bytes: string;
    fleet_ceiling_bytes: string;
    storage_utilization_percent: number;
    active_beneficiaries: number;
    max_users: number;
    permission_lost_drives: number;
    drive_quota_overages: number;
    outbox_pending: number;
    outbox_failed: number;
};

type OperationalAlert = {
    id: string;
    managed_account_id: string;
    alert_key: string;
    severity: 'info' | 'warning' | 'critical';
    category: string;
    message: string;
    state: 'open' | 'acknowledged' | 'resolved';
};

type ReconciliationRun = {
    id: string;
    accounts_checked: number;
    drives_checked: number;
    stale_workspace_grants_revoked: number;
    expired_challenges_swept: number;
    permission_lost_drives: number;
    quota_drift_accounts: number;
    alerts_raised: number;
    created_at_unix: string;
};

type OpsOverview = {
    accounts: AccountCapacity[];
    alerts: OperationalAlert[];
    recent_runs: ReconciliationRun[];
    outbox_pending: number;
    outbox_failed: number;
};

function fmtBytes(raw: string): string {
    try {
        const val = BigInt(raw);
        return storageSize(val < 0n ? 0n : val);
    } catch {
        return raw;
    }
}

export function ManagedTelegramAccountsPanel({ locale, connections }: { locale: Locale; connections: Candidate[] }) {
    const fa = locale === 'fa';
    const t = (en: string, faText: string) => (fa ? faText : en);
    const [accounts, setAccounts] = useState<Account[]>([]);
    const [drafts, setDrafts] = useState<Record<string, Draft>>({});
    const [ops, setOps] = useState<OpsOverview | null>(null);
    const [sessionId, setSessionId] = useState('');
    const [busy, setBusy] = useState<string | null>(null);
    const [loading, setLoading] = useState(false);
    const [error, setError] = useState<string | null>(null);
    const [notice, setNotice] = useState<string | null>(null);
    const [registerOpen, setRegisterOpen] = useState(false);
    const [editingId, setEditingId] = useState<string | null>(null);

    const load = useCallback(async () => {
        setLoading(true);
        try {
            const rows = await json<Account[]>('/admin/managed-telegram-accounts');
            setAccounts(rows);
            setDrafts(Object.fromEntries(rows.map((row) => [row.id, draftOf(row)])));
            setError(null);
            try {
                setOps(await json<OpsOverview>('/admin/managed-telegram-accounts/ops'));
            } catch {
                setOps(null);
            }
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setLoading(false);
        }
    }, [locale]);
    useEffect(() => {
        void load();
    }, [load]);

    const runReconcile = async () => {
        setBusy('reconcile');
        setError(null);
        setNotice(null);
        try {
            const run = await mutate<ReconciliationRun>('/admin/managed-telegram-accounts/reconcile', 'POST');
            setNotice(
                t(
                    `Reconciliation #${run.id} completed: ${run.stale_workspace_grants_revoked} stale grant(s) revoked, ${run.expired_challenges_swept} challenge(s) swept, ${run.alerts_raised} alert(s) raised.`,
                    `تطبیق #${run.id} انجام شد: ${run.stale_workspace_grants_revoked} مجوز منقضی‌شده لغو شد، ${run.expired_challenges_swept} چالش پاک‌سازی شد، ${run.alerts_raised} هشدار ثبت شد.`,
                ),
            );
            await load();
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(null);
        }
    };

    const acknowledgeAlert = async (alertId: string) => {
        setBusy(`ack:${alertId}`);
        setError(null);
        setNotice(null);
        try {
            await mutate<OperationalAlert>(`/admin/managed-telegram-accounts/alerts/${alertId}/acknowledge`, 'POST');
            setNotice(t('Operational alert acknowledged.', 'هشدار عملیاتی تأیید شد.'));
            await load();
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(null);
        }
    };

    const patchDraft = (id: string, patch: Partial<Draft>) => {
        setDrafts((current) => ({ ...current, [id]: { ...current[id], ...patch } }));
    };

    const validateField = async (id: string, field: keyof Draft) => {
        const token = document.querySelector<HTMLMetaElement>('meta[name="csrf-token"]')?.content;
        try {
            await json('/admin/managed-telegram-accounts/' + id, {
                method: 'PATCH',
                headers: {
                    'Content-Type': 'application/json',
                    Precognition: 'true',
                    'Precognition-Validate-Only': field,
                    ...(token ? { 'X-CSRF-TOKEN': token } : {}),
                },
                body: JSON.stringify(drafts[id]),
            });
            setError(null);
        } catch (err) {
            if (err instanceof RequestError && err.validationErrors) setError(errorLabel(err, locale));
        }
    };

    const register = async () => {
        if (!sessionId) return;
        setBusy('register');
        setError(null);
        setNotice(null);
        try {
            await json('/admin/managed-telegram-accounts/' + sessionId, {
                method: 'PUT',
                headers: {
                    'X-CSRF-TOKEN': document.querySelector<HTMLMetaElement>('meta[name="csrf-token"]')?.content ?? '',
                },
            });
            setSessionId('');
            setNotice(t('Registered in paused mode.', 'حساب در وضعیت متوقف ثبت شد.'));
            await load();
            setRegisterOpen(false);
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(null);
        }
    };

    const save = async (id: string) => {
        const draft = drafts[id];
        if (!draft) return;
        setBusy(id);
        setError(null);
        setNotice(null);
        try {
            await mutate('/admin/managed-telegram-accounts/' + id, 'PATCH', {
                ...draft,
                username: draft.username.replace(/^@/, ''),
            });
            setNotice(t('Settings saved.', 'تنظیمات ذخیره شد.'));
            await load();
            setEditingId(null);
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(null);
        }
    };

    const eligible = connections.filter(
        (item) =>
            item.kind === 'personal' &&
            item.state === 'authorized' &&
            !item.shared_enabled &&
            !accounts.some((entry) => entry.session_id === item.id),
    );

    return (
        <section className="space-y-4" aria-labelledby="managed-telegram-title" data-managed-telegram>
            <div className="flex flex-wrap items-center justify-between gap-3">
                <div className="min-w-0">
                    <h3 id="managed-telegram-title" className="text-sm font-semibold">
                        {t('Managed Telegram storage', 'فضای تلگرام مدیریت‌شده')}
                    </h3>
                    <p className="mt-1 max-w-2xl text-xs leading-relaxed text-muted-foreground">
                        {t(
                            'Pair a dedicated account to accept connection requests. Storage stays paused until access controls are complete.',
                            'برای پذیرش درخواست‌های اتصال از حساب اختصاصی استفاده کنید. ذخیره‌سازی تا تکمیل کنترل دسترسی متوقف می‌ماند.',
                        )}
                    </p>
                </div>
                <div className="flex flex-wrap items-center gap-2">
                    <Button type="button" variant="outline" size="sm" onClick={() => void load()} disabled={loading}>
                        <RefreshCw className={'size-3.5' + (loading ? ' animate-spin' : '')} aria-hidden="true" />
                        {t('Refresh', 'به‌روزرسانی')}
                    </Button>
                    {eligible.length > 0 && (
                        <Button
                            type="button"
                            size="sm"
                            onClick={() => {
                                setError(null);
                                setSessionId('');
                                setRegisterOpen(true);
                            }}
                        >
                            <Plus className="size-3.5" />
                            {t('Register account', 'ثبت حساب')}
                        </Button>
                    )}
                </div>
            </div>
            {!editingId && !registerOpen && error && (
                <p role="alert" className="text-sm text-destructive">
                    {error}
                </p>
            )}
            {notice && (
                <p role="status" className="text-sm text-emerald-700 dark:text-emerald-300">
                    {notice}
                </p>
            )}
            {registerOpen && eligible.length > 0 && (
                <Dialog
                    open={registerOpen}
                    onOpenChange={(open) => {
                        if (!busy) {
                            setRegisterOpen(open);
                            setError(null);
                        }
                    }}
                >
                    <DialogContent
                        className="max-h-[90dvh] grid-cols-[minmax(0,1fr)] overflow-y-auto p-4 sm:p-6 sm:max-w-lg"
                        data-managed-register-modal
                    >
                        <DialogHeader className="pe-5 text-start">
                            <DialogTitle>{t('Register managed account', 'ثبت حساب مدیریت‌شده')}</DialogTitle>
                            <DialogDescription>
                                {t(
                                    'Choose a dedicated authorized personal Telegram account.',
                                    'یک حساب شخصی اختصاصی و احرازشدهٔ تلگرام انتخاب کنید.',
                                )}
                            </DialogDescription>
                        </DialogHeader>
                        {error && (
                            <p role="alert" className="text-sm text-danger-text">
                                {error}
                            </p>
                        )}
                        <div className="space-y-1">
                            <div className="min-w-56 flex-1 space-y-1">
                                <Label htmlFor="managed-telegram-session">
                                    {t('Authorized personal account', 'حساب شخصی احرازشده')}
                                </Label>
                                <AppSelect
                                    id="managed-telegram-session"
                                    aria-label={t('Authorized personal account', 'حساب شخصی احرازشده')}
                                    value={sessionId}
                                    onValueChange={setSessionId}
                                    options={[
                                        { value: '', label: t('Select an account', 'انتخاب حساب') },
                                        ...eligible.map((item) => ({
                                            value: item.id,
                                            label: `${item.label} · #${item.id}`,
                                        })),
                                    ]}
                                />
                            </div>
                        </div>
                        <DialogFooter>
                            <DialogClose render={<Button type="button" variant="outline" />}>
                                {t('Cancel', 'انصراف')}
                            </DialogClose>
                            <Button
                                type="button"
                                loading={busy !== null}
                                onClick={() => void register()}
                                disabled={!sessionId}
                            >
                                {busy === 'register' ? (
                                    <LoaderCircle className="size-3.5 animate-spin" />
                                ) : (
                                    <Plus className="size-3.5" />
                                )}
                                {t('Register paused account', 'ثبت حساب متوقف')}
                            </Button>
                        </DialogFooter>
                    </DialogContent>
                </Dialog>
            )}
            {loading && (
                <p role="status" className="text-sm text-muted-foreground">
                    {t('Loading accounts…', 'در حال دریافت حساب‌ها…')}
                </p>
            )}
            {!loading && accounts.length === 0 && (
                <p className="rounded-lg border border-dashed p-3 text-sm text-muted-foreground">
                    {t(
                        'No managed accounts. Connect a dedicated personal account first.',
                        'حسابی ثبت نشده است. ابتدا یک حساب شخصی اختصاصی را متصل کنید.',
                    )}
                </p>
            )}
            <ul
                className="grid grid-cols-[repeat(auto-fill,minmax(min(100%,15rem),1fr))] gap-3"
                data-managed-account-cards
            >
                {accounts.map((account) => {
                    const draft = drafts[account.id] ?? draftOf(account);
                    const editing = editingId === account.id;
                    return (
                        <li
                            key={account.id}
                            className="min-w-0 space-y-3 rounded-xl border border-border/75 bg-card p-3.5"
                            data-managed-account-card={account.id}
                        >
                            <div className="flex min-w-0 items-start justify-between gap-2">
                                <div className="min-w-0 space-y-1.5">
                                    <h4 className="truncate text-sm font-semibold">
                                        {account.label || t('Account #', 'حساب شماره ') + account.session_id}
                                    </h4>
                                    <div className="flex flex-wrap items-center gap-1.5">
                                        <Badge variant={account.healthy ? 'secondary' : 'outline'}>
                                            {account.healthy
                                                ? t('Healthy', 'سالم')
                                                : t('Needs attention', 'نیازمند بررسی')}
                                        </Badge>
                                        <Badge variant="outline">
                                            {account.state === 'pairing'
                                                ? t('Pairing', 'در حال اتصال')
                                                : t('Paused', 'متوقف')}
                                        </Badge>
                                    </div>
                                    <p dir="auto" className="truncate text-xs text-muted-foreground">
                                        <bdi>@{account.username || '—'}</bdi> · {t('Telegram ID', 'شناسه تلگرام')}{' '}
                                        <bdi dir="ltr">{account.telegram_account_id}</bdi>
                                    </p>
                                </div>
                                <Button
                                    type="button"
                                    size="sm"
                                    variant="outline"
                                    data-managed-edit={account.id}
                                    onClick={() => {
                                        setError(null);
                                        patchDraft(account.id, draftOf(account));
                                        setEditingId(account.id);
                                    }}
                                >
                                    {t('Edit', 'ویرایش')}
                                </Button>
                            </div>
                            {account.state === 'pairing' && !account.username_verified && (
                                <p role="status" className="text-xs text-amber-700 dark:text-amber-300">
                                    {t('Username verification is pending.', 'در انتظار تأیید نام کاربری.')}
                                </p>
                            )}
                            <div className="flex flex-wrap gap-1.5 text-xs text-muted-foreground">
                                <span>
                                    {t('Quota', 'سهمیه')}: <bdi dir="ltr">{account.quota_mib} MiB</bdi>
                                </span>
                                <span aria-hidden="true">·</span>
                                <span>
                                    {t('Max file', 'حداکثر فایل')}: <bdi dir="ltr">{account.max_file_mib} MiB</bdi>
                                </span>
                            </div>
                            {editing && (
                                <Dialog
                                    open
                                    onOpenChange={(open) => {
                                        if (!open && busy !== account.id) {
                                            setEditingId(null);
                                            setError(null);
                                        }
                                    }}
                                >
                                    <DialogContent
                                        className="max-h-[90dvh] grid-cols-[minmax(0,1fr)] overflow-y-auto p-4 sm:p-6 sm:max-w-2xl"
                                        data-managed-edit-modal={account.id}
                                    >
                                        <DialogHeader className="pe-5 text-start">
                                            <DialogTitle>
                                                {t('Managed account settings', 'تنظیمات حساب مدیریت‌شده')}
                                            </DialogTitle>
                                            <DialogDescription>
                                                {t(
                                                    'Update limits and access controls.',
                                                    'محدودیت‌ها و دسترسی‌ها را تنظیم کنید.',
                                                )}
                                            </DialogDescription>
                                        </DialogHeader>
                                        {error && (
                                            <p role="alert" className="text-sm text-danger-text">
                                                {error}
                                            </p>
                                        )}
                                        <div className="grid gap-3 sm:grid-cols-2">
                                            <FormField
                                                label={t('Display name', 'نام نمایشی')}
                                                value={draft.label}
                                                onChange={(value) => patchDraft(account.id, { label: value })}
                                                onBlur={() => void validateField(account.id, 'label')}
                                            />
                                            <FormField
                                                label={t('Username (without @)', 'نام کاربری بدون @')}
                                                value={draft.username}
                                                onChange={(value) =>
                                                    patchDraft(account.id, { username: value.replace(/^@/, '') })
                                                }
                                                onBlur={() => void validateField(account.id, 'username')}
                                            />
                                            <NumberField
                                                label={t('Quota (MiB)', 'سهمیه (MiB)')}
                                                value={draft.quota_mib}
                                                max={1048576}
                                                onChange={(value) => patchDraft(account.id, { quota_mib: value })}
                                            />
                                            <NumberField
                                                label={t('Max file (MiB)', 'حداکثر فایل (MiB)')}
                                                value={draft.max_file_mib}
                                                max={draft.quota_mib}
                                                onChange={(value) => patchDraft(account.id, { max_file_mib: value })}
                                            />
                                            <NumberField
                                                label={t('Max users', 'حداکثر کاربران')}
                                                value={draft.max_users}
                                                max={100000}
                                                onChange={(value) => patchDraft(account.id, { max_users: value })}
                                            />
                                        </div>
                                        <div className="space-y-2">
                                            <div className="grid gap-2 sm:grid-cols-2">
                                                <label className="flex items-center gap-2 text-sm">
                                                    <input
                                                        type="checkbox"
                                                        checked={draft.state === 'pairing'}
                                                        onChange={(event) =>
                                                            patchDraft(account.id, {
                                                                state: event.target.checked ? 'pairing' : 'paused',
                                                            })
                                                        }
                                                    />
                                                    {t('Accept pairing requests', 'پذیرش درخواست اتصال')}
                                                </label>
                                                <label className="flex items-center gap-2 text-sm">
                                                    <input
                                                        data-allow-channel-drives
                                                        type="checkbox"
                                                        checked={draft.allow_channel_drives}
                                                        onChange={(event) =>
                                                            patchDraft(account.id, {
                                                                allow_channel_drives: event.target.checked,
                                                            })
                                                        }
                                                    />
                                                    {t('Allow Private Channel Drives', 'اجازه درایو کانال خصوصی')}
                                                </label>
                                                <label className="flex items-center gap-2 text-sm">
                                                    <input
                                                        data-allow-group-drives
                                                        type="checkbox"
                                                        checked={draft.allow_group_drives}
                                                        onChange={(event) =>
                                                            patchDraft(account.id, {
                                                                allow_group_drives: event.target.checked,
                                                            })
                                                        }
                                                    />
                                                    {t('Allow Private Group Drives', 'اجازه درایو گروه خصوصی')}
                                                </label>
                                                <label className="flex items-center gap-2 text-sm">
                                                    <input
                                                        data-allow-inbox
                                                        type="checkbox"
                                                        checked={draft.allow_inbox}
                                                        onChange={(event) =>
                                                            patchDraft(account.id, {
                                                                allow_inbox: event.target.checked,
                                                            })
                                                        }
                                                    />
                                                    {t('Allow Telegram Inbox', 'اجازه صندوق ورودی تلگرام')}
                                                </label>
                                            </div>
                                            <p className="flex items-center gap-1.5 text-xs text-muted-foreground">
                                                <ShieldCheck className="size-3.5" aria-hidden="true" />
                                                {t(
                                                    'Pairing does not activate storage or grant access to files.',
                                                    'اتصال، فضای ذخیره‌سازی را فعال نمی‌کند و به فایل‌ها دسترسی نمی‌دهد.',
                                                )}
                                            </p>
                                        </div>
                                        <DialogFooter>
                                            <DialogClose
                                                render={
                                                    <Button
                                                        type="button"
                                                        variant="outline"
                                                        disabled={busy === account.id}
                                                    />
                                                }
                                            >
                                                {t('Cancel', 'انصراف')}
                                            </DialogClose>
                                            <Button
                                                type="button"
                                                size="sm"
                                                onClick={() => void save(account.id)}
                                                disabled={
                                                    busy !== null ||
                                                    !draft.label.trim() ||
                                                    !draft.username.trim() ||
                                                    draft.max_file_mib < 1 ||
                                                    draft.max_file_mib > draft.quota_mib ||
                                                    draft.quota_mib > 1048576 ||
                                                    draft.max_users < 1 ||
                                                    draft.max_users > 100000
                                                }
                                            >
                                                {busy === account.id ? (
                                                    <LoaderCircle className="size-3.5 animate-spin" />
                                                ) : (
                                                    <Save className="size-3.5" />
                                                )}
                                                {t('Save', 'ذخیره')}
                                            </Button>
                                        </DialogFooter>
                                    </DialogContent>
                                </Dialog>
                            )}
                        </li>
                    );
                })}
            </ul>
            {ops && (ops.accounts.length > 0 || ops.alerts.length > 0) && (
                <div data-managed-ops-panel className="space-y-3 rounded-xl border border-border/75 bg-muted/20 p-4">
                    <div className="flex flex-wrap items-center justify-between gap-2">
                        <div className="min-w-0">
                            <h4 className="text-sm font-semibold">
                                {t('Capacity, reconciliation & alerts', 'ظرفیت، تطبیق و هشدارها')}
                            </h4>
                            <p className="text-xs text-muted-foreground">
                                {t(
                                    `Outbox queue: ${ops.outbox_pending} pending, ${ops.outbox_failed} failed.`,
                                    `صف رویدادها: ${ops.outbox_pending} در انتظار، ${ops.outbox_failed} ناموفق.`,
                                )}
                            </p>
                        </div>
                        <Button
                            type="button"
                            size="sm"
                            variant="outline"
                            data-managed-reconcile
                            disabled={busy !== null}
                            onClick={() => void runReconcile()}
                        >
                            <RefreshCw
                                className={'size-3.5' + (busy === 'reconcile' ? ' animate-spin' : '')}
                                aria-hidden="true"
                            />
                            {t('Run reconciliation', 'اجرای تطبیق')}
                        </Button>
                    </div>
                    {ops.accounts.length > 0 && (
                        <ul className="grid grid-cols-1 gap-2 sm:grid-cols-2">
                            {ops.accounts.map((cap) => (
                                <li
                                    key={cap.id}
                                    data-managed-capacity={cap.id}
                                    className="space-y-1.5 rounded-lg border bg-card p-3 text-xs"
                                >
                                    <div className="flex flex-wrap items-center justify-between gap-2">
                                        <span className="font-medium">{cap.label}</span>
                                        <Badge variant={cap.healthy ? 'secondary' : 'destructive'}>
                                            {cap.storage_utilization_percent}%
                                        </Badge>
                                    </div>
                                    <p className="text-muted-foreground tabular-nums">
                                        {t('Storage', 'فضا')}:{' '}
                                        <bdi dir="ltr">
                                            {fmtBytes(cap.used_bytes)} + {fmtBytes(cap.pending_bytes)} /{' '}
                                            {fmtBytes(cap.fleet_ceiling_bytes)}
                                        </bdi>
                                    </p>
                                    <p className="text-muted-foreground tabular-nums">
                                        {t('Users', 'کاربران')}:{' '}
                                        <bdi dir="ltr">
                                            {cap.active_beneficiaries}/{cap.max_users}
                                        </bdi>
                                        {' · '}
                                        {t('Permission lost', 'قطع دسترسی')}: {cap.permission_lost_drives}
                                    </p>
                                </li>
                            ))}
                        </ul>
                    )}
                    {ops.recent_runs.length > 0 && (
                        <p className="text-xs text-muted-foreground">
                            {t(
                                `Latest reconciliation #${ops.recent_runs[0].id}: ${ops.recent_runs[0].accounts_checked} accounts, ${ops.recent_runs[0].drives_checked} drives, ${ops.recent_runs[0].stale_workspace_grants_revoked} stale grants revoked, ${ops.recent_runs[0].quota_drift_accounts} quota drift.`,
                                `آخرین تطبیق #${ops.recent_runs[0].id}: ${ops.recent_runs[0].accounts_checked} حساب، ${ops.recent_runs[0].drives_checked} درایو، ${ops.recent_runs[0].stale_workspace_grants_revoked} مجوز منقضی‌شده لغو شد، ${ops.recent_runs[0].quota_drift_accounts} مغایرت سهمیه.`,
                            )}
                        </p>
                    )}
                    {ops.alerts.filter((a) => a.state !== 'resolved').length > 0 ? (
                        <ul className="space-y-2">
                            {ops.alerts
                                .filter((a) => a.state !== 'resolved')
                                .map((alert) => (
                                    <li
                                        key={alert.id}
                                        data-managed-alert={alert.id}
                                        className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-amber-500/30 bg-amber-500/10 p-2.5 text-xs"
                                    >
                                        <div className="flex min-w-0 flex-1 items-start gap-2">
                                            <AlertTriangle
                                                className="mt-0.5 size-3.5 shrink-0 text-amber-600 dark:text-amber-400"
                                                aria-hidden="true"
                                            />
                                            <div className="min-w-0 space-y-0.5">
                                                <div className="flex flex-wrap items-center gap-1.5">
                                                    <Badge
                                                        variant={
                                                            alert.severity === 'critical' ? 'destructive' : 'outline'
                                                        }
                                                    >
                                                        {alert.severity}
                                                    </Badge>
                                                    <span className="font-medium">{alert.category}</span>
                                                </div>
                                                <p className="text-foreground">{alert.message}</p>
                                            </div>
                                        </div>
                                        {alert.state === 'open' ? (
                                            <Button
                                                type="button"
                                                size="sm"
                                                variant="outline"
                                                data-managed-alert-ack={alert.id}
                                                disabled={busy !== null}
                                                onClick={() => void acknowledgeAlert(alert.id)}
                                            >
                                                <CheckCircle2 className="size-3.5" aria-hidden="true" />
                                                {t('Acknowledge', 'تأیید')}
                                            </Button>
                                        ) : (
                                            <Badge variant="secondary">{t('Acknowledged', 'تأییدشده')}</Badge>
                                        )}
                                    </li>
                                ))}
                        </ul>
                    ) : (
                        <p className="text-xs text-muted-foreground">
                            {t('No active operational alerts.', 'هیچ هشدار عملیاتی فعالی وجود ندارد.')}
                        </p>
                    )}
                    <p className="text-[11px] text-muted-foreground">
                        {t(
                            'Independent backup checklist: maintain scheduled off-host pg_dump backups, remind users to store Private Vault recovery kits offline, and point users to their catalog export in Storage Network.',
                            'چک‌لیست بکاپ مستقل: بکاپ‌های دوره‌ای pg_dump خارج از سرور را حفظ کنید، به کاربران ذخیره آفلاین کیت بازیابی Vault را یادآوری کنید و امکان خروجی فهرست فایل‌ها در شبکه ذخیره‌سازی را معرفی کنید.',
                        )}
                    </p>
                </div>
            )}
        </section>
    );
}

function FormField({
    label,
    value,
    onChange,
    onBlur,
}: {
    label: string;
    value: string;
    onChange: (value: string) => void;
    onBlur?: () => void;
}) {
    const id = useId();
    return (
        <div className="space-y-1">
            <Label htmlFor={id}>{label}</Label>
            <Input
                id={id}
                value={String(value)}
                maxLength={120}
                onChange={(event) => onChange(event.target.value)}
                onBlur={onBlur}
            />
        </div>
    );
}

function NumberField({
    label,
    value,
    max,
    onChange,
}: {
    label: string;
    value: number;
    max: number;
    onChange: (value: number) => void;
}) {
    const id = useId();
    return (
        <div className="space-y-1">
            <Label htmlFor={id}>{label}</Label>
            <Input
                id={id}
                dir="ltr"
                type="number"
                min={1}
                max={max}
                value={String(value)}
                onChange={(event) => onChange(Number(event.target.value))}
            />
        </div>
    );
}
