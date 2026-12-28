import {
    AlertTriangle,
    ArrowRightLeft,
    Bot,
    CheckCircle2,
    Clock,
    HardDrive,
    KeyRound,
    LogIn,
    Pencil,
    RefreshCw,
    ShieldAlert,
    Trash2,
    UserRound,
    Waypoints,
} from 'lucide-react';
import { useCallback, useEffect, useState } from 'react';
import { useAccountText } from '@/components/account/AccountFields';
import type { TelegramConnectionItem, TelegramRouteStatus } from '@/components/account/TelegramConnectionsSection';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { IconBadge } from '@/components/ui/icon-badge';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { errorLabel, json, mutate } from '@/lib/catalog-ui';
import { disconnectStatusPresentation } from '@/lib/trust-privacy';
import { useLocale } from '@/lib/ui-preferences';
import { toast } from '@ui-sdk/react/toast';
import { TelegramDisconnectGuidance } from './TelegramTrustDisclosures';

export type TelegramConnectionEventItem = {
    id: string;
    event_kind: string;
    severity: string;
    reason_code: string | null;
    summary: string;
    metadata: Record<string, unknown>;
    created_at: string;
};

export type AssignedProxySummary = {
    id: string;
    name: string;
    scheme: string;
    host: string;
    port: number;
    enabled: boolean;
    position: number;
};

export type ConnectionDependencySummary = {
    drives_count: number;
    channel_drives_count: number;
    uploaded_files_count: number;
    active_uploads_count: number;
    indexed_documents_count: number;
    media_chats_count: number;
    active_grants_count: number;
    pending_invites_count: number;
    vault_envelopes_count: number;
    recovery_receipts_count: number;
    pool_memberships_count: number;
    backup_policies_count: number;
    is_default_provider_preference: boolean;
    is_managed_service: boolean;
    is_system_messaging: boolean;
};

export type SafeDeleteStatus = {
    allowed: boolean;
    reasons: string[];
    purge_synced_index_allowed?: boolean;
};

export type ConsolidationCandidate = {
    id: string;
    label: string;
    state: string;
    home_dc: number | null;
    drive_count: number;
};

export type TelegramConnectionDetails = {
    connection: TelegramConnectionItem;
    created_at: string;
    proxies: AssignedProxySummary[];
    route: TelegramRouteStatus;
    dependencies: ConnectionDependencySummary;
    safe_delete: SafeDeleteStatus;
    can_change_account: boolean;
    consolidation_targets: ConsolidationCandidate[];
    events: TelegramConnectionEventItem[];
};

type ConsolidationTransferCounts = {
    drives: number;
    merged_drives: number;
    upload_bindings: number;
    indexed_documents: number;
    deduplicated_documents: number;
    media_chats: number;
    storage_preferences: number;
    backup_policies: number;
    pool_memberships: number;
    vault_envelopes: number;
};

type ConsolidationPreview = {
    eligible: boolean;
    blockers: string[];
    source: { id: string; label: string; state: string; home_dc: number | null };
    target: { id: string; label: string; state: string; home_dc: number | null };
    shared_account_id: string | null;
    will_transfer: ConsolidationTransferCounts;
    remaining_recovery_receipts: number;
};

type ConsolidationResult = {
    source_session_id: string;
    target_session_id: string;
    shared_account_id: string;
    transferred: ConsolidationTransferCounts;
    remaining_recovery_receipts: number;
    source_safe_delete: SafeDeleteStatus;
};

type Props = {
    open: boolean;
    onOpenChange: (open: boolean) => void;
    connection: TelegramConnectionItem;
    busy?: boolean;
    onChanged: () => void | Promise<void>;
    onOpenSignIn?: (connection: TelegramConnectionItem) => void;
    onOpenChangeAccount?: (connection: TelegramConnectionItem) => void;
    onOpenDisconnect?: (connection: TelegramConnectionItem) => void;
    onReconnect?: (connection: TelegramConnectionItem) => void;
    onDeleted?: (id: string) => void;
};

function formatDateTime(iso: string | null | undefined, locale: string): string {
    if (!iso) return '—';
    const d = new Date(iso);
    if (Number.isNaN(d.getTime())) return iso;
    return d.toLocaleString(locale === 'fa' ? 'fa-IR' : 'en-US', {
        dateStyle: 'medium',
        timeStyle: 'short',
    });
}

function hasTransferableDependencies(deps: ConnectionDependencySummary): boolean {
    return (
        deps.drives_count > 0 ||
        deps.uploaded_files_count > 0 ||
        deps.indexed_documents_count > 0 ||
        deps.media_chats_count > 0 ||
        deps.vault_envelopes_count > 0 ||
        deps.pool_memberships_count > 0 ||
        deps.backup_policies_count > 0 ||
        deps.is_default_provider_preference
    );
}

export function TelegramConnectionDetailsDialog({
    open,
    onOpenChange,
    connection,
    busy = false,
    onChanged,
    onOpenSignIn,
    onOpenChangeAccount,
    onOpenDisconnect,
    onReconnect,
    onDeleted,
}: Props) {
    const t = useAccountText();
    const locale = useLocale();
    const [details, setDetails] = useState<TelegramConnectionDetails | null>(null);
    const [loading, setLoading] = useState(false);
    const [loadError, setLoadError] = useState<string | null>(null);
    const [actionError, setActionError] = useState<string | null>(null);
    const [actionBusy, setActionBusy] = useState(false);

    const [renaming, setRenaming] = useState(false);
    const [labelDraft, setLabelDraft] = useState(connection.label);

    const [confirmDelete, setConfirmDelete] = useState(false);
    const [confirmPurgeIndex, setConfirmPurgeIndex] = useState(false);

    const [selectedTargetId, setSelectedTargetId] = useState<string>('');
    const [preview, setPreview] = useState<ConsolidationPreview | null>(null);
    const [previewLoading, setPreviewLoading] = useState(false);
    const [transferConfirmed, setTransferConfirmed] = useState(false);
    const [transferring, setTransferring] = useState(false);

    const loadDetails = useCallback(async () => {
        setLoading(true);
        setLoadError(null);
        try {
            const payload = await json<TelegramConnectionDetails>(
                `/account/telegram-connections/${connection.id}/details`,
            );
            setDetails(payload);
            setLabelDraft(payload.connection.label);
            if (payload.consolidation_targets.length > 0) {
                setSelectedTargetId((prev) =>
                    payload.consolidation_targets.some((c) => c.id === prev)
                        ? prev
                        : payload.consolidation_targets[0].id,
                );
            } else {
                setSelectedTargetId('');
            }
        } catch (error) {
            setLoadError(errorLabel(error, locale));
        } finally {
            setLoading(false);
        }
    }, [connection.id, locale]);

    useEffect(() => {
        if (!open) {
            setRenaming(false);
            setConfirmDelete(false);
            setConfirmPurgeIndex(false);
            setPreview(null);
            setTransferConfirmed(false);
            setActionError(null);
            return;
        }
        setLabelDraft(connection.label);
        void loadDetails();
    }, [open, connection.id, connection.label, loadDetails]);

    const current = details?.connection ?? connection;
    const isPersonal = current.kind === 'personal';
    const isDisconnected = current.state === 'invalidated';
    const isConnected = current.state === 'authorized' && !current.authentication_required;
    const isPending = current.state === 'pending';
    const needsReauth =
        current.state === 'invalid_session' || (current.state === 'authorized' && current.authentication_required);
    const displayTitle =
        current.label || (isPersonal ? t('Personal account', 'حساب شخصی') : t('Bot account', 'حساب ربات'));

    const disconnectInfo = isDisconnected ? disconnectStatusPresentation(current.disconnect_reason_code, locale) : null;
    const statusText = isConnected
        ? t('Connected', 'متصل')
        : isPending
          ? t('Sign-in required', 'در انتظار ورود')
          : isDisconnected && disconnectInfo
            ? disconnectInfo.shortLabel
            : t('Needs re-auth', 'نیاز به ورود مجدد');

    function reasonLabel(code: string | null | undefined, detail: string | null | undefined): string | null {
        if (!code && !detail) return null;
        switch (code) {
            case 'user_disconnected_remote_signed_out':
            case 'user_disconnected_local_only':
                return disconnectStatusPresentation(code, locale).summary;
            case 'user_disconnected':
                return t('Disconnected by account owner.', 'این اتصال توسط مالک حساب قطع شده است.');
            case 'session_invalidated':
                return t(
                    'Telegram revoked or rejected this session key. Reconnect and sign in again.',
                    'تلگرام کلید این نشست را لغو یا رد کرده است. دوباره متصل و وارد شوید.',
                );
            case 'authentication_required':
                return t(
                    'Telegram requires interactive re-authentication on this connection.',
                    'تلگرام برای ادامهٔ کار نیازمند ورود مجدد روی این اتصال است.',
                );
            case 'dc_migration_required':
                return (
                    detail ??
                    t(
                        'Telegram requested a data center migration review.',
                        'تلگرام تغییر دیتاسنتر را برای این اتصال درخواست کرده است.',
                    )
                );
            case 'reset_for_reconnect':
                return t(
                    'Connection was reset and is waiting for sign-in.',
                    'این اتصال بازنشانی شده و در انتظار ورود است.',
                );
            default:
                return detail ?? code ?? null;
        }
    }

    function safeDeleteReasonLabel(code: string): string {
        switch (code) {
            case 'must_disconnect_first':
                return t('Disconnect this connection first.', 'ابتدا این اتصال را قطع کنید.');
            case 'in_use':
                return t(
                    'Connection is currently busy in another process.',
                    'اتصال در پردازش دیگری در حال استفاده است.',
                );
            case 'managed_service':
                return t(
                    'Reserved for Managed Telegram storage.',
                    'این اتصال برای فضای مدیریت‌شدهٔ تلگرام رزرو شده است.',
                );
            case 'has_upload_bindings':
                return t(
                    'Uploaded files still reference this connection.',
                    'فایل‌های آپلودشده هنوز به این اتصال وابسته‌اند.',
                );
            case 'has_recovery_receipts':
                return t(
                    'Crash-recovery audit receipts are linked to this connection.',
                    'سوابق بازیابی نشست به این اتصال وابسته‌اند.',
                );
            case 'has_indexed_documents':
                return t(
                    'Indexed Telegram files are still attached to this connection.',
                    'فایل‌های فهرست‌شدهٔ تلگرام هنوز روی این اتصال قرار دارند.',
                );
            case 'has_media_chats':
                return t(
                    'Music chats are still linked to this connection.',
                    'گفت‌وگوهای موسیقی هنوز به این اتصال وابسته‌اند.',
                );
            case 'has_vault_envelopes':
                return t(
                    'Protected vault envelopes are still linked to this connection.',
                    'کلیدهای خزانهٔ محافظت‌شده هنوز به این اتصال وابسته‌اند.',
                );
            case 'system_messaging':
                return t('Used by system messaging notifications.', 'این اتصال برای پیام‌رسانی سیستمی استفاده می‌شود.');
            default:
                return code;
        }
    }

    function blockerText(code: string): string {
        switch (code) {
            case 'different_kind':
                return t('Both connections must be personal accounts.', 'هر دو اتصال باید حساب شخصی باشند.');
            case 'missing_or_mismatched_account_id':
                return t(
                    'Both connections must belong to the same verified Telegram account ID.',
                    'هر دو اتصال باید متعلق به یک شناسهٔ تلگرام یکسان باشند.',
                );
            case 'target_not_authorized':
                return t(
                    'The active target connection must be authorized and healthy.',
                    'اتصال مقصد باید فعال و بدون خطا باشد.',
                );
            case 'source_in_use':
                return t('Release the source connection lock first.', 'ابتدا قفل اتصال مبدأ را آزاد کنید.');
            case 'source_managed_or_system':
                return t(
                    'Managed or system messaging connections cannot be merged.',
                    'اتصال‌های سرویس یا پیام‌رسانی سیستمی قابل ادغام نیستند.',
                );
            case 'source_has_active_uploads':
                return t('Wait for active uploads to finish first.', 'ابتدا منتظر پایان آپلودهای فعال بمانید.');
            case 'upload_binding_dc_mismatch':
                return t(
                    'Uploaded files belong to a different Telegram data center than the destination.',
                    'فایل‌های آپلودشده روی دیتاسنتر متفاوتی از اتصال مقصد قرار دارند.',
                );
            case 'source_has_active_sharing':
                return t(
                    'Disable sharing and revoke active grants or invites first.',
                    'ابتدا اشتراک‌گذاری، مجوزها و دعوت‌های فعال را لغو کنید.',
                );
            case 'vault_envelope_conflict':
                return t(
                    'Both connections already store encrypted vault envelopes.',
                    'هر دو اتصال دارای پوشش رمزگذاری‌شدهٔ گاوصندوق هستند.',
                );
            default:
                return code;
        }
    }

    function eventKindLabel(kind: string): string {
        switch (kind) {
            case 'connection_created':
            case 'telegram_connection_created':
                return t('Connection created', 'ایجاد اتصال');
            case 'connection_renamed':
                return t('Renamed', 'تغییر نام');
            case 'auth_succeeded':
            case 'telegram_connection_authorized':
                return t('Signed in', 'ورود موفق');
            case 'auth_failed':
                return t('Sign-in failed', 'خطای ورود');
            case 'disconnected':
            case 'telegram_connection_disconnected':
                return t('Disconnected', 'قطع اتصال');
            case 'reconnect_started':
            case 'telegram_connection_reconnected':
                return t('Reset for reconnect', 'بازنشانی برای ورود مجدد');
            case 'session_invalidated':
                return t('Session invalidated', 'ابطال نشست توسط تلگرام');
            case 'auth_required':
                return t('Re-auth required', 'نیاز به ورود مجدد');
            case 'dc_migration_required':
                return t('DC migration review', 'بررسی دیتاسنتر');
            case 'circuit_opened':
                return t('Temporarily paused', 'توقف موقت');
            case 'circuit_reset':
            case 'telegram.circuit.reset':
                return t('Cooldown reset', 'بازنشانی توقف');
            case 'lock_released':
            case 'telegram_session_lock_released':
                return t('Lock released', 'آزادسازی قفل');
            case 'dependencies_transferred_out':
                return t('Data transferred out', 'انتقال داده به اتصال دیگر');
            case 'dependencies_transferred_in':
                return t('Data transferred in', 'دریافت داده از اتصال دیگر');
            default:
                return kind;
        }
    }

    async function handleRename(event: React.FormEvent) {
        event.preventDefault();
        setActionError(null);
        setActionBusy(true);
        try {
            await mutate(`/account/telegram-connections/${current.id}`, 'PATCH', {
                label: labelDraft.trim(),
            });
            setRenaming(false);
            toast.success(t('Connection renamed.', 'نام اتصال تغییر کرد.'));
            await loadDetails();
            await onChanged();
        } catch (error) {
            setActionError(errorLabel(error, locale));
        } finally {
            setActionBusy(false);
        }
    }

    async function handleSafeDelete(purgeSyncedIndex = false) {
        setActionError(null);
        setActionBusy(true);
        try {
            const suffix = purgeSyncedIndex ? '?purge_synced_index=true' : '';
            await mutate(`/account/telegram-connections/${current.id}${suffix}`, 'DELETE');
            toast.success(
                purgeSyncedIndex
                    ? t(
                          'Connection and its synced chat index were deleted.',
                          'اتصال و فهرست چت‌های همگام‌شدهٔ آن حذف شدند.',
                      )
                    : t('Connection deleted.', 'اتصال به‌صورت امن حذف شد.'),
            );
            setConfirmDelete(false);
            setConfirmPurgeIndex(false);
            onOpenChange(false);
            onDeleted?.(current.id);
            await onChanged();
        } catch (error) {
            setActionError(errorLabel(error, locale));
        } finally {
            setActionBusy(false);
        }
    }

    async function handlePreviewConsolidation(targetId: string) {
        if (!targetId) return;
        setActionError(null);
        setPreviewLoading(true);
        setTransferConfirmed(false);
        try {
            const res = await json<ConsolidationPreview>(
                `/account/telegram-connections/${current.id}/consolidation-preview?target_session_id=${encodeURIComponent(targetId)}`,
            );
            setPreview(res);
        } catch (error) {
            setActionError(errorLabel(error, locale));
        } finally {
            setPreviewLoading(false);
        }
    }

    async function handleExecuteConsolidation() {
        if (!preview || !preview.eligible || !preview.shared_account_id || !transferConfirmed) return;
        setActionError(null);
        setTransferring(true);
        try {
            const res = await mutate<ConsolidationResult>(
                `/account/telegram-connections/${current.id}/transfer-dependencies`,
                'POST',
                {
                    target_session_id: preview.target.id,
                    expected_account_id: preview.shared_account_id,
                    confirm: true,
                },
            );
            const movedCount =
                res.transferred.drives +
                res.transferred.upload_bindings +
                res.transferred.indexed_documents +
                res.transferred.media_chats;
            toast.success(
                t(
                    `Transferred ${movedCount} item(s) to connection #${res.target_session_id}.`,
                    `${movedCount} مورد به اتصال شمارهٔ #${res.target_session_id} منتقل شد.`,
                ),
            );
            setPreview(null);
            setTransferConfirmed(false);
            await loadDetails();
            await onChanged();
        } catch (error) {
            setActionError(errorLabel(error, locale));
        } finally {
            setTransferring(false);
        }
    }

    const activeRoute = details?.route;
    const reasonText = reasonLabel(current.disconnect_reason_code, current.disconnect_reason_detail);
    const showConsolidation =
        details != null &&
        details.consolidation_targets.length > 0 &&
        hasTransferableDependencies(details.dependencies);
    const floodSeconds = Math.ceil((current.flood_remaining_ms ?? 0) / 1000);
    const cooldownSeconds = Math.ceil((current.cooldown_remaining_ms ?? 0) / 1000);
    const controlsDisabled = busy || actionBusy || transferring;

    return (
        <Dialog open={open} onOpenChange={onOpenChange}>
            <DialogContent
                data-telegram-dialog="details"
                className="max-h-[90svh] overflow-y-auto sm:max-w-2xl"
                dir={locale === 'fa' ? 'rtl' : 'ltr'}
            >
                <DialogHeader>
                    <div className="flex items-center gap-3">
                        <IconBadge
                            icon={isPersonal ? UserRound : Bot}
                            tone={isDisconnected ? 'slate' : isPersonal ? 'sky' : 'violet'}
                            size="md"
                        />
                        <div className="min-w-0 flex-1">
                            <DialogTitle className="flex flex-wrap items-center gap-2 text-base">
                                <bdi className="truncate">{displayTitle}</bdi>
                                <Badge variant="outline" className="text-[11px] font-normal">
                                    <bdi dir="ltr">#{current.id}</bdi>
                                </Badge>
                                <Badge
                                    variant={isConnected ? 'secondary' : isDisconnected ? 'outline' : 'default'}
                                    className="gap-1.5 text-[11px]"
                                >
                                    <span
                                        aria-hidden="true"
                                        className={`size-1.5 rounded-full ${isConnected ? 'bg-emerald-500' : isDisconnected ? (disconnectInfo?.tone === 'warning' ? 'bg-amber-500' : disconnectInfo?.tone === 'positive' ? 'bg-emerald-500/70' : 'bg-muted-foreground') : 'bg-amber-500'}`}
                                    />
                                    {statusText}
                                </Badge>
                            </DialogTitle>
                            <DialogDescription className="text-xs">
                                {t(
                                    'Account identity, dependent data, active route, and connection history.',
                                    'اطلاعات حساب تلگرام، داده‌های وابسته، مسیر فعال و تاریخچهٔ اتصال.',
                                )}
                            </DialogDescription>
                        </div>
                    </div>
                </DialogHeader>

                {isDisconnected && (
                    <TelegramDisconnectGuidance locale={locale} reasonCode={current.disconnect_reason_code} compact />
                )}

                {actionError && (
                    <p
                        role="alert"
                        className="rounded-lg border border-destructive/30 bg-destructive/10 px-3 py-2 text-xs text-danger-text"
                    >
                        {actionError}
                    </p>
                )}

                {loadError && (
                    <div className="flex items-center justify-between gap-2 rounded-lg border border-amber-500/30 bg-amber-500/10 px-3 py-2 text-xs text-amber-800 dark:text-amber-200">
                        <span>{loadError}</span>
                        <Button type="button" variant="outline" size="sm" onClick={() => void loadDetails()}>
                            {t('Retry', 'تلاش مجدد')}
                        </Button>
                    </div>
                )}

                {(reasonText || floodSeconds > 0 || cooldownSeconds > 0) && !isDisconnected && (
                    <section
                        data-connection-reason
                        className="flex items-start gap-2.5 rounded-lg border border-amber-500/35 bg-amber-500/10 p-3 text-xs text-amber-900 dark:text-amber-100"
                    >
                        <AlertTriangle className="mt-0.5 size-4 shrink-0" aria-hidden="true" />
                        <div className="space-y-1">
                            {reasonText && <p className="font-medium">{reasonText}</p>}
                            {cooldownSeconds > 0 && (
                                <p>
                                    {t(
                                        `Temporary pause active (${cooldownSeconds}s remaining).`,
                                        `توقف موقت فعال است (${cooldownSeconds} ثانیه باقی‌مانده).`,
                                    )}
                                </p>
                            )}
                            {floodSeconds > 0 && (
                                <p>
                                    {t(
                                        `Telegram rate limit active (${floodSeconds}s remaining).`,
                                        `محدودیت موقت تلگرام فعال است (${floodSeconds} ثانیه باقی‌مانده).`,
                                    )}
                                </p>
                            )}
                        </div>
                    </section>
                )}

                {showConsolidation && details && (
                    <section
                        data-connection-consolidation
                        className="space-y-2.5 rounded-xl border border-sky-500/35 bg-sky-500/5 p-3 text-xs"
                    >
                        <div className="flex items-start gap-2">
                            <ArrowRightLeft className="mt-0.5 size-4 shrink-0 text-sky-600 dark:text-sky-400" />
                            <div className="min-w-0 flex-1 space-y-1">
                                <p className="font-semibold">
                                    {t(
                                        'Same Telegram account is active on another connection',
                                        'همین حساب تلگرام روی اتصال دیگری فعال است',
                                    )}
                                </p>
                                <p className="text-muted-foreground">
                                    {t(
                                        'You can safely move dependent drives, file references, indexed documents, and music chats to your active connection after reviewing the preview.',
                                        'می‌توانید درایوها، اتصال فایل‌ها، اسناد فهرست‌شده و گفت‌وگوهای موسیقی را پس از بررسی پیش‌نمایش به اتصال فعال منتقل کنید.',
                                    )}
                                </p>
                            </div>
                        </div>
                        <div className="flex flex-wrap items-center gap-2">
                            {details.consolidation_targets.map((target) => (
                                <Button
                                    key={target.id}
                                    type="button"
                                    size="sm"
                                    variant={selectedTargetId === target.id ? 'secondary' : 'outline'}
                                    className="text-xs"
                                    disabled={controlsDisabled || previewLoading}
                                    onClick={() => {
                                        setSelectedTargetId(target.id);
                                        void handlePreviewConsolidation(target.id);
                                    }}
                                    data-consolidation-preview-btn={target.id}
                                >
                                    {t(
                                        `Preview move to ${target.label || `#${target.id}`} (#${target.id})`,
                                        `پیش‌نمایش انتقال به ${target.label || `#${target.id}`} (#${target.id})`,
                                    )}
                                </Button>
                            ))}
                        </div>
                        {preview && (
                            <div className="space-y-2 rounded-lg border bg-card p-3">
                                <p className="font-medium">
                                    {t(
                                        `Transfer preview: #${preview.source.id} → #${preview.target.id}`,
                                        `پیش‌نمایش انتقال: #${preview.source.id} ← #${preview.target.id}`,
                                    )}
                                </p>
                                <ul className="grid grid-cols-2 gap-1.5 text-[11px] sm:grid-cols-3">
                                    <li>
                                        {t('Drives moved', 'درایوهای انتقالی')}:{' '}
                                        <strong className="tabular-nums">{preview.will_transfer.drives}</strong>
                                    </li>
                                    <li>
                                        {t('Drives merged', 'درایوهای ادغامی')}:{' '}
                                        <strong className="tabular-nums">{preview.will_transfer.merged_drives}</strong>
                                    </li>
                                    <li>
                                        {t('File bindings', 'اتصال فایل‌ها')}:{' '}
                                        <strong className="tabular-nums">
                                            {preview.will_transfer.upload_bindings}
                                        </strong>
                                    </li>
                                    <li>
                                        {t('Indexed files', 'فایل‌های فهرست‌شده')}:{' '}
                                        <strong className="tabular-nums">
                                            {preview.will_transfer.indexed_documents}
                                        </strong>
                                    </li>
                                    <li>
                                        {t('Deduplicated', 'تکراری ادغام‌شده')}:{' '}
                                        <strong className="tabular-nums">
                                            {preview.will_transfer.deduplicated_documents}
                                        </strong>
                                    </li>
                                    <li>
                                        {t('Music chats', 'چت‌های موسیقی')}:{' '}
                                        <strong className="tabular-nums">{preview.will_transfer.media_chats}</strong>
                                    </li>
                                </ul>
                                {preview.blockers.length > 0 ? (
                                    <ul className="space-y-1 rounded-md border border-destructive/30 bg-destructive/10 p-2 text-[11px] text-danger-text">
                                        {preview.blockers.map((b) => (
                                            <li key={b}>• {blockerText(b)}</li>
                                        ))}
                                    </ul>
                                ) : (
                                    <div className="space-y-2 border-t pt-2">
                                        <label className="flex items-start gap-2 text-[11px]">
                                            <input
                                                type="checkbox"
                                                checked={transferConfirmed}
                                                onChange={(e) => setTransferConfirmed(e.target.checked)}
                                                data-consolidation-confirm
                                            />
                                            <span>
                                                {t(
                                                    `I confirm moving these dependencies from #${preview.source.id} to #${preview.target.id} (Telegram ID ${preview.shared_account_id ?? '—'}). This source connection will not be deleted automatically.`,
                                                    `تأیید می‌کنم این وابستگی‌ها از #${preview.source.id} به #${preview.target.id} (شناسهٔ تلگرام ${preview.shared_account_id ?? '—'}) منتقل شوند. اتصال مبدأ خودکار حذف نمی‌شود.`,
                                                )}
                                            </span>
                                        </label>
                                        <div className="flex flex-wrap gap-2">
                                            <Button
                                                type="button"
                                                size="sm"
                                                disabled={!transferConfirmed || transferring}
                                                loading={transferring}
                                                onClick={() => void handleExecuteConsolidation()}
                                                data-consolidation-execute
                                            >
                                                {t('Transfer dependencies now', 'انتقال وابستگی‌ها')}
                                            </Button>
                                            <Button
                                                type="button"
                                                size="sm"
                                                variant="ghost"
                                                disabled={transferring}
                                                onClick={() => {
                                                    setPreview(null);
                                                    setTransferConfirmed(false);
                                                }}
                                            >
                                                {t('Cancel', 'انصراف')}
                                            </Button>
                                        </div>
                                    </div>
                                )}
                            </div>
                        )}
                    </section>
                )}

                <section className="space-y-2 rounded-xl border bg-muted/15 p-3">
                    <h3 className="text-xs font-semibold">{t('Account identity & dates', 'هویت حساب و تاریخ‌ها')}</h3>
                    <dl className="grid grid-cols-1 gap-x-4 gap-y-2 text-xs sm:grid-cols-2">
                        <div className="flex justify-between gap-2">
                            <dt className="text-muted-foreground">{t('Account name', 'نام حساب')}</dt>
                            <dd className="truncate font-medium">
                                <bdi>{current.account_display_name ?? '—'}</bdi>
                            </dd>
                        </div>
                        <div className="flex justify-between gap-2">
                            <dt className="text-muted-foreground">{t('Username', 'نام کاربری')}</dt>
                            <dd dir="ltr" className="truncate font-medium">
                                {current.account_username ? `@${current.account_username}` : '—'}
                            </dd>
                        </div>
                        <div className="flex justify-between gap-2">
                            <dt className="text-muted-foreground">{t('Telegram ID', 'شناسهٔ عددی تلگرام')}</dt>
                            <dd dir="ltr" className="font-mono font-medium">
                                {current.account_id ?? '—'}
                            </dd>
                        </div>
                        <div className="flex justify-between gap-2">
                            <dt className="text-muted-foreground">{t('Phone (masked)', 'شماره تلفن (ماسک‌شده)')}</dt>
                            <dd dir="ltr" className="font-mono font-medium">
                                {current.masked_phone ?? t('Not recorded', 'ثبت نشده')}
                            </dd>
                        </div>
                        <div className="flex justify-between gap-2">
                            <dt className="text-muted-foreground">{t('First connected', 'اولین اتصال')}</dt>
                            <dd className="tabular-nums">{formatDateTime(current.first_connected_at, locale)}</dd>
                        </div>
                        <div className="flex justify-between gap-2">
                            <dt className="text-muted-foreground">{t('Last sign-in', 'آخرین ورود موفق')}</dt>
                            <dd className="tabular-nums">{formatDateTime(current.last_authorized_at, locale)}</dd>
                        </div>
                        <div className="flex justify-between gap-2">
                            <dt className="text-muted-foreground">{t('Home DC', 'دیتاسنتر')}</dt>
                            <dd dir="ltr" className="tabular-nums">
                                {current.home_dc ? `DC ${current.home_dc}` : '—'}
                            </dd>
                        </div>
                        {current.disconnected_at && (
                            <div className="flex justify-between gap-2">
                                <dt className="text-muted-foreground">{t('Disconnected at', 'تاریخ قطع اتصال')}</dt>
                                <dd className="tabular-nums">{formatDateTime(current.disconnected_at, locale)}</dd>
                            </div>
                        )}
                    </dl>
                </section>

                <section className="space-y-2">
                    <h3 className="flex items-center gap-1.5 text-xs font-semibold">
                        <HardDrive className="size-3.5 text-muted-foreground" aria-hidden="true" />
                        {t('Dependent data', 'داده‌های وابسته')}
                    </h3>
                    {loading && !details ? (
                        <div className="h-16 animate-pulse rounded-xl bg-muted/60" />
                    ) : details ? (
                        <div className="grid grid-cols-2 gap-2 text-xs sm:grid-cols-4">
                            {[
                                [t('Drives', 'درایوها'), details.dependencies.drives_count],
                                [t('Channels', 'کانال‌ها'), details.dependencies.channel_drives_count],
                                [t('Uploaded files', 'فایل‌های آپلودشده'), details.dependencies.uploaded_files_count],
                                [t('Indexed files', 'فایل‌های فهرست‌شده'), details.dependencies.indexed_documents_count],
                                [t('Music chats', 'چت‌های موسیقی'), details.dependencies.media_chats_count],
                                [
                                    t('Grants / invites', 'اشتراک / دعوت'),
                                    details.dependencies.active_grants_count +
                                        details.dependencies.pending_invites_count,
                                ],
                                [t('Vault envelopes', 'پوشش گاوصندوق'), details.dependencies.vault_envelopes_count],
                                [t('Recovery logs', 'سوابق بازیابی'), details.dependencies.recovery_receipts_count],
                            ].map(([label, val]) => (
                                <div key={String(label)} className="rounded-lg border bg-card px-2.5 py-2">
                                    <p className="text-[11px] text-muted-foreground">{label}</p>
                                    <p className="mt-0.5 text-sm font-semibold tabular-nums">{val}</p>
                                </div>
                            ))}
                        </div>
                    ) : null}
                </section>

                <section className="space-y-2 rounded-xl border bg-muted/15 p-3 text-xs">
                    <h3 className="flex items-center gap-1.5 font-semibold">
                        <Waypoints className="size-3.5 text-muted-foreground" aria-hidden="true" />
                        {t('Proxy & active route', 'پروکسی و مسیر فعال')}
                    </h3>
                    {details ? (
                        details.proxies.length === 0 ? (
                            <p className="text-muted-foreground">
                                {activeRoute?.mode === 'direct'
                                    ? t('No proxy assigned (direct mode active).', 'پروکسی تنظیم نشده (حالت مستقیم).')
                                    : t('No proxy profiles assigned.', 'پروکسی‌ای برای این اتصال ثبت نشده است.')}
                            </p>
                        ) : (
                            <ul className="space-y-1">
                                {details.proxies.map((proxy, idx) => {
                                    const active = activeRoute?.active_proxies.some((a) => a.id === proxy.id);
                                    return (
                                        <li
                                            key={proxy.id}
                                            className="flex flex-wrap items-center justify-between gap-2 rounded-md border bg-card px-2.5 py-1.5"
                                        >
                                            <span className="flex items-center gap-1.5">
                                                <span className="text-muted-foreground tabular-nums">{idx + 1}.</span>
                                                <bdi className="font-medium">{proxy.name}</bdi>
                                                <span dir="ltr" className="font-mono text-[11px] text-muted-foreground">
                                                    {proxy.scheme}://{proxy.host}:{proxy.port}
                                                </span>
                                            </span>
                                            <span className="flex items-center gap-1">
                                                {active && (
                                                    <Badge variant="secondary" className="text-[10px]">
                                                        {t('Active', 'فعال')}
                                                    </Badge>
                                                )}
                                                {!proxy.enabled && (
                                                    <Badge variant="outline" className="text-[10px]">
                                                        {t('Disabled', 'غیرفعال')}
                                                    </Badge>
                                                )}
                                            </span>
                                        </li>
                                    );
                                })}
                            </ul>
                        )
                    ) : (
                        <p className="text-muted-foreground">{t('Loading routes…', 'در حال بارگذاری مسیرها…')}</p>
                    )}
                </section>

                <section className="space-y-2 border-t pt-3">
                    <div className="flex flex-wrap items-center gap-2">
                        <Button
                            type="button"
                            variant="outline"
                            size="sm"
                            className="text-xs"
                            disabled={controlsDisabled}
                            onClick={() => {
                                setLabelDraft(current.label);
                                setRenaming((v) => !v);
                            }}
                            data-details-rename-toggle
                        >
                            <Pencil className="size-3.5" aria-hidden="true" />
                            {t('Rename', 'تغییر نام')}
                        </Button>
                        {isPending && onOpenSignIn && (
                            <Button
                                type="button"
                                size="sm"
                                className="text-xs"
                                disabled={controlsDisabled}
                                onClick={() => {
                                    onOpenChange(false);
                                    onOpenSignIn(current);
                                }}
                            >
                                <LogIn className="size-3.5" aria-hidden="true" />
                                {t('Sign in', 'ورود')}
                            </Button>
                        )}
                        {(isDisconnected || needsReauth) && onReconnect && (
                            <Button
                                type="button"
                                size="sm"
                                className="text-xs"
                                disabled={controlsDisabled || current.in_use}
                                onClick={() => {
                                    onOpenChange(false);
                                    onReconnect(current);
                                }}
                            >
                                <RefreshCw className="size-3.5" aria-hidden="true" />
                                {t('Reconnect', 'اتصال مجدد')}
                            </Button>
                        )}
                        {details?.can_change_account && onOpenChangeAccount && (
                            <Button
                                type="button"
                                variant="outline"
                                size="sm"
                                className="text-xs"
                                disabled={controlsDisabled}
                                onClick={() => {
                                    onOpenChange(false);
                                    onOpenChangeAccount(current);
                                }}
                            >
                                <KeyRound className="size-3.5" aria-hidden="true" />
                                {t('Change account', 'تغییر حساب')}
                            </Button>
                        )}
                        {!isDisconnected && onOpenDisconnect && (
                            <Button
                                type="button"
                                variant="outline"
                                size="sm"
                                className="text-xs text-destructive hover:text-destructive"
                                disabled={controlsDisabled}
                                onClick={() => {
                                    onOpenChange(false);
                                    onOpenDisconnect(current);
                                }}
                            >
                                <ShieldAlert className="size-3.5" aria-hidden="true" />
                                {t('Disconnect', 'قطع اتصال')}
                            </Button>
                        )}
                        {isDisconnected && details?.safe_delete.allowed && (
                            <Button
                                type="button"
                                variant="destructive"
                                size="sm"
                                className="text-xs"
                                disabled={controlsDisabled}
                                onClick={() => setConfirmDelete(true)}
                                data-details-safe-delete
                            >
                                <Trash2 className="size-3.5" aria-hidden="true" />
                                {t('Safe delete', 'حذف امن')}
                            </Button>
                        )}
                    </div>

                    {renaming && (
                        <form onSubmit={(e) => void handleRename(e)} className="flex flex-wrap items-end gap-2 pt-1">
                            <div className="min-w-48 flex-1 space-y-1">
                                <Label htmlFor="details-rename-input" className="text-xs">
                                    {t('New label', 'نام جدید اتصال')}
                                </Label>
                                <Input
                                    id="details-rename-input"
                                    value={labelDraft}
                                    onChange={(e) => setLabelDraft(e.target.value)}
                                    maxLength={120}
                                    data-details-rename-input
                                />
                            </div>
                            <Button type="submit" size="sm" disabled={actionBusy} loading={actionBusy}>
                                {t('Save', 'ذخیره')}
                            </Button>
                            <Button
                                type="button"
                                variant="ghost"
                                size="sm"
                                disabled={actionBusy}
                                onClick={() => setRenaming(false)}
                            >
                                {t('Cancel', 'انصراف')}
                            </Button>
                        </form>
                    )}

                    {confirmDelete && (
                        <div className="space-y-2 rounded-lg border border-destructive/30 bg-destructive/10 p-3 text-xs">
                            <p className="font-medium text-danger-text">
                                {t(
                                    'This empty disconnected connection will be permanently removed.',
                                    'این اتصال قطع‌شده و خالی برای همیشه حذف خواهد شد.',
                                )}
                            </p>
                            <div className="flex gap-2">
                                <Button
                                    type="button"
                                    variant="destructive"
                                    size="sm"
                                    disabled={actionBusy}
                                    loading={actionBusy}
                                    onClick={() => void handleSafeDelete()}
                                    data-details-safe-delete-confirm
                                >
                                    {t('Confirm delete', 'تأیید حذف امن')}
                                </Button>
                                <Button
                                    type="button"
                                    variant="ghost"
                                    size="sm"
                                    disabled={actionBusy}
                                    onClick={() => setConfirmDelete(false)}
                                >
                                    {t('Cancel', 'انصراف')}
                                </Button>
                            </div>
                        </div>
                    )}

                    {details && !details.safe_delete.allowed && isDisconnected && (
                        <div className="space-y-2 rounded-lg border bg-muted/20 p-2.5 text-[11px] text-muted-foreground">
                            <div>
                                <p className="mb-1 font-medium text-foreground">
                                    {t('Safe delete is currently blocked:', 'حذف امن در حال حاضر ممکن نیست:')}
                                </p>
                                <ul className="space-y-0.5">
                                    {details.safe_delete.reasons.map((r) => (
                                        <li key={r}>• {safeDeleteReasonLabel(r)}</li>
                                    ))}
                                </ul>
                            </div>
                            {details.safe_delete.purge_synced_index_allowed && (
                                <div className="space-y-2 border-t pt-2">
                                    <label className="flex cursor-pointer items-start gap-2 text-foreground">
                                        <input
                                            type="checkbox"
                                            className="mt-0.5"
                                            checked={confirmPurgeIndex}
                                            disabled={actionBusy}
                                            onChange={(e) => setConfirmPurgeIndex(e.target.checked)}
                                            data-details-purge-index-checkbox
                                        />
                                        <span>
                                            {t(
                                                'This connection has 0 uploaded files. I confirm clearing only its synced chat index and deleting this connection (playlists remain intact; music chats will be unlinked).',
                                                'هیچ فایل آپلودشده‌ای روی این اتصال نیست. تأیید می‌کنم فقط فهرست چت‌های همگام‌شده پاک شود و این اتصال حذف گردد (پلی‌لیست‌ها حفظ می‌شوند و چت‌های موسیقی فقط از این اتصال جدا می‌شوند).',
                                            )}
                                        </span>
                                    </label>
                                    <Button
                                        type="button"
                                        variant="destructive"
                                        size="sm"
                                        disabled={!confirmPurgeIndex || actionBusy}
                                        loading={actionBusy}
                                        onClick={() => void handleSafeDelete(true)}
                                        data-details-purge-index-confirm
                                    >
                                        {t('Clear synced index & delete', 'پاک‌سازی فهرست و حذف اتصال')}
                                    </Button>
                                </div>
                            )}
                        </div>
                    )}
                    {details && details.safe_delete.allowed && (
                        <p className="flex items-center gap-1.5 text-[11px] text-emerald-700 dark:text-emerald-300">
                            <CheckCircle2 className="size-3.5" aria-hidden="true" />
                            {t(
                                'No dependent files or chats remain. Safe delete is available.',
                                'هیچ فایل یا چت وابسته‌ای باقی نمانده و حذف امن مجاز است.',
                            )}
                        </p>
                    )}
                </section>

                <section className="space-y-2 border-t pt-3">
                    <h3 className="flex items-center gap-1.5 text-xs font-semibold">
                        <Clock className="size-3.5 text-muted-foreground" aria-hidden="true" />
                        {t('Sign-in & error history', 'تاریخچهٔ ورود و خطاها')}
                    </h3>
                    {details && details.events.length === 0 ? (
                        <p className="text-xs text-muted-foreground">
                            {t('No events recorded yet.', 'هنوز رویدادی ثبت نشده است.')}
                        </p>
                    ) : details ? (
                        <ol className="max-h-52 space-y-1.5 overflow-y-auto pe-1 text-xs">
                            {details.events.map((ev) => (
                                <li
                                    key={ev.id}
                                    className="flex items-start gap-2 rounded-lg border bg-card px-2.5 py-2"
                                >
                                    <span
                                        aria-hidden="true"
                                        className={`mt-1.5 size-2 shrink-0 rounded-full ${
                                            ev.severity === 'error'
                                                ? 'bg-destructive'
                                                : ev.severity === 'warning'
                                                  ? 'bg-amber-500'
                                                  : 'bg-emerald-500'
                                        }`}
                                    />
                                    <div className="min-w-0 flex-1">
                                        <div className="flex flex-wrap items-center justify-between gap-1">
                                            <span className="font-medium">{eventKindLabel(ev.event_kind)}</span>
                                            <time className="text-[11px] tabular-nums text-muted-foreground">
                                                {formatDateTime(ev.created_at, locale)}
                                            </time>
                                        </div>
                                        <p className="mt-0.5 text-[11px] text-muted-foreground">{ev.summary}</p>
                                    </div>
                                </li>
                            ))}
                        </ol>
                    ) : null}
                </section>
            </DialogContent>
        </Dialog>
    );
}
