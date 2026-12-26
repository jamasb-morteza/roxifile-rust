import { Head } from '@inertiajs/react';
import {
    Activity,
    ArrowLeft,
    Check,
    Copy,
    FileText,
    KeyRound,
    LockKeyhole,
    MessageSquare,
    Plus,
    RefreshCw,
    Shield,
    UserPlus,
    Users,
    X,
} from 'lucide-react';
import { useCallback, useEffect, useState } from 'react';
import { AccountField, useAccountText } from '@/components/account/AccountFields';
import { assignableRoles, canManageMember, permits, roles, type Role } from '@/components/sharing/sharing-state';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { IconBadge, iconToneClass } from '@/components/ui/icon-badge';
import { Input } from '@/components/ui/input';
import { AppSelect } from '@/components/ui/select';
import { useNavigationGuard } from '@/layouts/navigation-guard';
import { errorLabel, json, mutate, type FileEntry, type Page as CatalogPage } from '@/lib/catalog-ui';
import { RealtimeSubscriptionClient, readBrowserCsrfToken, readBrowserReverbConfig } from '@/lib/realtime';
import { useLocale } from '@/lib/ui-preferences';

export type WorkspaceSummary = {
    id: string;
    name: string;
    description: string;
    encrypted: boolean;
    role: string;
    unread_count: number;
};

export type WorkspaceMemberSummary = {
    user_id: string;
    name: string;
    email: string;
    role: string;
};

export type WorkspaceInvitationSummary = {
    id: string;
    email: string;
    role: string;
    state: string;
    expires_at_unix: string;
};

export type CreatedWorkspaceInvitation = {
    invitation: WorkspaceInvitationSummary;
    token: string;
};

export type WorkspaceItemSummary = {
    file_id: string;
    added_by_user_id: string;
    display_name: string;
};

export type WorkspaceCommentSummary = {
    id: string;
    file_id: string | null;
    author_user_id: string;
    body: string;
    created_at_unix: string;
};

export type WorkspaceActivitySummary = {
    id: string;
    actor_user_id: string;
    action: string;
    summary: string;
    created_at_unix: string;
};

export type WorkspaceDetail = {
    id: string;
    name: string;
    description: string;
    encrypted: boolean;
    actor_id: string;
    role: string;
    unread_count: number;
    members: WorkspaceMemberSummary[];
    invitations: WorkspaceInvitationSummary[];
    items: WorkspaceItemSummary[];
    comments: WorkspaceCommentSummary[];
    activity: WorkspaceActivitySummary[];
};

type DetailTab = 'files' | 'members' | 'comments' | 'activity';

function formatUnix(unixSeconds: string, locale: string): string {
    const secs = Number(unixSeconds);
    if (!Number.isFinite(secs) || secs <= 0) return unixSeconds;
    return new Date(secs * 1000).toLocaleString(locale === 'fa' ? 'fa-IR' : 'en-US');
}

function asRole(raw: string): Role {
    return (roles as readonly string[]).includes(raw) ? (raw as Role) : 'viewer';
}

export default function WorkspacesIndex() {
    const t = useAccountText();
    const locale = useLocale();
    const [list, setList] = useState<WorkspaceSummary[]>([]);
    const [files, setFiles] = useState<FileEntry[]>([]);
    const [selectedId, setSelectedId] = useState<string | null>(null);
    const [detail, setDetail] = useState<WorkspaceDetail | null>(null);
    const [tab, setTab] = useState<DetailTab>('files');
    const [loading, setLoading] = useState(true);
    const [detailLoading, setDetailLoading] = useState(false);
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState<string | null>(null);
    const [notice, setNotice] = useState<string | null>(null);
    const [inviteToken, setInviteToken] = useState<string | null>(null);
    const [copiedToken, setCopiedToken] = useState(false);

    // Create workspace form
    const [createOpen, setCreateOpen] = useState(false);
    const [newName, setNewName] = useState('');
    const [newDesc, setNewDesc] = useState('');
    const [newEncrypted, setNewEncrypted] = useState(false);

    // Accept invite token form
    const [acceptOpen, setAcceptOpen] = useState(false);
    const [acceptToken, setAcceptToken] = useState('');

    // Detail actions
    const [attachFileId, setAttachFileId] = useState('');
    const [editingFileId, setEditingFileId] = useState<string | null>(null);
    const [editDisplayName, setEditDisplayName] = useState('');
    const [inviteEmail, setInviteEmail] = useState('');
    const [inviteRole, setInviteRole] = useState('viewer');
    const [commentBody, setCommentBody] = useState('');
    const [commentFileId, setCommentFileId] = useState('');

    useNavigationGuard(busy);

    const loadWorkspaces = useCallback(async () => {
        setLoading(true);
        setError(null);
        try {
            const [wsRes, filesRes] = await Promise.all([
                json<{ data: WorkspaceSummary[] }>('/workspaces'),
                json<CatalogPage<FileEntry>>('/files/verified').catch(() => ({ data: [], next_cursor: null })),
            ]);
            setList(wsRes.data);
            setFiles(filesRes.data.filter((f) => !f.trashed));
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setLoading(false);
        }
    }, [locale]);

    const loadDetail = useCallback(
        async (id: string) => {
            setDetailLoading(true);
            setError(null);
            try {
                const res = await json<WorkspaceDetail>(`/workspaces/${id}`);
                setDetail(res);
                setSelectedId(id);
            } catch (err) {
                setError(errorLabel(err, locale));
            } finally {
                setDetailLoading(false);
            }
        },
        [locale],
    );

    useEffect(() => {
        void loadWorkspaces();
    }, [loadWorkspaces]);

    useEffect(() => {
        if (!selectedId) return;
        const config = readBrowserReverbConfig();
        if (!config) return;
        const client = new RealtimeSubscriptionClient({
            config,
            channelName: `presence-workspaces.${selectedId}`,
            csrfToken: readBrowserCsrfToken,
            onEvent: (eventName) => {
                if (eventName === 'WorkspaceActivityCreated') {
                    void loadDetail(selectedId);
                }
            },
            onSnapshotResync: () => {
                void loadDetail(selectedId);
            },
        });
        client.start();
        return () => client.stop();
    }, [selectedId, loadDetail]);

    function roleLabel(role: string): string {
        const map: Record<string, [string, string]> = {
            viewer: ['Viewer', 'مشاهده‌گر'],
            downloader: ['Downloader', 'دانلودکننده'],
            uploader: ['Uploader', 'بارگذار'],
            editor: ['Editor', 'ویرایشگر'],
            manager: ['Manager', 'مدیر'],
            owner: ['Owner', 'مالک'],
        };
        return map[role] ? t(...map[role]) : role;
    }

    async function handleCreateWorkspace(event: React.FormEvent) {
        event.preventDefault();
        if (!newName.trim()) return;
        setBusy(true);
        setError(null);
        setNotice(null);
        try {
            const created = await mutate<WorkspaceSummary>('/workspaces', 'POST', {
                name: newName.trim(),
                description: newDesc.trim() || null,
                encrypted: newEncrypted,
            });
            setCreateOpen(false);
            setNewName('');
            setNewDesc('');
            setNewEncrypted(false);
            setNotice(t(`Workspace "${created.name}" created.`, `فضای کاری «${created.name}» ایجاد شد.`));
            await loadWorkspaces();
            await loadDetail(created.id);
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function handleAcceptInvitation(event: React.FormEvent) {
        event.preventDefault();
        const tok = acceptToken.trim();
        if (!tok) return;
        setBusy(true);
        setError(null);
        setNotice(null);
        try {
            const ws = await mutate<WorkspaceSummary>(
                `/workspaces/invitations/${encodeURIComponent(tok)}/accept`,
                'POST',
            );
            setAcceptOpen(false);
            setAcceptToken('');
            setNotice(t(`Joined workspace "${ws.name}".`, `به فضای کاری «${ws.name}» پیوستید.`));
            await loadWorkspaces();
            await loadDetail(ws.id);
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function handleAttachFile(event: React.FormEvent) {
        event.preventDefault();
        if (!detail) return;
        const fid = Number(attachFileId.trim());
        if (!Number.isSafeInteger(fid) || fid <= 0) return;
        setBusy(true);
        setError(null);
        setNotice(null);
        try {
            await mutate(`/workspaces/${detail.id}/files`, 'POST', { file_id: fid });
            setAttachFileId('');
            await loadDetail(detail.id);
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function handleRenameFile(event: React.FormEvent, fileId: string) {
        event.preventDefault();
        if (!detail || !editDisplayName.trim()) return;
        setBusy(true);
        setError(null);
        try {
            await mutate(`/workspaces/${detail.id}/files/${fileId}`, 'PATCH', {
                display_name: editDisplayName.trim(),
            });
            setEditingFileId(null);
            setEditDisplayName('');
            await loadDetail(detail.id);
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function handleInvite(event: React.FormEvent) {
        event.preventDefault();
        if (!detail || !inviteEmail.trim()) return;
        setBusy(true);
        setError(null);
        setNotice(null);
        try {
            const res = await mutate<CreatedWorkspaceInvitation>(`/workspaces/${detail.id}/invitations`, 'POST', {
                email: inviteEmail.trim(),
                role: inviteRole,
            });
            setInviteToken(res.token);
            setCopiedToken(false);
            setInviteEmail('');
            await loadDetail(detail.id);
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function handleRevokeInvitation(invitationId: string) {
        if (!detail) return;
        setBusy(true);
        setError(null);
        try {
            await mutate(`/workspaces/${detail.id}/invitations/${invitationId}`, 'DELETE');
            await loadDetail(detail.id);
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function handleMemberRoleChange(memberId: string, role: string) {
        if (!detail) return;
        setBusy(true);
        setError(null);
        try {
            await mutate(`/workspaces/${detail.id}/members/${memberId}`, 'PATCH', { role });
            await loadDetail(detail.id);
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function handleRemoveMember(memberId: string) {
        if (!detail) return;
        setBusy(true);
        setError(null);
        try {
            await mutate(`/workspaces/${detail.id}/members/${memberId}`, 'DELETE');
            await loadDetail(detail.id);
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function handlePostComment(event: React.FormEvent) {
        event.preventDefault();
        if (!detail || !commentBody.trim()) return;
        setBusy(true);
        setError(null);
        try {
            const fid = commentFileId.trim() ? Number(commentFileId.trim()) : null;
            await mutate(`/workspaces/${detail.id}/comments`, 'POST', {
                file_id: fid && Number.isSafeInteger(fid) && fid > 0 ? fid : null,
                body: commentBody.trim(),
            });
            setCommentBody('');
            await loadDetail(detail.id);
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function handleMarkRead() {
        if (!detail) return;
        setBusy(true);
        setError(null);
        try {
            await mutate(`/workspaces/${detail.id}/read`, 'POST');
            await Promise.all([loadDetail(detail.id), loadWorkspaces()]);
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function copyInviteToken(token: string) {
        try {
            await navigator.clipboard.writeText(token);
            setCopiedToken(true);
        } catch {
            setCopiedToken(false);
        }
    }

    const actorRole = detail ? asRole(detail.role) : 'viewer';
    const assignable = assignableRoles(actorRole);
    const canInvite = permits(actorRole, 'manager');
    const canAttach = permits(actorRole, 'uploader');
    const canEdit = permits(actorRole, 'editor');

    return (
        <main lang={locale} dir={locale === 'fa' ? 'rtl' : 'ltr'} className="min-h-full">
            <Head title={t('Workspaces', 'فضاهای کاری')} />
            <div className="workspace-frame workspace-page">
                <header className="workspace-heading">
                    <div className="min-w-0 space-y-1">
                        <h1 className="page-title">
                            {detail ? detail.name : t('Shared workspaces', 'فضاهای کاری مشترک')}
                        </h1>
                        <p className="text-sm text-muted-foreground">
                            {detail
                                ? detail.description || t('Collaborative workspace', 'فضای کاری مشترک')
                                : t(
                                      'Collaborate with role-scoped files, invitations, comments, and activity history.',
                                      'همکاری با کنترل نقش روی فایل‌ها، دعوت‌نامه‌ها، دیدگاه‌ها و تاریخچه فعالیت.',
                                  )}
                        </p>
                    </div>
                    <div className="flex flex-wrap items-center gap-1.5">
                        {detail ? (
                            <>
                                <Button
                                    type="button"
                                    size="sm"
                                    variant="outline"
                                    onClick={() => {
                                        setDetail(null);
                                        setSelectedId(null);
                                        setInviteToken(null);
                                    }}
                                >
                                    <ArrowLeft className="size-3.5 rtl:rotate-180" aria-hidden="true" />
                                    {t('All workspaces', 'همه فضاهای کاری')}
                                </Button>
                                <Button
                                    type="button"
                                    size="sm"
                                    variant="outline"
                                    disabled={detailLoading || busy}
                                    onClick={() => void loadDetail(detail.id)}
                                >
                                    <RefreshCw
                                        className={`size-3.5 ${detailLoading ? 'animate-spin' : ''}`}
                                        aria-hidden="true"
                                    />
                                    {t('Refresh', 'تازه‌سازی')}
                                </Button>
                            </>
                        ) : (
                            <>
                                <Button
                                    type="button"
                                    size="sm"
                                    variant="outline"
                                    disabled={loading || busy}
                                    onClick={() => void loadWorkspaces()}
                                >
                                    <RefreshCw
                                        className={`size-3.5 ${loading ? 'animate-spin' : ''}`}
                                        aria-hidden="true"
                                    />
                                    {t('Refresh', 'تازه‌سازی')}
                                </Button>
                                <Button
                                    type="button"
                                    size="sm"
                                    variant="outline"
                                    disabled={busy}
                                    onClick={() => {
                                        setCreateOpen(false);
                                        setAcceptOpen((v) => !v);
                                    }}
                                >
                                    <KeyRound className="size-3.5" aria-hidden="true" />
                                    {t('Accept invite', 'پذیرش دعوت')}
                                </Button>
                                <Button
                                    type="button"
                                    size="sm"
                                    disabled={busy}
                                    onClick={() => {
                                        setAcceptOpen(false);
                                        setCreateOpen((v) => !v);
                                    }}
                                >
                                    <Plus className="size-3.5" aria-hidden="true" />
                                    {t('New workspace', 'فضای کاری جدید')}
                                </Button>
                            </>
                        )}
                    </div>
                </header>

                {notice && (
                    <p role="status" className="rounded-md border bg-muted/50 p-3 text-sm">
                        {notice}
                    </p>
                )}

                {error && (
                    <p
                        role="alert"
                        className="rounded-md border border-destructive/40 bg-destructive/10 p-3 text-sm text-danger-text"
                    >
                        {error}
                    </p>
                )}

                {inviteToken && (
                    <section
                        role="status"
                        className="flex flex-wrap items-center justify-between gap-2 rounded-lg border bg-muted/50 p-3 text-sm"
                    >
                        <div className="min-w-0 space-y-1">
                            <p className="font-medium">
                                {t(
                                    'Invitation token created (shown once):',
                                    'توکن دعوت ایجاد شد (فقط یک‌بار نمایش داده می‌شود):',
                                )}
                            </p>
                            <code dir="ltr" className="block break-all text-start font-mono text-xs">
                                {inviteToken}
                            </code>
                        </div>
                        <div className="flex items-center gap-1.5">
                            <Button
                                type="button"
                                size="sm"
                                variant="outline"
                                onClick={() => void copyInviteToken(inviteToken)}
                            >
                                {copiedToken ? (
                                    <Check className="size-3.5" aria-hidden="true" />
                                ) : (
                                    <Copy className="size-3.5" aria-hidden="true" />
                                )}
                                {copiedToken ? t('Copied', 'کپی شد') : t('Copy token', 'کپی توکن')}
                            </Button>
                            <Button
                                type="button"
                                size="icon"
                                variant="ghost"
                                aria-label={t('Dismiss invitation token', 'بستن اعلان توکن')}
                                onClick={() => setInviteToken(null)}
                            >
                                <X className="size-3.5" aria-hidden="true" />
                            </Button>
                        </div>
                    </section>
                )}

                {!detail ? (
                    <>
                        {createOpen && (
                            <form
                                className="space-y-3 rounded-xl border border-border/75 bg-card p-4 text-sm shadow-xs"
                                onSubmit={(e) => void handleCreateWorkspace(e)}
                            >
                                <div className="flex items-center gap-2.5">
                                    <IconBadge icon={Users} tone="teal" size="sm" />
                                    <h2 className="font-semibold">{t('Create workspace', 'ایجاد فضای کاری')}</h2>
                                </div>
                                <div className="grid gap-3 sm:grid-cols-2">
                                    <AccountField
                                        id="workspace-name"
                                        label={t('Name', 'نام')}
                                        value={newName}
                                        maxLength={100}
                                        onChange={(e) => setNewName(e.target.value)}
                                        required
                                    />
                                    <AccountField
                                        id="workspace-desc"
                                        label={t('Description (optional)', 'توضیحات (اختیاری)')}
                                        value={newDesc}
                                        maxLength={500}
                                        onChange={(e) => setNewDesc(e.target.value)}
                                    />
                                </div>
                                <label className="flex items-center gap-2 text-sm">
                                    <input
                                        type="checkbox"
                                        checked={newEncrypted}
                                        onChange={(e) => setNewEncrypted(e.target.checked)}
                                    />
                                    {t(
                                        'Require verified encryption device keys',
                                        'الزام کلید دستگاه رمزنگاری تأییدشده',
                                    )}
                                </label>
                                <div className="flex flex-wrap gap-2">
                                    <Button type="submit" size="sm" disabled={busy || !newName.trim()}>
                                        {t('Create', 'ایجاد')}
                                    </Button>
                                    <Button
                                        type="button"
                                        size="sm"
                                        variant="outline"
                                        onClick={() => setCreateOpen(false)}
                                    >
                                        {t('Cancel', 'انصراف')}
                                    </Button>
                                </div>
                            </form>
                        )}

                        {acceptOpen && (
                            <form
                                className="max-w-md space-y-3 rounded-xl border border-border/75 bg-card p-4 text-sm shadow-xs"
                                onSubmit={(e) => void handleAcceptInvitation(e)}
                            >
                                <div className="flex items-center gap-2.5">
                                    <IconBadge icon={KeyRound} tone="amber" size="sm" />
                                    <h2 className="font-semibold">
                                        {t('Accept workspace invitation', 'پذیرش دعوت‌نامه فضای کاری')}
                                    </h2>
                                </div>
                                <AccountField
                                    id="workspace-invite-token"
                                    label={t('Invitation token', 'توکن دعوت')}
                                    dir="ltr"
                                    value={acceptToken}
                                    onChange={(e) => setAcceptToken(e.target.value)}
                                    required
                                />
                                <div className="flex flex-wrap gap-2">
                                    <Button type="submit" size="sm" disabled={busy || !acceptToken.trim()}>
                                        {t('Join workspace', 'پیوستن به فضای کاری')}
                                    </Button>
                                    <Button
                                        type="button"
                                        size="sm"
                                        variant="outline"
                                        onClick={() => setAcceptOpen(false)}
                                    >
                                        {t('Cancel', 'انصراف')}
                                    </Button>
                                </div>
                            </form>
                        )}

                        <section aria-label={t('Workspaces list', 'فهرست فضاهای کاری')} className="space-y-2">
                            {loading && list.length === 0 ? (
                                <p role="status" className="text-sm text-muted-foreground">
                                    {t('Loading workspaces…', 'در حال بارگذاری فضاهای کاری…')}
                                </p>
                            ) : list.length === 0 ? (
                                <div className="rounded-xl border border-border/75 bg-card p-6 text-center text-sm text-muted-foreground shadow-xs">
                                    <IconBadge icon={Users} tone="teal" size="lg" className="mx-auto mb-2.5" />
                                    <p>
                                        {t(
                                            'No workspaces yet. Create one or accept an invitation.',
                                            'هنوز فضای کاری ندارید. یکی بسازید یا دعوت‌نامه را بپذیرید.',
                                        )}
                                    </p>
                                </div>
                            ) : (
                                <div className="divide-y rounded-xl border border-border/75 bg-card shadow-xs">
                                    {list.map((ws) => (
                                        <article key={ws.id} className="workspace-heading p-3.5">
                                            <div className="flex min-w-0 flex-1 items-start gap-3">
                                                <IconBadge
                                                    icon={ws.encrypted ? LockKeyhole : Users}
                                                    tone={ws.encrypted ? 'amber' : 'teal'}
                                                    size="sm"
                                                />
                                                <div className="min-w-0 flex-1 space-y-1">
                                                    <div className="flex flex-wrap items-center gap-2">
                                                        <h2 className="break-all text-sm font-medium">{ws.name}</h2>
                                                        <Badge variant="outline">{roleLabel(ws.role)}</Badge>
                                                        {ws.encrypted && (
                                                            <Badge variant="secondary">
                                                                <Shield className="size-3" aria-hidden="true" />
                                                                {t('Encrypted', 'رمزنگاری‌شده')}
                                                            </Badge>
                                                        )}
                                                        {ws.unread_count > 0 && (
                                                            <Badge className="tabular-nums">
                                                                {ws.unread_count} {t('unread', 'خوانده‌نشده')}
                                                            </Badge>
                                                        )}
                                                    </div>
                                                    {ws.description && (
                                                        <p className="text-xs text-muted-foreground break-all">
                                                            {ws.description}
                                                        </p>
                                                    )}
                                                </div>
                                            </div>
                                            <Button
                                                type="button"
                                                size="sm"
                                                variant="outline"
                                                disabled={detailLoading && selectedId === ws.id}
                                                onClick={() => void loadDetail(ws.id)}
                                            >
                                                {t('Open', 'باز کردن')}
                                            </Button>
                                        </article>
                                    ))}
                                </div>
                            )}
                        </section>
                    </>
                ) : (
                    <>
                        <div className="flex flex-wrap items-center gap-2">
                            <Badge variant="outline">{roleLabel(detail.role)}</Badge>
                            {detail.encrypted && <Badge variant="secondary">{t('Encrypted', 'رمزنگاری‌شده')}</Badge>}
                            {detail.unread_count > 0 && (
                                <Badge className="tabular-nums">
                                    {detail.unread_count} {t('unread', 'خوانده‌نشده')}
                                </Badge>
                            )}
                        </div>

                        <nav
                            aria-label={t('Workspace sections', 'بخش‌های فضای کاری')}
                            className="flex flex-wrap items-center gap-1.5"
                        >
                            <Button
                                type="button"
                                size="sm"
                                variant={tab === 'files' ? 'secondary' : 'outline'}
                                onClick={() => setTab('files')}
                            >
                                <FileText className={`size-3.5 ${iconToneClass('sky')}`} aria-hidden="true" />
                                {t('Files', 'فایل‌ها')} ({detail.items.length})
                            </Button>
                            <Button
                                type="button"
                                size="sm"
                                variant={tab === 'members' ? 'secondary' : 'outline'}
                                onClick={() => setTab('members')}
                            >
                                <Users className={`size-3.5 ${iconToneClass('teal')}`} aria-hidden="true" />
                                {t('Members', 'اعضا')} ({detail.members.length})
                            </Button>
                            <Button
                                type="button"
                                size="sm"
                                variant={tab === 'comments' ? 'secondary' : 'outline'}
                                onClick={() => setTab('comments')}
                            >
                                <MessageSquare className={`size-3.5 ${iconToneClass('indigo')}`} aria-hidden="true" />
                                {t('Comments', 'دیدگاه‌ها')} ({detail.comments.length})
                            </Button>
                            <Button
                                type="button"
                                size="sm"
                                variant={tab === 'activity' ? 'secondary' : 'outline'}
                                onClick={() => setTab('activity')}
                            >
                                <Activity className={`size-3.5 ${iconToneClass('violet')}`} aria-hidden="true" />
                                {t('Activity', 'فعالیت‌ها')} ({detail.activity.length})
                            </Button>
                        </nav>

                        <section aria-label={t('Workspace content', 'محتوای فضای کاری')} className="space-y-4">
                            {tab === 'files' && (
                                <>
                                    {canAttach && (
                                        <form
                                            className="flex flex-wrap items-end gap-2 rounded-lg border bg-card p-3 text-sm"
                                            onSubmit={(e) => void handleAttachFile(e)}
                                        >
                                            <div className="min-w-[12rem] flex-1 space-y-1">
                                                <span>{t('Attach file from library', 'پیوست فایل از کتابخانه')}</span>
                                                <AppSelect
                                                    aria-label={t('Attach file from library', 'پیوست فایل از کتابخانه')}
                                                    value={attachFileId}
                                                    onValueChange={setAttachFileId}
                                                    options={[
                                                        { value: '', label: t('Choose file…', 'انتخاب فایل…') },
                                                        ...files.map((f) => ({
                                                            value: f.id,
                                                            label: `${f.name} (#${f.id})`,
                                                        })),
                                                    ]}
                                                />
                                            </div>
                                            <div className="w-36">
                                                <AccountField
                                                    id="attach-file-id"
                                                    label={t('File ID', 'شناسه فایل')}
                                                    dir="ltr"
                                                    inputMode="numeric"
                                                    value={attachFileId}
                                                    onChange={(e) => setAttachFileId(e.target.value)}
                                                />
                                            </div>
                                            <Button type="submit" size="sm" disabled={busy || !attachFileId.trim()}>
                                                {t('Attach file', 'پیوست فایل')}
                                            </Button>
                                        </form>
                                    )}
                                    {detail.items.length === 0 ? (
                                        <p className="rounded-lg border p-6 text-center text-sm text-muted-foreground">
                                            {t('No files attached yet.', 'هنوز فایلی پیوست نشده است.')}
                                        </p>
                                    ) : (
                                        <ul className="divide-y rounded-lg border">
                                            {detail.items.map((item) => (
                                                <li key={item.file_id} className="space-y-2 p-3 text-sm">
                                                    <div className="flex flex-wrap items-center justify-between gap-2">
                                                        <div className="min-w-0">
                                                            <p className="font-medium break-all">{item.display_name}</p>
                                                            <p
                                                                dir="ltr"
                                                                className="text-start text-xs text-muted-foreground"
                                                            >
                                                                #{item.file_id} · added by #{item.added_by_user_id}
                                                            </p>
                                                        </div>
                                                        {canEdit && (
                                                            <Button
                                                                type="button"
                                                                size="sm"
                                                                variant="outline"
                                                                onClick={() => {
                                                                    setEditingFileId(
                                                                        editingFileId === item.file_id
                                                                            ? null
                                                                            : item.file_id,
                                                                    );
                                                                    setEditDisplayName(item.display_name);
                                                                }}
                                                            >
                                                                {editingFileId === item.file_id
                                                                    ? t('Cancel', 'انصراف')
                                                                    : t('Rename', 'تغییر نام')}
                                                            </Button>
                                                        )}
                                                    </div>
                                                    {editingFileId === item.file_id && (
                                                        <form
                                                            className="flex flex-wrap items-end gap-2"
                                                            onSubmit={(e) => void handleRenameFile(e, item.file_id)}
                                                        >
                                                            <Input
                                                                aria-label={t('Display name', 'نام نمایشی')}
                                                                value={editDisplayName}
                                                                maxLength={255}
                                                                onChange={(e) => setEditDisplayName(e.target.value)}
                                                                className="max-w-xs"
                                                                required
                                                            />
                                                            <Button type="submit" size="sm" disabled={busy}>
                                                                {t('Save', 'ذخیره')}
                                                            </Button>
                                                        </form>
                                                    )}
                                                </li>
                                            ))}
                                        </ul>
                                    )}
                                </>
                            )}

                            {tab === 'members' && (
                                <>
                                    {canInvite && (
                                        <form
                                            className="grid gap-3 rounded-lg border bg-card p-3 text-sm sm:grid-cols-[1fr_10rem_auto]"
                                            onSubmit={(e) => void handleInvite(e)}
                                        >
                                            <AccountField
                                                id="ws-invite-email"
                                                label={t('Invite by email', 'دعوت با ایمیل')}
                                                type="email"
                                                dir="ltr"
                                                value={inviteEmail}
                                                onChange={(e) => setInviteEmail(e.target.value)}
                                                required
                                            />
                                            <div className="block space-y-1.5">
                                                <span className="text-sm font-medium">{t('Role', 'نقش')}</span>
                                                <AppSelect
                                                    aria-label={t('Role', 'نقش')}
                                                    value={inviteRole}
                                                    onValueChange={setInviteRole}
                                                    options={assignable.map((r) => ({
                                                        value: r,
                                                        label: roleLabel(r),
                                                    }))}
                                                />
                                            </div>
                                            <div className="flex items-end">
                                                <Button
                                                    type="submit"
                                                    size="sm"
                                                    loading={busy}
                                                    disabled={!inviteEmail.trim()}
                                                >
                                                    <UserPlus className="size-3.5" aria-hidden="true" />
                                                    {t('Invite', 'دعوت')}
                                                </Button>
                                            </div>
                                        </form>
                                    )}
                                    <ul className="divide-y rounded-lg border">
                                        {detail.members.map((m) => {
                                            const manageable = canManageMember(
                                                {
                                                    id: detail.id,
                                                    name: detail.name,
                                                    description: detail.description,
                                                    actorId: detail.actor_id,
                                                    role: actorRole,
                                                    members: [],
                                                    invitations: [],
                                                    files: [],
                                                    activity: [],
                                                },
                                                { id: m.user_id, name: m.name, email: m.email, role: asRole(m.role) },
                                            );
                                            return (
                                                <li
                                                    key={m.user_id}
                                                    className="flex flex-wrap items-center justify-between gap-2 p-3 text-sm"
                                                >
                                                    <div className="min-w-0">
                                                        <p className="font-medium break-all">{m.name}</p>
                                                        <p
                                                            dir="ltr"
                                                            className="text-start text-xs text-muted-foreground break-all"
                                                        >
                                                            {m.email}
                                                        </p>
                                                    </div>
                                                    <div className="flex flex-wrap items-center gap-2">
                                                        {manageable ? (
                                                            <>
                                                                <div className="w-32">
                                                                    <AppSelect
                                                                        aria-label={t(
                                                                            `Role for ${m.name}`,
                                                                            `نقش برای ${m.name}`,
                                                                        )}
                                                                        size="sm"
                                                                        className="h-8 text-xs"
                                                                        value={m.role}
                                                                        disabled={busy}
                                                                        onValueChange={(nextRole) =>
                                                                            void handleMemberRoleChange(
                                                                                m.user_id,
                                                                                nextRole,
                                                                            )
                                                                        }
                                                                        options={assignable.map((r) => ({
                                                                            value: r,
                                                                            label: roleLabel(r),
                                                                        }))}
                                                                    />
                                                                </div>
                                                                <Button
                                                                    type="button"
                                                                    size="sm"
                                                                    variant="outline"
                                                                    disabled={busy}
                                                                    onClick={() => void handleRemoveMember(m.user_id)}
                                                                >
                                                                    {t('Remove', 'حذف')}
                                                                </Button>
                                                            </>
                                                        ) : (
                                                            <Badge variant="outline">{roleLabel(m.role)}</Badge>
                                                        )}
                                                    </div>
                                                </li>
                                            );
                                        })}
                                    </ul>
                                    {detail.invitations.length > 0 && (
                                        <div className="space-y-2">
                                            <h3 className="text-sm font-semibold">{t('Invitations', 'دعوت‌نامه‌ها')}</h3>
                                            <ul className="divide-y rounded-lg border">
                                                {detail.invitations.map((inv) => (
                                                    <li
                                                        key={inv.id}
                                                        className="flex flex-wrap items-center justify-between gap-2 p-3 text-sm"
                                                    >
                                                        <div className="min-w-0">
                                                            <p dir="ltr" className="text-start font-medium break-all">
                                                                {inv.email}
                                                            </p>
                                                            <p className="text-xs text-muted-foreground">
                                                                {roleLabel(inv.role)} · {inv.state}
                                                            </p>
                                                        </div>
                                                        {canInvite && inv.state === 'pending' && (
                                                            <Button
                                                                type="button"
                                                                size="sm"
                                                                variant="outline"
                                                                disabled={busy}
                                                                onClick={() => void handleRevokeInvitation(inv.id)}
                                                            >
                                                                {t('Revoke', 'لغو')}
                                                            </Button>
                                                        )}
                                                    </li>
                                                ))}
                                            </ul>
                                        </div>
                                    )}
                                </>
                            )}

                            {tab === 'comments' && (
                                <>
                                    <form
                                        className="space-y-2.5 rounded-lg border bg-card p-3 text-sm"
                                        onSubmit={(e) => void handlePostComment(e)}
                                    >
                                        <label className="block space-y-1">
                                            <span>{t('New comment', 'دیدگاه جدید')}</span>
                                            <Input
                                                value={commentBody}
                                                maxLength={4000}
                                                onChange={(e) => setCommentBody(e.target.value)}
                                                placeholder={t('Write a comment…', 'دیدگاه خود را بنویسید…')}
                                                required
                                            />
                                        </label>
                                        {detail.items.length > 0 && (
                                            <div className="block space-y-1">
                                                <span>{t('Related file (optional)', 'فایل مرتبط (اختیاری)')}</span>
                                                <div className="max-w-sm">
                                                    <AppSelect
                                                        aria-label={t(
                                                            'Related file (optional)',
                                                            'فایل مرتبط (اختیاری)',
                                                        )}
                                                        value={commentFileId}
                                                        onValueChange={setCommentFileId}
                                                        options={[
                                                            {
                                                                value: '',
                                                                label: t('Workspace general', 'عمومی فضای کاری'),
                                                            },
                                                            ...detail.items.map((item) => ({
                                                                value: item.file_id,
                                                                label: item.display_name,
                                                            })),
                                                        ]}
                                                    />
                                                </div>
                                            </div>
                                        )}
                                        <Button type="submit" size="sm" loading={busy} disabled={!commentBody.trim()}>
                                            {t('Post comment', 'ارسال دیدگاه')}
                                        </Button>
                                    </form>
                                    {detail.comments.length === 0 ? (
                                        <p className="rounded-lg border p-6 text-center text-sm text-muted-foreground">
                                            {t('No comments yet.', 'هنوز دیدگاهی ثبت نشده است.')}
                                        </p>
                                    ) : (
                                        <ul className="divide-y rounded-lg border">
                                            {detail.comments.map((c) => (
                                                <li key={c.id} className="space-y-1 p-3 text-sm">
                                                    <div className="flex flex-wrap items-center justify-between gap-2 text-xs text-muted-foreground">
                                                        <span dir="ltr">#{c.author_user_id}</span>
                                                        <span>{formatUnix(c.created_at_unix, locale)}</span>
                                                    </div>
                                                    <p className="break-words">{c.body}</p>
                                                </li>
                                            ))}
                                        </ul>
                                    )}
                                </>
                            )}

                            {tab === 'activity' && (
                                <>
                                    <div className="flex justify-end">
                                        <Button
                                            type="button"
                                            size="sm"
                                            variant="outline"
                                            disabled={busy || detail.unread_count === 0}
                                            onClick={() => void handleMarkRead()}
                                        >
                                            {t('Mark as read', 'علامت به‌عنوان خوانده‌شده')}
                                        </Button>
                                    </div>
                                    {detail.activity.length === 0 ? (
                                        <p className="rounded-lg border p-6 text-center text-sm text-muted-foreground">
                                            {t('No activity recorded yet.', 'هنوز فعالیتی ثبت نشده است.')}
                                        </p>
                                    ) : (
                                        <ul className="divide-y rounded-lg border">
                                            {detail.activity.map((a) => (
                                                <li key={a.id} className="space-y-1 p-3 text-sm">
                                                    <div className="flex flex-wrap items-center justify-between gap-2 text-xs text-muted-foreground">
                                                        <span dir="ltr" className="font-mono">
                                                            {a.action}
                                                        </span>
                                                        <span>{formatUnix(a.created_at_unix, locale)}</span>
                                                    </div>
                                                    <p>{a.summary}</p>
                                                </li>
                                            ))}
                                        </ul>
                                    )}
                                </>
                            )}
                        </section>
                    </>
                )}
            </div>
        </main>
    );
}
