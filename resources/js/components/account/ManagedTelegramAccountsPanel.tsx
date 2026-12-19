import { LoaderCircle, Plus, RefreshCw, Save, ShieldCheck } from 'lucide-react';
import { useCallback, useEffect, useId, useState } from 'react';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { errorLabel, json, mutate, RequestError } from '@/lib/catalog-ui';
import type { Locale } from '@/lib/catalog-ui';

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
    allow_inbox: boolean;
    healthy: boolean;
    username_verified: boolean;
};
type Candidate = { id: string; kind: string; label: string; state: string; shared_enabled: boolean };
type Draft = Pick<
    Account,
    'label' | 'username' | 'quota_mib' | 'max_file_mib' | 'max_users' | 'state' | 'allow_channel_drives' | 'allow_inbox'
>;
const draftOf = (account: Account): Draft => ({
    label: account.label,
    username: account.username,
    quota_mib: account.quota_mib,
    max_file_mib: account.max_file_mib,
    max_users: account.max_users,
    state: account.state,
    allow_channel_drives: Boolean(account.allow_channel_drives),
    allow_inbox: Boolean(account.allow_inbox),
});

export function ManagedTelegramAccountsPanel({ locale, connections }: { locale: Locale; connections: Candidate[] }) {
    const fa = locale === 'fa';
    const t = (en: string, faText: string) => (fa ? faText : en);
    const [accounts, setAccounts] = useState<Account[]>([]);
    const [drafts, setDrafts] = useState<Record<string, Draft>>({});
    const [sessionId, setSessionId] = useState('');
    const [busy, setBusy] = useState<string | null>(null);
    const [loading, setLoading] = useState(false);
    const [error, setError] = useState<string | null>(null);
    const [notice, setNotice] = useState<string | null>(null);

    const load = useCallback(async () => {
        setLoading(true);
        try {
            const rows = await json<Account[]>('/admin/managed-telegram-accounts');
            setAccounts(rows);
            setDrafts(Object.fromEntries(rows.map((row) => [row.id, draftOf(row)])));
            setError(null);
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setLoading(false);
        }
    }, [locale]);
    useEffect(() => {
        void load();
    }, [load]);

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
            setNotice(t('Registered in paused mode.', 'اکانت در وضعیت متوقف ثبت شد.'));
            await load();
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
        <section className="space-y-3 rounded-xl border p-3.5" aria-labelledby="managed-telegram-title">
            <div className="flex flex-wrap items-start justify-between gap-3">
                <div>
                    <h3 id="managed-telegram-title" className="font-semibold">
                        {t('Managed Telegram storage', 'فضای تلگرام مدیریت‌شده')}
                    </h3>
                    <p className="mt-1 max-w-2xl text-xs leading-relaxed text-muted-foreground">
                        {t(
                            'Use a dedicated authorized account. Pairing only accepts connection requests. User storage remains paused until access controls are complete.',
                            'از یک اکانت اختصاصی و احرازشده استفاده کنید. حالت اتصال فقط درخواست‌ها را می‌پذیرد. ذخیره‌سازی کاربران تا تکمیل کنترل دسترسی متوقف می‌ماند.',
                        )}
                    </p>
                </div>
                <Button type="button" variant="outline" size="sm" onClick={() => void load()} disabled={loading}>
                    <RefreshCw className={'size-3.5' + (loading ? ' animate-spin' : '')} aria-hidden="true" />
                    {t('Refresh', 'به‌روزرسانی')}
                </Button>
            </div>
            {error && (
                <p role="alert" className="text-sm text-destructive">
                    {error}
                </p>
            )}
            {notice && (
                <p role="status" className="text-sm text-emerald-700 dark:text-emerald-300">
                    {notice}
                </p>
            )}
            {eligible.length > 0 && (
                <div className="flex flex-wrap items-end gap-2">
                    <div className="min-w-56 flex-1 space-y-1">
                        <Label htmlFor="managed-telegram-session">
                            {t('Authorized personal account', 'اکانت شخصی احرازشده')}
                        </Label>
                        <select
                            id="managed-telegram-session"
                            value={sessionId}
                            onChange={(event) => setSessionId(event.target.value)}
                            className="h-9 w-full rounded-md border bg-background px-3 text-sm"
                        >
                            <option value="">{t('Select an account', 'انتخاب اکانت')}</option>
                            {eligible.map((item) => (
                                <option key={item.id} value={item.id}>
                                    {item.label} · #{item.id}
                                </option>
                            ))}
                        </select>
                    </div>
                    <Button
                        type="button"
                        size="sm"
                        onClick={() => void register()}
                        disabled={!sessionId || busy !== null}
                    >
                        {busy === 'register' ? (
                            <LoaderCircle className="size-3.5 animate-spin" />
                        ) : (
                            <Plus className="size-3.5" />
                        )}
                        {t('Register paused account', 'ثبت اکانت متوقف')}
                    </Button>
                </div>
            )}
            {loading && (
                <p role="status" className="text-sm text-muted-foreground">
                    {t('Loading accounts…', 'در حال دریافت اکانت‌ها…')}
                </p>
            )}
            {!loading && accounts.length === 0 && (
                <p className="rounded-lg border border-dashed p-3 text-sm text-muted-foreground">
                    {t(
                        'No managed accounts. Connect a dedicated personal account first.',
                        'اکانتی ثبت نشده است. ابتدا یک اکانت شخصی اختصاصی را متصل کنید.',
                    )}
                </p>
            )}
            <ul className="space-y-2">
                {accounts.map((account) => {
                    const draft = drafts[account.id] ?? draftOf(account);
                    return (
                        <li key={account.id} className="space-y-3 rounded-lg border bg-muted/20 p-3">
                            <div className="flex flex-wrap items-center gap-2">
                                <span className="font-medium">{account.label || 'Account #' + account.session_id}</span>
                                <Badge variant={account.healthy ? 'secondary' : 'outline'}>
                                    {account.healthy ? t('Healthy', 'سالم') : t('Needs attention', 'نیازمند بررسی')}
                                </Badge>
                                <Badge variant="outline">{account.state}</Badge>
                                <span className="text-xs text-muted-foreground">
                                    @{account.username || '—'} · Telegram ID {account.telegram_account_id}
                                </span>
                            </div>
                            {draft.state === 'pairing' && !account.username_verified && (
                                <p role="status" className="text-xs text-amber-700 dark:text-amber-300">
                                    {t(
                                        'Waiting for the worker to verify this username.',
                                        'در انتظار تأیید نام کاربری توسط Worker.',
                                    )}
                                </p>
                            )}
                            <div className="grid gap-2 sm:grid-cols-2 lg:grid-cols-5">
                                <FormField
                                    label={t('Display name', 'نام نمایشی')}
                                    value={draft.label}
                                    onChange={(value) => patchDraft(account.id, { label: value })}
                                    onBlur={() => void validateField(account.id, 'label')}
                                />
                                <FormField
                                    label={t('Username (without @)', 'نام کاربری بدون @')}
                                    value={draft.username}
                                    onChange={(value) => patchDraft(account.id, { username: value.replace(/^@/, '') })}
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
                            <div className="flex flex-wrap items-center justify-between gap-2">
                                <div className="flex flex-wrap items-center gap-4">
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
                            </div>
                            <p className="flex items-center gap-1.5 text-xs text-muted-foreground">
                                <ShieldCheck className="size-3.5" aria-hidden="true" />
                                {t(
                                    'Pairing does not activate storage or grant access to files.',
                                    'اتصال، فضای ذخیره‌سازی را فعال نمی‌کند و به فایل‌ها دسترسی نمی‌دهد.',
                                )}
                            </p>
                        </li>
                    );
                })}
            </ul>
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
