import { Link } from '@inertiajs/react';
import { toast } from '@ui-sdk/react/toast';
import {
    ArrowLeft,
    Bookmark,
    Bot,
    ChevronRight,
    FolderOpen,
    HardDrive,
    Info,
    LogIn,
    MoreHorizontal,
    Plus,
    Radio,
    RefreshCw,
    Settings2,
    Star,
    Trash2,
    UserRound,
    Users,
    Zap,
} from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { useAccountText } from '@/components/account/AccountFields';
import type { TelegramConnectionItem, TelegramDriveItem } from '@/components/account/TelegramConnectionsSection';
import { TelegramConnectionDetailsDialog } from '@/components/telegram/TelegramConnectionDetailsDialog';
import { TelegramInlineAuthForm } from '@/components/telegram/TelegramInlineAuthForm';
import {
    activeTelegramConnection,
    TELEGRAM_CONNECTIONS_CHANGED_EVENT,
} from '@/components/telegram/telegram-warning-helpers';
import { isRecipientDrive } from '@/components/transfers/upload-drive-options';
import { Badge } from '@/components/ui/badge';
import { Button, buttonVariants } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { IconBadge } from '@/components/ui/icon-badge';
import { errorLabel, json, mutate } from '@/lib/catalog-ui';
import { storageSize } from '@/lib/storage-usage';
import { disconnectStatusPresentation } from '@/lib/trust-privacy';
import { useLocale } from '@/lib/ui-preferences';
import type { StorageProviderDescriptor } from '@/pages/StorageNetwork/Index';
import { ManagedBackupExport } from './ManagedBackupExport';
import { ManagedChannelDrives } from './ManagedChannelDrives';
import { ManagedGroupDrives } from './ManagedGroupDrives';
import { ManagedTelegramInbox } from './ManagedTelegramInbox';
import { NewTelegramConnection } from './NewTelegramConnection';
import { QuickDrivePairing } from './QuickDrivePairing';
import { TelegramDriveDestination } from './TelegramDriveDestination';

interface TelegramConnectionsSnapshot {
    live_auth_enabled: boolean;
    direct_login_allowed?: boolean;
    connections: TelegramConnectionItem[];
    drives?: TelegramDriveItem[];
}

interface TelegramDrivesTabProps {
    telegramProviders: StorageProviderDescriptor[];
    addDialogOpen: boolean;
    onAddDialogOpenChange: (open: boolean) => void;
    onNetworkChanged: () => void;
}

type ConnectionGroup = { connection: TelegramConnectionItem; drives: TelegramDriveItem[] };
type Setup =
    | { step: 'choose' }
    | { step: 'new'; separate?: boolean }
    | { step: 'signin'; connection: TelegramConnectionItem; adding: boolean }
    | { step: 'destination'; id: string; justConnected?: boolean };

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

function ConnectionName({ connection }: Pick<ConnectionGroup, 'connection'>) {
    const t = useAccountText();
    const locale = useLocale();
    const online = isConnectionOnline(connection);
    const disconnected = connection.state === 'invalidated';
    const disconnectInfo = disconnected
        ? disconnectStatusPresentation(connection.disconnect_reason_code, locale)
        : null;
    const name = connection.label || t(`Connection #${connection.id}`, `اتصال شمارهٔ ${connection.id}`);
    const status = online
        ? t('Connected', 'متصل')
        : connection.state === 'pending'
          ? t('Sign in required', 'نیاز به ورود')
          : disconnected && disconnectInfo
            ? disconnectInfo.shortLabel
            : t('Reconnect', 'نیاز به اتصال مجدد');
    return (
        <span data-drive-connection={connection.id} className="flex min-w-0 items-center gap-1.5">
            <bdi className="min-w-0 truncate font-medium" title={name}>
                {name}
            </bdi>
            <span
                data-telegram-disconnect-status={disconnectInfo?.kind}
                title={disconnectInfo?.summary}
                className={`inline-flex shrink-0 items-center gap-1 rounded-full px-1.5 py-0.5 text-[11px] leading-4 ${online ? 'bg-emerald-500/10 text-emerald-700 dark:text-emerald-300' : 'bg-amber-500/10 text-amber-800 dark:text-amber-300'}`}
            >
                <span
                    aria-hidden="true"
                    className={`size-1.5 rounded-full ${online ? 'bg-emerald-500' : 'bg-amber-500'}`}
                />
                {status}
            </span>
        </span>
    );
}

function ConnectionSummary({ connection, drives }: ConnectionGroup) {
    const t = useAccountText();
    const bot = connection.kind === 'bot';
    const channels = drives.filter((drive) => drive.destination_kind === 'channel').length;
    return (
        <span className="flex min-w-0 flex-1 items-center gap-3 text-start">
            <IconBadge icon={bot ? Bot : UserRound} tone={bot ? 'violet' : 'sky'} className="rounded-full" />
            <span className="grid min-w-0 flex-1 gap-1">
                <ConnectionName connection={connection} />
                <span className="flex flex-wrap items-center gap-x-1.5 text-xs text-muted-foreground">
                    <span>
                        {bot ? t('Bot connection', 'اتصال ربات') : t('Personal connection', 'اتصال شخصی')}{' '}
                        <bdi dir="ltr">#{connection.id}</bdi>
                    </span>
                    {connection.state !== 'invalidated' && (
                        <span>
                            · {t(drives.length === 1 ? '1 drive' : `${drives.length} drives`, `${drives.length} درایو`)}
                        </span>
                    )}
                    {channels > 0 && (
                        <span>· {t(channels === 1 ? '1 channel' : `${channels} channels`, `${channels} کانال`)}</span>
                    )}
                </span>
            </span>
        </span>
    );
}

function DriveCard({
    connection,
    drive,
    busy,
    onSetup,
    onChange,
    onDetails,
}: {
    connection: TelegramConnectionItem;
    drive?: TelegramDriveItem;
    busy: boolean;
    onSetup: (next: Setup) => void;
    onChange: (drive: TelegramDriveItem, operation: 'default' | 'remove') => void;
    onDetails: (connection: TelegramConnectionItem) => void;
}) {
    const t = useAccountText();
    const online = isConnectionOnline(connection);
    const id = connection.id;
    const kind = drive?.destination_kind;
    const manual = !!kind && isRecipientDrive(kind);
    const type =
        kind === 'channel'
            ? t('Channel', 'کانال')
            : kind === 'group'
              ? t('Group', 'گروه')
              : kind === 'private_chat'
                ? t('Private chat', 'چت خصوصی')
                : kind === 'bot_chat'
                  ? t('Bot chat', 'چت با ربات')
                  : t('Saved Messages', 'پیام‌های ذخیره‌شده');
    const name = drive
        ? drive.destination_title && manual
            ? drive.destination_title
            : drive.label || drive.destination_title || type
        : connection.kind === 'bot'
          ? t('Bot connection', 'اتصال ربات')
          : t('Personal connection', 'اتصال شخصی');
    const icon = !drive
        ? connection.kind === 'bot'
            ? Bot
            : UserRound
        : kind === 'channel'
          ? Radio
          : kind === 'group'
            ? Users
            : kind === 'private_chat'
              ? UserRound
              : kind === 'bot_chat'
                ? Bot
                : Bookmark;
    const settings = `/account?section=connections#telegram-connection-${id}`;
    const addDrive = () => onSetup({ step: 'destination', id });
    return (
        <article
            data-telegram-drive-card={drive?.id}
            className="flex min-w-0 flex-col gap-2.5 rounded-xl border bg-card p-3.5 shadow-2xs"
        >
            <header className="flex items-center gap-2.5">
                <IconBadge
                    icon={icon}
                    size="sm"
                    tone={kind === 'saved_messages' ? 'amber' : manual ? 'violet' : 'sky'}
                />
                <div className="grid min-w-0 flex-1 gap-1">
                    <h3 className="flex min-w-0 items-center gap-1.5 text-sm font-semibold">
                        <bdi className="truncate" title={name}>
                            {name}
                        </bdi>
                        {drive?.is_default && (
                            <Star
                                role="img"
                                aria-label={t('Default drive', 'درایو پیش‌فرض')}
                                className="size-3.5 shrink-0 fill-amber-400 text-amber-500"
                            />
                        )}
                        {drive && type !== name && (
                            <span className="ms-auto shrink-0 text-[11px] font-normal text-muted-foreground">
                                {type}
                            </span>
                        )}
                    </h3>
                    <div className="flex min-w-0 items-center gap-1.5 text-xs">
                        <span className="shrink-0 text-muted-foreground">{t('Connection', 'اتصال')}</span>
                        <ConnectionName connection={connection} />
                    </div>
                </div>
            </header>
            <div className="flex min-h-12 flex-1 flex-wrap items-center justify-between gap-x-3 gap-y-1 border-y border-border/70 py-2 text-xs">
                {drive ? (
                    <>
                        <span className="text-muted-foreground">
                            {t('Used', 'مصرف‌شده')}{' '}
                            <bdi dir="ltr" className="text-foreground tabular-nums">
                                {formatBytesText(drive.used_bytes)}
                            </bdi>
                        </span>
                        {manual ? (
                            <span>
                                {t('Manual only', 'فقط دستی')} · <bdi dir="ltr">{drive.destination_chat_id}</bdi>
                            </span>
                        ) : (
                            <span className="text-muted-foreground">
                                {t('Quota', 'سهمیه')}{' '}
                                <bdi className="text-foreground">
                                    {drive.quota_bytes
                                        ? formatBytesText(drive.quota_bytes)
                                        : t('Shared', 'مشترک با حساب')}
                                </bdi>
                            </span>
                        )}
                    </>
                ) : (
                    <p className="text-muted-foreground">
                        {online
                            ? t('No drives on this connection yet.', 'هنوز درایوی برای این اتصال نساخته‌اید.')
                            : t(
                                  'Sign in to access drives on this connection.',
                                  'برای دسترسی به درایوهای این اتصال وارد شوید.',
                              )}
                    </p>
                )}
            </div>
            <footer className="flex items-center gap-1.5">
                {!online ? (
                    <Button
                        size="sm"
                        className="flex-1 text-xs"
                        data-telegram-drive-connect={id}
                        onClick={() => onSetup({ step: 'signin', connection, adding: false })}
                    >
                        {connection.state === 'pending' ? <LogIn /> : <RefreshCw />}
                        {connection.state === 'pending' ? t('Sign in', 'ورود به تلگرام') : t('Reconnect', 'اتصال مجدد')}
                    </Button>
                ) : drive && !manual && !drive.is_default ? (
                    <Button
                        type="button"
                        size="sm"
                        variant="outline"
                        className="flex-1 text-xs"
                        disabled={busy}
                        onClick={() => onChange(drive, 'default')}
                    >
                        <Star />
                        {t('Set as default drive', 'انتخاب به‌عنوان پیش‌فرض')}
                    </Button>
                ) : drive ? (
                    <Link
                        href="/files"
                        className={buttonVariants({ variant: 'outline', size: 'sm', className: 'flex-1 text-xs' })}
                    >
                        <FolderOpen />
                        {t('Open files', 'باز کردن فایل‌ها')}
                    </Link>
                ) : (
                    <Button
                        size="sm"
                        variant="outline"
                        className="flex-1 text-xs"
                        data-add-drive-for={id}
                        onClick={addDrive}
                    >
                        <Plus />
                        {t('Add drive here', 'افزودن درایو به این اتصال')}
                    </Button>
                )}
                {online && drive && (
                    <Button
                        size="icon"
                        className="size-8"
                        variant="ghost"
                        data-add-drive-for={id}
                        onClick={addDrive}
                        aria-label={t(
                            `Add drive to ${connection.label || id}`,
                            `افزودن درایو به ${connection.label || id}`,
                        )}
                        title={t('Add drive here', 'افزودن درایو به این اتصال')}
                    >
                        <Plus />
                    </Button>
                )}
                {drive ? (
                    <DropdownMenu>
                        <DropdownMenuTrigger
                            render={
                                <Button
                                    type="button"
                                    variant="ghost"
                                    size="icon"
                                    className="size-8"
                                    disabled={busy}
                                    aria-label={t(`Options for drive ${name}`, `گزینه‌های درایو ${name}`)}
                                />
                            }
                        >
                            <MoreHorizontal aria-hidden="true" />
                        </DropdownMenuTrigger>
                        <DropdownMenuContent align="end">
                            <DropdownMenuItem onSelect={() => onDetails(connection)} data-drive-details={connection.id}>
                                <Info />
                                {t('Connection details', 'جزئیات اتصال')}
                            </DropdownMenuItem>
                            <DropdownMenuItem render={<Link href={settings} />}>
                                <Settings2 />
                                {t('Connection settings', 'تنظیمات اتصال')}
                            </DropdownMenuItem>
                            <DropdownMenuItem variant="destructive" onSelect={() => onChange(drive, 'remove')}>
                                <Trash2 />
                                {t('Remove drive', 'حذف درایو')}
                            </DropdownMenuItem>
                        </DropdownMenuContent>
                    </DropdownMenu>
                ) : (
                    <>
                        <Button
                            type="button"
                            variant="ghost"
                            size="icon"
                            className="size-8"
                            disabled={busy}
                            data-drive-details={connection.id}
                            aria-label={t(`Details for connection ${id}`, `جزئیات اتصال ${id}`)}
                            title={t('Connection details', 'جزئیات اتصال')}
                            onClick={() => onDetails(connection)}
                        >
                            <Info />
                        </Button>
                        <Link
                            href={settings}
                            className={buttonVariants({ variant: 'ghost', size: 'icon', className: 'size-8' })}
                            aria-label={t(`Settings for connection ${id}`, `تنظیمات اتصال ${id}`)}
                        >
                            <Settings2 />
                        </Link>
                    </>
                )}
            </footer>
        </article>
    );
}

export function TelegramDrivesTab({
    telegramProviders,
    addDialogOpen,
    onAddDialogOpenChange,
    onNetworkChanged,
}: TelegramDrivesTabProps) {
    const t = useAccountText();
    const locale = useLocale();
    const [snapshot, setSnapshot] = useState<TelegramConnectionsSnapshot>();
    const [loadError, setLoadError] = useState('');
    const [refreshing, setRefreshing] = useState(false);
    const request = useRef<AbortController | null>(null);
    const [setup, setSetup] = useState<Setup>({ step: 'choose' });
    const [detailsConnection, setDetailsConnection] = useState<TelegramConnectionItem | null>(null);
    const [busy, setBusy] = useState(false);
    const heading = useRef<HTMLSpanElement>(null);

    const loadConnections = useCallback(async () => {
        request.current?.abort();
        const controller = new AbortController();
        request.current = controller;
        setRefreshing(true);
        setLoadError('');
        try {
            const payload = await json<TelegramConnectionsSnapshot>('/account/telegram-connections', {
                signal: controller.signal,
            });
            if (!controller.signal.aborted) setSnapshot(payload);
        } catch (err) {
            if (!controller.signal.aborted) setLoadError(errorLabel(err, locale));
        } finally {
            if (!controller.signal.aborted) setRefreshing(false);
        }
    }, [locale]);

    useEffect(() => {
        void loadConnections();
        window.addEventListener(TELEGRAM_CONNECTIONS_CHANGED_EVENT, loadConnections);
        return () => {
            request.current?.abort();
            window.removeEventListener(TELEGRAM_CONNECTIONS_CHANGED_EVENT, loadConnections);
        };
    }, [loadConnections]);

    useEffect(() => {
        if (addDialogOpen) heading.current?.focus();
    }, [addDialogOpen, setup.step]);

    const drives = snapshot?.drives ?? [];
    const groups = (snapshot?.connections ?? [])
        .filter((connection) => !connection.managed)
        .map((connection) => ({
            connection,
            drives: drives.filter((drive) => drive.session_id === connection.id),
        }));
    const selected =
        setup.step === 'destination' ? groups.find(({ connection }) => connection.id === setup.id) : undefined;
    const managed = telegramProviders.filter((provider) => provider.provider_kind.toLowerCase() === 'telegram_managed');

    function openSetup(next: Setup) {
        setSetup(next);
        onAddDialogOpenChange(true);
    }

    function closeSetup() {
        setSetup({ step: 'choose' });
        onAddDialogOpenChange(false);
    }

    function notifyChanged() {
        window.dispatchEvent(new Event(TELEGRAM_CONNECTIONS_CHANGED_EVENT));
        window.dispatchEvent(new Event('roxifile:transfer-refresh'));
        onNetworkChanged();
    }

    async function changeDrive(drive: TelegramDriveItem, operation: 'default' | 'remove') {
        if (
            operation === 'remove' &&
            !window.confirm(
                t(
                    `Remove drive "${drive.label}"? The connection and Telegram messages will be kept.`,
                    `درایو «${drive.label}» حذف شود؟ اتصال و پیام‌های تلگرام باقی می‌مانند.`,
                ),
            )
        )
            return;
        setBusy(true);
        try {
            const path = `/account/telegram-drives/${drive.id}`;
            if (operation === 'default') {
                await mutate(path, 'PATCH', { is_default: true });
                toast.success(t('Default Telegram Drive updated.', 'درایو پیش‌فرض تلگرام تغییر کرد.'));
            } else {
                await mutate(path, 'DELETE');
                toast.success(t('Telegram Drive removed.', 'درایو تلگرام حذف شد.'));
            }
            notifyChanged();
        } catch (err) {
            toast.error(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    const loadingState = loadError ? (
        <div role="alert" className="flex flex-wrap items-center justify-between gap-2 rounded-lg border p-3 text-sm">
            <span>{loadError}</span>
            <Button variant="outline" size="sm" onClick={() => void loadConnections()}>
                <RefreshCw />
                {t('Retry', 'تلاش دوباره')}
            </Button>
        </div>
    ) : !snapshot ? (
        <p role="status" className="text-sm text-muted-foreground">
            {t('Loading connections…', 'در حال دریافت اتصال‌ها…')}
        </p>
    ) : null;

    const choosing = setup.step === 'choose';
    const title = choosing
        ? t('Choose a connection', 'انتخاب اتصال')
        : setup.step === 'new'
          ? t('New Telegram connection', 'اتصال جدید تلگرام')
          : setup.step === 'signin'
            ? t('Sign in to Telegram', 'ورود به تلگرام')
            : t('Choose a drive destination', 'انتخاب مقصد درایو');

    return (
        <div className="space-y-6">
            <section aria-label={t('Telegram Drives', 'درایوهای تلگرام')} className="@container space-y-3">
                <div className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
                    <h2 className="text-sm font-semibold text-foreground">{t('Telegram Drives', 'درایوهای تلگرام')}</h2>
                    {snapshot && (
                        <>
                            <Badge variant="secondary">
                                {t(
                                    groups.length === 1 ? '1 connection' : `${groups.length} connections`,
                                    `${groups.length} اتصال`,
                                )}
                            </Badge>
                            <span>
                                {t(
                                    drives.length === 1 ? '1 drive' : `${drives.length} drives`,
                                    `${drives.length} درایو`,
                                )}
                            </span>
                        </>
                    )}
                </div>
                {loadingState}
                <div
                    data-telegram-drive-grid
                    className="grid grid-cols-1 gap-3 @min-[40rem]:grid-cols-2 @min-[60rem]:grid-cols-3"
                >
                    {groups.map(({ connection, drives: children }) => (
                        <div className="contents" key={connection.id} data-telegram-connection-card={connection.id}>
                            {(children.length ? children : [undefined]).map((drive) => (
                                <DriveCard
                                    key={drive?.id ?? 'empty'}
                                    connection={connection}
                                    drive={drive}
                                    busy={busy}
                                    onSetup={openSetup}
                                    onChange={changeDrive}
                                    onDetails={setDetailsConnection}
                                />
                            ))}
                        </div>
                    ))}
                    <button
                        type="button"
                        data-add-telegram-drive-slot
                        onClick={() => openSetup({ step: 'choose' })}
                        className="flex min-h-40 flex-col items-center justify-center gap-1.5 rounded-xl border-2 border-dashed border-border bg-primary/[0.02] p-3 text-center transition-colors hover:border-primary/60 hover:bg-primary/5 focus-visible:outline-2 focus-visible:outline-ring"
                    >
                        <IconBadge icon={Plus} tone="primary" className="mb-1 rounded-full" />
                        <span className="text-sm font-semibold">{t('Add Telegram Drive', 'افزودن درایو تلگرام')}</span>
                        <span className="max-w-60 text-xs leading-5 text-muted-foreground">
                            {t(
                                'Choose an existing connection or create a new one.',
                                'یکی از اتصال‌های فعلی را انتخاب کنید یا اتصال جدید بسازید.',
                            )}
                        </span>
                    </button>
                </div>
            </section>

            <Dialog
                open={addDialogOpen}
                onOpenChange={(next) => {
                    if (!next && !busy) closeSetup();
                }}
            >
                <DialogContent
                    data-add-telegram-drive-dialog
                    data-telegram-inline-auth-dialog={setup.step === 'signin' ? '' : undefined}
                    dir={locale === 'fa' ? 'rtl' : 'ltr'}
                    lang={locale}
                    className="max-h-[90dvh] grid-cols-[minmax(0,1fr)] overflow-y-auto p-4 sm:max-w-xl sm:p-6"
                >
                    <DialogHeader className="pe-6 text-start">
                        <DialogTitle>
                            <span ref={heading} tabIndex={-1} className="flex items-center gap-2 outline-none">
                                <IconBadge
                                    icon={setup.step === 'destination' ? HardDrive : UserRound}
                                    tone="sky"
                                    size="sm"
                                />
                                {title}
                            </span>
                        </DialogTitle>
                        <DialogDescription>
                            {choosing
                                ? t(
                                      'Which Telegram account or bot should this drive use?',
                                      'این درایو از کدام حساب یا ربات تلگرام استفاده کند؟',
                                  )
                                : setup.step === 'new'
                                  ? t(
                                        'Connect your account or bot, then choose where to store files.',
                                        'حساب یا ربات خود را متصل کنید و سپس محل ذخیرهٔ فایل‌ها را انتخاب کنید.',
                                    )
                                  : setup.step === 'signin'
                                    ? t(
                                          'Confirm access to your Telegram account to continue.',
                                          'برای ادامه، دسترسی به حساب تلگرامتان را تأیید کنید.',
                                      )
                                    : t(
                                          'Each destination is a separate drive on the selected connection.',
                                          'هر مقصد یک درایو جداگانه روی اتصال انتخاب‌شده است.',
                                      )}
                        </DialogDescription>
                    </DialogHeader>
                    {choosing &&
                        (loadingState ?? (
                            <div className="space-y-2">
                                <button
                                    type="button"
                                    data-tg-dialog-mode="new_account"
                                    onClick={() => setSetup({ step: 'new' })}
                                    className="flex w-full items-center gap-3 rounded-xl border border-dashed border-primary/50 p-3 text-start text-sm font-medium text-primary hover:bg-primary/5 focus-visible:outline-2 focus-visible:outline-ring"
                                >
                                    <IconBadge icon={Plus} />
                                    {t('New connection', 'اتصال جدید')}
                                </button>
                                {groups.map(({ connection, drives }) => (
                                    <button
                                        key={connection.id}
                                        type="button"
                                        data-choose-connection={connection.id}
                                        className="flex w-full items-center gap-2 rounded-xl border bg-card p-3 hover:border-primary/50 hover:bg-accent/40 focus-visible:outline-2 focus-visible:outline-ring"
                                        onClick={() =>
                                            setSetup(
                                                isConnectionOnline(connection)
                                                    ? { step: 'destination', id: connection.id }
                                                    : { step: 'signin', connection, adding: true },
                                            )
                                        }
                                    >
                                        <ConnectionSummary connection={connection} drives={drives} />
                                        <ChevronRight
                                            aria-hidden="true"
                                            className="size-4 shrink-0 text-muted-foreground rtl:rotate-180"
                                        />
                                    </button>
                                ))}
                            </div>
                        ))}
                    {setup.step === 'new' && (
                        <NewTelegramConnection
                            first={!setup.separate && !groups.some(({ connection }) => isConnectionOnline(connection))}
                            directLoginAllowed={snapshot?.direct_login_allowed}
                            onUseManaged={() => {
                                closeSetup();
                                document.getElementById('quick-drive-title')?.scrollIntoView({ block: 'center' });
                            }}
                            onBusy={setBusy}
                            onCreated={(connection) => {
                                setSetup({ step: 'signin', connection, adding: true });
                                notifyChanged();
                            }}
                        />
                    )}
                    {setup.step === 'signin' && (
                        <>
                            <ConnectionSummary
                                connection={setup.connection}
                                drives={drives.filter((d) => d.session_id === setup.connection.id)}
                            />
                            <TelegramInlineAuthForm
                                key={setup.connection.id}
                                connection={setup.connection}
                                activeMatch={activeTelegramConnection(snapshot?.connections ?? [], setup.connection)}
                                onUseActive={(active) => setSetup({ step: 'destination', id: active.id })}
                                hasLinkedDestinations={drives.some(
                                    (drive) =>
                                        drive.session_id === setup.connection.id &&
                                        drive.destination_kind !== 'saved_messages',
                                )}
                                liveAuthEnabled={snapshot?.live_auth_enabled === true}
                                locale={locale}
                                autoReconnect={!setup.adding && setup.connection.state !== 'pending'}
                                onConnectionUpdated={onNetworkChanged}
                                onBusyChange={setBusy}
                                onSeparateConnection={() => setSetup({ step: 'new', separate: true })}
                                onAuthorized={(changed) => {
                                    onNetworkChanged();
                                    if (setup.adding || changed) {
                                        setSetup((active) =>
                                            active === setup
                                                ? { step: 'destination', id: setup.connection.id, justConnected: true }
                                                : active,
                                        );
                                    } else closeSetup();
                                }}
                            />
                        </>
                    )}
                    {setup.step === 'destination' &&
                        (loadingState ??
                            (selected && isConnectionOnline(selected.connection) ? (
                                <>
                                    <div
                                        className="flex flex-wrap items-center gap-2 rounded-xl border bg-muted/30 p-3"
                                        data-selected-connection={selected.connection.id}
                                    >
                                        <ConnectionSummary {...selected} />
                                        <Button
                                            size="sm"
                                            variant="outline"
                                            disabled={busy}
                                            data-change-connection
                                            onClick={() => setSetup({ step: 'choose' })}
                                        >
                                            {t('Change', 'تغییر اتصال')}
                                        </Button>
                                    </div>
                                    <TelegramDriveDestination
                                        key={selected.connection.id}
                                        {...selected}
                                        justConnected={setup.justConnected}
                                        hasDefault={drives.some((drive) => drive.is_default)}
                                        onBusy={setBusy}
                                        onAdded={() => {
                                            closeSetup();
                                            notifyChanged();
                                        }}
                                    />
                                </>
                            ) : (
                                <p role="status" className="text-sm text-muted-foreground">
                                    {refreshing
                                        ? t('Checking connection…', 'در حال بررسی اتصال…')
                                        : t(
                                              'This connection is unavailable. Choose a connection again.',
                                              'این اتصال در دسترس نیست. دوباره اتصال را انتخاب کنید.',
                                          )}
                                </p>
                            )))}
                    <div className="flex flex-wrap items-center justify-between gap-2 border-t pt-3">
                        {choosing ? (
                            <button
                                type="button"
                                className="text-xs font-medium text-primary hover:underline"
                                onClick={() => {
                                    closeSetup();
                                    document.getElementById('quick-drive-title')?.scrollIntoView({ block: 'center' });
                                }}
                            >
                                {t('Use Quick Drive without signing in', 'درایو سریع بدون ورود')}
                            </button>
                        ) : setup.step !== 'destination' ||
                          !selected ||
                          !isConnectionOnline(selected.connection) ||
                          loadError ? (
                            <Button
                                variant="ghost"
                                size="sm"
                                disabled={busy}
                                onClick={() => setSetup({ step: 'choose' })}
                            >
                                <ArrowLeft className="rtl:rotate-180" />
                                {t('Back to connections', 'بازگشت به اتصال‌ها')}
                            </Button>
                        ) : null}
                        <Button variant="outline" size="sm" className="ms-auto" disabled={busy} onClick={closeSetup}>
                            {setup.step === 'destination' && setup.justConnected
                                ? t('Done', 'تمام')
                                : t('Cancel', 'انصراف')}
                        </Button>
                    </div>
                </DialogContent>
            </Dialog>

            <section className="@container space-y-3" aria-labelledby="tg-managed-title">
                <h2 id="tg-managed-title" className="border-t pt-4 text-sm font-semibold">
                    {t('Managed Telegram storage', 'فضای مدیریت‌شدهٔ تلگرام')}
                </h2>
                {managed.length > 0 && (
                    <div className="grid grid-cols-1 gap-3 @min-[40rem]:grid-cols-2 @min-[60rem]:grid-cols-3">
                        {managed.map((provider) => (
                            <article
                                key={provider.id}
                                className="flex min-w-0 flex-col gap-2.5 rounded-xl border bg-card p-3.5 shadow-2xs"
                            >
                                <header className="flex items-center gap-2.5">
                                    <IconBadge icon={Zap} tone="teal" size="sm" />
                                    <div className="min-w-0 flex-1 space-y-1">
                                        <h3 className="truncate text-sm font-semibold">{provider.name}</h3>
                                        <div className="flex items-center gap-1.5 text-xs text-muted-foreground">
                                            {t('Service connection', 'اتصال سرویس تلگرام')}
                                            <Badge variant="secondary" className="text-[11px]">
                                                <span
                                                    className={`size-1.5 rounded-full ${provider.online ? 'bg-emerald-500' : 'bg-amber-500'}`}
                                                />
                                                {provider.online ? t('Online', 'آنلاین') : t('Offline', 'آفلاین')}
                                            </Badge>
                                        </div>
                                    </div>
                                </header>
                                <div className="flex min-h-12 flex-wrap items-center justify-between gap-2 border-y py-2 text-xs text-muted-foreground">
                                    <span>
                                        {t('Free', 'فضای آزاد')}{' '}
                                        <bdi dir="ltr" className="text-foreground">
                                            {formatBytesText(provider.free_bytes)}
                                        </bdi>
                                    </span>
                                    <span>
                                        {t('Capacity', 'ظرفیت کل')}{' '}
                                        <bdi dir="ltr" className="text-foreground">
                                            {formatBytesText(provider.total_bytes)}
                                        </bdi>
                                    </span>
                                </div>
                                <Link
                                    href="/files"
                                    className={buttonVariants({ variant: 'outline', size: 'sm', className: 'text-xs' })}
                                >
                                    <FolderOpen aria-hidden="true" />
                                    {t('Open files', 'باز کردن فایل‌ها')}
                                </Link>
                            </article>
                        ))}
                    </div>
                )}
                <QuickDrivePairing />
                <ManagedChannelDrives />
                <ManagedGroupDrives />
                <ManagedTelegramInbox />
                <ManagedBackupExport />
            </section>
            {detailsConnection && (
                <TelegramConnectionDetailsDialog
                    open
                    onOpenChange={(open) => {
                        if (!open) setDetailsConnection(null);
                    }}
                    connection={detailsConnection}
                    busy={busy}
                    onChanged={() => {
                        void loadConnections();
                        onNetworkChanged();
                    }}
                    onOpenSignIn={(conn) => {
                        setDetailsConnection(null);
                        openSetup({ step: 'signin', connection: conn, adding: false });
                    }}
                    onReconnect={(conn) => {
                        setDetailsConnection(null);
                        openSetup({ step: 'signin', connection: conn, adding: false });
                    }}
                />
            )}
        </div>
    );
}
