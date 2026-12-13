import {
    Check,
    Copy,
    KeyRound,
    Plus,
    QrCode,
    RefreshCw,
    Settings2,
    Share2,
    ShieldAlert,
    Terminal,
    Trash2,
    Users,
} from 'lucide-react';
import { useCallback, useEffect, useState } from 'react';
import { useAccountText } from '@/components/account/AccountFields';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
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
    step: 'phone' | 'code' | 'qr' | 'password';
    challengeId: string | null;
    phone: string;
    code: string;
    password: string;
    qrUrl: string | null;
    hint: string | null;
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

    const [showCreateForm, setShowCreateForm] = useState(false);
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
        if (state === 'authorized') return t('Authorized', 'تأیید شده');
        if (state === 'pending') return t('Pending', 'در انتظار');
        if (state === 'invalid_session') return t('Needs re-auth', 'نیاز به تأیید مجدد');
        if (state === 'invalidated') return t('Disconnected', 'قطع شده');
        return state;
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
            setCreateLabel('');
            setCreateChatId('');
            setCreateDestTitle('');
            setCreateQuotaMib('');
            setCreateMaxUploadMib('');
            setCreateIsDefault(false);
            setStatusMessage(
                t(
                    `Connection #${created.id} created. Complete authorization below.`,
                    `اتصال #${created.id} ایجاد شد. احراز هویت را در زیر تکمیل کنید.`,
                ),
            );
            await loadConnections(true);
        } catch (err) {
            setActionError(errorLabel(err, locale));
        } finally {
            setBusyKey(null);
        }
    }

    function openEdit(conn: TelegramConnectionItem) {
        setDisconnectId(null);
        setDisconnectPassword('');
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
            setStatusMessage(t('Connection settings updated.', 'تنظیمات اتصال ذخیره شد.'));
            await loadConnections(true);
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
            setStatusMessage(t('Telegram connection disconnected.', 'اتصال تلگرام با موفقیت قطع شد.'));
            await loadConnections(true);
        } catch (err) {
            setActionError(errorLabel(err, locale));
        } finally {
            setDisconnectPassword('');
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
                patchWizard(id, { step: 'phone', phone: '', code: '', password: '', challengeId: null, hint: null });
                setStatusMessage(t('Telegram account authorized.', 'حساب تلگرام با موفقیت تأیید شد.'));
                await loadConnections(true);
            } else if (res.status === 'code_required') {
                patchWizard(id, {
                    step: 'code',
                    challengeId: res.challenge_id,
                    code: '',
                    hint: t(
                        'Enter the Telegram verification code sent to your app.',
                        'کد ارسال‌شده در تلگرام را وارد کنید.',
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
                patchWizard(id, { step: 'phone', phone: '', code: '', password: '', challengeId: null, hint: null });
                setStatusMessage(t('Telegram account authorized.', 'حساب تلگرام با موفقیت تأیید شد.'));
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
                        'Invalid code; check the digits and try again.',
                        'کد نامعتبر است؛ دوباره بررسی و ارسال کنید.',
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
                patchWizard(id, { step: 'phone', phone: '', code: '', password: '', challengeId: null, hint: null });
                setStatusMessage(t('Telegram account authorized.', 'حساب تلگرام با موفقیت تأیید شد.'));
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
            const res = await mutate<BrowserAuthStep>(`/account/telegram-connections/${id}/auth/qr`, 'POST', {});
            if (res.status === 'authorized') {
                setStatusMessage(t('Telegram account authorized.', 'حساب تلگرام با موفقیت متصل شد.'));
                await loadConnections(true);
            } else if (res.status === 'qr_required') {
                patchWizard(id, {
                    step: 'qr',
                    challengeId: res.challenge_id,
                    qrUrl: res.qr_login_url ?? null,
                    hint: t(
                        'Open the tg://login link in your Telegram app or copy it, then check scan status.',
                        'لینک tg://login را در اپلیکیشن تلگرام خود باز کنید و سپس وضعیت اسکن را بررسی نمایید.',
                    ),
                });
            } else if (res.status === 'password_required') {
                patchWizard(id, {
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
                    step: 'phone',
                    phone: '',
                    code: '',
                    password: '',
                    qrUrl: null,
                    challengeId: null,
                    hint: null,
                });
                setStatusMessage(t('Telegram account authorized.', 'حساب تلگرام با موفقیت متصل شد.'));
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
            patchWizard(id, {
                step: 'phone',
                phone: '',
                code: '',
                password: '',
                qrUrl: null,
                challengeId: null,
                hint: null,
            });
        } catch {
            patchWizard(id, {
                step: 'phone',
                phone: '',
                code: '',
                password: '',
                qrUrl: null,
                challengeId: null,
                hint: null,
            });
        } finally {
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
                setStatusMessage(t('Telegram bot authorized.', 'ربات تلگرام با موفقیت متصل شد.'));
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
            await mutate(`/account/telegram-connections/invites/${inviteId}`, 'DELETE', {});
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
            await mutate(`/account/telegram-connections/grants/${grantId}`, 'DELETE', {});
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
            await mutate(`/account/telegram-connections/${connectionId}/circuit/reset`, 'POST', {});
            setStatusMessage(t('Connection circuit reset.', 'مدار اتصال بازنشانی شد.'));
            await loadConnections(true);
        } catch (err) {
            setActionError(errorLabel(err, locale));
        } finally {
            setBusyKey(null);
        }
    }

    const authorizedConnections = connections.filter((c) => c.state === 'authorized');
    const sharedEnabledConnections = authorizedConnections.filter((c) => c.shared_enabled);

    return (
        <div className="space-y-4">
            <div className="flex flex-wrap items-center justify-between gap-2">
                <p className="text-sm text-muted-foreground">
                    {t(
                        'Connect personal Telegram accounts or bots, choose target destinations (Saved Messages, channels, or groups), and manage per-connection quotas.',
                        'حساب‌های شخصی یا ربات‌های تلگرام را متصل کنید، مقصد ذخیره‌سازی (پیام‌های ذخیره‌شده، کانال یا گروه) را برگزینید و سهمیهٔ هر اتصال را مدیریت کنید.',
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
                                setShowCreateForm((prev) => !prev);
                            }}
                        >
                            <Plus className="size-3.5" aria-hidden="true" />
                            {t('Add connection', 'افزودن اتصال')}
                        </Button>
                    )}
                    <Button
                        type="button"
                        variant="outline"
                        size="sm"
                        onClick={() => setShowSharingPanel((prev) => !prev)}
                    >
                        <Users className="size-3.5" aria-hidden="true" />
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
                <p className="text-sm text-muted-foreground">
                    {t('Verify your email first.', 'ابتدا ایمیل خود را تأیید کنید.')}
                </p>
            )}

            {statusMessage && (
                <div role="status" className="rounded-md border border-border bg-muted/40 px-3 py-2 text-sm">
                    {statusMessage}
                </div>
            )}
            {actionError && (
                <div
                    role="alert"
                    className="rounded-md border border-destructive/40 bg-destructive/10 px-3 py-2 text-sm text-destructive"
                >
                    {actionError}
                </div>
            )}

            {showCreateForm && verified && (
                <form
                    onSubmit={handleCreateConnection}
                    className="space-y-3 rounded-md border border-border p-3 text-sm"
                >
                    <div className="grid gap-3 sm:grid-cols-2">
                        <div className="space-y-1">
                            <Label htmlFor="tg-create-kind">{t('Connection type', 'نوع اتصال')}</Label>
                            <select
                                id="tg-create-kind"
                                value={createKind}
                                onChange={(e) => {
                                    const nextKind = e.target.value === 'bot' ? 'bot' : 'personal';
                                    setCreateKind(nextKind);
                                    if (nextKind === 'bot' && createDestKind === 'saved_messages') {
                                        setCreateDestKind('channel');
                                    }
                                }}
                                className="h-9 w-full rounded-md border border-input bg-background px-3 text-sm"
                            >
                                <option value="personal">{t('Personal account', 'حساب شخصی')}</option>
                                <option value="bot">{t('Bot connection', 'اتصال ربات')}</option>
                            </select>
                        </div>
                        <div className="space-y-1">
                            <Label htmlFor="tg-create-label">{t('Display label', 'نام نمایشی')}</Label>
                            <Input
                                id="tg-create-label"
                                value={createLabel}
                                onChange={(e) => setCreateLabel(e.target.value)}
                                placeholder={t('e.g. Archive Channel', 'مثلاً آرشیو اصلی')}
                                maxLength={120}
                            />
                        </div>
                        <div className="space-y-1">
                            <Label htmlFor="tg-create-dest-kind">{t('Storage destination', 'مقصد ذخیره‌سازی')}</Label>
                            <select
                                id="tg-create-dest-kind"
                                value={createDestKind}
                                onChange={(e) =>
                                    setCreateDestKind(e.target.value as 'saved_messages' | 'channel' | 'group')
                                }
                                className="h-9 w-full rounded-md border border-input bg-background px-3 text-sm"
                            >
                                {createKind === 'personal' && (
                                    <option value="saved_messages">{t('Saved Messages', 'پیام‌های ذخیره‌شده')}</option>
                                )}
                                <option value="channel">{t('Private channel', 'کانال خصوصی')}</option>
                                <option value="group">{t('Private group', 'گروه خصوصی')}</option>
                            </select>
                        </div>
                        {createDestKind !== 'saved_messages' && (
                            <div className="space-y-1">
                                <Label htmlFor="tg-create-chat-id">{t('Target chat ID', 'شناسه عددی چت')}</Label>
                                <Input
                                    id="tg-create-chat-id"
                                    dir="ltr"
                                    value={createChatId}
                                    onChange={(e) => setCreateChatId(e.target.value)}
                                    placeholder="-1001234567890"
                                    required
                                />
                            </div>
                        )}
                        {createDestKind !== 'saved_messages' && (
                            <div className="space-y-1">
                                <Label htmlFor="tg-create-dest-title">{t('Destination title', 'عنوان مقصد')}</Label>
                                <Input
                                    id="tg-create-dest-title"
                                    value={createDestTitle}
                                    onChange={(e) => setCreateDestTitle(e.target.value)}
                                    maxLength={200}
                                />
                            </div>
                        )}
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
                    <label className="flex items-center gap-2 text-sm">
                        <input
                            type="checkbox"
                            checked={createIsDefault}
                            onChange={(e) => setCreateIsDefault(e.target.checked)}
                        />
                        {t('Set as default storage connection', 'تنظیم به‌عنوان اتصال پیش‌فرض')}
                    </label>
                    <div className="flex flex-wrap gap-2">
                        <Button type="submit" size="sm" disabled={busyKey === 'create'}>
                            {t('Create connection', 'ایجاد اتصال')}
                        </Button>
                        <Button type="button" variant="outline" size="sm" onClick={() => setShowCreateForm(false)}>
                            {t('Cancel', 'انصراف')}
                        </Button>
                    </div>
                </form>
            )}

            {connections.length === 0 ? (
                <p className="text-sm text-muted-foreground">
                    {t('No connections are linked.', 'اتصالی ثبت نشده است.')}
                </p>
            ) : (
                <ul className="divide-y rounded-md border">
                    {connections.map((connection) => {
                        const wizard = wizardFor(connection.id);
                        return (
                            <li key={connection.id} className="min-w-0 space-y-2 p-3 text-sm">
                                <div className="flex flex-wrap items-center justify-between gap-2">
                                    <div className="flex flex-wrap items-center gap-2">
                                        <span className="font-medium">
                                            {connection.kind === 'personal'
                                                ? t('Personal account', 'حساب شخصی')
                                                : t('Bot connection', 'اتصال ربات')}{' '}
                                            {connection.label ? `(${connection.label}) ` : ''}
                                            <bdi>#{connection.id}</bdi>
                                        </span>
                                        <Badge variant="secondary">{connectionStateLabel(connection.state)}</Badge>
                                        {connection.is_default && (
                                            <Badge variant="default">{t('Default', 'پیش‌فرض')}</Badge>
                                        )}
                                        {connection.shared_enabled && (
                                            <Badge variant="outline">{t('Shared', 'اشتراکی')}</Badge>
                                        )}
                                        {connection.in_use && (
                                            <Badge variant="outline">{t('In use', 'در حال استفاده')}</Badge>
                                        )}
                                        {((connection.circuit_state && connection.circuit_state !== 'closed') ||
                                            (connection.cooldown_remaining_ms ?? 0) > 0) && (
                                            <Badge variant="destructive">
                                                {connection.circuit_state === 'open'
                                                    ? t('Circuit open', 'مدار باز')
                                                    : connection.circuit_state === 'half_open'
                                                      ? t('Probing', 'در حال آزمون')
                                                      : t('Cooling down', 'در استراحت')}
                                                {(connection.cooldown_remaining_ms ?? 0) > 0
                                                    ? ` (${Math.ceil((connection.cooldown_remaining_ms ?? 0) / 1000)}s)`
                                                    : ''}
                                            </Badge>
                                        )}
                                        {(connection.flood_remaining_ms ?? 0) > 0 && (
                                            <Badge variant="outline">
                                                {t(
                                                    `FloodWait ${Math.ceil((connection.flood_remaining_ms ?? 0) / 1000)}s`,
                                                    `محدودیت سرعت ${Math.ceil((connection.flood_remaining_ms ?? 0) / 1000)}ث`,
                                                )}
                                            </Badge>
                                        )}
                                        <span className="text-xs text-muted-foreground">
                                            {destinationLabel(connection)}
                                            {connection.quota_bytes
                                                ? ` · ${bytesLabel(connection.used_bytes)} / ${bytesLabel(connection.quota_bytes)}`
                                                : ''}
                                        </span>
                                    </div>
                                    {connection.state !== 'invalidated' && (
                                        <div className="flex flex-wrap gap-1.5">
                                            {((connection.circuit_state && connection.circuit_state !== 'closed') ||
                                                (connection.cooldown_remaining_ms ?? 0) > 0) && (
                                                <Button
                                                    type="button"
                                                    variant="outline"
                                                    size="sm"
                                                    disabled={busyKey === `circuit-reset-${connection.id}`}
                                                    onClick={() => void handleResetCircuit(connection.id)}
                                                >
                                                    <RefreshCw className="size-3.5" aria-hidden="true" />
                                                    {t('Reset Circuit', 'ریست مدار')}
                                                </Button>
                                            )}
                                            <Button
                                                type="button"
                                                variant="outline"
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
                                                    setDisconnectPassword('');
                                                    setDisconnectId((prev) =>
                                                        prev === connection.id ? null : connection.id,
                                                    );
                                                }}
                                            >
                                                <ShieldAlert className="size-3.5" aria-hidden="true" />
                                                {t('Disconnect', 'قطع اتصال')}
                                            </Button>
                                        </div>
                                    )}
                                </div>

                                {connection.state === 'pending' && (
                                    <div className="space-y-3 rounded-md border bg-muted/20 p-3">
                                        {!liveAuthEnabled && (
                                            <p className="text-xs text-muted-foreground">
                                                {t(
                                                    'Live browser MTProto engine (`grammers-client`) is disabled in this build; compile with `--features grammers-client` or use the CLI command below.',
                                                    'موتور زنده MTProto مرورگر در این بیلد فعال نیست؛ با `--features grammers-client` کامپایل کنید یا از دستور خط فرمان زیر استفاده کنید.',
                                                )}
                                            </p>
                                        )}

                                        {connection.kind === 'personal' ? (
                                            <div className="space-y-2">
                                                {wizard.hint && <p className="text-xs font-medium">{wizard.hint}</p>}
                                                {wizard.step === 'phone' && (
                                                    <form
                                                        onSubmit={(e) => handleAuthPhone(e, connection.id)}
                                                        className="flex flex-wrap items-end gap-2"
                                                    >
                                                        <div className="min-w-48 flex-1 space-y-1">
                                                            <Label htmlFor={`tg-phone-${connection.id}`}>
                                                                {t('Phone number (E.164)', 'شماره تلفن (بین‌المللی)')}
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
                                                            {t('Send Telegram code', 'ارسال کد تلگرام')}
                                                        </Button>
                                                        <Button
                                                            type="button"
                                                            variant="outline"
                                                            size="sm"
                                                            disabled={
                                                                !liveAuthEnabled || busyKey === `auth-${connection.id}`
                                                            }
                                                            onClick={() => void handleStartQrAuth(connection.id)}
                                                        >
                                                            <QrCode className="size-3.5" aria-hidden="true" />
                                                            {t('Login with QR', 'ورود با QR')}
                                                        </Button>
                                                    </form>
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
                                                            {t('Verify code', 'تأیید کد')}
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
                                                        className="overflow-x-auto whitespace-pre-wrap break-all rounded bg-muted p-2 text-xs"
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
                                        className="space-y-3 rounded-md border border-border p-3"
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
                                                    className="h-9 w-full rounded-md border border-input bg-background px-3 text-sm"
                                                >
                                                    {connection.kind === 'personal' && (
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
                                        className="space-y-3 rounded-md border border-destructive/40 p-3"
                                    >
                                        <p className="text-xs text-muted-foreground">
                                            {t(
                                                'Disconnecting invalidates this session key and revokes its invites/grants. Existing uploaded catalog files are not deleted.',
                                                'با قطع اتصال، کلید این نشست باطل و دعوت‌ها/دسترسی‌های آن لغو می‌شود. فایل‌های ثبت‌شده قبلی حذف نمی‌شوند.',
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

                                <details className="text-muted-foreground">
                                    <summary className="cursor-pointer">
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
                <div className="space-y-4 rounded-md border border-border p-3 text-sm">
                    <h3 className="flex items-center gap-2 font-medium">
                        <Share2 className="size-4" aria-hidden="true" />
                        {t('Invites & shared storage connections', 'دعوت‌ها و اتصال‌های اشتراکی')}
                    </h3>

                    {verified && authorizedConnections.length > 0 && (
                        <form
                            onSubmit={handleCreateInvite}
                            className="space-y-2 rounded-md border border-border/60 p-3"
                        >
                            <p className="font-medium">
                                {t('Invite another verified user', 'دعوت کاربر تأییدشده دیگر')}
                            </p>
                            <div className="grid gap-2 sm:grid-cols-3">
                                <select
                                    aria-label={t('Source connection', 'اتصال مبدأ')}
                                    value={inviteSessionId || authorizedConnections[0]?.id || ''}
                                    onChange={(e) => setInviteSessionId(e.target.value)}
                                    className="h-9 rounded-md border border-input bg-background px-2 text-sm"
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
                                <div className="flex flex-wrap items-center justify-between gap-2 rounded bg-muted p-2">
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
                        <form onSubmit={handleGrantShared} className="space-y-2 rounded-md border border-border/60 p-3">
                            <p className="font-medium">
                                {t('Grant shared Roxi connection access', 'اعطای دسترسی اتصال اشتراکی Roxi')}
                            </p>
                            <div className="grid gap-2 sm:grid-cols-3">
                                <select
                                    aria-label={t('Shared connection', 'اتصال اشتراکی')}
                                    value={grantSessionId || sharedEnabledConnections[0]?.id || ''}
                                    onChange={(e) => setGrantSessionId(e.target.value)}
                                    className="h-9 rounded-md border border-input bg-background px-2 text-sm"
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
                            <ul className="divide-y rounded border">
                                {sharedWithMe.map((item) => (
                                    <li
                                        key={item.grant_id}
                                        className="flex flex-wrap items-center justify-between gap-2 p-2"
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
                            <ul className="divide-y rounded border">
                                {invites.map((inv) => (
                                    <li key={inv.id} className="flex flex-wrap items-center justify-between gap-2 p-2">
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
                            <ul className="divide-y rounded border">
                                {grants.map((g) => (
                                    <li key={g.id} className="flex flex-wrap items-center justify-between gap-2 p-2">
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
