import { isRecipientDrive } from '@/components/transfers/upload-drive-options';
import { toast } from '@ui-sdk/react/toast';
import {
    Bookmark,
    Bot,
    Check,
    Copy,
    FolderSearch,
    KeyRound,
    Plus,
    QrCode,
    Radio,
    RefreshCw,
    ShieldCheck,
    Smartphone,
    Sparkles,
    Star,
    Terminal,
    Trash2,
    UserRound,
    Users,
} from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { useAccountText } from '@/components/account/AccountFields';
import { ManagedTelegramAccountsPanel } from '@/components/account/ManagedTelegramAccountsPanel';
import { TelegramConnectionCard, type ConnectionView } from '@/components/account/TelegramConnectionCard';
import { TelegramProxyRouteEditor, type TelegramProxyOption } from '@/components/account/TelegramProxyRouteEditor';
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs';
import { Badge } from '@/components/ui/badge';
import { TelegramInlineAuthForm } from '@/components/telegram/TelegramInlineAuthForm';
import { TelegramConnectionDetailsDialog } from '@/components/telegram/TelegramConnectionDetailsDialog';
import {
    TelegramDisconnectGuidance,
    TelegramManagedTierBanner,
    TelegramMtprotoDisclosureCard,
} from '@/components/telegram/TelegramTrustDisclosures';
import { activeTelegramConnection } from '@/components/telegram/telegram-warning-helpers';
import { TELEGRAM_SESSION_DEVICE_NAME, disconnectStatusPresentation } from '@/lib/trust-privacy';
import { TelegramLoginQr, telegramQrToken, type TelegramQrToken } from '@/components/telegram/TelegramLoginQr';
import { Button } from '@/components/ui/button';
import { ChoiceCard, ChoiceCardGroup } from '@/components/ui/choice-card';
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { IconBadge } from '@/components/ui/icon-badge';
import { normalizeTelegramDigits } from '@/lib/telegram-phone';
import { TelegramPhoneInput } from '@/components/telegram/TelegramPhoneInput';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { AppSelect } from '@/components/ui/select';
import { SegmentedControl, SegmentedControlItem } from '@/components/ui/segmented-control';
import { Switch } from '@/components/ui/switch';
import { useNavigationGuard } from '@/layouts/navigation-guard';
import { errorLabel, json, mutate, RequestError } from '@/lib/catalog-ui';
import { storageSize } from '@/lib/storage-usage';
import { useLocale } from '@/lib/ui-preferences';

export interface InitialTelegramConnection {
    id: string;
    kind: string;
    label?: string;
    state: string;
    account_id: string | null;
    account_display_name?: string | null;
    account_username?: string | null;
    masked_phone?: string | null;
    has_verified_phone?: boolean;
    home_dc: number | null;
    first_connected_at?: string | null;
    last_authorized_at?: string | null;
    disconnected_at?: string | null;
    disconnect_reason_code?: string | null;
    disconnect_reason_detail?: string | null;
    in_use: boolean;
    is_default?: boolean;
    destination_kind?: string;
    destination_title?: string | null;
    quota_bytes?: string | null;
    shared_enabled?: boolean;
    proxy_id?: string | null;
    proxy_ids?: string[];
    proxy_failure_limit?: number;
}

export interface TelegramConnectionItem {
    managed?: boolean;
    id: string;
    kind: string;
    label: string;
    state: string;
    account_id: string | null;
    account_display_name?: string | null;
    account_username?: string | null;
    masked_phone?: string | null;
    has_verified_phone?: boolean;
    home_dc: number | null;
    first_connected_at?: string | null;
    last_authorized_at?: string | null;
    disconnected_at?: string | null;
    disconnect_reason_code?: string | null;
    disconnect_reason_detail?: string | null;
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
    proxy_ids: string[];
    proxy_failure_limit: number;
    authentication_required: boolean;
    dc_migration_required: boolean;
    circuit_state?: string;
    circuit_failure_count?: number;
    cooldown_remaining_ms?: number | null;
    cooldown_reason?: string | null;
    flood_remaining_ms?: number | null;
}

export type TelegramRouteStatus = {
    id: string;
    in_use: boolean;
    mode: 'proxy' | 'direct' | 'external' | 'idle' | 'unknown';
    active_proxies: { id: string; name: string }[];
};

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

export interface TelegramDriveItem {
    id: string;
    session_id: string;
    account_kind: string;
    account_label: string;
    account_state: string;
    label: string;
    destination_kind: string;
    destination_chat_id: string | null;
    destination_title: string | null;
    quota_bytes: string | null;
    used_bytes: string;
    max_upload_bytes: string | null;
    is_default: boolean;
    created_at: string;
}

export interface UserLimitsSummary {
    limits: {
        plan_id: string | null;
        plan_slug: string;
        plan_name: string;
        max_telegram_connections: number;
        max_drives_per_connection: number;
        max_channel_drives: number;
        max_bot_connections: number;
        max_concurrent_uploads: number;
        has_overrides: boolean;
    };
    usage: {
        active_telegram_connections: number;
        active_bot_connections: number;
        total_channel_drives: number;
        active_concurrent_uploads: number;
    };
}

interface TelegramConnectionsPayload {
    live_auth_enabled: boolean;
    direct_login_allowed?: boolean;
    telegram_session_name?: string;
    is_admin: boolean;
    connections: TelegramConnectionItem[];
    drives?: TelegramDriveItem[];
    shared_with_me: SharedTelegramConnectionItem[];
    invites: TelegramConnectionInviteItem[];
    grants: TelegramConnectionGrantItem[];
    limits?: UserLimitsSummary;
}

interface DisconnectConnectionResponse {
    disconnected: boolean;
    remote_sign_out_status: 'confirmed' | 'unconfirmed' | 'not_applicable';
    disconnect_reason_code: string;
    disconnect_reason_detail: string;
    local_snapshot_cleared: boolean;
    telegram_session_name: string;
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
    qrToken: TelegramQrToken | null;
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
        has_verified_phone: row.has_verified_phone,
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
        proxy_id: row.proxy_id ?? null,
        proxy_ids: row.proxy_ids ?? (row.proxy_id ? [row.proxy_id] : []),
        proxy_failure_limit: row.proxy_failure_limit ?? 3,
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

function useConnectionRoutes(enabled: boolean, connections: TelegramConnectionItem[]) {
    const [routes, setRoutes] = useState<Record<string, TelegramRouteStatus>>({});
    useEffect(() => {
        if (!enabled || connections.length === 0) return;
        let timer: number | undefined;
        let request: AbortController | undefined;
        let previous: string | undefined;
        function cancel() {
            request?.abort();
            request = undefined;
            window.clearTimeout(timer);
        }
        async function refresh() {
            cancel();
            if (document.visibilityState !== 'visible') {
                previous = undefined;
                setRoutes({});
                return;
            }
            const controller = new AbortController();
            request = controller;
            const timeout = window.setTimeout(() => controller.abort(), 4500);
            try {
                const { data } = await json<{ data: TelegramRouteStatus[] }>('/account/telegram-connections/routes', {
                    signal: controller.signal,
                });
                if (request !== controller) return;
                const snapshot = JSON.stringify(data);
                if (snapshot !== previous) setRoutes(Object.fromEntries(data.map((item) => [item.id, item])));
                previous = snapshot;
            } catch {
                if (request === controller) {
                    previous = undefined;
                    setRoutes({});
                }
            } finally {
                window.clearTimeout(timeout);
                if (request === controller) timer = window.setTimeout(refresh, 5000);
            }
        }
        function resume() {
            void refresh();
        }
        resume();
        document.addEventListener('visibilitychange', resume);
        return () => {
            cancel();
            document.removeEventListener('visibilitychange', resume);
            setRoutes({});
        };
    }, [enabled, connections]);
    return routes;
}

function LoginRecovery({ until }: { until: number }) {
    const t = useAccountText();
    const [now, setNow] = useState(Date.now);
    useEffect(() => {
        const timer = window.setInterval(() => setNow(Date.now()), 1000);
        return () => window.clearInterval(timer);
    }, []);
    const seconds = Math.max(1, Math.ceil((until - now) / 1000));
    return (
        <div data-login-recovery className="space-y-1.5 rounded-lg border bg-muted/30 p-3 text-sm">
            <p role="status">
                {t(
                    'Sign-in was interrupted. Your account settings are saved.',
                    'ورود قطع شد. تنظیمات حسابتان محفوظ است.',
                )}
            </p>
            <p className="text-xs text-muted-foreground" role="timer">
                {t(
                    `Try again here in ${seconds}s. No code will be sent automatically.`,
                    `${seconds} ثانیه دیگر همین‌جا دوباره تلاش کنید. کدی خودکار ارسال نمی‌شود.`,
                )}
            </p>
        </div>
    );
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
    const [recovery, setRecovery] = useState<{ id: string; until: number } | null>(null);
    useEffect(() => {
        if (!recovery) return;
        const timer = window.setTimeout(() => setRecovery(null), Math.max(0, recovery.until - Date.now()));
        return () => window.clearTimeout(timer);
    }, [recovery]);
    const [proxyOptions, setProxyOptions] = useState<TelegramProxyOption[]>([]);
    const [proxyStatus, setProxyStatus] = useState<'loading' | 'ready' | 'failed'>('loading');
    const [proxyRefresh, setProxyRefresh] = useState(0);
    const [drives, setDrives] = useState<TelegramDriveItem[]>([]);
    const [sharedWithMe, setSharedWithMe] = useState<SharedTelegramConnectionItem[]>([]);
    const [invites, setInvites] = useState<TelegramConnectionInviteItem[]>([]);
    const [grants, setGrants] = useState<TelegramConnectionGrantItem[]>([]);
    const [liveAuthEnabled, setLiveAuthEnabled] = useState(false);
    const [directLoginAllowed, setDirectLoginAllowed] = useState<boolean>();
    const [isAdmin, setIsAdmin] = useState(false);
    const [limitsSummary, setLimitsSummary] = useState<UserLimitsSummary | null>(null);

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
    const [createProxyIds, setCreateProxyIds] = useState<string[]>([]);
    const [createProxyFailureLimit, setCreateProxyFailureLimit] = useState(3);
    const [createDestKind, setCreateDestKind] = useState<'channel' | 'group'>('channel');
    const [createChatId, setCreateChatId] = useState('');
    const [createdConnId, setCreatedConnId] = useState<string | null>(null);
    const [createdKind, setCreatedKind] = useState<'personal' | 'bot'>('personal');

    const [tab, setTab] = useState('accounts');

    const routeStatus = useConnectionRoutes(tab === 'accounts', connections);
    const [changingId, setChangingId] = useState<string | null>(null);
    const [inlineBusy, setInlineBusy] = useState(false);
    const [panel, setPanel] = useState<{ id: string; view: ConnectionView } | null>(null);
    const selected = connections.find((c) => c.id === panel?.id);
    const handledLink = useRef<string | null>(null);
    const [driveMode, setDriveMode] = useState<'auto' | 'pick' | 'saved'>('auto');
    const [driveAutoKind, setDriveAutoKind] = useState<'channel' | 'group'>('channel');
    const [driveAutoTitle, setDriveAutoTitle] = useState('');
    const [driveAutoAbout, setDriveAutoAbout] = useState('');
    const [driveDialogQuery, setDriveDialogQuery] = useState('');
    const [driveManualKind, setDriveManualKind] = useState<'channel' | 'group'>('channel');
    const [driveManualChatId, setDriveManualChatId] = useState('');
    const [driveManualLabel, setDriveManualLabel] = useState('');
    const [driveManualQuotaMib, setDriveManualQuotaMib] = useState('');
    const [driveManualMaxUpMib, setDriveManualMaxUpMib] = useState('');
    const [driveMakeDefault, setDriveMakeDefault] = useState(true);

    const [wizards, setWizards] = useState<Record<string, PhoneAuthWizardState>>({});
    const [botTokens, setBotTokens] = useState<Record<string, string>>({});
    const [cliVisible, setCliVisible] = useState<Record<string, boolean>>({});

    const [editLabel, setEditLabel] = useState('');
    const [editDestKind, setEditDestKind] = useState<'saved_messages' | 'channel' | 'group'>('saved_messages');
    const [editChatId, setEditChatId] = useState('');
    const [editDestTitle, setEditDestTitle] = useState('');
    const [editQuotaMib, setEditQuotaMib] = useState('');
    const [editMaxUploadMib, setEditMaxUploadMib] = useState('');
    const [editDefault, setEditDefault] = useState(false);
    const [editProxyIds, setEditProxyIds] = useState<string[]>([]);
    const [editProxyFailureLimit, setEditProxyFailureLimit] = useState(3);
    const [editShared, setEditShared] = useState(false);
    const [dialogsByConn, setDialogsByConn] = useState<Record<string, DiscoveredDialogOption[]>>({});

    const [disconnectPassword, setDisconnectPassword] = useState('');
    const [telegramSessionName, setTelegramSessionName] = useState<string>(TELEGRAM_SESSION_DEVICE_NAME);
    const [lastDisconnectNotice, setLastDisconnectNotice] = useState<{
        connectionId: string;
        reasonCode: string;
        sessionName: string;
    } | null>(null);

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

    useEffect(() => {
        let active = true;
        setProxyStatus('loading');
        void json<{ data: TelegramProxyOption[] }>('/account/proxies')
            .then((result) => {
                if (!active) return;
                setProxyOptions(result.data);
                setProxyStatus('ready');
            })
            .catch(() => {
                if (active) setProxyStatus('failed');
            });
        return () => {
            active = false;
        };
    }, [proxyRefresh]);

    const loadConnections = useCallback(async () => {
        try {
            const data = await json<TelegramConnectionsPayload>('/account/telegram-connections');
            setConnections(data.connections);
            setDrives(data.drives ?? []);
            setSharedWithMe(data.shared_with_me);
            setInvites(data.invites);
            setGrants(data.grants);
            setLiveAuthEnabled(data.live_auth_enabled);
            setDirectLoginAllowed(data.direct_login_allowed);
            if (data.telegram_session_name) setTelegramSessionName(data.telegram_session_name);
            setLimitsSummary(data.limits ?? null);

            if (!data.is_admin) setTab((active) => (active === 'managed' ? 'accounts' : active));
            setActionError(null);
            setIsAdmin(data.is_admin);
            return data.connections;
        } catch (err) {
            setActionError(errorLabel(err, locale));
        }
    }, [locale]);

    useEffect(() => {
        let current = true;
        async function openLinkedConnection() {
            const id = /^#telegram-connection-(\d+)$/.exec(window.location.hash)?.[1];
            const items = await loadConnections();
            if (!current || !id || !items || handledLink.current === id) return;
            const target = items.find((item) => item.id === id);
            if (!target || new URLSearchParams(window.location.search).get('action') === 'connect') return;
            handledLink.current = id;
            setTab('accounts');
            if (target.state === 'pending') setPanel({ id, view: 'sign-in' });
            else requestAnimationFrame(() => document.getElementById(`telegram-connection-${target.id}`)?.focus());
        }
        function onHashChange() {
            handledLink.current = null;
            if (window.location.hash.startsWith('#telegram-connection-')) void openLinkedConnection();
        }
        void openLinkedConnection();
        window.addEventListener('hashchange', onHashChange);
        return () => {
            current = false;
            window.removeEventListener('hashchange', onHashChange);
        };
    }, [loadConnections]);

    function destinationLabel(
        conn: Pick<TelegramConnectionItem, 'destination_kind' | 'destination_title' | 'destination_chat_id'>,
    ): string {
        if (conn.destination_kind === 'saved_messages') {
            return t('Saved Messages', 'پیام‌های ذخیره‌شده');
        }
        if (isRecipientDrive(conn.destination_kind ?? '')) {
            const type =
                conn.destination_kind === 'bot_chat' ? t('Bot chat', 'چت با ربات') : t('Private chat', 'چت خصوصی');
            return [type, conn.destination_chat_id, t('Manual uploads only', 'فقط آپلود دستی')].join(' · ');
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
                qrToken: null,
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
                    qrToken: null,
                    hint: null,
                }),
                ...patch,
            },
        }));
    }

    function notifyConnectionsChanged() {
        window.dispatchEvent(new Event('roxifile:telegram-connections-changed'));
    }

    function resetAddDriveDefaults(isPersonal: boolean) {
        setDriveMode(isPersonal ? 'auto' : 'pick');
        setDriveAutoKind('channel');
        setDriveAutoTitle(locale === 'fa' ? 'فضای ذخیره‌سازی روکسی‌فایل' : 'RoxiFile Storage');
        setDriveAutoAbout(locale === 'fa' ? 'آرشیو خصوصی فایل‌های روکسی‌فایل' : 'Private RoxiFile cloud archive');
        setDriveDialogQuery('');
        setDriveManualKind('channel');
        setDriveManualChatId('');
        setDriveManualLabel('');
        setDriveManualQuotaMib('');
        setDriveManualMaxUpMib('');
        setDriveMakeDefault(true);
    }

    function clearCredentials(id: string, cancelPending = false) {
        const challenge = wizards[id]?.challengeId;
        if (cancelPending && challenge) {
            void mutate(`/account/telegram-connections/${id}/auth/cancel`, 'POST', { challenge_id: challenge }).catch(
                () => {},
            );
        }
        setBotTokens((prev) => ({ ...prev, [id]: '' }));
        setCliVisible((prev) => ({ ...prev, [id]: false }));
        setWizards((prev) => {
            if (!prev[id]) return prev;
            const next = { ...prev };
            delete next[id];
            return next;
        });
    }

    function dismissPanel() {
        if (busyKey || inlineBusy) return;
        setChangingId(null);
        if (panel?.view === 'sign-in') clearCredentials(panel.id, true);
        setDisconnectPassword('');
        setPanel(null);
        setActionError(null);
        if (panel)
            requestAnimationFrame(() =>
                document.getElementById(`telegram-connection-${panel.id}`)?.focus({ preventScroll: true }),
            );
    }

    function openCreateForm() {
        setCreateKind('personal');
        setCreateDestKind('channel');
        setCreateLabel('');
        setCreateProxyIds([]);
        setCreateProxyFailureLimit(3);
        setCreateChatId('');
        setCreatedConnId(null);
        setCreateStep(1);
        setActionError(null);
        setStatusMessage(null);
        setShowCreateForm(true);
    }

    function closeCreateForm() {
        if (busyKey) return;
        if (createdConnId) clearCredentials(createdConnId, true);
        setShowCreateForm(false);
        setCreatedConnId(null);
        setCreateStep(1);
        setActionError(null);
    }

    function openPanel(conn: TelegramConnectionItem, view: ConnectionView) {
        if (busyKey) return;
        setActionError(null);
        setStatusMessage(null);
        if (view === 'add-drive') resetAddDriveDefaults(conn.kind === 'personal');
        if (view === 'edit') {
            prepareEdit(conn);
            setEditProxyIds(conn.proxy_ids ?? (conn.proxy_id ? [conn.proxy_id] : []));
            setEditProxyFailureLimit(conn.proxy_failure_limit ?? 3);
        }
        setPanel({ id: conn.id, view });
    }

    function advanceModalAfterAuth(connId: string) {
        if (showCreateForm && createdConnId === connId) {
            resetAddDriveDefaults(createdKind === 'personal');
            setCreateStep(3);
        } else {
            setPanel(null);
        }
        clearCredentials(connId);
    }

    async function handleCreateConnection(event: React.FormEvent) {
        event.preventDefault();
        setActionError(null);
        setStatusMessage(null);
        setBusyKey('create');
        try {
            const payload =
                createKind === 'personal'
                    ? {
                          kind: 'personal',
                          label: createLabel.trim(),
                          destination_kind: 'saved_messages',
                          destination_chat_id: null,
                          destination_title: null,
                          is_default: connections.length === 0,
                          proxy_ids: createProxyIds,
                          proxy_failure_limit: createProxyFailureLimit,
                      }
                    : {
                          kind: 'bot',
                          label: createLabel.trim(),
                          destination_kind: createDestKind,
                          destination_chat_id: createChatId.trim(),
                          destination_title: null,
                          is_default: connections.length === 0,
                          proxy_ids: createProxyIds,
                          proxy_failure_limit: createProxyFailureLimit,
                      };
            const created = await mutate<TelegramConnectionItem>('/account/telegram-connections', 'POST', payload);
            setCreatedConnId(created.id);
            setCreatedKind(createKind);
            setCreateStep(2);
            setCreateLabel('');
            setCreateChatId('');
            const msg = t(
                `Account #${created.id} created. Sign in below to connect it.`,
                `اکانت #${created.id} ثبت شد. اکنون ورود به تلگرام را کامل کنید.`,
            );
            setStatusMessage(msg);
            toast.success(msg);
            await loadConnections();
            notifyConnectionsChanged();
        } catch (err) {
            const msg = errorLabel(err, locale);
            setActionError(msg);
            toast.error(msg);
        } finally {
            setBusyKey(null);
        }
    }

    async function handleCreateDrive(
        sessionId: string,
        opts: {
            label: string;
            destination_kind: 'saved_messages' | 'channel' | 'group';
            destination_chat_id?: string | null;
            destination_title?: string | null;
            quota_bytes?: string | null;
            max_upload_bytes?: string | null;
            is_default?: boolean;
        },
    ) {
        setActionError(null);
        setStatusMessage(null);
        setBusyKey(`drive-create-${sessionId}`);
        try {
            const created = await mutate<TelegramDriveItem>(
                `/account/telegram-connections/${sessionId}/drives`,
                'POST',
                {
                    label: opts.label.trim(),
                    destination_kind: opts.destination_kind,
                    destination_chat_id:
                        opts.destination_kind === 'saved_messages' ? null : (opts.destination_chat_id ?? null),
                    destination_title: opts.destination_title ?? null,
                    quota_bytes: opts.quota_bytes ?? null,
                    max_upload_bytes: opts.max_upload_bytes ?? null,
                    is_default: opts.is_default ?? true,
                },
            );
            setPanel(null);
            if (showCreateForm && createdConnId === sessionId) {
                setShowCreateForm(false);
                setCreatedConnId(null);
                setCreateStep(1);
            }
            const msg = t(`Telegram Drive "${created.label}" added.`, `درایو تلگرام «${created.label}» اضافه شد.`);
            setStatusMessage(msg);
            toast.success(msg);
            await loadConnections();
            notifyConnectionsChanged();
        } catch (err) {
            const msg = errorLabel(err, locale);
            setActionError(msg);
            toast.error(msg);
        } finally {
            setBusyKey(null);
        }
    }

    async function handleAutoCreateDrive(sessionId: string) {
        if (!driveAutoTitle.trim()) return;
        setActionError(null);
        setStatusMessage(null);
        setBusyKey(`drive-autocreate-${sessionId}`);
        try {
            const res = await mutate<CreateDestinationResponse>(
                `/account/telegram-connections/${sessionId}/destinations/create`,
                'POST',
                {
                    destination_kind: driveAutoKind,
                    title: driveAutoTitle.trim(),
                    about: driveAutoAbout.trim(),
                    bind_as_destination: driveMakeDefault,
                },
            );
            setPanel(null);
            if (showCreateForm && createdConnId === sessionId) {
                setShowCreateForm(false);
                setCreatedConnId(null);
                setCreateStep(1);
            }
            const kindLabel =
                res.destination.destination_kind === 'channel' ? t('channel', 'کانال') : t('group', 'گروه');
            const msg = t(
                `Created private ${kindLabel} "${res.destination.title}" and added it as a Telegram Drive.`,
                `${kindLabel} خصوصی «${res.destination.title}» ساخته شد و به‌عنوان درایو تلگرام اضافه گردید.`,
            );
            setStatusMessage(msg);
            toast.success(msg);
            await loadConnections();
            notifyConnectionsChanged();
        } catch (err) {
            const msg = errorLabel(err, locale);
            setActionError(msg);
            toast.error(msg);
        } finally {
            setBusyKey(null);
        }
    }

    async function handleSetDefaultDrive(driveId: string) {
        setActionError(null);
        setBusyKey(`drive-default-${driveId}`);
        try {
            await mutate(`/account/telegram-drives/${driveId}`, 'PATCH', { is_default: true });
            const msg = t('Default Telegram Drive updated.', 'درایو پیش‌فرض تلگرام تغییر کرد.');
            setStatusMessage(msg);
            toast.success(msg);
            await loadConnections();
            notifyConnectionsChanged();
        } catch (err) {
            const msg = errorLabel(err, locale);
            setActionError(msg);
            toast.error(msg);
        } finally {
            setBusyKey(null);
        }
    }

    async function handleDeleteDrive(driveId: string) {
        setActionError(null);
        setBusyKey(`drive-delete-${driveId}`);
        try {
            await mutate(`/account/telegram-drives/${driveId}`, 'DELETE');
            const msg = t('Telegram Drive removed.', 'درایو تلگرام حذف شد.');
            setStatusMessage(msg);
            toast.success(msg);
            await loadConnections();
            notifyConnectionsChanged();
        } catch (err) {
            const msg = errorLabel(err, locale);
            setActionError(msg);
            toast.error(msg);
        } finally {
            setBusyKey(null);
        }
    }

    function prepareEdit(conn: TelegramConnectionItem) {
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

    async function handleLoadChatPicker(connId: string, queryText?: string) {
        setActionError(null);
        setBusyKey(`dialogs-${connId}`);
        try {
            const params = new URLSearchParams({ limit: '200' });
            const trimmed = queryText?.trim();
            if (trimmed) {
                params.set('q', trimmed);
            }
            const page = await json<{ data: DiscoveredDialogOption[] }>(
                `/account/telegram-connections/${connId}/dialogs?${params.toString()}`,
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
        const originalProxyIds = conn.proxy_ids ?? (conn.proxy_id ? [conn.proxy_id] : []);
        const routeChanged =
            editProxyFailureLimit !== (conn.proxy_failure_limit ?? 3) ||
            editProxyIds.length !== originalProxyIds.length ||
            editProxyIds.some((id, index) => id !== originalProxyIds[index]);
        if (
            editProxyFailureLimit < 1 ||
            editProxyFailureLimit > 10 ||
            editProxyIds.length > 10 ||
            new Set(editProxyIds).size !== editProxyIds.length ||
            (routeChanged && editProxyIds.some((id) => !proxyOptions.some((proxy) => proxy.id === id && proxy.enabled)))
        ) {
            setActionError(
                t(
                    'Remove disabled or missing proxies, or enable them first, before saving route changes.',
                    'برای ذخیرهٔ تغییر مسیر، پروکسی غیرفعال یا حذف‌شده را بردارید یا ابتدا آن را فعال کنید.',
                ),
            );
            return;
        }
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
                ...(routeChanged ? { proxy_ids: editProxyIds, proxy_failure_limit: editProxyFailureLimit } : {}),
                ...(isAdmin ? { shared_enabled: editShared } : {}),
            });
            setPanel(null);
            setStatusMessage(t('Connection settings saved.', 'تنظیمات اتصال ذخیره شد.'));
            await loadConnections();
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
            const result = await mutate<DisconnectConnectionResponse>(
                `/account/telegram-connections/${id}/disconnect`,
                'POST',
                {
                    password: disconnectPassword,
                },
            );

            setPanel(null);
            const reasonCode = result?.disconnect_reason_code ?? 'user_disconnected';
            const sessionName = result?.telegram_session_name ?? telegramSessionName;
            setLastDisconnectNotice({ connectionId: id, reasonCode, sessionName });
            const info = disconnectStatusPresentation(reasonCode, locale, sessionName);
            const msg =
                result?.remote_sign_out_status === 'unconfirmed'
                    ? t(
                          'Disconnected locally. Remote Telegram sign-out could not be confirmed — end the session in Telegram → Devices.',
                          'اتصال به‌صورت محلی قطع شد. خروج از سمت تلگرام تأیید نشد — نشست را در Telegram → Devices پایان دهید.',
                      )
                    : result?.remote_sign_out_status === 'confirmed'
                      ? t(
                            'Remotely signed out in Telegram and local encrypted session cleared.',
                            'خروج در تلگرام تأیید و نسخهٔ رمزنگاری‌شدهٔ محلی پاک شد.',
                        )
                      : t('Telegram connection disconnected.', 'اتصال تلگرام با موفقیت قطع شد.');
            setStatusMessage(msg);
            if (info.tone === 'warning') {
                toast.warning(msg);
            } else {
                toast.success(msg);
            }
            await loadConnections();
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
                qrToken: null,
                hint: null,
            });

            const items = await loadConnections();
            if (items?.some((conn) => conn.id === id && conn.state === 'pending')) setPanel({ id, view: 'sign-in' });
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

            setPanel(null);
            const msg = t('Disconnected Telegram connection removed.', 'اتصال قطع‌شده از لیست حذف شد.');
            setStatusMessage(msg);
            toast.success(msg);
            await loadConnections();
            notifyConnectionsChanged();
        } catch (err) {
            const msg = errorLabel(err, locale);
            setActionError(msg);
            toast.error(msg);
        } finally {
            setBusyKey(null);
        }
    }

    function handleAuthError(id: string, err: unknown, resetOnExpired: boolean) {
        const expired = resetOnExpired && err instanceof RequestError && err.status === 410;
        const interrupted =
            err instanceof RequestError &&
            (err.status === 409 || err.status === 410) &&
            err.headers?.get('X-Roxi-Telegram-Login') === 'interrupted';
        if (expired || interrupted) {
            setActionError(null);
            const seconds = interrupted ? Number(err.headers?.get('Retry-After')) : 0;
            if (Number.isInteger(seconds) && seconds > 0 && seconds <= 90) {
                setRecovery({ id, until: Date.now() + seconds * 1000 });
            }
            setBotTokens((prev) => ({ ...prev, [id]: '' }));
            patchWizard(id, {
                step: 'phone',
                challengeId: null,
                qrToken: null,
                code: '',
                password: '',
                hint: t(
                    'The previous sign-in ended. Start again here with a new code or link. Your account settings are saved.',
                    'ورود قبلی به پایان رسید. تنظیمات حساب محفوظ است. با کد یا لینک تازه از همین‌جا ادامه دهید.',
                ),
            });
            return;
        }
        const msg = errorLabel(err, locale);
        setActionError(msg);
        toast.error(msg);
    }

    async function handleAuthPhone(event: React.FormEvent, id: string) {
        event.preventDefault();
        const w = wizardFor(id);
        if (!w.phone || busyKey || !liveAuthEnabled) return;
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
                await loadConnections();
                notifyConnectionsChanged();
                advanceModalAfterAuth(id);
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
            handleAuthError(id, err, false);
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
                await loadConnections();
                notifyConnectionsChanged();
                advanceModalAfterAuth(id);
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
            handleAuthError(id, err, true);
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
                await loadConnections();
                notifyConnectionsChanged();
                advanceModalAfterAuth(id);
            } else if (res.status === 'invalid_password') {
                patchWizard(id, {
                    password: '',
                    hint: t('Incorrect two-step password. Try again.', 'رمز دو مرحله‌ای نادرست است. دوباره تلاش کنید.'),
                });
            }
        } catch (err) {
            handleAuthError(id, err, true);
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
                await loadConnections();
                notifyConnectionsChanged();
                advanceModalAfterAuth(id);
            } else if (res.status === 'qr_required') {
                patchWizard(id, {
                    method: 'qr',
                    step: 'qr',
                    challengeId: res.challenge_id,
                    qrToken: telegramQrToken(res),
                    hint: null,
                });
            } else if (res.status === 'password_required') {
                patchWizard(id, {
                    method: 'qr',
                    step: 'password',
                    challengeId: res.challenge_id,
                    qrToken: null,
                    hint: t(
                        'Two-step verification is enabled. Enter your password.',
                        'تایید دو مرحله‌ای فعال است. رمز خود را وارد کنید.',
                    ),
                });
            }
        } catch (err) {
            handleAuthError(id, err, false);
        } finally {
            setBusyKey(null);
        }
    }

    async function handlePollQrAuth(id: string) {
        const w = wizardFor(id);
        if (!w.challengeId || busyKey) return;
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
                    qrToken: null,
                    challengeId: null,
                    hint: null,
                });
                setStatusMessage(t('Telegram account connected!', 'حساب تلگرام با موفقیت متصل شد!'));
                await loadConnections();
                notifyConnectionsChanged();
                advanceModalAfterAuth(id);
            } else if (res.status === 'password_required') {
                patchWizard(id, {
                    step: 'password',
                    challengeId: res.challenge_id,
                    qrToken: null,
                    hint: t(
                        'Two-step verification is required. Enter your Telegram password.',
                        'تایید دو مرحله‌ای لازم است. رمز تلگرام خود را وارد کنید.',
                    ),
                });
            } else if (res.status === 'qr_required') {
                patchWizard(id, {
                    step: 'qr',
                    challengeId: res.challenge_id,
                    qrToken: telegramQrToken(res),
                });
            }
        } catch (err) {
            handleAuthError(id, err, true);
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
                qrToken: null,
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
                await loadConnections();
                notifyConnectionsChanged();
                advanceModalAfterAuth(id);
            }
        } catch (err) {
            handleAuthError(id, err, false);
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
            await loadConnections();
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
            await loadConnections();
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
            await loadConnections();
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
            await loadConnections();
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
            await loadConnections();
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
            await loadConnections();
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

    function renderSignInControls(connId: string, isPersonalAccount: boolean, prefix: string) {
        const w = wizardFor(connId);
        if (recovery?.id === connId) return <LoginRecovery until={recovery.until} />;
        return (
            <div className="space-y-3">
                {!liveAuthEnabled && (
                    <p className="text-xs text-muted-foreground">
                        {t(
                            'Live browser MTProto engine (`grammers-client`) is disabled in this build; compile with `--features grammers-client` or use the CLI command.',
                            'موتور زنده MTProto مرورگر در این بیلد فعال نیست؛ با `--features grammers-client` کامپایل کنید یا از دستور خط فرمان استفاده کنید.',
                        )}
                    </p>
                )}

                {isPersonalAccount ? (
                    <div className="space-y-3">
                        <TelegramMtprotoDisclosureCard locale={locale} />
                        {w.step === 'phone' && (
                            <ChoiceCardGroup label={t('Sign-in method', 'روش ورود')} columns={2}>
                                <ChoiceCard
                                    selected={w.method === 'phone'}
                                    onSelect={() => patchWizard(connId, { method: 'phone' })}
                                    title={t('Phone number & code', 'شماره تلفن و کد تایید')}
                                    description={t(
                                        'Receive a login code directly in your Telegram app.',
                                        'دریافت کد ورود در پیام‌های تلگرام.',
                                    )}
                                    icon={Smartphone}
                                    tone="sky"
                                />
                                <ChoiceCard
                                    selected={w.method === 'qr'}
                                    onSelect={() => patchWizard(connId, { method: 'qr' })}
                                    title={t('Telegram login link', 'لینک ورود سریع تلگرام')}
                                    badge={t('Preferred', 'پیشنهادی')}
                                    description={t(
                                        'Sign in by opening a quick tg://login link.',
                                        'ورود با باز کردن لینک سریع در تلگرام.',
                                    )}
                                    icon={QrCode}
                                    tone="violet"
                                />
                            </ChoiceCardGroup>
                        )}

                        {w.hint && (
                            <p className="rounded-lg bg-background/80 px-3 py-2 text-xs font-medium text-foreground">
                                {w.hint}
                            </p>
                        )}

                        {w.step === 'phone' && w.method === 'phone' && (
                            <form
                                onSubmit={(e) => handleAuthPhone(e, connId)}
                                className="flex flex-wrap items-end gap-2"
                            >
                                <div className="min-w-48 flex-1 space-y-1">
                                    <Label htmlFor={`tg-${prefix}-phone-${connId}`}>
                                        {t('Phone number', 'شماره تلفن')}
                                    </Label>
                                    <TelegramPhoneInput
                                        id={`tg-${prefix}-phone-${connId}`}
                                        value={w.phone}
                                        onChange={(phone) => patchWizard(connId, { phone })}
                                        disabled={busyKey === `auth-${connId}`}
                                    />
                                </div>
                                <Button
                                    type="submit"
                                    size="sm"
                                    disabled={!liveAuthEnabled || !w.phone || busyKey === `auth-${connId}`}
                                >
                                    <KeyRound className="size-3.5" aria-hidden="true" />
                                    {busyKey === `auth-${connId}`
                                        ? t('Sending…', 'در حال ارسال…')
                                        : t('Send Telegram code', 'ارسال کد تلگرام')}
                                </Button>
                            </form>
                        )}

                        {w.step === 'phone' && w.method === 'qr' && (
                            <div className="flex flex-wrap items-center gap-2">
                                <Button
                                    type="button"
                                    size="sm"
                                    disabled={!liveAuthEnabled || busyKey === `auth-${connId}`}
                                    onClick={() => void handleStartQrAuth(connId)}
                                >
                                    <QrCode className="size-3.5" aria-hidden="true" />
                                    {t('Generate login link', 'دریافت لینک ورود')}
                                </Button>
                            </div>
                        )}

                        {w.step === 'qr' && (
                            <div className="flex flex-wrap items-end gap-2">
                                <TelegramLoginQr
                                    token={w.qrToken}
                                    busy={!!busyKey}
                                    onRefresh={() => handlePollQrAuth(connId)}
                                    onUsePhone={() => void handleCancelAuth(connId)}
                                />
                                <Button
                                    type="button"
                                    size="sm"
                                    disabled={busyKey === `auth-${connId}`}
                                    onClick={() => void handlePollQrAuth(connId)}
                                >
                                    <RefreshCw className="size-3.5" aria-hidden="true" />
                                    {t('Check scan status', 'بررسی تایید')}
                                </Button>
                                <Button
                                    type="button"
                                    variant="outline"
                                    size="sm"
                                    disabled={!!busyKey}
                                    onClick={() => void handleCancelAuth(connId)}
                                >
                                    {t('Cancel', 'انصراف')}
                                </Button>
                            </div>
                        )}

                        {w.step === 'code' && (
                            <form
                                onSubmit={(e) => handleAuthCode(e, connId)}
                                className="flex flex-wrap items-end gap-2"
                            >
                                <div className="min-w-40 flex-1 space-y-1">
                                    <Label htmlFor={`tg-${prefix}-code-${connId}`}>
                                        {t('Verification code', 'کد تأیید')}
                                    </Label>
                                    <Input
                                        id={`tg-${prefix}-code-${connId}`}
                                        inputMode="numeric"
                                        autoComplete="one-time-code"
                                        dir="ltr"
                                        value={w.code}
                                        onChange={(e) =>
                                            patchWizard(connId, { code: normalizeTelegramDigits(e.target.value) })
                                        }
                                        placeholder="12345"
                                        required
                                    />
                                </div>
                                <Button type="submit" size="sm" disabled={busyKey === `auth-${connId}`}>
                                    {busyKey === `auth-${connId}`
                                        ? t('Verifying…', 'در حال بررسی…')
                                        : t('Verify code', 'تأیید کد')}
                                </Button>
                                <Button
                                    type="button"
                                    variant="outline"
                                    size="sm"
                                    disabled={!!busyKey}
                                    onClick={() => void handleCancelAuth(connId)}
                                >
                                    {t('Cancel', 'انصراف')}
                                </Button>
                            </form>
                        )}

                        {w.step === 'password' && (
                            <form
                                onSubmit={(e) => handleAuthPassword(e, connId)}
                                className="flex flex-wrap items-end gap-2"
                            >
                                <div className="min-w-48 flex-1 space-y-1">
                                    <Label htmlFor={`tg-${prefix}-2fa-${connId}`}>
                                        {t('Telegram two-step password', 'رمز دو مرحله‌ای تلگرام')}
                                    </Label>
                                    <Input
                                        id={`tg-${prefix}-2fa-${connId}`}
                                        type="password"
                                        value={w.password}
                                        onChange={(e) => patchWizard(connId, { password: e.target.value })}
                                        required
                                    />
                                </div>
                                <Button type="submit" size="sm" disabled={busyKey === `auth-${connId}`}>
                                    {t('Verify password', 'تأیید رمز')}
                                </Button>
                                <Button
                                    type="button"
                                    variant="outline"
                                    size="sm"
                                    disabled={!!busyKey}
                                    onClick={() => void handleCancelAuth(connId)}
                                >
                                    {t('Cancel', 'انصراف')}
                                </Button>
                            </form>
                        )}
                    </div>
                ) : (
                    <form onSubmit={(e) => handleBotAuth(e, connId)} className="flex flex-wrap items-end gap-2">
                        <div className="min-w-48 flex-1 space-y-1">
                            <Label htmlFor={`tg-${prefix}-bot-${connId}`}>
                                {t('Bot token (from @BotFather)', 'توکن ربات (از @BotFather)')}
                            </Label>
                            <Input
                                id={`tg-${prefix}-bot-${connId}`}
                                type="password"
                                dir="ltr"
                                value={botTokens[connId] ?? ''}
                                onChange={(e) => setBotTokens((prev) => ({ ...prev, [connId]: e.target.value }))}
                                placeholder="123456:ABC..."
                                required
                            />
                        </div>
                        <Button type="submit" size="sm" disabled={!liveAuthEnabled || busyKey === `auth-${connId}`}>
                            {t('Authorize bot', 'اتصال ربات')}
                        </Button>
                    </form>
                )}
            </div>
        );
    }

    function renderAddDriveContent(targetId: string, isPersonalAccount: boolean) {
        const discovered = dialogsByConn[targetId];
        const queryNorm = driveDialogQuery.trim().toLowerCase();
        const filteredChats = (discovered ?? []).filter(
            (chat) =>
                !queryNorm ||
                chat.title.toLowerCase().includes(queryNorm) ||
                chat.external_chat_id.includes(queryNorm) ||
                (chat.username?.toLowerCase().includes(queryNorm) ?? false),
        );
        const busyCreate = busyKey === `drive-create-${targetId}` || busyKey === `drive-autocreate-${targetId}`;

        return (
            <div className="space-y-4 tab-panel-arrive">
                {isPersonalAccount && (
                    <SegmentedControl
                        aria-label={t('Drive source', 'منبع درایو')}
                        value={driveMode}
                        className="w-full"
                        onValueChange={(value) => {
                            if (value === 'auto' || value === 'pick' || value === 'saved') setDriveMode(value);
                        }}
                    >
                        <SegmentedControlItem value="auto" className="flex-1 px-1.5 py-1.5">
                            {t('Create new', 'ساخت جدید')}
                        </SegmentedControlItem>
                        <SegmentedControlItem value="pick" className="flex-1 px-1.5 py-1.5">
                            {t('Existing chat', 'چت موجود')}
                        </SegmentedControlItem>
                        <SegmentedControlItem value="saved" className="flex-1 px-1.5 py-1.5">
                            {t('Saved Messages', 'پیام‌های ذخیره‌شده')}
                        </SegmentedControlItem>
                    </SegmentedControl>
                )}
                {driveMode === 'auto' && isPersonalAccount && (
                    <div className="space-y-3">
                        <div className="flex flex-wrap items-center gap-2">
                            <Button
                                type="button"
                                size="sm"
                                className="flex-1 gap-1 text-xs has-[>svg]:px-1.5"
                                variant={driveAutoKind === 'channel' ? 'default' : 'outline'}
                                onClick={() => setDriveAutoKind('channel')}
                            >
                                <Radio className="size-3.5" aria-hidden="true" />
                                {t('Private channel', 'کانال خصوصی')}
                            </Button>
                            <Button
                                type="button"
                                size="sm"
                                className="flex-1 gap-1 text-xs has-[>svg]:px-1.5"
                                variant={driveAutoKind === 'group' ? 'default' : 'outline'}
                                onClick={() => setDriveAutoKind('group')}
                            >
                                <Users className="size-3.5" aria-hidden="true" />
                                {t('Private group', 'گروه خصوصی')}
                            </Button>
                        </div>
                        <div className="grid gap-3 sm:grid-cols-2">
                            <div className="space-y-1">
                                <Label htmlFor={`tg-drive-auto-title-${targetId}`}>
                                    {t('Drive title', 'عنوان درایو')}
                                </Label>
                                <Input
                                    id={`tg-drive-auto-title-${targetId}`}
                                    value={driveAutoTitle}
                                    onChange={(e) => setDriveAutoTitle(e.target.value)}
                                    maxLength={128}
                                    required
                                />
                            </div>
                            <div className="space-y-1">
                                <Label htmlFor={`tg-drive-auto-about-${targetId}`}>
                                    {t('Description (optional)', 'توضیحات (اختیاری)')}
                                </Label>
                                <Input
                                    id={`tg-drive-auto-about-${targetId}`}
                                    value={driveAutoAbout}
                                    onChange={(e) => setDriveAutoAbout(e.target.value)}
                                    maxLength={255}
                                />
                            </div>
                        </div>
                        <div className="flex items-center justify-between gap-3 rounded-xl border border-border/75 bg-background/80 px-3 py-2">
                            <span className="text-xs font-medium">
                                {t('Set as my default upload Drive', 'تنظیم به‌عنوان درایو پیش‌فرض آپلود')}
                            </span>
                            <Switch
                                checked={driveMakeDefault}
                                onCheckedChange={(v) => setDriveMakeDefault(Boolean(v))}
                                aria-label={t('Set as my default upload Drive', 'تنظیم به‌عنوان درایو پیش‌فرض آپلود')}
                            />
                        </div>
                        <div className="flex justify-end">
                            <Button
                                type="button"
                                size="sm"
                                disabled={!driveAutoTitle.trim() || busyCreate}
                                onClick={() => void handleAutoCreateDrive(targetId)}
                            >
                                <Sparkles className="size-3.5" aria-hidden="true" />
                                {busyCreate
                                    ? t('Creating on Telegram…', 'در حال ساخت در تلگرام…')
                                    : driveAutoKind === 'channel'
                                      ? t('Create channel & add Drive', 'ایجاد کانال و افزودن درایو')
                                      : t('Create group & add Drive', 'ایجاد گروه و افزودن درایو')}
                            </Button>
                        </div>
                    </div>
                )}

                {driveMode === 'pick' && (
                    <div className="space-y-3">
                        <div className="flex flex-wrap items-center justify-between gap-2">
                            <Button
                                type="button"
                                size="sm"
                                variant="outline"
                                disabled={busyKey === `dialogs-${targetId}`}
                                onClick={() => void handleLoadChatPicker(targetId)}
                            >
                                <FolderSearch className="size-3.5 text-sky-600 dark:text-sky-300" aria-hidden="true" />
                                {busyKey === `dialogs-${targetId}`
                                    ? t('Loading your Telegram chats…', 'در حال دریافت چت‌های تلگرام…')
                                    : discovered
                                      ? t('Refresh chat list', 'به‌روزرسانی لیست چت‌ها')
                                      : t('Load my Telegram chats', 'دریافت لیست چت‌های من')}
                            </Button>
                            {discovered && (
                                <div className="flex flex-wrap items-center gap-1.5">
                                    <Input
                                        value={driveDialogQuery}
                                        onChange={(e) => setDriveDialogQuery(e.target.value)}
                                        onKeyDown={(e) => {
                                            if (e.key === 'Enter' && driveDialogQuery.trim()) {
                                                e.preventDefault();
                                                void handleLoadChatPicker(targetId, driveDialogQuery);
                                            }
                                        }}
                                        placeholder={t('Filter or search @username…', 'فیلتر یا جست‌وجوی @یوزرنیم…')}
                                        className="h-8 w-48"
                                    />
                                    {driveDialogQuery.trim() && (
                                        <Button
                                            type="button"
                                            size="sm"
                                            variant="secondary"
                                            disabled={busyKey === `dialogs-${targetId}`}
                                            onClick={() => void handleLoadChatPicker(targetId, driveDialogQuery)}
                                        >
                                            {t('Search Telegram', 'جست‌وجو در تلگرام')}
                                        </Button>
                                    )}
                                </div>
                            )}
                        </div>
                        {discovered ? (
                            filteredChats.length === 0 ? (
                                <p className="py-2 text-xs text-muted-foreground">
                                    {t(
                                        'No matching channels or groups found. Try auto-creating one instead.',
                                        'کانال یا گروهی با این مشخصات پیدا نشد؛ می‌توانید گزینهٔ ساخت خودکار را انتخاب کنید.',
                                    )}
                                </p>
                            ) : (
                                <div className="grid max-h-56 gap-2 overflow-y-auto sm:grid-cols-2">
                                    {filteredChats.map((chat) => (
                                        <button
                                            key={chat.external_chat_id}
                                            type="button"
                                            disabled={busyCreate}
                                            onClick={() =>
                                                void handleCreateDrive(targetId, {
                                                    label: chat.title,
                                                    destination_kind: chat.peer_kind === 'chat' ? 'group' : 'channel',
                                                    destination_chat_id: chat.external_chat_id,
                                                    destination_title: chat.title,
                                                    is_default: driveMakeDefault,
                                                })
                                            }
                                            className="flex cursor-pointer items-center justify-between gap-2 rounded-xl border border-border/75 bg-background px-3 py-2 text-start text-xs transition-colors hover:border-primary/50 hover:bg-accent/40"
                                        >
                                            <span className="min-w-0 truncate font-medium">{chat.title}</span>
                                            <Badge variant="outline">
                                                {chat.peer_kind === 'chat' ? t('Group', 'گروه') : t('Channel', 'کانال')}
                                            </Badge>
                                        </button>
                                    ))}
                                </div>
                            )
                        ) : (
                            <p className="text-xs text-muted-foreground">
                                {t(
                                    'Click "Load my Telegram chats" above to pick any existing channel or group.',
                                    'برای انتخاب از میان کانال‌ها و گروه‌های موجود، دکمهٔ بالا را بزنید.',
                                )}
                            </p>
                        )}
                    </div>
                )}

                {driveMode === 'saved' && isPersonalAccount && (
                    <div className="space-y-3 rounded-xl border border-amber-500/25 bg-amber-500/[0.04] p-4">
                        <div className="space-y-1">
                            <Label htmlFor={`tg-drive-saved-label-${targetId}`}>
                                {t('Drive display name (optional)', 'نام نمایشی درایو (اختیاری)')}
                            </Label>
                            <Input
                                id={`tg-drive-saved-label-${targetId}`}
                                value={driveManualLabel}
                                onChange={(e) => setDriveManualLabel(e.target.value)}
                                placeholder={t('Saved Messages', 'پیام‌های ذخیره‌شده')}
                                maxLength={120}
                            />
                        </div>
                        <div className="flex justify-end">
                            <Button
                                type="button"
                                size="sm"
                                disabled={busyCreate}
                                onClick={() =>
                                    void handleCreateDrive(targetId, {
                                        label: driveManualLabel.trim() || t('Saved Messages', 'پیام‌های ذخیره‌شده'),
                                        destination_kind: 'saved_messages',
                                        is_default: driveMakeDefault,
                                    })
                                }
                            >
                                <Bookmark className="size-3.5" aria-hidden="true" />
                                {t('Add Saved Messages Drive', 'افزودن پیام‌های ذخیره‌شده')}
                            </Button>
                        </div>
                    </div>
                )}

                <details className="rounded-xl border border-border/70 bg-muted/15 px-3.5 py-2.5 text-xs">
                    <summary className="cursor-pointer font-medium text-muted-foreground hover:text-foreground">
                        {t(
                            'Advanced: enter Chat ID & custom limits manually',
                            'پیشرفته: ورود دستی شناسه چت و محدودیت حجم',
                        )}
                    </summary>
                    <div className="mt-3 grid gap-3 sm:grid-cols-2">
                        <div className="space-y-1">
                            <Label>{t('Destination kind', 'نوع مقصد')}</Label>
                            <AppSelect
                                aria-label={t('Destination kind', 'نوع مقصد')}
                                value={driveManualKind}
                                onValueChange={(nextValue) => setDriveManualKind(nextValue as 'channel' | 'group')}
                                options={[
                                    { value: 'channel', label: t('Private channel', 'کانال خصوصی') },
                                    { value: 'group', label: t('Private group', 'گروه خصوصی') },
                                ]}
                            />
                        </div>
                        <div className="space-y-1">
                            <Label>{t('Target chat ID', 'شناسه عددی چت')}</Label>
                            <Input
                                dir="ltr"
                                value={driveManualChatId}
                                onChange={(e) => setDriveManualChatId(e.target.value)}
                                placeholder="-1001234567890"
                            />
                        </div>
                        <div className="space-y-1">
                            <Label>{t('Drive label', 'نام درایو')}</Label>
                            <Input
                                value={driveManualLabel}
                                onChange={(e) => setDriveManualLabel(e.target.value)}
                                placeholder={t('e.g. Media Vault', 'مثلاً آرشیو فیلم')}
                                maxLength={120}
                            />
                        </div>
                        <div className="grid grid-cols-2 gap-2">
                            <div className="space-y-1">
                                <Label>{t('Quota (MiB)', 'سهمیه (MB)')}</Label>
                                <Input
                                    dir="ltr"
                                    type="number"
                                    min="1"
                                    value={driveManualQuotaMib}
                                    onChange={(e) => setDriveManualQuotaMib(e.target.value)}
                                />
                            </div>
                            <div className="space-y-1">
                                <Label>{t('Max file (MiB)', 'حداکثر (MB)')}</Label>
                                <Input
                                    dir="ltr"
                                    type="number"
                                    min="1"
                                    value={driveManualMaxUpMib}
                                    onChange={(e) => setDriveManualMaxUpMib(e.target.value)}
                                />
                            </div>
                        </div>
                        <div className="flex justify-end sm:col-span-2">
                            <Button
                                type="button"
                                size="sm"
                                variant="outline"
                                disabled={!driveManualChatId.trim() || busyCreate}
                                onClick={() =>
                                    void handleCreateDrive(targetId, {
                                        label: driveManualLabel.trim(),
                                        destination_kind: driveManualKind,
                                        destination_chat_id: driveManualChatId.trim(),
                                        destination_title: driveManualLabel.trim() || null,
                                        quota_bytes: mibToBytesString(driveManualQuotaMib),
                                        max_upload_bytes: mibToBytesString(driveManualMaxUpMib),
                                        is_default: driveMakeDefault,
                                    })
                                }
                            >
                                <Plus className="size-3.5" aria-hidden="true" />
                                {t('Add manual Drive', 'افزودن درایو دستی')}
                            </Button>
                        </div>
                    </div>
                </details>
            </div>
        );
    }

    const feedback = (
        <>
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
        </>
    );

    function renderConnectionDialog(connection: TelegramConnectionItem, view: ConnectionView) {
        if (view === 'details') {
            return (
                <TelegramConnectionDetailsDialog
                    open
                    onOpenChange={(open) => {
                        if (!open) dismissPanel();
                    }}
                    connection={connection}
                    busy={busyKey !== null}
                    onChanged={async () => {
                        await loadConnections();
                    }}
                    onOpenSignIn={(conn) => openPanel(conn, 'sign-in')}
                    onOpenChangeAccount={(conn) => {
                        setChangingId(conn.id);
                        openPanel(conn, 'sign-in');
                    }}
                    onOpenDisconnect={(conn) => openPanel(conn, 'disconnect')}
                    onReconnect={(conn) => void handleReconnect(conn.id)}
                />
            );
        }
        const isPersonal = connection.kind === 'personal';
        const activeMatch = activeTelegramConnection(connections, connection);
        const isAuthorizedPersonal = isPersonal && connection.state === 'authorized';
        const accountDrives = drives.filter((d) => d.session_id === connection.id);
        const discoveredList = dialogsByConn[connection.id];
        const titles = {
            'sign-in': t('Sign in to Telegram', 'ورود به تلگرام'),
            edit: t('Edit connection', 'ویرایش اتصال'),
            details: t('Connection details', 'جزئیات اتصال'),
            drives: t('Telegram Drives', 'درایوهای تلگرام'),
            'add-drive': t('Add Telegram Drive', 'افزودن درایو تلگرام'),
            disconnect: t('Disconnect account', 'قطع اتصال حساب'),
            delete: t('Delete connection', 'حذف اتصال'),
        };
        return (
            <Dialog
                open
                onOpenChange={(open) => {
                    if (!open) dismissPanel();
                }}
            >
                <DialogContent
                    data-telegram-dialog={view}
                    data-connection-id={connection.id}
                    className="max-h-[90dvh] grid-cols-[minmax(0,1fr)] overflow-y-auto p-4 text-sm sm:max-w-xl sm:p-6"
                >
                    <DialogHeader className="pe-5 text-start">
                        <DialogTitle>{titles[view]}</DialogTitle>
                        <DialogDescription className="break-words">
                            <bdi>
                                {connection.label ||
                                    (isPersonal ? t('Personal account', 'حساب شخصی') : t('Bot account', 'حساب ربات'))}
                            </bdi>{' '}
                            · <bdi dir="ltr">#{connection.id}</bdi>
                        </DialogDescription>
                    </DialogHeader>
                    {feedback}
                    {view === 'add-drive' && renderAddDriveContent(connection.id, isPersonal)}
                    {view === 'sign-in' && connection.state === 'pending' && (
                        <div className="space-y-3.5">
                            {isPersonal &&
                            connection.account_id &&
                            (activeMatch || !connection.has_verified_phone || changingId === connection.id) ? (
                                <TelegramInlineAuthForm
                                    key={connection.id}
                                    connection={connection}
                                    hasLinkedDestinations={drives.some(
                                        (drive) =>
                                            drive.session_id === connection.id &&
                                            drive.destination_kind !== 'saved_messages',
                                    )}
                                    liveAuthEnabled={liveAuthEnabled}
                                    locale={locale}
                                    initiallyChanging={changingId === connection.id}
                                    activeMatch={activeMatch}
                                    onUseActive={(active) => {
                                        dismissPanel();
                                        openPanel(active, 'drives');
                                    }}
                                    onBusyChange={setInlineBusy}
                                    onSeparateConnection={() => {
                                        dismissPanel();
                                        openCreateForm();
                                    }}
                                    onAuthorized={async () => {
                                        setChangingId(null);
                                        setPanel(null);
                                        await loadConnections();
                                    }}
                                />
                            ) : (
                                <>
                                    {renderSignInControls(connection.id, isPersonal, 'card')}
                                    {isPersonal &&
                                        connection.account_id &&
                                        !connection.managed &&
                                        !wizardFor(connection.id).challengeId && (
                                            <Button
                                                type="button"
                                                size="sm"
                                                variant="outline"
                                                disabled={!!busyKey}
                                                onClick={() => {
                                                    clearCredentials(connection.id);
                                                    setActionError(null);
                                                    setChangingId(connection.id);
                                                }}
                                            >
                                                {t('Change account', 'تغییر حساب')}
                                            </Button>
                                        )}
                                </>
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

                    {view === 'edit' && connection.state !== 'invalidated' && (
                        <form onSubmit={(e) => handleUpdateConnection(e, connection)} className="space-y-4">
                            <div className="grid gap-3 sm:grid-cols-2">
                                <div className="space-y-1">
                                    <Label htmlFor={`tg-edit-label-${connection.id}`}>{t('Label', 'نام')}</Label>
                                    <Input
                                        id={`tg-edit-label-${connection.id}`}
                                        value={editLabel}
                                        onChange={(e) => setEditLabel(e.target.value)}
                                        maxLength={120}
                                    />
                                </div>
                                <div className="space-y-1">
                                    <Label htmlFor={`tg-edit-dest-${connection.id}`}>{t('Destination', 'مقصد')}</Label>
                                    <AppSelect
                                        id={`tg-edit-dest-${connection.id}`}
                                        aria-label={t('Destination', 'مقصد')}
                                        value={editDestKind}
                                        onValueChange={(nextValue) =>
                                            setEditDestKind(nextValue as 'saved_messages' | 'channel' | 'group')
                                        }
                                        options={[
                                            ...(isPersonal
                                                ? [
                                                      {
                                                          value: 'saved_messages',
                                                          label: t('Saved Messages', 'پیام‌های ذخیره‌شده'),
                                                      },
                                                  ]
                                                : []),
                                            { value: 'channel', label: t('Private channel', 'کانال خصوصی') },
                                            { value: 'group', label: t('Private group', 'گروه خصوصی') },
                                        ]}
                                    />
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
                                                        onClick={() => void handleLoadChatPicker(connection.id)}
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
                                                        onClick={() => openPanel(connection, 'add-drive')}
                                                    >
                                                        <Sparkles
                                                            className="size-3.5 text-amber-500"
                                                            aria-hidden="true"
                                                        />
                                                        {t('Or create a new one', 'یا ساخت کانال/گروه جدید')}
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
                                                                        setEditChatId(chat.external_chat_id);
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
                            <TelegramProxyRouteEditor
                                connectionId={connection.id}
                                options={proxyOptions}
                                status={proxyStatus}
                                directLoginAllowed={directLoginAllowed}
                                onReload={() => setProxyRefresh((count) => count + 1)}
                                value={editProxyIds}
                                failureLimit={editProxyFailureLimit}
                                disabled={!!busyKey}
                                onChange={setEditProxyIds}
                                onFailureLimitChange={setEditProxyFailureLimit}
                            />
                            <div className="flex flex-wrap gap-2">
                                <Button type="submit" size="sm" disabled={!!busyKey}>
                                    {t('Save changes', 'ذخیره تغییرات')}
                                </Button>
                                <Button type="button" variant="outline" size="sm" onClick={() => dismissPanel()}>
                                    {t('Cancel', 'انصراف')}
                                </Button>
                            </div>
                        </form>
                    )}

                    {view === 'disconnect' && connection.state !== 'invalidated' && (
                        <form onSubmit={(e) => handleDisconnect(e, connection.id)} className="space-y-4">
                            <p className="text-xs leading-5 text-muted-foreground">
                                {t(
                                    `Disconnecting erases the local encrypted session snapshot, revokes active invites/grants, and attempts remote sign-out in Telegram. Existing uploaded files stay intact. If remote sign-out cannot be confirmed, end "${telegramSessionName}" under Telegram → Settings → Devices → Terminate Session.`,
                                    `با قطع اتصال، نسخهٔ رمزنگاری‌شدهٔ نشست روی سرور پاک، دعوت‌ها و مجوزهای فعال لغو و خروج از تلگرام نیز تلاش می‌شود. فایل‌های قبلی حفظ می‌شوند. اگر خروج از سمت تلگرام تأیید نشود، نشست «${telegramSessionName}» را از مسیر Telegram → Settings → Devices → Terminate Session پایان دهید.`,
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
                                    disabled={!disconnectPassword || busyKey === `disconnect-${connection.id}`}
                                >
                                    {t('Confirm disconnect', 'تأیید قطع اتصال')}
                                </Button>
                                <Button
                                    type="button"
                                    variant="outline"
                                    size="sm"

                                    onClick={dismissPanel}
                                >
                                    {t('Cancel', 'انصراف')}
                                </Button>
                            </div>
                        </form>
                    )}

                    {view === 'delete' && connection.state === 'invalidated' && (
                        <>
                            <p>
                                {t(
                                    'Permanently remove this disconnected account from your list?',
                                    'این حساب قطع‌شده برای همیشه از فهرست حذف شود؟',
                                )}
                            </p>
                            <div className="flex justify-end gap-2">
                                <Button
                                    type="button"
                                    size="sm"
                                    variant="ghost"
                                    disabled={!!busyKey}
                                    onClick={dismissPanel}
                                >
                                    {t('Cancel', 'انصراف')}
                                </Button>
                                <Button
                                    type="button"
                                    size="sm"
                                    variant="destructive"
                                    disabled={!!busyKey || connection.in_use}
                                    onClick={() => void handleDelete(connection.id)}
                                >
                                    {t('Delete connection', 'حذف اتصال')}
                                </Button>
                            </div>
                        </>
                    )}
                    {view === 'drives' && connection.state !== 'invalidated' && (
                        <div className="space-y-3">
                            <div className="flex flex-wrap items-center justify-between gap-2">
                                <span className="text-xs text-muted-foreground">
                                    {t('Drives', 'درایوها')} ({accountDrives.length})
                                </span>
                                {connection.state === 'authorized' && (
                                    <Button
                                        type="button"
                                        variant="outline"
                                        size="sm"
                                        className="h-7 px-2 text-xs"
                                        onClick={() => openPanel(connection, 'add-drive')}
                                    >
                                        <Plus className="size-3" aria-hidden="true" />
                                        {t('Add Drive', 'افزودن درایو')}
                                    </Button>
                                )}
                            </div>
                            {accountDrives.length === 0 ? (
                                <p className="text-xs text-muted-foreground">
                                    {connection.state === 'authorized'
                                        ? t(
                                              'No Drive configured yet. Click "Add Drive" to auto-create a private channel/group or pick an existing chat.',
                                              'هنوز درایوی تعریف نشده است. برای ساخت خودکار کانال/گروه یا انتخاب چت روی «افزودن درایو» بزنید.',
                                          )
                                        : t(
                                              'Drives can be added once this Telegram account finishes signing in.',
                                              'پس از تکمیل ورود اکانت، می‌توانید چندین درایو روی آن اضافه کنید.',
                                          )}
                                </p>
                            ) : (
                                <div className="grid gap-2">
                                    {accountDrives.map((drive) => (
                                        <div
                                            key={drive.id}
                                            className="flex items-center justify-between gap-2 rounded-lg border border-border/70 bg-background/85 px-3 py-2 text-xs"
                                        >
                                            <div className="min-w-0 space-y-0.5">
                                                <div className="flex flex-wrap items-center gap-1.5">
                                                    {drive.destination_kind === 'saved_messages' ? (
                                                        <Bookmark
                                                            className="size-3.5 shrink-0 text-amber-500"
                                                            aria-hidden="true"
                                                        />
                                                    ) : drive.destination_kind === 'bot_chat' ? (
                                                        <Bot className="size-3.5 shrink-0" aria-hidden="true" />
                                                    ) : drive.destination_kind === 'private_chat' ? (
                                                        <UserRound className="size-3.5 shrink-0" aria-hidden="true" />
                                                    ) : drive.destination_kind === 'channel' ? (
                                                        <Radio
                                                            className="size-3.5 shrink-0 text-sky-500"
                                                            aria-hidden="true"
                                                        />
                                                    ) : (
                                                        <Users
                                                            className="size-3.5 shrink-0 text-emerald-500"
                                                            aria-hidden="true"
                                                        />
                                                    )}
                                                    <span className="truncate font-medium">{drive.label}</span>
                                                    {drive.is_default && (
                                                        <Badge variant="default" className="px-1.5 py-0 text-[10px]">
                                                            {t('Default', 'پیش‌فرض')}
                                                        </Badge>
                                                    )}
                                                </div>
                                                <div className="flex flex-wrap items-center gap-2 text-[11px] text-muted-foreground">
                                                    <span className="break-all">{destinationLabel(drive)}</span>
                                                    <span dir="ltr" className="tabular-nums">
                                                        {drive.quota_bytes
                                                            ? `${bytesLabel(drive.used_bytes)} / ${bytesLabel(drive.quota_bytes)}`
                                                            : bytesLabel(drive.used_bytes)}
                                                    </span>
                                                </div>
                                            </div>
                                            <div className="flex shrink-0 items-center gap-1">
                                                {!drive.is_default && !isRecipientDrive(drive.destination_kind) && (
                                                    <Button
                                                        type="button"
                                                        variant="ghost"
                                                        size="sm"
                                                        className="h-7 px-2 text-[11px]"
                                                        disabled={!!busyKey}
                                                        onClick={() => void handleSetDefaultDrive(drive.id)}
                                                        aria-label={t('Set as default Drive', 'تنظیم به‌عنوان پیش‌فرض')}
                                                    >
                                                        <Star className="size-3 text-amber-500" aria-hidden="true" />
                                                    </Button>
                                                )}
                                                <Button
                                                    type="button"
                                                    variant="ghost"
                                                    size="sm"
                                                    className="h-7 px-2 text-[11px] text-rose-500 hover:text-rose-600"
                                                    disabled={!!busyKey}
                                                    onClick={() => void handleDeleteDrive(drive.id)}
                                                    aria-label={t('Remove Drive', 'حذف درایو')}
                                                >
                                                    <Trash2 className="size-3" aria-hidden="true" />
                                                </Button>
                                            </div>
                                        </div>
                                    ))}
                                </div>
                            )}
                        </div>
                    )}
                </DialogContent>
            </Dialog>
        );
    }

    return (
        <Tabs
            value={tab}
            onValueChange={(v) => {
                if (v && !busyKey) setTab(v);
            }}
            className="min-w-0 gap-2.5 sm:gap-4"
        >
            <TabsList aria-label={t('Telegram connections', 'اتصالات تلگرام')} className="w-full sm:w-fit">
                <TabsTrigger value="accounts" data-account-tab="accounts" className="flex-1 px-2 sm:px-4">
                    <UserRound className="hidden size-4 sm:block" aria-hidden="true" />
                    {t('Accounts', 'حساب‌ها')}
                </TabsTrigger>
                {isAdmin && (
                    <TabsTrigger value="managed" data-account-tab="managed" className="flex-1 px-2 sm:px-4">
                        <ShieldCheck className="hidden size-4 sm:block" aria-hidden="true" />
                        {t('Management', 'مدیریت')}
                    </TabsTrigger>
                )}
            </TabsList>
            <TabsContent value="accounts" className="space-y-2.5 sm:space-y-4">
                <div className="flex flex-wrap items-center justify-between gap-3">
                    <h3 className="sr-only items-center gap-2 text-sm font-semibold sm:not-sr-only sm:flex">
                        {t('Telegram accounts', 'حساب‌های تلگرام')}
                        <Badge variant="secondary">{connections.length}</Badge>
                    </h3>
                    <div className="flex flex-wrap items-center gap-1.5">
                        {verified && (
                            <Button
                                type="button"
                                disabled={!!busyKey}
                                className="text-xs"
                                size="sm"
                                onClick={() => {
                                    openCreateForm();
                                }}
                            >
                                <Plus className="size-3.5" aria-hidden="true" />
                                {t('Add account', 'افزودن حساب')}
                            </Button>
                        )}
                        <Button
                            type="button"
                            disabled={!!busyKey}
                            className="text-xs"
                            variant="outline"
                            size="sm"
                            onClick={() => {
                                setActionError(null);
                                setStatusMessage(null);
                                setShowSharingPanel(true);
                            }}
                        >
                            <Users className="size-3.5" aria-hidden="true" />
                            {t('Sharing', 'اشتراک‌گذاری')}
                        </Button>
                        <Button
                            type="button"
                            disabled={!!busyKey}
                            className="size-8 px-0"
                            variant="ghost"
                            size="sm"
                            aria-label={t('Refresh connections', 'به‌روزرسانی اتصال‌ها')}
                            onClick={() => {
                                setProxyRefresh((count) => count + 1);
                                void loadConnections();
                            }}
                        >
                            <RefreshCw className="size-3.5" aria-hidden="true" />
                        </Button>
                    </div>
                </div>
                {!verified && (
                    <p className="rounded-xl border border-amber-500/30 bg-amber-500/10 px-3.5 py-2.5 text-xs text-amber-800 dark:text-amber-200">
                        {t(
                            'Verify your email first before adding Telegram connections.',
                            'ابتدا ایمیل خود را تأیید کنید.',
                        )}
                    </p>
                )}

                {!showCreateForm && !showSharingPanel && !panel && feedback}
                {lastDisconnectNotice && (
                    <div data-telegram-disconnect-result className="space-y-2">
                        <TelegramDisconnectGuidance
                            locale={locale}
                            reasonCode={lastDisconnectNotice.reasonCode}
                            sessionName={lastDisconnectNotice.sessionName}
                        />
                        <div className="flex justify-end">
                            <Button
                                type="button"
                                variant="ghost"
                                size="sm"
                                className="h-7 text-xs"
                                onClick={() => setLastDisconnectNotice(null)}
                            >
                                {t('Dismiss notice', 'بستن پیام')}
                            </Button>
                        </div>
                    </div>
                )}
                {limitsSummary && (
                    <div
                        data-telegram-plan-limits
                        className="flex flex-wrap items-center gap-x-3 gap-y-1 rounded-xl border border-border/70 bg-muted/20 px-3 py-2 text-[11px] text-muted-foreground"
                    >
                        <Badge variant="outline" className="text-[10px]">
                            {limitsSummary.limits.plan_name}
                            {limitsSummary.limits.has_overrides ? ` · ${t('Custom', 'سفارشی')}` : ''}
                        </Badge>
                        <span className="tabular-nums">
                            {t('Connections', 'اتصال‌ها')}:{' '}
                            <strong className="text-foreground">
                                {limitsSummary.usage.active_telegram_connections}/
                                {limitsSummary.limits.max_telegram_connections}
                            </strong>
                        </span>
                        <span className="tabular-nums">
                            {t('Channels', 'کانال‌ها')}:{' '}
                            <strong className="text-foreground">
                                {limitsSummary.usage.total_channel_drives}/{limitsSummary.limits.max_channel_drives}
                            </strong>
                        </span>
                        <span className="tabular-nums">
                            {t('Bots', 'ربات‌ها')}:{' '}
                            <strong className="text-foreground">
                                {limitsSummary.usage.active_bot_connections}/{limitsSummary.limits.max_bot_connections}
                            </strong>
                        </span>
                        <span className="tabular-nums">
                            {t('Drives/conn', 'درایو/اتصال')}:{' '}
                            <strong className="text-foreground">
                                {limitsSummary.limits.max_drives_per_connection}
                            </strong>
                        </span>
                        <span className="tabular-nums">
                            {t('Uploads', 'آپلود هم‌زمان')}:{' '}
                            <strong className="text-foreground">
                                {limitsSummary.usage.active_concurrent_uploads}/
                                {limitsSummary.limits.max_concurrent_uploads}
                            </strong>
                        </span>
                    </div>
                )}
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
                    <ul
                        data-telegram-cards
                        className="grid grid-cols-[repeat(auto-fill,minmax(min(100%,15rem),1fr))] gap-3"
                    >
                        {connections.map((connection) => (
                            <TelegramConnectionCard
                                key={connection.id}
                                connection={connection}
                                routeStatus={routeStatus[connection.id]}
                                destination={destinationLabel(connection)}
                                driveCount={drives.filter((drive) => drive.session_id === connection.id).length}
                                busy={busyKey !== null}
                                onOpen={(view) => openPanel(connection, view)}
                                onRelease={() => void handleReleaseLock(connection.id)}
                                onResume={() => void handleResetCircuit(connection.id)}
                                onReconnect={() => void handleReconnect(connection.id)}
                            />
                        ))}
                    </ul>
                )}
                {selected && panel && renderConnectionDialog(selected, panel.view)}

                <Dialog
                    open={showCreateForm && verified}
                    onOpenChange={(next) => {
                        if (!next) closeCreateForm();
                    }}
                >
                    <DialogContent
                        data-telegram-dialog="create"
                        className="max-h-[90dvh] grid-cols-[minmax(0,1fr)] overflow-y-auto p-4 sm:max-w-2xl sm:p-6"
                    >
                        <DialogHeader className="pe-5 text-start">
                            <DialogTitle>{t('Connect Telegram account', 'اتصال حساب تلگرام')}</DialogTitle>
                            <DialogDescription>
                                {createStep === 1
                                    ? t(
                                          'Step 1 of 3 — choose your account type first; you will pick or auto-create a Drive after signing in.',
                                          'مرحله ۱ از ۳ — نوع اکانت را انتخاب کنید؛ پس از ورود می‌توانید کانال یا گروه خود را خودکار بسازید یا از چت‌ها انتخاب کنید.',
                                      )
                                    : createStep === 2
                                      ? t(
                                            'Step 2 of 3 — sign in with your Telegram phone code or quick login link.',
                                            'مرحله ۲ از ۳ — ورود به تلگرام با کد تأیید یا لینک سریع.',
                                        )
                                      : t(
                                            'Step 3 of 3 — create or select your first Telegram storage Drive.',
                                            'مرحله ۳ از ۳ — اولین درایو ذخیره‌سازی تلگرام خود را بسازید یا انتخاب کنید.',
                                        )}
                            </DialogDescription>
                        </DialogHeader>
                        {actionError && (
                            <div
                                role="alert"
                                className="rounded-xl border border-destructive/40 bg-destructive/10 px-3.5 py-2.5 text-xs font-medium text-danger-text"
                            >
                                {actionError}
                            </div>
                        )}
                        <div className="flex items-center gap-1.5" aria-label={t('Wizard steps', 'مراحل ویزارد')}>
                            {([1, 2, 3] as const).map((step) => (
                                <div
                                    key={step}
                                    className={
                                        'h-1.5 flex-1 rounded-full transition-colors ' +
                                        (createStep >= step ? 'bg-primary' : 'bg-muted')
                                    }
                                />
                            ))}
                        </div>

                        {createStep === 1 && (
                            <form onSubmit={handleCreateConnection} className="space-y-4 text-sm tab-panel-arrive">
                                <div className="space-y-2.5" data-telegram-access-picker>
                                    <Label className="text-xs font-medium text-muted-foreground">
                                        {t(
                                            'Choose connection method (lowest access first)',
                                            'روش اتصال را انتخاب کنید (از کمترین دسترسی به بیشتر)',
                                        )}
                                    </Label>
                                    <TelegramManagedTierBanner locale={locale} />
                                    <ChoiceCardGroup label={t('Account type', 'نوع اکانت')} columns={1}>
                                        <ChoiceCard
                                            selected={createKind === 'bot'}
                                            onSelect={() => setCreateKind('bot')}
                                            data-telegram-tier="bot"
                                            title={t('Telegram Bot', 'ربات تلگرام (Bot)')}
                                            badge={t('Tier 2 · Channel/group only', 'سطح ۲ · محدود به کانال یا گروه')}
                                            description={t(
                                                'Uses a @BotFather token scoped only to private channels or groups where you add the bot. Zero access to personal chats or contacts.',
                                                'با توکن ربات فقط به کانال یا گروهی که خودتان اضافه می‌کنید دسترسی دارد؛ هیچ دسترسی به چت‌های شخصی یا مخاطبین ندارد.',
                                            )}
                                            icon={Bot}
                                            tone="violet"
                                        />
                                        <ChoiceCard
                                            selected={createKind === 'personal'}
                                            onSelect={() => setCreateKind('personal')}
                                            data-telegram-tier="personal"
                                            title={t('Personal Telegram account', 'اکانت شخصی تلگرام')}
                                            badge={t('Tier 3 · Full account access', 'سطح ۳ · دسترسی کامل حساب')}
                                            description={t(
                                                'Supports Saved Messages, zero-reupload import, and Music sync. Prefer QR login, consider a secondary account, and use ROXIF001 Vault for confidential files.',
                                                'پشتیبانی از پیام‌های ذخیره‌شده، افزودن بدون آپلود مجدد و همگام‌سازی موزیک. ورود با QR، حساب دوم و Vault خصوصی (ROXIF001) پیشنهاد می‌شود.',
                                            )}
                                            icon={UserRound}
                                            tone="sky"
                                        />
                                    </ChoiceCardGroup>
                                </div>

                                <div className="space-y-1">
                                    <Label htmlFor="tg-create-label">
                                        {t('Account name (optional)', 'نام اکانت (اختیاری)')}
                                    </Label>
                                    <Input
                                        id="tg-create-label"
                                        value={createLabel}
                                        onChange={(e) => setCreateLabel(e.target.value)}
                                        placeholder={t('e.g. Main Telegram', 'مثلاً تلگرام اصلی من')}
                                        maxLength={120}
                                    />
                                </div>

                                {createKind === 'bot' && (
                                    <div className="grid gap-3 rounded-xl border border-border/75 bg-muted/20 p-3.5 sm:grid-cols-2">
                                        <div className="space-y-1">
                                            <Label htmlFor="tg-create-bot-kind">
                                                {t('Initial destination', 'مقصد اولیه')}
                                            </Label>
                                            <AppSelect
                                                id="tg-create-bot-kind"
                                                aria-label={t('Initial destination', 'مقصد اولیه')}
                                                value={createDestKind}
                                                onValueChange={(nextValue) =>
                                                    setCreateDestKind(nextValue as 'channel' | 'group')
                                                }
                                                options={[
                                                    { value: 'channel', label: t('Private channel', 'کانال خصوصی') },
                                                    { value: 'group', label: t('Private group', 'گروه خصوصی') },
                                                ]}
                                            />
                                        </div>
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
                                    </div>
                                )}

                                <TelegramProxyRouteEditor
                                    connectionId="new"
                                    options={proxyOptions}
                                    status={proxyStatus}
                                    directLoginAllowed={directLoginAllowed}
                                    onReload={() => setProxyRefresh((count) => count + 1)}
                                    value={createProxyIds}
                                    failureLimit={createProxyFailureLimit}
                                    disabled={busyKey === 'create'}
                                    onChange={setCreateProxyIds}
                                    onFailureLimitChange={setCreateProxyFailureLimit}
                                />

                                <div className="flex justify-end gap-2">
                                    <Button type="button" variant="ghost" size="sm" onClick={closeCreateForm}>
                                        {t('Cancel', 'انصراف')}
                                    </Button>
                                    <Button
                                        type="submit"
                                        size="sm"
                                        disabled={
                                            busyKey === 'create' || (createKind === 'bot' && !createChatId.trim())
                                        }
                                    >
                                        <KeyRound className="size-3.5" aria-hidden="true" />
                                        {t('Next: Sign in to Telegram', 'بعدی: ورود به تلگرام')}
                                    </Button>
                                </div>
                            </form>
                        )}

                        {createStep === 2 && createdConnId && (
                            <div className="space-y-4 tab-panel-arrive">
                                {renderSignInControls(createdConnId, createdKind === 'personal', 'modal')}
                                <div className="flex items-center justify-between gap-2 border-t border-border/60 pt-2.5">
                                    <span className="text-xs text-muted-foreground">
                                        {t(
                                            'Once verified, you will choose or auto-create your first Drive.',
                                            'بلافاصله پس از تأیید ورود، به مرحله انتخاب یا ساخت درایو منتقل می‌شوید.',
                                        )}
                                    </span>
                                    <Button type="button" variant="ghost" size="sm" onClick={closeCreateForm}>
                                        {t('Finish later', 'تکمیل در فرصتی دیگر')}
                                    </Button>
                                </div>
                            </div>
                        )}

                        {createStep === 3 && createdConnId && (
                            <div className="space-y-4">
                                {renderAddDriveContent(createdConnId, createdKind === 'personal')}
                                <div className="flex justify-end border-t border-border/60 pt-2.5">
                                    <Button type="button" variant="ghost" size="sm" onClick={closeCreateForm}>
                                        {t('Keep default & close', 'نگهداری پیش‌فرض و بستن')}
                                    </Button>
                                </div>
                            </div>
                        )}
                    </DialogContent>
                </Dialog>

                <Dialog
                    open={showSharingPanel}
                    onOpenChange={(next) => {
                        if (!next && !busyKey) {
                            setShowSharingPanel(false);
                            setAcceptToken('');
                            setIssuedInviteToken(null);
                            setCopiedToken(false);
                            setActionError(null);
                        }
                    }}
                >
                    <DialogContent
                        data-telegram-dialog="sharing"
                        className="max-h-[90dvh] grid-cols-[minmax(0,1fr)] overflow-y-auto p-4 text-sm sm:max-w-2xl sm:p-6"
                    >
                        <DialogHeader className="pe-5 text-start">
                            <DialogTitle>{t('Sharing', 'اشتراک‌گذاری')}</DialogTitle>
                            <DialogDescription>
                                {t('Invites & shared storage connections', 'دعوت‌ها و اتصال‌های اشتراکی')}
                            </DialogDescription>
                        </DialogHeader>
                        {feedback}
                        {verified && authorizedConnections.length > 0 && (
                            <form
                                onSubmit={handleCreateInvite}
                                className="space-y-2 rounded-xl border border-border/70 bg-muted/15 p-3"
                            >
                                <p className="font-medium">
                                    {t('Invite another verified user', 'دعوت کاربر تأییدشده دیگر')}
                                </p>
                                <div className="grid gap-2 sm:grid-cols-3">
                                    <AppSelect
                                        aria-label={t('Source connection', 'اتصال مبدأ')}
                                        value={inviteSessionId || authorizedConnections[0]?.id || ''}
                                        onValueChange={setInviteSessionId}
                                        options={authorizedConnections.map((c) => ({
                                            value: c.id,
                                            label: `#${c.id} ${c.label || c.kind}`,
                                        }))}
                                    />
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
                                <Button type="submit" size="sm" loading={busyKey === 'invite-create'}>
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
                                            {copiedToken ? (
                                                <Check className="size-3.5" />
                                            ) : (
                                                <Copy className="size-3.5" />
                                            )}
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
                                <Button type="submit" variant="outline" size="sm" loading={busyKey === 'invite-accept'}>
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
                                    <AppSelect
                                        aria-label={t('Shared connection', 'اتصال اشتراکی')}
                                        value={grantSessionId || sharedEnabledConnections[0]?.id || ''}
                                        onValueChange={setGrantSessionId}
                                        options={sharedEnabledConnections.map((c) => ({
                                            value: c.id,
                                            label: `#${c.id} ${c.label || c.kind}`,
                                        }))}
                                    />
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
                                        <li
                                            key={g.id}
                                            className="flex flex-wrap items-center justify-between gap-2 p-2.5"
                                        >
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
                    </DialogContent>
                </Dialog>
            </TabsContent>
            {isAdmin && (
                <TabsContent value="managed">
                    {tab === 'managed' && <ManagedTelegramAccountsPanel locale={locale} connections={connections} />}
                </TabsContent>
            )}
        </Tabs>
    );
}
