import { toast } from '@ui-sdk/react/toast';
import { Copy, History, RotateCcw, Shield, Tag, Trash2, UserPlus, Users } from 'lucide-react';
import { useState } from 'react';
import { useAccountText } from '@/components/account/AccountFields';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { AppSelect } from '@/components/ui/select';
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs';
import { errorLabel, mutate } from '@/lib/catalog-ui';
import { useLocale } from '@/lib/ui-preferences';
import type { PlaylistDetail } from '@/pages/Music/Index';
import type { MusicTagOption } from './TrackManageModal';
import { canEditPlaylistMeta, canManagePlaylistMembers } from './playlist-helpers';

type Props = {
    open: boolean;
    detail: PlaylistDetail;
    availableTags: MusicTagOption[];
    onOpenChange: (open: boolean) => void;
    onChanged: () => Promise<void> | void;
};

export function PlaylistManageDialog({ open, detail, availableTags, onOpenChange, onChanged }: Props) {
    const t = useAccountText();
    const locale = useLocale();
    const isOwner = canManagePlaylistMembers(detail);
    const canEdit = canEditPlaylistMeta(detail);
    const isManual = detail.playlist.kind === 'manual';

    const [inviteEmail, setInviteEmail] = useState('');
    const [inviteRole, setInviteRole] = useState<'viewer' | 'contributor' | 'editor'>('contributor');
    const [snapshotLabel, setSnapshotLabel] = useState('');
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState<string | null>(null);

    const collaborators = detail.collaborators ?? [];
    const snapshots = detail.snapshots ?? [];
    const assignedTagNames = new Set(detail.playlist.tags);

    async function copyShareLink() {
        const shareUrl = `${window.location.origin}/music?view=playlists&playlist=${detail.playlist.id}`;
        try {
            await navigator.clipboard.writeText(shareUrl);
            toast.success(t('Playlist link copied.', 'لینک لیست پخش کپی شد.'));
        } catch {
            toast.info(shareUrl);
        }
    }

    async function handleInvite(event: React.FormEvent) {
        event.preventDefault();
        if (!inviteEmail.trim() || !isOwner || busy) return;
        setBusy(true);
        setError(null);
        try {
            await mutate(`/media/playlists/${detail.playlist.id}/members`, 'POST', {
                email: inviteEmail.trim(),
                role: inviteRole,
            });
            setInviteEmail('');
            toast.success(t('Collaborator updated.', 'عضو همکاری به‌روزرسانی شد.'));
            await onChanged();
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function handleUpdateMemberRole(email: string, role: string) {
        if (!isOwner || busy) return;
        setBusy(true);
        setError(null);
        try {
            await mutate(`/media/playlists/${detail.playlist.id}/members`, 'POST', { email, role });
            toast.success(t('Role updated.', 'نقش عضو به‌روزرسانی شد.'));
            await onChanged();
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function handleRemoveMember(memberUserId: string) {
        if (!isOwner || busy) return;
        setBusy(true);
        setError(null);
        try {
            await mutate(`/media/playlists/${detail.playlist.id}/members/${memberUserId}`, 'DELETE');
            toast.success(t('Member removed.', 'عضو حذف شد.'));
            await onChanged();
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function handleCreateSnapshot(event: React.FormEvent) {
        event.preventDefault();
        if (!snapshotLabel.trim() || !canEdit || busy) return;
        setBusy(true);
        setError(null);
        try {
            await mutate(`/media/playlists/${detail.playlist.id}/snapshots`, 'POST', {
                label: snapshotLabel.trim(),
            });
            setSnapshotLabel('');
            toast.success(t('Snapshot saved.', 'نسخهٔ پشتیبان ذخیره شد.'));
            await onChanged();
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function handleRestoreSnapshot(snapshotId: string) {
        if (!canEdit || !isManual || busy) return;
        setBusy(true);
        setError(null);
        try {
            const res = await mutate<{ restored_count: number }>(
                `/media/playlists/${detail.playlist.id}/snapshots/${snapshotId}/restore`,
                'POST',
            );
            toast.success(t(`Restored ${res.restored_count} track(s).`, `${res.restored_count} قطعه بازیابی شد.`));
            await onChanged();
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function handleToggleTag(tag: MusicTagOption) {
        if (!isOwner || busy) return;
        setBusy(true);
        setError(null);
        try {
            const tid = Number(tag.id);
            const assigned = assignedTagNames.has(tag.name);
            await mutate(`/media/playlists/${detail.playlist.id}/tags`, assigned ? 'DELETE' : 'POST', {
                tag_ids: [tid],
            });
            await onChanged();
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    const roleLabel = (role: string) =>
        role === 'owner'
            ? t('Owner', 'مالک')
            : role === 'editor'
              ? t('Editor', 'ویرایشگر')
              : role === 'contributor'
                ? t('Contributor', 'مشارکت‌کننده')
                : t('Viewer', 'مشاهده‌گر');

    return (
        <Dialog
            open={open}
            onOpenChange={(next) => {
                if (!busy) {
                    onOpenChange(next);
                    setError(null);
                }
            }}
        >
            <DialogContent
                data-playlist-manage-dialog
                dir={locale === 'fa' ? 'rtl' : 'ltr'}
                lang={locale}
                className="max-h-[90dvh] w-[min(36rem,calc(100vw-1rem))] max-w-xl grid-cols-[minmax(0,1fr)] overflow-y-auto p-4 sm:p-6"
            >
                <DialogHeader>
                    <DialogTitle>{t('Manage playlist', 'مدیریت لیست پخش')}</DialogTitle>
                    <DialogDescription className="truncate">
                        <bdi>{detail.playlist.name}</bdi>
                    </DialogDescription>
                </DialogHeader>

                {error && (
                    <p
                        role="alert"
                        className="rounded-lg border border-destructive/40 bg-destructive/10 p-2.5 text-xs text-danger-text"
                    >
                        {error}
                    </p>
                )}

                <Tabs defaultValue="sharing">
                    <TabsList className="w-full justify-start">
                        <TabsTrigger value="sharing" data-manage-tab-sharing>
                            <Users className="size-3.5" aria-hidden="true" />
                            {t('Sharing & members', 'اشتراک و اعضا')}
                        </TabsTrigger>
                        <TabsTrigger value="snapshots" data-manage-tab-snapshots>
                            <History className="size-3.5" aria-hidden="true" />
                            {t('Snapshots', 'نسخه‌ها')}
                        </TabsTrigger>
                        {isOwner && (
                            <TabsTrigger value="tags" data-manage-tab-tags>
                                <Tag className="size-3.5" aria-hidden="true" />
                                {t('Tags', 'برچسب‌ها')}
                            </TabsTrigger>
                        )}
                    </TabsList>

                    <TabsContent value="sharing" className="space-y-4">
                        <div className="flex flex-wrap items-center justify-between gap-2 rounded-xl border bg-muted/30 p-3 text-xs">
                            <div className="flex flex-wrap items-center gap-1.5">
                                <Badge variant="secondary">{detail.playlist.visibility}</Badge>
                                {detail.playlist.collaborative && (
                                    <Badge variant="outline">{t('Collaborative', 'مشارکتی')}</Badge>
                                )}
                                {detail.playlist.encrypted && (
                                    <Badge variant="outline" className="gap-1">
                                        <Shield className="size-3" aria-hidden="true" />
                                        {t('Encrypted', 'رمزگذاری‌شده')}
                                    </Badge>
                                )}
                            </div>
                            <Button
                                type="button"
                                size="sm"
                                variant="outline"
                                data-playlist-copy-link
                                onClick={() => void copyShareLink()}
                            >
                                <Copy className="size-3.5" aria-hidden="true" />
                                {t('Copy link', 'کپی لینک')}
                            </Button>
                        </div>

                        {isOwner && (
                            <form className="flex flex-col gap-2 sm:flex-row" onSubmit={(e) => void handleInvite(e)}>
                                <Input
                                    type="email"
                                    required
                                    disabled={busy}
                                    data-member-email-input
                                    aria-label={t('Collaborator email', 'ایمیل عضو')}
                                    placeholder={t('member@example.com', 'ایمیل عضو جدید…')}
                                    value={inviteEmail}
                                    onChange={(e) => setInviteEmail(e.target.value)}
                                    className="min-w-0 flex-1"
                                />
                                <div className="w-full shrink-0 sm:w-36">
                                    <AppSelect
                                        data-member-role-select
                                        aria-label={t('Member role', 'نقش عضو')}
                                        value={inviteRole}
                                        disabled={busy}
                                        onValueChange={(val) =>
                                            setInviteRole(val as 'viewer' | 'contributor' | 'editor')
                                        }
                                        options={[
                                            { value: 'viewer', label: t('Viewer', 'مشاهده‌گر') },
                                            { value: 'contributor', label: t('Contributor', 'مشارکت‌کننده') },
                                            { value: 'editor', label: t('Editor', 'ویرایشگر') },
                                        ]}
                                    />
                                </div>
                                <Button
                                    type="submit"
                                    size="sm"
                                    loading={busy}
                                    disabled={busy || !inviteEmail.trim()}
                                    data-member-invite-submit
                                >
                                    <UserPlus className="size-3.5" aria-hidden="true" />
                                    {t('Invite', 'دعوت')}
                                </Button>
                            </form>
                        )}

                        <ul className="divide-y rounded-xl border bg-card">
                            {collaborators.length === 0 ? (
                                <li className="p-3 text-center text-xs text-muted-foreground">
                                    {t('No collaborators yet.', 'هنوز عضوی اضافه نشده است.')}
                                </li>
                            ) : (
                                collaborators.map((m) => (
                                    <li
                                        key={m.user_id}
                                        data-member-row={m.user_id}
                                        className="flex flex-wrap items-center justify-between gap-2 p-2.5 text-xs"
                                    >
                                        <div className="min-w-0 flex-1">
                                            <p className="truncate font-medium text-foreground">{m.name}</p>
                                            <p className="truncate text-muted-foreground">{m.email}</p>
                                        </div>
                                        {isOwner && m.role !== 'owner' ? (
                                            <div className="flex items-center gap-1.5">
                                                <div className="w-32">
                                                    <AppSelect
                                                        aria-label={t(`Role for ${m.name}`, `نقش ${m.name}`)}
                                                        value={m.role}
                                                        disabled={busy}
                                                        onValueChange={(nextRole) =>
                                                            void handleUpdateMemberRole(m.email, nextRole)
                                                        }
                                                        options={[
                                                            { value: 'viewer', label: t('Viewer', 'مشاهده‌گر') },
                                                            {
                                                                value: 'contributor',
                                                                label: t('Contributor', 'مشارکت‌کننده'),
                                                            },
                                                            { value: 'editor', label: t('Editor', 'ویرایشگر') },
                                                        ]}
                                                    />
                                                </div>
                                                <Button
                                                    type="button"
                                                    size="icon"
                                                    variant="ghost"
                                                    className="size-8 text-danger-text"
                                                    disabled={busy}
                                                    data-member-remove={m.user_id}
                                                    aria-label={t(`Remove ${m.name}`, `حذف ${m.name}`)}
                                                    onClick={() => void handleRemoveMember(m.user_id)}
                                                >
                                                    <Trash2 className="size-3.5" aria-hidden="true" />
                                                </Button>
                                            </div>
                                        ) : (
                                            <Badge variant="secondary">{roleLabel(m.role)}</Badge>
                                        )}
                                    </li>
                                ))
                            )}
                        </ul>
                    </TabsContent>

                    <TabsContent value="snapshots" className="space-y-4">
                        {canEdit && (
                            <form className="flex gap-2" onSubmit={(e) => void handleCreateSnapshot(e)}>
                                <Input
                                    type="text"
                                    required
                                    maxLength={120}
                                    disabled={busy}
                                    data-snapshot-label-input
                                    aria-label={t('Snapshot label', 'عنوان نسخه پشتیبان')}
                                    placeholder={t('Snapshot label (e.g. Weekend mix v1)', 'عنوان نسخه (مثلاً نسخهٔ اول)')}
                                    value={snapshotLabel}
                                    onChange={(e) => setSnapshotLabel(e.target.value)}
                                    className="min-w-0 flex-1"
                                />
                                <Button
                                    type="submit"
                                    size="sm"
                                    loading={busy}
                                    disabled={busy || !snapshotLabel.trim()}
                                    data-snapshot-save
                                >
                                    {t('Save', 'ذخیره')}
                                </Button>
                            </form>
                        )}
                        <ul className="divide-y rounded-xl border bg-card">
                            {snapshots.length === 0 ? (
                                <li className="p-3 text-center text-xs text-muted-foreground">
                                    {t('No snapshots saved yet.', 'هنوز نسخهٔ پشتیبانی ذخیره نشده است.')}
                                </li>
                            ) : (
                                snapshots.map((snap) => (
                                    <li
                                        key={snap.id}
                                        data-snapshot-row={snap.id}
                                        className="flex flex-wrap items-center justify-between gap-2 p-2.5 text-xs"
                                    >
                                        <div className="min-w-0 flex-1 space-y-0.5">
                                            <p className="truncate font-medium text-foreground">{snap.label}</p>
                                            <p className="text-muted-foreground">
                                                {snap.track_ids.length} {t('tracks', 'قطعه')} ·{' '}
                                                {new Date(Number(snap.created_at_unix) * 1000).toLocaleString(
                                                    locale === 'fa' ? 'fa-IR' : 'en',
                                                    { dateStyle: 'short', timeStyle: 'short' },
                                                )}
                                            </p>
                                        </div>
                                        {canEdit && isManual && (
                                            <Button
                                                type="button"
                                                size="sm"
                                                variant="outline"
                                                disabled={busy}
                                                data-snapshot-restore={snap.id}
                                                onClick={() => void handleRestoreSnapshot(snap.id)}
                                            >
                                                <RotateCcw className="size-3.5" aria-hidden="true" />
                                                {t('Restore', 'بازیابی')}
                                            </Button>
                                        )}
                                    </li>
                                ))
                            )}
                        </ul>
                    </TabsContent>

                    {isOwner && (
                        <TabsContent value="tags" className="space-y-3">
                            {availableTags.length === 0 ? (
                                <p className="rounded-xl border bg-card p-4 text-center text-xs text-muted-foreground">
                                    {t(
                                        'No tags created yet. Create tags from the Files or Music track dialog first.',
                                        'هنوز برچسبی ایجاد نشده است.',
                                    )}
                                </p>
                            ) : (
                                <div className="flex flex-wrap gap-2 rounded-xl border bg-card p-3">
                                    {availableTags.map((tag) => {
                                        const active = assignedTagNames.has(tag.name);
                                        return (
                                            <Button
                                                key={tag.id}
                                                type="button"
                                                size="sm"
                                                variant={active ? 'default' : 'outline'}
                                                disabled={busy}
                                                data-playlist-tag-toggle={tag.id}
                                                aria-pressed={active}
                                                onClick={() => void handleToggleTag(tag)}
                                            >
                                                <Tag className="size-3" aria-hidden="true" />
                                                {tag.name}
                                            </Button>
                                        );
                                    })}
                                </div>
                            )}
                        </TabsContent>
                    )}
                </Tabs>
            </DialogContent>
        </Dialog>
    );
}
