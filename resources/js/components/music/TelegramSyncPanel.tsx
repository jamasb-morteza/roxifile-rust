import { Link } from '@inertiajs/react';
import {
    Bookmark,
    Check,
    CheckSquare,
    FolderDown,
    ListChecks,
    MessageSquare,
    Radio,
    RefreshCw,
    Search,
    Sparkles,
    Users,
    X,
} from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { useAccountText } from '@/components/account/AccountFields';
import type { TelegramConnectionItem } from '@/components/account/TelegramConnectionsSection';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { IconBadge, iconToneClass, type IconTone } from '@/components/ui/icon-badge';
import { Input } from '@/components/ui/input';
import { Skeleton } from '@/components/ui/skeleton';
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

type KindFilter = 'all' | 'channel' | 'chat' | 'direct';
type ModalTab = 'browse' | 'sources';

function dialogKey(dialog: Pick<DiscoveredDialogItem, 'peer_kind' | 'external_chat_id'>): string {
    return `${dialog.peer_kind}:${dialog.external_chat_id}`;
}

function mapChatKindForMedia(kind: string): 'chat' | 'channel' | 'saved_messages' {
    if (kind === 'channel') return 'channel';
    if (kind === 'saved_messages') return 'saved_messages';
    return 'chat';
}

function dialogVisual(
    peerKind: string,
    t: (en: string, fa: string) => string,
): {
    label: string;
    tone: IconTone;
    icon: typeof Radio;
} {
    if (peerKind === 'channel') {
        return { label: t('Channel', 'کانال'), tone: 'sky', icon: Radio };
    }
    if (peerKind === 'chat') {
        return { label: t('Group', 'گروه'), tone: 'emerald', icon: Users };
    }
    if (peerKind === 'saved_messages') {
        return { label: t('Saved Messages', 'پیام‌های ذخیره‌شده'), tone: 'amber', icon: Bookmark };
    }
    return { label: t('Private chat', 'چت خصوصی'), tone: 'violet', icon: MessageSquare };
}

function matchesKindFilter(peerKind: string, filter: KindFilter): boolean {
    if (filter === 'all') return true;
    if (filter === 'direct') return peerKind === 'user' || peerKind === 'saved_messages';
    return peerKind === filter;
}

export function TelegramSyncPanel({
    open,
    onClose,
    onSynced,
}: {
    open: boolean;
    onClose: () => void;
    onSynced: () => Promise<void> | void;
}) {
    const t = useAccountText();
    const locale = useLocale();
    const dialogRef = useRef<HTMLDialogElement>(null);
    const searchInputRef = useRef<HTMLInputElement>(null);
    const autoLoadedConnectionRef = useRef<string | null>(null);
    const dialogsAbortRef = useRef<AbortController | null>(null);
    const dialogsOffsetRef = useRef(0);
    const dialogsRequestIdRef = useRef(0);
    const baseDialogsRef = useRef<{
        connectionId: string;
        items: DiscoveredDialogItem[];
        hasMore: boolean;
        offset: number;
    } | null>(null);
    const inFlightQueryRef = useRef<string | null>(null);
    const lastAutoSearchRef = useRef<string | null>(null);

    const [activeTab, setActiveTab] = useState<ModalTab>('browse');
    const [connections, setConnections] = useState<TelegramConnectionItem[]>([]);
    const [overviewLoaded, setOverviewLoaded] = useState(false);
    const [selectedConnectionId, setSelectedConnectionId] = useState('');
    const [chats, setChats] = useState<MediaChatItem[]>([]);
    const [documents, setDocuments] = useState<IndexedDocumentItem[]>([]);

    const [dialogs, setDialogs] = useState<DiscoveredDialogItem[]>([]);
    const [dialogsHasMore, setDialogsHasMore] = useState(false);
    const [loadingDialogs, setLoadingDialogs] = useState(false);
    const [searchQuery, setSearchQuery] = useState('');
    const [serverQuery, setServerQuery] = useState('');
    const [kindFilter, setKindFilter] = useState<KindFilter>('all');
    const [selectedByKey, setSelectedByKey] = useState<Map<string, DiscoveredDialogItem>>(() => new Map());

    const [syncingBatch, setSyncingBatch] = useState(false);
    const [syncProgress, setSyncProgress] = useState<{ current: number; total: number; title: string } | null>(null);
    const [importingDocId, setImportingDocId] = useState<string | null>(null);
    const [notice, setNotice] = useState<string | null>(null);
    const [error, setError] = useState<string | null>(null);

    const authorizedConnections = useMemo(
        () => connections.filter((conn) => conn.state === 'authorized'),
        [connections],
    );

    const syncedChatsByExternalId = useMemo(() => {
        const map = new Map<string, MediaChatItem>();
        for (const chat of chats) {
            map.set(chat.external_chat_id, chat);
        }
        return map;
    }, [chats]);

    const filteredDialogs = useMemo(() => {
        const raw = searchQuery.trim().toLowerCase();
        const noAt = raw.replace(/^@+/, '');
        return dialogs.filter((dialog) => {
            if (!matchesKindFilter(dialog.peer_kind, kindFilter)) return false;
            if (!raw) return true;
            if (dialog.title.toLowerCase().includes(raw)) return true;
            if (dialog.username && dialog.username.toLowerCase().includes(noAt)) return true;
            return dialog.external_chat_id.toLowerCase().includes(raw);
        });
    }, [dialogs, kindFilter, searchQuery]);

    const hasAnyLocalMatch = useMemo(() => {
        const raw = searchQuery.trim().toLowerCase();
        if (!raw) return true;
        const noAt = raw.replace(/^@+/, '');
        return dialogs.some((dialog) => {
            if (dialog.title.toLowerCase().includes(raw)) return true;
            if (dialog.username && dialog.username.toLowerCase().includes(noAt)) return true;
            return dialog.external_chat_id.toLowerCase().includes(raw);
        });
    }, [dialogs, searchQuery]);

    const kindCounts = useMemo(() => {
        const counts = { all: dialogs.length, channel: 0, chat: 0, direct: 0 };
        for (const dialog of dialogs) {
            if (dialog.peer_kind === 'channel') counts.channel += 1;
            else if (dialog.peer_kind === 'chat') counts.chat += 1;
            else counts.direct += 1;
        }
        return counts;
    }, [dialogs]);

    const selectedDialogs = useMemo(() => Array.from(selectedByKey.values()), [selectedByKey]);

    const loadOverview = useCallback(async (signal?: AbortSignal) => {
        const emptyConnections: { data?: TelegramConnectionItem[]; connections?: TelegramConnectionItem[] } = {
            data: [],
        };
        const [connRes, chatsRes, docsRes] = await Promise.all([
            json<{ data?: TelegramConnectionItem[]; connections?: TelegramConnectionItem[] }>(
                '/account/telegram-connections',
                { signal },
            ).catch(() => emptyConnections),
            json<{ data: MediaChatItem[] }>('/media/chats', { signal }).catch(() => ({ data: [] as MediaChatItem[] })),
            json<{ data: IndexedDocumentItem[] }>('/telegram/documents?limit=25', { signal }).catch(() => ({
                data: [] as IndexedDocumentItem[],
            })),
        ]);
        if (signal?.aborted) return;

        const list: TelegramConnectionItem[] = connRes.data ?? connRes.connections ?? [];
        setConnections(list);
        const authorized = list.filter((conn) => conn.state === 'authorized');
        const preferred = authorized.find((conn) => conn.is_default) ?? authorized[0];
        setSelectedConnectionId((prev) => {
            if (prev && authorized.some((conn) => conn.id === prev)) return prev;
            return preferred?.id ?? '';
        });
        setChats(chatsRes.data);
        setDocuments(docsRes.data);
        setOverviewLoaded(true);
    }, []);

    const cancelPendingDialogsFetch = useCallback(() => {
        dialogsRequestIdRef.current += 1;
        dialogsAbortRef.current?.abort();
        dialogsAbortRef.current = null;
        inFlightQueryRef.current = null;
        setLoadingDialogs(false);
    }, []);

    const fetchDialogs = useCallback(
        async ({
            connectionId,
            append,
            queryText,
            offsetOverride,
        }: {
            connectionId: string;
            append: boolean;
            queryText: string;
            offsetOverride?: number;
        }) => {
            if (!connectionId) return;
            const requestId = ++dialogsRequestIdRef.current;
            dialogsAbortRef.current?.abort();
            const controller = new AbortController();
            dialogsAbortRef.current = controller;
            const trimmedQuery = queryText.trim();
            inFlightQueryRef.current = trimmedQuery;

            setLoadingDialogs(true);
            setError(null);
            if (!append) {
                setNotice(null);
                dialogsOffsetRef.current = 0;
            }

            try {
                const nextOffset = append ? (offsetOverride ?? dialogsOffsetRef.current) : 0;
                const params = new URLSearchParams({
                    limit: '200',
                    offset: String(nextOffset),
                });
                if (trimmedQuery) {
                    params.set('q', trimmedQuery);
                }
                const res = await json<DiscoveredDialogPage>(
                    `/account/telegram-connections/${connectionId}/dialogs?${params.toString()}`,
                    { signal: controller.signal },
                );
                if (controller.signal.aborted || dialogsRequestIdRef.current !== requestId) return;

                const nextHasMore = Boolean(res.has_more);
                const resolvedOffset = res.offset + res.data.length;
                if (trimmedQuery === '') {
                    const nextBase =
                        append && baseDialogsRef.current?.connectionId === connectionId
                            ? (() => {
                                  const seen = new Set(baseDialogsRef.current.items.map(dialogKey));
                                  return [
                                      ...baseDialogsRef.current.items,
                                      ...res.data.filter((item) => !seen.has(dialogKey(item))),
                                  ];
                              })()
                            : res.data;
                    baseDialogsRef.current = {
                        connectionId,
                        items: nextBase,
                        hasMore: nextHasMore,
                        offset: resolvedOffset,
                    };
                    setDialogs(nextBase);
                } else {
                    setDialogs((prev) => {
                        if (!append) return res.data;
                        const seen = new Set(prev.map(dialogKey));
                        return [...prev, ...res.data.filter((item) => !seen.has(dialogKey(item)))];
                    });
                }
                setServerQuery(trimmedQuery);
                setDialogsHasMore(nextHasMore);
                dialogsOffsetRef.current = resolvedOffset;
                if (res.data.length === 0 && !append) {
                    const isFa = locale === 'fa';
                    setNotice(
                        trimmedQuery
                            ? isFa
                                ? `هیچ کانال، گروه یا چتی با «${trimmedQuery}» پیدا نشد.`
                                : `No Telegram dialogs matched "${trimmedQuery}".`
                            : isFa
                              ? 'هیچ گفت‌وگویی برای این حساب پیدا نشد.'
                              : 'No Telegram dialogs found for this account.',
                    );
                }
            } catch (err) {
                if (controller.signal.aborted || dialogsRequestIdRef.current !== requestId) return;
                setError(errorLabel(err, locale));
            } finally {
                if (dialogsRequestIdRef.current === requestId) {
                    inFlightQueryRef.current = null;
                    dialogsAbortRef.current = null;
                    setLoadingDialogs(false);
                }
            }
        },
        [locale],
    );

    useEffect(() => {
        if (!open) {
            autoLoadedConnectionRef.current = null;
            baseDialogsRef.current = null;
            lastAutoSearchRef.current = null;
            cancelPendingDialogsFetch();
            setSearchQuery('');
            setServerQuery('');
            return;
        }
        const el = dialogRef.current;
        const previousFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
        if (el && !el.open) {
            el.showModal();
        }
        const controller = new AbortController();
        void loadOverview(controller.signal);

        return () => {
            controller.abort();
            baseDialogsRef.current = null;
            lastAutoSearchRef.current = null;
            cancelPendingDialogsFetch();
            if (el?.open) {
                el.close();
            }
            if (previousFocus?.isConnected) {
                previousFocus.focus();
            }
        };
    }, [open, loadOverview, cancelPendingDialogsFetch]);

    useEffect(() => {
        if (!open || !overviewLoaded || !selectedConnectionId) return;
        if (autoLoadedConnectionRef.current === selectedConnectionId) return;
        autoLoadedConnectionRef.current = selectedConnectionId;
        void fetchDialogs({ connectionId: selectedConnectionId, append: false, queryText: '', offsetOverride: 0 });
    }, [open, overviewLoaded, selectedConnectionId, fetchDialogs]);

    useEffect(() => {
        if (!open || !overviewLoaded || activeTab !== 'browse' || !selectedConnectionId || syncingBatch) return;
        if (autoLoadedConnectionRef.current !== selectedConnectionId) return;
        const trimmed = searchQuery.trim();
        if (trimmed === '') {
            const hasActiveServerQuery =
                serverQuery !== '' || (inFlightQueryRef.current !== null && inFlightQueryRef.current !== '');
            if (!hasActiveServerQuery) return;
            cancelPendingDialogsFetch();
            lastAutoSearchRef.current = null;
            const cached = baseDialogsRef.current;
            if (cached && cached.connectionId === selectedConnectionId) {
                setDialogs(cached.items);
                setDialogsHasMore(cached.hasMore);
                dialogsOffsetRef.current = cached.offset;
                setServerQuery('');
                setNotice(null);
                setError(null);
                return;
            }
            const timer = window.setTimeout(() => {
                void fetchDialogs({
                    connectionId: selectedConnectionId,
                    append: false,
                    queryText: '',
                    offsetOverride: 0,
                });
            }, 250);
            return () => window.clearTimeout(timer);
        }
        if (trimmed === serverQuery) return;
        if (serverQuery !== '' && !hasAnyLocalMatch && baseDialogsRef.current?.connectionId === selectedConnectionId) {
            const cached = baseDialogsRef.current;
            setDialogs(cached.items);
            setDialogsHasMore(cached.hasMore);
            dialogsOffsetRef.current = cached.offset;
            setServerQuery('');
            setNotice(null);
            setError(null);
            return;
        }
        if (hasAnyLocalMatch || loadingDialogs) return;
        const isHandleOrLink = trimmed.startsWith('@') || trimmed.includes('t.me/');
        const shouldAutoSearch = (trimmed.length >= 3 || isHandleOrLink) && (dialogsHasMore || isHandleOrLink);
        const autoKey = `${selectedConnectionId}:${trimmed}`;
        if (!shouldAutoSearch || lastAutoSearchRef.current === autoKey) return;
        const timer = window.setTimeout(() => {
            lastAutoSearchRef.current = autoKey;
            void fetchDialogs({
                connectionId: selectedConnectionId,
                append: false,
                queryText: trimmed,
                offsetOverride: 0,
            });
        }, 650);
        return () => window.clearTimeout(timer);
    }, [
        open,
        overviewLoaded,
        activeTab,
        selectedConnectionId,
        syncingBatch,
        searchQuery,
        serverQuery,
        hasAnyLocalMatch,
        loadingDialogs,
        dialogsHasMore,
        cancelPendingDialogsFetch,
        fetchDialogs,
    ]);

    if (!open) {
        return null;
    }

    function toggleSelection(item: DiscoveredDialogItem) {
        const key = dialogKey(item);
        setSelectedByKey((prev) => {
            const next = new Map(prev);
            if (next.has(key)) next.delete(key);
            else next.set(key, item);
            return next;
        });
    }

    function selectAllVisible() {
        setSelectedByKey((prev) => {
            const next = new Map(prev);
            for (const item of filteredDialogs) {
                next.set(dialogKey(item), item);
            }
            return next;
        });
    }

    function clearSelection() {
        setSelectedByKey(new Map());
    }

    async function handleSyncDialogsBatch(targets: DiscoveredDialogItem[]) {
        if (targets.length === 0 || syncingBatch) return;
        cancelPendingDialogsFetch();
        setSyncingBatch(true);
        setError(null);
        setNotice(null);

        let insertedTotal = 0;
        let duplicatesTotal = 0;
        let succeededCount = 0;
        const failedTitles: string[] = [];
        const succeededKeys = new Set<string>();
        let lastErrorMessage: string | null = null;

        try {
            for (let i = 0; i < targets.length; i += 1) {
                const dialog = targets[i];
                setSyncProgress({ current: i + 1, total: targets.length, title: dialog.title });
                try {
                    const chat = await mutate<MediaChatItem>('/media/chats', 'POST', {
                        session_id: selectedConnectionId ? Number(selectedConnectionId) : undefined,
                        peer_kind: mapChatKindForMedia(dialog.peer_kind),
                        external_chat_id: dialog.external_chat_id,
                        title: dialog.title,
                        username: dialog.username ?? undefined,
                    });
                    const res = await mutate<SyncLiveResult>(`/media/chats/${chat.id}/sync-live`, 'POST', {
                        session_id: selectedConnectionId ? Number(selectedConnectionId) : undefined,
                        limit: 50,
                    });
                    insertedTotal += res.inserted;
                    duplicatesTotal += res.duplicates_skipped;
                    succeededCount += 1;
                    succeededKeys.add(dialogKey(dialog));
                } catch (err) {
                    failedTitles.push(dialog.title);
                    lastErrorMessage = errorLabel(err, locale);
                }
            }

            if (succeededKeys.size > 0) {
                setSelectedByKey((prev) => {
                    const next = new Map(prev);
                    for (const key of succeededKeys) next.delete(key);
                    return next;
                });
                await loadOverview();
                await onSynced();
            }

            if (succeededCount > 0) {
                setNotice(
                    t(
                        `Synced ${succeededCount} source(s): ${insertedTotal} new tracks (${duplicatesTotal} duplicates skipped).`,
                        `${succeededCount} منبع همگام‌سازی شد: ${insertedTotal} قطعه جدید اضافه و ${duplicatesTotal} مورد تکراری رد شد.`,
                    ),
                );
            }
            if (failedTitles.length > 0) {
                setError(
                    t(
                        `Failed for ${failedTitles.join(', ')}: ${lastErrorMessage ?? 'Unknown error'}`,
                        `خطا در همگام‌سازی ${failedTitles.join('، ')}: ${lastErrorMessage ?? 'خطای نامشخص'}`,
                    ),
                );
            }
        } finally {
            setSyncProgress(null);
            setSyncingBatch(false);
        }
    }

    async function handleSyncSavedChats(targets: MediaChatItem[]) {
        if (targets.length === 0 || syncingBatch) return;
        cancelPendingDialogsFetch();
        setSyncingBatch(true);
        setError(null);
        setNotice(null);

        let insertedTotal = 0;
        let duplicatesTotal = 0;
        let succeededCount = 0;
        const failedTitles: string[] = [];
        let lastErrorMessage: string | null = null;

        try {
            for (let i = 0; i < targets.length; i += 1) {
                const chat = targets[i];
                const sessionForChat = chat.session_id
                    ? Number(chat.session_id)
                    : selectedConnectionId
                      ? Number(selectedConnectionId)
                      : undefined;
                setSyncProgress({ current: i + 1, total: targets.length, title: chat.title });
                try {
                    const res = await mutate<SyncLiveResult>(`/media/chats/${chat.id}/sync-live`, 'POST', {
                        session_id: sessionForChat,
                        limit: 50,
                    });
                    insertedTotal += res.inserted;
                    duplicatesTotal += res.duplicates_skipped;
                    succeededCount += 1;
                } catch (err) {
                    failedTitles.push(chat.title);
                    lastErrorMessage = errorLabel(err, locale);
                }
            }

            if (succeededCount > 0) {
                await loadOverview();
                await onSynced();
                setNotice(
                    t(
                        `Synced ${succeededCount} source(s): ${insertedTotal} new tracks (${duplicatesTotal} duplicates skipped).`,
                        `${succeededCount} منبع همگام‌سازی شد: ${insertedTotal} قطعه جدید اضافه و ${duplicatesTotal} مورد تکراری رد شد.`,
                    ),
                );
            }
            if (failedTitles.length > 0) {
                setError(
                    t(
                        `Failed for ${failedTitles.join(', ')}: ${lastErrorMessage ?? 'Unknown error'}`,
                        `خطا در همگام‌سازی ${failedTitles.join('، ')}: ${lastErrorMessage ?? 'خطای نامشخص'}`,
                    ),
                );
            }
        } finally {
            setSyncProgress(null);
            setSyncingBatch(false);
        }
    }

    async function handleImportToFiles(doc: IndexedDocumentItem) {
        if (syncingBatch || importingDocId) return;
        setImportingDocId(doc.id);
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
            setImportingDocId(null);
        }
    }

    return (
        <dialog
            ref={dialogRef}
            aria-modal="true"
            aria-labelledby="telegram-sync-modal-title"
            dir={locale === 'fa' ? 'rtl' : 'ltr'}
            lang={locale}
            onCancel={(event) => {
                event.preventDefault();
                if (!syncingBatch) onClose();
            }}
            onClick={(event) => {
                if (event.target === dialogRef.current && !syncingBatch) onClose();
            }}
            className="m-auto w-[min(44rem,calc(100vw-1.5rem))] max-h-[88dvh] overflow-hidden rounded-2xl border border-border/80 bg-card p-0 text-foreground shadow-2xl open:flex open:flex-col backdrop:bg-black/45"
        >
            <header className="flex shrink-0 flex-wrap items-center justify-between gap-3 border-b border-border/75 bg-card px-4 py-3.5 sm:px-5">
                <div className="flex min-w-0 items-center gap-3">
                    <IconBadge icon={Radio} tone="sky" size="md" />
                    <div className="min-w-0">
                        <h2 id="telegram-sync-modal-title" className="truncate text-sm font-semibold sm:text-base">
                            {t('Sync from Telegram', 'همگام‌سازی از تلگرام')}
                        </h2>
                        <p className="truncate text-xs text-muted-foreground">
                            {t(
                                'Pick one or multiple channels, groups, or chats to import audio tracks.',
                                'یک یا چند کانال، گروه یا چت را انتخاب کنید تا فایل‌های صوتی آن به کتابخانه اضافه شود.',
                            )}
                        </p>
                    </div>
                </div>
                <div className="flex items-center gap-2">
                    {authorizedConnections.length > 1 ? (
                        <select
                            aria-label={t('Telegram connection', 'اتصال تلگرام')}
                            className="h-8 max-w-44 rounded-lg border border-input bg-background px-2 text-xs font-medium"
                            value={selectedConnectionId}
                            disabled={syncingBatch || loadingDialogs}
                            onChange={(event) => {
                                const nextId = event.target.value;
                                autoLoadedConnectionRef.current = nextId;
                                baseDialogsRef.current = null;
                                lastAutoSearchRef.current = null;
                                setSelectedConnectionId(nextId);
                                setDialogs([]);
                                setSelectedByKey(new Map());
                                setDialogsHasMore(false);
                                dialogsOffsetRef.current = 0;
                                setServerQuery('');
                                void fetchDialogs({
                                    connectionId: nextId,
                                    append: false,
                                    queryText: searchQuery,
                                    offsetOverride: 0,
                                });
                            }}
                        >
                            {authorizedConnections.map((conn) => (
                                <option key={conn.id} value={conn.id}>
                                    {conn.label || `${conn.kind} #${conn.id}`}
                                </option>
                            ))}
                        </select>
                    ) : authorizedConnections.length === 1 ? (
                        <Badge variant="outline" className="text-xs">
                            {authorizedConnections[0].label ||
                                `${authorizedConnections[0].kind} #${authorizedConnections[0].id}`}
                        </Badge>
                    ) : null}
                    <Button
                        type="button"
                        variant="ghost"
                        size="icon"
                        disabled={syncingBatch}
                        aria-label={t('Close Telegram sync modal', 'بستن پنجره همگام‌سازی')}
                        onClick={onClose}
                    >
                        <X className="size-4" aria-hidden="true" />
                    </Button>
                </div>
            </header>

            <div className="min-h-0 flex-1 overflow-y-auto px-4 py-3.5 sm:px-5">
                {!overviewLoaded ? (
                    <div className="space-y-2.5 py-2" role="status" aria-label={t('Loading…', 'در حال بارگذاری…')}>
                        {Array.from({ length: 4 }, (_, i) => (
                            <div key={i} className="flex items-center gap-3 rounded-xl border border-border/75 p-3">
                                <Skeleton className="size-8 rounded-xl" />
                                <div className="flex-1 space-y-1.5">
                                    <Skeleton className="h-3.5 w-2/5" />
                                    <Skeleton className="h-3 w-1/4" />
                                </div>
                            </div>
                        ))}
                    </div>
                ) : authorizedConnections.length === 0 ? (
                    <div className="space-y-3 rounded-xl border border-border/75 bg-muted/20 px-4 py-8 text-center">
                        <IconBadge icon={Radio} tone="sky" size="lg" className="mx-auto" />
                        <div className="space-y-1">
                            <p className="text-sm font-medium">
                                {t(
                                    'No authorized Telegram account connected yet',
                                    'هنوز حساب تلگرامی متصل و تأیید نشده است',
                                )}
                            </p>
                            <p className="text-xs text-muted-foreground">
                                {t(
                                    'Connect your Telegram account in Account settings first, then return here to pick your music channels.',
                                    'ابتدا از بخش تنظیمات حساب، تلگرام خود را متصل کنید و سپس برای انتخاب کانال‌ها به اینجا برگردید.',
                                )}
                            </p>
                        </div>
                        <div className="pt-1">
                            <Link
                                href="/account?section=connections"
                                className="inline-flex h-8 items-center gap-1.5 rounded-lg bg-primary px-3 text-xs font-medium text-primary-foreground shadow-2xs hover:bg-primary/90"
                            >
                                <Radio className="size-3.5" aria-hidden="true" />
                                {t('Connect Telegram account', 'اتصال حساب تلگرام')}
                            </Link>
                        </div>
                    </div>
                ) : (
                    <div className="space-y-3">
                        <div className="flex flex-wrap items-center justify-between gap-2">
                            <nav
                                aria-label={t('Sync modal sections', 'بخش‌های همگام‌سازی')}
                                className="inline-flex items-center gap-1 rounded-xl border border-border/75 bg-muted/35 p-1"
                            >
                                <Button
                                    type="button"
                                    size="sm"
                                    variant={activeTab === 'browse' ? 'secondary' : 'ghost'}
                                    aria-pressed={activeTab === 'browse'}
                                    className="h-7 px-2.5 text-xs"
                                    onClick={() => setActiveTab('browse')}
                                >
                                    <CheckSquare className={`size-3.5 ${iconToneClass('sky')}`} aria-hidden="true" />
                                    {t('Channels & chats', 'کانال‌ها و چت‌ها')}
                                    <Badge variant="outline" className="tabular-nums">
                                        {dialogs.length}
                                    </Badge>
                                </Button>
                                <Button
                                    type="button"
                                    size="sm"
                                    variant={activeTab === 'sources' ? 'secondary' : 'ghost'}
                                    aria-pressed={activeTab === 'sources'}
                                    className="h-7 px-2.5 text-xs"
                                    onClick={() => setActiveTab('sources')}
                                >
                                    <ListChecks className={`size-3.5 ${iconToneClass('emerald')}`} aria-hidden="true" />
                                    {t('Synced sources', 'منابع متصل‌شده')}
                                    <Badge variant="outline" className="tabular-nums">
                                        {chats.length}
                                    </Badge>
                                </Button>
                            </nav>

                            {activeTab === 'browse' && (
                                <Button
                                    type="button"
                                    size="sm"
                                    variant="ghost"
                                    disabled={loadingDialogs || syncingBatch}
                                    aria-label={t('Refresh Telegram dialogs', 'به‌روزرسانی فهرست تلگرام')}
                                    onClick={() => {
                                        lastAutoSearchRef.current = null;
                                        void fetchDialogs({
                                            connectionId: selectedConnectionId,
                                            append: false,
                                            queryText: searchQuery,
                                            offsetOverride: 0,
                                        });
                                    }}
                                >
                                    <RefreshCw
                                        className={`size-3.5 ${loadingDialogs ? 'animate-spin' : ''}`}
                                        aria-hidden="true"
                                    />
                                    {t('Refresh', 'تازه‌سازی')}
                                </Button>
                            )}
                        </div>

                        {notice && (
                            <p
                                role="status"
                                className="rounded-xl border border-emerald-500/25 bg-emerald-500/10 px-3 py-2 text-xs text-emerald-800 dark:text-emerald-200"
                            >
                                {notice}
                            </p>
                        )}
                        {error && (
                            <p
                                role="alert"
                                className="rounded-xl border border-destructive/40 bg-destructive/10 px-3 py-2 text-xs text-danger-text"
                            >
                                {error}
                            </p>
                        )}

                        {activeTab === 'browse' ? (
                            <>
                                <form
                                    className="flex flex-wrap items-center gap-2"
                                    onSubmit={(event) => {
                                        event.preventDefault();
                                        lastAutoSearchRef.current = `${selectedConnectionId}:${searchQuery.trim()}`;
                                        void fetchDialogs({
                                            connectionId: selectedConnectionId,
                                            append: false,
                                            queryText: searchQuery,
                                            offsetOverride: 0,
                                        });
                                    }}
                                >
                                    <div className="relative min-w-48 flex-1">
                                        <Search
                                            className="pointer-events-none absolute top-1/2 start-3 size-3.5 -translate-y-1/2 text-primary"
                                            aria-hidden="true"
                                        />
                                        <Input
                                            ref={searchInputRef}
                                            type="search"
                                            value={searchQuery}
                                            disabled={syncingBatch}
                                            onChange={(event) => setSearchQuery(event.target.value)}
                                            placeholder={t(
                                                'Filter or search by name, @username, or t.me/…',
                                                'جست‌وجو با نام، @یوزرنیم یا لینک کانال/گروه…',
                                            )}
                                            aria-label={t('Search Telegram dialogs', 'جست‌وجوی گفت‌وگوهای تلگرام')}
                                            className="h-9 ps-9 text-xs"
                                        />
                                    </div>
                                    <Button
                                        type="submit"
                                        size="sm"
                                        variant="secondary"
                                        disabled={loadingDialogs || syncingBatch}
                                    >
                                        <Search className="size-3.5" aria-hidden="true" />
                                        {t('Search Telegram', 'جست‌وجو در تلگرام')}
                                    </Button>
                                </form>

                                <div
                                    className="flex flex-wrap items-center gap-1.5"
                                    role="group"
                                    aria-label={t('Dialog type filters', 'فیلتر نوع گفت‌وگو')}
                                >
                                    {(
                                        [
                                            ['all', t('All', 'همه'), Sparkles, 'primary', kindCounts.all],
                                            ['channel', t('Channels', 'کانال‌ها'), Radio, 'sky', kindCounts.channel],
                                            ['chat', t('Groups', 'گروه‌ها'), Users, 'emerald', kindCounts.chat],
                                            ['direct', t('Chats', 'چت‌ها'), MessageSquare, 'violet', kindCounts.direct],
                                        ] as const
                                    ).map(([id, label, FilterIcon, tone, total]) => (
                                        <Button
                                            key={id}
                                            type="button"
                                            size="sm"
                                            variant={kindFilter === id ? 'secondary' : 'outline'}
                                            aria-pressed={kindFilter === id}
                                            className="h-7 px-2.5 text-xs"
                                            onClick={() => setKindFilter(id)}
                                        >
                                            <FilterIcon
                                                className={`size-3 ${iconToneClass(tone)}`}
                                                aria-hidden="true"
                                            />
                                            {label}
                                            <span className="text-[11px] tabular-nums text-muted-foreground">
                                                {total}
                                            </span>
                                        </Button>
                                    ))}
                                </div>

                                {filteredDialogs.length > 0 && (
                                    <div className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-border/60 bg-muted/25 px-3 py-1.5 text-xs">
                                        <div className="flex items-center gap-2">
                                            <Button
                                                type="button"
                                                size="sm"
                                                variant="ghost"
                                                className="h-7 px-2 text-xs"
                                                disabled={syncingBatch}
                                                onClick={selectAllVisible}
                                            >
                                                <Check className="size-3.5" aria-hidden="true" />
                                                {t('Select all visible', 'انتخاب همه')}
                                            </Button>
                                            {selectedByKey.size > 0 && (
                                                <Button
                                                    type="button"
                                                    size="sm"
                                                    variant="ghost"
                                                    className="h-7 px-2 text-xs text-muted-foreground"
                                                    disabled={syncingBatch}
                                                    onClick={clearSelection}
                                                >
                                                    {t('Clear selection', 'پاک کردن انتخاب')}
                                                </Button>
                                            )}
                                        </div>
                                        <Badge variant="secondary" className="tabular-nums">
                                            {t(
                                                `${selectedByKey.size} selected`,
                                                `${selectedByKey.size} مورد انتخاب‌شده`,
                                            )}
                                        </Badge>
                                    </div>
                                )}

                                {loadingDialogs && dialogs.length === 0 ? (
                                    <div
                                        className="space-y-2"
                                        role="status"
                                        aria-label={t(
                                            'Loading your Telegram channels, groups, and chats…',
                                            'در حال دریافت فهرست کانال‌ها، گروه‌ها و چت‌های تلگرام…',
                                        )}
                                    >
                                        <p className="text-xs text-muted-foreground">
                                            {t(
                                                'Loading your Telegram channels, groups, and chats…',
                                                'در حال دریافت فهرست کانال‌ها، گروه‌ها و چت‌های تلگرام…',
                                            )}
                                        </p>
                                        {Array.from({ length: 5 }, (_, i) => (
                                            <div
                                                key={i}
                                                className="flex items-center gap-3 rounded-xl border border-border/75 p-2.5"
                                            >
                                                <Skeleton className="size-4 rounded" />
                                                <Skeleton className="size-8 rounded-xl" />
                                                <div className="flex-1 space-y-1">
                                                    <Skeleton className="h-3.5 w-1/2" />
                                                    <Skeleton className="h-2.5 w-1/4" />
                                                </div>
                                            </div>
                                        ))}
                                    </div>
                                ) : filteredDialogs.length === 0 ? (
                                    <div className="space-y-3 rounded-xl border border-dashed border-border/80 bg-muted/15 p-6 text-center text-xs text-muted-foreground">
                                        <p>
                                            {searchQuery.trim()
                                                ? t(
                                                      `No loaded items matched "${searchQuery.trim()}".`,
                                                      `موردی در فهرست فعلی با «${searchQuery.trim()}» پیدا نشد.`,
                                                  )
                                                : t('No dialogs loaded yet.', 'هنوز گفت‌وگویی نمایش داده نشده است.')}
                                        </p>
                                        {searchQuery.trim() && serverQuery !== searchQuery.trim() && (
                                            <Button
                                                type="button"
                                                size="sm"
                                                variant="outline"
                                                disabled={loadingDialogs || syncingBatch}
                                                onClick={() => {
                                                    lastAutoSearchRef.current = `${selectedConnectionId}:${searchQuery.trim()}`;
                                                    void fetchDialogs({
                                                        connectionId: selectedConnectionId,
                                                        append: false,
                                                        queryText: searchQuery,
                                                        offsetOverride: 0,
                                                    });
                                                }}
                                            >
                                                <Search className="size-3.5" aria-hidden="true" />
                                                {t(
                                                    `Search Telegram for "${searchQuery.trim()}"`,
                                                    `جست‌وجو در تلگرام برای «${searchQuery.trim()}»`,
                                                )}
                                            </Button>
                                        )}
                                        {dialogsHasMore && (
                                            <Button
                                                type="button"
                                                size="sm"
                                                variant="outline"
                                                disabled={loadingDialogs || syncingBatch}
                                                onClick={() =>
                                                    void fetchDialogs({
                                                        connectionId: selectedConnectionId,
                                                        append: true,
                                                        queryText: serverQuery,
                                                    })
                                                }
                                            >
                                                {loadingDialogs ? (
                                                    <>
                                                        <RefreshCw
                                                            className="size-3.5 animate-spin"
                                                            aria-hidden="true"
                                                        />
                                                        {t('Loading more dialogs…', 'در حال بارگذاری گفت‌وگوهای بیشتر…')}
                                                    </>
                                                ) : (
                                                    t('Load more dialogs', 'بارگذاری بیشتر')
                                                )}
                                            </Button>
                                        )}
                                    </div>
                                ) : (
                                    <div className="space-y-1.5">
                                        {filteredDialogs.map((dialog) => {
                                            const key = dialogKey(dialog);
                                            const checked = selectedByKey.has(key);
                                            const visual = dialogVisual(dialog.peer_kind, t);
                                            const existing = syncedChatsByExternalId.get(dialog.external_chat_id);
                                            return (
                                                <label
                                                    key={key}
                                                    className={
                                                        'flex cursor-pointer items-center gap-3 rounded-xl border px-3 py-2.5 transition-all select-none ' +
                                                        (checked
                                                            ? 'border-primary bg-primary/[0.06] ring-1 ring-primary/25 dark:bg-primary/[0.12]'
                                                            : 'border-border/75 bg-background/60 hover:border-primary/40 hover:bg-accent/35')
                                                    }
                                                >
                                                    <input
                                                        type="checkbox"
                                                        checked={checked}
                                                        disabled={syncingBatch}
                                                        onChange={() => toggleSelection(dialog)}
                                                        className="size-4 shrink-0 rounded border-input accent-primary focus-visible:outline-2 focus-visible:outline-ring"
                                                    />
                                                    <IconBadge icon={visual.icon} tone={visual.tone} size="sm" />
                                                    <div className="min-w-0 flex-1">
                                                        <div
                                                            className="truncate text-xs font-semibold sm:text-sm"
                                                            dir="auto"
                                                        >
                                                            {dialog.title}
                                                        </div>
                                                        <div className="flex flex-wrap items-center gap-1.5 text-[11px] text-muted-foreground">
                                                            <span>{visual.label}</span>
                                                            {dialog.username && (
                                                                <span dir="ltr">· @{dialog.username}</span>
                                                            )}
                                                        </div>
                                                    </div>
                                                    {existing && (
                                                        <Badge
                                                            variant="secondary"
                                                            className="shrink-0 border-emerald-500/25 bg-emerald-500/12 text-[11px] text-emerald-700 dark:text-emerald-300"
                                                        >
                                                            {t(
                                                                `Synced · ${existing.synced_track_count}`,
                                                                `متصل · ${existing.synced_track_count} قطعه`,
                                                            )}
                                                        </Badge>
                                                    )}
                                                </label>
                                            );
                                        })}
                                        {searchQuery.trim() && serverQuery !== searchQuery.trim() && (
                                            <div className="flex justify-center pt-1">
                                                <Button
                                                    type="button"
                                                    size="sm"
                                                    variant="ghost"
                                                    disabled={loadingDialogs || syncingBatch}
                                                    onClick={() => {
                                                        lastAutoSearchRef.current = `${selectedConnectionId}:${searchQuery.trim()}`;
                                                        void fetchDialogs({
                                                            connectionId: selectedConnectionId,
                                                            append: false,
                                                            queryText: searchQuery,
                                                            offsetOverride: 0,
                                                        });
                                                    }}
                                                >
                                                    <Search className="size-3.5" aria-hidden="true" />
                                                    {t(
                                                        `Search all Telegram dialogs for "${searchQuery.trim()}"`,
                                                        `جست‌وجو در کل تلگرام برای «${searchQuery.trim()}»`,
                                                    )}
                                                </Button>
                                            </div>
                                        )}
                                        {dialogsHasMore && (
                                            <div className="flex flex-wrap items-center justify-center gap-2 pt-1">
                                                <Button
                                                    type="button"
                                                    size="sm"
                                                    variant="outline"
                                                    disabled={loadingDialogs || syncingBatch}
                                                    onClick={() =>
                                                        void fetchDialogs({
                                                            connectionId: selectedConnectionId,
                                                            append: true,
                                                            queryText: serverQuery,
                                                        })
                                                    }
                                                >
                                                    {loadingDialogs ? (
                                                        <>
                                                            <RefreshCw
                                                                className="size-3.5 animate-spin"
                                                                aria-hidden="true"
                                                            />
                                                            {t(
                                                                'Loading more dialogs…',
                                                                'در حال بارگذاری گفت‌وگوهای بیشتر…',
                                                            )}
                                                        </>
                                                    ) : (
                                                        t(
                                                            `Load more dialogs (${dialogs.length} loaded)`,
                                                            `بارگذاری بیشتر (${dialogs.length} مورد دریافت شده)`,
                                                        )
                                                    )}
                                                </Button>
                                            </div>
                                        )}
                                    </div>
                                )}
                            </>
                        ) : (
                            <div className="space-y-3">
                                {chats.length === 0 ? (
                                    <div className="rounded-xl border border-dashed border-border/80 bg-muted/15 p-6 text-center text-xs text-muted-foreground">
                                        {t(
                                            'No Telegram sources added yet. Switch to "Channels & chats" and check the ones you want.',
                                            'هنوز منبعی اضافه نشده است. در تب «کانال‌ها و چت‌ها» کانال‌های دلخواه را تیک بزنید.',
                                        )}
                                    </div>
                                ) : (
                                    <>
                                        <div className="flex items-center justify-between gap-2">
                                            <p className="text-xs text-muted-foreground">
                                                {t(
                                                    'These channels and chats stay ready for one-click incremental audio sync.',
                                                    'این کانال‌ها و چت‌ها برای همگام‌سازی سریع قطعه‌های جدید ذخیره شده‌اند.',
                                                )}
                                            </p>
                                            <Button
                                                type="button"
                                                size="sm"
                                                variant="outline"
                                                disabled={syncingBatch || authorizedConnections.length === 0}
                                                onClick={() => void handleSyncSavedChats(chats)}
                                            >
                                                <RefreshCw
                                                    className={`size-3.5 ${syncingBatch ? 'animate-spin' : ''}`}
                                                    aria-hidden="true"
                                                />
                                                {t('Sync all', 'همگام‌سازی همه')}
                                            </Button>
                                        </div>
                                        <div className="divide-y rounded-xl border border-border/75 bg-background/60">
                                            {chats.map((chat) => {
                                                const visual = dialogVisual(chat.peer_kind, t);
                                                return (
                                                    <div
                                                        key={chat.id}
                                                        className="flex flex-wrap items-center justify-between gap-2.5 px-3 py-2.5 text-xs"
                                                    >
                                                        <div className="flex min-w-0 flex-1 items-center gap-2.5">
                                                            <IconBadge
                                                                icon={visual.icon}
                                                                tone={visual.tone}
                                                                size="sm"
                                                            />
                                                            <div className="min-w-0 space-y-0.5">
                                                                <div className="truncate font-semibold" dir="auto">
                                                                    {chat.title}
                                                                </div>
                                                                <div className="text-muted-foreground">
                                                                    {visual.label} ·{' '}
                                                                    {t(
                                                                        `${chat.synced_track_count} tracks · cursor #${chat.last_synced_message_id}`,
                                                                        `${chat.synced_track_count} قطعه · نشانگر #${chat.last_synced_message_id}`,
                                                                    )}
                                                                </div>
                                                            </div>
                                                        </div>
                                                        <Button
                                                            type="button"
                                                            size="sm"
                                                            variant="outline"
                                                            disabled={
                                                                syncingBatch || authorizedConnections.length === 0
                                                            }
                                                            onClick={() => void handleSyncSavedChats([chat])}
                                                        >
                                                            <RefreshCw className="size-3.5" aria-hidden="true" />
                                                            {t('Sync now', 'همگام‌سازی')}
                                                        </Button>
                                                    </div>
                                                );
                                            })}
                                        </div>
                                    </>
                                )}

                                {documents.length > 0 && (
                                    <details className="rounded-xl border border-border/75 bg-muted/15 p-3 text-xs">
                                        <summary className="cursor-pointer font-medium">
                                            {t(
                                                `Indexed chat documents (${documents.length})`,
                                                `اسناد فهرست‌شده تلگرام (${documents.length})`,
                                            )}
                                        </summary>
                                        <div className="mt-2.5 divide-y rounded-lg border border-border/70 bg-card">
                                            {documents.map((doc) => (
                                                <div
                                                    key={doc.id}
                                                    className="flex flex-wrap items-center justify-between gap-2 px-3 py-2"
                                                >
                                                    <div className="min-w-0">
                                                        <div className="truncate font-medium" dir="auto">
                                                            {doc.filename}
                                                        </div>
                                                        <div className="truncate text-muted-foreground">
                                                            {doc.chat_title || doc.external_chat_id} ·{' '}
                                                            {storageSize(
                                                                BigInt(Math.max(0, Math.trunc(doc.size_bytes))),
                                                            )}
                                                        </div>
                                                    </div>
                                                    <Button
                                                        type="button"
                                                        size="sm"
                                                        variant={doc.imported_file_id ? 'secondary' : 'outline'}
                                                        disabled={syncingBatch || importingDocId !== null}
                                                        onClick={() => void handleImportToFiles(doc)}
                                                    >
                                                        <FolderDown className="size-3.5" aria-hidden="true" />
                                                        {doc.imported_file_id
                                                            ? t(
                                                                  `In Files #${doc.imported_file_id}`,
                                                                  `در فایل‌ها #${doc.imported_file_id}`,
                                                              )
                                                            : t('Import to Files', 'افزودن به فایل‌ها')}
                                                    </Button>
                                                </div>
                                            ))}
                                        </div>
                                    </details>
                                )}
                            </div>
                        )}
                    </div>
                )}
            </div>

            <footer className="shrink-0 border-t border-border/75 bg-card px-4 py-3 sm:px-5">
                {syncProgress ? (
                    <div className="space-y-1.5" role="status">
                        <div className="flex items-center justify-between gap-2 text-xs font-medium">
                            <span className="truncate">
                                {t(
                                    `Syncing ${syncProgress.current} of ${syncProgress.total}: ${syncProgress.title}…`,
                                    `در حال همگام‌سازی ${syncProgress.current} از ${syncProgress.total}: ${syncProgress.title}…`,
                                )}
                            </span>
                            <span dir="ltr" className="tabular-nums text-muted-foreground">
                                {Math.round((syncProgress.current / syncProgress.total) * 100)}%
                            </span>
                        </div>
                        <div className="h-1.5 w-full overflow-hidden rounded-full bg-muted">
                            <div
                                className="h-full bg-primary transition-[width] duration-200"
                                style={{ width: `${(syncProgress.current / syncProgress.total) * 100}%` }}
                            />
                        </div>
                    </div>
                ) : (
                    <div className="flex flex-wrap items-center justify-between gap-2">
                        <span className="text-xs text-muted-foreground">
                            {authorizedConnections.length > 0 && activeTab === 'browse'
                                ? selectedDialogs.length > 0
                                    ? t(
                                          `Ready to add and sync ${selectedDialogs.length} selected source(s).`,
                                          `${selectedDialogs.length} منبع برای افزودن و همگام‌سازی انتخاب شده است.`,
                                      )
                                    : t(
                                          'Check one or more channels or groups above.',
                                          'یک یا چند کانال یا گروه را از فهرست بالا تیک بزنید.',
                                      )
                                : null}
                        </span>
                        <div className="flex flex-wrap items-center gap-2">
                            <Button type="button" size="sm" variant="outline" onClick={onClose}>
                                {t('Close', 'بستن')}
                            </Button>
                            {authorizedConnections.length > 0 && activeTab === 'browse' && (
                                <Button
                                    type="button"
                                    size="sm"
                                    disabled={selectedDialogs.length === 0 || syncingBatch || !selectedConnectionId}
                                    onClick={() => void handleSyncDialogsBatch(selectedDialogs)}
                                >
                                    <Radio className="size-3.5" aria-hidden="true" />
                                    {t(
                                        `Add & sync (${selectedDialogs.length})`,
                                        `افزودن و همگام‌سازی (${selectedDialogs.length})`,
                                    )}
                                </Button>
                            )}
                        </div>
                    </div>
                )}
            </footer>
        </dialog>
    );
}
