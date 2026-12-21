import { Link } from '@inertiajs/react';
import { toast } from '@ui-sdk/react/toast';
import {
    Bookmark,
    Bot,
    Cloud,
    FolderOpen,
    FolderSearch,
    HardDrive,
    LogIn,
    MoreHorizontal,
    Plus,
    Radio,
    RefreshCw,
    Settings2,
    Sparkles,
    Star,
    Trash2,
    UserRound,
    Users,
    Zap,
} from 'lucide-react';
import { useCallback, useEffect, useState } from 'react';
import { useAccountText } from '@/components/account/AccountFields';
import type { TelegramConnectionItem, TelegramDriveItem } from '@/components/account/TelegramConnectionsSection';
import { ManagedChannelDrives } from '@/components/storage-network/ManagedChannelDrives';
import { ManagedTelegramInbox } from '@/components/storage-network/ManagedTelegramInbox';
import { QuickDrivePairing } from '@/components/storage-network/QuickDrivePairing';
import { TelegramInlineAuthForm } from '@/components/telegram/TelegramInlineAuthForm';
import { Badge } from '@/components/ui/badge';
import { Button, buttonVariants } from '@/components/ui/button';
import { ChoiceCard, ChoiceCardGroup } from '@/components/ui/choice-card';
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuSeparator,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { IconBadge } from '@/components/ui/icon-badge';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { SegmentedControl, SegmentedControlItem } from '@/components/ui/segmented-control';
import { AppSelect } from '@/components/ui/select';
import { Switch } from '@/components/ui/switch';
import { errorLabel, json, mutate } from '@/lib/catalog-ui';
import { storageSize } from '@/lib/storage-usage';
import { useLocale } from '@/lib/ui-preferences';
import type { StorageProviderDescriptor } from '@/pages/StorageNetwork/Index';

interface DiscoveredDialogOption {
    peer_kind: string;
    external_chat_id: string;
    title: string;
    username: string | null;
}

interface ProxyOption {
    id: string;
    name: string;
    scheme: string;
    host: string;
    port: number;
    enabled: boolean;
}

interface TelegramConnectionsSnapshot {
    live_auth_enabled?: boolean;
    direct_login_allowed?: boolean;
    connections: TelegramConnectionItem[];
    drives?: TelegramDriveItem[];
}

interface CreateDestinationResponse {
    destination: {
        destination_kind: string;
        chat_id: string;
        bare_id: string;
        title: string;
        bound: boolean;
    };
}

interface TelegramDrivesTabProps {
    telegramProviders: StorageProviderDescriptor[];
    addDialogOpen: boolean;
    onAddDialogOpenChange: (open: boolean) => void;
    onNetworkChanged: () => void;
}

function formatBytesText(raw: string | null): string {
    if (!raw) return '—';
    try {
        const val = BigInt(raw);
        return storageSize(val < 0n ? 0n : val);
    } catch {
        return raw;
    }
}

function isConnectionOnline(conn: TelegramConnectionItem): boolean {
    return conn.state === 'authorized' && !conn.authentication_required && !conn.dc_migration_required;
}

export function TelegramDrivesTab({
    telegramProviders,
    addDialogOpen,
    onAddDialogOpenChange,
    onNetworkChanged,
}: TelegramDrivesTabProps) {
    const t = useAccountText();
    const locale = useLocale();

    const [connections, setConnections] = useState<TelegramConnectionItem[]>([]);
    const [drives, setDrives] = useState<TelegramDriveItem[]>([]);
    const [liveAuthEnabled, setLiveAuthEnabled] = useState(true);
    const [directLoginAllowed, setDirectLoginAllowed] = useState<boolean | undefined>(undefined);
    const [proxies, setProxies] = useState<ProxyOption[]>([]);
    const [loaded, setLoaded] = useState(false);
    const [busyKey, setBusyKey] = useState<string | null>(null);
    const [dialogError, setDialogError] = useState<string | null>(null);

    const [dialogMode, setDialogMode] = useState<'drive' | 'new_account'>('drive');
    const [selectedConnId, setSelectedConnId] = useState('');
    const [driveMode, setDriveMode] = useState<'auto' | 'pick' | 'saved'>('auto');
    const [driveAutoKind, setDriveAutoKind] = useState<'channel' | 'group'>('channel');
    const [driveAutoTitle, setDriveAutoTitle] = useState('');
    const [driveAutoAbout, setDriveAutoAbout] = useState('');
    const [driveSavedLabel, setDriveSavedLabel] = useState('');
    const [driveBotKind, setDriveBotKind] = useState<'channel' | 'group'>('channel');
    const [driveBotChatId, setDriveBotChatId] = useState('');
    const [driveBotLabel, setDriveBotLabel] = useState('');
    const [driveDialogQuery, setDriveDialogQuery] = useState('');
    const [driveMakeDefault, setDriveMakeDefault] = useState(true);
    const [dialogsByConn, setDialogsByConn] = useState<Record<string, DiscoveredDialogOption[]>>({});

    // Inline new Telegram account wizard inside the Add dialog
    const [newAccKind, setNewAccKind] = useState<'personal' | 'bot'>('personal');
    const [newAccLabel, setNewAccLabel] = useState('');
    const [newAccDestKind, setNewAccDestKind] = useState<'channel' | 'group'>('channel');
    const [newAccChatId, setNewAccChatId] = useState('');
    const [newAccProxyId, setNewAccProxyId] = useState('');
    const [createdConn, setCreatedConn] = useState<TelegramConnectionItem | null>(null);

    // Dedicated inline auth dialog for existing offline / pending cards
    const [authDialog, setAuthDialog] = useState<{ connId: string; autoReconnect: boolean } | null>(null);

    const loadConnections = useCallback(async (signal?: AbortSignal) => {
        try {
            const payload = await json<TelegramConnectionsSnapshot>('/account/telegram-connections', { signal });
            if (signal?.aborted) return;
            setConnections(Array.isArray(payload.connections) ? payload.connections : []);
            setDrives(Array.isArray(payload.drives) ? payload.drives : []);
            if (typeof payload.live_auth_enabled === 'boolean') {
                setLiveAuthEnabled(payload.live_auth_enabled);
            }
            if (typeof payload.direct_login_allowed === 'boolean') {
                setDirectLoginAllowed(payload.direct_login_allowed);
            }
            setLoaded(true);
        } catch {
            if (!signal?.aborted) setLoaded(true);
        }
    }, []);

    const loadProxies = useCallback(async () => {
        try {
            const res = await json<{ data: ProxyOption[] }>('/account/proxies');
            setProxies(Array.isArray(res.data) ? res.data : []);
        } catch {
            /* Proxies are optional context for inline creation. */
        }
    }, []);

    useEffect(() => {
        const controller = new AbortController();
        void loadConnections(controller.signal);
        const onChanged = () => {
            void loadConnections();
        };
        window.addEventListener('roxifile:telegram-connections-changed', onChanged);
        return () => {
            controller.abort();
            window.removeEventListener('roxifile:telegram-connections-changed', onChanged);
        };
    }, [loadConnections]);

    useEffect(() => {
        if (addDialogOpen && dialogMode === 'new_account') {
            void loadProxies();
        }
    }, [addDialogOpen, dialogMode, loadProxies]);

    const authorizedConnections = connections.filter(isConnectionOnline);
    const offlineConnections = connections.filter((c) => !isConnectionOnline(c));
    const driveSessionIds = new Set(drives.map((d) => d.session_id));
    const extraConnections = connections.filter((c) => !driveSessionIds.has(c.id));

    const effectiveConn =
        authorizedConnections.find((c) => c.id === selectedConnId) ??
        authorizedConnections.find((c) => c.is_default) ??
        authorizedConnections[0] ??
        null;
    const isPersonal = effectiveConn?.kind === 'personal';

    const managedProviders = telegramProviders.filter((p) => p.provider_kind.toLowerCase() === 'telegram_managed');
    const standardProviders = telegramProviders.filter((p) => p.provider_kind.toLowerCase() === 'telegram');

    const activeAuthConn = authDialog ? (connections.find((c) => c.id === authDialog.connId) ?? null) : null;

    function openAddDialog(options?: { mode?: 'drive' | 'new_account'; connId?: string }) {
        setDialogError(null);
        setDriveAutoTitle('');
        setDriveAutoAbout('');
        setDriveSavedLabel('');
        setDriveBotChatId('');
        setDriveBotLabel('');
        setDriveDialogQuery('');
        setDriveMakeDefault(true);
        setCreatedConn(null);
        setNewAccKind('personal');
        setNewAccLabel('');
        setNewAccDestKind('channel');
        setNewAccChatId('');
        setNewAccProxyId('');
        if (options?.connId) setSelectedConnId(options.connId);
        setDialogMode(options?.mode ?? (authorizedConnections.length > 0 ? 'drive' : 'new_account'));
        onAddDialogOpenChange(true);
    }

    function openInlineAuth(conn: TelegramConnectionItem) {
        setAuthDialog({ connId: conn.id, autoReconnect: conn.state !== 'pending' });
    }

    function notifyChanged() {
        window.dispatchEvent(new Event('roxifile:telegram-connections-changed'));
        onNetworkChanged();
    }

    async function handleSetDefault(driveId: string) {
        setBusyKey(`default-${driveId}`);
        try {
            await mutate(`/account/telegram-drives/${driveId}`, 'PATCH', { is_default: true });
            toast.success(t('Default Telegram Drive updated.', 'درایو پیش‌فرض تلگرام تغییر کرد.'));
            await loadConnections();
            notifyChanged();
        } catch (err) {
            toast.error(errorLabel(err, locale));
        } finally {
            setBusyKey(null);
        }
    }

    async function handleDeleteDrive(drive: TelegramDriveItem) {
        if (
            !window.confirm(
                t(
                    `Remove Telegram Drive "${drive.label}"? Existing Telegram messages will stay intact.`,
                    `درایو تلگرام «${drive.label}» حذف شود؟ پیام‌های تلگرام دست‌نخورده باقی می‌مانند.`,
                ),
            )
        ) {
            return;
        }
        setBusyKey(`delete-${drive.id}`);
        try {
            await mutate(`/account/telegram-drives/${drive.id}`, 'DELETE');
            toast.success(t('Telegram Drive removed.', 'درایو تلگرام حذف شد.'));
            await loadConnections();
            notifyChanged();
        } catch (err) {
            toast.error(errorLabel(err, locale));
        } finally {
            setBusyKey(null);
        }
    }

    async function handleCreateDrive(
        sessionId: string,
        body: {
            label: string;
            destination_kind: 'saved_messages' | 'channel' | 'group';
            destination_chat_id?: string | null;
            destination_title?: string | null;
            is_default: boolean;
        },
    ) {
        setDialogError(null);
        setBusyKey('create-drive');
        try {
            const created = await mutate<TelegramDriveItem>(
                `/account/telegram-connections/${sessionId}/drives`,
                'POST',
                {
                    label: body.label.trim(),
                    destination_kind: body.destination_kind,
                    destination_chat_id:
                        body.destination_kind === 'saved_messages' ? null : (body.destination_chat_id ?? null),
                    destination_title: body.destination_title ?? null,
                    is_default: body.is_default,
                },
            );
            toast.success(t(`Telegram Drive "${created.label}" added.`, `درایو تلگرام «${created.label}» اضافه شد.`));
            onAddDialogOpenChange(false);
            await loadConnections();
            notifyChanged();
        } catch (err) {
            const msg = errorLabel(err, locale);
            setDialogError(msg);
            toast.error(msg);
        } finally {
            setBusyKey(null);
        }
    }

    async function handleAutoCreateDrive(sessionId: string) {
        if (!driveAutoTitle.trim()) return;
        setDialogError(null);
        setBusyKey('auto-create');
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
            const kindLabel =
                res.destination.destination_kind === 'channel' ? t('channel', 'کانال') : t('group', 'گروه');
            toast.success(
                t(
                    `Created private ${kindLabel} "${res.destination.title}" and added it as a Drive.`,
                    `${kindLabel} خصوصی «${res.destination.title}» ساخته شد و به‌عنوان درایو اضافه گردید.`,
                ),
            );
            onAddDialogOpenChange(false);
            await loadConnections();
            notifyChanged();
        } catch (err) {
            const msg = errorLabel(err, locale);
            setDialogError(msg);
            toast.error(msg);
        } finally {
            setBusyKey(null);
        }
    }

    async function handleCreateConnectionInline(event: React.FormEvent) {
        event.preventDefault();
        setDialogError(null);
        setBusyKey('create-connection');
        try {
            const payload: Record<string, unknown> = {
                kind: newAccKind,
                label:
                    newAccLabel.trim() ||
                    (newAccKind === 'bot' ? t('Telegram Bot', 'ربات تلگرام') : t('My Telegram', 'تلگرام من')),
                destination_kind: newAccKind === 'bot' ? newAccDestKind : 'saved_messages',
                is_default: authorizedConnections.length === 0,
            };
            if (newAccKind === 'bot' && newAccChatId.trim()) {
                payload.destination_chat_id = newAccChatId.trim();
            }
            if (newAccProxyId) {
                payload.proxy_ids = [newAccProxyId];
            }
            const created = await mutate<TelegramConnectionItem>('/account/telegram-connections', 'POST', payload);
            setCreatedConn(created);
            toast.success(t('Account created. Complete sign-in below.', 'حساب ساخته شد. ورود را همین‌جا کامل کنید.'));
            await loadConnections();
            notifyChanged();
        } catch (err) {
            const msg = errorLabel(err, locale);
            setDialogError(msg);
            toast.error(msg);
        } finally {
            setBusyKey(null);
        }
    }

    async function handleLoadChats(sessionId: string, query?: string) {
        setDialogError(null);
        setBusyKey('dialogs');
        try {
            const params = new URLSearchParams();
            if (query && query.trim()) params.set('q', query.trim());
            const suffix = params.toString() ? `?${params.toString()}` : '';
            const res = await json<{ data: DiscoveredDialogOption[] }>(
                `/account/telegram-connections/${sessionId}/dialogs${suffix}`,
            );
            setDialogsByConn((prev) => ({ ...prev, [sessionId]: res.data ?? [] }));
        } catch (err) {
            setDialogError(errorLabel(err, locale));
        } finally {
            setBusyKey(null);
        }
    }

    function driveIcon(kind: string) {
        if (kind === 'channel') return Radio;
        if (kind === 'group') return Users;
        return Bookmark;
    }

    function driveKindLabel(kind: string): string {
        if (kind === 'channel') return t('Private channel', 'کانال خصوصی');
        if (kind === 'group') return t('Private group', 'گروه خصوصی');
        return t('Saved Messages', 'پیام‌های ذخیره‌شده');
    }

    function connectionStatusLabel(conn: TelegramConnectionItem): string {
        if (isConnectionOnline(conn)) return t('Online', 'آنلاین');
        if (conn.state === 'pending') return t('Sign-in required', 'نیاز به ورود');
        if (conn.state === 'invalidated') return t('Disconnected', 'قطع‌شده');
        return t('Needs re-auth', 'نیاز به اتصال مجدد');
    }

    const discovered = effectiveConn ? dialogsByConn[effectiveConn.id] : undefined;
    const queryNorm = driveDialogQuery.trim().toLowerCase();
    const filteredChats = (discovered ?? []).filter(
        (chat) =>
            !queryNorm ||
            chat.title.toLowerCase().includes(queryNorm) ||
            chat.external_chat_id.includes(queryNorm) ||
            (chat.username?.toLowerCase().includes(queryNorm) ?? false),
    );

    const enabledProxies = proxies.filter((p) => p.enabled);

    return (
        <div className="space-y-4">
            <section aria-label={t('Telegram Drives', 'درایوهای تلگرام')} className="space-y-3">
                <div className="grid gap-3.5 sm:grid-cols-2 lg:grid-cols-3">
                    {drives.map((drive) => {
                        const conn = connections.find((c) => c.id === drive.session_id) ?? null;
                        const online = conn ? isConnectionOnline(conn) : drive.account_state === 'authorized';
                        const DriveIcon = driveIcon(drive.destination_kind);
                        return (
                            <article
                                key={drive.id}
                                data-telegram-drive-card={drive.id}
                                className="flex min-w-0 flex-col gap-3 rounded-xl border border-border/75 bg-card p-4 shadow-xs"
                            >
                                <div className="flex items-start justify-between gap-2">
                                    <div className="flex min-w-0 items-center gap-2.5">
                                        <IconBadge
                                            icon={DriveIcon}
                                            tone={
                                                !online
                                                    ? 'slate'
                                                    : drive.destination_kind === 'channel'
                                                      ? 'sky'
                                                      : drive.destination_kind === 'group'
                                                        ? 'violet'
                                                        : 'amber'
                                            }
                                            size="sm"
                                        />
                                        <div className="min-w-0">
                                            <h3 className="flex items-center gap-1 truncate text-sm font-semibold">
                                                <span className="truncate">{drive.label}</span>
                                                {drive.is_default && (
                                                    <Star
                                                        aria-label={t('Default', 'پیش‌فرض')}
                                                        className="size-3.5 shrink-0 fill-amber-400 text-amber-500"
                                                    />
                                                )}
                                            </h3>
                                            <p className="truncate text-xs text-muted-foreground">
                                                {drive.account_label || `#${drive.session_id}`} ·{' '}
                                                {driveKindLabel(drive.destination_kind)}
                                            </p>
                                        </div>
                                    </div>
                                    <Badge
                                        variant={online ? 'secondary' : 'outline'}
                                        className={
                                            online
                                                ? 'shrink-0 border-emerald-500/25 bg-emerald-500/12 text-emerald-700 dark:text-emerald-300'
                                                : 'shrink-0 border-amber-500/35 bg-amber-500/10 text-amber-800 dark:text-amber-300'
                                        }
                                    >
                                        {online ? t('Online', 'آنلاین') : t('Offline', 'آفلاین')}
                                    </Badge>
                                </div>

                                <dl className="grid grid-cols-2 gap-2 border-t border-border/60 pt-2 text-xs">
                                    <div>
                                        <dt className="text-muted-foreground">{t('Used', 'مصرف‌شده')}</dt>
                                        <dd dir="ltr" className="font-medium tabular-nums">
                                            {formatBytesText(drive.used_bytes)}
                                        </dd>
                                    </div>
                                    <div>
                                        <dt className="text-muted-foreground">{t('Quota', 'سهمیه')}</dt>
                                        <dd dir="ltr" className="font-medium tabular-nums">
                                            {drive.quota_bytes
                                                ? formatBytesText(drive.quota_bytes)
                                                : t('Account pool', 'مشترک با حساب')}
                                        </dd>
                                    </div>
                                </dl>

                                <div className="mt-auto flex flex-wrap items-center gap-2 border-t border-border/60 pt-2.5">
                                    {!online && conn ? (
                                        <Button
                                            type="button"
                                            size="sm"
                                            className="flex-1 text-xs"
                                            data-telegram-drive-connect={conn.id}
                                            onClick={() => openInlineAuth(conn)}
                                        >
                                            {conn.state === 'pending' ? (
                                                <LogIn className="size-3.5" aria-hidden="true" />
                                            ) : (
                                                <RefreshCw className="size-3.5" aria-hidden="true" />
                                            )}
                                            {conn.state === 'pending'
                                                ? t('Sign in & connect', 'ورود و اتصال')
                                                : t('Reconnect', 'اتصال مجدد')}
                                        </Button>
                                    ) : !drive.is_default ? (
                                        <Button
                                            type="button"
                                            variant="outline"
                                            size="sm"
                                            className="flex-1 text-xs"
                                            disabled={busyKey === `default-${drive.id}`}
                                            onClick={() => void handleSetDefault(drive.id)}
                                        >
                                            <Star className="size-3.5" aria-hidden="true" />
                                            {t('Set default', 'پیش‌فرض')}
                                        </Button>
                                    ) : (
                                        <Link
                                            href="/files"
                                            className={buttonVariants({
                                                variant: 'outline',
                                                size: 'sm',
                                                className: 'flex-1 text-xs',
                                            })}
                                        >
                                            <FolderOpen className="size-3.5" aria-hidden="true" />
                                            {t('Open files', 'باز کردن فایل‌ها')}
                                        </Link>
                                    )}
                                    <DropdownMenu>
                                        <DropdownMenuTrigger
                                            render={
                                                <Button
                                                    type="button"
                                                    variant="ghost"
                                                    size="icon"
                                                    className="size-8 shrink-0"
                                                    aria-label={t('Drive options', 'گزینه‌های درایو')}
                                                />
                                            }
                                        >
                                            <MoreHorizontal className="size-4" aria-hidden="true" />
                                        </DropdownMenuTrigger>
                                        <DropdownMenuContent align="end">
                                            {conn && (
                                                <DropdownMenuItem onSelect={() => openInlineAuth(conn)}>
                                                    <RefreshCw className="size-3.5" aria-hidden="true" />
                                                    {t('Reconnect here', 'اتصال مجدد همین‌جا')}
                                                </DropdownMenuItem>
                                            )}
                                            <DropdownMenuItem render={<Link href="/account?section=connections" />}>
                                                <Settings2 className="size-3.5" aria-hidden="true" />
                                                {t('Account settings', 'تنظیمات حساب')}
                                            </DropdownMenuItem>
                                            <DropdownMenuSeparator />
                                            <DropdownMenuItem
                                                variant="destructive"
                                                disabled={busyKey === `delete-${drive.id}`}
                                                onSelect={() => void handleDeleteDrive(drive)}
                                            >
                                                <Trash2 className="size-3.5" aria-hidden="true" />
                                                {t('Remove drive', 'حذف درایو')}
                                            </DropdownMenuItem>
                                        </DropdownMenuContent>
                                    </DropdownMenu>
                                </div>
                            </article>
                        );
                    })}

                    {extraConnections.map((conn) => {
                        const online = isConnectionOnline(conn);
                        const isBot = conn.kind === 'bot';
                        return (
                            <article
                                key={`conn-${conn.id}`}
                                data-telegram-connection-card={conn.id}
                                className="flex min-w-0 flex-col gap-3 rounded-xl border border-border/75 bg-card p-4 shadow-xs"
                            >
                                <div className="flex items-start justify-between gap-2">
                                    <div className="flex min-w-0 items-center gap-2.5">
                                        <IconBadge
                                            icon={isBot ? Bot : UserRound}
                                            tone={!online ? 'slate' : isBot ? 'violet' : 'sky'}
                                            size="sm"
                                        />
                                        <div className="min-w-0">
                                            <h3 className="flex items-center gap-1 truncate text-sm font-semibold">
                                                <span className="truncate">
                                                    {conn.label ||
                                                        (isBot
                                                            ? t('Bot account', 'ربات تلگرام')
                                                            : t('Personal account', 'حساب شخصی'))}
                                                </span>
                                                {conn.is_default && (
                                                    <Star
                                                        aria-label={t('Default', 'پیش‌فرض')}
                                                        className="size-3.5 shrink-0 fill-amber-400 text-amber-500"
                                                    />
                                                )}
                                            </h3>
                                            <p className="truncate text-xs text-muted-foreground">
                                                {isBot ? t('Bot', 'ربات') : t('Personal', 'شخصی')} · #{conn.id}
                                            </p>
                                        </div>
                                    </div>
                                    <Badge
                                        variant={online ? 'secondary' : 'outline'}
                                        className={
                                            online
                                                ? 'shrink-0 border-emerald-500/25 bg-emerald-500/12 text-emerald-700 dark:text-emerald-300'
                                                : 'shrink-0 border-amber-500/35 bg-amber-500/10 text-amber-800 dark:text-amber-300'
                                        }
                                    >
                                        {connectionStatusLabel(conn)}
                                    </Badge>
                                </div>

                                <p className="border-t border-border/60 pt-2 text-xs text-muted-foreground">
                                    {online
                                        ? t(
                                              'Account is connected. Add a private channel, group, or Saved Messages Drive.',
                                              'حساب متصل است؛ می‌توانید کانال یا گروه خصوصی یا پیام‌های ذخیره‌شده اضافه کنید.',
                                          )
                                        : t(
                                              'Sign in or reconnect directly here without leaving this page.',
                                              'بدون رفتن به تنظیمات حساب، همین‌جا وارد شوید و دوباره متصل کنید.',
                                          )}
                                </p>

                                <div className="mt-auto flex flex-wrap items-center gap-2 border-t border-border/60 pt-2.5">
                                    {!online ? (
                                        <Button
                                            type="button"
                                            size="sm"
                                            className="flex-1 text-xs"
                                            data-telegram-drive-connect={conn.id}
                                            onClick={() => openInlineAuth(conn)}
                                        >
                                            {conn.state === 'pending' ? (
                                                <LogIn className="size-3.5" aria-hidden="true" />
                                            ) : (
                                                <RefreshCw className="size-3.5" aria-hidden="true" />
                                            )}
                                            {conn.state === 'pending'
                                                ? t('Sign in & connect', 'ورود و اتصال')
                                                : t('Reconnect', 'اتصال مجدد')}
                                        </Button>
                                    ) : (
                                        <Button
                                            type="button"
                                            variant="outline"
                                            size="sm"
                                            className="flex-1 text-xs"
                                            onClick={() => openAddDialog({ mode: 'drive', connId: conn.id })}
                                        >
                                            <Plus className="size-3.5" aria-hidden="true" />
                                            {t('Add Drive', 'افزودن درایو')}
                                        </Button>
                                    )}
                                    <Link
                                        href="/account?section=connections"
                                        className={buttonVariants({
                                            variant: 'ghost',
                                            size: 'icon',
                                            className: 'size-8 shrink-0',
                                        })}
                                        aria-label={t('Account settings', 'تنظیمات حساب')}
                                    >
                                        <Settings2 className="size-4" aria-hidden="true" />
                                    </Link>
                                </div>
                            </article>
                        );
                    })}

                    {drives.length === 0 &&
                        connections.length === 0 &&
                        standardProviders.map((provider) => (
                            <article
                                key={provider.id}
                                className="flex min-w-0 flex-col gap-3 rounded-xl border border-border/75 bg-card p-4 shadow-xs"
                            >
                                <div className="flex items-start justify-between gap-2">
                                    <div className="flex min-w-0 items-center gap-2.5">
                                        <IconBadge icon={Cloud} tone={provider.online ? 'sky' : 'slate'} size="sm" />
                                        <div className="min-w-0">
                                            <h3 className="truncate text-sm font-semibold">{provider.name}</h3>
                                            <p className="text-xs text-muted-foreground">
                                                {t('Telegram Cloud', 'فضای ابری تلگرام')}
                                            </p>
                                        </div>
                                    </div>
                                    <Badge
                                        variant={provider.online ? 'secondary' : 'outline'}
                                        className={
                                            provider.online
                                                ? 'shrink-0 border-emerald-500/25 bg-emerald-500/12 text-emerald-700 dark:text-emerald-300'
                                                : 'shrink-0'
                                        }
                                    >
                                        {provider.online ? t('Online', 'آنلاین') : t('Offline', 'آفلاین')}
                                    </Badge>
                                </div>
                                <dl className="grid grid-cols-2 gap-2 border-t border-border/60 pt-2 text-xs">
                                    <div>
                                        <dt className="text-muted-foreground">{t('Free', 'فضای آزاد')}</dt>
                                        <dd dir="ltr" className="font-medium tabular-nums">
                                            {formatBytesText(provider.free_bytes)}
                                        </dd>
                                    </div>
                                    <div>
                                        <dt className="text-muted-foreground">{t('Capacity', 'ظرفیت کل')}</dt>
                                        <dd dir="ltr" className="font-medium tabular-nums">
                                            {formatBytesText(provider.total_bytes)}
                                        </dd>
                                    </div>
                                </dl>
                                <div className="mt-auto flex items-center gap-2 border-t border-border/60 pt-2.5">
                                    <Button
                                        type="button"
                                        size="sm"
                                        className="flex-1 text-xs"
                                        onClick={() => openAddDialog({ mode: 'new_account' })}
                                    >
                                        <LogIn className="size-3.5" aria-hidden="true" />
                                        {t('Connect Telegram', 'اتصال حساب تلگرام')}
                                    </Button>
                                </div>
                            </article>
                        ))}

                    {managedProviders.map((provider) => (
                        <article
                            key={provider.id}
                            className="flex min-w-0 flex-col gap-3 rounded-xl border border-border/75 bg-card p-4 shadow-xs"
                        >
                            <div className="flex items-start justify-between gap-2">
                                <div className="flex min-w-0 items-center gap-2.5">
                                    <IconBadge icon={Zap} tone={provider.online ? 'teal' : 'slate'} size="sm" />
                                    <div className="min-w-0">
                                        <h3 className="truncate text-sm font-semibold">{provider.name}</h3>
                                        <p className="text-xs text-muted-foreground">
                                            {t('Managed Telegram Drive', 'درایو مدیریت‌شده تلگرام')}
                                        </p>
                                    </div>
                                </div>
                                <Badge
                                    variant={provider.online ? 'secondary' : 'outline'}
                                    className={
                                        provider.online
                                            ? 'shrink-0 border-emerald-500/25 bg-emerald-500/12 text-emerald-700 dark:text-emerald-300'
                                            : 'shrink-0'
                                    }
                                >
                                    {provider.online ? t('Online', 'آنلاین') : t('Offline', 'آفلاین')}
                                </Badge>
                            </div>
                            <dl className="grid grid-cols-2 gap-2 border-t border-border/60 pt-2 text-xs">
                                <div>
                                    <dt className="text-muted-foreground">{t('Free', 'فضای آزاد')}</dt>
                                    <dd dir="ltr" className="font-medium tabular-nums">
                                        {formatBytesText(provider.free_bytes)}
                                    </dd>
                                </div>
                                <div>
                                    <dt className="text-muted-foreground">{t('Capacity', 'ظرفیت کل')}</dt>
                                    <dd dir="ltr" className="font-medium tabular-nums">
                                        {formatBytesText(provider.total_bytes)}
                                    </dd>
                                </div>
                            </dl>
                            <div className="mt-auto flex items-center gap-2 border-t border-border/60 pt-2.5">
                                <Link
                                    href="/files"
                                    className={buttonVariants({
                                        variant: 'outline',
                                        size: 'sm',
                                        className: 'flex-1 text-xs',
                                    })}
                                >
                                    <FolderOpen className="size-3.5" aria-hidden="true" />
                                    {t('Open files', 'باز کردن فایل‌ها')}
                                </Link>
                            </div>
                        </article>
                    ))}

                    <button
                        type="button"
                        data-add-telegram-drive-slot
                        onClick={() => openAddDialog()}
                        className="flex min-h-44 flex-col items-center justify-center gap-2 rounded-xl border-2 border-dashed border-border/85 bg-muted/15 p-6 text-center transition-colors hover:border-primary/50 hover:bg-primary/5 focus-visible:outline-2 focus-visible:outline-ring"
                    >
                        <span className="flex size-10 items-center justify-center rounded-full border border-primary/30 bg-primary/10 text-primary">
                            <Plus className="size-5" aria-hidden="true" />
                        </span>
                        <span className="text-sm font-semibold text-foreground">
                            {t('Add Telegram Drive', 'افزودن درایو تلگرام جدید')}
                        </span>
                        <span className="max-w-56 text-xs text-muted-foreground">
                            {t(
                                'Connect a Telegram account or add a private channel, group, or Saved Messages right here.',
                                'اتصال حساب تلگرام یا افزودن کانال، گروه خصوصی و پیام‌های ذخیره‌شده همین‌جا',
                            )}
                        </span>
                    </button>
                </div>
            </section>

            {/* Dedicated inline connect/reconnect modal for existing cards */}
            <Dialog
                open={authDialog !== null && activeAuthConn !== null}
                onOpenChange={(next) => {
                    if (!next) setAuthDialog(null);
                }}
            >
                <DialogContent
                    data-telegram-inline-auth-dialog
                    dir={locale === 'fa' ? 'rtl' : 'ltr'}
                    lang={locale}
                    className="max-h-[90dvh] overflow-y-auto sm:max-w-md"
                >
                    <DialogHeader className="text-start">
                        <DialogTitle className="flex items-center gap-2">
                            <IconBadge icon={activeAuthConn?.kind === 'bot' ? Bot : UserRound} tone="sky" size="sm" />
                            {activeAuthConn?.label || t('Connect Telegram', 'اتصال حساب تلگرام')}
                        </DialogTitle>
                        <DialogDescription>
                            {t(
                                'Sign in or reconnect this Telegram connection right here without going to Account settings.',
                                'بدون رفتن به تنظیمات حساب، همین‌جا وارد شوید و این اتصال را برقرار کنید.',
                            )}
                        </DialogDescription>
                    </DialogHeader>
                    {activeAuthConn && (
                        <TelegramInlineAuthForm
                            connection={activeAuthConn}
                            liveAuthEnabled={liveAuthEnabled}
                            locale={locale}
                            autoReconnect={authDialog?.autoReconnect}
                            onConnectionUpdated={async () => {
                                await loadConnections();
                                notifyChanged();
                            }}
                            onAuthorized={async () => {
                                setAuthDialog(null);
                                await loadConnections();
                                notifyChanged();
                            }}
                        />
                    )}
                </DialogContent>
            </Dialog>

            {/* Add Telegram Drive or connect a brand-new Telegram account inline */}
            <Dialog
                open={addDialogOpen}
                onOpenChange={(next) => {
                    if (!next) {
                        setDialogError(null);
                        setCreatedConn(null);
                    }
                    onAddDialogOpenChange(next);
                }}
            >
                <DialogContent
                    data-add-telegram-drive-dialog
                    dir={locale === 'fa' ? 'rtl' : 'ltr'}
                    lang={locale}
                    className="max-h-[90dvh] overflow-y-auto sm:max-w-xl"
                >
                    <DialogHeader className="text-start">
                        <DialogTitle className="flex items-center gap-2">
                            <IconBadge icon={HardDrive} tone="sky" size="sm" />
                            {dialogMode === 'new_account'
                                ? t('Connect Telegram account', 'اتصال حساب تلگرام')
                                : t('Add Telegram Drive', 'افزودن درایو تلگرام')}
                        </DialogTitle>
                        <DialogDescription>
                            {dialogMode === 'new_account'
                                ? t(
                                      'Create and sign in to a Telegram account right here — no need to leave this page.',
                                      'همین‌جا یک حساب تلگرام بسازید و متصل کنید — نیازی به رفتن به پنل تنظیمات نیست.',
                                  )
                                : t(
                                      'Create a private channel/group or bind an existing Telegram destination as a storage Drive.',
                                      'یک کانال یا گروه خصوصی بسازید یا یکی از مقصدهای تلگرام را به‌عنوان درایو متصل کنید.',
                                  )}
                        </DialogDescription>
                    </DialogHeader>

                    <SegmentedControl
                        aria-label={t('Telegram setup mode', 'حالت افزودن')}
                        value={dialogMode}
                        className="w-full"
                        onValueChange={(next) => {
                            if (next === 'drive' || next === 'new_account') {
                                setDialogError(null);
                                setCreatedConn(null);
                                setDialogMode(next);
                            }
                        }}
                    >
                        <SegmentedControlItem value="drive" className="flex-1 text-xs" data-tg-dialog-mode="drive">
                            {t('Add Drive', 'افزودن درایو')}
                        </SegmentedControlItem>
                        <SegmentedControlItem
                            value="new_account"
                            className="flex-1 text-xs"
                            data-tg-dialog-mode="new_account"
                        >
                            {t('Connect new account', 'اتصال اکانت جدید')}
                        </SegmentedControlItem>
                    </SegmentedControl>

                    {dialogError && (
                        <p
                            role="alert"
                            className="rounded-lg border border-destructive/40 bg-destructive/10 px-3 py-2 text-xs text-danger-text"
                        >
                            {dialogError}
                        </p>
                    )}

                    {dialogMode === 'new_account' ? (
                        createdConn ? (
                            <div className="space-y-3">
                                <div className="flex items-center justify-between gap-2 rounded-lg border bg-muted/30 px-3 py-2 text-xs">
                                    <span className="font-medium">
                                        {createdConn.label}{' '}
                                        <span className="text-muted-foreground">#{createdConn.id}</span>
                                    </span>
                                    <Badge variant="outline">{createdConn.state}</Badge>
                                </div>
                                <TelegramInlineAuthForm
                                    connection={createdConn}
                                    liveAuthEnabled={liveAuthEnabled}
                                    locale={locale}
                                    onConnectionUpdated={async () => {
                                        await loadConnections();
                                        notifyChanged();
                                    }}
                                    onAuthorized={async () => {
                                        const newId = createdConn.id;
                                        setCreatedConn(null);
                                        setSelectedConnId(newId);
                                        setDialogMode('drive');
                                        await loadConnections();
                                        notifyChanged();
                                    }}
                                />
                            </div>
                        ) : (
                            <form onSubmit={(e) => void handleCreateConnectionInline(e)} className="space-y-4">
                                {offlineConnections.length > 0 && (
                                    <div className="space-y-2 rounded-xl border border-amber-500/30 bg-amber-500/10 p-3 text-xs">
                                        <p className="font-medium text-foreground">
                                            {t(
                                                'You already have an offline account — reconnect it directly instead of creating a duplicate:',
                                                'یک حساب آفلاین دارید؛ می‌توانید به‌جای ساخت حساب جدید، همین الان دوباره متصلش کنید:',
                                            )}
                                        </p>
                                        <div className="flex flex-wrap gap-1.5">
                                            {offlineConnections.map((conn) => (
                                                <Button
                                                    key={conn.id}
                                                    type="button"
                                                    size="sm"
                                                    variant="outline"
                                                    className="h-7 bg-background text-xs"
                                                    onClick={() => {
                                                        onAddDialogOpenChange(false);
                                                        openInlineAuth(conn);
                                                    }}
                                                >
                                                    <RefreshCw className="size-3" aria-hidden="true" />
                                                    {conn.label || `#${conn.id}`}
                                                </Button>
                                            ))}
                                        </div>
                                    </div>
                                )}

                                <ChoiceCardGroup label={t('Account type', 'نوع اکانت')} columns={2}>
                                    <ChoiceCard
                                        selected={newAccKind === 'personal'}
                                        onSelect={() => setNewAccKind('personal')}
                                        title={t('Personal account', 'حساب شخصی')}
                                        description={t('Phone code or login link', 'کد پیامکی یا لینک ورود')}
                                        icon={UserRound}
                                        tone="sky"
                                    />
                                    <ChoiceCard
                                        selected={newAccKind === 'bot'}
                                        onSelect={() => setNewAccKind('bot')}
                                        title={t('Telegram Bot', 'ربات تلگرام')}
                                        description={t('Using @BotFather token', 'با توکن @BotFather')}
                                        icon={Bot}
                                        tone="violet"
                                    />
                                </ChoiceCardGroup>

                                <div className="space-y-1">
                                    <Label htmlFor="sn-tg-new-label" className="text-xs">
                                        {t('Account name (optional)', 'نام حساب (اختیاری)')}
                                    </Label>
                                    <Input
                                        id="sn-tg-new-label"
                                        value={newAccLabel}
                                        onChange={(e) => setNewAccLabel(e.target.value)}
                                        placeholder={t('e.g. Main Telegram', 'مثلاً تلگرام اصلی')}
                                        maxLength={120}
                                    />
                                </div>

                                {newAccKind === 'bot' && (
                                    <div className="grid gap-3 sm:grid-cols-2">
                                        <div className="space-y-1">
                                            <Label htmlFor="sn-tg-new-bot-kind" className="text-xs">
                                                {t('Initial destination', 'مقصد اولیه')}
                                            </Label>
                                            <AppSelect
                                                id="sn-tg-new-bot-kind"
                                                aria-label={t('Initial destination', 'مقصد اولیه')}
                                                value={newAccDestKind}
                                                onValueChange={(v) => setNewAccDestKind(v as 'channel' | 'group')}
                                                options={[
                                                    { value: 'channel', label: t('Private channel', 'کانال خصوصی') },
                                                    { value: 'group', label: t('Private group', 'گروه خصوصی') },
                                                ]}
                                            />
                                        </div>
                                        <div className="space-y-1">
                                            <Label htmlFor="sn-tg-new-chat-id" className="text-xs">
                                                {t('Target chat ID', 'شناسه عددی چت')}
                                            </Label>
                                            <Input
                                                id="sn-tg-new-chat-id"
                                                dir="ltr"
                                                value={newAccChatId}
                                                onChange={(e) => setNewAccChatId(e.target.value)}
                                                placeholder="-1001234567890"
                                            />
                                        </div>
                                    </div>
                                )}

                                {enabledProxies.length > 0 ? (
                                    <div className="space-y-1">
                                        <Label htmlFor="sn-tg-new-proxy" className="text-xs">
                                            {t('Proxy (optional)', 'پروکسی (اختیاری)')}
                                        </Label>
                                        <AppSelect
                                            id="sn-tg-new-proxy"
                                            aria-label={t('Proxy (optional)', 'پروکسی (اختیاری)')}
                                            value={newAccProxyId}
                                            onValueChange={setNewAccProxyId}
                                            options={[
                                                ...(directLoginAllowed === false
                                                    ? []
                                                    : [{ value: '', label: t('Direct connection', 'اتصال مستقیم') }]),
                                                ...enabledProxies.map((p) => ({
                                                    value: p.id,
                                                    label: `${p.name} (${p.scheme}://${p.host}:${p.port})`,
                                                })),
                                            ]}
                                        />
                                    </div>
                                ) : (
                                    directLoginAllowed === false && (
                                        <p className="text-xs text-amber-700 dark:text-amber-300">
                                            {t(
                                                'Direct Telegram login is disabled on this server. Add a proxy first in Account → Proxies.',
                                                'اتصال مستقیم تلگرام روی این سرور غیرفعال است؛ ابتدا یک پروکسی ثبت کنید.',
                                            )}{' '}
                                            <Link href="/account?section=proxies" className="font-medium underline">
                                                {t('Open Proxies', 'مدیریت پروکسی')}
                                            </Link>
                                        </p>
                                    )
                                )}

                                <div className="flex flex-wrap items-center justify-between gap-2 border-t border-border/60 pt-2.5">
                                    <button
                                        type="button"
                                        onClick={() => {
                                            onAddDialogOpenChange(false);
                                            const el = document.querySelector('[aria-labelledby="quick-drive-title"]');
                                            el?.scrollIntoView({ behavior: 'smooth', block: 'center' });
                                        }}
                                        className="text-xs font-medium text-primary hover:underline"
                                    >
                                        {t('Use Quick Drive (no sign-in)', 'استفاده از درایو سریع بدون ورود')}
                                    </button>
                                    <div className="flex gap-2">
                                        <Button
                                            type="button"
                                            variant="ghost"
                                            size="sm"
                                            onClick={() => onAddDialogOpenChange(false)}
                                        >
                                            {t('Cancel', 'انصراف')}
                                        </Button>
                                        <Button
                                            type="submit"
                                            size="sm"
                                            loading={busyKey === 'create-connection'}
                                            data-tg-inline-create-submit
                                        >
                                            <Plus className="size-3.5" aria-hidden="true" />
                                            {t('Continue to sign in', 'ادامه به ورود تلگرام')}
                                        </Button>
                                    </div>
                                </div>
                            </form>
                        )
                    ) : effectiveConn ? (
                        <div className="space-y-4">
                            {authorizedConnections.length > 1 && (
                                <div className="space-y-1">
                                    <Label htmlFor="mesh-tg-conn-select" className="text-xs">
                                        {t('Telegram account', 'حساب تلگرام')}
                                    </Label>
                                    <AppSelect
                                        id="mesh-tg-conn-select"
                                        aria-label={t('Telegram account', 'حساب تلگرام')}
                                        value={effectiveConn.id}
                                        onValueChange={(value) => {
                                            setSelectedConnId(value);
                                            setDialogError(null);
                                        }}
                                        options={authorizedConnections.map((c) => ({
                                            value: c.id,
                                            label: `${c.label || (c.kind === 'bot' ? t('Bot account', 'ربات') : t('Personal account', 'حساب شخصی'))} (#${c.id})`,
                                        }))}
                                    />
                                </div>
                            )}

                            {isPersonal ? (
                                <div className="space-y-4">
                                    <SegmentedControl
                                        aria-label={t('Drive source', 'منبع درایو')}
                                        value={driveMode}
                                        className="w-full"
                                        onValueChange={(value) => {
                                            if (value === 'auto' || value === 'pick' || value === 'saved') {
                                                setDriveMode(value);
                                            }
                                        }}
                                    >
                                        <SegmentedControlItem
                                            value="auto"
                                            className="flex-1 px-1.5 py-1.5 text-xs"
                                            data-tg-drive-mode="auto"
                                        >
                                            {t('Create new', 'ساخت جدید')}
                                        </SegmentedControlItem>
                                        <SegmentedControlItem
                                            value="pick"
                                            className="flex-1 px-1.5 py-1.5 text-xs"
                                            data-tg-drive-mode="pick"
                                        >
                                            {t('Existing chat', 'چت موجود')}
                                        </SegmentedControlItem>
                                        <SegmentedControlItem
                                            value="saved"
                                            className="flex-1 px-1.5 py-1.5 text-xs"
                                            data-tg-drive-mode="saved"
                                        >
                                            {t('Saved Messages', 'پیام‌های ذخیره‌شده')}
                                        </SegmentedControlItem>
                                    </SegmentedControl>

                                    {driveMode === 'auto' && (
                                        <div className="space-y-3">
                                            <div className="flex flex-wrap gap-2">
                                                <Button
                                                    type="button"
                                                    size="sm"
                                                    className="flex-1 gap-1 text-xs"
                                                    variant={driveAutoKind === 'channel' ? 'default' : 'outline'}
                                                    onClick={() => setDriveAutoKind('channel')}
                                                >
                                                    <Radio className="size-3.5" aria-hidden="true" />
                                                    {t('Private channel', 'کانال خصوصی')}
                                                </Button>
                                                <Button
                                                    type="button"
                                                    size="sm"
                                                    className="flex-1 gap-1 text-xs"
                                                    variant={driveAutoKind === 'group' ? 'default' : 'outline'}
                                                    onClick={() => setDriveAutoKind('group')}
                                                >
                                                    <Users className="size-3.5" aria-hidden="true" />
                                                    {t('Private group', 'گروه خصوصی')}
                                                </Button>
                                            </div>
                                            <div className="grid gap-3 sm:grid-cols-2">
                                                <div className="space-y-1">
                                                    <Label htmlFor="sn-tg-auto-title" className="text-xs">
                                                        {t('Drive title', 'عنوان درایو')}
                                                    </Label>
                                                    <Input
                                                        id="sn-tg-auto-title"
                                                        value={driveAutoTitle}
                                                        onChange={(e) => setDriveAutoTitle(e.target.value)}
                                                        placeholder={t('e.g. Archive Drive', 'مثلاً آرشیو شخصی')}
                                                        maxLength={128}
                                                        required
                                                    />
                                                </div>
                                                <div className="space-y-1">
                                                    <Label htmlFor="sn-tg-auto-about" className="text-xs">
                                                        {t('Description (optional)', 'توضیحات (اختیاری)')}
                                                    </Label>
                                                    <Input
                                                        id="sn-tg-auto-about"
                                                        value={driveAutoAbout}
                                                        onChange={(e) => setDriveAutoAbout(e.target.value)}
                                                        maxLength={255}
                                                    />
                                                </div>
                                            </div>
                                            <div className="flex items-center justify-between gap-3 rounded-xl border border-border/75 bg-muted/20 px-3 py-2">
                                                <span className="text-xs font-medium">
                                                    {t(
                                                        'Set as default upload Drive',
                                                        'تنظیم به‌عنوان درایو پیش‌فرض آپلود',
                                                    )}
                                                </span>
                                                <Switch
                                                    checked={driveMakeDefault}
                                                    onCheckedChange={(v) => setDriveMakeDefault(Boolean(v))}
                                                    aria-label={t(
                                                        'Set as default upload Drive',
                                                        'تنظیم به‌عنوان درایو پیش‌فرض آپلود',
                                                    )}
                                                />
                                            </div>
                                            <div className="flex justify-end">
                                                <Button
                                                    type="button"
                                                    size="sm"
                                                    loading={busyKey === 'auto-create'}
                                                    disabled={!driveAutoTitle.trim()}
                                                    onClick={() => void handleAutoCreateDrive(effectiveConn.id)}
                                                >
                                                    <Sparkles className="size-3.5" aria-hidden="true" />
                                                    {driveAutoKind === 'channel'
                                                        ? t('Create channel & add Drive', 'ساخت کانال و افزودن درایو')
                                                        : t('Create group & add Drive', 'ساخت گروه و افزودن درایو')}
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
                                                    loading={busyKey === 'dialogs'}
                                                    onClick={() => void handleLoadChats(effectiveConn.id)}
                                                >
                                                    <FolderSearch className="size-3.5" aria-hidden="true" />
                                                    {discovered
                                                        ? t('Refresh chats', 'به‌روزرسانی چت‌ها')
                                                        : t('Load my Telegram chats', 'دریافت چت‌های من')}
                                                </Button>
                                                {discovered && (
                                                    <div className="flex flex-wrap items-center gap-1.5">
                                                        <Input
                                                            value={driveDialogQuery}
                                                            onChange={(e) => setDriveDialogQuery(e.target.value)}
                                                            placeholder={t('Filter…', 'فیلتر…')}
                                                            className="h-8 w-40"
                                                        />
                                                        {driveDialogQuery.trim() && (
                                                            <Button
                                                                type="button"
                                                                size="sm"
                                                                variant="secondary"
                                                                disabled={busyKey === 'dialogs'}
                                                                onClick={() =>
                                                                    void handleLoadChats(
                                                                        effectiveConn.id,
                                                                        driveDialogQuery,
                                                                    )
                                                                }
                                                            >
                                                                {t('Search', 'جست‌وجو')}
                                                            </Button>
                                                        )}
                                                    </div>
                                                )}
                                            </div>
                                            {discovered ? (
                                                filteredChats.length === 0 ? (
                                                    <p className="text-xs text-muted-foreground">
                                                        {t(
                                                            'No matching channels or groups found.',
                                                            'کانال یا گروهی پیدا نشد.',
                                                        )}
                                                    </p>
                                                ) : (
                                                    <div className="grid max-h-56 gap-2 overflow-y-auto sm:grid-cols-2">
                                                        {filteredChats.map((chat) => (
                                                            <button
                                                                key={chat.external_chat_id}
                                                                type="button"
                                                                disabled={busyKey === 'create-drive'}
                                                                onClick={() =>
                                                                    void handleCreateDrive(effectiveConn.id, {
                                                                        label: chat.title,
                                                                        destination_kind:
                                                                            chat.peer_kind === 'chat'
                                                                                ? 'group'
                                                                                : 'channel',
                                                                        destination_chat_id: chat.external_chat_id,
                                                                        destination_title: chat.title,
                                                                        is_default: driveMakeDefault,
                                                                    })
                                                                }
                                                                className="flex cursor-pointer items-center justify-between gap-2 rounded-xl border border-border/75 bg-background px-3 py-2 text-start text-xs hover:border-primary/50 hover:bg-accent/40"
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
                                                        ))}
                                                    </div>
                                                )
                                            ) : (
                                                <p className="text-xs text-muted-foreground">
                                                    {t(
                                                        'Load your chats above to bind an existing channel or group.',
                                                        'برای انتخاب کانال یا گروه موجود، دکمه بالا را بزنید.',
                                                    )}
                                                </p>
                                            )}
                                        </div>
                                    )}

                                    {driveMode === 'saved' && (
                                        <form
                                            onSubmit={(e) => {
                                                e.preventDefault();
                                                void handleCreateDrive(effectiveConn.id, {
                                                    label:
                                                        driveSavedLabel.trim() ||
                                                        t('Saved Messages', 'پیام‌های ذخیره‌شده'),
                                                    destination_kind: 'saved_messages',
                                                    is_default: driveMakeDefault,
                                                });
                                            }}
                                            className="space-y-3"
                                        >
                                            <div className="space-y-1">
                                                <Label htmlFor="sn-tg-saved-label" className="text-xs">
                                                    {t('Drive name (optional)', 'نام نمایشی درایو (اختیاری)')}
                                                </Label>
                                                <Input
                                                    id="sn-tg-saved-label"
                                                    value={driveSavedLabel}
                                                    onChange={(e) => setDriveSavedLabel(e.target.value)}
                                                    placeholder={t('Saved Messages', 'پیام‌های ذخیره‌شده')}
                                                    maxLength={120}
                                                />
                                            </div>
                                            <div className="flex items-center justify-between gap-3 rounded-xl border border-border/75 bg-muted/20 px-3 py-2">
                                                <span className="text-xs font-medium">
                                                    {t(
                                                        'Set as default upload Drive',
                                                        'تنظیم به‌عنوان درایو پیش‌فرض آپلود',
                                                    )}
                                                </span>
                                                <Switch
                                                    checked={driveMakeDefault}
                                                    onCheckedChange={(v) => setDriveMakeDefault(Boolean(v))}
                                                    aria-label={t(
                                                        'Set as default upload Drive',
                                                        'تنظیم به‌عنوان درایو پیش‌فرض آپلود',
                                                    )}
                                                />
                                            </div>
                                            <div className="flex justify-end">
                                                <Button type="submit" size="sm" loading={busyKey === 'create-drive'}>
                                                    <Bookmark className="size-3.5" aria-hidden="true" />
                                                    {t('Add Saved Messages Drive', 'افزودن پیام‌های ذخیره‌شده')}
                                                </Button>
                                            </div>
                                        </form>
                                    )}
                                </div>
                            ) : (
                                <form
                                    onSubmit={(e) => {
                                        e.preventDefault();
                                        void handleCreateDrive(effectiveConn.id, {
                                            label: driveBotLabel.trim() || `${driveBotKind} ${driveBotChatId}`,
                                            destination_kind: driveBotKind,
                                            destination_chat_id: driveBotChatId.trim(),
                                            is_default: driveMakeDefault,
                                        });
                                    }}
                                    className="space-y-3"
                                >
                                    <div className="grid gap-3 sm:grid-cols-2">
                                        <div className="space-y-1">
                                            <Label htmlFor="sn-tg-bot-label" className="text-xs">
                                                {t('Drive name', 'نام درایو')}
                                            </Label>
                                            <Input
                                                id="sn-tg-bot-label"
                                                value={driveBotLabel}
                                                onChange={(e) => setDriveBotLabel(e.target.value)}
                                                placeholder={t('Archive Bot Channel', 'مثلاً کانال آرشیو')}
                                                maxLength={120}
                                                required
                                            />
                                        </div>
                                        <div className="space-y-1">
                                            <Label htmlFor="sn-tg-bot-kind" className="text-xs">
                                                {t('Kind', 'نوع مقصد')}
                                            </Label>
                                            <AppSelect
                                                id="sn-tg-bot-kind"
                                                aria-label={t('Kind', 'نوع مقصد')}
                                                value={driveBotKind}
                                                onValueChange={(v) => setDriveBotKind(v as 'channel' | 'group')}
                                                options={[
                                                    { value: 'channel', label: t('Private channel', 'کانال خصوصی') },
                                                    { value: 'group', label: t('Private group', 'گروه خصوصی') },
                                                ]}
                                            />
                                        </div>
                                    </div>
                                    <div className="space-y-1">
                                        <Label htmlFor="sn-tg-bot-chat-id" className="text-xs">
                                            {t('Target chat ID', 'شناسه عددی چت')}
                                        </Label>
                                        <Input
                                            id="sn-tg-bot-chat-id"
                                            dir="ltr"
                                            value={driveBotChatId}
                                            onChange={(e) => setDriveBotChatId(e.target.value)}
                                            placeholder="-1001234567890"
                                            required
                                        />
                                    </div>
                                    <div className="flex justify-end">
                                        <Button type="submit" size="sm" loading={busyKey === 'create-drive'}>
                                            <Bot className="size-3.5" aria-hidden="true" />
                                            {t('Add Bot Drive', 'افزودن درایو ربات')}
                                        </Button>
                                    </div>
                                </form>
                            )}

                            <div className="flex justify-end border-t border-border/60 pt-2.5">
                                <Button
                                    type="button"
                                    variant="outline"
                                    size="sm"
                                    onClick={() => onAddDialogOpenChange(false)}
                                >
                                    {t('Cancel', 'انصراف')}
                                </Button>
                            </div>
                        </div>
                    ) : (
                        <div className="space-y-3">
                            {!loaded ? (
                                <p className="text-xs text-muted-foreground">
                                    {t('Loading Telegram accounts…', 'در حال بررسی حساب‌های تلگرام…')}
                                </p>
                            ) : (
                                <div className="space-y-3 rounded-xl border border-dashed bg-muted/20 p-4 text-center text-xs">
                                    <p className="text-muted-foreground">
                                        {t(
                                            'No authorized Telegram account yet. Connect one inline or use Quick Drive below.',
                                            'هنوز حساب تلگرام متصلی ندارید. می‌توانید همین‌جا یک حساب جدید متصل کنید یا از درایو سریع استفاده نمایید.',
                                        )}
                                    </p>
                                    <Button type="button" size="sm" onClick={() => setDialogMode('new_account')}>
                                        <LogIn className="size-3.5" aria-hidden="true" />
                                        {t('Connect new account', 'اتصال اکانت جدید')}
                                    </Button>
                                </div>
                            )}
                        </div>
                    )}
                </DialogContent>
            </Dialog>

            <QuickDrivePairing />
            <ManagedChannelDrives />
            <ManagedTelegramInbox />
        </div>
    );
}
