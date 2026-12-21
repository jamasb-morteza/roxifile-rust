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
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { IconBadge, iconToneClass, type IconTone } from '@/components/ui/icon-badge';
import { Input } from '@/components/ui/input';
import { AppSelect } from '@/components/ui/select';
import { Skeleton } from '@/components/ui/skeleton';
import { errorLabel, json, mutate, RequestError } from '@/lib/catalog-ui';
import { storageSize } from '@/lib/storage-usage';
import { useLocale } from '@/lib/ui-preferences';
import {
    MAX_AUTO_LOAD_DIALOGS,
    mergeUniqueDialogs,
    parseTrackCount,
    resolveSyncSessionId,
    shouldAutoLoadMoreDialogs,
    syncTelegramChat,
    type SyncStage,
} from './telegram-sync';

type MusicConnection = { id: string; label: string; account_id: string; is_default: boolean };
type SyncPlaylistOption = { id: string; name: string; kind: string; track_count: number };

const dialogFreshnessMs = 5 * 60_000;
const handlePattern = /^(?:@|(?:https?:\/\/)?(?:t|telegram)\.me\/)([a-z0-9_]{3,32})\/?$/i;

function matchesDialog(dialog: DiscoveredDialogItem, query: string) {
    const raw = query.trim().toLowerCase();
    const handle = raw.match(handlePattern)?.[1] ?? raw.replace(/^@+/, '');
    return (
        !raw ||
        dialog.title.toLowerCase().includes(raw) ||
        (!!handle && dialog.username?.toLowerCase().includes(handle)) ||
        dialog.external_chat_id.includes(raw)
    );
}

function connectionBusy(err: unknown) {
    return (
        err instanceof RequestError &&
        err.status === 409 &&
        err.serverMessage === 'Telegram connection is currently busy in another process.'
    );
}

type MediaChatItem = {
    id: string;
    session_id: string | null;
    peer_kind: string;
    external_chat_id: string;
    title: string;
    username: string | null;
    last_synced_message_id: number;
    synced_track_count: number;
    history_in_progress: boolean;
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

type SyncTarget = DiscoveredDialogItem | MediaChatItem;
type SyncProgress = {
    completed: number;
    total: number;
    title: string;
    phase: SyncStage | { stage: 'retrying' };
    saved?: Extract<SyncStage, { stage: 'page_saved' }>;
};

function stageLabel(phase: SyncProgress['phase'], t: (en: string, fa: string) => string) {
    switch (phase.stage) {
        case 'preparing':
            return t('Preparing source…', 'در حال آماده‌سازی منبع…');
        case 'connecting':
            return t('Connecting to Telegram…', 'در حال اتصال به تلگرام…');
        case 'retrying':
            return t('Connection busy. Retrying…', 'اتصال مشغول است. تلاش دوباره…');
        case 'fetching':
            return t('Reading audio messages…', 'در حال دریافت پیام‌های صوتی…');
        case 'indexing':
            return t(`Indexing ${phase.scanned} messages…`, `در حال بررسی ${phase.scanned} پیام…`);
        case 'page_saved':
            return t('Page saved', 'ذخیره شد');
        case 'saving':
            return t(`Saving ${phase.tracks} tracks…`, `در حال ذخیرهٔ ${phase.tracks} قطعه…`);
    }
}

function elapsedLabel(seconds: number) {
    return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`;
}

function connectionError(err: unknown, locale: Parameters<typeof errorLabel>[1]) {
    if (err instanceof DOMException && err.name === 'TimeoutError') {
        return errorLabel(
            new RequestError(504, 'The server did not respond in time. Check the connection before retrying.'),
            locale,
        );
    }
    if (err instanceof TypeError) {
        return errorLabel(
            new RequestError(503, 'Connection to the server was lost. Check your network and try again.'),
            locale,
        );
    }
    return errorLabel(err, locale);
}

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
    defaultPlaylistId = null,
}: {
    open: boolean;
    onClose: () => void;
    onSynced: () => Promise<void> | void;
    defaultPlaylistId?: string | null;
}) {
    const t = useAccountText();
    const locale = useLocale();
    const dialogRef = useRef<HTMLDialogElement>(null);
    const [dialogContainer, setDialogContainer] = useState<HTMLDialogElement | null>(null);
    const setDialogRef = useCallback((node: HTMLDialogElement | null) => {
        dialogRef.current = node;
        setDialogContainer(node);
    }, []);
    const defaultPlaylistIdRef = useRef(defaultPlaylistId);
    defaultPlaylistIdRef.current = defaultPlaylistId;
    const autoLoadedConnectionRef = useRef<string | null>(null);
    const overviewAbortRef = useRef<AbortController | null>(null);
    const dialogsAbortRef = useRef<AbortController | null>(null);
    const dialogsOffsetRef = useRef(0);
    const dialogsRequestIdRef = useRef(0);
    const baseDialogsRef = useRef<{
        connectionId: string;
        accountId: string;
        loadedAt: number;
        items: DiscoveredDialogItem[];
        hasMore: boolean;
        offset: number;
        paused?: boolean;
    } | null>(null);
    const inFlightQueryRef = useRef<string | null>(null);
    const lastAutoSearchRef = useRef<string | null>(null);

    const [activeTab, setActiveTab] = useState<ModalTab>('browse');
    const [authorizedConnections, setConnections] = useState<MusicConnection[]>([]);
    const [overviewError, setOverviewError] = useState<string | null>(null);
    const [overviewAttempt, setOverviewAttempt] = useState(0);
    const [documentsOpen, setDocumentsOpen] = useState(false);
    const [waiting, setWaiting] = useState(false);
    const [overviewLoaded, setOverviewLoaded] = useState(false);
    const [selectedConnectionId, setSelectedConnectionId] = useState('');
    const [chats, setChats] = useState<MediaChatItem[]>([]);
    const [playlists, setPlaylists] = useState<SyncPlaylistOption[]>([]);
    const [playlistTarget, setPlaylistTarget] = useState('');
    const [newPlaylistName, setNewPlaylistName] = useState('');
    const [selectedSavedIds, setSelectedSavedIds] = useState<Set<string>>(() => new Set());
    const [documents, setDocuments] = useState<IndexedDocumentItem[] | null>(null);

    const [dialogs, setDialogs] = useState<DiscoveredDialogItem[]>([]);
    const [dialogsHasMore, setDialogsHasMore] = useState(false);
    const [loadingDialogs, setLoadingDialogs] = useState(false);
    const [backgroundLoading, setBackgroundLoading] = useState(false);
    const [autoLoadPaused, setAutoLoadPaused] = useState(false);
    const [searchQuery, setSearchQuery] = useState('');
    const [serverQuery, setServerQuery] = useState('');
    const [kindFilter, setKindFilter] = useState<KindFilter>('all');
    const [selectedByKey, setSelectedByKey] = useState<Map<string, DiscoveredDialogItem>>(() => new Map());

    const [allHistory, setAllHistory] = useState(true);
    const [countInput, setCountInput] = useState('50');
    const syncLimit = allHistory ? null : parseTrackCount(countInput);
    const hasPlaylist = playlistTarget !== '';
    const playlistInvalid = playlistTarget === '__new__' && !newPlaylistName.trim();
    const selectedSavedChats = useMemo(
        () => chats.filter((chat) => selectedSavedIds.has(chat.id)),
        [chats, selectedSavedIds],
    );
    const [syncingBatch, setSyncingBatch] = useState(false);
    const [syncProgress, setSyncProgress] = useState<SyncProgress | null>(null);
    const [elapsed, setElapsed] = useState(0);
    const syncAbortRef = useRef<AbortController | null>(null);
    const [retryRequest, setRetryRequest] = useState<{ targets: SyncTarget[]; preferSelected?: boolean } | null>(null);

    useEffect(() => {
        if (!syncingBatch && !loadingDialogs) return;
        const started = Date.now();
        setElapsed(0);
        const timer = window.setInterval(() => setElapsed(Math.floor((Date.now() - started) / 1000)), 1000);
        return () => window.clearInterval(timer);
    }, [syncingBatch, loadingDialogs]);
    const [importingDocId, setImportingDocId] = useState<string | null>(null);
    const [notice, setNotice] = useState<string | null>(null);
    const [error, setError] = useState<string | null>(null);

    const connectionsById = useMemo(
        () => new Map(authorizedConnections.map((conn) => [conn.id, conn])),
        [authorizedConnections],
    );
    const authorizedConnectionIds = useMemo(() => new Set(connectionsById.keys()), [connectionsById]);
    const selectedConnection = connectionsById.get(selectedConnectionId) ?? null;
    const selectedAccount = selectedConnection?.account_id;
    const selectedConnectionLabel = selectedConnection
        ? selectedConnection.label || `Telegram #${selectedConnection.id}`
        : null;
    const syncedChatsByExternalId = useMemo(() => {
        const map = new Map<string, MediaChatItem>();
        for (const chat of chats) {
            if (chat.session_id === selectedConnectionId) map.set(chat.external_chat_id, chat);
        }
        return map;
    }, [chats, selectedConnectionId]);
    const otherAccountChatsByExternalId = useMemo(() => {
        const map = new Map<string, MediaChatItem>();
        for (const chat of chats) {
            if (chat.session_id !== selectedConnectionId) map.set(chat.external_chat_id, chat);
        }
        return map;
    }, [chats, selectedConnectionId]);

    const filteredDialogs = useMemo(() => {
        const remote = !!serverQuery && searchQuery.trim() === serverQuery;
        return dialogs.filter(
            (dialog) =>
                matchesKindFilter(dialog.peer_kind, kindFilter) && (remote || matchesDialog(dialog, searchQuery)),
        );
    }, [dialogs, kindFilter, searchQuery, serverQuery]);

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

    const loadOverview = useCallback(
        async (signal?: AbortSignal) => {
            overviewAbortRef.current?.abort();
            const controller = new AbortController();
            overviewAbortRef.current = controller;
            try {
                const requestSignal = AbortSignal.any([
                    controller.signal,
                    AbortSignal.timeout(15_000),
                    ...(signal ? [signal] : []),
                ]);
                const [connections, sources, playlistRes] = await Promise.all([
                    json<{ data: MusicConnection[] }>('/media/telegram-connections', { signal: requestSignal }),
                    json<{ data: MediaChatItem[] }>('/media/chats', { signal: requestSignal }),
                    json<{ data: SyncPlaylistOption[] }>('/media/playlists?kind=manual', { signal: requestSignal }),
                ]);
                if (controller.signal.aborted || signal?.aborted) return;
                const list = connections.data;
                const preferred = list.find((conn) => conn.is_default) ?? list[0];
                const manualPlaylists = playlistRes.data.filter((pl) => pl.kind === 'manual');
                const cached = baseDialogsRef.current;
                if (
                    cached &&
                    (!list.some((conn) => conn.id === cached.connectionId && conn.account_id === cached.accountId) ||
                        Date.now() - cached.loadedAt >= dialogFreshnessMs)
                ) {
                    baseDialogsRef.current = null;
                    setDialogs([]);
                    setSelectedByKey(new Map());
                }
                setConnections(list);
                setSelectedConnectionId((prev) =>
                    list.some((conn) => conn.id === prev) ? prev : (preferred?.id ?? ''),
                );
                setChats(sources.data);
                setSelectedSavedIds((prev) => new Set([...prev].filter((id) => sources.data.some((c) => c.id === id))));
                setPlaylists(manualPlaylists);
                setPlaylistTarget((prev) => {
                    if (prev === '__new__') return prev;
                    if (prev && manualPlaylists.some((pl) => pl.id === prev)) return prev;
                    const initial = defaultPlaylistIdRef.current;
                    if (signal && initial && manualPlaylists.some((pl) => pl.id === initial)) return initial;
                    return '';
                });
                if (signal) setActiveTab(sources.data.length ? 'sources' : 'browse');
                setOverviewError(null);
                setOverviewLoaded(true);
            } catch (err) {
                if (!controller.signal.aborted && !signal?.aborted) setOverviewError(connectionError(err, locale));
            }
        },
        [locale],
    );

    useEffect(() => {
        if (!open || activeTab !== 'sources' || !documentsOpen || !overviewLoaded || importingDocId) return;
        const controller = new AbortController();
        setDocuments(null);
        void json<{ data: IndexedDocumentItem[] }>('/telegram/documents?limit=25', { signal: controller.signal })
            .then((res) => {
                if (!controller.signal.aborted) setDocuments(res.data);
            })
            .catch((err) => {
                if (!controller.signal.aborted) setError(errorLabel(err, locale));
            });
        return () => controller.abort();
    }, [open, activeTab, documentsOpen, overviewLoaded, importingDocId, locale]);

    const cancelPendingDialogsFetch = useCallback(() => {
        dialogsRequestIdRef.current += 1;
        dialogsAbortRef.current?.abort();
        dialogsAbortRef.current = null;
        inFlightQueryRef.current = null;
        setLoadingDialogs(false);
        setBackgroundLoading(false);
        setWaiting(false);
    }, []);

    const fetchDialogs = useCallback(
        async ({
            connectionId,
            append,
            queryText,
            exact,
            background = false,
        }: {
            connectionId: string;
            append: boolean;
            queryText: string;
            exact?: boolean;
            background?: boolean;
        }) => {
            if (!connectionId || !selectedAccount) return;
            const requestId = ++dialogsRequestIdRef.current;
            dialogsAbortRef.current?.abort();
            const controller = new AbortController();
            dialogsAbortRef.current = controller;
            const requestSignal = AbortSignal.any([controller.signal, AbortSignal.timeout(75_000)]);
            const trimmedQuery = queryText.trim();
            inFlightQueryRef.current = trimmedQuery;

            setLoadingDialogs(true);
            setBackgroundLoading(background);
            if (!background) {
                setRetryRequest(null);
                setError(null);
                if (!append) {
                    setNotice(null);
                }
            }

            try {
                const nextOffset = append ? dialogsOffsetRef.current : 0;
                const params = new URLSearchParams({
                    limit: exact ? '1' : append ? '200' : '80',
                    offset: String(nextOffset),
                });
                if (exact) params.set('exact', 'true');
                if (trimmedQuery) {
                    params.set('q', trimmedQuery);
                }
                const read = () =>
                    json<DiscoveredDialogPage>(
                        `/account/telegram-connections/${connectionId}/dialogs?${params.toString()}`,
                        { signal: requestSignal },
                    );
                const res = await read().catch(async (err) => {
                    if (!connectionBusy(err) || controller.signal.aborted || background) throw err;
                    setWaiting(true);
                    await new Promise((resolve) => window.setTimeout(resolve, 1200));
                    if (controller.signal.aborted) throw err;
                    return read();
                });
                if (controller.signal.aborted || dialogsRequestIdRef.current !== requestId) return;

                const nextHasMore = Boolean(res.has_more && res.data.length);
                const resolvedOffset = res.offset + res.data.length;
                if (trimmedQuery === '') {
                    const nextBase =
                        append && baseDialogsRef.current?.connectionId === connectionId
                            ? mergeUniqueDialogs(baseDialogsRef.current.items, res.data)
                            : res.data;
                    baseDialogsRef.current = {
                        connectionId,
                        accountId: selectedAccount,
                        loadedAt: append ? (baseDialogsRef.current?.loadedAt ?? Date.now()) : Date.now(),
                        items: nextBase,
                        hasMore: nextHasMore,
                        offset: resolvedOffset,
                        paused: false,
                    };
                    setDialogs(nextBase);
                } else {
                    setDialogs((prev) => (append ? mergeUniqueDialogs(prev, res.data) : res.data));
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
                if (background) {
                    setAutoLoadPaused(true);
                    if (baseDialogsRef.current?.connectionId === connectionId) baseDialogsRef.current.paused = true;
                    if (!connectionBusy(err)) setError(connectionError(err, locale));
                } else {
                    setError(connectionError(err, locale));
                }
            } finally {
                if (dialogsRequestIdRef.current === requestId) {
                    inFlightQueryRef.current = null;
                    dialogsAbortRef.current = null;
                    setLoadingDialogs(false);
                    setBackgroundLoading(false);
                    setWaiting(false);
                }
            }
        },
        [locale, selectedAccount],
    );

    useEffect(() => {
        if (!open) return;
        const el = dialogRef.current;
        const previousFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
        if (el && !el.open) el.showModal();
        const controller = new AbortController();
        setOverviewError(null);
        setAllHistory(true);
        setCountInput('50');
        setPlaylistTarget(defaultPlaylistIdRef.current ?? '');
        setNewPlaylistName('');
        setSelectedSavedIds(new Set());
        void loadOverview(controller.signal);
        return () => {
            controller.abort();
            overviewAbortRef.current?.abort();
            syncAbortRef.current?.abort();
            syncAbortRef.current = null;
            setSyncProgress(null);
            setSyncingBatch(false);
            setRetryRequest(null);
            cancelPendingDialogsFetch();
            autoLoadedConnectionRef.current = null;
            lastAutoSearchRef.current = null;
            setOverviewLoaded(false);
            setConnections([]);
            setAllHistory(true);
            setCountInput('50');
            setPlaylists([]);
            setPlaylistTarget('');
            setNewPlaylistName('');
            setSelectedSavedIds(new Set());
            setDocumentsOpen(false);
            setDocuments(null);
            setDialogs([]);
            setSelectedByKey(new Map());
            setDialogsHasMore(false);
            setAutoLoadPaused(false);
            setBackgroundLoading(false);
            setSearchQuery('');
            setServerQuery('');
            setKindFilter('all');
            setError(null);
            setNotice(null);
            if (el?.open) el.close();
            if (previousFocus?.isConnected) previousFocus.focus();
        };
    }, [open, loadOverview, cancelPendingDialogsFetch, overviewAttempt]);

    const restoreBase = useCallback(() => {
        const cached = baseDialogsRef.current;
        if (!cached || cached.connectionId !== selectedConnectionId || cached.accountId !== selectedAccount)
            return false;
        setDialogs(cached.items);
        setDialogsHasMore(cached.hasMore);
        setAutoLoadPaused(Boolean(cached.paused));
        dialogsOffsetRef.current = cached.offset;
        setServerQuery('');
        return true;
    }, [selectedConnectionId, selectedAccount]);

    useEffect(() => {
        if (!open || !overviewLoaded || activeTab !== 'browse' || !selectedAccount || syncingBatch) return;
        if (autoLoadedConnectionRef.current === selectedConnectionId) return;
        autoLoadedConnectionRef.current = selectedConnectionId;
        if (!restoreBase()) void fetchDialogs({ connectionId: selectedConnectionId, append: false, queryText: '' });
    }, [
        open,
        overviewLoaded,
        activeTab,
        selectedAccount,
        selectedConnectionId,
        syncingBatch,
        restoreBase,
        fetchDialogs,
    ]);

    useEffect(() => {
        if (
            !shouldAutoLoadMoreDialogs({
                open,
                overviewLoaded,
                activeTab,
                hasAccount: Boolean(selectedAccount),
                syncingBatch,
                loadingDialogs,
                autoLoadPaused,
                serverQuery,
                hasMore: dialogsHasMore,
                loadedCount: dialogs.length,
            })
        ) {
            return;
        }
        const timer = window.setTimeout(() => {
            void fetchDialogs({
                connectionId: selectedConnectionId,
                append: true,
                queryText: '',
                background: true,
            });
        }, 350);
        return () => window.clearTimeout(timer);
    }, [
        open,
        overviewLoaded,
        activeTab,
        selectedAccount,
        selectedConnectionId,
        syncingBatch,
        loadingDialogs,
        autoLoadPaused,
        serverQuery,
        dialogsHasMore,
        dialogs.length,
        fetchDialogs,
    ]);

    useEffect(() => {
        const trimmed = searchQuery.trim();
        if (
            !open ||
            !overviewLoaded ||
            activeTab !== 'browse' ||
            !selectedAccount ||
            syncingBatch ||
            (loadingDialogs && !backgroundLoading) ||
            trimmed === serverQuery ||
            !handlePattern.test(trimmed) ||
            dialogs.some((item) => matchesDialog(item, trimmed))
        )
            return;
        const autoKey = `${selectedConnectionId}:${trimmed}`;
        if (lastAutoSearchRef.current === autoKey) return;
        const timer = window.setTimeout(() => {
            lastAutoSearchRef.current = autoKey;
            void fetchDialogs({ connectionId: selectedConnectionId, append: false, queryText: trimmed, exact: true });
        }, 650);
        return () => window.clearTimeout(timer);
    }, [
        open,
        overviewLoaded,
        activeTab,
        selectedAccount,
        selectedConnectionId,
        syncingBatch,
        loadingDialogs,
        backgroundLoading,
        searchQuery,
        serverQuery,
        dialogs,
        fetchDialogs,
    ]);

    function changeSearch(value: string) {
        setSearchQuery(value);
        lastAutoSearchRef.current = null;
        if (inFlightQueryRef.current) cancelPendingDialogsFetch();
        if (serverQuery && !restoreBase()) {
            setDialogs([]);
            setServerQuery('');
            setDialogsHasMore(false);
        }
        setError(null);
        setNotice(null);
    }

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

    function toggleSavedSelection(chatId: string) {
        setSelectedSavedIds((prev) => {
            const next = new Set(prev);
            if (next.has(chatId)) next.delete(chatId);
            else next.add(chatId);
            return next;
        });
    }

    const syncLimitFa = syncLimit ? syncLimit.toLocaleString('fa-IR') : '—';
    const syncLimitEn = syncLimit ?? '—';

    function batchSyncLabel(count: number, includeAdd: boolean): string {
        if (hasPlaylist) {
            return allHistory
                ? t(`Sync all to playlist (${count})`, `همگام‌سازی همه در لیست پخش (${count})`)
                : t(`Sync ${syncLimitEn} to playlist (${count})`, `همگام‌سازی ${syncLimitFa} در لیست پخش (${count})`);
        }
        if (includeAdd) {
            return allHistory
                ? t(`Add & sync all (${count})`, `افزودن و همگام‌سازی همه (${count})`)
                : t(`Add & sync ${syncLimitEn} (${count})`, `افزودن و همگام‌سازی ${syncLimitFa} (${count})`);
        }
        return allHistory
            ? t(`Sync all (${count})`, `همگام‌سازی همه (${count})`)
            : t(`Sync ${syncLimitEn} (${count})`, `همگام‌سازی ${syncLimitFa} (${count})`);
    }

    async function syncSources(targets: SyncTarget[], options?: { preferSelected?: boolean }) {
        if (!targets.length || syncAbortRef.current || syncLimit === undefined || playlistInvalid) return;
        const limit = syncLimit;
        cancelPendingDialogsFetch();
        const controller = new AbortController();
        syncAbortRef.current = controller;
        setSyncingBatch(true);
        setError(null);
        setRetryRequest(null);
        setNotice(null);
        let insertedTotal = 0;
        let relinkedTotal = 0;
        let playlistAddedTotal = 0;
        let createdPlaylist = false;
        let savedAnyPage = false;
        let succeeded = 0;
        const failed: string[] = [];
        const pending: SyncTarget[] = [];
        const finished = new Set<string>();
        const finishedSavedIds = new Set<string>();
        try {
            let resolvedPlaylistId = playlistTarget && playlistTarget !== '__new__' ? playlistTarget : null;
            let resolvedPlaylistName = resolvedPlaylistId
                ? (playlists.find((pl) => pl.id === resolvedPlaylistId)?.name ?? null)
                : null;

            if (playlistTarget === '__new__') {
                try {
                    const created = await mutate<SyncPlaylistOption>(
                        '/media/playlists',
                        'POST',
                        {
                            name: newPlaylistName.trim(),
                            kind: 'manual',
                            visibility: 'private',
                        },
                        controller.signal,
                    );
                    resolvedPlaylistId = created.id;
                    resolvedPlaylistName = created.name;
                    createdPlaylist = true;
                    setPlaylists((prev) => [created, ...prev.filter((pl) => pl.id !== created.id)]);
                    setPlaylistTarget(created.id);
                    setNewPlaylistName('');
                } catch (err) {
                    if (syncAbortRef.current !== controller) return;
                    setError(connectionError(err, locale));
                    setRetryRequest({ targets, preferSelected: options?.preferSelected });
                    return;
                }
            }

            for (const [index, item] of targets.entries()) {
                const idle = new AbortController();
                const signal = AbortSignal.any([controller.signal, idle.signal]);
                let idleTimer: number | undefined;
                let saved: SyncProgress['saved'];
                const progress = (phase: SyncProgress['phase']) => {
                    if (signal.aborted) return;
                    window.clearTimeout(idleTimer);
                    idleTimer = window.setTimeout(
                        () => idle.abort(new DOMException('Sync timed out', 'TimeoutError')),
                        90_000,
                    );
                    if (phase.stage === 'page_saved') {
                        saved = phase;
                        savedAnyPage = true;
                    }
                    setSyncProgress({ completed: succeeded, total: targets.length, title: item.title, phase, saved });
                };
                progress({ stage: 'preparing' });
                try {
                    const source = 'id' in item ? item : syncedChatsByExternalId.get(item.external_chat_id);
                    const resolved = resolveSyncSessionId({
                        sourceSessionId: source?.session_id,
                        selectedConnectionId,
                        authorizedConnectionIds,
                        preferSelected: options?.preferSelected || !('id' in item),
                    });
                    if (!resolved.sessionId) {
                        failed.push(
                            t(
                                `${item.title} has no authorized Telegram connection available.`,
                                `هیچ اتصال تلگرام مجاز و فعالی برای «${item.title}» در دسترس نیست.`,
                            ),
                        );
                        continue;
                    }
                    const sessionId = resolved.sessionId;
                    const chat =
                        source ??
                        (await mutate<MediaChatItem>(
                            '/media/chats',
                            'POST',
                            {
                                session_id: Number(sessionId),
                                peer_kind: mapChatKindForMedia(item.peer_kind),
                                external_chat_id: item.external_chat_id,
                                title: item.title,
                                username: item.username ?? undefined,
                            },
                            signal,
                        ));
                    const sync = () =>
                        syncTelegramChat(chat.id, sessionId, limit, signal, progress, resolvedPlaylistId);
                    const result = await sync().catch(async (err) => {
                        if (!connectionBusy(err) || signal.aborted || saved) throw err;
                        progress({ stage: 'retrying' });
                        await new Promise((resolve) => window.setTimeout(resolve, 1200));
                        signal.throwIfAborted();
                        return sync();
                    });
                    insertedTotal += result.inserted;
                    relinkedTotal += result.relinked ?? 0;
                    playlistAddedTotal += result.playlist_added ?? 0;
                    succeeded++;
                    finished.add(dialogKey(item));
                    if ('id' in item) finishedSavedIds.add(item.id);
                } catch (err) {
                    if (syncAbortRef.current !== controller) return;
                    if (saved && limit === null) {
                        failed.push(
                            t(
                                `${item.title} · ${saved.total_tracks} tracks saved. Run All tracks again to resume.`,
                                `${item.title} · ${saved.total_tracks} آهنگ در کتابخانه است. برای ادامه، «همهٔ آهنگ‌ها» را دوباره اجرا کنید.`,
                            ),
                        );
                    }
                    if (controller.signal.aborted) {
                        failed.push(
                            t(
                                'Stopped waiting. Saved tracks are kept. The current page may still finish.',
                                'انتظار متوقف شد. آهنگ‌های ذخیره‌شده باقی می‌مانند. ممکن است ذخیرهٔ صفحهٔ فعلی هنوز ادامه داشته باشد.',
                            ),
                        );
                        break;
                    }
                    failed.push(`${item.title} — ${connectionError(signal.aborted ? signal.reason : err, locale)}`);
                    pending.push(item);
                    if (
                        !(err instanceof RequestError) ||
                        [429, 502, 503, 504].includes(err.status) ||
                        connectionBusy(err)
                    ) {
                        const remaining = targets.slice(index + 1);
                        if (remaining.length) {
                            pending.push(...remaining);
                            failed.push(
                                t(
                                    `${remaining.length} sources were not started.`,
                                    `${remaining.length} منبع دیگر شروع نشد.`,
                                ),
                            );
                        }
                        break;
                    }
                } finally {
                    window.clearTimeout(idleTimer);
                }
            }
            if (syncAbortRef.current !== controller) return;
            setSelectedByKey((prev) => new Map([...prev].filter(([key]) => !finished.has(key))));
            if (finishedSavedIds.size > 0) {
                setSelectedSavedIds((prev) => new Set([...prev].filter((id) => !finishedSavedIds.has(id))));
            }
            if (succeeded || savedAnyPage || createdPlaylist) void onSynced();
            if (succeeded) {
                const relinkedEn = relinkedTotal > 0 ? ` · ${relinkedTotal} updated for current connection` : '';
                const relinkedFa = relinkedTotal > 0 ? ` · ${relinkedTotal} قطعه به اتصال فعلی منتقل شد` : '';
                setNotice(
                    resolvedPlaylistId
                        ? t(
                              `Synced ${succeeded} source(s) · ${insertedTotal} new tracks${relinkedEn} · ${playlistAddedTotal} added to "${resolvedPlaylistName ?? 'playlist'}"`,
                              `${succeeded} منبع همگام‌سازی شد · ${insertedTotal} قطعه جدید${relinkedFa} · ${playlistAddedTotal} مورد به «${resolvedPlaylistName ?? 'لیست پخش'}» اضافه شد`,
                          )
                        : t(
                              `Synced ${succeeded} source(s) · ${insertedTotal} new tracks${relinkedEn}`,
                              `${succeeded} منبع همگام‌سازی شد · ${insertedTotal} قطعه جدید${relinkedFa}`,
                          ),
                );
            }
            if (failed.length) {
                setError(failed.join(' · '));
                setRetryRequest({ targets: pending, preferSelected: options?.preferSelected });
            }
            void loadOverview();
        } finally {
            if (syncAbortRef.current === controller) {
                syncAbortRef.current = null;
                setSyncProgress(null);
                setSyncingBatch(false);
            }
        }
    }

    async function handleImportToFiles(doc: IndexedDocumentItem) {
        if (syncingBatch || importingDocId) return;
        setRetryRequest(null);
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
            ref={setDialogRef}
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
            className="m-auto w-[min(42rem,calc(100vw-1rem))] max-h-[92dvh] overflow-hidden rounded-2xl border border-border/80 bg-card p-0 text-foreground shadow-2xl open:flex open:flex-col backdrop:bg-black/45"
        >
            <header className="flex shrink-0 items-center justify-between gap-2 border-b bg-card px-3 py-2.5 sm:px-5">
                <div className="flex min-w-0 flex-1 items-center gap-2">
                    <IconBadge icon={Radio} tone="sky" size="sm" />
                    <div className="min-w-0">
                        <h2 id="telegram-sync-modal-title" className="truncate text-sm font-semibold sm:text-base">
                            {t('Sync from Telegram', 'همگام‌سازی از تلگرام')}
                        </h2>
                        {authorizedConnections.length === 1 && (
                            <p className="truncate text-xs text-muted-foreground" dir="auto">
                                {authorizedConnections[0].label || `Telegram #${authorizedConnections[0].id}`}
                            </p>
                        )}
                    </div>
                </div>
                <div className="flex items-center gap-2">
                    {authorizedConnections.length > 1 ? (
                        <AppSelect
                            aria-label={t('Telegram connection', 'اتصال تلگرام')}
                            container={dialogContainer}
                            size="sm"
                            className="h-8 w-32 sm:w-44 text-xs font-medium"
                            value={selectedConnectionId}
                            disabled={syncingBatch}
                            onValueChange={(nextId) => {
                                cancelPendingDialogsFetch();
                                autoLoadedConnectionRef.current = null;
                                lastAutoSearchRef.current = null;
                                setSelectedConnectionId(nextId);
                                setRetryRequest(null);
                                setDialogs([]);
                                setSelectedByKey(new Map());
                                setDialogsHasMore(false);
                                setAutoLoadPaused(false);
                                setBackgroundLoading(false);
                                setServerQuery('');
                                setSearchQuery('');
                                setError(null);
                                setNotice(null);
                            }}
                            options={authorizedConnections.map((conn) => ({
                                value: conn.id,
                                label: conn.label || `Telegram #${conn.id}`,
                            }))}
                        />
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

            {overviewLoaded && authorizedConnections.length > 0 && (
                <fieldset
                    disabled={syncingBatch}
                    className="min-w-0 shrink-0 space-y-2 border-b bg-muted/20 px-3 py-2.5 sm:px-5"
                >
                    <legend className="sr-only">{t('Tracks per source', 'تعداد آهنگ از هر منبع')}</legend>
                    <div className="flex flex-wrap items-center gap-2">
                        <div className="inline-flex gap-0.5 rounded-lg border bg-background p-0.5">
                            <Button
                                type="button"
                                size="sm"
                                className="h-7 px-2.5 text-xs"
                                variant={allHistory ? 'default' : 'ghost'}
                                aria-pressed={allHistory}
                                data-sync-scope="all"
                                onClick={() => setAllHistory(true)}
                            >
                                {t('All tracks', 'همهٔ آهنگ‌ها')}
                            </Button>
                            <Button
                                type="button"
                                size="sm"
                                className="h-7 px-2.5 text-xs"
                                variant={!allHistory ? 'default' : 'ghost'}
                                aria-pressed={!allHistory}
                                data-sync-scope="limit"
                                onClick={() => setAllHistory(false)}
                            >
                                {t('Latest tracks', 'تعداد دلخواه')}
                            </Button>
                        </div>
                        {!allHistory && (
                            <Input
                                type="text"
                                inputMode="numeric"
                                autoComplete="off"
                                dir="ltr"
                                className="h-8 w-24 bg-background px-2 text-center tabular-nums"
                                aria-label={t('Latest tracks per channel or chat', 'تعداد آهنگ آخر هر کانال یا چت')}
                                aria-invalid={syncLimit === undefined}
                                aria-describedby="music-sync-range"
                                value={countInput}
                                onChange={(event) => setCountInput(event.target.value)}
                            />
                        )}
                    </div>
                    <p
                        id="music-sync-range"
                        className={
                            syncLimit === undefined ? 'text-xs text-danger-text' : 'text-xs text-muted-foreground'
                        }
                    >
                        {syncLimit === undefined
                            ? t(
                                  'Enter a whole number from 1 to 2,147,483,647.',
                                  'یک عدد صحیح از ۱ تا ۲٬۱۴۷٬۴۸۳٬۶۴۷ وارد کنید.',
                              )
                            : syncLimit === null
                              ? t(
                                    'Sync back to the first available track in each channel or chat. Run again to resume after an interruption.',
                                    'همهٔ آهنگ‌های در دسترس تا ابتدای هر کانال یا چت. بعد از قطعی، با اجرای دوباره از آخرین بخش ذخیره‌شده ادامه دهید.',
                                )
                              : t(
                                    `The latest ${syncLimit} tracks from each channel or chat.`,
                                    `آخرین ${syncLimit.toLocaleString('fa-IR')} آهنگ از هر کانال یا چت.`,
                                )}
                    </p>
                    <div className="flex flex-wrap items-center gap-2 pt-0.5">
                        <label
                            htmlFor="music-sync-playlist"
                            className="shrink-0 text-xs font-medium text-muted-foreground"
                        >
                            {t('Sync to playlist', 'همگام‌سازی در لیست پخش')}
                        </label>
                        <AppSelect
                            id="music-sync-playlist"
                            data-sync-playlist-select
                            aria-label={t('Sync to playlist', 'همگام‌سازی در لیست پخش')}
                            container={dialogContainer}
                            size="sm"
                            className="h-8 min-w-0 max-w-full flex-1 text-xs font-medium"
                            value={playlistTarget}
                            onValueChange={(nextValue) => setPlaylistTarget(nextValue)}
                            options={[
                                { value: '', label: t('Library only (no playlist)', 'فقط کتابخانه (بدون لیست پخش)') },
                                { value: '__new__', label: t('+ Create new playlist…', '+ ساخت لیست پخش جدید…') },
                                ...playlists.map((pl) => ({
                                    value: pl.id,
                                    label: `${pl.name} (${pl.track_count})`,
                                })),
                            ]}
                        />
                        {playlistTarget === '__new__' && (
                            <Input
                                type="text"
                                data-sync-new-playlist-name
                                maxLength={120}
                                value={newPlaylistName}
                                onChange={(event) => setNewPlaylistName(event.target.value)}
                                placeholder={t('New playlist name…', 'نام لیست پخش جدید…')}
                                aria-label={t('New playlist name', 'نام لیست پخش جدید')}
                                aria-invalid={playlistInvalid}
                                className="h-8 w-full min-w-0 bg-background text-xs sm:w-48"
                            />
                        )}
                    </div>
                    {playlistInvalid && (
                        <p className="text-xs text-danger-text">
                            {t('Enter a name for the new playlist.', 'نام لیست پخش جدید را وارد کنید.')}
                        </p>
                    )}
                </fieldset>
            )}
            {error && (
                <div
                    role="alert"
                    className="mx-3 mt-2 flex max-h-[24dvh] shrink-0 items-start gap-2 overflow-y-auto rounded-xl border border-destructive/40 bg-destructive/10 px-3 py-2 text-xs text-danger-text sm:mx-5"
                >
                    <p className="min-w-0 flex-1 break-words leading-5">{error}</p>
                    {retryRequest && retryRequest.targets.length > 0 && (
                        <Button
                            type="button"
                            size="sm"
                            variant="outline"
                            loading={syncingBatch}
                            disabled={syncLimit === undefined || playlistInvalid}
                            onClick={() =>
                                void syncSources(retryRequest.targets, {
                                    preferSelected: retryRequest.preferSelected,
                                })
                            }
                        >
                            {t('Retry', 'تلاش دوباره')}
                        </Button>
                    )}
                    <Button
                        type="button"
                        size="icon"
                        variant="ghost"
                        className="size-6 shrink-0"
                        aria-label={t('Dismiss error', 'بستن پیام خطا')}
                        onClick={() => setError(null)}
                    >
                        <X className="size-3.5" aria-hidden="true" />
                    </Button>
                </div>
            )}
            <div className="min-h-0 min-w-0 flex-1 overflow-y-auto px-3 py-3 sm:px-5">
                {overviewError ? (
                    <div role="alert" className="space-y-2 text-sm text-danger-text">
                        <p>{overviewError}</p>
                        <Button size="sm" variant="outline" onClick={() => setOverviewAttempt((n) => n + 1)}>
                            {t('Retry', 'تلاش دوباره')}
                        </Button>
                    </div>
                ) : !overviewLoaded ? (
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
                                className="grid min-w-0 flex-1 grid-cols-2 items-center gap-1 rounded-xl bg-muted/55 p-1"
                            >
                                <Button
                                    type="button"
                                    size="sm"
                                    variant={activeTab === 'browse' ? 'secondary' : 'ghost'}
                                    aria-pressed={activeTab === 'browse'}
                                    className="h-8 min-w-0 gap-1 px-1 text-xs sm:px-2"
                                    onClick={() => setActiveTab('browse')}
                                >
                                    <CheckSquare
                                        className={`hidden size-3.5 sm:block ${iconToneClass('sky')}`}
                                        aria-hidden="true"
                                    />
                                    {t('Channels & chats', 'کانال‌ها و چت‌ها')}
                                    <Badge variant="outline" className="hidden tabular-nums sm:inline-flex">
                                        {dialogs.length}
                                    </Badge>
                                </Button>
                                <Button
                                    type="button"
                                    size="sm"
                                    variant={activeTab === 'sources' ? 'secondary' : 'ghost'}
                                    aria-pressed={activeTab === 'sources'}
                                    className="h-8 min-w-0 gap-1 px-1 text-xs sm:px-2"
                                    onClick={() => {
                                        if (loadingDialogs) {
                                            cancelPendingDialogsFetch();
                                            autoLoadedConnectionRef.current = null;
                                        }
                                        setError(null);
                                        setActiveTab('sources');
                                    }}
                                >
                                    <ListChecks
                                        className={`hidden size-3.5 sm:block ${iconToneClass('emerald')}`}
                                        aria-hidden="true"
                                    />
                                    {t('Synced sources', 'منابع متصل‌شده')}
                                    <Badge variant="outline" className="hidden tabular-nums sm:inline-flex">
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
                                        setAutoLoadPaused(false);
                                        void fetchDialogs({
                                            connectionId: selectedConnectionId,
                                            append: false,
                                            queryText: searchQuery,
                                        });
                                    }}
                                >
                                    <RefreshCw
                                        className={`size-3.5 ${loadingDialogs ? 'animate-spin' : ''}`}
                                        aria-hidden="true"
                                    />
                                    <span className="hidden sm:inline">{t('Refresh', 'تازه‌سازی')}</span>
                                </Button>
                            )}
                        </div>

                        {waiting && (
                            <p role="status" className="text-xs text-muted-foreground">
                                {t('Telegram is busy. Retrying…', 'اتصال تلگرام مشغول است. در حال تلاش دوباره…')}
                            </p>
                        )}
                        {notice && (
                            <p
                                role="status"
                                className="rounded-xl border border-emerald-500/25 bg-emerald-500/10 px-3 py-2 text-xs text-emerald-800 dark:text-emerald-200"
                            >
                                {notice}
                            </p>
                        )}
                        {loadingDialogs && !backgroundLoading && !waiting && elapsed >= 3 && (
                            <p className="flex items-center justify-between gap-2 text-xs text-muted-foreground">
                                {t('Waiting for Telegram to return the list…', 'در انتظار دریافت فهرست از تلگرام…')}
                                <span dir="ltr" className="tabular-nums">
                                    {elapsedLabel(elapsed)}
                                </span>
                                <Button type="button" variant="outline" size="sm" onClick={cancelPendingDialogsFetch}>
                                    {t('Stop waiting', 'توقف انتظار')}
                                </Button>
                            </p>
                        )}

                        {activeTab === 'browse' ? (
                            <>
                                <form
                                    className="flex flex-wrap items-center gap-2"
                                    onSubmit={(event) => {
                                        event.preventDefault();
                                        if (loadingDialogs || syncingBatch) return;
                                        lastAutoSearchRef.current = `${selectedConnectionId}:${searchQuery.trim()}`;
                                        void fetchDialogs({
                                            connectionId: selectedConnectionId,
                                            append: false,
                                            queryText: searchQuery,
                                        });
                                    }}
                                >
                                    <div className="relative min-w-0 flex-1">
                                        <Search
                                            className="pointer-events-none absolute top-1/2 start-3 size-3.5 -translate-y-1/2 text-primary"
                                            aria-hidden="true"
                                        />
                                        <Input
                                            type="search"
                                            value={searchQuery}
                                            disabled={syncingBatch}
                                            onChange={(event) => changeSearch(event.target.value)}
                                            placeholder={t('Name, @username or link', 'نام، شناسه یا لینک کانال')}
                                            aria-label={t('Search Telegram dialogs', 'جست‌وجوی گفت‌وگوهای تلگرام')}
                                            className="h-9 ps-9 text-xs"
                                        />
                                    </div>
                                    <Button
                                        aria-label={t('Search Telegram', 'جست‌وجو در تلگرام')}
                                        type="submit"
                                        size="sm"
                                        variant="secondary"
                                        disabled={loadingDialogs || syncingBatch}
                                    >
                                        <Search className="size-3.5" aria-hidden="true" />
                                        <span className="hidden sm:inline">
                                            {t('Search Telegram', 'جست‌وجو در تلگرام')}
                                        </span>
                                        <span className="sm:hidden">{t('Search', 'جست‌وجو')}</span>
                                    </Button>
                                </form>

                                <div
                                    className="grid grid-cols-4 gap-1 sm:flex"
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
                                            className="h-8 min-w-0 gap-1 px-1 text-xs sm:px-2"
                                            onClick={() => setKindFilter(id)}
                                        >
                                            <FilterIcon
                                                className={`hidden size-3 sm:block ${iconToneClass(tone)}`}
                                                aria-hidden="true"
                                            />
                                            {label}
                                            <span className="hidden text-[11px] tabular-nums text-muted-foreground min-[370px]:inline">
                                                {total}
                                            </span>
                                        </Button>
                                    ))}
                                </div>

                                {filteredDialogs.length > 0 && (
                                    <div className="flex flex-wrap items-center justify-between gap-1 text-xs">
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
                                    <div className="space-y-3 rounded-xl border border-dashed border-border/80 bg-muted/15 p-4 text-center text-xs wrap-anywhere text-muted-foreground">
                                        <p>
                                            {searchQuery.trim()
                                                ? dialogsHasMore && !autoLoadPaused && !serverQuery
                                                    ? t(
                                                          `No match in the first ${dialogs.length} chats yet — still loading more automatically…`,
                                                          `در ${dialogs.length} مورد دریافت‌شده پیدا نشد — بارگذاری بقیه کانال‌ها به‌صورت خودکار ادامه دارد…`,
                                                      )
                                                    : t(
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
                                                    });
                                                }}
                                            >
                                                <Search className="size-3.5" aria-hidden="true" />
                                                {t('Search all Telegram dialogs', 'جست‌وجو در کل تلگرام')}
                                            </Button>
                                        )}
                                        {dialogsHasMore &&
                                        !serverQuery &&
                                        (backgroundLoading ||
                                            (!autoLoadPaused && dialogs.length < MAX_AUTO_LOAD_DIALOGS)) ? (
                                            <div className="flex flex-wrap items-center justify-center gap-2 rounded-lg border border-border/70 bg-background/80 px-3 py-1.5 text-xs text-muted-foreground">
                                                <RefreshCw
                                                    className="size-3.5 animate-spin text-primary"
                                                    aria-hidden="true"
                                                />
                                                <span>
                                                    {t(
                                                        `Loading remaining channels automatically… (${dialogs.length} loaded)`,
                                                        `در حال بارگذاری خودکار بقیه کانال‌ها… (${dialogs.length} مورد)`,
                                                    )}
                                                </span>
                                                <Button
                                                    type="button"
                                                    size="sm"
                                                    variant="ghost"
                                                    data-sync-pause-autoload
                                                    className="h-6 px-2 text-xs"
                                                    onClick={() => {
                                                        setAutoLoadPaused(true);
                                                        if (
                                                            baseDialogsRef.current?.connectionId ===
                                                            selectedConnectionId
                                                        )
                                                            baseDialogsRef.current.paused = true;
                                                        if (backgroundLoading) cancelPendingDialogsFetch();
                                                    }}
                                                >
                                                    {t('Pause', 'توقف')}
                                                </Button>
                                            </div>
                                        ) : dialogsHasMore ? (
                                            <Button
                                                type="button"
                                                size="sm"
                                                variant="outline"
                                                disabled={loadingDialogs || syncingBatch}
                                                onClick={() => {
                                                    setAutoLoadPaused(false);
                                                    void fetchDialogs({
                                                        connectionId: selectedConnectionId,
                                                        append: true,
                                                        queryText: serverQuery,
                                                    });
                                                }}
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
                                        ) : null}
                                    </div>
                                ) : (
                                    <div className="space-y-1.5">
                                        {filteredDialogs.map((dialog) => {
                                            const key = dialogKey(dialog);
                                            const checked = selectedByKey.has(key);
                                            const visual = dialogVisual(dialog.peer_kind, t);
                                            const existing = syncedChatsByExternalId.get(dialog.external_chat_id);
                                            const otherAccountChat = existing
                                                ? undefined
                                                : otherAccountChatsByExternalId.get(dialog.external_chat_id);
                                            return (
                                                <label
                                                    key={key}
                                                    className={
                                                        'flex min-w-0 cursor-pointer items-center gap-2.5 rounded-lg border px-2.5 py-2 transition-colors select-none ' +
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
                                                        <div className="truncate text-xs font-semibold sm:text-sm">
                                                            <bdi>{dialog.title}</bdi>
                                                        </div>
                                                        <div className="flex flex-wrap items-center gap-1.5 text-[11px] text-muted-foreground">
                                                            <span>{visual.label}</span>
                                                            {dialog.username && (
                                                                <span className="truncate" dir="ltr">
                                                                    @{dialog.username}
                                                                </span>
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
                                                    {!existing && otherAccountChat && (
                                                        <Badge
                                                            variant="secondary"
                                                            className="shrink-0 border-amber-500/30 bg-amber-500/12 text-[11px] text-amber-800 dark:text-amber-300"
                                                        >
                                                            {t(
                                                                `Other connection · ${otherAccountChat.synced_track_count}`,
                                                                `روی اتصال دیگر · ${otherAccountChat.synced_track_count} قطعه`,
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
                                                        });
                                                    }}
                                                >
                                                    <Search className="size-3.5" aria-hidden="true" />
                                                    {t('Search all Telegram dialogs', 'جست‌وجو در کل تلگرام')}
                                                </Button>
                                            </div>
                                        )}
                                        {dialogsHasMore &&
                                        !serverQuery &&
                                        (backgroundLoading ||
                                            (!autoLoadPaused && dialogs.length < MAX_AUTO_LOAD_DIALOGS)) ? (
                                            <div className="flex flex-wrap items-center justify-center gap-2 rounded-lg border border-border/70 bg-muted/20 px-3 py-1.5 text-xs text-muted-foreground">
                                                <RefreshCw
                                                    className="size-3.5 animate-spin text-primary"
                                                    aria-hidden="true"
                                                />
                                                <span>
                                                    {t(
                                                        `Loading remaining channels automatically… (${dialogs.length} loaded)`,
                                                        `در حال بارگذاری خودکار بقیه کانال‌ها… (${dialogs.length} مورد)`,
                                                    )}
                                                </span>
                                                <Button
                                                    type="button"
                                                    size="sm"
                                                    variant="ghost"
                                                    data-sync-pause-autoload
                                                    className="h-6 px-2 text-xs"
                                                    onClick={() => {
                                                        setAutoLoadPaused(true);
                                                        if (
                                                            baseDialogsRef.current?.connectionId ===
                                                            selectedConnectionId
                                                        )
                                                            baseDialogsRef.current.paused = true;
                                                        if (backgroundLoading) cancelPendingDialogsFetch();
                                                    }}
                                                >
                                                    {t('Pause', 'توقف')}
                                                </Button>
                                            </div>
                                        ) : dialogsHasMore ? (
                                            <div className="flex flex-wrap items-center justify-center gap-2 pt-1">
                                                <Button
                                                    type="button"
                                                    size="sm"
                                                    variant="outline"
                                                    disabled={loadingDialogs || syncingBatch}
                                                    onClick={() => {
                                                        setAutoLoadPaused(false);
                                                        void fetchDialogs({
                                                            connectionId: selectedConnectionId,
                                                            append: true,
                                                            queryText: serverQuery,
                                                        });
                                                    }}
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
                                        ) : null}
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
                                        <div className="flex flex-wrap items-center justify-between gap-2">
                                            <p className="text-xs text-muted-foreground">
                                                {t(`${chats.length} saved sources`, `${chats.length} منبع ذخیره‌شده`)}
                                                {selectedSavedChats.length > 0
                                                    ? ` · ${t(`${selectedSavedChats.length} selected`, `${selectedSavedChats.length} انتخاب‌شده`)}`
                                                    : ''}
                                            </p>
                                            <Button
                                                type="button"
                                                size="sm"
                                                variant="outline"
                                                disabled={
                                                    syncingBatch ||
                                                    syncLimit === undefined ||
                                                    playlistInvalid ||
                                                    authorizedConnections.length === 0
                                                }
                                                onClick={() => void syncSources(chats)}
                                            >
                                                <RefreshCw
                                                    className={`size-3.5 ${syncingBatch ? 'animate-spin' : ''}`}
                                                    aria-hidden="true"
                                                />
                                                {hasPlaylist
                                                    ? allHistory
                                                        ? t('Sync all to playlist', 'همگام‌سازی همه در لیست پخش')
                                                        : t(
                                                              `Sync all (${syncLimitEn}) to playlist`,
                                                              `همگام‌سازی همه (${syncLimitFa}) در لیست پخش`,
                                                          )
                                                    : allHistory
                                                      ? t('Sync all (all tracks)', 'همگام‌سازی همه (همهٔ آهنگ‌ها)')
                                                      : t(
                                                            `Sync all (${syncLimitEn} each)`,
                                                            `همگام‌سازی همه (${syncLimitFa} تا)`,
                                                        )}
                                            </Button>
                                        </div>
                                        <div className="divide-y rounded-xl border border-border/75 bg-background/60">
                                            {chats.map((chat) => {
                                                const visual = dialogVisual(chat.peer_kind, t);
                                                const checked = selectedSavedIds.has(chat.id);
                                                const originalConn = chat.session_id
                                                    ? (connectionsById.get(chat.session_id) ?? null)
                                                    : null;
                                                const originalUnavailable = Boolean(chat.session_id && !originalConn);
                                                const canSwitchToSelected = Boolean(
                                                    authorizedConnections.length > 1 &&
                                                    originalConn &&
                                                    chat.session_id !== selectedConnectionId &&
                                                    selectedConnectionLabel,
                                                );
                                                return (
                                                    <div
                                                        key={chat.id}
                                                        className={
                                                            'flex flex-wrap items-center justify-between gap-2.5 px-3 py-2.5 text-xs ' +
                                                            (checked ? 'bg-primary/[0.06] dark:bg-primary/[0.12]' : '')
                                                        }
                                                    >
                                                        <label className="flex min-w-0 flex-1 cursor-pointer items-center gap-2.5 select-none">
                                                            <input
                                                                type="checkbox"
                                                                checked={checked}
                                                                disabled={syncingBatch}
                                                                onChange={() => toggleSavedSelection(chat.id)}
                                                                aria-label={t(
                                                                    `Select ${chat.title}`,
                                                                    `انتخاب ${chat.title}`,
                                                                )}
                                                                className="size-4 shrink-0 rounded border-input accent-primary focus-visible:outline-2 focus-visible:outline-ring"
                                                            />
                                                            <IconBadge
                                                                icon={visual.icon}
                                                                tone={visual.tone}
                                                                size="sm"
                                                            />
                                                            <div className="min-w-0 space-y-0.5">
                                                                <div className="truncate font-semibold">
                                                                    <bdi>{chat.title}</bdi>
                                                                </div>
                                                                <div className="text-muted-foreground">
                                                                    {visual.label} ·{' '}
                                                                    {t(
                                                                        `${chat.synced_track_count} tracks`,
                                                                        `${chat.synced_track_count} قطعه`,
                                                                    )}
                                                                    {authorizedConnections.length > 1 &&
                                                                        originalConn && (
                                                                            <>
                                                                                {' · '}
                                                                                <bdi>
                                                                                    {originalConn.label ||
                                                                                        `Telegram #${originalConn.id}`}
                                                                                </bdi>
                                                                            </>
                                                                        )}
                                                                </div>
                                                                {originalUnavailable && selectedConnectionLabel && (
                                                                    <p
                                                                        data-source-switch-notice={chat.id}
                                                                        className="text-amber-700 dark:text-amber-300"
                                                                    >
                                                                        {t(
                                                                            `Original connection unavailable · will sync with "${selectedConnectionLabel}"`,
                                                                            `اتصال قبلی در دسترس نیست · انتقال به «${selectedConnectionLabel}»`,
                                                                        )}
                                                                    </p>
                                                                )}
                                                                <p className="text-muted-foreground">
                                                                    {chat.last_synced_at_unix
                                                                        ? new Date(
                                                                              Number(chat.last_synced_at_unix) * 1000,
                                                                          ).toLocaleString(
                                                                              locale === 'fa' ? 'fa-IR' : 'en',
                                                                              {
                                                                                  dateStyle: 'short',
                                                                                  timeStyle: 'short',
                                                                              },
                                                                          )
                                                                        : t('Not synced yet', 'هنوز همگام نشده')}
                                                                </p>
                                                                {chat.history_in_progress && !allHistory && (
                                                                    <p className="text-muted-foreground">
                                                                        {t(
                                                                            'Paused. Choose All tracks to resume.',
                                                                            'برای ادامهٔ همگام‌سازی نیمه‌تمام، «همهٔ آهنگ‌ها» را انتخاب کنید.',
                                                                        )}
                                                                    </p>
                                                                )}
                                                            </div>
                                                        </label>
                                                        <div className="flex flex-wrap items-center gap-1.5">
                                                            {canSwitchToSelected && selectedConnectionLabel && (
                                                                <Button
                                                                    type="button"
                                                                    size="sm"
                                                                    variant="ghost"
                                                                    data-switch-sync-source={chat.id}
                                                                    disabled={
                                                                        syncingBatch ||
                                                                        syncLimit === undefined ||
                                                                        playlistInvalid
                                                                    }
                                                                    onClick={() =>
                                                                        void syncSources([chat], {
                                                                            preferSelected: true,
                                                                        })
                                                                    }
                                                                >
                                                                    {t(
                                                                        `Use ${selectedConnectionLabel}`,
                                                                        `انتقال به «${selectedConnectionLabel}»`,
                                                                    )}
                                                                </Button>
                                                            )}
                                                            <Button
                                                                type="button"
                                                                size="sm"
                                                                variant="outline"
                                                                data-switch-sync-source={
                                                                    originalUnavailable && selectedConnectionLabel
                                                                        ? chat.id
                                                                        : undefined
                                                                }
                                                                disabled={
                                                                    syncingBatch ||
                                                                    syncLimit === undefined ||
                                                                    playlistInvalid ||
                                                                    authorizedConnections.length === 0
                                                                }
                                                                onClick={() => void syncSources([chat])}
                                                            >
                                                                <RefreshCw className="size-3.5" aria-hidden="true" />
                                                                {originalUnavailable && selectedConnectionLabel
                                                                    ? hasPlaylist
                                                                        ? allHistory
                                                                            ? t(
                                                                                  'Switch & sync to playlist',
                                                                                  'انتقال و همگام‌سازی در لیست پخش',
                                                                              )
                                                                            : t(
                                                                                  `Switch & sync ${syncLimitEn} to playlist`,
                                                                                  `انتقال و همگام‌سازی ${syncLimitFa} در لیست پخش`,
                                                                              )
                                                                        : allHistory
                                                                          ? t('Switch & sync', 'انتقال و همگام‌سازی')
                                                                          : t(
                                                                                `Switch & sync ${syncLimitEn}`,
                                                                                `انتقال و همگام‌سازی ${syncLimitFa}`,
                                                                            )
                                                                    : allHistory && chat.history_in_progress
                                                                      ? hasPlaylist
                                                                          ? t('Resume to playlist', 'ادامه در لیست پخش')
                                                                          : t('Resume all', 'ادامهٔ همگام‌سازی')
                                                                      : hasPlaylist
                                                                        ? allHistory
                                                                            ? t(
                                                                                  'Sync all to playlist',
                                                                                  'همگام‌سازی همه در لیست پخش',
                                                                              )
                                                                            : t(
                                                                                  `Sync ${syncLimitEn} to playlist`,
                                                                                  `همگام‌سازی ${syncLimitFa} در لیست پخش`,
                                                                              )
                                                                        : allHistory
                                                                          ? t('Sync all', 'همگام‌سازی همه')
                                                                          : t(
                                                                                `Sync ${syncLimitEn}`,
                                                                                `همگام‌سازی ${syncLimitFa}`,
                                                                            )}
                                                            </Button>
                                                        </div>
                                                    </div>
                                                );
                                            })}
                                        </div>
                                    </>
                                )}

                                <details
                                    open={documentsOpen}
                                    onToggle={(e) => setDocumentsOpen(e.currentTarget.open)}
                                    className="rounded-xl border border-border/75 bg-muted/15 p-3 text-xs"
                                >
                                    <summary className="cursor-pointer font-medium">
                                        {t('Indexed chat documents', 'اسناد فهرست‌شده تلگرام')}
                                    </summary>
                                    <div className="mt-2.5 divide-y rounded-lg border border-border/70 bg-card">
                                        {documents === null && !error && (
                                            <p role="status" className="p-2 text-muted-foreground">
                                                {t('Loading documents…', 'در حال دریافت اسناد…')}
                                            </p>
                                        )}
                                        {documents?.length === 0 && (
                                            <p className="p-2 text-muted-foreground">
                                                {t('No indexed documents.', 'سندی فهرست نشده است.')}
                                            </p>
                                        )}
                                        {documents?.map((doc) => (
                                            <div
                                                key={doc.id}
                                                className="flex flex-wrap items-center justify-between gap-2 px-3 py-2"
                                            >
                                                <div className="min-w-0">
                                                    <div className="truncate font-medium">
                                                        <bdi>{doc.filename}</bdi>
                                                    </div>
                                                    <div className="truncate text-muted-foreground">
                                                        {doc.chat_title || doc.external_chat_id} ·{' '}
                                                        {storageSize(BigInt(Math.max(0, Math.trunc(doc.size_bytes))))}
                                                    </div>
                                                </div>
                                                <Button
                                                    type="button"
                                                    size="sm"
                                                    variant={doc.imported_file_id ? 'secondary' : 'outline'}
                                                    loading={importingDocId === doc.id}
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
                            </div>
                        )}
                    </div>
                )}
            </div>

            <footer className="shrink-0 border-t bg-card px-3 py-2.5 sm:px-5">
                {syncProgress ? (
                    <div className="space-y-2">
                        <div className="flex items-center gap-2">
                            <RefreshCw
                                aria-hidden="true"
                                className="size-4 shrink-0 motion-safe:animate-spin text-primary"
                            />
                            <div className="min-w-0 flex-1 space-y-1 text-xs" role="status">
                                <p dir="auto" className="truncate font-medium">
                                    {syncProgress.title}
                                </p>
                                <p className="text-muted-foreground">{stageLabel(syncProgress.phase, t)}</p>
                                {syncProgress.saved && (
                                    <p className="tabular-nums">
                                        {t(
                                            `${syncProgress.saved.scanned}${syncLimit ? ` of ${syncLimit}` : ''} checked · ${syncProgress.saved.inserted} new · ${syncProgress.saved.total_tracks} in library`,
                                            `${syncProgress.saved.scanned}${syncLimit ? ` از ${syncLimit}` : ''} بررسی شد · ${syncProgress.saved.inserted} جدید · ${syncProgress.saved.total_tracks} در کتابخانه`,
                                        )}
                                    </p>
                                )}
                            </div>
                            <span dir="ltr" className="text-xs tabular-nums text-muted-foreground">
                                {elapsedLabel(elapsed)}
                            </span>
                            <Button
                                type="button"
                                size="sm"
                                variant="outline"
                                onClick={() => syncAbortRef.current?.abort()}
                            >
                                {t('Stop waiting', 'توقف انتظار')}
                            </Button>
                        </div>
                        <div className="flex items-center gap-3">
                            <div
                                role="progressbar"
                                aria-label={t('Sources synced', 'منابع همگام‌شده')}
                                aria-valuemin={0}
                                aria-valuenow={syncProgress.completed}
                                aria-valuemax={syncProgress.total}
                                className="h-1.5 flex-1 overflow-hidden rounded-full bg-muted"
                            >
                                <div
                                    className="h-full bg-primary transition-[width] duration-200"
                                    style={{ width: `${(syncProgress.completed / syncProgress.total) * 100}%` }}
                                />
                            </div>
                            <span className="text-xs tabular-nums text-muted-foreground">
                                {t(
                                    `${syncProgress.completed} of ${syncProgress.total} synced`,
                                    `${syncProgress.completed} از ${syncProgress.total} منبع همگام شد`,
                                )}
                            </span>
                        </div>
                    </div>
                ) : (
                    <div className="flex flex-wrap items-center justify-between gap-2">
                        <span className="hidden text-xs text-muted-foreground sm:inline">
                            {authorizedConnections.length > 0 && activeTab === 'browse'
                                ? selectedDialogs.length > 0
                                    ? t(
                                          `Ready to sync ${selectedDialogs.length} selected source(s).`,
                                          `${selectedDialogs.length} منبع برای همگام‌سازی انتخاب شده است.`,
                                      )
                                    : t(
                                          'Check one or more channels or groups above.',
                                          'یک یا چند کانال یا گروه را از فهرست بالا تیک بزنید.',
                                      )
                                : authorizedConnections.length > 0 && selectedSavedChats.length > 0
                                  ? t(
                                        `${selectedSavedChats.length} saved source(s) selected.`,
                                        `${selectedSavedChats.length} منبع ذخیره‌شده انتخاب شده است.`,
                                    )
                                  : null}
                        </span>
                        <div className="flex flex-1 flex-wrap items-center justify-end gap-2">
                            <Button type="button" size="sm" variant="outline" onClick={onClose}>
                                {t('Close', 'بستن')}
                            </Button>
                            {authorizedConnections.length > 0 && activeTab === 'browse' && (
                                <Button
                                    type="button"
                                    size="sm"
                                    disabled={
                                        selectedDialogs.length === 0 ||
                                        syncingBatch ||
                                        syncLimit === undefined ||
                                        playlistInvalid ||
                                        !selectedConnectionId
                                    }
                                    onClick={() => void syncSources(selectedDialogs)}
                                >
                                    <Radio className="size-3.5" aria-hidden="true" />
                                    {batchSyncLabel(selectedDialogs.length, true)}
                                </Button>
                            )}
                            {authorizedConnections.length > 0 &&
                                activeTab === 'sources' &&
                                selectedSavedChats.length > 0 && (
                                    <Button
                                        type="button"
                                        size="sm"
                                        loading={syncingBatch}
                                        disabled={syncLimit === undefined || playlistInvalid}
                                        onClick={() => void syncSources(selectedSavedChats)}
                                    >
                                        <Radio className="size-3.5" aria-hidden="true" />
                                        {batchSyncLabel(selectedSavedChats.length, false)}
                                    </Button>
                                )}
                        </div>
                    </div>
                )}
            </footer>
        </dialog>
    );
}
