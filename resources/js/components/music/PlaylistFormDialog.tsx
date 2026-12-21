import { ListMusic, Lock, Sparkles, Trash2 } from 'lucide-react';
import { useEffect, useState } from 'react';
import { AccountField, useAccountText } from '@/components/account/AccountFields';
import { Button } from '@/components/ui/button';
import { ChoiceCard, ChoiceCardGroup } from '@/components/ui/choice-card';
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { AppSelect } from '@/components/ui/select';
import { Switch } from '@/components/ui/switch';
import { errorLabel, json, mutate, type FileEntry, type Page as CatalogPage } from '@/lib/catalog-ui';
import { useLocale } from '@/lib/ui-preferences';
import type { PlaylistDetail } from '@/pages/Music/Index';
import type { MusicTagOption } from './TrackManageModal';
import {
    isSafeImageFile,
    type PlaylistFolderSummary,
    type PlaylistSummary,
    type SmartPlaylistRules,
} from './playlist-helpers';

type Props = {
    open: boolean;
    mode: 'create' | 'edit';
    detail?: PlaylistDetail | null;
    folders: PlaylistFolderSummary[];
    availableTags: MusicTagOption[];
    onOpenChange: (open: boolean) => void;
    onSaved: (playlist: PlaylistSummary, mode: 'create' | 'edit') => Promise<void> | void;
    onDeleted?: (playlistId: string) => Promise<void> | void;
};

export function PlaylistFormDialog({
    open,
    mode,
    detail,
    folders,
    availableTags,
    onOpenChange,
    onSaved,
    onDeleted,
}: Props) {
    const t = useAccountText();
    const locale = useLocale();
    const isEdit = mode === 'edit' && Boolean(detail);
    const isOwner = !isEdit || detail?.role === 'owner';

    const [name, setName] = useState('');
    const [description, setDescription] = useState('');
    const [kind, setKind] = useState<'manual' | 'smart'>('manual');
    const [folderId, setFolderId] = useState('');
    const [coverFileId, setCoverFileId] = useState('');
    const [visibility, setVisibility] = useState<'private' | 'shared' | 'public'>('private');
    const [collaborative, setCollaborative] = useState(false);
    const [allowGuestPlayback, setAllowGuestPlayback] = useState(false);
    const [allowContributorCopy, setAllowContributorCopy] = useState(false);
    const [encrypted, setEncrypted] = useState(false);

    const [smartFavorite, setSmartFavorite] = useState(false);
    const [smartMinRating, setSmartMinRating] = useState('');
    const [smartArtist, setSmartArtist] = useState('');
    const [smartGenre, setSmartGenre] = useState('');
    const [smartTag, setSmartTag] = useState('');
    const [smartSourceKind, setSmartSourceKind] = useState('');

    const [coverFiles, setCoverFiles] = useState<FileEntry[]>([]);
    const [loadingCovers, setLoadingCovers] = useState(false);
    const [busy, setBusy] = useState(false);
    const [confirmDelete, setConfirmDelete] = useState(false);
    const [error, setError] = useState<string | null>(null);

    useEffect(() => {
        if (!open) {
            setError(null);
            setConfirmDelete(false);
            setBusy(false);
            return;
        }
        if (isEdit && detail) {
            const p = detail.playlist;
            const rules = detail.smart_rules ?? null;
            setName(p.name);
            setDescription(p.description);
            setKind(p.kind === 'smart' ? 'smart' : 'manual');
            setFolderId(p.folder_id ?? '');
            setCoverFileId(p.cover_file_id ?? '');
            setVisibility(p.visibility === 'public' ? 'public' : p.visibility === 'shared' ? 'shared' : 'private');
            setCollaborative(p.collaborative);
            setAllowGuestPlayback(p.allow_guest_playback);
            setAllowContributorCopy(p.allow_contributor_copy);
            setEncrypted(p.encrypted);
            setSmartFavorite(rules?.favorite === true);
            setSmartMinRating(rules?.min_rating ? String(rules.min_rating) : '');
            setSmartArtist(rules?.artist ?? '');
            setSmartGenre(rules?.genre ?? '');
            setSmartTag(rules?.tag ?? '');
            setSmartSourceKind(rules?.source_kind ?? '');
        } else {
            setName('');
            setDescription('');
            setKind('manual');
            setFolderId('');
            setCoverFileId('');
            setVisibility('private');
            setCollaborative(false);
            setAllowGuestPlayback(false);
            setAllowContributorCopy(false);
            setEncrypted(false);
            setSmartFavorite(true);
            setSmartMinRating('');
            setSmartArtist('');
            setSmartGenre('');
            setSmartTag('');
            setSmartSourceKind('');
        }
        setConfirmDelete(false);
        setError(null);
    }, [open, isEdit, detail]);

    useEffect(() => {
        if (!open || !isOwner) return;
        const controller = new AbortController();
        setLoadingCovers(true);
        void json<CatalogPage<FileEntry>>('/files/verified?per_page=100', { signal: controller.signal })
            .then((res) => {
                if (!controller.signal.aborted) {
                    setCoverFiles(res.data.filter(isSafeImageFile));
                }
            })
            .catch(() => {
                if (!controller.signal.aborted) setCoverFiles([]);
            })
            .finally(() => {
                if (!controller.signal.aborted) setLoadingCovers(false);
            });
        return () => controller.abort();
    }, [open, isOwner]);

    function buildSmartRules(): SmartPlaylistRules | null {
        if (kind !== 'smart') return null;
        const rules: SmartPlaylistRules = {};
        if (smartFavorite) rules.favorite = true;
        if (smartMinRating) rules.min_rating = Number(smartMinRating);
        if (smartArtist.trim()) rules.artist = smartArtist.trim();
        if (smartGenre.trim()) rules.genre = smartGenre.trim();
        if (smartTag.trim()) rules.tag = smartTag.trim();
        if (smartSourceKind) rules.source_kind = smartSourceKind;
        return rules;
    }

    async function handleSubmit(event: React.FormEvent) {
        event.preventDefault();
        if (!name.trim() || busy) return;
        const rules = buildSmartRules();
        if (kind === 'smart') {
            const hasCondition =
                rules &&
                (rules.favorite || rules.min_rating || rules.artist || rules.genre || rules.tag || rules.source_kind);
            if (!hasCondition) {
                setError(
                    t(
                        'Select at least one rule condition for a smart playlist.',
                        'برای لیست هوشمند حداقل یک شرط انتخاب کنید.',
                    ),
                );
                return;
            }
        }

        setBusy(true);
        setError(null);
        try {
            if (isEdit && detail) {
                const payload: Record<string, unknown> = {
                    name: name.trim(),
                    description: description.trim() || null,
                };
                if (kind === 'smart') payload.smart_rules = rules;
                if (isOwner) {
                    payload.folder_id = folderId ? Number(folderId) : null;
                    payload.cover_file_id = coverFileId ? Number(coverFileId) : null;
                    payload.visibility = visibility;
                    payload.collaborative = kind === 'manual' ? collaborative : false;
                    payload.allow_guest_playback = visibility === 'public' && !encrypted ? allowGuestPlayback : false;
                    payload.allow_contributor_copy = !encrypted ? allowContributorCopy : false;
                    payload.encrypted = encrypted;
                }
                const updated = await mutate<PlaylistSummary>(
                    `/media/playlists/${detail.playlist.id}`,
                    'PATCH',
                    payload,
                );
                await onSaved(updated, 'edit');
                onOpenChange(false);
            } else {
                const created = await mutate<PlaylistSummary>('/media/playlists', 'POST', {
                    folder_id: folderId ? Number(folderId) : null,
                    name: name.trim(),
                    description: description.trim() || null,
                    kind,
                    smart_rules: rules,
                    cover_file_id: coverFileId ? Number(coverFileId) : null,
                    visibility,
                    collaborative: kind === 'manual' ? collaborative : false,
                    allow_guest_playback: visibility === 'public' && !encrypted ? allowGuestPlayback : false,
                    allow_contributor_copy: !encrypted ? allowContributorCopy : false,
                    encrypted,
                });
                await onSaved(created, 'create');
                onOpenChange(false);
            }
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function handleDelete() {
        if (!detail || !isOwner || busy) return;
        setBusy(true);
        setError(null);
        try {
            await mutate(`/media/playlists/${detail.playlist.id}`, 'DELETE');
            onOpenChange(false);
            await onDeleted?.(detail.playlist.id);
        } catch (err) {
            setError(errorLabel(err, locale));
            setBusy(false);
        }
    }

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
                data-create-playlist
                dir={locale === 'fa' ? 'rtl' : 'ltr'}
                lang={locale}
                className="max-h-[90dvh] w-[min(36rem,calc(100vw-1rem))] max-w-xl grid-cols-[minmax(0,1fr)] overflow-y-auto p-4 sm:p-6"
            >
                <DialogHeader>
                    <DialogTitle>
                        {isEdit ? t('Edit playlist', 'ویرایش لیست پخش') : t('Create playlist', 'ایجاد لیست پخش')}
                    </DialogTitle>
                    <DialogDescription>
                        {isEdit
                            ? t(
                                  'Update details, organization, smart rules, or sharing permissions.',
                                  'جزئیات، پوشه، قوانین هوشمند یا تنظیمات اشتراک‌گذاری را ویرایش کنید.',
                              )
                            : t(
                                  'Choose how to collect tracks and who can access this playlist.',
                                  'شیوهٔ گردآوری قطعات و سطح دسترسی به این لیست را انتخاب کنید.',
                              )}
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
                <form className="space-y-4 text-sm" onSubmit={(e) => void handleSubmit(e)}>
                    {!isEdit && (
                        <div className="space-y-2">
                            <p className="text-xs font-medium text-muted-foreground">{t('Kind', 'نوع')}</p>
                            <ChoiceCardGroup label={t('Playlist type', 'نوع لیست پخش')} columns={2}>
                                <ChoiceCard
                                    selected={kind === 'manual'}
                                    onSelect={() => setKind('manual')}
                                    title={t('Manual', 'دستی')}
                                    description={t(
                                        'Hand-pick tracks you want in this playlist',
                                        'انتخاب دستی قطعات دلخواه',
                                    )}
                                    icon={ListMusic}
                                    tone="indigo"
                                />
                                <ChoiceCard
                                    selected={kind === 'smart'}
                                    onSelect={() => {
                                        setKind('smart');
                                        setCollaborative(false);
                                    }}
                                    title={t('Smart rules', 'هوشمند')}
                                    description={t(
                                        'Automatically include matching tracks',
                                        'افزودن خودکار بر اساس قوانین',
                                    )}
                                    icon={Sparkles}
                                    tone="violet"
                                />
                            </ChoiceCardGroup>
                        </div>
                    )}

                    <div className="grid gap-3 sm:grid-cols-2">
                        <AccountField
                            id="pl-name"
                            label={t('Name', 'نام')}
                            value={name}
                            maxLength={120}
                            onChange={(e) => setName(e.target.value)}
                            required
                        />
                        <AccountField
                            id="pl-desc"
                            label={t('Description (optional)', 'توضیحات (اختیاری)')}
                            value={description}
                            maxLength={500}
                            onChange={(e) => setDescription(e.target.value)}
                        />
                    </div>

                    {isOwner && (
                        <div className="grid gap-3 sm:grid-cols-2">
                            <div className="space-y-1 text-xs">
                                <span className="font-medium">{t('Folder (optional)', 'پوشه (اختیاری)')}</span>
                                <AppSelect
                                    data-playlist-folder-select
                                    aria-label={t('Folder', 'پوشه')}
                                    value={folderId}
                                    disabled={busy}
                                    placeholder={t('No folder', 'بدون پوشه')}
                                    onValueChange={setFolderId}
                                    options={[
                                        { value: '', label: t('No folder', 'بدون پوشه') },
                                        ...folders.map((f) => ({ value: f.id, label: f.name })),
                                    ]}
                                />
                            </div>
                            <div className="space-y-1 text-xs">
                                <span className="font-medium">
                                    {t('Cover artwork (optional)', 'تصویر کاور (اختیاری)')}
                                </span>
                                <AppSelect
                                    data-playlist-cover-select
                                    aria-label={t('Cover artwork', 'تصویر کاور')}
                                    value={coverFileId}
                                    disabled={busy || loadingCovers}
                                    placeholder={
                                        loadingCovers
                                            ? t('Loading images…', 'در حال بارگذاری تصاویر…')
                                            : t('Default artwork', 'کاور پیش‌فرض')
                                    }
                                    onValueChange={setCoverFileId}
                                    options={[
                                        { value: '', label: t('Default artwork', 'کاور پیش‌فرض') },
                                        ...coverFiles.map((f) => ({ value: f.id, label: f.name })),
                                    ]}
                                />
                            </div>
                        </div>
                    )}

                    {kind === 'smart' && (
                        <div className="space-y-3 rounded-xl border border-border/75 bg-muted/30 p-3">
                            <p className="text-xs font-semibold text-foreground">
                                {t('Smart playlist rules', 'قوانین لیست هوشمند')}
                            </p>
                            <div className="grid gap-3 sm:grid-cols-2">
                                <AccountField
                                    id="pl-smart-artist"
                                    label={t('Artist (optional)', 'هنرمند (اختیاری)')}
                                    value={smartArtist}
                                    onChange={(e) => setSmartArtist(e.target.value)}
                                />
                                <AccountField
                                    id="pl-smart-genre"
                                    label={t('Genre (optional)', 'سبک (اختیاری)')}
                                    value={smartGenre}
                                    onChange={(e) => setSmartGenre(e.target.value)}
                                />
                                <div className="space-y-1 text-xs">
                                    <span className="font-medium">{t('Minimum rating', 'حداقل امتیاز')}</span>
                                    <AppSelect
                                        aria-label={t('Minimum rating', 'حداقل امتیاز')}
                                        value={smartMinRating}
                                        disabled={busy}
                                        placeholder={t('Any rating', 'هر امتیازی')}
                                        onValueChange={setSmartMinRating}
                                        options={[
                                            { value: '', label: t('Any rating', 'هر امتیازی') },
                                            { value: '1', label: '1★+' },
                                            { value: '2', label: '2★+' },
                                            { value: '3', label: '3★+' },
                                            { value: '4', label: '4★+' },
                                            { value: '5', label: '5★' },
                                        ]}
                                    />
                                </div>
                                <div className="space-y-1 text-xs">
                                    <span className="font-medium">{t('Source', 'منبع')}</span>
                                    <AppSelect
                                        aria-label={t('Track source', 'منبع قطعه')}
                                        value={smartSourceKind}
                                        disabled={busy}
                                        placeholder={t('Any source', 'همه منابع')}
                                        onValueChange={setSmartSourceKind}
                                        options={[
                                            { value: '', label: t('Any source', 'همه منابع') },
                                            { value: 'storage', label: t('Storage', 'فایل‌ها') },
                                            { value: 'chat', label: t('Telegram', 'تلگرام') },
                                            { value: 'copied', label: t('Copied', 'کپی‌شده') },
                                        ]}
                                    />
                                </div>
                                <div className="space-y-1 text-xs sm:col-span-2">
                                    {availableTags.length > 0 ? (
                                        <>
                                            <span className="font-medium">
                                                {t('Tag (optional)', 'برچسب (اختیاری)')}
                                            </span>
                                            <AppSelect
                                                aria-label={t('Smart rule tag', 'برچسب قانون هوشمند')}
                                                value={smartTag}
                                                disabled={busy}
                                                placeholder={t('Any tag', 'همه برچسب‌ها')}
                                                onValueChange={setSmartTag}
                                                options={[
                                                    { value: '', label: t('Any tag', 'همه برچسب‌ها') },
                                                    ...availableTags.map((tag) => ({
                                                        value: tag.name,
                                                        label: tag.name,
                                                    })),
                                                ]}
                                            />
                                        </>
                                    ) : (
                                        <AccountField
                                            id="pl-smart-tag"
                                            label={t('Tag (optional)', 'برچسب (اختیاری)')}
                                            value={smartTag}
                                            onChange={(e) => setSmartTag(e.target.value)}
                                        />
                                    )}
                                </div>
                            </div>
                            <label className="flex items-center gap-2 text-xs">
                                <input
                                    type="checkbox"
                                    checked={smartFavorite}
                                    onChange={(e) => setSmartFavorite(e.target.checked)}
                                />
                                {t('Include favorite tracks only', 'فقط قطعات مورد علاقه')}
                            </label>
                        </div>
                    )}

                    {isOwner && (
                        <div className="space-y-3 rounded-xl border border-border/75 bg-card p-3">
                            <p className="text-xs font-semibold text-foreground">
                                {t('Sharing & privacy', 'اشتراک‌گذاری و حریم خصوصی')}
                            </p>
                            <div className="space-y-1 text-xs">
                                <span className="font-medium">{t('Visibility', 'وضعیت نمایش')}</span>
                                <AppSelect
                                    data-playlist-visibility-select
                                    aria-label={t('Playlist visibility', 'وضعیت نمایش لیست پخش')}
                                    value={visibility}
                                    disabled={busy}
                                    onValueChange={(val) => {
                                        const next = val as 'private' | 'shared' | 'public';
                                        setVisibility(next);
                                        if (next === 'public') setEncrypted(false);
                                        else setAllowGuestPlayback(false);
                                    }}
                                    options={[
                                        { value: 'private', label: t('Private (only me)', 'خصوصی (فقط من)') },
                                        {
                                            value: 'shared',
                                            label: t('Shared (invited members)', 'اشتراکی (اعضای دعوت‌شده)'),
                                        },
                                        {
                                            value: 'public',
                                            label: t('Public (discoverable)', 'عمومی (قابل کشف)'),
                                        },
                                    ]}
                                />
                            </div>
                            <div className="flex items-center justify-between gap-3 text-xs">
                                <div>
                                    <p className="font-medium text-foreground">
                                        {t('Collaborative playlist', 'لیست پخش مشارکتی')}
                                    </p>
                                    <p className="text-muted-foreground">
                                        {t(
                                            'Allow invited contributors to add and remove their own tracks.',
                                            'مشارکت‌کنندگان بتوانند قطعات خود را اضافه و حذف کنند.',
                                        )}
                                    </p>
                                </div>
                                <Switch
                                    data-playlist-collaborative-switch
                                    checked={kind === 'manual' && collaborative}
                                    disabled={busy || kind === 'smart'}
                                    aria-label={t('Collaborative playlist', 'لیست پخش مشارکتی')}
                                    onCheckedChange={(checked) => setCollaborative(Boolean(checked))}
                                />
                            </div>
                            <div className="flex items-center justify-between gap-3 text-xs">
                                <div>
                                    <p className="font-medium text-foreground">
                                        {t('Allow guest playback', 'پخش برای مهمان')}
                                    </p>
                                    <p className="text-muted-foreground">
                                        {t(
                                            'Let signed-out visitors listen on public, non-encrypted playlists.',
                                            'بازدیدکنندگان بدون ورود بتوانند لیست عمومی را پخش کنند.',
                                        )}
                                    </p>
                                </div>
                                <Switch
                                    data-playlist-guest-switch
                                    checked={visibility === 'public' && !encrypted && allowGuestPlayback}
                                    disabled={busy || visibility !== 'public' || encrypted}
                                    aria-label={t('Allow guest playback', 'پخش برای مهمان')}
                                    onCheckedChange={(checked) => setAllowGuestPlayback(Boolean(checked))}
                                />
                            </div>
                            <div className="flex items-center justify-between gap-3 text-xs">
                                <div>
                                    <p className="font-medium text-foreground">
                                        {t('Allow contributor track copy', 'اجازهٔ کپی قطعات مشارکتی')}
                                    </p>
                                    <p className="text-muted-foreground">
                                        {t(
                                            'Members may copy tracks that contributors explicitly authorize.',
                                            'اعضا می‌توانند قطعاتی که مشارکت‌کننده اجازه داده را کپی کنند.',
                                        )}
                                    </p>
                                </div>
                                <Switch
                                    data-playlist-copy-switch
                                    checked={!encrypted && allowContributorCopy}
                                    disabled={busy || encrypted}
                                    aria-label={t('Allow contributor track copy', 'اجازهٔ کپی قطعات مشارکتی')}
                                    onCheckedChange={(checked) => setAllowContributorCopy(Boolean(checked))}
                                />
                            </div>
                            <div className="flex items-center justify-between gap-3 text-xs">
                                <div>
                                    <p className="flex items-center gap-1 font-medium text-foreground">
                                        <Lock className="size-3.5" aria-hidden="true" />
                                        {t('Encrypted playlist', 'لیست پخش رمزگذاری‌شده')}
                                    </p>
                                    <p className="text-muted-foreground">
                                        {t(
                                            'Requires verified protection devices; disables public and guest access.',
                                            'نیازمند دستگاه حفاظت تأییدشده است؛ دسترسی عمومی و مهمان را غیرفعال می‌کند.',
                                        )}
                                    </p>
                                </div>
                                <Switch
                                    data-playlist-encrypted-switch
                                    checked={encrypted}
                                    disabled={busy}
                                    aria-label={t('Encrypted playlist', 'لیست پخش رمزگذاری‌شده')}
                                    onCheckedChange={(checked) => {
                                        const on = Boolean(checked);
                                        setEncrypted(on);
                                        if (on) {
                                            if (visibility === 'public') setVisibility('shared');
                                            setAllowGuestPlayback(false);
                                            setAllowContributorCopy(false);
                                        }
                                    }}
                                />
                            </div>
                        </div>
                    )}

                    <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
                        <div className="flex flex-wrap gap-2">
                            <Button type="submit" size="sm" loading={busy} disabled={busy || !name.trim()}>
                                {isEdit ? t('Save changes', 'ذخیره تغییرات') : t('Create', 'ایجاد')}
                            </Button>
                            <Button
                                type="button"
                                size="sm"
                                variant="outline"
                                disabled={busy}
                                onClick={() => {
                                    onOpenChange(false);
                                    setError(null);
                                }}
                            >
                                {t('Cancel', 'انصراف')}
                            </Button>
                        </div>

                        {isEdit && isOwner && (
                            <div className="flex items-center gap-1.5">
                                {confirmDelete ? (
                                    <>
                                        <Button
                                            type="button"
                                            size="sm"
                                            variant="destructive"
                                            loading={busy}
                                            data-playlist-delete-confirm
                                            onClick={() => void handleDelete()}
                                        >
                                            {t('Confirm delete', 'تأیید حذف')}
                                        </Button>
                                        <Button
                                            type="button"
                                            size="sm"
                                            variant="ghost"
                                            disabled={busy}
                                            onClick={() => setConfirmDelete(false)}
                                        >
                                            {t('Keep', 'انصراف')}
                                        </Button>
                                    </>
                                ) : (
                                    <Button
                                        type="button"
                                        size="sm"
                                        variant="ghost"
                                        className="text-danger-text hover:text-danger-text"
                                        disabled={busy}
                                        data-playlist-delete
                                        onClick={() => setConfirmDelete(true)}
                                    >
                                        <Trash2 className="size-3.5" aria-hidden="true" />
                                        {t('Delete', 'حذف')}
                                    </Button>
                                )}
                            </div>
                        )}
                    </div>
                </form>
            </DialogContent>
        </Dialog>
    );
}
