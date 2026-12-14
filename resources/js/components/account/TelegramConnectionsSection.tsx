import { toast } from '@ui-sdk/react/toast';
import {
    Bookmark,
    Bot,
    Check,
    Copy,
    FolderSearch,
    KeyRound,
    MessageSquarePlus,
    Plus,
    QrCode,
    Radio,
    RefreshCw,
    Settings2,
    Share2,
    ShieldAlert,
    Smartphone,
    Sparkles,
    Terminal,
    Trash2,
    Unlock,
    UserRound,
    Users,
} from 'lucide-react';
import { useCallback, useEffect, useState } from 'react';
import { useAccountText } from '@/components/account/AccountFields';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { ChoiceCard, ChoiceCardGroup } from '@/components/ui/choice-card';
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { IconBadge } from '@/components/ui/icon-badge';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Switch } from '@/components/ui/switch';
import { useNavigationGuard } from '@/layouts/navigation-guard';
import { errorLabel, json, mutate } from '@/lib/catalog-ui';
import { storageSize } from '@/lib/storage-usage';
import { useLocale } from '@/lib/ui-preferences';

export interface InitialTelegramConnection {
    id: string;
    kind: string;
    label?: string;
    state: string;
    account_id: string | null;
    home_dc: number | null;
    in_use: boolean;
    is_default?: boolean;
    destination_kind?: string;
    destination_title?: string | null;
    quota_bytes?: string | null;
    shared_enabled?: boolean;
    proxy_id?: string | null;
}

export interface TelegramConnectionItem {
    id: string;
    kind: string;
    label: string;
    state: string;
    account_id: string | null;
    home_dc: number | null;
    in_use: boolean;
    is_default: boolean;
    destination_kind: string;
    destination_chat_id: string | null;
    destination_title: string | null;
    quota_bytes: string | null;
    used_bytes: string;
    max_upload_bytes: string | null;
    shared_enabled: boolean;
    proxy_id?: string | null;
    authentication_required: boolean;
    dc_migration_required: boolean;
    circuit_state?: string;
    circuit_failure_count?: number;
    cooldown_remaining_ms?: number | null;
    cooldown_reason?: string | null;
    flood_remaining_ms?: number | null;
}

export interface SharedTelegramConnectionItem {
    grant_id: string;
    session_id: string;
    kind: string;
    label: string;
    owner_email: string;
    grant_kind: string;
    destination_kind: string;
    destination_title: string | null;
    quota_bytes: string | null;
    home_dc: number | null;
}

export interface TelegramConnectionInviteItem {
    id: string;
    session_id: string;
    invited_email: string;
    quota_bytes: string | null;
    status: string;
    expires_at: string;
    created_at: string;
}

export interface TelegramConnectionGrantItem {
    id: string;
    session_id: string;
    grantee_user_id: string;
    grantee_email: string;
    grant_kind: string;
    quota_bytes: string | null;
    created_at: string;
}

interface TelegramConnectionsPayload {
    live_auth_enabled: boolean;
    is_admin: boolean;
    connections: TelegramConnectionItem[];
    shared_with_me: SharedTelegramConnectionItem[];
    invites: TelegramConnectionInviteItem[];
    grants: TelegramConnectionGrantItem[];
}

interface BrowserAuthStep {
    status:
        | 'code_required'
        | 'qr_required'
        | 'password_required'
        | 'invalid_code'
        | 'invalid_password'
        | 'authorized'
        | 'sign_up_required';
    challenge_id: string | null;
    account_id: string | null;
    qr_login_url?: string | null;
    qr_expires_at?: number | null;
}

interface PhoneAuthWizardState {
    method: 'phone' | 'qr';
    step: 'phone' | 'code' | 'qr' | 'password';
    challengeId: string | null;
    phone: string;
    code: string;
    password: string;
    qrUrl: string | null;
    hint: string | null;
}

interface DiscoveredDialogOption {
    peer_kind: string;
    external_chat_id: string;
    title: string;
    username: string | null;
}

interface CreateDestinationResponse {
    destination: {
        destination_kind: string;
        chat_id: string;
        bare_id: string;
        title: string;
        bound: boolean;
    };
    connection: TelegramConnectionItem;
}

const MIB = 1024 * 1024;

function normalizeInitial(rows: InitialTelegramConnection[]): TelegramConnectionItem[] {
    return rows.map((row) => ({
        id: row.id,
        kind: row.kind,
        label: row.label ?? '',
        state: row.state,
        account_id: row.account_id,
        home_dc: row.home_dc,
        in_use: row.in_use,
        is_default: row.is_default ?? false,
        destination_kind: row.destination_kind ?? 'saved_messages',
        destination_chat_id: null,
        destination_title: row.destination_title ?? null,
        quota_bytes: row.quota_bytes ?? null,
        used_bytes: '0',
        max_upload_bytes: null,
        shared_enabled: row.shared_enabled ?? false,
        authentication_required: false,
        dc_migration_required: false,
    }));
}

function bytesLabel(raw: string | null): string {
    if (!raw) return '0 B';
    try {
        return storageSize(BigInt(raw));
    } catch {
        return '0 B';
    }
}

function mibToBytesString(mibText: string): string | null {
    const trimmed = mibText.trim();
    if (!trimmed) return null;
    const parsed = Number(trimmed);
    if (!Number.isFinite(parsed) || parsed <= 0) return null;
    return String(Math.round(parsed * MIB));
}

function bytesToMibText(bytesText: string | null): string {
    if (!bytesText) return '';
    const num = Number(bytesText);
    if (!Number.isFinite(num) || num <= 0) return '';
    const mib = num / MIB;
    return Number.isInteger(mib) ? String(mib) : mib.toFixed(1);
}

export function TelegramConnectionsSection({
    verified,
    ownerId,
    initialConnections,
}: {
    verified: boolean;
    ownerId?: string;
    initialConnections: InitialTelegramConnection[];
}) {
    const t = useAccountText();
    const locale = useLocale();
    const [connections, setConnections] = useState<TelegramConnectionItem[]>(() =>
        normalizeInitial(initialConnections),
    );
    const [sharedWithMe, setSharedWithMe] = useState<SharedTelegramConnectionItem[]>([]);
    const [invites, setInvites] = useState<TelegramConnectionInviteItem[]>([]);
    const [grants, setGrants] = useState<TelegramConnectionGrantItem[]>([]);
    const [liveAuthEnabled, setLiveAuthEnabled] = useState(false);
    const [isAdmin, setIsAdmin] = useState(false);

    const [busyKey, setBusyKey] = useState<string | null>(null);
    const [statusMessage, setStatusMessage] = useState<string | null>(null);
    const [actionError, setActionError] = useState<string | null>(null);

    const [showCreateForm, setShowCreateForm] = useState(
        () =>
            typeof window !== 'undefined' &&
            verified &&
            new URLSearchParams(window.location.search).get('action') === 'connect',
    );
    const [createStep, setCreateStep] = useState<1 | 2 | 3>(1);
    const [createKind, setCreateKind] = useState<'personal' | 'bot'>('personal');
    const [createLabel, setCreateLabel] = useState('');
    const [createDestKind, setCreateDestKind] = useState<'saved_messages' | 'channel' | 'group'>('saved_messages');
    const [createChatId, setCreateChatId] = useState('');
    const [createDestTitle, setCreateDestTitle] = useState('');
    const [createQuotaMib, setCreateQuotaMib] = useState('');
    const [createMaxUploadMib, setCreateMaxUploadMib] = useState('');
    const [createIsDefault, setCreateIsDefault] = useState(false);

    const [wizards, setWizards] = useState<Record<string, PhoneAuthWizardState>>({});
    const [botTokens, setBotTokens] = useState<Record<string, string>>({});
    const [cliVisible, setCliVisible] = useState<Record<string, boolean>>({});

    const [editingId, setEditingId] = useState<string | null>(null);
    const [editLabel, setEditLabel] = useState('');
    const [editDestKind, setEditDestKind] = useState<'saved_messages' | 'channel' | 'group'>('saved_messages');
    const [editChatId, setEditChatId] = useState('');
    const [editDestTitle, setEditDestTitle] = useState('');
    const [editQuotaMib, setEditQuotaMib] = useState('');
    const [editMaxUploadMib, setEditMaxUploadMib] = useState('');
    const [editDefault, setEditDefault] = useState(false);
    const [editShared, setEditShared] = useState(false);
    const [dialogsByConn, setDialogsByConn] = useState<Record<string, DiscoveredDialogOption[]>>({});

    const [autoCreateId, setAutoCreateId] = useState<string | null>(null);
    const [autoKind, setAutoKind] = useState<'channel' | 'group'>('channel');
    const [autoTitle, setAutoTitle] = useState('');
    const [autoAbout, setAutoAbout] = useState('');
    const [autoBind, setAutoBind] = useState(true);

    const [disconnectId, setDisconnectId] = useState<string | null>(null);
    const [disconnectPassword, setDisconnectPassword] = useState('');

    const [showSharingPanel, setShowSharingPanel] = useState(false);
    const [inviteSessionId, setInviteSessionId] = useState('');
    const [inviteEmail, setInviteEmail] = useState('');
    const [inviteQuotaMib, setInviteQuotaMib] = useState('');
    const [issuedInviteToken, setIssuedInviteToken] = useState<string | null>(null);
    const [copiedToken, setCopiedToken] = useState(false);
    const [acceptToken, setAcceptToken] = useState('');
    const [grantSessionId, setGrantSessionId] = useState('');
    const [grantEmail, setGrantEmail] = useState('');
    const [grantQuotaMib, setGrantQuotaMib] = useState('');

    useNavigationGuard(busyKey !== null);

    useEffect(() => {
        setConnections((prev) => (prev.length === 0 ? normalizeInitial(initialConnections) : prev));
    }, [initialConnections]);

    const loadConnections = useCallback(
        async (surfaceError: boolean) => {
            try {
                const data = await json<TelegramConnectionsPayload>('/account/telegram-connections');
                setConnections(data.connections);
                setSharedWithMe(data.shared_with_me);
                setInvites(data.invites);
                setGrants(data.grants);
                setLiveAuthEnabled(data.live_auth_enabled);
                setIsAdmin(data.is_admin);
            } catch (err) {
                if (surfaceError) {
                    setActionError(errorLabel(err, locale));
                }
            }
        },
        [locale],
    );

    useEffect(() => {
        void loadConnections(false);
    }, [loadConnections]);

    function connectionStateLabel(state: string): string {
        if (state === 'authorized') return t('Connected', 'متصل و فعال');
        if (state === 'pending') return t('Waiting for sign-in', 'در انتظار ورود');
        if (state === 'invalid_session') return t('Needs re-auth', 'نیاز به تأیید مجدد');
        if (state === 'invalidated') return t('Disconnected', 'قطع شده');
        return state;
    }

    function stateBadgeClass(state: string): string {
        if (state === 'authorized') {
            return 'border-emerald-500/25 bg-emerald-500/12 text-emerald-700 dark:text-emerald-300';
        }
        if (state === 'pending') {
            return 'border-amber-500/30 bg-amber-500/12 text-amber-700 dark:text-amber-300';
        }
        if (state === 'invalid_session') {
            return 'border-rose-500/30 bg-rose-500/12 text-rose-700 dark:text-rose-300';
        }
        return 'border-border bg-muted/60 text-muted-foreground';
    }

    function destinationLabel(
        conn: Pick<TelegramConnectionItem, 'destination_kind' | 'destination_title' | 'destination_chat_id'>,
    ): string {
        if (conn.destination_kind === 'saved_messages') {
            return t('Saved Messages', 'پیام‌های ذخیره‌شده');
        }
        const kindLabel = conn.destination_kind === 'channel' ? t('Channel', 'کانال') : t('Group', 'گروه');
        if (conn.destination_title) {
            return `${kindLabel}: ${conn.destination_title}`;
        }
        return conn.destination_chat_id ? `${kindLabel} (${conn.destination_chat_id})` : kindLabel;
    }

    function wizardFor(id: string): PhoneAuthWizardState {
        return (
            wizards[id] ?? {
                method: 'phone',
                step: 'phone',
                challengeId: null,
                phone: '',
                code: '',
                password: '',
                qrUrl: null,
                hint: null,
            }
        );
    }

    function patchWizard(id: string, patch: Partial<PhoneAuthWizardState>) {
        setWizards((prev) => ({
            ...prev,
            [id]: {
                ...(prev[id] ?? {
                    method: 'phone',
                    step: 'phone',
                    challengeId: null,
                    phone: '',
                    code: '',
                    password: '',
                    qrUrl: null,
                    hint: null,
                }),
                ...patch,
            },
        }));
    }

    function notifyConnectionsChanged() {
        window.dispatchEvent(new Event('roxifile:telegram-connections-changed'));
    }

    async function handleCreateConnection(event: React.FormEvent) {
        event.preventDefault();
        setActionError(null);
        setStatusMessage(null);
        setBusyKey('create');
        try {
            const payload = {
                kind: createKind,
                label: createLabel.trim(),
                destination_kind: createDestKind,
                destination_chat_id: createDestKind === 'saved_messages' ? null : createChatId.trim(),
                destination_title: createDestKind === 'saved_messages' ? null : createDestTitle.trim() || null,
                quota_bytes: mibToBytesString(createQuotaMib),
                max_upload_bytes: mibToBytesString(createMaxUploadMib),
                is_default: createIsDefault,
            };
            const created = await mutate<TelegramConnectionItem>('/account/telegram-connections', 'POST', payload);
            setShowCreateForm(false);
            setCreateStep(1);
            setCreateLabel('');
            setCreateChatId('');
            setCreateDestTitle('');
            setCreateQuotaMib('');
            setCreateMaxUploadMib('');
            setCreateIsDefault(false);
            const msg = t(
                `Connection #${created.id} added. Finish signing in below to start storing files.`,
                `اتصال #${created.id} ساخته شد. برای شروع ذخیره‌سازی، ورود به تلگرام را در کارت زیر کامل کنید.`,
            );
            setStatusMessage(msg);
            toast.success(msg);
            await loadConnections(true);
            notifyConnectionsChanged();
        } catch (err) {
            const msg = errorLabel(err, locale);
            setActionError(msg);
            toast.error(msg);
        } finally {
            setBusyKey(null);
        }
    }

    function openEdit(conn: TelegramConnectionItem) {
        setDisconnectId(null);
        setDisconnectPassword('');
        setAutoCreateId(null);
        setEditingId((prev) => (prev === conn.id ? null : conn.id));
        setEditLabel(conn.label);
        setEditDestKind(
            conn.destination_kind === 'channel' || conn.destination_kind === 'group'
                ? conn.destination_kind
                : 'saved_messages',
        );
        setEditChatId(conn.destination_chat_id ?? '');
        setEditDestTitle(conn.destination_title ?? '');
        setEditQuotaMib(bytesToMibText(conn.quota_bytes));
        setEditMaxUploadMib(bytesToMibText(conn.max_upload_bytes));
        setEditDefault(conn.is_default);
        setEditShared(conn.shared_enabled);
    }

    function openAutoCreate(conn: TelegramConnectionItem) {
        setEditingId(null);
        setDisconnectId(null);
        setDisconnectPassword('');
        setAutoCreateId((prev) => {
            if (prev === conn.id) return null;
            setAutoKind('channel');
            setAutoTitle(locale === 'fa' ? 'فضای ذخیره‌سازی روکسی‌فایل' : 'RoxiFile Storage');
            setAutoAbout(locale === 'fa' ? 'آرشیو خصوصی فایل‌های روکسی‌فایل' : 'Private RoxiFile cloud archive');
            setAutoBind(true);
            return conn.id;
        });
    }

    async function handleAutoCreateDestination(event: React.FormEvent, connId: string) {
        event.preventDefault();
        if (!autoTitle.trim()) return;
        setActionError(null);
        setStatusMessage(null);
        setBusyKey(`autocreate-${connId}`);
        try {
            const res = await mutate<CreateDestinationResponse>(
                `/account/telegram-connections/${connId}/destinations/create`,
                'POST',
                {
                    destination_kind: autoKind,
                    title: autoTitle.trim(),
                    about: autoAbout.trim(),
                    bind_as_destination: autoBind,
                },
            );
            setAutoCreateId(null);
            const kindLabel =
                res.destination.destination_kind === 'channel' ? t('channel', 'کانال') : t('group', 'گروه');
            setStatusMessage(
                res.destination.bound
                    ? t(
                          `Created ${kindLabel} "${res.destination.title}" (${res.destination.chat_id}) and set it as your active storage destination.`,
                          `${kindLabel} خصوصی «${res.destination.title}» (${res.destination.chat_id}) ساخته شد و به‌عنوان مقصد ذخیره‌سازی این اتصال تنظیم گردید.`,
                      )
                    : t(
                          `Created ${kindLabel} "${res.destination.title}" (${res.destination.chat_id}) on Telegram.`,
                          `${kindLabel} خصوصی «${res.destination.title}» (${res.destination.chat_id}) در تلگرام ساخته شد.`,
                      ),
            );
            await loadConnections(true);
            notifyConnectionsChanged();
        } catch (err) {
            setActionError(errorLabel(err, locale));
        } finally {
            setBusyKey(null);
        }
    }

    async function handleLoadChatPicker(connId: string) {
        setActionError(null);
        setBusyKey(`dialogs-${connId}`);
        try {
            const page = await json<{ data: DiscoveredDialogOption[] }>(
                `/account/telegram-connections/${connId}/dialogs?limit=50`,
            );
            const destinations = page.data.filter((item) => item.peer_kind === 'channel' || item.peer_kind === 'chat');
            setDialogsByConn((prev) => ({ ...prev, [connId]: destinations }));
        } catch (err) {
            setActionError(errorLabel(err, locale));
        } finally {
            setBusyKey(null);
        }
    }

    async function handleUpdateConnection(event: React.FormEvent, conn: TelegramConnectionItem) {
        event.preventDefault();
        setActionError(null);
        setStatusMessage(null);
        setBusyKey(`edit-${conn.id}`);
        try {
            await mutate(`/account/telegram-connections/${conn.id}`, 'PATCH', {
                label: editLabel.trim(),
                destination_kind: editDestKind,
                destination_chat_id: editDestKind === 'saved_messages' ? null : editChatId.trim(),
                destination_title: editDestKind === 'saved_messages' ? null : editDestTitle.trim() || null,
                quota_bytes: mibToBytesString(editQuotaMib),
                max_upload_bytes: mibToBytesString(editMaxUploadMib),
                is_default: editDefault,
                ...(isAdmin ? { shared_enabled: editShared } : {}),
            });
            setEditingId(null);
            setStatusMessage(t('Connection settings saved.', 'تنظیمات اتصال ذخیره شد.'));
            await loadConnections(true);
            notifyConnectionsChanged();
        } catch (err) {
            setActionError(errorLabel(err, locale));
        } finally {
            setBusyKey(null);
        }
    }

    async function handleDisconnect(event: React.FormEvent, id: string) {
        event.preventDefault();
        setActionError(null);
        setStatusMessage(null);
        setBusyKey(`disconnect-${id}`);
        try {
            await mutate(`/account/telegram-connections/${id}/disconnect`, 'POST', {
                password: disconnectPassword,
            });
            setDisconnectId(null);
            setAutoCreateId(null);
            const msg = t('Telegram connection disconnected.', 'اتصال تلگرام با موفقیت قطع شد.');
            setStatusMessage(msg);
            toast.success(msg);
            await loadConnections(true);
            notifyConnectionsChanged();
        } catch (err) {
            const msg = errorLabel(err, locale);
            setActionError(msg);
            toast.error(msg);
        } finally {
            setDisconnectPassword('');
            setBusyKey(null);
        }
    }

    async function handleReconnect(id: string) {
        setActionError(null);
        setStatusMessage(null);
        setBusyKey(`reconnect-${id}`);
        try {
            await mutate(`/account/telegram-connections/${id}/reconnect`, 'POST');
            patchWizard(id, {
                method: 'phone',
                step: 'phone',
                challengeId: null,
                phone: '',
                code: '',
                password: '',
                qrUrl: null,
                hint: null,
            });
            setStatusMessage(
                t(
                    'Ready to reconnect. Choose Phone or QR below to sign back in.',
                    'آماده اتصال مجدد. یکی از روش‌های زیر را برای ورود انتخاب کنید.',
                ),
            );
            await loadConnections(true);
            notifyConnectionsChanged();
        } catch (err) {
            setActionError(errorLabel(err, locale));
        } finally {
            setBusyKey(null);
        }
    }

    async function handleDelete(id: string) {
        setActionError(null);
        setStatusMessage(null);
        setBusyKey(`delete-${id}`);
        try {
            await mutate(`/account/telegram-connections/${id}`, 'DELETE');
            const msg = t('Disconnected Telegram connection removed.', 'اتصال قطع‌شده از لیست حذف شد.');
            setStatusMessage(msg);
            toast.success(msg);
            await loadConnections(true);
            notifyConnectionsChanged();
        } catch (err) {
            const msg = errorLabel(err, locale);
            setActionError(msg);
            toast.error(msg);
        } finally {
            setBusyKey(null);
        }
    }

    async function handleAuthPhone(event: React.FormEvent, id: string) {
        event.preventDefault();
        const w = wizardFor(id);
        setActionError(null);
        setStatusMessage(null);
        setBusyKey(`auth-${id}`);
        try {
            const res = await mutate<BrowserAuthStep>(`/account/telegram-connections/${id}/auth/phone`, 'POST', {
                phone: w.phone.trim(),
            });
            if (res.status === 'authorized') {
                patchWizard(id, {
                    method: 'phone',
                    step: 'phone',
                    phone: '',
                    code: '',
                    password: '',
                    challengeId: null,
                    hint: null,
                });
                setStatusMessage(t('Telegram account connected!', 'حساب تلگرام با موفقیت متصل شد!'));
                await loadConnections(true);
            } else if (res.status === 'code_required') {
                patchWizard(id, {
                    method: 'phone',
                    step: 'code',
                    challengeId: res.challenge_id,
                    code: '',
                    hint: t(
                        'Enter the verification code Telegram just sent to your app.',
                        'کد تأیید ارسال‌شده در پیام‌های تلگرام خود را وارد کنید.',
                    ),
                });
            } else {
                setActionError(
                    t('Telegram account sign-up is required before linking.', 'ابتدا در اپلیکیشن تلگرام ثبت‌نام کنید.'),
                );
            }
        } catch (err) {
            setActionError(errorLabel(err, locale));
        } finally {
            setBusyKey(null);
        }
    }

    async function handleAuthCode(event: React.FormEvent, id: string) {
        event.preventDefault();
        const w = wizardFor(id);
        if (!w.challengeId) return;
        setActionError(null);
        setStatusMessage(null);
        setBusyKey(`auth-${id}`);
        try {
            const res = await mutate<BrowserAuthStep>(`/account/telegram-connections/${id}/auth/code`, 'POST', {
                challenge_id: w.challengeId,
                code: w.code.trim(),
            });
            if (res.status === 'authorized') {
                patchWizard(id, {
                    method: 'phone',
                    step: 'phone',
                    phone: '',
                    code: '',
                    password: '',
                    challengeId: null,
                    hint: null,
                });
                setStatusMessage(t('Telegram account connected!', 'حساب تلگرام با موفقیت متصل شد!'));
                await loadConnections(true);
            } else if (res.status === 'password_required') {
                patchWizard(id, {
                    step: 'password',
                    password: '',
                    hint: t(
                        'Enter your Telegram two-step verification password.',
                        'رمز تأیید دو مرحله‌ای تلگرام را وارد کنید.',
                    ),
                });
            } else if (res.status === 'invalid_code') {
                patchWizard(id, {
                    code: '',
                    hint: t(
                        'That code did not match; check the digits and try again.',
                        'کد واردشده نادرست است؛ دوباره بررسی و ارسال کنید.',
                    ),
                });
            } else {
                setActionError(t('Telegram sign-up is required first.', 'ثبت‌نام در تلگرام لازم است.'));
            }
        } catch (err) {
            setActionError(errorLabel(err, locale));
        } finally {
            setBusyKey(null);
        }
    }

    async function handleAuthPassword(event: React.FormEvent, id: string) {
        event.preventDefault();
        const w = wizardFor(id);
        if (!w.challengeId) return;
        setActionError(null);
        setStatusMessage(null);
        setBusyKey(`auth-${id}`);
        try {
            const res = await mutate<BrowserAuthStep>(`/account/telegram-connections/${id}/auth/password`, 'POST', {
                challenge_id: w.challengeId,
                password: w.password,
            });
            if (res.status === 'authorized') {
                patchWizard(id, {
                    method: 'phone',
                    step: 'phone',
                    phone: '',
                    code: '',
                    password: '',
                    challengeId: null,
                    hint: null,
                });
                setStatusMessage(t('Telegram account connected!', 'حساب تلگرام با موفقیت متصل شد!'));
                await loadConnections(true);
            } else if (res.status === 'invalid_password') {
                patchWizard(id, {
                    password: '',
                    hint: t('Incorrect two-step password. Try again.', 'رمز دو مرحله‌ای نادرست است. دوباره تلاش کنید.'),
                });
            }
        } catch (err) {
            setActionError(errorLabel(err, locale));
        } finally {
            setBusyKey(null);
        }
    }

    async function handleStartQrAuth(id: string) {
        setActionError(null);
        setStatusMessage(null);
        setBusyKey(`auth-${id}`);
        try {
            const res = await mutate<BrowserAuthStep>(`/account/telegram-connections/${id}/auth/qr`, 'POST');
            if (res.status === 'authorized') {
                setStatusMessage(t('Telegram account connected!', 'حساب تلگرام با موفقیت متصل شد!'));
                await loadConnections(true);
            } else if (res.status === 'qr_required') {
                patchWizard(id, {
                    method: 'qr',
                    step: 'qr',
                    challengeId: res.challenge_id,
                    qrUrl: res.qr_login_url ?? null,
                    hint: t(
                        'Open the tg://login link in Telegram, then click "Check scan status".',
                        'لینک زیر را در تلگرام باز کنید و سپس روی «بررسی تایید» بزنید.',
                    ),
                });
            } else if (res.status === 'password_required') {
                patchWizard(id, {
                    method: 'qr',
                    step: 'password',
                    challengeId: res.challenge_id,
                    qrUrl: null,
                    hint: t(
                        'Two-step verification is enabled. Enter your password.',
                        'تایید دو مرحله‌ای فعال است. رمز خود را وارد کنید.',
                    ),
                });
            }
        } catch (err) {
            setActionError(errorLabel(err, locale));
        } finally {
            setBusyKey(null);
        }
    }

    async function handlePollQrAuth(id: string) {
        const w = wizardFor(id);
        if (!w.challengeId) return;
        setActionError(null);
        setStatusMessage(null);
        setBusyKey(`auth-${id}`);
        try {
            const res = await mutate<BrowserAuthStep>(`/account/telegram-connections/${id}/auth/qr/poll`, 'POST', {
                challenge_id: w.challengeId,
            });
            if (res.status === 'authorized') {
                patchWizard(id, {
                    method: 'phone',
                    step: 'phone',
                    phone: '',
                    code: '',
                    password: '',
                    qrUrl: null,
                    challengeId: null,
                    hint: null,
                });
                setStatusMessage(t('Telegram account connected!', 'حساب تلگرام با موفقیت متصل شد!'));
                await loadConnections(true);
            } else if (res.status === 'password_required') {
                patchWizard(id, {
                    step: 'password',
                    challengeId: res.challenge_id,
                    qrUrl: null,
                    hint: t(
                        'Two-step verification is required. Enter your Telegram password.',
                        'تایید دو مرحله‌ای لازم است. رمز تلگرام خود را وارد کنید.',
                    ),
                });
            } else if (res.status === 'qr_required') {
                patchWizard(id, {
                    step: 'qr',
                    challengeId: res.challenge_id,
                    qrUrl: res.qr_login_url ?? w.qrUrl,
                });
            }
        } catch (err) {
            setActionError(errorLabel(err, locale));
        } finally {
            setBusyKey(null);
        }
    }

    async function handleCancelAuth(id: string) {
        const w = wizardFor(id);
        setBusyKey(`auth-${id}`);
        try {
            await mutate(`/account/telegram-connections/${id}/auth/cancel`, 'POST', {
                challenge_id: w.challengeId ?? '',
            });
        } catch {
            // Reset local wizard state even if challenge already expired.
        } finally {
            patchWizard(id, {
                method: 'phone',
                step: 'phone',
                phone: '',
                code: '',
                password: '',
                qrUrl: null,
                challengeId: null,
                hint: null,
            });
            setBusyKey(null);
        }
    }

    async function handleBotAuth(event: React.FormEvent, id: string) {
        event.preventDefault();
        const token = (botTokens[id] ?? '').trim();
        if (!token) return;
        setActionError(null);
        setStatusMessage(null);
        setBusyKey(`auth-${id}`);
        try {
            const res = await mutate<BrowserAuthStep>(`/account/telegram-connections/${id}/auth/bot`, 'POST', {
                bot_token: token,
            });
            setBotTokens((prev) => ({ ...prev, [id]: '' }));
            if (res.status === 'authorized') {
                setStatusMessage(t('Telegram bot connected!', 'ربات تلگرام با موفقیت متصل شد!'));
                await loadConnections(true);
            }
        } catch (err) {
            setActionError(errorLabel(err, locale));
        } finally {
            setBusyKey(null);
        }
    }

    async function handleCreateInvite(event: React.FormEvent) {
        event.preventDefault();
        const targetId = inviteSessionId || authorizedConnections[0]?.id;
        if (!targetId) return;
        setActionError(null);
        setStatusMessage(null);
        setIssuedInviteToken(null);
        setBusyKey('invite-create');
        try {
            const res = await mutate<{ invite_token: string }>(
                `/account/telegram-connections/${targetId}/invites`,
                'POST',
                {
                    invited_email: inviteEmail.trim(),
                    quota_bytes: mibToBytesString(inviteQuotaMib),
                },
            );
            setIssuedInviteToken(res.invite_token);
            setCopiedToken(false);
            setInviteEmail('');
            setInviteQuotaMib('');
            await loadConnections(true);
        } catch (err) {
            setActionError(errorLabel(err, locale));
        } finally {
            setBusyKey(null);
        }
    }

    async function handleAcceptInvite(event: React.FormEvent) {
        event.preventDefault();
        setActionError(null);
        setStatusMessage(null);
        setBusyKey('invite-accept');
        try {
            await mutate('/account/telegram-connections/invites/accept', 'POST', {
                invite_token: acceptToken.trim(),
            });
            setAcceptToken('');
            setStatusMessage(t('Shared connection invite accepted.', 'دعوت اتصال اشتراکی پذیرفته شد.'));
            await loadConnections(true);
        } catch (err) {
            setActionError(errorLabel(err, locale));
        } finally {
            setBusyKey(null);
        }
    }

    async function handleRevokeInvite(inviteId: string) {
        setActionError(null);
        setBusyKey(`rev-inv-${inviteId}`);
        try {
            await mutate(`/account/telegram-connections/invites/${inviteId}`, 'DELETE');
            await loadConnections(true);
        } catch (err) {
            setActionError(errorLabel(err, locale));
        } finally {
            setBusyKey(null);
        }
    }

    async function handleGrantShared(event: React.FormEvent) {
        event.preventDefault();
        const targetId = grantSessionId || sharedEnabledConnections[0]?.id;
        if (!targetId) return;
        setActionError(null);
        setBusyKey('grant-create');
        try {
            await mutate(`/account/telegram-connections/${targetId}/grants`, 'POST', {
                grantee_email: grantEmail.trim(),
                quota_bytes: mibToBytesString(grantQuotaMib),
            });
            setGrantEmail('');
            setGrantQuotaMib('');
            setStatusMessage(t('Shared storage grant added.', 'دسترسی اشتراکی اضافه شد.'));
            await loadConnections(true);
        } catch (err) {
            setActionError(errorLabel(err, locale));
        } finally {
            setBusyKey(null);
        }
    }

    async function handleRevokeGrant(grantId: string) {
        setActionError(null);
        setBusyKey(`rev-grant-${grantId}`);
        try {
            await mutate(`/account/telegram-connections/grants/${grantId}`, 'DELETE');
            await loadConnections(true);
        } catch (err) {
            setActionError(errorLabel(err, locale));
        } finally {
            setBusyKey(null);
        }
    }

    async function handleResetCircuit(connectionId: string) {
        setActionError(null);
        setStatusMessage(null);
        setBusyKey(`circuit-reset-${connectionId}`);
        try {
            await mutate(`/account/telegram-connections/${connectionId}/circuit/reset`, 'POST');
            setStatusMessage(t('Connection resumed and ready to use.', 'اتصال دوباره آماده به کار شد.'));
            await loadConnections(true);
        } catch (err) {
            setActionError(errorLabel(err, locale));
        } finally {
            setBusyKey(null);
        }
    }

    async function handleReleaseLock(connectionId: string) {
        setActionError(null);
        setStatusMessage(null);
        setBusyKey(`release-lock-${connectionId}`);
        try {
            const updated = await mutate<TelegramConnectionItem>(
                `/account/telegram-connections/${connectionId}/release-lock`,
                'POST',
            );
            setConnections((prev) => prev.map((item) => (item.id === connectionId ? updated : item)));
            setWizards((prev) => {
                if (!(connectionId in prev)) return prev;
                const next = { ...prev };
                delete next[connectionId];
                return next;
            });
            notifyConnectionsChanged();
            const msg = t('Session lock released.', 'قفل نشست آزاد شد.');
            setStatusMessage(msg);
            toast.success(msg);
        } catch (err) {
            const msg = errorLabel(err, locale);
            setActionError(msg);
            toast.error(msg);
        } finally {
            setBusyKey(null);
        }
    }

    const authorizedConnections = connections.filter((c) => c.state === 'authorized');
    const sharedEnabledConnections = authorizedConnections.filter((c) => c.shared_enabled);

    return (
        <div className="space-y-4">
            <div className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-primary/20 bg-primary/[0.04] p-3.5 dark:bg-primary/[0.08]">
                <p className="max-w-xl text-xs leading-relaxed text-foreground/85">
                    {t(
                        'Connect your Telegram account to store files in Saved Messages, or automatically create a dedicated private channel or group with one click.',
                        'حساب تلگرام خود را متصل کنید تا فایل‌ها در پیام‌های ذخیره‌شده قرار بگیرند یا بلافاصله یک کانال یا گروه خصوصی برای ذخیره‌سازی به‌صورت خودکار بسازید.',
                    )}
                </p>
                <div className="flex flex-wrap items-center gap-2">
                    {verified && (
                        <Button
                            type="button"
                            size="sm"
                            onClick={() => {
                                setCreateKind('personal');
                                setCreateDestKind('saved_messages');
                                setCreateStep(1);
                                setShowCreateForm(true);
                            }}
                        >
                            <Plus className="size-3.5" aria-hidden="true" />
                            {t('Connect Telegram', 'اتصال تلگرام جدید')}
                        </Button>
                    )}
                    <Button
                        type="button"
                        variant="outline"
                        size="sm"
                        onClick={() => setShowSharingPanel((prev) => !prev)}
                    >
                        <Users className="size-3.5 text-teal-600 dark:text-teal-300" aria-hidden="true" />
                        {t('Invites & shared', 'دعوت‌ها و اشتراکی')}
                    </Button>
                    <Button
                        type="button"
                        variant="ghost"
                        size="sm"
                        aria-label={t('Refresh connections', 'به‌روزرسانی اتصال‌ها')}
                        onClick={() => void loadConnections(true)}
                    >
                        <RefreshCw className="size-3.5" aria-hidden="true" />
                    </Button>
                </div>
            </div>

            {!verified && (
                <p className="rounded-xl border border-amber-500/30 bg-amber-500/10 px-3.5 py-2.5 text-xs text-amber-800 dark:text-amber-200">
                    {t('Verify your email first before adding Telegram connections.', 'ابتدا ایمیل خود را تأیید کنید.')}
                </p>
            )}

            {statusMessage && (
                <div
                    role="status"
                    className="rounded-xl border border-emerald-500/30 bg-emerald-500/10 px-3.5 py-2.5 text-xs font-medium text-emerald-800 dark:text-emerald-200"
                >
                    {statusMessage}
                </div>
            )}
            {actionError && (
                <div
                    role="alert"
                    className="rounded-xl border border-destructive/40 bg-destructive/10 px-3.5 py-2.5 text-xs font-medium text-danger-text"
                >
                    {actionError}
                </div>
            )}

            <Dialog
                open={showCreateForm && verified}
                onOpenChange={(next) => {
                    setShowCreateForm(next);
                    if (!next) setCreateStep(1);
                }}
            >
                <DialogContent className="max-w-xl">
                    <DialogHeader>
                        <DialogTitle>{t('Connect Telegram storage', 'اتصال فضای ذخیره‌سازی تلگرام')}</DialogTitle>
                        <DialogDescription>
                            {t(
                                `Step ${createStep} of 3 — configure your account type, destination, and optional limits.`,
                                `مرحله ${createStep} از ۳ — نوع حساب، مقصد ذخیره و محدودیت‌های اختیاری را مشخص کنید.`,
                            )}
                        </DialogDescription>
                    </DialogHeader>
                    <div className="flex items-center gap-1.5" aria-label={t('Wizard steps', 'مراحل ویزارد')}>
                        {([1, 2, 3] as const).map((step) => (
                            <button
                                key={step}
                                type="button"
                                onClick={() => setCreateStep(step)}
                                className={
                                    'h-1.5 flex-1 rounded-full transition-colors ' +
                                    (createStep >= step ? 'bg-primary' : 'bg-muted')
                                }
                                aria-label={t(`Step ${step}`, `مرحله ${step}`)}
                            />
                        ))}
                    </div>
                    <form onSubmit={handleCreateConnection} className="space-y-4 text-sm">
                        {createStep === 1 && (
                            <div className="space-y-4 tab-panel-arrive">
                                <div className="space-y-1.5">
                                    <Label className="text-xs font-medium text-muted-foreground">
                                        {t('1. Choose connection type', '۱. نوع اتصال را انتخاب کنید')}
                                    </Label>
                                    <ChoiceCardGroup label={t('Connection type', 'نوع اتصال')} columns={2}>
                                        <ChoiceCard
                                            selected={createKind === 'personal'}
                                            onSelect={() => setCreateKind('personal')}
                                            title={t('Personal account', 'حساب شخصی')}
                                            badge={t('Recommended', 'پیشنهادی')}
                                            description={t(
                                                'Supports Saved Messages and one-click auto-creation of private channels or groups.',
                                                'پشتیبانی از پیام‌های ذخیره‌شده و ساخت خودکار کانال یا گروه خصوصی.',
                                            )}
                                            icon={UserRound}
                                            tone="sky"
                                        />
                                        <ChoiceCard
                                            selected={createKind === 'bot'}
                                            onSelect={() => {
                                                setCreateKind('bot');
                                                if (createDestKind === 'saved_messages') {
                                                    setCreateDestKind('channel');
                                                }
                                            }}
                                            title={t('Bot connection', 'اتصال ربات')}
                                            description={t(
                                                'Uses a @BotFather token to upload to an existing channel or group you manage.',
                                                'مناسب برای آپلود با توکن ربات در یک کانال یا گروه موجود.',
                                            )}
                                            icon={Bot}
                                            tone="violet"
                                        />
                                    </ChoiceCardGroup>
                                </div>
                                <div className="flex justify-end gap-2">
                                    <Button
                                        type="button"
                                        variant="ghost"
                                        size="sm"
                                        onClick={() => setShowCreateForm(false)}
                                    >
                                        {t('Cancel', 'انصراف')}
                                    </Button>
                                    <Button type="button" size="sm" onClick={() => setCreateStep(2)}>
                                        {t('Next: Destination', 'بعدی: انتخاب مقصد')}
                                    </Button>
                                </div>
                            </div>
                        )}

                        {createStep === 2 && (
                            <div className="space-y-4 tab-panel-arrive">
                                <div className="space-y-1.5">
                                    <Label className="text-xs font-medium text-muted-foreground">
                                        {t('2. Where should files be stored?', '۲. فایل‌ها کجا ذخیره شوند؟')}
                                    </Label>
                                    <ChoiceCardGroup
                                        label={t('Storage destination', 'مقصد ذخیره‌سازی')}
                                        columns={createKind === 'personal' ? 3 : 2}
                                    >
                                        {createKind === 'personal' && (
                                            <ChoiceCard
                                                selected={createDestKind === 'saved_messages'}
                                                onSelect={() => setCreateDestKind('saved_messages')}
                                                title={t('Saved Messages', 'پیام‌های ذخیره‌شده')}
                                                badge={t('Fastest', 'سریع‌ترین')}
                                                description={t(
                                                    'Ready right away — you can switch or auto-create a channel later.',
                                                    'آماده بلافاصله پس از ورود؛ بعداً هم می‌توانید کانال خودکار بسازید.',
                                                )}
                                                icon={Bookmark}
                                                tone="amber"
                                            />
                                        )}
                                        <ChoiceCard
                                            selected={createDestKind === 'channel'}
                                            onSelect={() => setCreateDestKind('channel')}
                                            title={t('Private channel', 'کانال خصوصی')}
                                            description={t(
                                                'Dedicated private archive channel with an existing chat ID.',
                                                'کانال خصوصی با شناسه عددی مشخص برای آرشیو منظم فایل‌ها.',
                                            )}
                                            icon={Radio}
                                            tone="sky"
                                        />
                                        <ChoiceCard
                                            selected={createDestKind === 'group'}
                                            onSelect={() => setCreateDestKind('group')}
                                            title={t('Private group', 'گروه خصوصی')}
                                            description={t(
                                                'Private supergroup with an existing chat ID.',
                                                'گروه خصوصی با شناسه عددی مشخص.',
                                            )}
                                            icon={Users}
                                            tone="emerald"
                                        />
                                    </ChoiceCardGroup>
                                </div>
                                <div className="grid gap-3 sm:grid-cols-2">
                                    <div className="space-y-1">
                                        <Label htmlFor="tg-create-label">
                                            {t('Friendly name (optional)', 'نام دلخواه (اختیاری)')}
                                        </Label>
                                        <Input
                                            id="tg-create-label"
                                            value={createLabel}
                                            onChange={(e) => setCreateLabel(e.target.value)}
                                            placeholder={t('e.g. My Cloud Drive', 'مثلاً فضای ابری من')}
                                            maxLength={120}
                                        />
                                    </div>
                                    {createDestKind !== 'saved_messages' && (
                                        <>
                                            <div className="space-y-1">
                                                <Label htmlFor="tg-create-chat-id">
                                                    {t('Target chat ID', 'شناسه عددی چت')}
                                                </Label>
                                                <Input
                                                    id="tg-create-chat-id"
                                                    dir="ltr"
                                                    value={createChatId}
                                                    onChange={(e) => setCreateChatId(e.target.value)}
                                                    placeholder="-1001234567890"
                                                    required
                                                />
                                            </div>
                                            <div className="space-y-1 sm:col-span-2">
                                                <Label htmlFor="tg-create-dest-title">
                                                    {t(
                                                        'Channel or group title (optional)',
                                                        'عنوان کانال یا گروه (اختیاری)',
                                                    )}
                                                </Label>
                                                <Input
                                                    id="tg-create-dest-title"
                                                    value={createDestTitle}
                                                    onChange={(e) => setCreateDestTitle(e.target.value)}
                                                    maxLength={200}
                                                />
                                            </div>
                                        </>
                                    )}
                                </div>
                                <div className="flex justify-between gap-2">
                                    <Button type="button" variant="outline" size="sm" onClick={() => setCreateStep(1)}>
                                        {t('Back', 'قبلی')}
                                    </Button>
                                    <Button
                                        type="button"
                                        size="sm"
                                        disabled={createDestKind !== 'saved_messages' && !createChatId.trim()}
                                        onClick={() => setCreateStep(3)}
                                    >
                                        {t('Next: Options', 'بعدی: گزینه‌ها')}
                                    </Button>
                                </div>
                            </div>
                        )}

                        {createStep === 3 && (
                            <div className="space-y-4 tab-panel-arrive">
                                <div className="grid gap-3 sm:grid-cols-2">
                                    <div className="space-y-1">
                                        <Label htmlFor="tg-create-quota">
                                            {t('Connection quota (MiB, optional)', 'سهمیه اتصال (مگابایت، اختیاری)')}
                                        </Label>
                                        <Input
                                            id="tg-create-quota"
                                            dir="ltr"
                                            type="number"
                                            min="1"
                                            value={createQuotaMib}
                                            onChange={(e) => setCreateQuotaMib(e.target.value)}
                                            placeholder="5120"
                                        />
                                    </div>
                                    <div className="space-y-1">
                                        <Label htmlFor="tg-create-max-up">
                                            {t('Max file size (MiB, optional)', 'حداکثر حجم فایل (مگابایت)')}
                                        </Label>
                                        <Input
                                            id="tg-create-max-up"
                                            dir="ltr"
                                            type="number"
                                            min="1"
                                            value={createMaxUploadMib}
                                            onChange={(e) => setCreateMaxUploadMib(e.target.value)}
                                            placeholder="2000"
                                        />
                                    </div>
                                </div>
                                <div className="flex items-center justify-between gap-3 rounded-xl border border-border/75 bg-muted/20 px-3 py-2.5">
                                    <span className="text-xs font-medium">
                                        {t('Use as default storage connection', 'تنظیم به‌عنوان اتصال پیش‌فرض')}
                                    </span>
                                    <Switch
                                        checked={createIsDefault}
                                        onCheckedChange={(v) => setCreateIsDefault(Boolean(v))}
                                        aria-label={t(
                                            'Use as default storage connection',
                                            'تنظیم به‌عنوان اتصال پیش‌فرض',
                                        )}
                                    />
                                </div>
                                <div className="flex justify-between gap-2">
                                    <Button type="button" variant="outline" size="sm" onClick={() => setCreateStep(2)}>
                                        {t('Back', 'قبلی')}
                                    </Button>
                                    <Button type="submit" size="sm" disabled={busyKey === 'create'}>
                                        <Plus className="size-3.5" aria-hidden="true" />
                                        {t('Create connection', 'ایجاد اتصال')}
                                    </Button>
                                </div>
                            </div>
                        )}
                    </form>
                </DialogContent>
            </Dialog>

            {connections.length === 0 ? (
                <div className="flex flex-col items-center gap-2 rounded-xl border border-dashed bg-muted/15 px-4 py-8 text-center">
                    <IconBadge icon={UserRound} tone="sky" size="lg" />
                    <p className="text-sm font-medium">
                        {t('No connections are linked.', 'هنوز اتصالی ثبت نشده است.')}
                    </p>
                    <p className="max-w-sm text-xs text-muted-foreground">
                        {t(
                            'Add your Telegram account to unlock cloud storage and automatic private channel creation.',
                            'برای ذخیره فایل‌ها در تلگرام و ساخت خودکار کانال یا گروه خصوصی، یک اتصال جدید اضافه کنید.',
                        )}
                    </p>
                </div>
            ) : (
                <ul className="space-y-3">
                    {connections.map((connection) => {
                        const wizard = wizardFor(connection.id);
                        const isPersonal = connection.kind === 'personal';
                        const isAuthorizedPersonal = isPersonal && connection.state === 'authorized';
                        const hasCooldown =
                            (connection.circuit_state && connection.circuit_state !== 'closed') ||
                            (connection.cooldown_remaining_ms ?? 0) > 0;
                        const discoveredList = dialogsByConn[connection.id];

                        return (
                            <li
                                key={connection.id}
                                className="min-w-0 space-y-3 rounded-xl border border-border/80 bg-card p-4 text-sm shadow-2xs"
                            >
                                <div className="flex flex-wrap items-start justify-between gap-2.5">
                                    <div className="flex min-w-0 items-start gap-3">
                                        <IconBadge
                                            icon={isPersonal ? UserRound : Bot}
                                            tone={
                                                connection.state === 'invalidated'
                                                    ? 'slate'
                                                    : isPersonal
                                                      ? 'sky'
                                                      : 'violet'
                                            }
                                            size="md"
                                            className="mt-0.5"
                                        />
                                        <div className="min-w-0 space-y-1.5">
                                            <div className="flex flex-wrap items-center gap-1.5">
                                                <span className="font-semibold text-foreground">
                                                    {isPersonal
                                                        ? t('Personal account', 'حساب شخصی')
                                                        : t('Bot connection', 'اتصال ربات')}{' '}
                                                    {connection.label ? `(${connection.label}) ` : ''}
                                                    <bdi className="text-muted-foreground">#{connection.id}</bdi>
                                                </span>
                                                <Badge variant="outline" className={stateBadgeClass(connection.state)}>
                                                    {connectionStateLabel(connection.state)}
                                                </Badge>
                                                {connection.is_default && (
                                                    <Badge variant="default">{t('Default', 'پیش‌فرض')}</Badge>
                                                )}
                                                {connection.shared_enabled && (
                                                    <Badge variant="outline">{t('Shared', 'اشتراکی')}</Badge>
                                                )}
                                                {connection.in_use && (
                                                    <Badge className="border-sky-500/25 bg-sky-500/12 text-sky-700 dark:text-sky-300">
                                                        {t('In use', 'در حال استفاده')}
                                                    </Badge>
                                                )}
                                                {hasCooldown && (
                                                    <Badge variant="destructive">
                                                        {connection.circuit_state === 'half_open'
                                                            ? t('Checking', 'در حال بررسی')
                                                            : t('Temporarily paused', 'توقف موقت')}
                                                        {(connection.cooldown_remaining_ms ?? 0) > 0
                                                            ? ` (${Math.ceil((connection.cooldown_remaining_ms ?? 0) / 1000)}s)`
                                                            : ''}
                                                    </Badge>
                                                )}
                                                {(connection.flood_remaining_ms ?? 0) > 0 && (
                                                    <Badge variant="outline">
                                                        {t(
                                                            `Rate limit ${Math.ceil((connection.flood_remaining_ms ?? 0) / 1000)}s`,
                                                            `محدودیت موقت ${Math.ceil((connection.flood_remaining_ms ?? 0) / 1000)}ث`,
                                                        )}
                                                    </Badge>
                                                )}
                                            </div>
                                            <div className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
                                                <span className="inline-flex items-center gap-1 rounded-md bg-muted/60 px-2 py-0.5 font-medium text-foreground/85">
                                                    {connection.destination_kind === 'saved_messages' ? (
                                                        <Bookmark
                                                            className="size-3 text-amber-500"
                                                            aria-hidden="true"
                                                        />
                                                    ) : connection.destination_kind === 'channel' ? (
                                                        <Radio className="size-3 text-sky-500" aria-hidden="true" />
                                                    ) : (
                                                        <Users className="size-3 text-emerald-500" aria-hidden="true" />
                                                    )}
                                                    {destinationLabel(connection)}
                                                </span>
                                                {connection.quota_bytes && (
                                                    <span dir="ltr" className="tabular-nums">
                                                        {bytesLabel(connection.used_bytes)} /{' '}
                                                        {bytesLabel(connection.quota_bytes)}
                                                    </span>
                                                )}
                                            </div>
                                        </div>
                                    </div>
                                    {connection.state === 'invalidated' ? (
                                        <div className="flex flex-wrap gap-1.5">
                                            {connection.in_use && (
                                                <Button
                                                    type="button"
                                                    variant="outline"
                                                    size="sm"
                                                    disabled={busyKey === `release-lock-${connection.id}`}
                                                    onClick={() => void handleReleaseLock(connection.id)}
                                                >
                                                    <Unlock
                                                        className="size-3.5 text-amber-600 dark:text-amber-300"
                                                        aria-hidden="true"
                                                    />
                                                    {t('Release lock', 'لغو و آزادسازی نشست')}
                                                </Button>
                                            )}
                                            <Button
                                                type="button"
                                                variant="outline"
                                                size="sm"
                                                disabled={connection.in_use || busyKey === `reconnect-${connection.id}`}
                                                onClick={() => void handleReconnect(connection.id)}
                                            >
                                                <RefreshCw
                                                    className="size-3.5 text-emerald-600 dark:text-emerald-300"
                                                    aria-hidden="true"
                                                />
                                                {t('Reconnect', 'اتصال مجدد')}
                                            </Button>
                                            <Button
                                                type="button"
                                                variant="outline"
                                                size="sm"
                                                disabled={connection.in_use || busyKey === `delete-${connection.id}`}
                                                onClick={() => void handleDelete(connection.id)}
                                            >
                                                <Trash2 className="size-3.5 text-rose-500" aria-hidden="true" />
                                                {t('Delete', 'حذف')}
                                            </Button>
                                        </div>
                                    ) : (
                                        <div className="flex flex-wrap gap-1.5">
                                            {connection.in_use && (
                                                <Button
                                                    type="button"
                                                    variant="outline"
                                                    size="sm"
                                                    disabled={busyKey === `release-lock-${connection.id}`}
                                                    onClick={() => void handleReleaseLock(connection.id)}
                                                >
                                                    <Unlock
                                                        className="size-3.5 text-amber-600 dark:text-amber-300"
                                                        aria-hidden="true"
                                                    />
                                                    {t('Release lock', 'لغو و آزادسازی نشست')}
                                                </Button>
                                            )}
                                            {isAuthorizedPersonal && (
                                                <Button
                                                    type="button"
                                                    variant={autoCreateId === connection.id ? 'secondary' : 'outline'}
                                                    size="sm"
                                                    disabled={
                                                        connection.in_use || busyKey === `autocreate-${connection.id}`
                                                    }
                                                    onClick={() => openAutoCreate(connection)}
                                                >
                                                    <Sparkles
                                                        className="size-3.5 text-amber-500 dark:text-amber-300"
                                                        aria-hidden="true"
                                                    />
                                                    {t('Create channel / group', 'ساخت کانال / گروه')}
                                                </Button>
                                            )}
                                            {hasCooldown && (
                                                <Button
                                                    type="button"
                                                    variant="outline"
                                                    size="sm"
                                                    disabled={busyKey === `circuit-reset-${connection.id}`}
                                                    onClick={() => void handleResetCircuit(connection.id)}
                                                >
                                                    <RefreshCw
                                                        className="size-3.5 text-emerald-600"
                                                        aria-hidden="true"
                                                    />
                                                    {t('Resume now', 'تلاش مجدد')}
                                                </Button>
                                            )}
                                            <Button
                                                type="button"
                                                variant={editingId === connection.id ? 'secondary' : 'outline'}
                                                size="sm"
                                                onClick={() => openEdit(connection)}
                                            >
                                                <Settings2 className="size-3.5" aria-hidden="true" />
                                                {t('Configure', 'تنظیمات')}
                                            </Button>
                                            <Button
                                                type="button"
                                                variant="outline"
                                                size="sm"
                                                disabled={connection.in_use}
                                                onClick={() => {
                                                    setEditingId(null);
                                                    setAutoCreateId(null);
                                                    setDisconnectPassword('');
                                                    setDisconnectId((prev) =>
                                                        prev === connection.id ? null : connection.id,
                                                    );
                                                }}
                                            >
                                                <ShieldAlert className="size-3.5 text-rose-500" aria-hidden="true" />
                                                {t('Disconnect', 'قطع اتصال')}
                                            </Button>
                                        </div>
                                    )}
                                </div>

                                {autoCreateId === connection.id && isAuthorizedPersonal && (
                                    <form
                                        onSubmit={(e) => void handleAutoCreateDestination(e, connection.id)}
                                        className="space-y-3.5 rounded-xl border border-primary/25 bg-primary/[0.04] p-4 dark:bg-primary/[0.08]"
                                    >
                                        <div className="flex items-start gap-2.5">
                                            <IconBadge
                                                icon={MessageSquarePlus}
                                                tone="primary"
                                                size="sm"
                                                className="mt-0.5"
                                            />
                                            <div>
                                                <h4 className="text-sm font-semibold">
                                                    {t(
                                                        'Auto-create a private Telegram channel or group',
                                                        'ایجاد خودکار کانال یا گروه خصوصی در تلگرام',
                                                    )}
                                                </h4>
                                                <p className="text-xs text-muted-foreground">
                                                    {t(
                                                        'RoxiFile creates the destination directly on your Telegram account and optionally switches uploads to it right away.',
                                                        'روکسی‌فایل مقصد را مستقیماً روی اکانت تلگرام شما می‌سازد و در صورت تمایل بلافاصله مقصد آپلودها را به آن تغییر می‌دهد.',
                                                    )}
                                                </p>
                                            </div>
                                        </div>

                                        <ChoiceCardGroup label={t('Destination type', 'نوع مقصد')} columns={2}>
                                            <ChoiceCard
                                                selected={autoKind === 'channel'}
                                                onSelect={() => {
                                                    setAutoKind('channel');
                                                    if (
                                                        autoTitle === 'RoxiFile Group' ||
                                                        autoTitle === 'گروه ذخیره‌سازی روکسی‌فایل'
                                                    ) {
                                                        setAutoTitle(
                                                            locale === 'fa'
                                                                ? 'فضای ذخیره‌سازی روکسی‌فایل'
                                                                : 'RoxiFile Storage',
                                                        );
                                                    }
                                                }}
                                                title={t('Private channel', 'کانال خصوصی')}
                                                badge={t('Recommended', 'پیشنهادی')}
                                                description={t(
                                                    'Clean private broadcast archive with zero clutter.',
                                                    'کانال خصوصی و مرتب برای نگهداری فایل‌های شما.',
                                                )}
                                                icon={Radio}
                                                tone="sky"
                                            />
                                            <ChoiceCard
                                                selected={autoKind === 'group'}
                                                onSelect={() => {
                                                    setAutoKind('group');
                                                    if (
                                                        autoTitle === 'RoxiFile Storage' ||
                                                        autoTitle === 'فضای ذخیره‌سازی روکسی‌فایل'
                                                    ) {
                                                        setAutoTitle(
                                                            locale === 'fa'
                                                                ? 'گروه ذخیره‌سازی روکسی‌فایل'
                                                                : 'RoxiFile Group',
                                                        );
                                                    }
                                                }}
                                                title={t('Private group', 'گروه خصوصی')}
                                                description={t(
                                                    'Private supergroup when you prefer group-based storage.',
                                                    'سوپرگروه خصوصی در صورتی که گروه را ترجیح می‌دهید.',
                                                )}
                                                icon={Users}
                                                tone="emerald"
                                            />
                                        </ChoiceCardGroup>

                                        <div className="grid gap-3 sm:grid-cols-2">
                                            <div className="space-y-1">
                                                <Label htmlFor={`tg-auto-title-${connection.id}`}>
                                                    {t('Title', 'عنوان')}
                                                </Label>
                                                <Input
                                                    id={`tg-auto-title-${connection.id}`}
                                                    value={autoTitle}
                                                    onChange={(e) => setAutoTitle(e.target.value)}
                                                    maxLength={128}
                                                    required
                                                />
                                            </div>
                                            <div className="space-y-1">
                                                <Label htmlFor={`tg-auto-about-${connection.id}`}>
                                                    {t('Description (optional)', 'توضیحات (اختیاری)')}
                                                </Label>
                                                <Input
                                                    id={`tg-auto-about-${connection.id}`}
                                                    value={autoAbout}
                                                    onChange={(e) => setAutoAbout(e.target.value)}
                                                    maxLength={255}
                                                />
                                            </div>
                                        </div>

                                        <label className="flex items-center gap-2 text-xs font-medium">
                                            <input
                                                type="checkbox"
                                                checked={autoBind}
                                                onChange={(e) => setAutoBind(e.target.checked)}
                                            />
                                            {t(
                                                'Use immediately as this connection’s storage destination',
                                                'بلافاصله به‌عنوان مقصد ذخیره‌سازی این اتصال تنظیم شود',
                                            )}
                                        </label>

                                        <div className="flex flex-wrap gap-2">
                                            <Button
                                                type="submit"
                                                size="sm"
                                                disabled={
                                                    !autoTitle.trim() || busyKey === `autocreate-${connection.id}`
                                                }
                                            >
                                                <Sparkles className="size-3.5" aria-hidden="true" />
                                                {busyKey === `autocreate-${connection.id}`
                                                    ? t('Creating on Telegram…', 'در حال ساخت در تلگرام…')
                                                    : autoKind === 'channel'
                                                      ? t('Create private channel', 'ایجاد کانال خصوصی')
                                                      : t('Create private group', 'ایجاد گروه خصوصی')}
                                            </Button>
                                            <Button
                                                type="button"
                                                variant="outline"
                                                size="sm"
                                                onClick={() => setAutoCreateId(null)}
                                            >
                                                {t('Cancel', 'انصراف')}
                                            </Button>
                                        </div>
                                    </form>
                                )}

                                {connection.state === 'pending' && (
                                    <div className="space-y-3.5 rounded-xl border border-amber-500/25 bg-amber-500/[0.04] p-4 dark:bg-amber-500/[0.06]">
                                        {!liveAuthEnabled && (
                                            <p className="text-xs text-muted-foreground">
                                                {t(
                                                    'Live browser MTProto engine (`grammers-client`) is disabled in this build; compile with `--features grammers-client` or use the CLI command below.',
                                                    'موتور زنده MTProto مرورگر در این بیلد فعال نیست؛ با `--features grammers-client` کامپایل کنید یا از دستور خط فرمان زیر استفاده کنید.',
                                                )}
                                            </p>
                                        )}

                                        {isPersonal ? (
                                            <div className="space-y-3">
                                                {wizard.step === 'phone' && (
                                                    <ChoiceCardGroup
                                                        label={t('Sign-in method', 'روش ورود')}
                                                        columns={2}
                                                    >
                                                        <ChoiceCard
                                                            selected={wizard.method === 'phone'}
                                                            onSelect={() =>
                                                                patchWizard(connection.id, { method: 'phone' })
                                                            }
                                                            title={t('Phone number & code', 'شماره تلفن و کد تایید')}
                                                            description={t(
                                                                'Receive a login code directly in your Telegram app.',
                                                                'دریافت کد ورود در پیام‌های تلگرام.',
                                                            )}
                                                            icon={Smartphone}
                                                            tone="sky"
                                                        />
                                                        <ChoiceCard
                                                            selected={wizard.method === 'qr'}
                                                            onSelect={() =>
                                                                patchWizard(connection.id, { method: 'qr' })
                                                            }
                                                            title={t('Telegram login link', 'لینک ورود سریع تلگرام')}
                                                            description={t(
                                                                'Sign in by opening a quick tg://login link.',
                                                                'ورود با باز کردن لینک سریع در تلگرام.',
                                                            )}
                                                            icon={QrCode}
                                                            tone="violet"
                                                        />
                                                    </ChoiceCardGroup>
                                                )}

                                                {wizard.hint && (
                                                    <p className="rounded-lg bg-background/80 px-3 py-2 text-xs font-medium text-foreground">
                                                        {wizard.hint}
                                                    </p>
                                                )}

                                                {wizard.step === 'phone' && wizard.method === 'phone' && (
                                                    <form
                                                        onSubmit={(e) => handleAuthPhone(e, connection.id)}
                                                        className="flex flex-wrap items-end gap-2"
                                                    >
                                                        <div className="min-w-48 flex-1 space-y-1">
                                                            <Label htmlFor={`tg-phone-${connection.id}`}>
                                                                {t(
                                                                    'Phone number (with country code)',
                                                                    'شماره تلفن (با کد کشور)',
                                                                )}
                                                            </Label>
                                                            <Input
                                                                id={`tg-phone-${connection.id}`}
                                                                dir="ltr"
                                                                value={wizard.phone}
                                                                onChange={(e) =>
                                                                    patchWizard(connection.id, {
                                                                        phone: e.target.value,
                                                                    })
                                                                }
                                                                placeholder="+989121234567"
                                                                required
                                                            />
                                                        </div>
                                                        <Button
                                                            type="submit"
                                                            size="sm"
                                                            disabled={
                                                                !liveAuthEnabled || busyKey === `auth-${connection.id}`
                                                            }
                                                        >
                                                            <KeyRound className="size-3.5" aria-hidden="true" />
                                                            {busyKey === `auth-${connection.id}`
                                                                ? t('Sending…', 'در حال ارسال…')
                                                                : t('Send Telegram code', 'ارسال کد تلگرام')}
                                                        </Button>
                                                    </form>
                                                )}

                                                {wizard.step === 'phone' && wizard.method === 'qr' && (
                                                    <div className="flex flex-wrap items-center gap-2">
                                                        <Button
                                                            type="button"
                                                            size="sm"
                                                            disabled={
                                                                !liveAuthEnabled || busyKey === `auth-${connection.id}`
                                                            }
                                                            onClick={() => void handleStartQrAuth(connection.id)}
                                                        >
                                                            <QrCode className="size-3.5" aria-hidden="true" />
                                                            {t('Generate login link', 'دریافت لینک ورود')}
                                                        </Button>
                                                    </div>
                                                )}

                                                {wizard.step === 'qr' && (
                                                    <div className="space-y-2">
                                                        <div className="flex flex-wrap items-end gap-2">
                                                            <div className="min-w-48 flex-1 space-y-1">
                                                                <Label htmlFor={`tg-qr-${connection.id}`}>
                                                                    {t('Telegram login token link', 'لینک ورود تلگرام')}
                                                                </Label>
                                                                <Input
                                                                    id={`tg-qr-${connection.id}`}
                                                                    dir="ltr"
                                                                    readOnly
                                                                    value={wizard.qrUrl ?? ''}
                                                                />
                                                            </div>
                                                            <Button
                                                                type="button"
                                                                size="sm"
                                                                disabled={busyKey === `auth-${connection.id}`}
                                                                onClick={() => void handlePollQrAuth(connection.id)}
                                                            >
                                                                <RefreshCw className="size-3.5" aria-hidden="true" />
                                                                {t('Check scan status', 'بررسی تایید')}
                                                            </Button>
                                                            <Button
                                                                type="button"
                                                                variant="outline"
                                                                size="sm"
                                                                onClick={() => void handleCancelAuth(connection.id)}
                                                            >
                                                                {t('Cancel', 'انصراف')}
                                                            </Button>
                                                        </div>
                                                    </div>
                                                )}

                                                {wizard.step === 'code' && (
                                                    <form
                                                        onSubmit={(e) => handleAuthCode(e, connection.id)}
                                                        className="flex flex-wrap items-end gap-2"
                                                    >
                                                        <div className="min-w-40 flex-1 space-y-1">
                                                            <Label htmlFor={`tg-code-${connection.id}`}>
                                                                {t('Verification code', 'کد تأیید')}
                                                            </Label>
                                                            <Input
                                                                id={`tg-code-${connection.id}`}
                                                                dir="ltr"
                                                                value={wizard.code}
                                                                onChange={(e) =>
                                                                    patchWizard(connection.id, { code: e.target.value })
                                                                }
                                                                placeholder="12345"
                                                                required
                                                            />
                                                        </div>
                                                        <Button
                                                            type="submit"
                                                            size="sm"
                                                            disabled={busyKey === `auth-${connection.id}`}
                                                        >
                                                            {busyKey === `auth-${connection.id}`
                                                                ? t('Verifying…', 'در حال بررسی…')
                                                                : t('Verify code', 'تأیید کد')}
                                                        </Button>
                                                        <Button
                                                            type="button"
                                                            variant="outline"
                                                            size="sm"
                                                            onClick={() => void handleCancelAuth(connection.id)}
                                                        >
                                                            {t('Cancel', 'انصراف')}
                                                        </Button>
                                                    </form>
                                                )}

                                                {wizard.step === 'password' && (
                                                    <form
                                                        onSubmit={(e) => handleAuthPassword(e, connection.id)}
                                                        className="flex flex-wrap items-end gap-2"
                                                    >
                                                        <div className="min-w-48 flex-1 space-y-1">
                                                            <Label htmlFor={`tg-2fa-${connection.id}`}>
                                                                {t(
                                                                    'Telegram two-step password',
                                                                    'رمز دو مرحله‌ای تلگرام',
                                                                )}
                                                            </Label>
                                                            <Input
                                                                id={`tg-2fa-${connection.id}`}
                                                                type="password"
                                                                value={wizard.password}
                                                                onChange={(e) =>
                                                                    patchWizard(connection.id, {
                                                                        password: e.target.value,
                                                                    })
                                                                }
                                                                required
                                                            />
                                                        </div>
                                                        <Button
                                                            type="submit"
                                                            size="sm"
                                                            disabled={busyKey === `auth-${connection.id}`}
                                                        >
                                                            {t('Verify password', 'تأیید رمز')}
                                                        </Button>
                                                        <Button
                                                            type="button"
                                                            variant="outline"
                                                            size="sm"
                                                            onClick={() => void handleCancelAuth(connection.id)}
                                                        >
                                                            {t('Cancel', 'انصراف')}
                                                        </Button>
                                                    </form>
                                                )}
                                            </div>
                                        ) : (
                                            <form
                                                onSubmit={(e) => handleBotAuth(e, connection.id)}
                                                className="flex flex-wrap items-end gap-2"
                                            >
                                                <div className="min-w-48 flex-1 space-y-1">
                                                    <Label htmlFor={`tg-bot-${connection.id}`}>
                                                        {t('Bot token (from @BotFather)', 'توکن ربات (از @BotFather)')}
                                                    </Label>
                                                    <Input
                                                        id={`tg-bot-${connection.id}`}
                                                        type="password"
                                                        dir="ltr"
                                                        value={botTokens[connection.id] ?? ''}
                                                        onChange={(e) =>
                                                            setBotTokens((prev) => ({
                                                                ...prev,
                                                                [connection.id]: e.target.value,
                                                            }))
                                                        }
                                                        placeholder="123456:ABC..."
                                                        required
                                                    />
                                                </div>
                                                <Button
                                                    type="submit"
                                                    size="sm"
                                                    disabled={!liveAuthEnabled || busyKey === `auth-${connection.id}`}
                                                >
                                                    {t('Authorize bot', 'اتصال ربات')}
                                                </Button>
                                            </form>
                                        )}

                                        {ownerId && (
                                            <div className="space-y-2">
                                                <Button
                                                    type="button"
                                                    variant="ghost"
                                                    size="sm"
                                                    onClick={() =>
                                                        setCliVisible((prev) => ({
                                                            ...prev,
                                                            [connection.id]: !prev[connection.id],
                                                        }))
                                                    }
                                                >
                                                    <Terminal className="size-3.5" aria-hidden="true" />
                                                    {t('CLI fallback command', 'دستور جایگزین خط فرمان')}
                                                </Button>
                                                {cliVisible[connection.id] && (
                                                    <pre
                                                        dir="ltr"
                                                        className="overflow-x-auto whitespace-pre-wrap break-all rounded-lg bg-muted p-2.5 text-xs"
                                                    >
                                                        {`./target/debug/roxifile-rust telegram:connect ${ownerId} ${connection.id}`}
                                                    </pre>
                                                )}
                                            </div>
                                        )}
                                    </div>
                                )}

                                {editingId === connection.id && connection.state !== 'invalidated' && (
                                    <form
                                        onSubmit={(e) => handleUpdateConnection(e, connection)}
                                        className="space-y-3 rounded-xl border border-border bg-muted/15 p-4"
                                    >
                                        <div className="grid gap-3 sm:grid-cols-2">
                                            <div className="space-y-1">
                                                <Label htmlFor={`tg-edit-label-${connection.id}`}>
                                                    {t('Label', 'نام')}
                                                </Label>
                                                <Input
                                                    id={`tg-edit-label-${connection.id}`}
                                                    value={editLabel}
                                                    onChange={(e) => setEditLabel(e.target.value)}
                                                    maxLength={120}
                                                />
                                            </div>
                                            <div className="space-y-1">
                                                <Label htmlFor={`tg-edit-dest-${connection.id}`}>
                                                    {t('Destination', 'مقصد')}
                                                </Label>
                                                <select
                                                    id={`tg-edit-dest-${connection.id}`}
                                                    value={editDestKind}
                                                    onChange={(e) =>
                                                        setEditDestKind(
                                                            e.target.value as 'saved_messages' | 'channel' | 'group',
                                                        )
                                                    }
                                                    className="h-9 w-full rounded-lg border border-input bg-background px-3 text-sm"
                                                >
                                                    {isPersonal && (
                                                        <option value="saved_messages">
                                                            {t('Saved Messages', 'پیام‌های ذخیره‌شده')}
                                                        </option>
                                                    )}
                                                    <option value="channel">
                                                        {t('Private channel', 'کانال خصوصی')}
                                                    </option>
                                                    <option value="group">{t('Private group', 'گروه خصوصی')}</option>
                                                </select>
                                            </div>
                                            {editDestKind !== 'saved_messages' && (
                                                <>
                                                    <div className="space-y-1">
                                                        <Label htmlFor={`tg-edit-chat-${connection.id}`}>
                                                            {t('Chat ID', 'شناسه چت')}
                                                        </Label>
                                                        <Input
                                                            id={`tg-edit-chat-${connection.id}`}
                                                            dir="ltr"
                                                            value={editChatId}
                                                            onChange={(e) => setEditChatId(e.target.value)}
                                                            required
                                                        />
                                                    </div>
                                                    <div className="space-y-1">
                                                        <Label htmlFor={`tg-edit-title-${connection.id}`}>
                                                            {t('Title', 'عنوان')}
                                                        </Label>
                                                        <Input
                                                            id={`tg-edit-title-${connection.id}`}
                                                            value={editDestTitle}
                                                            onChange={(e) => setEditDestTitle(e.target.value)}
                                                            maxLength={200}
                                                        />
                                                    </div>
                                                    {isAuthorizedPersonal && (
                                                        <div className="space-y-2 sm:col-span-2">
                                                            <div className="flex flex-wrap items-center gap-2">
                                                                <Button
                                                                    type="button"
                                                                    variant="outline"
                                                                    size="sm"
                                                                    disabled={busyKey === `dialogs-${connection.id}`}
                                                                    onClick={() =>
                                                                        void handleLoadChatPicker(connection.id)
                                                                    }
                                                                >
                                                                    <FolderSearch
                                                                        className="size-3.5 text-sky-600 dark:text-sky-300"
                                                                        aria-hidden="true"
                                                                    />
                                                                    {busyKey === `dialogs-${connection.id}`
                                                                        ? t('Loading chats…', 'در حال دریافت چت‌ها…')
                                                                        : t(
                                                                              'Pick from my Telegram chats',
                                                                              'انتخاب از چت‌های تلگرام من',
                                                                          )}
                                                                </Button>
                                                                <Button
                                                                    type="button"
                                                                    variant="ghost"
                                                                    size="sm"
                                                                    onClick={() => openAutoCreate(connection)}
                                                                >
                                                                    <Sparkles
                                                                        className="size-3.5 text-amber-500"
                                                                        aria-hidden="true"
                                                                    />
                                                                    {t(
                                                                        'Or create a new one',
                                                                        'یا ساخت کانال/گروه جدید',
                                                                    )}
                                                                </Button>
                                                            </div>
                                                            {discoveredList && (
                                                                <div className="grid max-h-48 gap-1.5 overflow-y-auto rounded-lg border bg-background p-2 sm:grid-cols-2">
                                                                    {discoveredList.length === 0 ? (
                                                                        <p className="p-2 text-xs text-muted-foreground sm:col-span-2">
                                                                            {t(
                                                                                'No channels or groups found in recent dialogs.',
                                                                                'کانال یا گروهی در گفتگوهای اخیر پیدا نشد.',
                                                                            )}
                                                                        </p>
                                                                    ) : (
                                                                        discoveredList.map((chat) => (
                                                                            <button
                                                                                key={chat.external_chat_id}
                                                                                type="button"
                                                                                onClick={() => {
                                                                                    setEditDestKind(
                                                                                        chat.peer_kind === 'chat'
                                                                                            ? 'group'
                                                                                            : 'channel',
                                                                                    );
                                                                                    setEditChatId(
                                                                                        chat.external_chat_id,
                                                                                    );
                                                                                    setEditDestTitle(chat.title);
                                                                                }}
                                                                                className="flex items-center justify-between gap-2 rounded-lg border border-border/70 px-2.5 py-2 text-start text-xs hover:border-primary/45 hover:bg-accent/40"
                                                                            >
                                                                                <span className="min-w-0 truncate font-medium">
                                                                                    {chat.title}
                                                                                </span>
                                                                                <Badge variant="outline">
                                                                                    {chat.peer_kind === 'chat'
                                                                                        ? t('Group', 'گروه')
                                                                                        : t('Channel', 'کانال')}
                                                                                </Badge>
                                                                            </button>
                                                                        ))
                                                                    )}
                                                                </div>
                                                            )}
                                                        </div>
                                                    )}
                                                </>
                                            )}
                                            <div className="space-y-1">
                                                <Label htmlFor={`tg-edit-quota-${connection.id}`}>
                                                    {t('Quota (MiB)', 'سهمیه (مگابایت)')}
                                                </Label>
                                                <Input
                                                    id={`tg-edit-quota-${connection.id}`}
                                                    dir="ltr"
                                                    type="number"
                                                    min="1"
                                                    value={editQuotaMib}
                                                    onChange={(e) => setEditQuotaMib(e.target.value)}
                                                />
                                            </div>
                                            <div className="space-y-1">
                                                <Label htmlFor={`tg-edit-max-${connection.id}`}>
                                                    {t('Max file size (MiB)', 'حداکثر حجم فایل (مگابایت)')}
                                                </Label>
                                                <Input
                                                    id={`tg-edit-max-${connection.id}`}
                                                    dir="ltr"
                                                    type="number"
                                                    min="1"
                                                    value={editMaxUploadMib}
                                                    onChange={(e) => setEditMaxUploadMib(e.target.value)}
                                                />
                                            </div>
                                        </div>
                                        {!isPersonal && (
                                            <p className="text-xs text-muted-foreground">
                                                {t(
                                                    'Telegram bots cannot create channels or groups automatically; connect a personal account to auto-create destinations.',
                                                    'ربات‌های تلگرام امکان ساخت خودکار کانال یا گروه ندارند؛ برای ساخت خودکار از حساب شخصی استفاده کنید.',
                                                )}
                                            </p>
                                        )}
                                        <div className="flex flex-wrap gap-4">
                                            <label className="flex items-center gap-2 text-sm">
                                                <input
                                                    type="checkbox"
                                                    checked={editDefault}
                                                    onChange={(e) => setEditDefault(e.target.checked)}
                                                />
                                                {t('Default connection', 'اتصال پیش‌فرض')}
                                            </label>
                                            {isAdmin && (
                                                <label className="flex items-center gap-2 text-sm">
                                                    <input
                                                        type="checkbox"
                                                        checked={editShared}
                                                        onChange={(e) => setEditShared(e.target.checked)}
                                                    />
                                                    {t('Shared Roxi storage', 'ذخیره‌ساز اشتراکی Roxi')}
                                                </label>
                                            )}
                                        </div>
                                        <div className="flex flex-wrap gap-2">
                                            <Button
                                                type="submit"
                                                size="sm"
                                                disabled={busyKey === `edit-${connection.id}`}
                                            >
                                                {t('Save changes', 'ذخیره تغییرات')}
                                            </Button>
                                            <Button
                                                type="button"
                                                variant="outline"
                                                size="sm"
                                                onClick={() => setEditingId(null)}
                                            >
                                                {t('Cancel', 'انصراف')}
                                            </Button>
                                        </div>
                                    </form>
                                )}

                                {disconnectId === connection.id && connection.state !== 'invalidated' && (
                                    <form
                                        onSubmit={(e) => handleDisconnect(e, connection.id)}
                                        className="space-y-3 rounded-xl border border-destructive/40 bg-destructive/[0.04] p-3.5"
                                    >
                                        <p className="text-xs text-muted-foreground">
                                            {t(
                                                'Disconnecting signs out this Telegram session and revokes its invites. Existing uploaded files stay intact, and you can reconnect anytime.',
                                                'با قطع اتصال، این نشست تلگرام بسته و دعوت‌های آن لغو می‌شود. فایل‌های قبلی شما حفظ می‌شوند و هر زمان می‌توانید دوباره متصل شوید.',
                                            )}
                                        </p>
                                        <div className="space-y-1">
                                            <Label htmlFor={`tg-disc-pw-${connection.id}`}>
                                                {t('Current password', 'رمز عبور فعلی')}
                                            </Label>
                                            <Input
                                                id={`tg-disc-pw-${connection.id}`}
                                                type="password"
                                                autoComplete="current-password"
                                                value={disconnectPassword}
                                                onChange={(e) => setDisconnectPassword(e.target.value)}
                                                required
                                            />
                                        </div>
                                        <div className="flex flex-wrap gap-2">
                                            <Button
                                                type="submit"
                                                variant="destructive"
                                                size="sm"
                                                disabled={
                                                    !disconnectPassword || busyKey === `disconnect-${connection.id}`
                                                }
                                            >
                                                {t('Confirm disconnect', 'تأیید قطع اتصال')}
                                            </Button>
                                            <Button
                                                type="button"
                                                variant="outline"
                                                size="sm"
                                                onClick={() => {
                                                    setDisconnectPassword('');
                                                    setDisconnectId(null);
                                                }}
                                            >
                                                {t('Cancel', 'انصراف')}
                                            </Button>
                                        </div>
                                    </form>
                                )}

                                <details className="text-xs text-muted-foreground">
                                    <summary className="cursor-pointer font-medium">
                                        {t('Connection details', 'جزئیات اتصال')}
                                    </summary>
                                    {connection.account_id && (
                                        <p className="mt-2 break-all">
                                            {t('Telegram account', 'حساب تلگرام')}: <bdi>{connection.account_id}</bdi>
                                        </p>
                                    )}
                                    {connection.home_dc !== null && (
                                        <p>
                                            {t('Verified home DC', 'دیتاسنتر تأییدشده')}: {connection.home_dc}
                                        </p>
                                    )}
                                    <p>
                                        {t('Destination', 'مقصد')}: {destinationLabel(connection)}
                                    </p>
                                    {connection.destination_chat_id && (
                                        <p dir="ltr" className="font-mono">
                                            {t('Chat ID', 'شناسه چت')}: {connection.destination_chat_id}
                                        </p>
                                    )}
                                    {connection.max_upload_bytes && (
                                        <p>
                                            {t('Max upload size', 'حداکثر حجم هر فایل')}:{' '}
                                            {bytesLabel(connection.max_upload_bytes)}
                                        </p>
                                    )}
                                </details>
                            </li>
                        );
                    })}
                </ul>
            )}

            {showSharingPanel && (
                <div className="space-y-4 rounded-xl border border-border/80 bg-card p-4 text-sm shadow-2xs">
                    <div className="flex items-center gap-2.5">
                        <IconBadge icon={Share2} tone="emerald" size="sm" />
                        <h3 className="font-semibold">
                            {t('Invites & shared storage connections', 'دعوت‌ها و اتصال‌های اشتراکی')}
                        </h3>
                    </div>

                    {verified && authorizedConnections.length > 0 && (
                        <form
                            onSubmit={handleCreateInvite}
                            className="space-y-2 rounded-xl border border-border/70 bg-muted/15 p-3"
                        >
                            <p className="font-medium">
                                {t('Invite another verified user', 'دعوت کاربر تأییدشده دیگر')}
                            </p>
                            <div className="grid gap-2 sm:grid-cols-3">
                                <select
                                    aria-label={t('Source connection', 'اتصال مبدأ')}
                                    value={inviteSessionId || authorizedConnections[0]?.id || ''}
                                    onChange={(e) => setInviteSessionId(e.target.value)}
                                    className="h-9 rounded-lg border border-input bg-background px-2 text-sm"
                                >
                                    {authorizedConnections.map((c) => (
                                        <option key={c.id} value={c.id}>
                                            #{c.id} {c.label || c.kind}
                                        </option>
                                    ))}
                                </select>
                                <Input
                                    type="email"
                                    value={inviteEmail}
                                    onChange={(e) => setInviteEmail(e.target.value)}
                                    placeholder={t('recipient@example.com', 'ایمیل گیرنده')}
                                    required
                                />
                                <Input
                                    dir="ltr"
                                    type="number"
                                    min="1"
                                    value={inviteQuotaMib}
                                    onChange={(e) => setInviteQuotaMib(e.target.value)}
                                    placeholder={t('Quota MiB (optional)', 'سهمیه (مگابایت)')}
                                />
                            </div>
                            <Button type="submit" size="sm" disabled={busyKey === 'invite-create'}>
                                {t('Create invite token', 'ساخت کد دعوت')}
                            </Button>
                            {issuedInviteToken && (
                                <div className="flex flex-wrap items-center justify-between gap-2 rounded-lg bg-muted p-2">
                                    <code dir="ltr" className="break-all text-xs">
                                        {issuedInviteToken}
                                    </code>
                                    <Button
                                        type="button"
                                        variant="outline"
                                        size="sm"
                                        onClick={() => {
                                            void navigator.clipboard.writeText(issuedInviteToken);
                                            setCopiedToken(true);
                                        }}
                                    >
                                        {copiedToken ? <Check className="size-3.5" /> : <Copy className="size-3.5" />}
                                        {copiedToken ? t('Copied', 'کپی شد') : t('Copy', 'کپی')}
                                    </Button>
                                </div>
                            )}
                        </form>
                    )}

                    {verified && (
                        <form onSubmit={handleAcceptInvite} className="flex flex-wrap items-end gap-2">
                            <div className="min-w-48 flex-1 space-y-1">
                                <Label htmlFor="tg-accept-invite">{t('Accept invite code', 'پذیرش کد دعوت')}</Label>
                                <Input
                                    id="tg-accept-invite"
                                    dir="ltr"
                                    value={acceptToken}
                                    onChange={(e) => setAcceptToken(e.target.value)}
                                    placeholder="rxtg_..."
                                    required
                                />
                            </div>
                            <Button type="submit" variant="outline" size="sm" disabled={busyKey === 'invite-accept'}>
                                {t('Accept', 'پذیرش')}
                            </Button>
                        </form>
                    )}

                    {isAdmin && sharedEnabledConnections.length > 0 && (
                        <form
                            onSubmit={handleGrantShared}
                            className="space-y-2 rounded-xl border border-border/70 bg-muted/15 p-3"
                        >
                            <p className="font-medium">
                                {t('Grant shared Roxi connection access', 'اعطای دسترسی اتصال اشتراکی Roxi')}
                            </p>
                            <div className="grid gap-2 sm:grid-cols-3">
                                <select
                                    aria-label={t('Shared connection', 'اتصال اشتراکی')}
                                    value={grantSessionId || sharedEnabledConnections[0]?.id || ''}
                                    onChange={(e) => setGrantSessionId(e.target.value)}
                                    className="h-9 rounded-lg border border-input bg-background px-2 text-sm"
                                >
                                    {sharedEnabledConnections.map((c) => (
                                        <option key={c.id} value={c.id}>
                                            #{c.id} {c.label || c.kind}
                                        </option>
                                    ))}
                                </select>
                                <Input
                                    type="email"
                                    value={grantEmail}
                                    onChange={(e) => setGrantEmail(e.target.value)}
                                    placeholder={t('user@example.com', 'ایمیل کاربر')}
                                    required
                                />
                                <Input
                                    dir="ltr"
                                    type="number"
                                    min="1"
                                    value={grantQuotaMib}
                                    onChange={(e) => setGrantQuotaMib(e.target.value)}
                                    placeholder={t('Quota MiB (optional)', 'سهمیه (مگابایت)')}
                                />
                            </div>
                            <Button type="submit" size="sm" disabled={busyKey === 'grant-create'}>
                                {t('Grant access', 'اعطای دسترسی')}
                            </Button>
                        </form>
                    )}

                    {sharedWithMe.length > 0 && (
                        <div className="space-y-1.5">
                            <p className="font-medium">{t('Shared with me', 'به‌اشتراک‌گذاشته‌شده با من')}</p>
                            <ul className="divide-y rounded-lg border">
                                {sharedWithMe.map((item) => (
                                    <li
                                        key={item.grant_id}
                                        className="flex flex-wrap items-center justify-between gap-2 p-2.5"
                                    >
                                        <span>
                                            #{item.session_id} {item.label || item.kind} ({item.owner_email}) ·{' '}
                                            {item.grant_kind}
                                            {item.quota_bytes ? ` · ${bytesLabel(item.quota_bytes)}` : ''}
                                        </span>
                                        <Button
                                            type="button"
                                            variant="ghost"
                                            size="sm"
                                            onClick={() => void handleRevokeGrant(item.grant_id)}
                                        >
                                            <Trash2 className="size-3.5" />
                                            {t('Leave', 'خروج')}
                                        </Button>
                                    </li>
                                ))}
                            </ul>
                        </div>
                    )}

                    {invites.length > 0 && (
                        <div className="space-y-1.5">
                            <p className="font-medium">{t('Outgoing invites', 'دعوت‌های ارسالی')}</p>
                            <ul className="divide-y rounded-lg border">
                                {invites.map((inv) => (
                                    <li
                                        key={inv.id}
                                        className="flex flex-wrap items-center justify-between gap-2 p-2.5"
                                    >
                                        <span>
                                            {inv.invited_email} · #{inv.session_id} ·{' '}
                                            <Badge variant="secondary">{inv.status}</Badge>
                                        </span>
                                        {inv.status === 'pending' && (
                                            <Button
                                                type="button"
                                                variant="ghost"
                                                size="sm"
                                                disabled={busyKey === `rev-inv-${inv.id}`}
                                                onClick={() => void handleRevokeInvite(inv.id)}
                                            >
                                                {t('Revoke', 'لغو')}
                                            </Button>
                                        )}
                                    </li>
                                ))}
                            </ul>
                        </div>
                    )}

                    {grants.length > 0 && (
                        <div className="space-y-1.5">
                            <p className="font-medium">{t('Active connection grants', 'دسترسی‌های فعال')}</p>
                            <ul className="divide-y rounded-lg border">
                                {grants.map((g) => (
                                    <li key={g.id} className="flex flex-wrap items-center justify-between gap-2 p-2.5">
                                        <span>
                                            {g.grantee_email} · #{g.session_id} · {g.grant_kind}
                                            {g.quota_bytes ? ` · ${bytesLabel(g.quota_bytes)}` : ''}
                                        </span>
                                        <Button
                                            type="button"
                                            variant="ghost"
                                            size="sm"
                                            disabled={busyKey === `rev-grant-${g.id}`}
                                            onClick={() => void handleRevokeGrant(g.id)}
                                        >
                                            {t('Revoke', 'لغو')}
                                        </Button>
                                    </li>
                                ))}
                            </ul>
                        </div>
                    )}
                </div>
            )}
        </div>
    );
}
