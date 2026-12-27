import { Check, Copy, RefreshCw, ShieldAlert, Trash2, Users } from 'lucide-react';
import { useEffect, useId, useRef, useState } from 'react';
import { useAccountText } from '@/components/account/AccountFields';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { errorLabel, json, mutate, RequestError } from '@/lib/catalog-ui';
import { storageSize } from '@/lib/storage-usage';
import { useLocale } from '@/lib/ui-preferences';

const endpoint = '/account/telegram-group-drives';

type DeletionPolicy = 'retain_telegram' | 'delete_telegram';
type GrantScope = 'family' | 'workspace';
type GrantRole = 'viewer' | 'uploader' | 'manager';

type GroupChallengeStatus = {
    id: string;
    label: string;
    deletion_policy: DeletionPolicy;
    workspace_id: string | null;
    state: 'issued' | 'observed' | 'expired';
    group_chat_id: string | null;
    group_title: string | null;
    owner_verified: boolean;
    service_rights_verified: boolean;
    group_private_verified: boolean;
};

type StartedChallenge = {
    id: string;
    label: string;
    deletion_policy: DeletionPolicy;
    workspace_id: string | null;
    service_username: string;
    code: string;
    quota_mib: number;
    max_file_mib: number;
};

type GroupGrant = {
    id: string;
    drive_id: string;
    grantee_email: string;
    grantee_name: string;
    scope: GrantScope;
    workspace_id: string | null;
    workspace_name: string | null;
    role: GrantRole;
    state: 'active' | 'revoked';
    is_self: boolean;
    created_at_unix: string;
};

type GroupDrive = {
    id: string;
    label: string;
    destination_chat_id: string;
    destination_title: string | null;
    state: 'active' | 'permission_lost' | 'revoked';
    deletion_policy: DeletionPolicy;
    workspace_id: string | null;
    workspace_name: string | null;
    access_role: 'owner' | GrantRole;
    permission_loss_reason: string | null;
    recovery_requested: boolean;
    rights_verified_at_unix: string | null;
    quota_mib: number;
    max_file_mib: number;
    used_bytes: string;
    transfers_enabled: boolean;
    can_write: boolean;
    grants: GroupGrant[];
};

type Overview = {
    paired: boolean;
    group_drives_allowed: boolean;
    service_username: string | null;
    active_challenge: GroupChallengeStatus | null;
    owned_drives: GroupDrive[];
    shared_drives: GroupDrive[];
};

function formatMiB(mib: number): string {
    return storageSize(BigInt(Math.max(0, mib)) * 1_048_576n);
}

function formatUsed(raw: string): string {
    try {
        const value = BigInt(raw);
        return storageSize(value < 0n ? 0n : value);
    } catch {
        return raw;
    }
}

export function ManagedGroupDrives() {
    const t = useAccountText();
    const locale = useLocale();
    const labelInputId = useId();
    const [overview, setOverview] = useState<Overview>();
    const [draft, setDraft] = useState<StartedChallenge>();
    const [label, setLabel] = useState('');
    const [deletionPolicy, setDeletionPolicy] = useState<DeletionPolicy>('retain_telegram');
    const [openGrantsId, setOpenGrantsId] = useState<string | null>(null);
    const [grantEmail, setGrantEmail] = useState('');
    const [grantScope, setGrantScope] = useState<GrantScope>('family');
    const [grantWorkspaceId, setGrantWorkspaceId] = useState('');
    const [grantRole, setGrantRole] = useState<GrantRole>('viewer');
    const [copied, setCopied] = useState(false);
    const [busy, setBusy] = useState(false);
    const [notice, setNotice] = useState('');
    const [error, setError] = useState('');
    const [refresh, setRefresh] = useState(0);
    const generation = useRef(0);

    const challenge = overview?.active_challenge ?? null;
    const challengePending = challenge?.state === 'issued' || challenge?.state === 'observed';
    const anyRecovering =
        overview?.owned_drives.some((d) => d.state === 'permission_lost' && d.recovery_requested) ?? false;

    useEffect(() => {
        if (busy) return;
        const controller = new AbortController();
        let timer: ReturnType<typeof setTimeout>;
        const request = generation.current;
        async function read() {
            try {
                const current = await json<Overview>(endpoint, { signal: controller.signal });
                if (controller.signal.aborted || request !== generation.current) return;
                setOverview(current);
                if (current.active_challenge?.state !== 'issued') {
                    setDraft(undefined);
                }
                const shouldPoll =
                    current.active_challenge?.state === 'issued' ||
                    current.active_challenge?.state === 'observed' ||
                    current.owned_drives.some((d) => d.state === 'permission_lost' && d.recovery_requested);
                if (shouldPoll) {
                    timer = setTimeout(read, 8000);
                }
            } catch (e) {
                if (!controller.signal.aborted && request === generation.current) {
                    setError(errorLabel(e, locale));
                }
            }
        }
        void read();
        return () => {
            controller.abort();
            clearTimeout(timer);
        };
    }, [busy, locale, refresh]);

    function roleLabel(role: 'owner' | GrantRole): string {
        switch (role) {
            case 'owner':
                return t('Owner', 'مالک');
            case 'manager':
                return t('Manager', 'مدیر');
            case 'uploader':
                return t('Uploader', 'بارگذار');
            case 'viewer':
                return t('Viewer', 'مشاهده‌گر');
        }
    }

    function policyLabel(policy: DeletionPolicy): string {
        return policy === 'retain_telegram'
            ? t('Keep Telegram messages on purge', 'نگهداری پیام‌های تلگرام هنگام حذف')
            : t('Delete Telegram messages on purge', 'حذف پیام‌های تلگرام هنگام پاک‌سازی');
    }

    function lossReasonText(reason: string | null): string {
        switch (reason) {
            case 'service_left':
                return t('The service account is no longer in the group.', 'حساب سرویس دیگر عضو گروه نیست.');
            case 'service_not_admin':
            case 'service_missing_delete_rights':
                return t(
                    'Restore admin Delete Messages permission for the service account.',
                    'دسترسی ادمین «حذف پیام‌ها» را برای حساب سرویس بازگردانید.',
                );
            case 'service_send_restricted':
                return t(
                    'Restore permission for the service account to send messages and media.',
                    'اجازه ارسال پیام و رسانه را برای حساب سرویس بازگردانید.',
                );
            case 'owner_not_creator':
                return t(
                    'Only the group creator account can own this Group Drive.',
                    'فقط سازنده گروه می‌تواند مالک این درایو گروهی باشد.',
                );
            case 'group_not_private':
                return t('Switch the group back to private mode.', 'گروه را دوباره به حالت خصوصی تغییر دهید.');
            default:
                return t(
                    'Permissions changed. Restore access and request re-check.',
                    'دسترسی‌ها تغییر کرده‌اند. مجوزها را اصلاح و بررسی مجدد درخواست کنید.',
                );
        }
    }

    async function startChallenge() {
        const trimmed = label.trim();
        if (!trimmed) {
            setError(t('Enter a name for the Private Group Drive.', 'یک نام برای درایو گروه خصوصی وارد کنید.'));
            return;
        }
        generation.current += 1;
        setBusy(true);
        setError('');
        setNotice('');
        try {
            const started = await mutate<StartedChallenge>(`${endpoint}/challenges`, 'POST', {
                label: trimmed,
                deletion_policy: deletionPolicy,
            });
            setDraft(started);
            setLabel('');
            setRefresh((v) => v + 1);
        } catch (e) {
            setError(errorLabel(e, locale));
        } finally {
            setBusy(false);
        }
    }

    async function copyCode(value: string) {
        try {
            await navigator.clipboard.writeText(value);
            setCopied(true);
            setTimeout(() => setCopied(false), 2000);
        } catch {
            setError(
                t(
                    'Could not copy automatically. Copy the code manually.',
                    'کپی خودکار انجام نشد؛ کد را دستی کپی کنید.',
                ),
            );
        }
    }

    async function confirmChallenge() {
        if (!challenge?.group_chat_id) return;
        generation.current += 1;
        setBusy(true);
        setError('');
        setNotice('');
        try {
            await mutate<GroupDrive>(`${endpoint}/challenges/${challenge.id}/confirm`, 'POST', {
                group_chat_id: challenge.group_chat_id,
            });
            setDraft(undefined);
            setNotice(t('Private Group Drive connected.', 'درایو گروه خصوصی متصل شد.'));
            setRefresh((v) => v + 1);
        } catch (e) {
            setError(errorLabel(e, locale));
        } finally {
            setBusy(false);
        }
    }

    async function cancelChallenge() {
        if (!challenge) return;
        generation.current += 1;
        setBusy(true);
        setError('');
        setNotice('');
        try {
            await mutate<void>(`${endpoint}/challenges/${challenge.id}`, 'DELETE');
            setDraft(undefined);
            setRefresh((v) => v + 1);
        } catch (e) {
            setError(errorLabel(e, locale));
        } finally {
            setBusy(false);
        }
    }

    async function toggleDeletionPolicy(drive: GroupDrive) {
        const next: DeletionPolicy =
            drive.deletion_policy === 'retain_telegram' ? 'delete_telegram' : 'retain_telegram';
        generation.current += 1;
        setBusy(true);
        setError('');
        setNotice('');
        try {
            const updated = await mutate<GroupDrive>(`${endpoint}/${drive.id}/policy`, 'PATCH', {
                deletion_policy: next,
            });
            setOverview((current) =>
                current
                    ? {
                          ...current,
                          owned_drives: current.owned_drives.map((d) => (d.id === updated.id ? updated : d)),
                      }
                    : current,
            );
            setNotice(t('Deletion policy updated.', 'سیاست حذف به‌روزرسانی شد.'));
        } catch (e) {
            setError(errorLabel(e, locale));
        } finally {
            setBusy(false);
        }
    }

    async function submitGrant(drive: GroupDrive) {
        const email = grantEmail.trim();
        if (!email) {
            setError(t('Enter a collaborator email address.', 'ایمیل همکار را وارد کنید.'));
            return;
        }
        if (grantScope === 'workspace' && !grantWorkspaceId.trim()) {
            setError(t('Enter a workspace ID for workspace-scoped access.', 'شناسه فضای کاری را وارد کنید.'));
            return;
        }
        generation.current += 1;
        setBusy(true);
        setError('');
        setNotice('');
        try {
            const created = await mutate<GroupGrant>(`${endpoint}/${drive.id}/grants`, 'POST', {
                email,
                scope: grantScope,
                ...(grantScope === 'workspace' ? { workspace_id: grantWorkspaceId.trim() } : {}),
                role: grantRole,
            });
            setGrantEmail('');
            setGrantWorkspaceId('');
            setOverview((current) => {
                if (!current) return current;
                const attach = (list: GroupDrive[]) =>
                    list.map((d) => (d.id === drive.id ? { ...d, grants: [created, ...d.grants] } : d));
                return {
                    ...current,
                    owned_drives: attach(current.owned_drives),
                    shared_drives: attach(current.shared_drives),
                };
            });
            setNotice(t('Access grant added.', 'مجوز دسترسی اضافه شد.'));
        } catch (e) {
            if (e instanceof RequestError) {
                setError(errorLabel(e, locale));
            } else {
                setError(errorLabel(e, locale));
            }
        } finally {
            setBusy(false);
        }
    }

    async function revokeGrant(driveId: string, grantId: string, isSelf: boolean) {
        generation.current += 1;
        setBusy(true);
        setError('');
        setNotice('');
        try {
            await mutate<void>(`${endpoint}/${driveId}/grants/${grantId}`, 'DELETE');
            setOverview((current) => {
                if (!current) return current;
                if (isSelf) {
                    return {
                        ...current,
                        shared_drives: current.shared_drives.filter((d) => d.id !== driveId),
                    };
                }
                const prune = (list: GroupDrive[]) =>
                    list.map((d) =>
                        d.id === driveId ? { ...d, grants: d.grants.filter((g) => g.id !== grantId) } : d,
                    );
                return {
                    ...current,
                    owned_drives: prune(current.owned_drives),
                    shared_drives: prune(current.shared_drives),
                };
            });
            setNotice(
                isSelf
                    ? t('Left shared Group Drive.', 'از درایو گروهی مشترک خارج شدید.')
                    : t('Access revoked.', 'دسترسی لغو شد.'),
            );
        } catch (e) {
            setError(errorLabel(e, locale));
        } finally {
            setBusy(false);
        }
    }

    async function requestRecovery(driveId: string) {
        generation.current += 1;
        setBusy(true);
        setError('');
        setNotice('');
        try {
            const updated = await mutate<GroupDrive>(`${endpoint}/${driveId}/recover`, 'POST');
            setOverview((current) =>
                current
                    ? {
                          ...current,
                          owned_drives: current.owned_drives.map((d) => (d.id === updated.id ? updated : d)),
                      }
                    : current,
            );
            setNotice(t('Permission re-check queued.', 'بررسی مجدد دسترسی‌ها در صف قرار گرفت.'));
        } catch (e) {
            setError(errorLabel(e, locale));
        } finally {
            setBusy(false);
        }
    }

    async function revokeDrive(driveId: string) {
        generation.current += 1;
        setBusy(true);
        setError('');
        setNotice('');
        try {
            await mutate<void>(`${endpoint}/${driveId}`, 'DELETE');
            setNotice(
                t(
                    'Group Drive disconnected. Existing catalog metadata and Telegram messages were retained.',
                    'درایو گروهی قطع شد. فراداده کاتالوگ و پیام‌های تلگرام حفظ شدند.',
                ),
            );
            setRefresh((v) => v + 1);
        } catch (e) {
            setError(errorLabel(e, locale));
        } finally {
            setBusy(false);
        }
    }

    if (
        !overview ||
        (!overview.group_drives_allowed &&
            !challengePending &&
            overview.owned_drives.length === 0 &&
            overview.shared_drives.length === 0)
    ) {
        return null;
    }

    return (
        <section
            className="space-y-3 rounded-xl border border-border/75 bg-card p-4 shadow-xs"
            aria-labelledby="managed-group-drives-title"
            data-managed-group-drives
        >
            <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex items-center gap-2">
                    <Users className="size-4 text-muted-foreground" aria-hidden="true" />
                    <h2 className="text-sm font-semibold" id="managed-group-drives-title">
                        {t('Private Group Drives', 'درایوهای گروه خصوصی')}
                    </h2>
                </div>
                <Button
                    type="button"
                    size="sm"
                    variant="outline"
                    disabled={busy}
                    onClick={() => setRefresh((v) => v + 1)}
                >
                    <RefreshCw className="size-3.5" aria-hidden="true" />
                    {t('Refresh', 'بازخوانی')}
                </Button>
            </div>

            <p className="text-xs text-muted-foreground">
                {t(
                    'Link a private Telegram supergroup you created for family or workspace storage. Telegram group membership alone grants no RoxiFile web access.',
                    'یک سوپرگروه خصوصی تلگرام که خودتان ساخته‌اید را برای خانواده یا فضای کاری متصل کنید. عضویت در گروه تلگرام به‌تنهایی هیچ دسترسی وبی در RoxiFile ایجاد نمی‌کند.',
                )}
            </p>
            <p className="flex items-start gap-2 rounded-md border border-amber-500/30 bg-amber-500/10 p-2.5 text-xs text-foreground">
                <ShieldAlert className="mt-0.5 size-4 shrink-0 text-amber-600 dark:text-amber-400" aria-hidden="true" />
                <span>
                    {t(
                        'Standard group uploads and Telegram Inbox imports are plaintext to the service account and group participants. For browser-encrypted files (.roxif), use ',
                        'آپلودهای معمولی گروه و فایل‌های واردشده از صندوق ورودی تلگرام برای حساب سرویس و اعضای گروه رمزنشده هستند. برای رمزنگاری سمت مرورگر (‎.roxif)، از ',
                    )}
                    <a href="/account?section=vault" className="underline underline-offset-2">
                        {t('Private Vault', 'Vault رمزنگاری‌شده')}
                    </a>
                    {t('.', ' استفاده کنید.')}
                </span>
            </p>

            {notice && (
                <p role="status" className="text-xs text-foreground">
                    {notice}
                </p>
            )}
            {error && (
                <p role="alert" className="text-xs text-destructive">
                    {error}
                </p>
            )}

            {overview.group_drives_allowed && !challengePending && (
                <div className="space-y-2 rounded-md border bg-muted/20 p-3">
                    <div className="grid gap-2 sm:grid-cols-[minmax(0,1fr)_auto]">
                        <div className="space-y-1">
                            <Label htmlFor={labelInputId} className="text-xs">
                                {t('Group Drive name', 'نام درایو گروهی')}
                            </Label>
                            <Input
                                id={labelInputId}
                                value={label}
                                maxLength={120}
                                disabled={busy}
                                placeholder={t('e.g. Family Backup', 'مثلاً پشتیبان خانواده')}
                                onChange={(e) => setLabel(e.target.value)}
                            />
                        </div>
                        <div className="flex items-end gap-2">
                            <Button
                                type="button"
                                size="sm"
                                variant={deletionPolicy === 'retain_telegram' ? 'secondary' : 'outline'}
                                disabled={busy}
                                onClick={() =>
                                    setDeletionPolicy((p) =>
                                        p === 'retain_telegram' ? 'delete_telegram' : 'retain_telegram',
                                    )
                                }
                            >
                                {deletionPolicy === 'retain_telegram'
                                    ? t('Keep Telegram', 'نگهداری پیام')
                                    : t('Delete Telegram', 'حذف پیام')}
                            </Button>
                            <Button type="button" size="sm" disabled={busy} onClick={() => void startChallenge()}>
                                {t('Link private group', 'اتصال گروه خصوصی')}
                            </Button>
                        </div>
                    </div>
                </div>
            )}

            {challenge && challengePending && (
                <div className="space-y-2 rounded-md border border-border bg-muted/30 p-3 text-xs">
                    <div className="flex flex-wrap items-center justify-between gap-2">
                        <span className="font-medium">{challenge.label}</span>
                        <Badge variant={challenge.state === 'observed' ? 'secondary' : 'outline'}>
                            {challenge.state === 'observed'
                                ? t('Ready to confirm', 'آماده تأیید')
                                : t('Waiting for message', 'در انتظار پیام')}
                        </Badge>
                    </div>
                    {draft && (
                        <>
                            <p className="text-muted-foreground">
                                {t(
                                    `Add @${draft.service_username} as an admin with Delete Messages right in your private supergroup, then send the code below as a regular (non-anonymous) message.`,
                                    `اکانت @${draft.service_username} را به‌عنوان ادمین با دسترسی «حذف پیام‌ها» به سوپرگروه خصوصی اضافه کنید و کد زیر را به‌صورت پیام معمولی (غیرناشناس) ارسال کنید.`,
                                )}
                            </p>
                            <div className="flex flex-wrap items-center gap-2">
                                <code dir="ltr" className="rounded bg-background px-2 py-1 font-mono text-xs">
                                    {draft.code}
                                </code>
                                <Button
                                    type="button"
                                    size="sm"
                                    variant="outline"
                                    onClick={() => void copyCode(draft.code)}
                                >
                                    {copied ? <Check className="size-3.5" /> : <Copy className="size-3.5" />}
                                    {copied ? t('Copied', 'کپی شد') : t('Copy', 'کپی')}
                                </Button>
                                <span className="text-muted-foreground">
                                    <bdi dir="ltr">{formatMiB(draft.quota_mib)}</bdi> /{' '}
                                    <bdi dir="ltr">{formatMiB(draft.max_file_mib)}</bdi>
                                </span>
                            </div>
                        </>
                    )}
                    {challenge.state === 'observed' && (
                        <p className="text-foreground">
                            {t(
                                `Verified creator and admin rights for "${challenge.group_title ?? challenge.group_chat_id}".`,
                                `مالکیت سازنده و مجوزهای ادمین برای «${challenge.group_title ?? challenge.group_chat_id}» تأیید شد.`,
                            )}
                        </p>
                    )}
                    <div className="flex flex-wrap gap-2">
                        {challenge.state === 'observed' && (
                            <Button type="button" size="sm" disabled={busy} onClick={() => void confirmChallenge()}>
                                {t('Confirm Group Drive', 'تأیید درایو گروهی')}
                            </Button>
                        )}
                        <Button
                            type="button"
                            size="sm"
                            variant="outline"
                            disabled={busy}
                            onClick={() => void cancelChallenge()}
                        >
                            {t('Cancel', 'انصراف')}
                        </Button>
                    </div>
                </div>
            )}

            {overview.owned_drives.length > 0 && (
                <ul className="space-y-2">
                    {overview.owned_drives.map((drive) => {
                        const grantsOpen = openGrantsId === drive.id;
                        const active = drive.state === 'active';
                        const lost = drive.state === 'permission_lost';
                        return (
                            <li
                                key={drive.id}
                                data-group-drive={drive.id}
                                className="space-y-2 rounded-md border bg-muted/20 p-3 text-sm"
                            >
                                <div className="flex flex-wrap items-center justify-between gap-2">
                                    <div className="min-w-0 space-y-0.5">
                                        <div className="flex flex-wrap items-center gap-1.5">
                                            <span className="truncate font-medium">
                                                {drive.destination_title || drive.label}
                                            </span>
                                            <Badge variant="outline">{roleLabel(drive.access_role)}</Badge>
                                            <Badge variant={active ? 'secondary' : lost ? 'destructive' : 'outline'}>
                                                {active
                                                    ? t('Active', 'فعال')
                                                    : lost
                                                      ? t('Permission lost', 'نقص دسترسی')
                                                      : t('Revoked', 'قطع‌شده')}
                                            </Badge>
                                        </div>
                                        <div className="flex flex-wrap gap-3 text-xs text-muted-foreground">
                                            <span>
                                                <bdi dir="ltr">{formatUsed(drive.used_bytes)}</bdi> /{' '}
                                                <bdi dir="ltr">{formatMiB(drive.quota_mib)}</bdi>
                                            </span>
                                            <span>{policyLabel(drive.deletion_policy)}</span>
                                        </div>
                                    </div>
                                    {drive.state !== 'revoked' && (
                                        <div className="flex flex-wrap items-center gap-1.5">
                                            <Button
                                                type="button"
                                                size="sm"
                                                variant="outline"
                                                data-group-deletion-policy={drive.id}
                                                disabled={busy}
                                                onClick={() => void toggleDeletionPolicy(drive)}
                                            >
                                                {drive.deletion_policy === 'retain_telegram'
                                                    ? t('Switch to delete on purge', 'تغییر به حذف در تلگرام')
                                                    : t('Switch to retain messages', 'تغییر به نگهداری پیام')}
                                            </Button>
                                            <Button
                                                type="button"
                                                size="sm"
                                                variant="ghost"
                                                data-group-grants-toggle={drive.id}
                                                aria-expanded={grantsOpen}
                                                onClick={() => setOpenGrantsId(grantsOpen ? null : drive.id)}
                                            >
                                                <Users className="size-3.5" aria-hidden="true" />
                                                {t('Family & workspace access', 'دسترسی خانواده و فضای کاری')}
                                            </Button>
                                            <Button
                                                type="button"
                                                size="sm"
                                                variant="outline"
                                                disabled={busy}
                                                onClick={() => void revokeDrive(drive.id)}
                                            >
                                                <Trash2 className="size-3.5" aria-hidden="true" />
                                                {t('Disconnect', 'قطع اتصال')}
                                            </Button>
                                        </div>
                                    )}
                                </div>

                                {lost && (
                                    <div className="flex flex-wrap items-center justify-between gap-2 rounded border border-destructive/40 bg-destructive/10 p-2 text-xs">
                                        <span className="flex items-start gap-1.5">
                                            <ShieldAlert className="mt-0.5 size-3.5 shrink-0" aria-hidden="true" />
                                            {lossReasonText(drive.permission_loss_reason)}
                                        </span>
                                        <Button
                                            type="button"
                                            size="sm"
                                            variant="outline"
                                            disabled={busy || drive.recovery_requested || anyRecovering}
                                            onClick={() => void requestRecovery(drive.id)}
                                        >
                                            {drive.recovery_requested
                                                ? t('Re-check pending', 'در انتظار بررسی مجدد')
                                                : t('Request permission re-check', 'درخواست بررسی مجدد دسترسی')}
                                        </Button>
                                    </div>
                                )}

                                {grantsOpen && drive.state !== 'revoked' && (
                                    <div
                                        data-group-grants={drive.id}
                                        className="space-y-2.5 border-t border-border/60 pt-2.5 text-xs"
                                    >
                                        <p className="text-muted-foreground">
                                            {t(
                                                'Only explicitly listed accounts below can access this Group Drive in RoxiFile.',
                                                'فقط حساب‌هایی که صریحاً در فهرست زیر ثبت شده‌اند به این درایو گروهی دسترسی دارند.',
                                            )}
                                        </p>
                                        <div className="grid gap-2 sm:grid-cols-4">
                                            <Input
                                                type="email"
                                                value={grantEmail}
                                                disabled={busy}
                                                placeholder={t('Collaborator email', 'ایمیل همکار')}
                                                data-grant-email={drive.id}
                                                onChange={(e) => setGrantEmail(e.target.value)}
                                            />
                                            <div className="flex flex-wrap gap-1">
                                                <Button
                                                    type="button"
                                                    size="sm"
                                                    variant={grantScope === 'family' ? 'secondary' : 'outline'}
                                                    aria-pressed={grantScope === 'family'}
                                                    data-grant-scope="family"
                                                    onClick={() => setGrantScope('family')}
                                                >
                                                    {t('Family', 'خانواده')}
                                                </Button>
                                                <Button
                                                    type="button"
                                                    size="sm"
                                                    variant={grantScope === 'workspace' ? 'secondary' : 'outline'}
                                                    aria-pressed={grantScope === 'workspace'}
                                                    data-grant-scope="workspace"
                                                    onClick={() => setGrantScope('workspace')}
                                                >
                                                    {t('Workspace', 'فضای کاری')}
                                                </Button>
                                            </div>
                                            {grantScope === 'workspace' ? (
                                                <Input
                                                    value={grantWorkspaceId}
                                                    disabled={busy}
                                                    placeholder={t('Workspace ID', 'شناسه فضای کاری')}
                                                    data-grant-workspace-id={drive.id}
                                                    onChange={(e) => setGrantWorkspaceId(e.target.value)}
                                                />
                                            ) : (
                                                <div className="flex flex-wrap gap-1">
                                                    {(['viewer', 'uploader', 'manager'] as const).map((r) => (
                                                        <Button
                                                            key={r}
                                                            type="button"
                                                            size="sm"
                                                            variant={grantRole === r ? 'secondary' : 'outline'}
                                                            aria-pressed={grantRole === r}
                                                            data-grant-role={r}
                                                            onClick={() => setGrantRole(r)}
                                                        >
                                                            {roleLabel(r)}
                                                        </Button>
                                                    ))}
                                                </div>
                                            )}
                                            <Button
                                                type="button"
                                                size="sm"
                                                disabled={busy}
                                                data-grant-submit={drive.id}
                                                onClick={() => void submitGrant(drive)}
                                            >
                                                {t('Grant access', 'اعطای دسترسی')}
                                            </Button>
                                        </div>
                                        {grantScope === 'workspace' && (
                                            <div className="flex flex-wrap gap-1">
                                                {(['viewer', 'uploader', 'manager'] as const).map((r) => (
                                                    <Button
                                                        key={r}
                                                        type="button"
                                                        size="sm"
                                                        variant={grantRole === r ? 'secondary' : 'outline'}
                                                        aria-pressed={grantRole === r}
                                                        data-grant-role={r}
                                                        onClick={() => setGrantRole(r)}
                                                    >
                                                        {roleLabel(r)}
                                                    </Button>
                                                ))}
                                            </div>
                                        )}
                                        {drive.grants.length > 0 && (
                                            <ul className="divide-y rounded border">
                                                {drive.grants.map((grant) => (
                                                    <li
                                                        key={grant.id}
                                                        data-group-grant={grant.id}
                                                        className="flex flex-wrap items-center justify-between gap-2 px-2.5 py-1.5"
                                                    >
                                                        <div className="min-w-0">
                                                            <span className="font-medium">
                                                                <bdi>{grant.grantee_email}</bdi>
                                                            </span>{' '}
                                                            <Badge variant="outline">
                                                                {grant.scope === 'family'
                                                                    ? t('Family', 'خانواده')
                                                                    : t('Workspace', 'فضای کاری')}
                                                            </Badge>{' '}
                                                            <Badge variant="secondary">{roleLabel(grant.role)}</Badge>
                                                        </div>
                                                        <Button
                                                            type="button"
                                                            size="sm"
                                                            variant="outline"
                                                            disabled={busy}
                                                            data-revoke-grant={grant.id}
                                                            onClick={() =>
                                                                void revokeGrant(drive.id, grant.id, grant.is_self)
                                                            }
                                                        >
                                                            {t('Revoke', 'لغو دسترسی')}
                                                        </Button>
                                                    </li>
                                                ))}
                                            </ul>
                                        )}
                                    </div>
                                )}
                            </li>
                        );
                    })}
                </ul>
            )}

            {overview.shared_drives.length > 0 && (
                <div className="space-y-1.5">
                    <h3 className="text-xs font-medium text-muted-foreground">
                        {t('Shared with me', 'به‌اشتراک‌گذاشته‌شده با من')}
                    </h3>
                    <ul className="space-y-2">
                        {overview.shared_drives.map((drive) => {
                            const ownGrant = drive.grants.find((g) => g.is_self);
                            return (
                                <li
                                    key={drive.id}
                                    data-shared-group-drive={drive.id}
                                    className="flex flex-wrap items-center justify-between gap-2 rounded-md border bg-muted/20 p-3 text-xs"
                                >
                                    <div className="min-w-0 space-y-0.5">
                                        <div className="flex flex-wrap items-center gap-1.5">
                                            <span className="truncate text-sm font-medium">
                                                {drive.destination_title || drive.label}
                                            </span>
                                            <Badge variant="secondary">{roleLabel(drive.access_role)}</Badge>
                                            {ownGrant && (
                                                <Badge variant="outline">
                                                    {ownGrant.scope === 'family'
                                                        ? t('Family', 'خانواده')
                                                        : t('Workspace', 'فضای کاری')}
                                                </Badge>
                                            )}
                                        </div>
                                        <div className="text-muted-foreground">
                                            {policyLabel(drive.deletion_policy)}
                                        </div>
                                    </div>
                                    {ownGrant && (
                                        <Button
                                            type="button"
                                            size="sm"
                                            variant="outline"
                                            disabled={busy}
                                            data-leave-group-drive={drive.id}
                                            onClick={() => void revokeGrant(drive.id, ownGrant.id, true)}
                                        >
                                            {t('Leave', 'خروج')}
                                        </Button>
                                    )}
                                </li>
                            );
                        })}
                    </ul>
                </div>
            )}
        </section>
    );
}
