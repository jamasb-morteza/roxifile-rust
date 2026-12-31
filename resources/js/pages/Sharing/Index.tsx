import { Head, usePage } from '@inertiajs/react';
import {
    Check,
    Copy,
    FileText,
    Folder as FolderIcon,
    FolderInput,
    Globe,
    Link2,
    LockKeyhole,
    Plus,
    RefreshCw,
    Share2,
    ShieldCheck,
    Upload,
    UserCheck,
    Users,
    X,
} from 'lucide-react';
import { useCallback, useEffect, useMemo, useState } from 'react';
import { AccountField, useAccountText } from '@/components/account/AccountFields';
import { CreatorOffersPanel } from '@/components/sharing/CreatorOffersPanel';
import { EncryptedGrantsPanel } from '@/components/sharing/EncryptedGrantsPanel';
import DestinationPicker from '@/components/file-manager/DestinationPicker';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { ChoiceCard, ChoiceCardGroup } from '@/components/ui/choice-card';
import { AppSelect } from '@/components/ui/select';
import { IconBadge, iconToneClass } from '@/components/ui/icon-badge';
import { Input } from '@/components/ui/input';
import { useNavigationGuard } from '@/layouts/navigation-guard';
import { errorLabel, json, mutate, type FileEntry, type Folder, type Page as CatalogPage } from '@/lib/catalog-ui';
import { storageSize } from '@/lib/storage-usage';
import { useLocale } from '@/lib/ui-preferences';

export type ShareLinkSummary = {
    id: string;
    target_kind: string;
    target_id: string;
    audience: string;
    recipient_user_id: string | null;
    has_password: boolean;
    allow_download: boolean;
    max_downloads: number | null;
    download_count: number;
    expires_at_unix: string | null;
    revoked_at_unix: string | null;
};

export type CreatedShareLink = {
    link: ShareLinkSummary;
    token: string;
};

export type IncomingShareSummary = {
    id: string;
    owner_id: string;
    target_kind: string;
    target_id: string;
    audience: string;
    allow_download: boolean;
    has_password: boolean;
    max_downloads: number | null;
    download_count: number;
    expires_at_unix: string | null;
};

export type SaveRequestSummary = {
    id: string;
    share_link_id: string;
    source_owner_id: string;
    source_file_id: string;
    destination_directory_id: string | null;
    copied_name: string;
    size_bytes: string;
    expected_sha256: string;
    status: string;
};

export type FileRequestSummary = {
    id: string;
    directory_id: string | null;
    name: string;
    has_password: boolean;
    max_submissions: number | null;
    submission_count: number;
    max_total_bytes: string | null;
    used_bytes: string;
    expires_at_unix: string | null;
    revoked_at_unix: string | null;
};

export type CreatedFileRequest = {
    request: FileRequestSummary;
    token: string;
};

export type FileRequestSubmissionSummary = {
    id: string;
    filename: string;
    size_bytes: string;
    sha256: string;
    submitted_by_user_id: string | null;
    created_at_unix: string;
};

type SharingView = 'outgoing' | 'incoming' | 'requests' | 'encrypted' | 'creator';

function initialSharingView(): SharingView {
    if (typeof window === 'undefined') return 'outgoing';
    const raw = new URLSearchParams(window.location.search).get('view');
    if (raw === 'incoming' || raw === 'requests' || raw === 'encrypted' || raw === 'creator') return raw;
    return 'outgoing';
}

const EMPTY_FORBIDDEN = new Set<string>();

function formatUnix(unixSeconds: string | null, locale: string): string | null {
    if (!unixSeconds) return null;
    const secs = Number(unixSeconds);
    if (!Number.isFinite(secs) || secs <= 0) return unixSeconds;
    return new Date(secs * 1000).toLocaleString(locale === 'fa' ? 'fa-IR' : 'en-US');
}

function formatBytesString(raw: string): string {
    try {
        return storageSize(BigInt(raw));
    } catch {
        return raw;
    }
}

export default function SharingIndex() {
    const t = useAccountText();
    const locale = useLocale();
    const pageProps = usePage<{ auth?: { user?: { id?: string | number } | null } }>().props;
    const ownerId = pageProps.auth?.user?.id != null ? String(pageProps.auth.user.id) : null;
    const [view, setView] = useState<SharingView>(() => initialSharingView());
    const [links, setLinks] = useState<ShareLinkSummary[]>([]);
    const [incoming, setIncoming] = useState<IncomingShareSummary[]>([]);
    const [requests, setRequests] = useState<FileRequestSummary[]>([]);
    const [files, setFiles] = useState<FileEntry[]>([]);
    const [directories, setDirectories] = useState<Folder[]>([]);
    const [loading, setLoading] = useState(true);
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState<string | null>(null);
    const [notice, setNotice] = useState<string | null>(null);
    const [createdToken, setCreatedToken] = useState<{ label: string; token: string } | null>(null);
    const [copiedToken, setCopiedToken] = useState(false);
    const [query, setQuery] = useState('');

    // Create link form
    const [createLinkOpen, setCreateLinkOpen] = useState(false);
    const [targetKind, setTargetKind] = useState<'file' | 'directory'>('file');
    const [targetId, setTargetId] = useState('');
    const [audience, setAudience] = useState<'public' | 'private' | 'recipient'>('public');
    const [recipientUserId, setRecipientUserId] = useState('');
    const [allowDownload, setAllowDownload] = useState(true);
    const [linkExpirySecs, setLinkExpirySecs] = useState('');
    const [linkMaxDownloads, setLinkMaxDownloads] = useState('');
    const [linkPassword, setLinkPassword] = useState('');

    // Create file request form
    const [createRequestOpen, setCreateRequestOpen] = useState(false);
    const [requestName, setRequestName] = useState('');
    const [requestDir, setRequestDir] = useState<{ id: string | null; name: string }>({
        id: null,
        name: '',
    });
    const [requestPickingDir, setRequestPickingDir] = useState(false);
    const [requestExpirySecs, setRequestExpirySecs] = useState('');
    const [requestMaxSubmissions, setRequestMaxSubmissions] = useState('');
    const [requestMaxMb, setRequestMaxMb] = useState('');
    const [requestPassword, setRequestPassword] = useState('');

    // Confirmations & submissions
    const [confirmRevoke, setConfirmRevoke] = useState<{ kind: 'link' | 'request'; id: string; label: string } | null>(
        null,
    );
    const [savingIncoming, setSavingIncoming] = useState<IncomingShareSummary | null>(null);
    const [saveName, setSaveName] = useState('');
    const [saveDir, setSaveDir] = useState<{ id: string | null; name: string }>({ id: null, name: '' });
    const [savePickingDir, setSavePickingDir] = useState(false);
    const [openSubmissionsId, setOpenSubmissionsId] = useState<string | null>(null);
    const [submissionsByRequest, setSubmissionsByRequest] = useState<Record<string, FileRequestSubmissionSummary[]>>(
        {},
    );

    useNavigationGuard(busy);

    const loadAll = useCallback(async () => {
        setLoading(true);
        setError(null);
        try {
            const [linksRes, incomingRes, requestsRes, filesRes, dirsRes] = await Promise.all([
                json<{ data: ShareLinkSummary[] }>('/sharing/links'),
                json<{ data: IncomingShareSummary[] }>('/sharing/incoming'),
                json<{ data: FileRequestSummary[] }>('/sharing/requests'),
                json<CatalogPage<FileEntry>>('/files/verified').catch(() => ({ data: [], next_cursor: null })),
                json<CatalogPage<Folder>>('/directories').catch(() => ({ data: [], next_cursor: null })),
            ]);
            setLinks(linksRes.data);
            setIncoming(incomingRes.data);
            setRequests(requestsRes.data);
            setFiles(filesRes.data.filter((f) => !f.trashed));
            setDirectories(dirsRes.data.filter((d) => !d.trashed));
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setLoading(false);
        }
    }, [locale]);

    useEffect(() => {
        void loadAll();
    }, [loadAll]);

    const fileMap = useMemo(() => new Map(files.map((f) => [f.id, f.name])), [files]);
    const dirMap = useMemo(() => new Map(directories.map((d) => [d.id, d.name])), [directories]);

    function resolveTargetLabel(kind: string, id: string): string {
        if (kind === 'file') {
            const found = fileMap.get(id);
            return found ? `${found} (#${id})` : `${t('File', 'فایل')} #${id}`;
        }
        const found = dirMap.get(id);
        return found ? `${found} (#${id})` : `${t('Folder', 'پوشه')} #${id}`;
    }

    function linkStatus(link: ShareLinkSummary): { text: string; variant: 'secondary' | 'outline' | 'destructive' } {
        if (link.revoked_at_unix) return { text: t('Revoked', 'لغوشده'), variant: 'outline' };
        if (link.expires_at_unix && Number(link.expires_at_unix) * 1000 <= Date.now()) {
            return { text: t('Expired', 'منقضی'), variant: 'outline' };
        }
        if (link.max_downloads !== null && link.download_count >= link.max_downloads) {
            return { text: t('Limit reached', 'تکمیل سقف'), variant: 'outline' };
        }
        return { text: t('Active', 'فعال'), variant: 'secondary' };
    }

    function requestStatus(req: FileRequestSummary): { text: string; variant: 'secondary' | 'outline' } {
        if (req.revoked_at_unix) return { text: t('Revoked', 'لغوشده'), variant: 'outline' };
        if (req.expires_at_unix && Number(req.expires_at_unix) * 1000 <= Date.now()) {
            return { text: t('Expired', 'منقضی'), variant: 'outline' };
        }
        if (req.max_submissions !== null && req.submission_count >= req.max_submissions) {
            return { text: t('Limit reached', 'تکمیل سقف'), variant: 'outline' };
        }
        return { text: t('Active', 'فعال'), variant: 'secondary' };
    }

    function audienceLabel(aud: string): string {
        if (aud === 'public') return t('Anyone with link', 'عمومی با لینک');
        if (aud === 'private') return t('Signed-in users', 'کاربران واردشده');
        if (aud === 'recipient') return t('Specific recipient', 'گیرنده مشخص');
        return aud;
    }

    async function handleCreateLink(event: React.FormEvent) {
        event.preventDefault();
        const parsedId = Number(targetId.trim());
        if (!Number.isSafeInteger(parsedId) || parsedId <= 0) return;
        setBusy(true);
        setError(null);
        setNotice(null);
        try {
            const payload = {
                target_kind: targetKind,
                target_id: parsedId,
                audience,
                recipient_user_id:
                    audience === 'recipient' && recipientUserId.trim() ? Number(recipientUserId.trim()) : null,
                password: linkPassword ? linkPassword : null,
                expires_in_seconds: linkExpirySecs ? Number(linkExpirySecs) : null,
                max_downloads: linkMaxDownloads.trim() ? Number(linkMaxDownloads.trim()) : null,
                allow_download: allowDownload,
            };
            const created = await mutate<CreatedShareLink>('/sharing/links', 'POST', payload);
            setCreatedToken({
                label: t(
                    'Share link token created (shown once):',
                    'توکن لینک اشتراک ایجاد شد (فقط یک‌بار نمایش داده می‌شود):',
                ),
                token: created.token,
            });
            setCopiedToken(false);
            setCreateLinkOpen(false);
            setLinkPassword('');
            setLinkMaxDownloads('');
            setRecipientUserId('');
            await loadAll();
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function handleCreateRequest(event: React.FormEvent) {
        event.preventDefault();
        if (!requestName.trim()) return;
        setBusy(true);
        setError(null);
        setNotice(null);
        try {
            const maxMb = requestMaxMb.trim() ? Number(requestMaxMb.trim()) : null;
            const payload = {
                name: requestName.trim(),
                directory_id: requestDir.id ? Number(requestDir.id) : null,
                password: requestPassword ? requestPassword : null,
                expires_in_seconds: requestExpirySecs ? Number(requestExpirySecs) : null,
                max_submissions: requestMaxSubmissions.trim() ? Number(requestMaxSubmissions.trim()) : null,
                max_total_bytes: maxMb && Number.isFinite(maxMb) && maxMb > 0 ? Math.trunc(maxMb * 1024 * 1024) : null,
            };
            const created = await mutate<CreatedFileRequest>('/sharing/requests', 'POST', payload);
            setCreatedToken({
                label: t(
                    'File request token created (shown once):',
                    'توکن درخواست فایل ایجاد شد (فقط یک‌بار نمایش داده می‌شود):',
                ),
                token: created.token,
            });
            setCopiedToken(false);
            setCreateRequestOpen(false);
            setRequestName('');
            setRequestPassword('');
            setRequestMaxSubmissions('');
            setRequestMaxMb('');
            await loadAll();
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function handleRevoke() {
        if (!confirmRevoke) return;
        setBusy(true);
        setError(null);
        setNotice(null);
        try {
            const path =
                confirmRevoke.kind === 'link'
                    ? `/sharing/links/${confirmRevoke.id}`
                    : `/sharing/requests/${confirmRevoke.id}`;
            await mutate(path, 'DELETE');
            setNotice(t('Access revoked.', 'دسترسی لغو شد.'));
            setConfirmRevoke(null);
            await loadAll();
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function handleSaveIncoming(event: React.FormEvent) {
        event.preventDefault();
        if (!savingIncoming || !saveName.trim()) return;
        setBusy(true);
        setError(null);
        setNotice(null);
        try {
            const res = await mutate<SaveRequestSummary>(`/sharing/links/${savingIncoming.id}/save`, 'POST', {
                destination_directory_id: saveDir.id ? Number(saveDir.id) : null,
                copied_name: saveName.trim(),
            });
            setNotice(
                t(
                    `Saved "${res.copied_name}" (${formatBytesString(res.size_bytes)}) to your library.`,
                    `«${res.copied_name}» (${formatBytesString(res.size_bytes)}) در کتابخانه شما ذخیره شد.`,
                ),
            );
            setSavingIncoming(null);
            setSaveName('');
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function toggleSubmissions(requestId: string) {
        if (openSubmissionsId === requestId) {
            setOpenSubmissionsId(null);
            return;
        }
        setError(null);
        try {
            const res = await json<{ data: FileRequestSubmissionSummary[] }>(
                `/sharing/requests/${requestId}/submissions`,
            );
            setSubmissionsByRequest((prev) => ({ ...prev, [requestId]: res.data }));
            setOpenSubmissionsId(requestId);
        } catch (err) {
            setError(errorLabel(err, locale));
        }
    }

    async function copyToken(token: string) {
        try {
            await navigator.clipboard.writeText(token);
            setCopiedToken(true);
        } catch {
            setCopiedToken(false);
        }
    }

    const filterText = query.trim().toLocaleLowerCase();
    const filteredLinks = links.filter(
        (l) => !filterText || resolveTargetLabel(l.target_kind, l.target_id).toLocaleLowerCase().includes(filterText),
    );
    const filteredIncoming = incoming.filter(
        (s) => !filterText || resolveTargetLabel(s.target_kind, s.target_id).toLocaleLowerCase().includes(filterText),
    );
    const filteredRequests = requests.filter((r) => !filterText || r.name.toLocaleLowerCase().includes(filterText));

    return (
        <main lang={locale} dir={locale === 'fa' ? 'rtl' : 'ltr'} className="min-h-full">
            <Head title={t('Sharing', 'اشتراک‌گذاری')} />
            <div className="workspace-frame workspace-page">
                <header className="workspace-heading">
                    <div className="min-w-0 space-y-1">
                        <h1 className="page-title">{t('Sharing & file requests', 'اشتراک‌گذاری و درخواست فایل')}</h1>
                        <p className="text-sm text-muted-foreground">
                            {t(
                                'Manage share links, files shared with you, and upload-only file requests.',
                                'لینک‌های اشتراک، فایل‌های اشتراک‌گذاشته‌شده با شما و درخواست‌های دریافت فایل را مدیریت کنید.',
                            )}
                        </p>
                    </div>
                    <div className="flex flex-wrap items-center gap-1.5">
                        <Button
                            type="button"
                            size="sm"
                            variant="outline"
                            onClick={() => void loadAll()}
                            disabled={loading || busy}
                        >
                            <RefreshCw className={`size-3.5 ${loading ? 'animate-spin' : ''}`} aria-hidden="true" />
                            {t('Refresh', 'تازه‌سازی')}
                        </Button>
                        {view === 'outgoing' && (
                            <Button
                                type="button"
                                size="sm"
                                disabled={busy}
                                onClick={() => {
                                    setCreateRequestOpen(false);
                                    setCreateLinkOpen((v) => !v);
                                }}
                            >
                                <Plus className="size-3.5" aria-hidden="true" />
                                {t('New share', 'اشتراک جدید')}
                            </Button>
                        )}
                        {view === 'requests' && (
                            <Button
                                type="button"
                                size="sm"
                                disabled={busy}
                                onClick={() => {
                                    setCreateLinkOpen(false);
                                    setCreateRequestOpen((v) => !v);
                                }}
                            >
                                <Plus className="size-3.5" aria-hidden="true" />
                                {t('New request', 'درخواست جدید')}
                            </Button>
                        )}
                    </div>
                </header>

                <nav
                    aria-label={t('Sharing views', 'بخش‌های اشتراک‌گذاری')}
                    className="flex flex-wrap items-center gap-1.5"
                >
                    <Button
                        type="button"
                        size="sm"
                        variant={view === 'outgoing' ? 'secondary' : 'outline'}
                        aria-pressed={view === 'outgoing'}
                        onClick={() => setView('outgoing')}
                    >
                        <Share2 className={`size-3.5 ${iconToneClass('sky')}`} aria-hidden="true" />
                        {t('Shared by me', 'اشتراک‌های من')}
                        <Badge variant="outline" className="tabular-nums">
                            {links.length}
                        </Badge>
                    </Button>
                    <Button
                        type="button"
                        size="sm"
                        variant={view === 'incoming' ? 'secondary' : 'outline'}
                        aria-pressed={view === 'incoming'}
                        onClick={() => setView('incoming')}
                    >
                        <Users className={`size-3.5 ${iconToneClass('emerald')}`} aria-hidden="true" />
                        {t('Shared with me', 'اشتراک با من')}
                        <Badge variant="outline" className="tabular-nums">
                            {incoming.length}
                        </Badge>
                    </Button>
                    <Button
                        type="button"
                        size="sm"
                        variant={view === 'requests' ? 'secondary' : 'outline'}
                        aria-pressed={view === 'requests'}
                        onClick={() => setView('requests')}
                    >
                        <Upload className={`size-3.5 ${iconToneClass('violet')}`} aria-hidden="true" />
                        {t('File requests', 'درخواست‌های فایل')}
                        <Badge variant="outline" className="tabular-nums">
                            {requests.length}
                        </Badge>
                    </Button>
                    <Button
                        type="button"
                        size="sm"
                        data-sharing-tab-encrypted
                        variant={view === 'encrypted' ? 'secondary' : 'outline'}
                        aria-pressed={view === 'encrypted'}
                        onClick={() => setView('encrypted')}
                    >
                        <LockKeyhole className={`size-3.5 ${iconToneClass('emerald')}`} aria-hidden="true" />
                        {t('Encrypted grants', 'دسترسی‌های رمزنگاری‌شده')}
                    </Button>
                    <Button
                        type="button"
                        size="sm"
                        data-sharing-tab-creator
                        variant={view === 'creator' ? 'secondary' : 'outline'}
                        aria-pressed={view === 'creator'}
                        onClick={() => setView('creator')}
                    >
                        {t('Creator packs', 'بسته‌های سازنده')}
                    </Button>
                </nav>

                {createdToken && (
                    <section
                        role="status"
                        className="flex flex-wrap items-center justify-between gap-2 rounded-lg border bg-muted/50 p-3 text-sm"
                    >
                        <div className="min-w-0 space-y-1">
                            <p className="font-medium">{createdToken.label}</p>
                            <code dir="ltr" className="block break-all text-start font-mono text-xs">
                                {createdToken.token}
                            </code>
                        </div>
                        <div className="flex items-center gap-1.5">
                            <Button
                                type="button"
                                size="sm"
                                variant="outline"
                                onClick={() => void copyToken(createdToken.token)}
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
                                aria-label={t('Dismiss token notice', 'بستن اعلان توکن')}
                                onClick={() => setCreatedToken(null)}
                            >
                                <X className="size-3.5" aria-hidden="true" />
                            </Button>
                        </div>
                    </section>
                )}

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

                {confirmRevoke && (
                    <section
                        aria-label={t('Confirm revocation', 'تأیید لغو دسترسی')}
                        className="space-y-2 rounded-lg border p-3 text-sm"
                    >
                        <p className="font-medium break-all">{confirmRevoke.label}</p>
                        <p className="text-muted-foreground">
                            {t(
                                'Revoke this access? Existing links or request tokens will stop working immediately.',
                                'این دسترسی لغو شود؟ توکن فعلی بلافاصله از کار می‌افتد.',
                            )}
                        </p>
                        <div className="flex flex-wrap gap-2">
                            <Button
                                type="button"
                                size="sm"
                                variant="destructive"
                                disabled={busy}
                                onClick={() => void handleRevoke()}
                            >
                                {t('Confirm revoke', 'تأیید لغو')}
                            </Button>
                            <Button
                                type="button"
                                size="sm"
                                variant="outline"
                                disabled={busy}
                                onClick={() => setConfirmRevoke(null)}
                            >
                                {t('Cancel', 'انصراف')}
                            </Button>
                        </div>
                    </section>
                )}

                {createLinkOpen && view === 'outgoing' && (
                    <form
                        className="space-y-4 rounded-xl border border-border/75 bg-card p-4 text-sm shadow-xs"
                        onSubmit={(e) => void handleCreateLink(e)}
                    >
                        <div className="flex items-center justify-between gap-2">
                            <div className="flex items-center gap-2.5">
                                <IconBadge icon={Share2} tone="sky" size="sm" />
                                <h2 className="font-semibold">{t('Create share link', 'ایجاد لینک اشتراک')}</h2>
                            </div>
                            <Button
                                type="button"
                                size="icon"
                                variant="ghost"
                                aria-label={t('Close create share form', 'بستن فرم اشتراک')}
                                onClick={() => setCreateLinkOpen(false)}
                            >
                                <X className="size-4" aria-hidden="true" />
                            </Button>
                        </div>
                        <div className="space-y-2">
                            <p className="text-xs font-medium text-muted-foreground">
                                {t('Resource type', 'نوع منبع')}
                            </p>
                            <ChoiceCardGroup label={t('Resource type', 'نوع منبع')} columns={2}>
                                <ChoiceCard
                                    selected={targetKind === 'file'}
                                    onSelect={() => {
                                        setTargetKind('file');
                                        setTargetId('');
                                    }}
                                    title={t('File', 'فایل')}
                                    description={t(
                                        'Share a single file with optional controls',
                                        'اشتراک‌گذاری یک فایل با تنظیمات دلخواه',
                                    )}
                                    icon={FileText}
                                    tone="sky"
                                />
                                <ChoiceCard
                                    selected={targetKind === 'directory'}
                                    onSelect={() => {
                                        setTargetKind('directory');
                                        setTargetId('');
                                    }}
                                    title={t('Folder', 'پوشه')}
                                    description={t(
                                        'Share an entire folder and its contents',
                                        'اشتراک‌گذاری یک پوشه به همراه محتوای آن',
                                    )}
                                    icon={FolderIcon}
                                    tone="amber"
                                />
                            </ChoiceCardGroup>
                        </div>
                        <div className="space-y-2">
                            <p className="text-xs font-medium text-muted-foreground">{t('Audience', 'مخاطب')}</p>
                            <ChoiceCardGroup label={t('Audience', 'مخاطب')} columns={3}>
                                <ChoiceCard
                                    selected={audience === 'public'}
                                    onSelect={() => setAudience('public')}
                                    title={t('Anyone with link', 'عمومی با لینک')}
                                    description={t(
                                        'Open for anyone who receives this link',
                                        'قابل دسترس برای هر کسی که لینک را دارد',
                                    )}
                                    icon={Globe}
                                    tone="sky"
                                />
                                <ChoiceCard
                                    selected={audience === 'private'}
                                    onSelect={() => setAudience('private')}
                                    title={t('Signed-in users', 'کاربران واردشده')}
                                    description={t(
                                        'Requires an active RoxiFile account',
                                        'نیازمند ورود به حساب RoxiFile',
                                    )}
                                    icon={ShieldCheck}
                                    tone="emerald"
                                />
                                <ChoiceCard
                                    selected={audience === 'recipient'}
                                    onSelect={() => setAudience('recipient')}
                                    title={t('Specific recipient', 'گیرنده مشخص')}
                                    description={t(
                                        'Restricted to one verified user ID',
                                        'محدود به شناسه یک کاربر مشخص',
                                    )}
                                    icon={UserCheck}
                                    tone="violet"
                                />
                            </ChoiceCardGroup>
                        </div>
                        <div className="grid gap-3 sm:grid-cols-2">
                            <div className="block space-y-1">
                                <span>
                                    {targetKind === 'file'
                                        ? t('Select file', 'انتخاب فایل')
                                        : t('Select folder', 'انتخاب پوشه')}
                                </span>
                                <AppSelect
                                    aria-label={
                                        targetKind === 'file'
                                            ? t('Select file', 'انتخاب فایل')
                                            : t('Select folder', 'انتخاب پوشه')
                                    }
                                    value={targetId}
                                    onValueChange={setTargetId}
                                    options={[
                                        {
                                            value: '',
                                            label: t('Choose or enter ID below…', 'انتخاب یا ورود شناسه در پایین…'),
                                        },
                                        ...(targetKind === 'file'
                                            ? files.map((f) => ({ value: f.id, label: `${f.name} (#${f.id})` }))
                                            : directories.map((d) => ({
                                                  value: d.id,
                                                  label: `${d.name} (#${d.id})`,
                                              }))),
                                    ]}
                                />
                            </div>
                            <AccountField
                                id="share-target-id"
                                label={t('Target ID', 'شناسه منبع')}
                                dir="ltr"
                                inputMode="numeric"
                                value={targetId}
                                onChange={(e) => setTargetId(e.target.value)}
                                required
                            />
                            {audience === 'recipient' && (
                                <AccountField
                                    id="share-recipient-id"
                                    label={t('Recipient user ID', 'شناسه کاربر گیرنده')}
                                    dir="ltr"
                                    inputMode="numeric"
                                    value={recipientUserId}
                                    onChange={(e) => setRecipientUserId(e.target.value)}
                                    required
                                />
                            )}
                            <div className="block space-y-1">
                                <span>{t('Expiration', 'انقضا')}</span>
                                <AppSelect
                                    aria-label={t('Expiration', 'انقضا')}
                                    value={linkExpirySecs}
                                    onValueChange={setLinkExpirySecs}
                                    options={[
                                        { value: '', label: t('No expiration', 'بدون انقضا') },
                                        { value: '3600', label: t('1 hour', '۱ ساعت') },
                                        { value: '86400', label: t('24 hours', '۲۴ ساعت') },
                                        { value: '604800', label: t('7 days', '۷ روز') },
                                        { value: '2592000', label: t('30 days', '۳۰ روز') },
                                    ]}
                                />
                            </div>
                            <AccountField
                                id="share-max-downloads"
                                label={t('Download limit (optional)', 'سقف دانلود (اختیاری)')}
                                dir="ltr"
                                inputMode="numeric"
                                value={linkMaxDownloads}
                                onChange={(e) => setLinkMaxDownloads(e.target.value)}
                            />
                            <AccountField
                                id="share-password"
                                label={t('Password (4–72 chars, optional)', 'رمز عبور (۴ تا ۷۲ کاراکتر، اختیاری)')}
                                type="password"
                                autoComplete="new-password"
                                maxLength={72}
                                value={linkPassword}
                                onChange={(e) => setLinkPassword(e.target.value)}
                            />
                        </div>
                        <label className="flex items-center gap-2 text-sm">
                            <input
                                type="checkbox"
                                checked={allowDownload}
                                onChange={(e) => setAllowDownload(e.target.checked)}
                            />
                            {t(
                                'Allow download and saving to personal library',
                                'اجازه دانلود و ذخیره در کتابخانه شخصی',
                            )}
                        </label>
                        <div className="flex flex-wrap gap-2">
                            <Button type="submit" size="sm" disabled={busy || !targetId.trim()}>
                                {t('Create share link', 'ایجاد لینک اشتراک')}
                            </Button>
                            <Button type="button" size="sm" variant="outline" onClick={() => setCreateLinkOpen(false)}>
                                {t('Cancel', 'انصراف')}
                            </Button>
                        </div>
                    </form>
                )}

                {createRequestOpen && view === 'requests' && (
                    <form
                        className="space-y-3 rounded-xl border border-border/75 bg-card p-4 text-sm shadow-xs"
                        onSubmit={(e) => void handleCreateRequest(e)}
                    >
                        <div className="flex items-center justify-between gap-2">
                            <div className="flex items-center gap-2.5">
                                <IconBadge icon={Upload} tone="violet" size="sm" />
                                <h2 className="font-semibold">{t('Create file request', 'ایجاد درخواست فایل')}</h2>
                            </div>
                            <Button
                                type="button"
                                size="icon"
                                variant="ghost"
                                aria-label={t('Close create request form', 'بستن فرم درخواست')}
                                onClick={() => setCreateRequestOpen(false)}
                            >
                                <X className="size-4" aria-hidden="true" />
                            </Button>
                        </div>
                        <div className="grid gap-3 sm:grid-cols-2">
                            <AccountField
                                id="request-name"
                                label={t('Request name', 'نام درخواست')}
                                value={requestName}
                                maxLength={120}
                                onChange={(e) => setRequestName(e.target.value)}
                                required
                            />
                            <div className="space-y-1.5">
                                <span className="block text-sm font-medium">
                                    {t('Destination folder', 'پوشه مقصد')}
                                </span>
                                <div className="flex flex-wrap items-center gap-2">
                                    <Badge variant="outline">
                                        {requestDir.id
                                            ? requestDir.name || `#${requestDir.id}`
                                            : t('My files (root)', 'فایل‌های من (ریشه)')}
                                    </Badge>
                                    <Button
                                        type="button"
                                        size="sm"
                                        variant="outline"
                                        onClick={() => setRequestPickingDir((v) => !v)}
                                    >
                                        <FolderInput className="size-3.5" aria-hidden="true" />
                                        {t('Choose folder', 'انتخاب پوشه')}
                                    </Button>
                                </div>
                            </div>
                            <div className="block space-y-1">
                                <span>{t('Expiration', 'انقضا')}</span>
                                <AppSelect
                                    aria-label={t('Expiration', 'انقضا')}
                                    value={requestExpirySecs}
                                    onValueChange={setRequestExpirySecs}
                                    options={[
                                        { value: '', label: t('No expiration', 'بدون انقضا') },
                                        { value: '3600', label: t('1 hour', '۱ ساعت') },
                                        { value: '86400', label: t('24 hours', '۲۴ ساعت') },
                                        { value: '604800', label: t('7 days', '۷ روز') },
                                    ]}
                                />
                            </div>
                            <AccountField
                                id="request-max-submissions"
                                label={t('Submission limit (optional)', 'سقف ارسال (اختیاری)')}
                                dir="ltr"
                                inputMode="numeric"
                                value={requestMaxSubmissions}
                                onChange={(e) => setRequestMaxSubmissions(e.target.value)}
                            />
                            <AccountField
                                id="request-max-mb"
                                label={t('Upload quota in MiB (optional)', 'سقف حجم به MiB (اختیاری)')}
                                dir="ltr"
                                inputMode="numeric"
                                value={requestMaxMb}
                                onChange={(e) => setRequestMaxMb(e.target.value)}
                            />
                            <AccountField
                                id="request-password"
                                label={t('Password (4–72 chars, optional)', 'رمز عبور (۴ تا ۷۲ کاراکتر، اختیاری)')}
                                type="password"
                                autoComplete="new-password"
                                maxLength={72}
                                value={requestPassword}
                                onChange={(e) => setRequestPassword(e.target.value)}
                            />
                        </div>
                        {requestPickingDir && (
                            <div className="rounded-md border p-3">
                                <DestinationPicker
                                    initial={null}
                                    initialCrumbs={[]}
                                    forbidden={EMPTY_FORBIDDEN}
                                    locale={locale}
                                    busy={busy}
                                    onChoose={(id, label) => {
                                        setRequestDir({ id, name: label });
                                        setRequestPickingDir(false);
                                    }}
                                    onCancel={() => setRequestPickingDir(false)}
                                />
                            </div>
                        )}
                        <div className="flex flex-wrap gap-2">
                            <Button type="submit" size="sm" disabled={busy || !requestName.trim()}>
                                {t('Create file request', 'ایجاد درخواست فایل')}
                            </Button>
                            <Button
                                type="button"
                                size="sm"
                                variant="outline"
                                onClick={() => setCreateRequestOpen(false)}
                            >
                                {t('Cancel', 'انصراف')}
                            </Button>
                        </div>
                    </form>
                )}

                {savingIncoming && (
                    <form
                        className="space-y-3 rounded-lg border bg-card p-3 text-sm"
                        onSubmit={(e) => void handleSaveIncoming(e)}
                    >
                        <h2 className="font-semibold">
                            {t('Save shared file to personal library', 'ذخیره فایل اشتراکی در کتابخانه شخصی')}
                        </h2>
                        <div className="grid gap-3 sm:grid-cols-2">
                            <AccountField
                                id="save-copied-name"
                                label={t('File name in your library', 'نام فایل در کتابخانه شما')}
                                value={saveName}
                                maxLength={255}
                                onChange={(e) => setSaveName(e.target.value)}
                                required
                            />
                            <div className="space-y-1.5">
                                <span className="block text-sm font-medium">
                                    {t('Destination folder', 'پوشه مقصد')}
                                </span>
                                <div className="flex flex-wrap items-center gap-2">
                                    <Badge variant="outline">
                                        {saveDir.id
                                            ? saveDir.name || `#${saveDir.id}`
                                            : t('My files (root)', 'فایل‌های من (ریشه)')}
                                    </Badge>
                                    <Button
                                        type="button"
                                        size="sm"
                                        variant="outline"
                                        onClick={() => setSavePickingDir((v) => !v)}
                                    >
                                        <FolderInput className="size-3.5" aria-hidden="true" />
                                        {t('Choose folder', 'انتخاب پوشه')}
                                    </Button>
                                </div>
                            </div>
                        </div>
                        {savePickingDir && (
                            <div className="rounded-md border p-3">
                                <DestinationPicker
                                    initial={null}
                                    initialCrumbs={[]}
                                    forbidden={EMPTY_FORBIDDEN}
                                    locale={locale}
                                    busy={busy}
                                    onChoose={(id, label) => {
                                        setSaveDir({ id, name: label });
                                        setSavePickingDir(false);
                                    }}
                                    onCancel={() => setSavePickingDir(false)}
                                />
                            </div>
                        )}
                        <div className="flex flex-wrap gap-2">
                            <Button type="submit" size="sm" disabled={busy || !saveName.trim()}>
                                {t('Confirm save', 'تأیید ذخیره')}
                            </Button>
                            <Button type="button" size="sm" variant="outline" onClick={() => setSavingIncoming(null)}>
                                {t('Cancel', 'انصراف')}
                            </Button>
                        </div>
                    </form>
                )}

                {view === 'encrypted' ? (
                    <EncryptedGrantsPanel ownerId={ownerId} files={files} />
                ) : view === 'creator' ? (
                    <CreatorOffersPanel
                        shareLinks={links.map((l) => ({
                            id: l.id,
                            target_kind: l.target_kind,
                            target_id: l.target_id,
                        }))}
                    />
                ) : (
                    <>
                        <Input
                            type="search"
                            aria-label={t('Filter shares and requests', 'فیلتر اشتراک‌ها و درخواست‌ها')}
                            placeholder={t('Filter by name or ID…', 'فیلتر بر اساس نام یا شناسه…')}
                            value={query}
                            onChange={(e) => setQuery(e.target.value)}
                        />

                        <section aria-label={t('Sharing records', 'فهرست اشتراک‌ها')} className="space-y-2">
                            {loading && links.length === 0 && incoming.length === 0 && requests.length === 0 ? (
                                <p role="status" className="text-sm text-muted-foreground">
                                    {t('Loading sharing records…', 'در حال بارگذاری اشتراک‌ها…')}
                                </p>
                            ) : view === 'outgoing' ? (
                                filteredLinks.length === 0 ? (
                                    <div className="rounded-xl border border-border/75 bg-card p-6 text-center text-sm text-muted-foreground shadow-xs">
                                        <IconBadge icon={Link2} tone="sky" size="lg" className="mx-auto mb-2.5" />
                                        <p>{t('No outgoing share links yet.', 'هنوز لینک اشتراکی ایجاد نکرده‌اید.')}</p>
                                    </div>
                                ) : (
                                    <div className="divide-y rounded-xl border border-border/75 bg-card shadow-xs">
                                        {filteredLinks.map((link) => {
                                            const st = linkStatus(link);
                                            const exp = formatUnix(link.expires_at_unix, locale);
                                            return (
                                                <article key={link.id} className="workspace-heading p-3.5">
                                                    <div className="flex min-w-0 flex-1 items-start gap-3">
                                                        <IconBadge
                                                            icon={link.target_kind === 'directory' ? FolderIcon : Link2}
                                                            tone={link.target_kind === 'directory' ? 'amber' : 'sky'}
                                                            size="sm"
                                                        />
                                                        <div className="min-w-0 space-y-1">
                                                            <h2 className="break-all text-sm font-medium">
                                                                {resolveTargetLabel(link.target_kind, link.target_id)}
                                                            </h2>
                                                            <p className="text-xs text-muted-foreground">
                                                                {audienceLabel(link.audience)}
                                                                {link.recipient_user_id
                                                                    ? ` (#${link.recipient_user_id})`
                                                                    : ''}
                                                                {exp ? ` · ${exp}` : ''}
                                                            </p>
                                                            <p className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
                                                                {link.has_password && (
                                                                    <span className="inline-flex items-center gap-1">
                                                                        <LockKeyhole
                                                                            className="size-3"
                                                                            aria-hidden="true"
                                                                        />
                                                                        {t('Password protected', 'رمزدار')}
                                                                    </span>
                                                                )}
                                                                <span dir="ltr" className="tabular-nums">
                                                                    {link.download_count} / {link.max_downloads ?? '∞'}
                                                                </span>
                                                                <span>{t('downloads', 'دانلود')}</span>
                                                            </p>
                                                        </div>
                                                    </div>
                                                    <div className="flex flex-wrap items-center gap-2">
                                                        <Badge variant={st.variant}>{st.text}</Badge>
                                                        {!link.revoked_at_unix && (
                                                            <Button
                                                                type="button"
                                                                size="sm"
                                                                variant="outline"
                                                                disabled={busy}
                                                                onClick={() =>
                                                                    setConfirmRevoke({
                                                                        kind: 'link',
                                                                        id: link.id,
                                                                        label: resolveTargetLabel(
                                                                            link.target_kind,
                                                                            link.target_id,
                                                                        ),
                                                                    })
                                                                }
                                                            >
                                                                {t('Revoke', 'لغو دسترسی')}
                                                            </Button>
                                                        )}
                                                    </div>
                                                </article>
                                            );
                                        })}
                                    </div>
                                )
                            ) : view === 'incoming' ? (
                                filteredIncoming.length === 0 ? (
                                    <div className="rounded-xl border border-border/75 bg-card p-6 text-center text-sm text-muted-foreground shadow-xs">
                                        <IconBadge icon={Users} tone="emerald" size="lg" className="mx-auto mb-2.5" />
                                        <p>
                                            {t(
                                                'No files shared with your account.',
                                                'هنوز فایلی با حساب شما به اشتراک گذاشته نشده است.',
                                            )}
                                        </p>
                                    </div>
                                ) : (
                                    <div className="divide-y rounded-xl border border-border/75 bg-card shadow-xs">
                                        {filteredIncoming.map((item) => {
                                            const exp = formatUnix(item.expires_at_unix, locale);
                                            return (
                                                <article key={item.id} className="workspace-heading p-3.5">
                                                    <div className="flex min-w-0 flex-1 items-start gap-3">
                                                        <IconBadge
                                                            icon={
                                                                item.target_kind === 'directory' ? FolderIcon : FileText
                                                            }
                                                            tone={
                                                                item.target_kind === 'directory' ? 'amber' : 'emerald'
                                                            }
                                                            size="sm"
                                                        />
                                                        <div className="min-w-0 flex-1 space-y-1">
                                                            <h2 className="break-all text-sm font-medium">
                                                                {resolveTargetLabel(item.target_kind, item.target_id)}
                                                            </h2>
                                                            <p className="text-xs text-muted-foreground">
                                                                {t(`Owner #${item.owner_id}`, `مالک #${item.owner_id}`)}
                                                                {exp ? ` · ${exp}` : ''}
                                                            </p>
                                                        </div>
                                                    </div>
                                                    <div className="flex flex-wrap items-center gap-2">
                                                        <Badge variant="outline">
                                                            {item.allow_download
                                                                ? t('Download allowed', 'دانلود مجاز')
                                                                : t('View only', 'فقط مشاهده')}
                                                        </Badge>
                                                        {item.target_kind === 'file' && item.allow_download && (
                                                            <Button
                                                                type="button"
                                                                size="sm"
                                                                variant="outline"
                                                                disabled={busy}
                                                                onClick={() => {
                                                                    setSavingIncoming(item);
                                                                    setSaveName(`shared-${item.target_id}`);
                                                                    setSaveDir({ id: null, name: '' });
                                                                    setSavePickingDir(false);
                                                                }}
                                                            >
                                                                {t('Save to library', 'ذخیره در کتابخانه')}
                                                            </Button>
                                                        )}
                                                    </div>
                                                </article>
                                            );
                                        })}
                                    </div>
                                )
                            ) : filteredRequests.length === 0 ? (
                                <div className="rounded-xl border border-border/75 bg-card p-6 text-center text-sm text-muted-foreground shadow-xs">
                                    <IconBadge icon={Upload} tone="violet" size="lg" className="mx-auto mb-2.5" />
                                    <p>{t('No file requests yet.', 'هنوز درخواست فایلی ایجاد نکرده‌اید.')}</p>
                                </div>
                            ) : (
                                <div className="divide-y rounded-xl border border-border/75 bg-card shadow-xs">
                                    {filteredRequests.map((req) => {
                                        const st = requestStatus(req);
                                        const exp = formatUnix(req.expires_at_unix, locale);
                                        const subs = submissionsByRequest[req.id] ?? [];
                                        return (
                                            <article key={req.id} className="space-y-2 p-3.5">
                                                <div className="workspace-heading">
                                                    <div className="flex min-w-0 flex-1 items-start gap-3">
                                                        <IconBadge icon={Upload} tone="violet" size="sm" />
                                                        <div className="min-w-0 space-y-1">
                                                            <h2 className="break-all text-sm font-medium">
                                                                {req.name}
                                                            </h2>
                                                            <p className="text-xs text-muted-foreground">
                                                                {req.directory_id
                                                                    ? `${t('Folder', 'پوشه')} #${req.directory_id}`
                                                                    : t('My files (root)', 'فایل‌های من (ریشه)')}
                                                                {exp ? ` · ${exp}` : ''}
                                                            </p>
                                                            <p className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
                                                                <span dir="ltr" className="tabular-nums">
                                                                    {req.submission_count} /{' '}
                                                                    {req.max_submissions ?? '∞'}
                                                                </span>
                                                                <span>{t('submissions', 'ارسال')}</span>
                                                                <span>·</span>
                                                                <span dir="ltr" className="tabular-nums">
                                                                    {formatBytesString(req.used_bytes)}
                                                                    {req.max_total_bytes
                                                                        ? ` / ${formatBytesString(req.max_total_bytes)}`
                                                                        : ''}
                                                                </span>
                                                                {req.has_password && (
                                                                    <span>· {t('Password protected', 'رمزدار')}</span>
                                                                )}
                                                            </p>
                                                        </div>
                                                    </div>
                                                    <div className="flex flex-wrap items-center gap-2">
                                                        <Badge variant={st.variant}>{st.text}</Badge>
                                                        <Button
                                                            type="button"
                                                            size="sm"
                                                            variant="outline"
                                                            disabled={busy}
                                                            onClick={() => void toggleSubmissions(req.id)}
                                                        >
                                                            {openSubmissionsId === req.id
                                                                ? t('Hide submissions', 'بستن ارسال‌ها')
                                                                : t('Submissions', 'ارسال‌ها')}
                                                        </Button>
                                                        {!req.revoked_at_unix && (
                                                            <Button
                                                                type="button"
                                                                size="sm"
                                                                variant="outline"
                                                                disabled={busy}
                                                                onClick={() =>
                                                                    setConfirmRevoke({
                                                                        kind: 'request',
                                                                        id: req.id,
                                                                        label: req.name,
                                                                    })
                                                                }
                                                            >
                                                                {t('Revoke', 'لغو دسترسی')}
                                                            </Button>
                                                        )}
                                                    </div>
                                                </div>
                                                {openSubmissionsId === req.id && (
                                                    <div className="rounded-md border bg-muted/30 p-2.5 text-xs">
                                                        {subs.length === 0 ? (
                                                            <p className="text-muted-foreground">
                                                                {t('No submissions yet.', 'هنوز فایلی ارسال نشده است.')}
                                                            </p>
                                                        ) : (
                                                            <ul className="divide-y">
                                                                {subs.map((sub) => (
                                                                    <li
                                                                        key={sub.id}
                                                                        className="flex flex-wrap items-center justify-between gap-2 py-1.5"
                                                                    >
                                                                        <span className="font-medium break-all">
                                                                            {sub.filename}
                                                                        </span>
                                                                        <span
                                                                            dir="ltr"
                                                                            className="font-mono text-muted-foreground"
                                                                        >
                                                                            {formatBytesString(sub.size_bytes)} ·{' '}
                                                                            {sub.sha256.slice(0, 12)}…
                                                                        </span>
                                                                    </li>
                                                                ))}
                                                            </ul>
                                                        )}
                                                    </div>
                                                )}
                                            </article>
                                        );
                                    })}
                                </div>
                            )}
                        </section>
                    </>
                )}
            </div>
        </main>
    );
}
