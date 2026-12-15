import { useCallback, useEffect, useState } from 'react';
import { FolderDown, MessageSquare, Radio, RefreshCw, Search } from 'lucide-react';
import { useAccountText } from '@/components/account/AccountFields';
import type { TelegramConnectionItem } from '@/components/account/TelegramConnectionsSection';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { errorLabel, json, mutate } from '@/lib/catalog-ui';
import { storageSize } from '@/lib/storage-usage';
import { useLocale } from '@/lib/ui-preferences';

type MediaChatItem = {
    id: string;
    session_id: string | null;
    peer_kind: string;
    external_chat_id: string;
    title: string;
    username: string | null;
    last_synced_message_id: number;
    synced_track_count: number;
    last_synced_at_unix: string | null;
};

type DiscoveredDialogItem = {
    peer_kind: string;
    external_chat_id: string;
    title: string;
    username: string | null;
    unread_count: number;
};

type DiscoveredDialogPage = {
    data: DiscoveredDialogItem[];
    total: number;
    offset: number;
    limit: number;
    has_more: boolean;
};

type IndexedDocumentItem = {
    id: string;
    session_id: string;
    peer_kind: string;
    external_chat_id: string;
    chat_title: string;
    message_id: number;
    filename: string;
    mime_type: string;
    size_bytes: number;
    media_kind: string;
    title: string;
    artist: string;
    duration_seconds: number;
    imported_file_id: string | null;
};

type SyncLiveResult = {
    chat: MediaChatItem;
    inserted: number;
    duplicates_skipped: number;
    skipped_before_cursor: number;
};

function mapChatKindForMedia(kind: string): 'chat' | 'channel' | 'saved_messages' {
    if (kind === 'channel') return 'channel';
    if (kind === 'saved_messages') return 'saved_messages';
    return 'chat';
}

export function TelegramSyncPanel({ onSynced }: { onSynced: () => Promise<void> | void }) {
    const t = useAccountText();
    const locale = useLocale();

    const [connections, setConnections] = useState<TelegramConnectionItem[]>([]);
    const [selectedConnectionId, setSelectedConnectionId] = useState('');
    const [chats, setChats] = useState<MediaChatItem[]>([]);
    const [dialogs, setDialogs] = useState<DiscoveredDialogItem[]>([]);
    const [searchQuery, setSearchQuery] = useState('');
    const [kindFilter, setKindFilter] = useState<'' | 'channel' | 'chat'>('');
    const [dialogsHasMore, setDialogsHasMore] = useState(false);
    const [dialogsOffset, setDialogsOffset] = useState(0);
    const [documents, setDocuments] = useState<IndexedDocumentItem[]>([]);
    const [busy, setBusy] = useState(false);
    const [notice, setNotice] = useState<string | null>(null);
    const [error, setError] = useState<string | null>(null);

    const loadOverview = useCallback(async () => {
        const emptyConnections: { data?: TelegramConnectionItem[]; connections?: TelegramConnectionItem[] } = {
            data: [],
        };
        const [connRes, chatsRes, docsRes] = await Promise.all([
            json<{ data?: TelegramConnectionItem[]; connections?: TelegramConnectionItem[] }>(
                '/account/telegram-connections',
            ).catch(() => emptyConnections),
            json<{ data: MediaChatItem[] }>('/media/chats').catch(() => ({ data: [] as MediaChatItem[] })),
            json<{ data: IndexedDocumentItem[] }>('/telegram/documents?limit=25').catch(() => ({
                data: [] as IndexedDocumentItem[],
            })),
        ]);
        const list: TelegramConnectionItem[] = connRes.data ?? connRes.connections ?? [];
        setConnections(list);
        const preferred =
            list.find((c) => c.state === 'authorized' && c.is_default) ??
            list.find((c) => c.state === 'authorized') ??
            list[0];
        if (preferred && !selectedConnectionId) {
            setSelectedConnectionId(preferred.id);
        }
        setChats(chatsRes.data);
        setDocuments(docsRes.data);
    }, [selectedConnectionId]);

    useEffect(() => {
        void loadOverview();
    }, [loadOverview]);

    async function handleDiscoverDialogs(append = false) {
        if (!selectedConnectionId) return;
        setBusy(true);
        setError(null);
        setNotice(null);
        try {
            const nextOffset = append ? dialogsOffset : 0;
            const params = new URLSearchParams({
                limit: '50',
                offset: String(nextOffset),
            });
            const trimmedQuery = searchQuery.trim();
            if (trimmedQuery) {
                params.set('q', trimmedQuery);
            }
            if (kindFilter) {
                params.set('kind', kindFilter);
            }
            const res = await json<DiscoveredDialogPage>(
                `/account/telegram-connections/${selectedConnectionId}/dialogs?${params.toString()}`,
            );
            setDialogs((prev) => {
                if (!append) {
                    return res.data;
                }
                const seen = new Set(prev.map((item) => item.external_chat_id));
                return [...prev, ...res.data.filter((item) => !seen.has(item.external_chat_id))];
            });
            setDialogsHasMore(Boolean(res.has_more));
            setDialogsOffset(res.offset + res.data.length);
            if (res.data.length === 0 && !append) {
                setNotice(
                    trimmedQuery
                        ? t(
                              `No Telegram dialogs matched "${trimmedQuery}".`,
                              `هیچ گفت‌وگو یا کانالی با «${trimmedQuery}» پیدا نشد.`,
                          )
                        : t('No Telegram dialogs found.', 'هیچ گفت‌وگویی پیدا نشد.'),
                );
            } else {
                setNotice(
                    t(`Loaded ${res.data.length} Telegram dialogs.`, `${res.data.length} گفت‌وگوی تلگرام بارگذاری شد.`),
                );
            }
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function handleAttachDialog(dialog: DiscoveredDialogItem) {
        setBusy(true);
        setError(null);
        setNotice(null);
        try {
            await mutate<MediaChatItem>('/media/chats', 'POST', {
                session_id: selectedConnectionId ? Number(selectedConnectionId) : undefined,
                peer_kind: mapChatKindForMedia(dialog.peer_kind),
                external_chat_id: dialog.external_chat_id,
                title: dialog.title,
                username: dialog.username ?? undefined,
            });
            await loadOverview();
            setNotice(t(`Saved "${dialog.title}" as a sync source.`, `«${dialog.title}» به فهرست همگام‌سازی اضافه شد.`));
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function handleSyncLive(chat: MediaChatItem) {
        setBusy(true);
        setError(null);
        setNotice(null);
        try {
            const res = await mutate<SyncLiveResult>(`/media/chats/${chat.id}/sync-live`, 'POST', {
                session_id: chat.session_id
                    ? Number(chat.session_id)
                    : selectedConnectionId
                      ? Number(selectedConnectionId)
                      : undefined,
                limit: 50,
            });
            await loadOverview();
            await onSynced();
            setNotice(
                t(
                    `Synced "${chat.title}": ${res.inserted} new tracks (${res.duplicates_skipped} duplicates skipped).`,
                    `همگام‌سازی «${chat.title}»: ${res.inserted} قطعه جدید (${res.duplicates_skipped} تکراری رد شد).`,
                ),
            );
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function handleImportToFiles(doc: IndexedDocumentItem) {
        setBusy(true);
        setError(null);
        setNotice(null);
        try {
            const res = await mutate<{ file_id: string; already_imported: boolean; track_id: string | null }>(
                `/telegram/documents/${doc.id}/import`,
                'POST',
                { register_music_track: doc.media_kind === 'audio' },
            );
            await loadOverview();
            await onSynced();
            setNotice(
                t(
                    res.already_imported
                        ? `"${doc.filename}" is already in Files (#${res.file_id}).`
                        : `Imported "${doc.filename}" to Files (#${res.file_id}) without re-uploading.`,
                    res.already_imported
                        ? `«${doc.filename}» از قبل در فایل‌ها ثبت شده (#${res.file_id}).`
                        : `«${doc.filename}» بدون آپلود مجدد در فایل‌ها ثبت شد (#${res.file_id}).`,
                ),
            );
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    const authorizedConnections = connections.filter((c) => c.state === 'authorized');

    return (
        <section
            aria-label={t('Telegram chat discovery and live sync', 'کشف چت و همگام‌سازی زنده تلگرام')}
            className="space-y-3 rounded-lg border bg-card p-4"
        >
            <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="min-w-0">
                    <h2 className="text-sm font-medium">
                        {t('Telegram Channels & Live Sync', 'کانال‌ها و همگام‌سازی زنده تلگرام')}
                    </h2>
                    <p className="text-xs text-muted-foreground">
                        {t(
                            'Browse authorized Telegram dialogs, sync audio incrementally, or import chat documents into Files without re-upload.',
                            'گفت‌وگوهای مجاز تلگرام را مرور کنید، فایل‌های صوتی را همگام‌سازی کنید یا اسناد را بدون آپلود مجدد به فایل‌ها بیاورید.',
                        )}
                    </p>
                </div>
                <div className="flex flex-wrap items-center gap-2">
                    <select
                        aria-label={t('Telegram connection', 'اتصال تلگرام')}
                        className="h-8 max-w-full rounded-md border bg-background px-2 text-xs"
                        value={selectedConnectionId}
                        disabled={busy || authorizedConnections.length === 0}
                        onChange={(e) => {
                            setSelectedConnectionId(e.target.value);
                            setDialogs([]);
                            setDialogsHasMore(false);
                            setDialogsOffset(0);
                        }}
                    >
                        {authorizedConnections.length === 0 ? (
                            <option value="">{t('No authorized connection', 'اتصال تاییدشده‌ای نیست')}</option>
                        ) : (
                            authorizedConnections.map((conn) => (
                                <option key={conn.id} value={conn.id}>
                                    {conn.label || `${conn.kind} #${conn.id}`}
                                </option>
                            ))
                        )}
                    </select>
                    <Button
                        type="button"
                        size="sm"
                        variant="outline"
                        disabled={busy || !selectedConnectionId}
                        onClick={() => void handleDiscoverDialogs(false)}
                    >
                        <Radio className="size-3.5" aria-hidden="true" />
                        {t('Discover dialogs', 'یافتن گفت‌وگوها')}
                    </Button>
                </div>
            </div>

            <form
                className="flex flex-wrap items-center gap-2"
                onSubmit={(e) => {
                    e.preventDefault();
                    void handleDiscoverDialogs(false);
                }}
            >
                <div className="relative min-w-[200px] flex-1">
                    <Search
                        className="pointer-events-none absolute top-1/2 start-2.5 size-3.5 -translate-y-1/2 text-muted-foreground"
                        aria-hidden="true"
                    />
                    <Input
                        type="search"
                        value={searchQuery}
                        disabled={busy || !selectedConnectionId}
                        onChange={(e) => setSearchQuery(e.target.value)}
                        placeholder={t('Search channels, groups, or @username…', 'جست‌وجوی کانال، گروه یا @یوزرنیم…')}
                        aria-label={t('Search Telegram dialogs', 'جست‌وجوی گفت‌وگوهای تلگرام')}
                        className="h-8 ps-8 text-xs"
                    />
                </div>
                <select
                    aria-label={t('Dialog type filter', 'فیلتر نوع گفت‌وگو')}
                    className="h-8 rounded-md border bg-background px-2 text-xs"
                    value={kindFilter}
                    disabled={busy || !selectedConnectionId}
                    onChange={(e) => setKindFilter(e.target.value as '' | 'channel' | 'chat')}
                >
                    <option value="">{t('All types', 'همه نوع‌ها')}</option>
                    <option value="channel">{t('Channels', 'کانال‌ها')}</option>
                    <option value="chat">{t('Groups', 'گروه‌ها')}</option>
                </select>
                <Button type="submit" size="sm" variant="secondary" disabled={busy || !selectedConnectionId}>
                    <Search className="size-3.5" aria-hidden="true" />
                    {t('Search / Load', 'جست‌وجو / بارگذاری')}
                </Button>
            </form>

            {notice && (
                <p role="status" className="rounded border bg-muted/40 px-2.5 py-1.5 text-xs">
                    {notice}
                </p>
            )}
            {error && (
                <p
                    role="alert"
                    className="rounded border border-destructive/40 bg-destructive/10 px-2.5 py-1.5 text-xs text-danger-text"
                >
                    {error}
                </p>
            )}

            {dialogs.length > 0 && (
                <div className="space-y-1.5">
                    <h3 className="text-xs font-medium text-muted-foreground">
                        {t('Discovered Telegram dialogs', 'گفت‌وگوهای پیدا شده')}
                    </h3>
                    <div className="grid gap-1.5 sm:grid-cols-2">
                        {dialogs.map((dialog) => (
                            <div
                                key={`${dialog.peer_kind}:${dialog.external_chat_id}`}
                                className="flex items-center justify-between gap-2 rounded border px-2.5 py-1.5 text-xs"
                            >
                                <div className="min-w-0">
                                    <div className="truncate font-medium">{dialog.title}</div>
                                    <div className="truncate text-muted-foreground">
                                        {dialog.peer_kind}
                                        {dialog.username ? ` · @${dialog.username}` : ''}
                                    </div>
                                </div>
                                <Button
                                    type="button"
                                    size="sm"
                                    variant="secondary"
                                    disabled={busy}
                                    onClick={() => void handleAttachDialog(dialog)}
                                >
                                    {t('Add source', 'افزودن')}
                                </Button>
                            </div>
                        ))}
                    </div>
                    {dialogsHasMore && (
                        <div className="flex justify-center pt-1">
                            <Button
                                type="button"
                                size="sm"
                                variant="outline"
                                disabled={busy || !selectedConnectionId}
                                onClick={() => void handleDiscoverDialogs(true)}
                            >
                                {t('Load more', 'بارگذاری بیشتر')}
                            </Button>
                        </div>
                    )}
                </div>
            )}

            {chats.length > 0 && (
                <div className="space-y-1.5">
                    <h3 className="text-xs font-medium text-muted-foreground">
                        {t('Saved media sources', 'منابع ذخیره شده')}
                    </h3>
                    <div className="divide-y rounded border">
                        {chats.map((chat) => (
                            <div
                                key={chat.id}
                                className="flex flex-wrap items-center justify-between gap-2 px-3 py-2 text-xs"
                            >
                                <div className="min-w-0 space-y-0.5">
                                    <div className="flex items-center gap-1.5 font-medium">
                                        <MessageSquare className="size-3.5 text-muted-foreground" aria-hidden="true" />
                                        <span className="truncate">{chat.title}</span>
                                        <Badge variant="outline">{chat.peer_kind}</Badge>
                                    </div>
                                    <div className="text-muted-foreground">
                                        {t(
                                            `${chat.synced_track_count} tracks · cursor #${chat.last_synced_message_id}`,
                                            `${chat.synced_track_count} قطعه · نشانگر #${chat.last_synced_message_id}`,
                                        )}
                                    </div>
                                </div>
                                <Button
                                    type="button"
                                    size="sm"
                                    variant="outline"
                                    disabled={busy || authorizedConnections.length === 0}
                                    onClick={() => void handleSyncLive(chat)}
                                >
                                    <RefreshCw className="size-3.5" aria-hidden="true" />
                                    {t('Sync live', 'همگام‌سازی زنده')}
                                </Button>
                            </div>
                        ))}
                    </div>
                    {dialogsHasMore && (
                        <div className="flex justify-center pt-1">
                            <Button
                                type="button"
                                size="sm"
                                variant="outline"
                                disabled={busy || !selectedConnectionId}
                                onClick={() => void handleDiscoverDialogs(true)}
                            >
                                {t('Load more', 'بارگذاری بیشتر')}
                            </Button>
                        </div>
                    )}
                </div>
            )}

            {documents.length > 0 && (
                <div className="space-y-1.5">
                    <h3 className="text-xs font-medium text-muted-foreground">
                        {t('Indexed chat documents', 'اسناد فهرست‌شده تلگرام')}
                    </h3>
                    <div className="divide-y rounded border">
                        {documents.map((doc) => (
                            <div
                                key={doc.id}
                                className="flex flex-wrap items-center justify-between gap-2 px-3 py-2 text-xs"
                            >
                                <div className="min-w-0">
                                    <div className="truncate font-medium">{doc.filename}</div>
                                    <div className="truncate text-muted-foreground">
                                        {doc.chat_title || doc.external_chat_id} ·{' '}
                                        {storageSize(BigInt(Math.max(0, Math.trunc(doc.size_bytes))))}
                                    </div>
                                </div>
                                <Button
                                    type="button"
                                    size="sm"
                                    variant={doc.imported_file_id ? 'secondary' : 'outline'}
                                    disabled={busy}
                                    onClick={() => void handleImportToFiles(doc)}
                                >
                                    <FolderDown className="size-3.5" aria-hidden="true" />
                                    {doc.imported_file_id
                                        ? t(`In Files #${doc.imported_file_id}`, `در فایل‌ها #${doc.imported_file_id}`)
                                        : t('Import to Files', 'افزودن به فایل‌ها')}
                                </Button>
                            </div>
                        ))}
                    </div>
                    {dialogsHasMore && (
                        <div className="flex justify-center pt-1">
                            <Button
                                type="button"
                                size="sm"
                                variant="outline"
                                disabled={busy || !selectedConnectionId}
                                onClick={() => void handleDiscoverDialogs(true)}
                            >
                                {t('Load more', 'بارگذاری بیشتر')}
                            </Button>
                        </div>
                    )}
                </div>
            )}
        </section>
    );
}
