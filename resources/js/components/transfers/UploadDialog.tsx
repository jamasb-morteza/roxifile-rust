import { Link } from '@inertiajs/react';
import {
    Bookmark,
    Bot,
    UserRound,
    Folder,
    FolderOpen,
    HardDrive,
    LockKeyhole,
    PlayCircle,
    Radio,
    Send,
    Sparkles,
    Upload,
    UploadCloud,
    Users,
} from 'lucide-react';
import { useEffect, useState, useSyncExternalStore, type ChangeEvent, type DragEvent } from 'react';
import DestinationPicker from '@/components/file-manager/DestinationPicker';
import { OnboardingTutorialClip } from '@/components/onboarding/OnboardingTutorialClip';
import { OPEN_ONBOARDING_EVENT } from '@/components/onboarding/onboarding-state';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { ChoiceCard, ChoiceCardGroup } from '@/components/ui/choice-card';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import { IconBadge } from '@/components/ui/icon-badge';
import { Input } from '@/components/ui/input';
import { Spinner } from '@/components/ui/spinner';
import { Switch } from '@/components/ui/switch';
import { json, type Locale } from '@/lib/catalog-ui';
import { protectionBadgeCopy, vaultIrreversibleLossCopy } from '@/lib/trust-privacy';
import { unlockVault, type VaultContext, type VaultEnvelope, type VaultScope } from '@/lib/roxif001-crypto';
import { getVaultKey, rememberVaultKey, subscribeVaultLock } from '@/lib/vault-session';
import { formatUploadDriveCards, isRecipientDrive, type UploadDriveLike } from './upload-drive-options';

type DialogVaultSummary = {
    scope?: VaultScope;
    connection_id: string;
    drive_id?: string;
    envelope: VaultEnvelope | null;
};

export type UploadDriveOption = UploadDriveLike;

export type UploadManagedDriveOption = {
    id: string;
    label: string;
    destination_kind?: string;
    destination_title?: string | null;
};

export function UploadDialog({
    open,
    onOpenChange,
    ownerId,
    connections,
    drives,
    snapshotReady,
    availableManagedDrives,
    selectedManagedDrive,
    managedDriveId,
    onManagedDriveChange,
    driveId,
    onDriveChange,
    connection,
    onConnectionChange,
    destination,
    directory,
    picking,
    onTogglePicking,
    onPickDestination,
    onResetDestination,
    encryptInBrowser,
    onEncryptInBrowserChange,
    stale,
    error,
    locale,
    onSelectFiles,
    onDropFiles,
}: {
    open: boolean;
    onOpenChange: (open: boolean) => void;
    ownerId?: string | null;
    connections: string[];
    drives: UploadDriveOption[];
    snapshotReady: boolean;
    availableManagedDrives: UploadManagedDriveOption[];
    selectedManagedDrive: UploadManagedDriveOption | null;
    managedDriveId: string;
    onManagedDriveChange: (nextId: string) => void;
    driveId: string;
    onDriveChange: (nextDriveId: string) => void;
    connection: string;
    onConnectionChange: (nextConnection: string) => void;
    destination: { id: string | null; name: string } | null;
    directory: string | null;
    picking: boolean;
    onTogglePicking: () => void;
    onPickDestination: (id: string | null, name: string) => void;
    onResetDestination: () => void;
    encryptInBrowser: boolean;
    onEncryptInBrowserChange: (next: boolean) => void;
    stale: boolean;
    error: string;
    locale: Locale;
    onSelectFiles: (event: ChangeEvent<HTMLInputElement>) => void;
    onDropFiles: (event: DragEvent) => Promise<void> | void;
}) {
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const [dragDepth, setDragDepth] = useState(0);
    const [readingFiles, setReadingFiles] = useState(false);
    const [showWalkthrough, setShowWalkthrough] = useState(false);
    const [vaults, setVaults] = useState<DialogVaultSummary[] | null>(null);
    const [vaultPassword, setVaultPassword] = useState('');
    const [vaultUnlocking, setVaultUnlocking] = useState(false);
    const [vaultError, setVaultError] = useState('');
    const [showUnlock, setShowUnlock] = useState(false);

    useEffect(() => {
        if (!open || !ownerId) return;
        let cancelled = false;
        void json<{ data?: DialogVaultSummary[] }>('/protection/vaults')
            .then((res) => {
                if (!cancelled && Array.isArray(res?.data)) setVaults(res.data);
            })
            .catch(() => {
                /* Fail soft when vaults endpoint is unavailable in lightweight contexts. */
            });
        return () => {
            cancelled = true;
        };
    }, [open, ownerId]);

    const userIdNum = ownerId ? Number(ownerId) : NaN;
    const targetScope: VaultScope = selectedManagedDrive ? 'managed_drive' : 'connection';
    const targetConnRaw = selectedManagedDrive ? selectedManagedDrive.id : connection;
    const targetConnNum = Number(targetConnRaw);
    const matchingVault = vaults?.find((v) => {
        const s: VaultScope = v.scope === 'managed_drive' ? 'managed_drive' : 'connection';
        const id = s === 'managed_drive' ? (v.drive_id ?? v.connection_id) : v.connection_id;
        return s === targetScope && id === targetConnRaw;
    });
    const vaultContext: VaultContext | null =
        Number.isSafeInteger(userIdNum) && userIdNum > 0 && Number.isSafeInteger(targetConnNum) && targetConnNum > 0
            ? {
                  userId: userIdNum,
                  connectionId: targetConnNum,
                  ...(targetScope === 'managed_drive' ? { scope: 'managed_drive' as const } : {}),
              }
            : null;
    const isVaultUnlocked = useSyncExternalStore(subscribeVaultLock, () =>
        vaultContext ? getVaultKey(vaultContext) !== null : false,
    );

    useEffect(() => {
        if (encryptInBrowser && (!matchingVault?.envelope || !isVaultUnlocked)) {
            onEncryptInBrowserChange(false);
        }
    }, [encryptInBrowser, matchingVault?.envelope, isVaultUnlocked, onEncryptInBrowserChange]);

    async function handleUnlockVault() {
        if (!vaultContext || !matchingVault?.envelope || !vaultPassword) return;
        setVaultUnlocking(true);
        setVaultError('');
        try {
            const key = await unlockVault(matchingVault.envelope, vaultPassword, vaultContext);
            rememberVaultKey(vaultContext, key);
            setVaultPassword('');
            setShowUnlock(false);
            onEncryptInBrowserChange(true);
        } catch {
            setVaultError(t('Incorrect vault password.', 'رمز Vault نادرست است.'));
        } finally {
            setVaultUnlocking(false);
        }
    }

    const hasAnyDestination = connections.length > 0 || availableManagedDrives.length > 0;
    const driveCards = formatUploadDriveCards(drives, locale);
    const recipient = drives.find((d) => d.id === driveId && isRecipientDrive(d.destination_kind));
    const targetLabel = destination?.name ?? (directory ? `#${directory}` : t('My files', 'فایل‌های من'));
    const inputDisabled = stale || readingFiles || (!selectedManagedDrive && !connection);
    const isDragging = dragDepth > 0;

    function handleDragEnter(event: DragEvent) {
        if (!event.dataTransfer.types.includes('Files')) return;
        event.preventDefault();
        setDragDepth((d) => d + 1);
    }

    function handleDragOver(event: DragEvent) {
        if (!event.dataTransfer.types.includes('Files')) return;
        event.preventDefault();
        event.dataTransfer.dropEffect = 'copy';
    }

    function handleDragLeave(event: DragEvent) {
        if (!event.dataTransfer.types.includes('Files')) return;
        setDragDepth((d) => Math.max(0, d - 1));
    }

    async function handleDrop(event: DragEvent) {
        setDragDepth(0);
        if (!event.dataTransfer.types.includes('Files')) return;
        setReadingFiles(true);
        try {
            await onDropFiles(event);
        } finally {
            setReadingFiles(false);
        }
    }

    function handleSelect(event: ChangeEvent<HTMLInputElement>) {
        setReadingFiles(true);
        try {
            onSelectFiles(event);
        } finally {
            setReadingFiles(false);
        }
    }

    return (
        <Dialog
            open={open}
            onOpenChange={(next) => {
                if (!next) setDragDepth(0);
                onOpenChange(next);
            }}
        >
            <DialogContent
                data-upload-dialog
                dir={locale === 'fa' ? 'rtl' : 'ltr'}
                lang={locale}
                className="max-h-[90dvh] grid-cols-[minmax(0,1fr)] overflow-y-auto p-4 sm:max-w-lg sm:p-6"
            >
                <DialogHeader className="pe-6 text-start">
                    <div className="flex items-center gap-2.5">
                        <IconBadge icon={Upload} tone="sky" size="sm" />
                        <DialogTitle>{t('Upload files', 'بارگذاری فایل')}</DialogTitle>
                    </div>
                    <DialogDescription>
                        {t(
                            `Saving to "${targetLabel}" inside your Telegram storage.`,
                            `ذخیره در «${targetLabel}» داخل فضای تلگرام شما.`,
                        )}
                    </DialogDescription>
                </DialogHeader>

                {error && (
                    <p
                        role="alert"
                        className="rounded-xl border border-destructive/40 bg-destructive/10 px-3.5 py-2.5 text-xs font-medium text-danger-text"
                    >
                        {error}
                    </p>
                )}

                {!snapshotReady && !stale ? (
                    <div className="flex items-center justify-center gap-2 rounded-2xl border border-border/75 bg-muted/20 p-6 text-xs text-muted-foreground">
                        <Spinner className="size-4 text-primary" aria-hidden="true" />
                        <span>{t('Loading your Telegram Drives…', 'در حال دریافت درایوهای تلگرام شما…')}</span>
                    </div>
                ) : snapshotReady && !hasAnyDestination && !stale ? (
                    <div className="space-y-3 rounded-2xl border border-border/80 bg-muted/20 p-5 text-center">
                        <div className="mx-auto flex justify-center">
                            <IconBadge icon={Sparkles} tone="sky" size="md" />
                        </div>
                        <div className="space-y-1">
                            <p className="text-sm font-semibold text-foreground">
                                {t('Connect Telegram first', 'ابتدا تلگرام را متصل کنید')}
                            </p>
                            <p className="text-xs leading-6 text-muted-foreground">
                                {t(
                                    'Set up your Telegram account and first Drive in a minute, then upload files right here.',
                                    'در کمتر از یک دقیقه حساب تلگرام و اولین درایو را بسازید، سپس همین‌جا فایل آپلود کنید.',
                                )}
                            </p>
                        </div>
                        <div className="flex flex-wrap items-center justify-center gap-2 pt-1">
                            <Button
                                type="button"
                                size="sm"
                                onClick={() => {
                                    onOpenChange(false);
                                    window.dispatchEvent(new Event(OPEN_ONBOARDING_EVENT));
                                }}
                            >
                                <Sparkles className="size-3.5" aria-hidden="true" />
                                {t('Quick start (connect Telegram)', 'شروع سریع (اتصال تلگرام)')}
                            </Button>
                            <Link
                                href="/account?section=connections"
                                onClick={() => onOpenChange(false)}
                                className="inline-flex h-8 items-center rounded-lg border border-border bg-background px-3 text-xs font-medium hover:bg-accent"
                            >
                                {t('Open Telegram settings', 'تنظیمات تلگرام')}
                            </Link>
                        </div>
                    </div>
                ) : (
                    <div className="space-y-3.5">
                        <div
                            data-upload-dropzone
                            data-dragging={isDragging ? 'true' : undefined}
                            onDragEnter={handleDragEnter}
                            onDragOver={handleDragOver}
                            onDragLeave={handleDragLeave}
                            onDrop={(e) => void handleDrop(e)}
                            className={
                                'group/drop relative flex flex-col items-center justify-center gap-3 overflow-hidden rounded-2xl border-2 border-dashed px-4 py-7 text-center transition-all duration-200 ' +
                                (isDragging
                                    ? 'dropzone-active scale-[1.01] border-primary bg-primary/10 shadow-inner'
                                    : 'border-border/90 bg-muted/15 hover:border-primary/50 hover:bg-muted/25')
                            }
                        >
                            {isDragging && (
                                <div className="pointer-events-none absolute inset-0" aria-hidden="true">
                                    <Sparkles className="dropzone-spark-1 absolute start-7 top-5 size-4 text-amber-500" />
                                    <Sparkles className="dropzone-spark-2 absolute end-8 top-6 size-3.5 text-sky-500" />
                                    <Sparkles className="dropzone-spark-3 absolute bottom-5 start-12 size-3 text-primary" />
                                </div>
                            )}
                            {readingFiles ? (
                                <Spinner className="size-7 text-primary" aria-hidden="true" />
                            ) : (
                                <span
                                    className={
                                        'inline-flex transition-transform duration-200 ' +
                                        (isDragging ? 'dropzone-bounce' : 'group-hover/drop:-translate-y-0.5')
                                    }
                                >
                                    <IconBadge icon={UploadCloud} tone="sky" size="md" />
                                </span>
                            )}
                            <div className="space-y-1">
                                <p className="text-sm font-semibold text-foreground">
                                    {readingFiles
                                        ? t('Preparing files…', 'در حال آماده‌سازی فایل‌ها…')
                                        : isDragging
                                          ? t('Drop it — I got it!', 'ولش کن، بقیش با من!')
                                          : t('Drop files or folders here', 'فایل‌ها را اینجا بندازید')}
                                </p>
                                <p className="text-xs text-muted-foreground">
                                    {isDragging
                                        ? t('Release to launch them into your queue', 'رها کن تا همین الان بره توی صف!')
                                        : t('or pick from your device', 'یا از دستگاه خود انتخاب کنید')}
                                </p>
                            </div>
                            <div className="flex flex-wrap items-center justify-center gap-2 pt-0.5">
                                <label className="group/btn inline-flex h-9 cursor-pointer items-center gap-1.5 rounded-xl bg-primary px-4 text-xs font-medium text-primary-foreground shadow-xs transition-all hover:bg-primary/90 active:scale-[0.97] focus-within:outline-2 focus-within:outline-offset-2 focus-within:outline-ring has-[:disabled]:cursor-not-allowed has-[:disabled]:opacity-50">
                                    {readingFiles ? (
                                        <Spinner className="size-3.5" aria-hidden="true" />
                                    ) : (
                                        <Upload
                                            className="size-3.5 transition-transform duration-200 group-hover/btn:-translate-y-0.5"
                                            aria-hidden="true"
                                        />
                                    )}
                                    {t('Choose files', 'انتخاب فایل')}
                                    <input
                                        type="file"
                                        multiple
                                        disabled={inputDisabled}
                                        onChange={handleSelect}
                                        className="sr-only"
                                    />
                                </label>
                                <label className="group/btn inline-flex h-9 cursor-pointer items-center gap-1.5 rounded-xl border border-input bg-background px-4 text-xs font-medium text-foreground shadow-2xs transition-all hover:bg-accent active:scale-[0.97] focus-within:outline-2 focus-within:outline-offset-2 focus-within:outline-ring has-[:disabled]:cursor-not-allowed has-[:disabled]:opacity-50">
                                    <FolderOpen
                                        className="size-3.5 transition-transform duration-200 group-hover/btn:-rotate-6"
                                        aria-hidden="true"
                                    />
                                    {t('Choose folder', 'انتخاب پوشه')}
                                    <input
                                        type="file"
                                        multiple
                                        {...{ webkitdirectory: '' }}
                                        disabled={inputDisabled}
                                        onChange={handleSelect}
                                        className="sr-only"
                                    />
                                </label>
                            </div>
                        </div>

                        <div className="space-y-2.5 rounded-xl border border-border/75 bg-muted/20 p-3">
                            {availableManagedDrives.length > 0 && (
                                <div className="space-y-1.5">
                                    <p className="text-xs font-medium text-foreground">
                                        {t('Storage destination', 'مقصد ذخیره‌سازی')}
                                    </p>
                                    <ChoiceCardGroup
                                        label={t('Managed Telegram Drive', 'درایو تلگرام مدیریت‌شده')}
                                        columns={1}
                                        className="max-h-48 gap-1.5 overflow-y-auto pe-0.5"
                                    >
                                        <ChoiceCard
                                            selected={!managedDriveId}
                                            onSelect={() => onManagedDriveChange('')}
                                            title={t('Personal Telegram storage', 'فضای تلگرام شخصی')}
                                            description={t(
                                                'Use your own connected Telegram Drives.',
                                                'استفاده از درایوهای متصل‌شده به حساب تلگرام خودتان.',
                                            )}
                                            icon={HardDrive}
                                            tone="sky"
                                            className="p-2.5"
                                            data-managed-drive-card=""
                                        />
                                        {availableManagedDrives.map((d) => {
                                            const kindText =
                                                d.destination_kind === 'channel'
                                                    ? t('Private Channel', 'کانال خصوصی')
                                                    : t('Quick Drive', 'درایو سریع');
                                            const titleSuffix =
                                                d.destination_title && d.destination_title !== d.label
                                                    ? d.destination_title
                                                    : undefined;
                                            return (
                                                <ChoiceCard
                                                    key={d.id}
                                                    selected={managedDriveId === d.id}
                                                    onSelect={() => onManagedDriveChange(d.id)}
                                                    title={d.label}
                                                    badge={kindText}
                                                    description={titleSuffix}
                                                    icon={Sparkles}
                                                    tone="emerald"
                                                    className="p-2.5"
                                                    data-managed-drive-card={d.id}
                                                />
                                            );
                                        })}
                                    </ChoiceCardGroup>
                                </div>
                            )}

                            {managedDriveId && !selectedManagedDrive && (
                                <p role="alert" className="text-xs font-medium text-danger-text">
                                    {t(
                                        'This managed Telegram Drive is no longer available. Choose another destination.',
                                        'این درایو تلگرام مدیریت‌شده دیگر در دسترس نیست. مقصد دیگری انتخاب کنید.',
                                    )}
                                </p>
                            )}

                            {selectedManagedDrive && (
                                <p className="text-[11px] leading-5 text-muted-foreground">
                                    {selectedManagedDrive.destination_kind === 'channel'
                                        ? t(
                                              'Files are stored in your Private Channel via the service account. Channel administrators and service account holders can view them.',
                                              'فایل‌ها از طریق حساب سرویس در کانال خصوصی شما ذخیره می‌شوند. مدیران کانال و دارندگان حساب سرویس می‌توانند آن‌ها را ببینند.',
                                          )
                                        : t(
                                              'Files are stored in the service account chat and are visible to its Telegram account holders.',
                                              'فایل‌ها در گفتگوی حساب سرویس ذخیره می‌شوند و برای دارنده‌های آن حساب تلگرام قابل مشاهده‌اند.',
                                          )}
                                </p>
                            )}

                            {!selectedManagedDrive &&
                                (driveCards.length > 0 ? (
                                    <div className="space-y-1.5">
                                        <p className="inline-flex items-center gap-1.5 text-xs font-medium text-foreground">
                                            <HardDrive className="size-3.5 text-muted-foreground" aria-hidden="true" />
                                            {t('Telegram Drive', 'درایو مقصد تلگرام')}
                                        </p>
                                        <ChoiceCardGroup
                                            label={t('Telegram Drive', 'درایو مقصد تلگرام')}
                                            columns={1}
                                            className="max-h-52 gap-1.5 overflow-y-auto pe-0.5"
                                        >
                                            {driveCards.map((card) => {
                                                const DriveIcon =
                                                    card.kind === 'private_chat'
                                                        ? UserRound
                                                        : card.kind === 'bot_chat'
                                                          ? Bot
                                                          : card.kind === 'saved_messages'
                                                            ? Bookmark
                                                            : card.kind === 'channel'
                                                              ? Radio
                                                              : Users;
                                                const tone =
                                                    card.kind === 'saved_messages'
                                                        ? 'amber'
                                                        : card.kind === 'channel'
                                                          ? 'sky'
                                                          : 'violet';
                                                return (
                                                    <ChoiceCard
                                                        key={card.id}
                                                        selected={driveId === card.id}
                                                        onSelect={() => onDriveChange(card.id)}
                                                        title={card.title}
                                                        badge={card.badge}
                                                        description={card.description}
                                                        icon={DriveIcon}
                                                        tone={tone}
                                                        className="p-2.5"
                                                        data-upload-drive-card={card.id}
                                                    />
                                                );
                                            })}
                                        </ChoiceCardGroup>
                                        {recipient && (
                                            <p
                                                role="status"
                                                data-upload-recipient
                                                className="rounded-lg border border-amber-500/35 bg-amber-500/5 p-2.5 text-xs leading-5"
                                            >
                                                <bdi className="break-all font-semibold">
                                                    {recipient.destination_title}
                                                </bdi>{' '}
                                                ·{' '}
                                                <bdi dir="ltr" className="font-mono">
                                                    {recipient.recipient_id}
                                                </bdi>
                                                <span className="block">
                                                    {t(
                                                        'This recipient can see and save the files in this upload. Your selection resets afterward.',
                                                        'این گیرنده می‌تواند فایل‌های این نوبت آپلود را ببیند و ذخیره کند. برای نوبت بعد باید دوباره انتخابش کنید.',
                                                    )}
                                                </span>
                                            </p>
                                        )}
                                    </div>
                                ) : (
                                    <div className="space-y-1.5">
                                        <p className="inline-flex items-center gap-1.5 text-xs font-medium text-foreground">
                                            <HardDrive className="size-3.5 text-muted-foreground" aria-hidden="true" />
                                            {t('Storage connection', 'اتصال ذخیره‌سازی')}
                                        </p>
                                        <ChoiceCardGroup
                                            label={t('Storage connection', 'اتصال ذخیره‌سازی')}
                                            columns={1}
                                            className="max-h-52 gap-1.5 overflow-y-auto pe-0.5"
                                        >
                                            {connections.map((id) => (
                                                <ChoiceCard
                                                    key={id}
                                                    selected={connection === id}
                                                    onSelect={() => onConnectionChange(id)}
                                                    title={`Telegram #${id}`}
                                                    description={t(
                                                        'Connected Telegram storage account',
                                                        'حساب ذخیره‌سازی متصل تلگرام',
                                                    )}
                                                    icon={Send}
                                                    tone="sky"
                                                    className="p-2.5"
                                                    data-upload-connection-card={id}
                                                />
                                            ))}
                                        </ChoiceCardGroup>
                                    </div>
                                ))}

                            <div className="flex flex-wrap items-center justify-between gap-2 border-t border-border/55 pt-2 text-xs">
                                <span className="inline-flex min-w-0 items-center gap-1.5 text-muted-foreground">
                                    <Folder className="size-3.5 shrink-0" aria-hidden="true" />
                                    <span className="truncate">
                                        {t('Destination:', 'پوشهٔ مقصد:')}{' '}
                                        <strong className="font-medium text-foreground">{targetLabel}</strong>
                                    </span>
                                </span>
                                <div className="flex shrink-0 items-center gap-1.5">
                                    <Button
                                        type="button"
                                        size="sm"
                                        variant="outline"
                                        className="h-7 px-2.5 text-[11px]"
                                        onClick={onTogglePicking}
                                    >
                                        {picking ? t('Hide picker', 'بستن') : t('Change folder', 'تغییر پوشه')}
                                    </Button>
                                    {destination && (
                                        <Button
                                            type="button"
                                            size="sm"
                                            variant="ghost"
                                            className="h-7 px-2 text-[11px]"
                                            onClick={onResetDestination}
                                        >
                                            {t('Current folder', 'پوشه فعلی')}
                                        </Button>
                                    )}
                                </div>
                            </div>

                            {picking && (
                                <div className="pt-1">
                                    <DestinationPicker
                                        initial={null}
                                        initialCrumbs={[]}
                                        forbidden={new Set()}
                                        locale={locale}
                                        busy={false}
                                        onChoose={(id, name) => onPickDestination(id, name)}
                                        onCancel={onTogglePicking}
                                    />
                                </div>
                            )}

                            {vaults !== null && vaultContext && (
                                <div className="space-y-2 border-t border-border/55 pt-2.5">
                                    {matchingVault?.envelope ? (
                                        <>
                                            <div className="flex flex-wrap items-center justify-between gap-2">
                                                <label className="inline-flex min-w-0 cursor-pointer items-center gap-2 text-xs font-medium text-foreground">
                                                    <LockKeyhole
                                                        className="size-3.5 shrink-0 text-emerald-600 dark:text-emerald-400"
                                                        aria-hidden="true"
                                                    />
                                                    <span>
                                                        {t(
                                                            'Encrypt in browser (Private Vault)',
                                                            'رمزنگاری در مرورگر (Vault خصوصی)',
                                                        )}
                                                    </span>
                                                </label>
                                                <div className="flex shrink-0 items-center gap-2">
                                                    <Badge
                                                        data-upload-mode-badge={
                                                            encryptInBrowser && isVaultUnlocked
                                                                ? 'protected'
                                                                : 'standard'
                                                        }
                                                        variant={
                                                            encryptInBrowser && isVaultUnlocked
                                                                ? 'secondary'
                                                                : 'outline'
                                                        }
                                                        className={
                                                            encryptInBrowser && isVaultUnlocked
                                                                ? 'border-emerald-500/30 bg-emerald-500/10 text-emerald-700 dark:text-emerald-300'
                                                                : ''
                                                        }
                                                    >
                                                        {
                                                            protectionBadgeCopy(
                                                                encryptInBrowser && isVaultUnlocked
                                                                    ? 'protected'
                                                                    : 'standard',
                                                                locale,
                                                            ).label
                                                        }
                                                    </Badge>
                                                    <Switch
                                                        data-upload-encrypt-toggle
                                                        aria-label={t(
                                                            'Encrypt in browser (Private Vault)',
                                                            'رمزنگاری در مرورگر (Vault خصوصی)',
                                                        )}
                                                        checked={encryptInBrowser && isVaultUnlocked}
                                                        onCheckedChange={(checked) => {
                                                            if (checked && !isVaultUnlocked) {
                                                                setShowUnlock(true);
                                                                setVaultError('');
                                                                return;
                                                            }
                                                            setShowUnlock(false);
                                                            onEncryptInBrowserChange(checked);
                                                        }}
                                                    />
                                                </div>
                                            </div>
                                            {encryptInBrowser && isVaultUnlocked && (
                                                <div className="space-y-1 text-[11px] leading-5 text-muted-foreground">
                                                    <p>
                                                        {t(
                                                            'Files up to 64 MiB are encrypted locally as .roxif (ROXIF001) before upload. Encrypted metadata stays in this browser only.',
                                                            'فایل‌ها تا ۶۴ مگابایت پیش از آپلود به‌صورت محلی با قالب ‎.roxif (ROXIF001) رمزنگاری می‌شوند و فرادادهٔ رمزشده فقط در همین مرورگر نگهداری می‌شود.',
                                                        )}
                                                    </p>
                                                    <p className="text-amber-700 dark:text-amber-300">
                                                        {vaultIrreversibleLossCopy(locale)}
                                                    </p>
                                                </div>
                                            )}
                                            {!isVaultUnlocked && showUnlock && (
                                                <div className="flex flex-wrap items-center gap-2 rounded-lg border border-border/75 bg-background p-2">
                                                    <Input
                                                        type="password"
                                                        data-upload-vault-password
                                                        autoComplete="off"
                                                        placeholder={t('Vault password', 'رمز Vault')}
                                                        value={vaultPassword}
                                                        onChange={(e) => setVaultPassword(e.target.value)}
                                                        className="h-8 min-w-[140px] flex-1 text-xs"
                                                    />
                                                    <Button
                                                        type="button"
                                                        size="sm"
                                                        className="h-8 text-xs"
                                                        loading={vaultUnlocking}
                                                        disabled={!vaultPassword}
                                                        onClick={() => void handleUnlockVault()}
                                                    >
                                                        {t('Unlock', 'باز کردن')}
                                                    </Button>
                                                    {vaultError && (
                                                        <p role="alert" className="w-full text-[11px] text-danger-text">
                                                            {vaultError}
                                                        </p>
                                                    )}
                                                </div>
                                            )}
                                        </>
                                    ) : (
                                        <p className="flex items-center gap-1.5 text-[11px] text-muted-foreground">
                                            <LockKeyhole className="size-3 shrink-0" aria-hidden="true" />
                                            <span>
                                                {t(
                                                    'Standard upload is visible to Telegram.',
                                                    'آپلود معمولی برای تلگرام قابل مشاهده است.',
                                                )}{' '}
                                                <Link
                                                    href="/account?section=vault"
                                                    onClick={() => onOpenChange(false)}
                                                    className="font-medium text-foreground underline underline-offset-2"
                                                >
                                                    {t('Set up Private Vault', 'راه‌اندازی Vault خصوصی')}
                                                </Link>
                                            </span>
                                        </p>
                                    )}
                                </div>
                            )}
                        </div>
                    </div>
                )}

                {showWalkthrough && (
                    <div className="pt-0.5">
                        <OnboardingTutorialClip mode="upload" locale={locale} compact />
                    </div>
                )}

                <details className="text-[11px] text-muted-foreground">
                    <summary className="cursor-pointer font-medium hover:text-foreground">
                        {t('Upload help & limits', 'توضیحات بیشتر و راهنمای آپلود')}
                    </summary>
                    <p className="mt-1.5 leading-5">
                        {t(
                            'Dropped folders keep their path up to 100 files, 1,000 entries and 32 levels. Progress appears in a draggable, compactable floating toast, and full history lives in Settings → History & reports. After a browser reload, pick the exact same file again to continue.',
                            'مسیر پوشه‌های رهاشده تا ۱۰۰ فایل، ۱۰۰۰ مورد و ۳۲ سطح حفظ می‌شود. پیشرفت در یک اعلان شناور و قابل جابه‌جایی نمایش داده می‌شود و تاریخچه کامل در «تنظیمات ← تاریخچه و گزارشات» قرار دارد. اگر صفحه بسته شد، همان فایل را دوباره انتخاب کنید تا از ادامه ارسال شود.',
                        )}
                    </p>
                </details>

                <DialogFooter className="flex-row items-center justify-between gap-2 border-t border-border/60 pt-3">
                    <Button
                        type="button"
                        variant="ghost"
                        size="sm"
                        className="h-8 gap-1.5 text-xs text-muted-foreground hover:text-foreground"
                        aria-expanded={showWalkthrough}
                        onClick={() => setShowWalkthrough((prev) => !prev)}
                    >
                        <PlayCircle className="size-3.5" aria-hidden="true" />
                        {showWalkthrough
                            ? t('Hide quick guide', 'بستن آموزش کوتاه')
                            : t('Quick upload guide', 'آموزش کوتاه آپلود')}
                    </Button>
                    <Button type="button" variant="outline" size="sm" onClick={() => onOpenChange(false)}>
                        {t('Close', 'بستن')}
                    </Button>
                </DialogFooter>
            </DialogContent>
        </Dialog>
    );
}
