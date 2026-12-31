import { Button, buttonVariants } from '@/components/ui/button';
import { Badge } from '@/components/ui/badge';
import { IconBadge } from '@/components/ui/icon-badge';
import { Input } from '@/components/ui/input';
import { Progress } from '@/components/ui/progress';
import { SegmentedControl, SegmentedControlItem } from '@/components/ui/segmented-control';
import { AppSelect } from '@/components/ui/select';
import { Skeleton } from '@/components/ui/skeleton';
import { IconButton } from '@/components/ui/icon-button';
import { toast } from '@ui-sdk/react/toast';
import { useLoadingIndicator } from '@/hooks/use-loading-indicator';
import { useToastAlert } from '@/hooks/use-toast-feedback';
import { Breadcrumb, BreadcrumbList, BreadcrumbItem } from '@/components/ui/breadcrumb';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuTrigger,
    DropdownMenuSeparator,
} from '@/components/ui/dropdown-menu';
import {
    ArrowUp,
    ArrowLeft,
    AudioLines,
    ChevronRight,
    Cloud,
    FolderPlus,
    LayoutGrid,
    List as ListIcon,
    ListEnd,
    Pause,
    Play,
    Search,
    Upload,
    RefreshCw,
    FolderOpen,
    Trash2,
    UploadCloud,
    Ellipsis,
    Copy,
    FolderInput,
    Pencil,
    RotateCcw,
    X,
    Eye,
    Info,
    LockKeyhole,
    History,
    HardDriveDownload,
    Tags,
    Download,
    Star,
    ClipboardPaste,
    Scissors,
    Sparkles,
    type LucideIcon,
} from 'lucide-react';
import CatalogIcon from '../../components/file-manager/CatalogIcon';
import { FileGridView } from '../../components/file-manager/FileGridView';
import { FileInspectorSheet } from '../../components/file-manager/FileInspectorSheet';
import { FOCUS_CURRENT_TRACK_EVENT, usePlayback } from '../../components/music/MusicPlayback';
import {
    availableKindFilters,
    buildAudioQueueFromFiles,
    fileEntryToMusicTrack,
    fileTrackId,
    filterAndSortCatalogEntries,
    formatBigIntBytes,
    humanFileTypeLabel,
    isPlayableAudioFile,
    isPreviewableImageFile,
    summarizeCatalogEntries,
    type FileKindFilter,
    type FileSortKey,
    type SortDirection,
} from '../../lib/file-manager-helpers';
import { useNavigationGuard } from '../../layouts/navigation-guard';
import { useLocale } from '../../lib/ui-preferences';
import { Head, Link, router } from '@inertiajs/react';
import {
    useCallback,
    useEffect,
    useId,
    useMemo,
    useRef,
    useState,
    type DragEvent,
    type MouseEvent,
    type ReactNode,
} from 'react';
import { nextMenuFocusIndex } from '../../lib/a11y';
import { parseByteCount } from '../../lib/byte-units';
import {
    allLoaded,
    allowedDrop,
    itemKey,
    MAX_SELECTION,
    selectedItems,
    selectItems,
    type Item,
} from '../../lib/file-selection';
import {
    appendUniqueById,
    empty,
    errorLabel,
    json,
    mutate,
    normalizePageSize,
    url,
    VIRTUALIZE_THRESHOLD,
    type Crumb,
    type DownloadStatus,
    type FileEntry,
    type Folder,
    type Locale,
    type Page,
    type PageSizeOption,
} from '../../lib/catalog-ui';
import { PaginationBar } from '../../components/ui/PaginationBar';
import {
    canPasteClipboard,
    CATALOG_CLIPBOARD_EVENT,
    clearCatalogClipboard,
    isClipboardCutItem,
    loadCatalogClipboard,
    saveCatalogClipboard,
    stageCatalogClipboard,
    type CatalogClipboardState,
    type ClipboardMode,
} from '../../lib/catalog-clipboard';
import { flexRender, tableFeatures, useTable, type ColumnDef, type Row } from '@tanstack/react-table';
import { useVirtualizer } from '@tanstack/react-virtual';

const fileTableFeatures = tableFeatures({});
type FileTableFeatures = typeof fileTableFeatures;
import DestinationPicker from '../../components/file-manager/DestinationPicker';
import DeletionRequests from '../../components/file-manager/DeletionRequests';

import FileProperties from '../../components/file-manager/FileProperties';

import FilePreview from '../../components/file-manager/FilePreview';
import { isEncryptedCatalogEntry } from '../../lib/protected-transfer';
import { protectionBadgeCopy } from '../../lib/trust-privacy';

const button = buttonVariants({ variant: 'outline', size: 'sm' });
type Collection = 'favorites' | 'recent' | 'duplicates';
import FileVersions from '../../components/file-manager/FileVersions';
import OfflinePins from '../../components/file-manager/OfflinePins';
import {
    OFFLINE_PINS_CHANGED_EVENT,
    activateOfflineOwnerUnified,
    formatOfflineError,
    listOfflineFileIds,
    syncFolderForOffline,
    type FolderSyncProgress,
} from '../../lib/offline-files';
import { OFFLINE_OWNER_EVENT, OFFLINE_OWNER_KEY } from '../../lib/offline-pins';
import { readDroppedFiles, type DropItem } from '../../lib/dropped-files';

type Props = {
    offline_owner?: string;
    directory: string | null;
    trash: boolean;
    global_trash?: boolean;
    collection?: Collection | null;
};
type Entry = (Folder & { kind: 'directory' }) | (FileEntry & { kind: 'file' });
type Operation = 'move' | 'copy' | 'trash' | 'restore' | 'purge';
type Action =
    | { kind: 'create' }
    | { kind: 'rename'; item: Entry }
    | { kind: 'properties'; item: Entry }
    | { kind: 'versions'; item: FileEntry }
    | { kind: 'offline'; item: FileEntry }
    | { kind: 'preview'; item: FileEntry }
    | { kind: 'bulk-metadata'; items: FileEntry[] }
    | { kind: Operation; items: Entry[]; destination?: string | null; destinationName?: string };
type Menu = { items: Entry[]; x: number; y: number };

function sizeLabel(value: string) {
    const size = parseByteCount(value);
    const units = ['B', 'KiB', 'MiB', 'GiB', 'TiB'];
    let divisor = 1n;
    let index = 0;
    while (index < units.length - 1 && size >= divisor * 1024n) {
        divisor *= 1024n;
        index++;
    }
    return index === 0
        ? size.toString() + ' B'
        : (size / divisor).toString() + '.' + (((size % divisor) * 10n) / divisor).toString() + ' ' + units[index];
}
const interactive = (target: EventTarget | null) =>
    target instanceof Element && !!target.closest('button,a,input,textarea,select,[contenteditable="true"]');
const identity = ({ kind, id }: Item): Item => ({ kind, id });
const itemPath = (item: Item) => (item.kind === 'directory' ? '/directories/' : '/files/') + item.id;

function BulkMetadataForm({
    locale,
    busy,
    onClose,
    onSubmit,
}: {
    locale: Locale;
    busy: boolean;
    onClose: () => void;
    onSubmit: (key: string, value: string | null) => void;
}) {
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const [key, setKey] = useState('description');
    const [value, setValue] = useState('');
    const [remove, setRemove] = useState(false);
    const valid =
        /^[A-Za-z][A-Za-z0-9_.-]{0,63}$/.test(key) && (remove || new TextEncoder().encode(value).length <= 256);
    return (
        <div className="space-y-4">
            <p className="rounded-lg border border-border/70 bg-muted/35 p-3 text-xs leading-relaxed text-muted-foreground">
                {t(
                    'Set or remove one metadata field on every selected file. Other fields are preserved. Stale selections are rejected atomically; close and refresh before retrying.',
                    'یک فیلد فراداده را در فایل‌های انتخابی تنظیم یا حذف کنید. سایر فیلدها حفظ می‌شوند؛ در صورت تغییر همزمان، عملیات کامل رد می‌شود.',
                )}
            </p>
            <label className="block space-y-1.5 text-sm font-medium">
                <span>{t('Key', 'کلید')}</span>
                <Input dir="ltr" value={key} maxLength={64} disabled={busy} onChange={(e) => setKey(e.target.value)} />
            </label>
            <label className="flex cursor-pointer items-center gap-2.5 rounded-lg border border-border/70 bg-muted/20 px-3 py-2 text-sm">
                <input
                    type="checkbox"
                    className="size-4 accent-primary"
                    checked={remove}
                    disabled={busy}
                    onChange={(e) => setRemove(e.target.checked)}
                />
                <span>{t('Remove field', 'حذف فیلد')}</span>
            </label>
            {!remove && (
                <label className="block space-y-1.5 text-sm font-medium">
                    <span>{t('Value', 'مقدار')}</span>
                    <Input value={value} maxLength={256} disabled={busy} onChange={(e) => setValue(e.target.value)} />
                </label>
            )}
            <div className="flex flex-wrap items-center justify-end gap-2 border-t border-border/60 pt-3">
                <Button type="button" size="sm" variant="outline" disabled={busy} onClick={onClose}>
                    {t('Cancel', 'لغو')}
                </Button>
                <Button
                    type="button"
                    size="sm"
                    disabled={busy || !valid}
                    onClick={() => onSubmit(key, remove ? null : value)}
                >
                    {t('Apply metadata', 'اعمال فراداده')}
                </Button>
            </div>
        </div>
    );
}

function Modal({
    children,
    title,
    busy,
    locale,
    size = 'md',
    onClose,
}: {
    children: ReactNode;
    title: string;
    busy: boolean;
    locale: Locale;
    size?: 'sm' | 'md' | 'lg';
    onClose: () => void;
}) {
    const ref = useRef<HTMLDialogElement>(null);
    const titleId = useId();
    const widthClass =
        size === 'lg' ? 'w-[min(94vw,48rem)]' : size === 'sm' ? 'w-[min(94vw,32rem)]' : 'w-[min(94vw,38rem)]';
    useEffect(() => {
        const dialog = ref.current;
        const previous = document.activeElement;
        dialog?.showModal();
        return () => {
            dialog?.close();
            if (previous instanceof HTMLElement && previous.isConnected) previous.focus();
        };
    }, []);
    return (
        <dialog
            ref={ref}
            aria-modal="true"
            aria-labelledby={titleId}
            onCancel={(e) => {
                e.preventDefault();
                if (!busy) onClose();
            }}
            className={`m-auto max-h-[88dvh] ${widthClass} overflow-auto rounded-2xl border border-border/80 bg-card p-5 text-foreground shadow-xl backdrop:bg-black/50 backdrop:backdrop-blur-[2px]`}
        >
            <div className="mb-4 flex items-center justify-between gap-3 border-b border-border/70 pb-3">
                <h2 id={titleId} className="min-w-0 truncate text-base font-semibold tracking-tight">
                    {title}
                </h2>
                <Button
                    type="button"
                    variant="ghost"
                    size="icon"
                    className="size-8 shrink-0 text-muted-foreground"
                    aria-label={locale === 'fa' ? 'بستن پنجره' : 'Dismiss dialog'}
                    disabled={busy}
                    onClick={onClose}
                >
                    <X className="size-4" aria-hidden="true" />
                </Button>
            </div>
            {children}
        </dialog>
    );
}

export default function Index(props: Props) {
    const locale = useLocale();
    return (
        <FileManager
            key={
                (props.offline_owner ?? 'none') +
                ':' +
                (props.directory ?? 'root') +
                ':' +
                String(props.trash) +
                String(props.global_trash ?? false) +
                ':' +
                (props.collection ?? '')
            }
            {...props}
            locale={locale}
        />
    );
}

function FileManager({
    offline_owner,
    directory,
    trash,
    global_trash = false,
    collection,
    locale,
}: Props & { locale: Locale }) {
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const [offlineReady, setOfflineReady] = useState(false);
    const [pinnedFileIds, setPinnedFileIds] = useState<Set<string>>(() => new Set());
    const [folderSync, setFolderSync] = useState<{ folderName: string; progress: FolderSyncProgress } | null>(null);
    const folderSyncAbort = useRef<AbortController | null>(null);
    useEffect(() => {
        return () => {
            folderSyncAbort.current?.abort();
        };
    }, []);
    useEffect(() => {
        if (!offline_owner) return;
        const c = new AbortController();
        const refreshBadges = () => {
            void listOfflineFileIds(offline_owner).then((ids) => {
                if (!c.signal.aborted) setPinnedFileIds(ids);
            });
        };
        const invalidate = () => {
            try {
                if (localStorage.getItem(OFFLINE_OWNER_KEY) !== offline_owner) {
                    setOfflineReady(false);
                    setPinnedFileIds(new Set());
                }
            } catch {
                setOfflineReady(false);
                setPinnedFileIds(new Set());
            }
        };
        window.addEventListener('storage', invalidate);
        window.addEventListener(OFFLINE_OWNER_EVENT, invalidate);
        window.addEventListener(OFFLINE_PINS_CHANGED_EVENT, refreshBadges);
        void activateOfflineOwnerUnified(offline_owner, c.signal)
            .then((ok) => {
                if (!c.signal.aborted) {
                    setOfflineReady(ok);
                    if (ok) refreshBadges();
                }
            })
            .catch(() => {
                if (!c.signal.aborted) setOfflineReady(false);
            });
        return () => {
            c.abort();
            window.removeEventListener('storage', invalidate);
            window.removeEventListener(OFFLINE_OWNER_EVENT, invalidate);
            window.removeEventListener(OFFLINE_PINS_CHANGED_EVENT, refreshBadges);
        };
    }, [offline_owner]);
    const FILES_PER_PAGE_KEY = 'roxifile.files.per_page';
    const [perPage, setPerPage] = useState<PageSizeOption>(() => {
        try {
            return normalizePageSize(localStorage.getItem(FILES_PER_PAGE_KEY), 50);
        } catch {
            return 50;
        }
    });
    const FILES_VIEW_MODE_KEY = 'roxifile.files.view-mode';
    const [viewMode, setViewMode] = useState<'list' | 'grid'>(() => {
        try {
            return localStorage.getItem(FILES_VIEW_MODE_KEY) === 'grid' ? 'grid' : 'list';
        } catch {
            return 'list';
        }
    });
    const [inspectorItem, setInspectorItem] = useState<Entry | null>(null);
    const [filterQuery, setFilterQuery] = useState('');
    const [kindFilter, setKindFilter] = useState<FileKindFilter>('all');
    const [sortBy, setSortBy] = useState<FileSortKey>('default');
    const [sortDir, setSortDir] = useState<SortDirection>('asc');
    const player = usePlayback();
    const [filePage, setFilePage] = useState(1);
    const [loadedToPage, setLoadedToPage] = useState(1);
    const [loadingMore, setLoadingMore] = useState(false);
    const [autoLoadPaused, setAutoLoadPaused] = useState(false);
    const loadMoreAbortRef = useRef<AbortController | null>(null);
    const [folders, setFolders] = useState<Page<Folder>>(empty);
    const [files, setFiles] = useState<Page<FileEntry>>(empty);
    const [crumbs, setCrumbs] = useState<Crumb[]>([]);
    const [loading, setLoading] = useState(true);
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState('');
    const [notice, setNotice] = useState('');
    const [revision, setRevision] = useState(0);
    const [downloads, setDownloads] = useState<Record<string, DownloadStatus>>({});
    const [action, setAction] = useState<Action | null>(null);
    const [value, setValue] = useState('');
    const [selected, setSelected] = useState<Set<string>>(new Set());
    const clipboardOwner = offline_owner ?? 'session';
    const [clipboard, setClipboard] = useState<CatalogClipboardState | null>(() =>
        loadCatalogClipboard(clipboardOwner),
    );
    const [anchor, setAnchor] = useState<string | null>(null);
    const [menu, setMenu] = useState<Menu | null>(null);
    const [dropTarget, setDropTarget] = useState<string | null>(null);
    const [externalDragDepth, setExternalDragDepth] = useState(0);
    const locked = useRef(false);
    const mounted = useRef(true);
    const drag = useRef<Entry[]>([]);
    const menuRef = useRef<HTMLDivElement>(null);
    const menuTrigger = useRef<HTMLElement | null>(null);
    const listRef = useRef<HTMLTableElement>(null);
    const scrollRef = useRef<HTMLDivElement>(null);
    const mainRef = useRef<HTMLElement>(null);
    const headerCheck = useRef<HTMLInputElement>(null);
    const handleViewModeChange = useCallback((next: 'list' | 'grid') => {
        setViewMode(next);
        try {
            localStorage.setItem(FILES_VIEW_MODE_KEY, next);
        } catch {
            // Storage may be unavailable in private windows.
        }
    }, []);
    const handlePerPageChange = useCallback((next: PageSizeOption) => {
        try {
            localStorage.setItem(FILES_PER_PAGE_KEY, String(next));
        } catch {
            // Ignore private-browsing storage restrictions.
        }
        setPerPage(next);
        setFilePage(1);
    }, []);
    const syncProperties = useCallback((snapshot: { id: string; metadata_revision: string; tags: string[] }) => {
        setFiles((old) => ({
            ...old,
            data: old.data.map((entry) =>
                entry.id === snapshot.id
                    ? { ...entry, metadata_revision: snapshot.metadata_revision, tags: snapshot.tags }
                    : entry,
            ),
        }));
    }, []);
    const entries: Entry[] = useMemo(
        () => [
            ...folders.data.map((f) => ({ ...f, kind: 'directory' as const })),
            ...files.data.map((f) => ({ ...f, kind: 'file' as const })),
        ],
        [folders.data, files.data],
    );
    const visibleEntries: Entry[] = useMemo(
        () =>
            filterAndSortCatalogEntries(entries, {
                query: filterQuery,
                kindFilter,
                sortBy,
                sortDir,
            }),
        [entries, filterQuery, kindFilter, sortBy, sortDir],
    );
    const availableKinds = useMemo(() => availableKindFilters(entries), [entries]);
    const folderSummary = useMemo(() => summarizeCatalogEntries(entries), [entries]);
    const visibleSummary = useMemo(() => summarizeCatalogEntries(visibleEntries), [visibleEntries]);
    const currentFolderLabel = useMemo(() => {
        if (crumbs.length > 0) return crumbs[crumbs.length - 1].name;
        if (collection === 'favorites') return t('Favorites', 'علاقه‌مندی‌ها');
        if (collection === 'recent') return t('Recent additions', 'فایل‌های اخیر');
        if (collection === 'duplicates') return t('Matching content', 'محتوای مشابه');
        return t('Files', 'فایل‌ها');
    }, [crumbs, collection, locale]);
    const hasActiveFilter = Boolean(filterQuery.trim()) || kindFilter !== 'all' || sortBy !== 'default';
    const clearFilters = useCallback(() => {
        setFilterQuery('');
        setKindFilter('all');
        setSortBy('default');
        setSortDir('asc');
    }, []);
    const playAudioFile = useCallback(
        (file: FileEntry) => {
            if (!isPlayableAudioFile(file)) return;
            const tid = fileTrackId(file.id);
            if (player.track?.id === tid) {
                player.togglePlay();
                return;
            }
            const sourceList = visibleEntries
                .filter((item): item is Extract<Entry, { kind: 'file' }> => item.kind === 'file')
                .filter(isPlayableAudioFile);
            const queueFiles = sourceList.some((f) => f.id === file.id) ? sourceList : files.data;
            const queue = buildAudioQueueFromFiles(queueFiles, currentFolderLabel);
            const selectedTrack =
                queue.find((item) => item.id === tid) ?? fileEntryToMusicTrack(file, currentFolderLabel);
            player.select(selectedTrack, queue.length > 0 ? queue : [selectedTrack]);
        },
        [player, visibleEntries, files.data, currentFolderLabel],
    );
    const playNextAudioFile = useCallback(
        (file: FileEntry) => {
            if (!isPlayableAudioFile(file)) return;
            player.playNextInQueue(fileEntryToMusicTrack(file, currentFolderLabel));
            toast.success(t('Added to play next.', 'به‌عنوان قطعهٔ بعدی در صف قرار گرفت.'));
        },
        [player, currentFolderLabel, locale],
    );
    const playAllFolderAudio = useCallback(() => {
        const firstAudio =
            visibleEntries.find(
                (item): item is Extract<Entry, { kind: 'file' }> => item.kind === 'file' && isPlayableAudioFile(item),
            ) ?? files.data.find(isPlayableAudioFile);
        if (firstAudio) playAudioFile(firstAudio);
    }, [visibleEntries, files.data, playAudioFile]);
    const showLoading = useLoadingIndicator(loading && !entries.length);
    useToastAlert(error, {
        id: 'files-error',
        type: 'error',
        disabled: Boolean(action),
        action:
            !loading && !entries.length && !action
                ? {
                      label: t('Refresh', 'تازه‌سازی'),
                      onAction: () => {
                          if (!locked.current) {
                              setNotice('');
                              setRevision((n) => n + 1);
                          }
                      },
                  }
                : undefined,
        onClear: () => setError(''),
    });
    useToastAlert(notice, {
        id: 'files-notice',
        type: 'success',
        onClear: () => setNotice(''),
    });
    const keys = visibleEntries.map(itemKey);
    const selection = selectedItems(entries, selected);
    const parent = crumbs.length > 1 ? crumbs[crumbs.length - 2].id : null;
    const allCount = Math.min(visibleEntries.length, MAX_SELECTION);
    const allChecked = allCount > 0 && keys.slice(0, MAX_SELECTION).every((k) => selected.has(k));
    const unavailable = loading || busy || showLoading;
    useNavigationGuard(busy || !!action);
    function filesUrl(before?: string) {
        const path = url(
            '/files/verified',
            directory,
            trash,
            before,
            global_trash,
            perPage,
            before ? undefined : filePage,
        );
        return collection ? path + (path.includes('?') ? '&' : '?') + 'collection=' + collection : path;
    }

    useEffect(() => {
        mounted.current = true;
        return () => {
            mounted.current = false;
        };
    }, []);
    useEffect(() => {
        setClipboard(loadCatalogClipboard(clipboardOwner));
        const sync = () => setClipboard(loadCatalogClipboard(clipboardOwner));
        window.addEventListener(CATALOG_CLIPBOARD_EVENT, sync);
        return () => window.removeEventListener(CATALOG_CLIPBOARD_EVENT, sync);
    }, [clipboardOwner]);

    useEffect(() => {
        const controller = new AbortController();
        loadMoreAbortRef.current?.abort();
        setLoadingMore(false);
        setAutoLoadPaused(false);
        setLoadedToPage(filePage);
        const init = { signal: controller.signal };
        setLoading(true);
        setError('');
        setAction(null);
        setMenu(null);
        setSelected(new Set());
        setAnchor(null);
        setDownloads({});
        setFilterQuery('');
        setKindFilter('all');
        setSortBy('default');
        setSortDir('asc');
        void Promise.all([
            collection || filePage > 1
                ? Promise.resolve(empty<Folder>())
                : json<Page<Folder>>(url('/directories', directory, trash, undefined, global_trash, perPage), init),
            json<Page<FileEntry>>(filesUrl(), init),
            directory
                ? json<{ data: Crumb[] }>('/directories/' + directory + '/breadcrumbs', init)
                : Promise.resolve({ data: [] }),
        ])
            .then(([d, f, c]) => {
                if (!controller.signal.aborted) {
                    setFolders(d);
                    setFiles(f);
                    setCrumbs(c.data);
                }
            })
            .catch((e: unknown) => {
                if (!controller.signal.aborted) setError(errorLabel(e, locale));
            })
            .finally(() => {
                if (!controller.signal.aborted) setLoading(false);
            });
        return () => controller.abort();
    }, [directory, trash, global_trash, collection, revision, locale, perPage, filePage]);

    useEffect(() => {
        return () => {
            loadMoreAbortRef.current?.abort();
        };
    }, []);

    useEffect(() => {
        const handleFocusCurrent = () => {
            const tid = player.track?.id;
            if (!tid || !tid.startsWith('file:')) return;
            const node = document.querySelector<HTMLElement>(`[data-entry="${tid}"]`);
            if (node) {
                node.scrollIntoView({ block: 'nearest' });
                node.focus();
            }
        };
        window.addEventListener(FOCUS_CURRENT_TRACK_EVENT, handleFocusCurrent);
        return () => window.removeEventListener(FOCUS_CURRENT_TRACK_EVENT, handleFocusCurrent);
    }, [player.track?.id]);

    const hasMoreFiles = files.total !== undefined ? loadedToPage * perPage < files.total : Boolean(files.next_cursor);

    const loadMoreFiles = useCallback(async () => {
        if (loading || loadingMore || !hasMoreFiles) return;
        loadMoreAbortRef.current?.abort();
        const controller = new AbortController();
        loadMoreAbortRef.current = controller;
        setLoadingMore(true);
        setAutoLoadPaused(false);
        try {
            const nextPage = loadedToPage + 1;
            const basePath = url('/files/verified', directory, trash, undefined, global_trash, perPage, nextPage);
            const nextPath = collection
                ? basePath + (basePath.includes('?') ? '&' : '?') + 'collection=' + collection
                : basePath;
            const next = await json<Page<FileEntry>>(nextPath, { signal: controller.signal });
            if (controller.signal.aborted) return;
            if (next.data.length === 0) {
                setAutoLoadPaused(true);
                setFiles((old) => ({
                    ...old,
                    next_cursor: null,
                    total: filePage === 1 ? old.data.length : old.total,
                }));
                return;
            }
            setFiles((old) => ({
                ...old,
                data: appendUniqueById(old.data, next.data),
                next_cursor: next.next_cursor,
                total: next.total ?? old.total,
            }));
            setLoadedToPage(nextPage);
        } catch (e: unknown) {
            if (!controller.signal.aborted) {
                setAutoLoadPaused(true);
                setError(errorLabel(e, locale));
            }
        } finally {
            if (!controller.signal.aborted) setLoadingMore(false);
        }
    }, [
        collection,
        directory,
        filePage,
        global_trash,
        hasMoreFiles,
        loadedToPage,
        loading,
        loadingMore,
        locale,
        perPage,
        trash,
    ]);
    useEffect(() => {
        if (headerCheck.current) headerCheck.current.indeterminate = selection.length > 0 && !allChecked;
    }, [selection.length, allChecked]);
    useEffect(() => {
        if (!menu) return;
        menuRef.current?.querySelector('button')?.focus();
        function close(e: PointerEvent) {
            if (!menuRef.current?.contains(e.target as Node)) setMenu(null);
        }
        function reposition(event: Event) {
            if (event.target instanceof Node && menuRef.current?.contains(event.target)) return;
            setMenu(null);
        }
        document.addEventListener('pointerdown', close);
        window.addEventListener('resize', reposition);
        window.addEventListener('scroll', reposition, true);
        return () => {
            document.removeEventListener('pointerdown', close);
            window.removeEventListener('resize', reposition);
            window.removeEventListener('scroll', reposition, true);
        };
    }, [menu]);
    function closeMenu() {
        setMenu(null);
        if (menuTrigger.current?.isConnected) menuTrigger.current.focus();
    }
    function choose(item: Entry, toggle = false, range = false) {
        if (unavailable || action) return;
        setSelected((old) => selectItems(keys, old, anchor, itemKey(item), toggle, range));
        if (!range || !anchor) setAnchor(itemKey(item));
    }
    function selectAll() {
        setSelected(allLoaded(keys));
        setAnchor(keys[0] ?? null);
    }
    function clearSelection() {
        setSelected(new Set());
        setAnchor(null);
    }
    function begin(next: Action) {
        if (unavailable || locked.current) return;
        if (menu) closeMenu();
        else setMenu(null);
        setError('');
        setNotice('');
        setValue(
            next.kind === 'rename'
                ? next.item.name
                : next.kind === 'copy' && next.items.length === 1 && next.items[0].kind === 'file'
                  ? next.items[0].name
                  : '',
        );
        setAction(next);
    }
    function bulk(kind: Operation, items = selection, destination?: string | null, destinationName?: string) {
        if (!items.length || items.length > MAX_SELECTION) return;
        begin({ kind, items, ...(destination !== undefined ? { destination, destinationName } : {}) });
    }
    function openMenu(event: MouseEvent<HTMLElement>, item: Entry, buttonMenu = false) {
        event.preventDefault();
        event.stopPropagation();
        if (unavailable || action) return;
        const key = itemKey(item);
        const items = selected.has(key) ? selection : [item];
        if (!selected.has(key)) {
            setSelected(new Set([key]));
            setAnchor(key);
        }
        menuTrigger.current = event.currentTarget;
        const rect = event.currentTarget.getBoundingClientRect();
        const x = buttonMenu ? rect.left : event.clientX;
        const y = buttonMenu ? rect.bottom : event.clientY;
        setMenu({
            items,
            x: Math.max(8, Math.min(x, window.innerWidth - 216)),
            y: Math.max(8, Math.min(y, window.innerHeight - 250)),
        });
    }
    function go(target: string | null, inTrash = trash) {
        if (!unavailable && !locked.current && !action) router.visit(url('/files', target, inTrash));
    }
    function refresh() {
        if (!locked.current) {
            setNotice('');
            setRevision((n) => n + 1);
        }
    }
    useEffect(() => {
        function onQuickUpload() {
            if (!trash && !collection && !unavailable) {
                window.dispatchEvent(new Event('roxifile:open-upload'));
            }
        }
        function onQuickNewFolder() {
            if (!trash && !collection && !unavailable) {
                begin({ kind: 'create' });
            }
        }
        window.addEventListener('roxifile:quick-upload', onQuickUpload);
        window.addEventListener('roxifile:quick-new-folder', onQuickNewFolder);
        if (typeof window !== 'undefined') {
            const act = new URLSearchParams(window.location.search).get('action');
            if ((act === 'upload' || act === 'new-folder') && !trash && !collection && !unavailable) {
                const clean = new URL(window.location.href);
                clean.searchParams.delete('action');
                window.history.replaceState(window.history.state, '', clean.pathname + clean.search + clean.hash);
                if (act === 'upload') {
                    window.setTimeout(() => window.dispatchEvent(new Event('roxifile:open-upload')), 80);
                } else {
                    window.setTimeout(() => begin({ kind: 'create' }), 80);
                }
            }
        }
        return () => {
            window.removeEventListener('roxifile:quick-upload', onQuickUpload);
            window.removeEventListener('roxifile:quick-new-folder', onQuickNewFolder);
        };
    }, [trash, collection, unavailable]);
    useEffect(() => {
        function published(event: Event) {
            const detail = (event as CustomEvent<{ directory: string | null }>).detail;
            if (!trash && !collection && detail?.directory === directory && !locked.current) {
                setRevision((n) => n + 1);
            }
        }
        window.addEventListener('roxifile:catalog-published', published);
        return () => window.removeEventListener('roxifile:catalog-published', published);
    }, [directory, trash, collection]);

    useEffect(() => {
        function keydown(e: KeyboardEvent) {
            if (e.defaultPrevented || e.isComposing || unavailable || locked.current || action) return;
            if (menu) {
                if (e.key === 'Escape') {
                    e.preventDefault();
                    closeMenu();
                }
                return;
            }
            const target = e.target;
            if (target instanceof Element && target.closest('input,textarea,select,[contenteditable]')) return;
            if (target !== document.body && target instanceof Node && !mainRef.current?.contains(target)) return;
            const mod = (e.ctrlKey || e.metaKey) && !e.altKey;
            const hasTextSelection = Boolean(window.getSelection()?.toString());
            if (mod && !e.shiftKey && e.key.toLowerCase() === 'a') {
                e.preventDefault();
                selectAll();
            } else if (
                mod &&
                !e.shiftKey &&
                e.key.toLowerCase() === 'c' &&
                !trash &&
                selection.length &&
                !hasTextSelection
            ) {
                e.preventDefault();
                stageClipboard('copy');
            } else if (
                mod &&
                !e.shiftKey &&
                e.key.toLowerCase() === 'x' &&
                !trash &&
                !collection &&
                selection.length &&
                !hasTextSelection
            ) {
                e.preventDefault();
                stageClipboard('cut');
            } else if (
                mod &&
                !e.shiftKey &&
                e.key.toLowerCase() === 'v' &&
                canPasteClipboard(clipboard, directory, { trash, collection, unavailable })
            ) {
                e.preventDefault();
                void pasteClipboard();
            } else if (e.key === 'Escape') {
                e.preventDefault();
                if (inspectorItem) setInspectorItem(null);
                else clearSelection();
            } else if (e.key === ' ' && !interactive(target) && selection.length === 1) {
                e.preventDefault();
                setInspectorItem((prev) => (prev && itemKey(prev) === itemKey(selection[0]) ? null : selection[0]));
            } else if (e.key === 'F2' && !trash && selection.length === 1) {
                e.preventDefault();
                begin({ kind: 'rename', item: selection[0] });
            } else if (e.key === 'Delete' && selection.length && !e.ctrlKey && !e.metaKey && !e.altKey) {
                e.preventDefault();
                if (trash) {
                    if (e.shiftKey) bulk('purge');
                } else bulk('trash');
            } else if (e.altKey && e.key === 'ArrowUp' && directory) {
                e.preventDefault();
                go(parent);
            } else if (e.key === 'Enter' && !interactive(target) && !trash && selection.length === 1) {
                e.preventDefault();
                if (selection[0].kind === 'directory') go(selection[0].id, false);
                else begin({ kind: 'preview', item: selection[0] });
            } else if (
                ['ArrowDown', 'ArrowUp'].includes(e.key) &&
                !e.altKey &&
                !e.ctrlKey &&
                !e.metaKey &&
                !interactive(target) &&
                visibleEntries.length
            ) {
                const focused =
                    target instanceof Element
                        ? target.closest<HTMLElement>('tr[data-entry]')?.dataset.entry
                        : undefined;
                const current = keys.indexOf(focused ?? anchor ?? '');
                const index = Math.max(
                    0,
                    Math.min(visibleEntries.length - 1, current < 0 ? 0 : current + (e.key === 'ArrowDown' ? 1 : -1)),
                );
                e.preventDefault();
                choose(visibleEntries[index], false, e.shiftKey);
                listRef.current?.querySelectorAll<HTMLTableRowElement>('tbody tr[data-entry]')[index]?.focus();
            }
        }
        document.addEventListener('keydown', keydown);
        return () => document.removeEventListener('keydown', keydown);
    });
    function startDrag(e: DragEvent, entry: Entry) {
        if (trash || unavailable || action) {
            e.preventDefault();
            return;
        }
        drag.current = selected.has(itemKey(entry)) ? selection : [entry];
        if (!selected.has(itemKey(entry))) {
            setSelected(new Set([itemKey(entry)]));
            setAnchor(itemKey(entry));
        }
        e.dataTransfer.effectAllowed = 'move';
        e.dataTransfer.setData('application/x-roxifile-catalog', 'internal');
    }
    function dragOver(e: DragEvent, target: string | null) {
        if (trash || collection || unavailable || action || !allowedDrop(drag.current, target, directory)) return;
        e.preventDefault();
        e.dataTransfer.dropEffect = 'move';
        setDropTarget(target ?? 'root');
    }
    function finishDrag(e: DragEvent, target: string | null, name: string) {
        e.preventDefault();
        e.stopPropagation();
        const items = drag.current;
        drag.current = [];
        setDropTarget(null);
        if (!trash && !unavailable && !action && allowedDrop(items, target, directory))
            bulk('move', items, target, name);
    }
    function dropProps(target: string | null, name: string) {
        return {
            onDragOver: (e: DragEvent) => dragOver(e, target),
            onDragLeave: (e: DragEvent) => {
                if (!(e.relatedTarget instanceof Node && e.currentTarget.contains(e.relatedTarget)))
                    setDropTarget(null);
            },
            onDrop: (e: DragEvent) => finishDrag(e, target, name),
        };
    }
    async function perform(task: () => Promise<void>) {
        if (locked.current || loading) return;
        locked.current = true;
        setBusy(true);
        setError('');
        try {
            await task();
        } catch (e: unknown) {
            if (mounted.current) setError(errorLabel(e, locale));
        } finally {
            locked.current = false;
            if (mounted.current) setBusy(false);
        }
    }
    async function toggleFavorite(entry: FileEntry) {
        await perform(async () => {
            const result = await mutate<{ favorite: boolean }>('/files/' + entry.id + '/favorite', 'PATCH', {
                favorite: !entry.favorite,
            });
            if (mounted.current) {
                setFiles((old) => ({
                    ...old,
                    data: old.data.flatMap((f) =>
                        f.id !== entry.id
                            ? [f]
                            : collection === 'favorites' && !result.favorite
                              ? []
                              : [{ ...f, favorite: result.favorite }],
                    ),
                }));
                if (collection === 'favorites' && !result.favorite) {
                    setSelected(new Set());
                    setAnchor(null);
                }
                toast.success(
                    result.favorite
                        ? t('Added to favorites.', 'به علاقه‌مندی‌ها اضافه شد.')
                        : t('Removed from favorites.', 'از علاقه‌مندی‌ها حذف شد.'),
                );
            }
        });
    }
    async function apply(destination?: string | null) {
        if (
            !action ||
            action.kind === 'properties' ||
            action.kind === 'versions' ||
            action.kind === 'offline' ||
            action.kind === 'preview' ||
            action.kind === 'bulk-metadata' ||
            (action.kind === 'purge' && value !== 'PERMANENTLY_DELETE')
        )
            return;
        const chosen = destination === undefined && 'destination' in action ? action.destination : destination;
        await perform(async () => {
            let message = t('Changes saved.', 'تغییرات ذخیره شد.');
            if (action.kind === 'create') await mutate('/directories', 'POST', { name: value, parent_id: directory });
            else if (action.kind === 'rename')
                await mutate(itemPath(action.item), 'PATCH', { action: 'rename', name: value });
            else if (action.kind === 'purge') {
                const r = await mutate<{
                    deleted_files: number;
                    deleted_directories: number;
                    objects_pending_provider_deletion: number;
                }>('/files/purge', 'POST', {
                    confirmation: 'PERMANENTLY_DELETE',
                    items: action.items.map(identity),
                });
                message =
                    t('Catalog entries permanently deleted: ', 'رکوردهای حذف‌شده: ') +
                    (r.deleted_files + r.deleted_directories) +
                    t('. Pending provider requests: ', '؛ درخواست‌های حذف از فضای ذخیره‌سازی: ') +
                    r.objects_pending_provider_deletion +
                    t('. Provider deletion is not confirmed.', '؛ حذف از تلگرام هنوز تأیید نشده است.');
            } else if (
                action.kind === 'copy' &&
                action.items.length === 1 &&
                action.items[0].kind === 'file' &&
                chosen !== undefined
            ) {
                await mutate(itemPath(action.items[0]) + '/copy', 'POST', {
                    name: value,
                    parent_id: chosen,
                });
            } else {
                if ((action.kind === 'copy' || action.kind === 'move') && chosen === undefined) return;
                await mutate('/files/bulk', 'POST', {
                    action: action.kind,
                    items: action.items.map(identity),
                    ...(action.kind === 'copy' || action.kind === 'move' ? { parent_id: chosen } : {}),
                });
            }
            if (mounted.current) {
                setNotice(message);
                setAction(null);
                setRevision((n) => n + 1);
                window.dispatchEvent(new Event('roxifile:quota-refresh'));
                if (action.kind === 'trash') {
                    const trashedItems = action.items.map(identity);
                    toast.success(t('Moved to Trash.', 'به سطل زباله منتقل شد.'), {
                        action: {
                            label: t('Undo', 'بازگردانی'),
                            onAction: () =>
                                mutate('/files/bulk', 'POST', {
                                    action: 'restore',
                                    items: trashedItems,
                                }).then(() => {
                                    toast.success(t('Restored from Trash.', 'از سطل زباله بازیابی شد.'));
                                    setRevision((n) => n + 1);
                                    window.dispatchEvent(new Event('roxifile:quota-refresh'));
                                }),
                        },
                    });
                } else {
                    toast.success(message);
                }
            }
        });
    }
    function stageClipboard(mode: ClipboardMode, items: Entry[] = selection) {
        if (!items.length || trash || (mode === 'cut' && !!collection)) return;
        const next = stageCatalogClipboard(
            mode,
            items.map((item) => ({ kind: item.kind, id: item.id, name: item.name })),
            directory,
            clipboardOwner,
            MAX_SELECTION,
        );
        if (!next) return;
        saveCatalogClipboard(next);
        setClipboard(next);
        setNotice(
            mode === 'cut'
                ? t(
                      `${next.items.length} item(s) cut. Open a destination folder and click Paste here or press Ctrl+V.`,
                      `${next.items.length} مورد برش خورد. پوشه مقصد را باز کنید و «جای‌گذاری اینجا» یا Ctrl+V را بزنید.`,
                  )
                : t(
                      `${next.items.length} item(s) copied. Open a folder and click Paste here or press Ctrl+V.`,
                      `${next.items.length} مورد در کلیپ‌بورد کپی شد. پوشه مقصد را باز کنید و «جای‌گذاری اینجا» یا Ctrl+V را بزنید.`,
                  ),
        );
    }
    function clearClipboard() {
        clearCatalogClipboard();
        setClipboard(null);
    }
    async function pasteClipboard() {
        if (!clipboard || !canPasteClipboard(clipboard, directory, { trash, collection, unavailable })) return;
        const mode = clipboard.mode;
        const count = clipboard.items.length;
        const payload = clipboard.items.map(({ kind, id }) => ({ kind, id }));
        await perform(async () => {
            await mutate('/files/bulk', 'POST', {
                action: mode === 'cut' ? 'move' : 'copy',
                items: payload,
                parent_id: directory,
            });
            if (mode === 'cut') {
                clearCatalogClipboard();
                if (mounted.current) setClipboard(null);
            }
            if (mounted.current) {
                setSelected(new Set());
                setAnchor(null);
                setNotice(
                    mode === 'cut'
                        ? t(`${count} item(s) moved from clipboard.`, `${count} مورد از کلیپ‌بورد منتقل شد.`)
                        : t(`${count} item(s) pasted from clipboard.`, `${count} مورد از کلیپ‌بورد جای‌گذاری شد.`),
                );
                setRevision((n) => n + 1);
            }
        });
    }
    async function controlDownload(id: string, command: 'pause' | 'resume' | 'cancel' | 'evict') {
        if (
            (command === 'cancel' || command === 'evict') &&
            !window.confirm(
                t(
                    'Remove the shared local download cache? The stored Telegram file is not deleted.',
                    'کش محلی مشترک حذف شود؟ فایل ذخیره‌شده در تلگرام حذف نمی‌شود.',
                ),
            )
        )
            return;
        await perform(async () => {
            const status = await mutate<DownloadStatus>(
                '/files/' +
                    id +
                    '/download-status' +
                    (files.data.find((f) => f.id === id)?.current_version === undefined
                        ? ''
                        : '?version=' + files.data.find((f) => f.id === id)?.current_version),
                'PATCH',
                {
                    action: command,
                },
            );
            if (mounted.current) setDownloads((old) => ({ ...old, [id]: status }));
            window.dispatchEvent(new Event('roxifile:transfer-refresh'));
        });
    }
    async function prepareDownload(id: string) {
        await perform(async () => {
            const status = await mutate<DownloadStatus>(
                '/files/' +
                    id +
                    '/download-status' +
                    (files.data.find((f) => f.id === id)?.current_version === undefined
                        ? ''
                        : '?version=' + files.data.find((f) => f.id === id)?.current_version),
                'POST',
            );
            if (mounted.current) setDownloads((old) => ({ ...old, [id]: status }));
            window.dispatchEvent(new Event('roxifile:transfer-refresh'));
        });
    }
    useEffect(() => {
        const pending = Object.entries(downloads)
            .filter(([, s]) => ['queued', 'retry_waiting', 'removing'].includes(s.state))
            .map(([id]) => id);
        if (!pending.length || busy) return;
        const controller = new AbortController();
        const timer = window.setTimeout(() => {
            void Promise.all(
                pending.map(
                    async (id) =>
                        [
                            id,
                            await json<DownloadStatus>(
                                '/files/' +
                                    id +
                                    '/download-status' +
                                    (files.data.find((f) => f.id === id)?.current_version === undefined
                                        ? ''
                                        : '?version=' + files.data.find((f) => f.id === id)?.current_version),
                                {
                                    signal: controller.signal,
                                },
                            ),
                        ] as const,
                ),
            )
                .then((results) => {
                    if (!controller.signal.aborted) setDownloads((old) => ({ ...old, ...Object.fromEntries(results) }));
                })
                .catch((e: unknown) => {
                    if (!controller.signal.aborted) setError(errorLabel(e, locale));
                });
        }, 2000);
        return () => {
            controller.abort();
            window.clearTimeout(timer);
        };
    }, [downloads, busy, locale, files.data]);
    async function more(kind: 'folders' | 'files') {
        await perform(async () => {
            if (kind === 'folders' && folders.next_cursor) {
                const page = await json<Page<Folder>>(
                    url('/directories', directory, trash, folders.next_cursor, global_trash, perPage),
                );
                if (mounted.current)
                    setFolders((old) => ({
                        ...old,
                        data: [...old.data, ...page.data.filter((f) => !old.data.some((x) => x.id === f.id))],
                        next_cursor: page.next_cursor,
                    }));
            } else if (kind === 'files' && files.next_cursor) {
                const page = await json<Page<FileEntry>>(filesUrl(files.next_cursor));
                if (mounted.current)
                    setFiles((old) => ({
                        ...old,
                        data: [...old.data, ...page.data.filter((f) => !old.data.some((x) => x.id === f.id))],
                        next_cursor: page.next_cursor,
                    }));
            }
        });
    }
    const label = (kind: Action['kind']) =>
        ({
            create: t('New folder', 'پوشه جدید'),
            rename: t('Rename', 'تغییر نام'),
            properties: t('Properties', 'مشخصات'),
            versions: t('Versions', 'نسخه‌ها'),
            offline: t('Offline copies', 'نسخه‌های آفلاین'),
            preview: t('Preview', 'پیش‌نمایش'),
            'bulk-metadata': t('Bulk metadata', 'فراداده گروهی'),
            move: t('Move', 'انتقال'),
            copy: t('Copy', 'کپی'),
            trash: t('Move to trash', 'انتقال به سطل زباله'),
            restore: t('Restore', 'بازیابی'),
            purge: t('Delete permanently', 'حذف دائمی'),
        })[kind];
    async function startFolderOfflineSync(folder: Folder) {
        if (!offline_owner || folderSyncAbort.current) return;
        const controller = new AbortController();
        folderSyncAbort.current = controller;
        setFolderSync({
            folderName: folder.name,
            progress: { completed: 0, total: 0, currentFileName: '', currentPercent: 0 },
        });
        try {
            const collected: FileEntry[] = [];
            let cursor: string | undefined;
            for (let pageIdx = 0; pageIdx < 5; pageIdx++) {
                const page = await json<Page<FileEntry>>(url('/files/verified', folder.id, false, cursor, false, 100), {
                    signal: controller.signal,
                });
                collected.push(...page.data.filter((item) => !item.trashed));
                if (!page.next_cursor) break;
                cursor = page.next_cursor;
            }
            if (collected.length === 0) {
                toast.info(t('This folder has no files to save offline.', 'این پوشه فایلی برای ذخیره آفلاین ندارد.'));
                return;
            }
            const res = await syncFolderForOffline(offline_owner, collected, controller.signal, (progress) =>
                setFolderSync({ folderName: folder.name, progress }),
            );
            const parts: string[] = [];
            if (res.downloaded > 0) parts.push(t(`${res.downloaded} saved`, `${res.downloaded} ذخیره شد`));
            if (res.updated > 0) parts.push(t(`${res.updated} updated`, `${res.updated} به‌روزرسانی شد`));
            if (res.alreadyUpToDate > 0)
                parts.push(t(`${res.alreadyUpToDate} already up to date`, `${res.alreadyUpToDate} از قبل به‌روز`));
            if (res.skippedOversize > 0)
                parts.push(t(`${res.skippedOversize} over 64 MB`, `${res.skippedOversize} بیش از ۶۴ مگابایت`));
            if (res.skippedBudget > 0)
                parts.push(t(`${res.skippedBudget} skipped (full)`, `${res.skippedBudget} رد شد (کمبود فضا)`));
            if (res.failed > 0) parts.push(t(`${res.failed} failed`, `${res.failed} ناموفق`));
            if (res.failed > 0) {
                toast.error(parts.join(' · '));
            } else {
                toast.success(parts.join(' · ') || t('Folder synced offline.', 'پوشه برای آفلاین همگام‌سازی شد.'));
            }
        } catch (err) {
            if (!controller.signal.aborted) {
                toast.error(formatOfflineError(err, locale));
            } else {
                toast.info(t('Folder sync cancelled.', 'همگام‌سازی پوشه لغو شد.'));
            }
        } finally {
            folderSyncAbort.current = null;
            if (mounted.current) setFolderSync(null);
        }
    }
    function operationButtons(items: Entry[], contextMenu = false) {
        const single = items.length === 1 ? items[0] : null;
        const icons: Record<Action['kind'], LucideIcon> = {
            create: FolderPlus,
            preview: Eye,
            properties: Info,
            versions: History,
            offline: HardDriveDownload,
            'bulk-metadata': Tags,
            rename: Pencil,
            move: FolderInput,
            copy: Copy,
            trash: Trash2,
            restore: RotateCcw,
            purge: Trash2,
        };
        function render(kind: Action['kind'], onSelect: () => void) {
            const Icon = icons[kind];
            if (contextMenu)
                return (
                    <button
                        key={kind}
                        role="menuitem"
                        className="flex w-full items-center gap-2 rounded-md px-3 py-2 text-start text-sm hover:bg-accent focus-visible:outline-2 focus-visible:outline-ring disabled:opacity-50"
                        disabled={unavailable}
                        onClick={onSelect}
                    >
                        <Icon className="size-4 shrink-0" aria-hidden="true" />
                        {label(kind)}
                    </button>
                );
            return (
                <DropdownMenuItem key={kind} disabled={unavailable} onSelect={onSelect}>
                    <Icon aria-hidden="true" />
                    {label(kind)}
                </DropdownMenuItem>
            );
        }
        return (
            <>
                {!trash &&
                    single?.kind === 'file' &&
                    isPlayableAudioFile(single) &&
                    (contextMenu ? (
                        <>
                            <button
                                key="audio-play"
                                role="menuitem"
                                className="flex w-full items-center gap-2 rounded-md px-3 py-2 text-start text-sm hover:bg-accent focus-visible:outline-2 focus-visible:outline-ring disabled:opacity-50"
                                disabled={unavailable}
                                onClick={() => {
                                    closeMenu();
                                    playAudioFile(single);
                                }}
                            >
                                {player.track?.id === fileTrackId(single.id) && player.playing ? (
                                    <Pause
                                        className="size-4 shrink-0 text-violet-600 dark:text-violet-300"
                                        aria-hidden="true"
                                    />
                                ) : (
                                    <Play
                                        className="size-4 shrink-0 text-violet-600 dark:text-violet-300"
                                        aria-hidden="true"
                                    />
                                )}
                                {player.track?.id === fileTrackId(single.id) && player.playing
                                    ? t('Pause', 'توقف پخش')
                                    : t('Play in Media Player', 'پخش در موزیک‌پلیر')}
                            </button>
                            <button
                                key="audio-next"
                                role="menuitem"
                                className="flex w-full items-center gap-2 rounded-md px-3 py-2 text-start text-sm hover:bg-accent focus-visible:outline-2 focus-visible:outline-ring disabled:opacity-50"
                                disabled={unavailable}
                                onClick={() => {
                                    closeMenu();
                                    playNextAudioFile(single);
                                }}
                            >
                                <ListEnd className="size-4 shrink-0" aria-hidden="true" />
                                {t('Play next', 'پخش بعدی')}
                            </button>
                        </>
                    ) : (
                        <>
                            <DropdownMenuItem
                                key="audio-play"
                                disabled={unavailable}
                                onSelect={() => playAudioFile(single)}
                            >
                                {player.track?.id === fileTrackId(single.id) && player.playing ? (
                                    <Pause className="text-violet-600 dark:text-violet-300" aria-hidden="true" />
                                ) : (
                                    <Play className="text-violet-600 dark:text-violet-300" aria-hidden="true" />
                                )}
                                {player.track?.id === fileTrackId(single.id) && player.playing
                                    ? t('Pause', 'توقف پخش')
                                    : t('Play in Media Player', 'پخش در موزیک‌پلیر')}
                            </DropdownMenuItem>
                            <DropdownMenuItem
                                key="audio-next"
                                disabled={unavailable}
                                onSelect={() => playNextAudioFile(single)}
                            >
                                <ListEnd aria-hidden="true" />
                                {t('Play next', 'پخش بعدی')}
                            </DropdownMenuItem>
                        </>
                    ))}
                {!trash && single?.kind === 'file' && render('preview', () => begin({ kind: 'preview', item: single }))}
                {single?.kind === 'file' && render('properties', () => begin({ kind: 'properties', item: single }))}
                {single?.kind === 'file' && render('versions', () => begin({ kind: 'versions', item: single }))}
                {!trash &&
                    offlineReady &&
                    single?.kind === 'file' &&
                    render('offline', () => begin({ kind: 'offline', item: single }))}
                {!trash &&
                    offlineReady &&
                    single?.kind === 'directory' &&
                    (contextMenu ? (
                        <button
                            key="folder-offline"
                            role="menuitem"
                            data-save-folder-offline
                            className="flex w-full items-center gap-2 rounded-md px-3 py-2 text-start text-sm hover:bg-accent focus-visible:outline-2 focus-visible:outline-ring disabled:opacity-50"
                            disabled={unavailable || folderSync !== null}
                            onClick={() => {
                                closeMenu();
                                void startFolderOfflineSync(single);
                            }}
                        >
                            <HardDriveDownload className="size-4 shrink-0" aria-hidden="true" />
                            {t('Save folder offline', 'ذخیره آفلاین پوشه')}
                        </button>
                    ) : (
                        <DropdownMenuItem
                            key="folder-offline"
                            data-save-folder-offline
                            disabled={unavailable || folderSync !== null}
                            onSelect={() => void startFolderOfflineSync(single)}
                        >
                            <HardDriveDownload aria-hidden="true" />
                            {t('Save folder offline', 'ذخیره آفلاین پوشه')}
                        </DropdownMenuItem>
                    ))}
                {!trash &&
                    items.length > 1 &&
                    items.every((item) => item.kind === 'file' && item.metadata_revision !== undefined) &&
                    render('bulk-metadata', () => begin({ kind: 'bulk-metadata', items: items as FileEntry[] }))}
                {contextMenu && !trash && single && render('rename', () => begin({ kind: 'rename', item: single }))}
                {!trash &&
                    (contextMenu ? (
                        <>
                            <button
                                key="clip-copy"
                                role="menuitem"
                                className="flex w-full items-center gap-2 rounded-md px-3 py-2 text-start text-sm hover:bg-accent focus-visible:outline-2 focus-visible:outline-ring disabled:opacity-50"
                                disabled={unavailable}
                                onClick={() => {
                                    closeMenu();
                                    stageClipboard('copy', items);
                                }}
                            >
                                <Copy className="size-4 shrink-0" aria-hidden="true" />
                                {t('Copy to clipboard', 'کپی در کلیپ‌بورد')}
                            </button>
                            {!collection && (
                                <button
                                    key="clip-cut"
                                    role="menuitem"
                                    className="flex w-full items-center gap-2 rounded-md px-3 py-2 text-start text-sm hover:bg-accent focus-visible:outline-2 focus-visible:outline-ring disabled:opacity-50"
                                    disabled={unavailable}
                                    onClick={() => {
                                        closeMenu();
                                        stageClipboard('cut', items);
                                    }}
                                >
                                    <Scissors className="size-4 shrink-0" aria-hidden="true" />
                                    {t('Cut', 'برش')}
                                </button>
                            )}
                        </>
                    ) : (
                        <>
                            <DropdownMenuItem
                                key="clip-copy"
                                disabled={unavailable}
                                onSelect={() => stageClipboard('copy', items)}
                            >
                                <Copy aria-hidden="true" />
                                {t('Copy to clipboard', 'کپی در کلیپ‌بورد')}
                            </DropdownMenuItem>
                            {!collection && (
                                <DropdownMenuItem
                                    key="clip-cut"
                                    disabled={unavailable}
                                    onSelect={() => stageClipboard('cut', items)}
                                >
                                    <Scissors aria-hidden="true" />
                                    {t('Cut', 'برش')}
                                </DropdownMenuItem>
                            )}
                        </>
                    ))}
                {contextMenu &&
                    (trash ? (['restore', 'purge'] as const) : (['move', 'copy', 'trash'] as const)).map((kind) =>
                        render(kind, () => bulk(kind, items)),
                    )}
            </>
        );
    }
    function navLink(target: string | null, name: string, key: string, active = false) {
        return (
            <Link
                key={key}
                href={url('/files', target, global_trash ? false : trash)}
                aria-current={active ? 'page' : undefined}
                onClick={(e) => {
                    if (unavailable || action) e.preventDefault();
                }}
                {...dropProps(target, name)}
                className={
                    'inline-flex items-center rounded-md px-2 py-1 text-xs wrap-anywhere transition-colors hover:bg-accent focus-visible:outline-2 focus-visible:outline-ring ' +
                    (active
                        ? 'bg-muted/80 font-semibold text-foreground '
                        : 'text-muted-foreground hover:text-foreground ') +
                    (dropTarget === (target ?? 'root') ? 'ring-2 ring-sky-500' : '')
                }
            >
                {name}
            </Link>
        );
    }
    const statusName = (state: DownloadStatus['state']) =>
        ({
            local: t('Local', 'محلی'),
            missing: t('Missing', 'ناموجود'),
            queued: t('Queued', 'در صف'),
            retry_waiting: t('Retry waiting', 'در انتظار تلاش'),
            paused: t('Paused', 'متوقف'),
            removing: t('Removing', 'در حال حذف'),
            ready: t('Ready', 'آماده'),
            failed: t('Failed', 'ناموفق'),
        })[state];

    const columns = useMemo<ColumnDef<FileTableFeatures, Entry>[]>(
        () => [
            {
                id: 'select',
                header: () => (
                    <input
                        ref={headerCheck}
                        type="checkbox"
                        className="size-3.5 rounded accent-primary"
                        aria-label={t('Select loaded entries', 'انتخاب آیتم‌های بارگذاری‌شده')}
                        checked={allChecked}
                        disabled={unavailable || !entries.length}
                        onChange={() => (allChecked ? clearSelection() : selectAll())}
                    />
                ),
                cell: ({ row }) => {
                    const entry = row.original;
                    const key = itemKey(entry);
                    const checked = selected.has(key);
                    return (
                        <input
                            type="checkbox"
                            className="size-3.5 rounded accent-primary"
                            aria-label={t('Select ', 'انتخاب ') + entry.name}
                            checked={checked}
                            disabled={unavailable || (!checked && selection.length >= MAX_SELECTION)}
                            onChange={() => choose(entry, true)}
                        />
                    );
                },
            },
            {
                id: 'name',
                header: () => t('Name', 'نام'),
                cell: ({ row }) => {
                    const entry = row.original;
                    const encrypted = entry.kind === 'file' && isEncryptedCatalogEntry(entry);
                    const isAudio = entry.kind === 'file' && isPlayableAudioFile(entry);
                    const isImage = entry.kind === 'file' && isPreviewableImageFile(entry);
                    const isActiveAudio = isAudio && player.track?.id === fileTrackId(entry.id);
                    const isAudioPlaying = isActiveAudio && player.playing;
                    const versionPin =
                        entry.kind === 'file' && entry.current_version !== undefined
                            ? `?version=${entry.current_version}`
                            : '';
                    return (
                        <div className="flex items-center gap-2.5">
                            {isImage ? (
                                <img
                                    src={`/files/${entry.id}/preview${versionPin}`}
                                    alt=""
                                    loading="lazy"
                                    className="size-9 shrink-0 rounded-lg border border-border/60 object-cover"
                                />
                            ) : isAudio ? (
                                <button
                                    type="button"
                                    data-file-play={entry.id}
                                    aria-label={
                                        isAudioPlaying
                                            ? t(`Pause ${entry.name}`, `توقف ${entry.name}`)
                                            : t(`Play ${entry.name}`, `پخش ${entry.name}`)
                                    }
                                    onClick={() => playAudioFile(entry)}
                                    className={
                                        'inline-flex size-9 shrink-0 items-center justify-center rounded-xl ring-1 ring-inset transition-colors focus-visible:outline-2 focus-visible:outline-ring ' +
                                        (isActiveAudio
                                            ? 'bg-violet-600 text-white ring-violet-500/60'
                                            : 'bg-violet-500/14 text-violet-600 ring-violet-500/25 hover:bg-violet-500/22 dark:bg-violet-400/15 dark:text-violet-300 dark:ring-violet-400/25')
                                    }
                                >
                                    {isAudioPlaying ? (
                                        <Pause className="size-4 fill-current" aria-hidden="true" />
                                    ) : (
                                        <Play className="size-4 translate-x-px fill-current" aria-hidden="true" />
                                    )}
                                </button>
                            ) : (
                                <CatalogIcon
                                    kind={entry.kind}
                                    mime={entry.kind === 'file' ? entry.mime_type : null}
                                    size="md"
                                    encrypted={encrypted}
                                />
                            )}
                            <div className="min-w-0 wrap-anywhere">
                                {entry.kind === 'directory' && !trash ? (
                                    <span className="inline-flex min-w-0 items-center gap-1.5">
                                        <Link
                                            className="text-[13px] font-medium hover:underline"
                                            href={url('/files', entry.id)}
                                            onClick={(e) => {
                                                if (unavailable) e.preventDefault();
                                            }}
                                        >
                                            {entry.name}
                                        </Link>
                                        <Badge
                                            variant="outline"
                                            data-protection-badge="standard-folder"
                                            title={protectionBadgeCopy('standard-folder', locale).title}
                                            className="hidden shrink-0 px-1.5 py-0 text-[10px] font-normal text-muted-foreground sm:inline-flex"
                                        >
                                            {protectionBadgeCopy('standard-folder', locale).label}
                                        </Badge>
                                    </span>
                                ) : (
                                    <span className="inline-flex min-w-0 items-center gap-1.5 text-[13px] font-medium">
                                        <span className={isActiveAudio ? 'text-violet-700 dark:text-violet-300' : ''}>
                                            {entry.name}
                                        </span>
                                        {isAudioPlaying && (
                                            <AudioLines
                                                className="size-3.5 shrink-0 animate-pulse text-violet-600 dark:text-violet-300"
                                                aria-hidden="true"
                                            />
                                        )}
                                        {encrypted ? (
                                            <Badge
                                                variant="outline"
                                                data-encrypted-badge="true"
                                                data-protection-badge="protected"
                                                title={protectionBadgeCopy('protected', locale).title}
                                                className="inline-flex shrink-0 items-center gap-1 border-emerald-500/30 bg-emerald-500/10 px-1.5 py-0 text-[10px] text-emerald-700 dark:text-emerald-300"
                                            >
                                                <LockKeyhole className="size-2.5" aria-hidden="true" />
                                                {protectionBadgeCopy('protected', locale).label}
                                            </Badge>
                                        ) : (
                                            entry.kind === 'file' && (
                                                <Badge
                                                    variant="outline"
                                                    data-protection-badge="standard"
                                                    title={protectionBadgeCopy('standard', locale).title}
                                                    className="hidden shrink-0 px-1.5 py-0 text-[10px] font-normal text-muted-foreground sm:inline-flex"
                                                >
                                                    {protectionBadgeCopy('standard', locale).label}
                                                </Badge>
                                            )
                                        )}
                                        {entry.kind === 'file' && !trash && pinnedFileIds.has(entry.id) && (
                                            <HardDriveDownload
                                                data-offline-pinned="true"
                                                className="size-3.5 shrink-0 text-emerald-600 dark:text-emerald-400"
                                                aria-label={t('Available offline', 'در دسترس آفلاین')}
                                            />
                                        )}
                                    </span>
                                )}
                                {entry.kind === 'file' && entry.original_name !== entry.name ? (
                                    <span className="block text-[11px] font-normal text-muted-foreground">
                                        {entry.original_name}
                                    </span>
                                ) : (
                                    <span className="block text-[11px] font-normal text-muted-foreground xl:hidden">
                                        {humanFileTypeLabel(entry, locale)}
                                    </span>
                                )}
                                {entry.kind === 'file' && (
                                    <span
                                        className="block font-mono text-[11px] font-normal text-muted-foreground xl:hidden"
                                        dir="ltr"
                                    >
                                        {sizeLabel(entry.size_bytes)}
                                    </span>
                                )}
                                {global_trash && entry.original_location !== undefined && (
                                    <span className="block break-all text-[11px] font-normal text-muted-foreground">
                                        {t('Original location:', 'مسیر اصلی:')} <bdi>{entry.original_location}</bdi>
                                    </span>
                                )}
                                {entry.kind === 'file' && entry.tags.length > 0 && (
                                    <span className="mt-1 flex flex-wrap gap-1" aria-label={t('Tags', 'برچسب‌ها')}>
                                        {entry.tags.map((tag, index) => (
                                            <Badge
                                                key={index}
                                                variant="secondary"
                                                className="max-w-full whitespace-normal wrap-anywhere px-1.5 py-0 text-[11px] font-normal"
                                            >
                                                {tag}
                                            </Badge>
                                        ))}
                                    </span>
                                )}
                            </div>
                        </div>
                    );
                },
            },
            {
                id: 'size',
                header: () => t('Size', 'حجم'),
                cell: ({ row }) => {
                    const entry = row.original;
                    return entry.kind === 'file' ? sizeLabel(entry.size_bytes) : '—';
                },
            },
            {
                id: 'type',
                header: () => t('Type', 'نوع'),
                cell: ({ row }) => {
                    const entry = row.original;
                    return (
                        <span title={entry.kind === 'file' ? entry.mime_type : undefined}>
                            {humanFileTypeLabel(entry, locale)}
                        </span>
                    );
                },
            },
            {
                id: 'actions',
                header: () => t('Actions', 'عملیات'),
                cell: ({ row }) => {
                    const entry = row.original;
                    const key = itemKey(entry);
                    const status = entry.kind === 'file' ? downloads[entry.id] : undefined;
                    return (
                        <div className="flex min-w-0 flex-wrap items-center justify-end gap-1 [&_button]:h-auto [&_button]:min-h-8 [&_button]:max-w-full [&_button]:whitespace-normal [&_button]:wrap-anywhere [&_a]:h-auto [&_a]:min-h-8 [&_a]:max-w-full [&_a]:whitespace-normal">
                            {!trash && entry.kind === 'file' && (
                                <IconButton
                                    icon={Star}
                                    className={
                                        entry.favorite
                                            ? 'text-amber-500 hover:text-amber-600 dark:text-amber-300 [&_svg]:fill-current'
                                            : 'text-muted-foreground hover:text-amber-500'
                                    }
                                    aria-pressed={!!entry.favorite}
                                    label={
                                        entry.favorite
                                            ? t('Remove favorite', 'حذف از علاقه‌مندی‌ها')
                                            : t('Add favorite', 'افزودن به علاقه‌مندی‌ها')
                                    }
                                    disabled={unavailable}
                                    onClick={() => void toggleFavorite(entry)}
                                />
                            )}
                            {!trash &&
                                entry.kind === 'file' &&
                                (status?.state === 'local' || status?.state === 'ready' ? (
                                    <a
                                        className={buttonVariants({
                                            variant: 'ghost',
                                            size: 'icon',
                                            className: 'relative size-8',
                                        })}
                                        aria-label={t('Download', 'دانلود')}
                                        title={t('Download', 'دانلود')}
                                        href={
                                            '/files/' +
                                            entry.id +
                                            '/download' +
                                            (entry.current_version === undefined
                                                ? ''
                                                : '?version=' + entry.current_version)
                                        }
                                        download={entry.name}
                                    >
                                        <Download className="size-4" aria-hidden="true" />
                                        <span className="sr-only">{t('Download', 'دانلود')}</span>
                                    </a>
                                ) : (
                                    <IconButton
                                        icon={Download}
                                        label={t('Prepare download', 'آماده‌سازی دانلود')}
                                        disabled={unavailable || status?.state === 'removing'}
                                        onClick={() => void prepareDownload(entry.id)}
                                    />
                                ))}
                            {!trash && entry.kind === 'file' && status && (
                                <>
                                    {status.state === 'queued' && (
                                        <button
                                            className={button}
                                            disabled={unavailable}
                                            onClick={() => void controlDownload(entry.id, 'pause')}
                                        >
                                            {t('Pause', 'توقف')}
                                        </button>
                                    )}
                                    {status.state === 'paused' && (
                                        <button
                                            className={button}
                                            disabled={unavailable}
                                            onClick={() => void controlDownload(entry.id, 'resume')}
                                        >
                                            {t('Resume', 'ادامه')}
                                        </button>
                                    )}
                                    {['queued', 'paused', 'failed'].includes(status.state) && (
                                        <button
                                            className={button}
                                            disabled={unavailable}
                                            onClick={() => void controlDownload(entry.id, 'cancel')}
                                        >
                                            {t('Cancel cache', 'لغو کش')}
                                        </button>
                                    )}
                                    {status.state === 'ready' && (
                                        <button
                                            className={button}
                                            disabled={unavailable}
                                            onClick={() => void controlDownload(entry.id, 'evict')}
                                        >
                                            {t('Evict cache', 'حذف کش')}
                                        </button>
                                    )}
                                    <span role="status" className="self-center text-xs text-muted-foreground">
                                        {statusName(status.state)} · {sizeLabel(status.confirmed_bytes)} /{' '}
                                        {sizeLabel(status.total_bytes)}
                                    </span>
                                </>
                            )}
                            <button
                                className={button}
                                disabled={unavailable}
                                aria-label={t('Actions for ', 'عملیات ') + entry.name}
                                aria-expanded={!!menu?.items.some((i) => itemKey(i) === key)}
                                onClick={(e) => openMenu(e, entry, true)}
                            >
                                <Ellipsis aria-hidden="true" className="size-4" />
                            </button>
                        </div>
                    );
                },
            },
        ],
        [
            allChecked,
            downloads,
            entries.length,
            global_trash,
            locale,
            menu,
            pinnedFileIds,
            playAudioFile,
            player.playing,
            player.track?.id,
            selected,
            selection.length,
            trash,
            unavailable,
        ],
    );

    const table = useTable({
        features: fileTableFeatures,
        data: visibleEntries,
        columns,
        getRowId: (entry) => itemKey(entry),
    });
    const tableRows = table.getRowModel().rows;
    const shouldVirtualize = !showLoading && tableRows.length >= VIRTUALIZE_THRESHOLD;
    const rowVirtualizer = useVirtualizer({
        count: shouldVirtualize ? tableRows.length : 0,
        getScrollElement: () => scrollRef.current,
        estimateSize: () => 48,
        overscan: 10,
    });
    const virtualItems = shouldVirtualize ? rowVirtualizer.getVirtualItems() : [];
    const visibleTableRows = shouldVirtualize
        ? virtualItems.length > 0
            ? virtualItems.map((item) => tableRows[item.index])
            : tableRows.slice(0, 30)
        : tableRows;
    const topSpacerPx = shouldVirtualize && virtualItems.length > 0 ? virtualItems[0].start : 0;
    const bottomSpacerPx =
        shouldVirtualize && virtualItems.length > 0
            ? Math.max(0, rowVirtualizer.getTotalSize() - virtualItems[virtualItems.length - 1].end)
            : 0;

    function headerClass(colId: string) {
        switch (colId) {
            case 'select':
                return 'w-9 px-2.5 py-2';
            case 'name':
                return 'px-2.5 py-2 text-start font-medium';
            case 'size':
                return 'hidden w-24 px-2.5 py-2 text-start font-medium xl:table-cell';
            case 'type':
                return 'hidden w-36 px-2.5 py-2 text-start font-medium xl:table-cell';
            default:
                return 'w-32 px-2.5 py-2 text-end font-medium sm:w-36';
        }
    }

    function cellClass(colId: string) {
        switch (colId) {
            case 'select':
                return 'px-2.5 py-1.5 align-middle';
            case 'name':
                return 'min-w-0 px-2.5 py-1.5 align-middle font-medium';
            case 'size':
                return 'hidden px-2.5 py-1.5 text-start font-mono text-xs tabular-nums text-muted-foreground xl:table-cell';
            case 'type':
                return 'hidden truncate px-2.5 py-1.5 text-xs text-muted-foreground xl:table-cell';
            default:
                return 'px-2 py-1.5 align-middle';
        }
    }

    function renderEntryRow(row: Row<FileTableFeatures, Entry>) {
        const entry = row.original;
        const key = itemKey(entry);
        const checked = selected.has(key);
        const isActiveAudioRow =
            entry.kind === 'file' && isPlayableAudioFile(entry) && player.track?.id === fileTrackId(entry.id);
        return (
            <tr
                key={key}
                data-entry={key}
                tabIndex={0}
                aria-selected={checked}
                className={
                    'cursor-default outline-none transition-colors focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring ' +
                    (checked
                        ? 'bg-primary/[0.06] dark:bg-primary/[0.11] '
                        : isActiveAudioRow
                          ? 'bg-violet-500/[0.06] hover:bg-violet-500/[0.1] '
                          : 'hover:bg-muted/45 ') +
                    (isClipboardCutItem(clipboard, entry.kind, entry.id) ? 'opacity-60 ' : '') +
                    (entry.kind === 'directory' && dropTarget === entry.id ? 'ring-2 ring-inset ring-sky-500' : '')
                }
                onClick={(e) => {
                    if (!interactive(e.target)) {
                        e.currentTarget.focus();
                        choose(entry, e.ctrlKey || e.metaKey, e.shiftKey);
                    }
                }}
                onDoubleClick={(e) => {
                    if (!interactive(e.target) && !trash) {
                        if (entry.kind === 'directory') go(entry.id, false);
                        else begin({ kind: 'preview', item: entry });
                    }
                }}
                onContextMenu={(e) => openMenu(e, entry)}
                onKeyDown={(e) => {
                    if (e.target === e.currentTarget && e.key === ' ') {
                        e.preventDefault();
                        setInspectorItem((prev) => (prev && itemKey(prev) === key ? null : entry));
                    } else if (
                        e.target === e.currentTarget &&
                        (e.key === 'ContextMenu' || (e.shiftKey && e.key === 'F10'))
                    ) {
                        e.preventDefault();
                        const rect = e.currentTarget.getBoundingClientRect();
                        menuTrigger.current = e.currentTarget;
                        const items = checked ? selection : [entry];
                        if (!checked) {
                            setSelected(new Set([key]));
                            setAnchor(key);
                        }
                        if (!unavailable && !action)
                            setMenu({
                                items,
                                x: Math.max(8, Math.min(rect.left, window.innerWidth - 216)),
                                y: Math.max(8, Math.min(rect.bottom, window.innerHeight - 250)),
                            });
                    }
                }}
                draggable={!trash && !collection && !unavailable}
                onDragStart={(e) => startDrag(e, entry)}
                onDragEnd={() => {
                    drag.current = [];
                    setDropTarget(null);
                }}
                {...(entry.kind === 'directory' ? dropProps(entry.id, entry.name) : {})}
            >
                {row.getAllCells().map((cell) => (
                    <td
                        key={cell.id}
                        className={cellClass(cell.column.id)}
                        dir={cell.column.id === 'size' ? 'ltr' : undefined}
                    >
                        {flexRender(cell.column.columnDef.cell, cell.getContext())}
                    </td>
                ))}
            </tr>
        );
    }

    const canAcceptExternalDrop = !trash && !collection && !unavailable && !action;
    const isExternalFileDrag = (event: DragEvent) =>
        canAcceptExternalDrop &&
        event.dataTransfer.types.includes('Files') &&
        !event.dataTransfer.types.includes('application/x-roxifile-catalog');

    return (
        <main
            ref={mainRef}
            dir={locale === 'fa' ? 'rtl' : 'ltr'}
            lang={locale}
            className="relative min-h-full"
            onDragEnter={(event) => {
                if (!isExternalFileDrag(event)) return;
                event.preventDefault();
                setExternalDragDepth((d) => d + 1);
            }}
            onDragOver={(event) => {
                if (!isExternalFileDrag(event)) return;
                event.preventDefault();
                event.dataTransfer.dropEffect = 'copy';
            }}
            onDragLeave={(event) => {
                if (!isExternalFileDrag(event)) return;
                setExternalDragDepth((d) => Math.max(0, d - 1));
            }}
            onDrop={(event) => {
                if (!isExternalFileDrag(event)) return;
                event.preventDefault();
                setExternalDragDepth(0);
                const items = Array.from(event.dataTransfer.items).filter((item) => item.kind === 'file') as DropItem[];
                void readDroppedFiles(items)
                    .then((dropped) => {
                        if (dropped.length > 0) {
                            window.dispatchEvent(
                                new CustomEvent('roxifile:drop-files', { detail: { files: dropped } }),
                            );
                        }
                    })
                    .catch((e: unknown) => {
                        toast.error(
                            e instanceof Error
                                ? e.message
                                : t('Could not read dropped files.', 'خواندن فایل‌های رهاشده ناموفق بود.'),
                        );
                    });
            }}
        >
            {externalDragDepth > 0 && canAcceptExternalDrop && (
                <div
                    data-files-drop-overlay
                    className="dropzone-active pointer-events-none absolute inset-2 z-30 flex flex-col items-center justify-center gap-2.5 overflow-hidden rounded-2xl border-2 border-dashed border-primary bg-primary/10 backdrop-blur-[2px]"
                >
                    <Sparkles
                        className="dropzone-spark-1 absolute start-[18%] top-[24%] size-5 text-amber-500"
                        aria-hidden="true"
                    />
                    <Sparkles
                        className="dropzone-spark-2 absolute end-[20%] top-[28%] size-4 text-sky-500"
                        aria-hidden="true"
                    />
                    <Sparkles
                        className="dropzone-spark-3 absolute bottom-[26%] start-[26%] size-4 text-primary"
                        aria-hidden="true"
                    />
                    <span className="dropzone-bounce inline-flex">
                        <IconBadge icon={UploadCloud} tone="sky" size="md" />
                    </span>
                    <div className="space-y-0.5 text-center">
                        <p className="text-base font-semibold text-foreground">
                            {t('Drop it — I got it!', 'ولش کن اینجا، بقیش با من!')}
                        </p>
                        <p className="text-xs text-muted-foreground">
                            {t(
                                'Files & folders fly straight into your upload queue',
                                'فایل‌ها و پوشه‌ها مستقیم می‌پرن توی صف آپلود',
                            )}
                        </p>
                    </div>
                </div>
            )}
            <Head title={t('Files — RoxiFile', 'فایل‌ها — RoxiFile')} />
            <div className="workspace-frame workspace-page gap-2">
                <header className="flex min-w-0 flex-col gap-1.5" data-file-header>
                    <div className="flex h-8 min-w-0 items-center justify-between gap-2">
                        <div className="flex min-w-0 items-center gap-2">
                            <h1 className="page-title min-w-0 truncate">
                                {collection === 'favorites'
                                    ? t('Favorites', 'علاقه‌مندی‌ها')
                                    : collection === 'recent'
                                      ? t('Recent additions', 'فایل‌های اخیر')
                                      : collection === 'duplicates'
                                        ? t('Matching content', 'محتوای مشابه')
                                        : trash
                                          ? global_trash
                                              ? t('Global trash', 'سطل زباله سراسری')
                                              : t('Trash', 'سطل زباله')
                                          : t('Files', 'فایل‌ها')}
                            </h1>
                            {!loading && entries.length > 0 && (
                                <span className="hidden rounded-full border border-border/70 bg-muted/50 px-2.5 py-0.5 text-[11px] font-medium tabular-nums text-muted-foreground sm:inline-flex">
                                    {folderSummary.folderCount > 0 && folderSummary.fileCount > 0
                                        ? t(
                                              `${folderSummary.folderCount} folders · ${folderSummary.fileCount} files`,
                                              `${folderSummary.folderCount} پوشه · ${folderSummary.fileCount} فایل`,
                                          )
                                        : entries.length}
                                </span>
                            )}
                        </div>
                        <div
                            className={
                                'flex h-7 w-32 shrink-0 items-center justify-end gap-1 ' +
                                (!selection.length ? 'invisible' : '')
                            }
                        >
                            <span
                                aria-live="polite"
                                className="inline-flex h-6 items-center rounded-full border border-border/80 bg-muted/70 px-2 text-[11px] font-medium tabular-nums"
                            >
                                {selection.length} {t('selected', 'انتخاب شده')}
                            </span>
                            <IconButton
                                label={t('Clear', 'لغو انتخاب')}
                                icon={X}
                                className="size-7"
                                disabled={unavailable || !selection.length}
                                onClick={clearSelection}
                            />
                        </div>
                    </div>
                    <div
                        className="flex h-10 items-center gap-0.5 rounded-xl border border-border/75 bg-card/95 px-1 shadow-2xs backdrop-blur-sm sm:gap-1.5 sm:px-1.5"
                        role="toolbar"
                        aria-label={t('File actions', 'عملیات فایل')}
                    >
                        {trash && (
                            <IconButton
                                label={t('Active files', 'فایل‌های فعال')}
                                icon={ArrowLeft}
                                className="max-[360px]:size-7"
                                disabled={unavailable || !!action}
                                onClick={() => go(directory, false)}
                            />
                        )}
                        {!trash && !collection && (
                            <>
                                <Button
                                    type="button"
                                    size="sm"
                                    variant="default"
                                    fx="upload"
                                    aria-label={t('Upload', 'بارگذاری')}
                                    title={t('Upload', 'بارگذاری')}
                                    className="group/up h-8 shrink-0 gap-1.5 rounded-lg px-2.5 shadow-2xs max-md:size-8 max-md:px-0 max-[360px]:size-7"
                                    disabled={unavailable || !!action}
                                    onClick={() => window.dispatchEvent(new Event('roxifile:open-upload'))}
                                >
                                    <Upload
                                        className="size-3.5 shrink-0 transition-transform duration-200 group-hover/up:-translate-y-0.5"
                                        aria-hidden="true"
                                    />
                                    <span className="max-md:sr-only">{t('Upload', 'بارگذاری')}</span>
                                </Button>
                                <Button
                                    type="button"
                                    size="sm"
                                    variant="outline"
                                    fx="pop"
                                    aria-label={label('create')}
                                    title={label('create')}
                                    className="h-8 shrink-0 gap-1.5 rounded-lg border-amber-500/30 bg-amber-500/[0.06] px-2.5 text-amber-700 hover:bg-amber-500/12 hover:text-amber-800 max-md:size-8 max-md:px-0 max-[360px]:size-7 dark:text-amber-300"
                                    disabled={unavailable || !!action}
                                    onClick={() => begin({ kind: 'create' })}
                                >
                                    <FolderPlus className="size-3.5 shrink-0" aria-hidden="true" />
                                    <span className="max-md:sr-only">{label('create')}</span>
                                </Button>
                                <span
                                    aria-hidden="true"
                                    className="mx-0.5 h-4 w-px shrink-0 bg-border/80 max-[360px]:mx-0"
                                />
                            </>
                        )}
                        {!trash && (
                            <>
                                <IconButton
                                    label={label('copy')}
                                    icon={Copy}
                                    fx="pop"
                                    className="max-[360px]:size-7"
                                    disabled={unavailable || !selection.length}
                                    onClick={() => bulk('copy')}
                                />
                                <IconButton
                                    label={label('move')}
                                    icon={FolderInput}
                                    fx="pop"
                                    className="max-[360px]:size-7"
                                    disabled={unavailable || !selection.length}
                                    onClick={() => bulk('move')}
                                />
                                <IconButton
                                    label={label('rename')}
                                    icon={Pencil}
                                    fx="pop"
                                    className="max-[360px]:size-7"
                                    disabled={unavailable || selection.length !== 1}
                                    onClick={() => begin({ kind: 'rename', item: selection[0] })}
                                />
                            </>
                        )}
                        <IconButton
                            label={label(trash ? 'restore' : 'trash')}
                            icon={trash ? RotateCcw : Trash2}
                            fx={trash ? 'refresh' : 'trash'}
                            className="max-[360px]:size-7"
                            disabled={unavailable || !selection.length}
                            onClick={() => bulk(trash ? 'restore' : 'trash')}
                        />
                        {trash && (
                            <IconButton
                                label={label('purge')}
                                icon={Trash2}
                                fx="trash"
                                className="text-danger-text max-[360px]:size-7"
                                disabled={unavailable || !selection.length}
                                onClick={() => bulk('purge')}
                            />
                        )}
                        <div className="ms-auto flex items-center gap-0.5 sm:gap-1">
                            {entries.length > 0 && (
                                <div className="relative hidden w-36 lg:block xl:w-48">
                                    <Search
                                        aria-hidden="true"
                                        className="pointer-events-none absolute start-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted-foreground"
                                    />
                                    <Input
                                        type="search"
                                        value={filterQuery}
                                        onChange={(e) => setFilterQuery(e.target.value)}
                                        aria-label={t('Filter this folder', 'فیلتر این پوشه')}
                                        placeholder={t('Filter items…', 'فیلتر نام یا برچسب…')}
                                        className="h-8 bg-muted/35 ps-8 text-xs"
                                    />
                                </div>
                            )}
                            {entries.length > 1 && (
                                <div className="hidden w-28 shrink-0 xl:block">
                                    <AppSelect
                                        aria-label={t('Sort items', 'مرتب‌سازی')}
                                        className="h-8 bg-muted/35 text-xs"
                                        value={sortBy}
                                        onValueChange={(next) => {
                                            setSortBy(next as FileSortKey);
                                            setSortDir(next === 'size' ? 'desc' : 'asc');
                                        }}
                                        options={[
                                            { value: 'default', label: t('Default', 'پیش‌فرض') },
                                            { value: 'name', label: t('Name', 'نام') },
                                            { value: 'size', label: t('Size', 'حجم') },
                                            { value: 'type', label: t('Type', 'نوع') },
                                            { value: 'favorites', label: t('Favorites', 'علاقه‌مندی') },
                                        ]}
                                    />
                                </div>
                            )}
                            <SegmentedControl
                                aria-label={t('View mode', 'حالت نمایش')}
                                value={viewMode}
                                onValueChange={(next) => {
                                    if (next === 'list' || next === 'grid') handleViewModeChange(next);
                                }}
                                className="hidden sm:inline-flex"
                            >
                                <SegmentedControlItem
                                    value="list"
                                    aria-label={t('List view', 'نمای جدولی')}
                                    className="px-2 py-0.5"
                                >
                                    <ListIcon className="size-3.5" aria-hidden="true" />
                                </SegmentedControlItem>
                                <SegmentedControlItem
                                    value="grid"
                                    aria-label={t('Grid view', 'نمای کارتی')}
                                    className="px-2 py-0.5"
                                >
                                    <LayoutGrid className="size-3.5" aria-hidden="true" />
                                </SegmentedControlItem>
                            </SegmentedControl>
                            <IconButton
                                label={t('Quick inspect (Space)', 'پیش‌نمایش و جزئیات (Space)')}
                                icon={Info}
                                className="hidden sm:inline-flex"
                                disabled={unavailable || selection.length !== 1}
                                onClick={() => setInspectorItem(selection[0] ?? null)}
                            />
                            <IconButton
                                label={t('Refresh', 'تازه‌سازی')}
                                icon={RefreshCw}
                                fx="refresh"
                                className="max-[360px]:size-7"
                                disabled={busy || !!action}
                                onClick={refresh}
                            />
                        </div>
                        <DropdownMenu>
                            <DropdownMenuTrigger
                                render={<Button type="button" variant="ghost" size="icon" />}
                                className="size-8 shrink-0 max-[360px]:size-7"
                                aria-label={t('File tools', 'ابزارهای فایل')}
                                title={t('File tools', 'ابزارهای فایل')}
                                disabled={unavailable || !!action}
                            >
                                <Ellipsis aria-hidden="true" />
                            </DropdownMenuTrigger>
                            <DropdownMenuContent align="end">
                                <DropdownMenuItem
                                    className="sm:hidden"
                                    onSelect={() => handleViewModeChange(viewMode === 'list' ? 'grid' : 'list')}
                                >
                                    {viewMode === 'list' ? (
                                        <LayoutGrid aria-hidden="true" />
                                    ) : (
                                        <ListIcon aria-hidden="true" />
                                    )}
                                    {viewMode === 'list' ? t('Grid view', 'نمای کارتی') : t('List view', 'نمای جدولی')}
                                </DropdownMenuItem>
                                {selection.length === 1 && (
                                    <DropdownMenuItem
                                        className="sm:hidden"
                                        disabled={unavailable}
                                        onSelect={() => setInspectorItem(selection[0] ?? null)}
                                    >
                                        <Info aria-hidden="true" />
                                        {t('Quick inspect', 'پیش‌نمایش و جزئیات')}
                                    </DropdownMenuItem>
                                )}
                                <DropdownMenuSeparator className="sm:hidden" />
                                {selection.length > 0 && (
                                    <>
                                        {operationButtons(selection)}
                                        <DropdownMenuSeparator />
                                    </>
                                )}
                                {entries.length > 1 && (
                                    <>
                                        <DropdownMenuSeparator className="xl:hidden" />
                                        {(
                                            [
                                                ['default', t('Sort: Default', 'مرتب‌سازی: پیش‌فرض')],
                                                ['name', t('Sort: Name', 'مرتب‌سازی: نام')],
                                                ['size', t('Sort: Size', 'مرتب‌سازی: حجم')],
                                                ['type', t('Sort: Type', 'مرتب‌سازی: نوع')],
                                                ['favorites', t('Sort: Favorites', 'مرتب‌سازی: علاقه‌مندی')],
                                            ] as const
                                        ).map(([key, caption]) => (
                                            <DropdownMenuItem
                                                key={key}
                                                className="xl:hidden"
                                                onSelect={() => {
                                                    setSortBy(key);
                                                    setSortDir(key === 'size' ? 'desc' : 'asc');
                                                }}
                                            >
                                                {caption}
                                            </DropdownMenuItem>
                                        ))}
                                    </>
                                )}
                                <DropdownMenuItem
                                    onSelect={() => {
                                        if (!locked.current)
                                            router.visit(
                                                collection === 'duplicates' ? '/files' : '/files?collection=duplicates',
                                            );
                                    }}
                                >
                                    <Copy aria-hidden="true" />
                                    {t('Matching content', 'محتوای مشابه')}
                                </DropdownMenuItem>
                                {!collection && !global_trash && (
                                    <DropdownMenuItem
                                        onSelect={() => {
                                            if (!locked.current)
                                                router.visit(
                                                    trash
                                                        ? url('/files', null, true, undefined, true)
                                                        : url('/files', directory, true),
                                                );
                                        }}
                                    >
                                        <Trash2 aria-hidden="true" />
                                        {trash
                                            ? t('Global trash', 'سطل زباله سراسری')
                                            : t('Folder trash', 'سطل زباله پوشه')}
                                    </DropdownMenuItem>
                                )}
                            </DropdownMenuContent>
                        </DropdownMenu>
                    </div>
                    {!loading &&
                        entries.length > 0 &&
                        (availableKinds.length > 1 || (!trash && folderSummary.audioCount > 0) || hasActiveFilter) && (
                            <div
                                className="flex flex-wrap items-center gap-1.5"
                                aria-label={t('Category filters', 'فیلتر دسته‌بندی')}
                            >
                                {availableKinds.length > 1 && (
                                    <>
                                        <button
                                            type="button"
                                            onClick={() => setKindFilter('all')}
                                            className={
                                                'inline-flex h-6 items-center gap-1 rounded-full border px-2.5 text-[11px] font-medium transition-colors ' +
                                                (kindFilter === 'all'
                                                    ? 'border-primary/40 bg-primary/10 text-primary'
                                                    : 'border-border/75 bg-card text-muted-foreground hover:text-foreground')
                                            }
                                        >
                                            {t('All', 'همه')}
                                            <span className="tabular-nums opacity-75">{entries.length}</span>
                                        </button>
                                        {availableKinds.map(({ kind, count }) => {
                                            const active = kindFilter === kind;
                                            const labelText =
                                                kind === 'folders'
                                                    ? t('Folders', 'پوشه‌ها')
                                                    : kind === 'audio'
                                                      ? t('Audio', 'صدا')
                                                      : kind === 'images'
                                                        ? t('Images', 'تصاویر')
                                                        : kind === 'video'
                                                          ? t('Video', 'ویدیو')
                                                          : kind === 'documents'
                                                            ? t('Docs', 'اسناد')
                                                            : t('Protected', 'محافظت‌شده');
                                            return (
                                                <button
                                                    key={kind}
                                                    type="button"
                                                    onClick={() => setKindFilter(active ? 'all' : kind)}
                                                    className={
                                                        'inline-flex h-6 items-center gap-1 rounded-full border px-2.5 text-[11px] font-medium transition-colors ' +
                                                        (active
                                                            ? 'border-primary/40 bg-primary/10 text-primary'
                                                            : 'border-border/75 bg-card text-muted-foreground hover:text-foreground')
                                                    }
                                                >
                                                    {labelText}
                                                    <span className="tabular-nums opacity-75">{count}</span>
                                                </button>
                                            );
                                        })}
                                    </>
                                )}
                                {hasActiveFilter && (
                                    <button
                                        type="button"
                                        onClick={clearFilters}
                                        className="inline-flex h-6 items-center gap-1 rounded-full border border-dashed px-2 text-[11px] text-muted-foreground hover:text-foreground"
                                    >
                                        <X className="size-3" aria-hidden="true" />
                                        {t('Reset', 'بازنشانی')}
                                    </button>
                                )}
                                {!trash && folderSummary.audioCount > 0 && (
                                    <button
                                        type="button"
                                        data-play-folder-audio
                                        onClick={playAllFolderAudio}
                                        className="ms-auto inline-flex h-6 items-center gap-1.5 rounded-full border border-violet-500/30 bg-violet-500/10 px-2.5 text-[11px] font-medium text-violet-700 transition-colors hover:bg-violet-500/18 dark:text-violet-300"
                                    >
                                        <Play className="size-3 fill-current" aria-hidden="true" />
                                        {t(
                                            `Play audio (${folderSummary.audioCount})`,
                                            `پخش صداها (${folderSummary.audioCount})`,
                                        )}
                                    </button>
                                )}
                            </div>
                        )}
                    {directory && (
                        <Breadcrumb aria-label={t('Breadcrumbs', 'مسیر پوشه')} className="basis-full">
                            <BreadcrumbList className="gap-1">
                                <BreadcrumbItem>
                                    <Button
                                        variant="ghost"
                                        size="sm"
                                        className="h-7 px-2 text-xs"
                                        disabled={unavailable}
                                        onClick={() => go(parent)}
                                    >
                                        <ArrowUp className="size-3.5" aria-hidden="true" />
                                        {t('Up', 'بالا')}
                                    </Button>
                                </BreadcrumbItem>
                                <BreadcrumbItem>{navLink(null, t('My files', 'فایل‌های من'), 'root')}</BreadcrumbItem>
                                {crumbs.map((c) => (
                                    <BreadcrumbItem key={c.id}>
                                        <ChevronRight
                                            aria-hidden="true"
                                            className="size-3.5 text-muted-foreground/70 rtl:rotate-180"
                                        />
                                        {navLink(c.id, c.name, c.id, c.id === directory)}
                                    </BreadcrumbItem>
                                ))}
                            </BreadcrumbList>
                        </Breadcrumb>
                    )}
                </header>
                {clipboard && clipboard.items.length > 0 && !trash && !collection && (
                    <div
                        data-testid="catalog-clipboard-bar"
                        className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-border/80 bg-muted/35 px-3 py-1.5 text-xs"
                    >
                        <div className="flex min-w-0 items-center gap-2 text-muted-foreground">
                            {clipboard.mode === 'cut' ? (
                                <Scissors className="size-3.5 shrink-0" aria-hidden="true" />
                            ) : (
                                <Copy className="size-3.5 shrink-0" aria-hidden="true" />
                            )}
                            <span className="truncate font-medium text-foreground">
                                {clipboard.mode === 'cut'
                                    ? t(
                                          `Cut: ${clipboard.items.length} item(s)`,
                                          `برش‌خورده: ${clipboard.items.length} مورد`,
                                      )
                                    : t(
                                          `Copied: ${clipboard.items.length} item(s)`,
                                          `کپی‌شده: ${clipboard.items.length} مورد`,
                                      )}
                            </span>
                        </div>
                        <div className="flex shrink-0 items-center gap-1.5">
                            <Button
                                type="button"
                                size="sm"
                                variant="secondary"
                                data-testid="catalog-clipboard-paste"
                                className="h-7 gap-1 px-2.5 text-xs"
                                disabled={!canPasteClipboard(clipboard, directory, { trash, collection, unavailable })}
                                onClick={() => void pasteClipboard()}
                            >
                                <ClipboardPaste className="size-3.5" aria-hidden="true" />
                                {t('Paste here', 'جای‌گذاری اینجا')}
                            </Button>
                            <Button
                                type="button"
                                size="sm"
                                variant="ghost"
                                data-testid="catalog-clipboard-clear"
                                className="h-7 px-2 text-xs"
                                disabled={busy || !!action}
                                onClick={clearClipboard}
                            >
                                {t('Clear', 'پاک کردن')}
                            </Button>
                        </div>
                    </div>
                )}
                {folderSync && (
                    <div
                        role="status"
                        data-folder-sync-progress
                        className="flex flex-col gap-2 rounded-xl border border-emerald-500/30 bg-emerald-500/10 p-3 text-xs sm:flex-row sm:items-center sm:justify-between"
                    >
                        <div className="min-w-0 flex-1 space-y-1">
                            <div className="flex flex-wrap items-center justify-between gap-2">
                                <span className="font-medium text-emerald-900 dark:text-emerald-200">
                                    {t(
                                        `Saving folder "${folderSync.folderName}" offline…`,
                                        `در حال ذخیره آفلاین پوشه «${folderSync.folderName}»…`,
                                    )}
                                </span>
                                <span className="tabular-nums text-emerald-800 dark:text-emerald-300">
                                    {folderSync.progress.total > 0
                                        ? `${folderSync.progress.completed}/${folderSync.progress.total}`
                                        : '…'}
                                </span>
                            </div>
                            {folderSync.progress.currentFileName && (
                                <p className="truncate text-[11px] text-muted-foreground">
                                    {folderSync.progress.currentFileName}
                                </p>
                            )}
                            <Progress
                                max={Math.max(1, folderSync.progress.total * 100)}
                                value={
                                    folderSync.progress.total > 0
                                        ? folderSync.progress.completed * 100 + folderSync.progress.currentPercent
                                        : 0
                                }
                                className="h-1.5"
                            />
                        </div>
                        <Button
                            type="button"
                            size="sm"
                            variant="outline"
                            className="h-7 shrink-0 text-xs"
                            onClick={() => folderSyncAbort.current?.abort()}
                        >
                            {t('Cancel', 'لغو')}
                        </Button>
                    </div>
                )}
                {
                    <div
                        ref={scrollRef}
                        data-virtualized={shouldVirtualize ? 'true' : undefined}
                        className={
                            'min-w-0 rounded-xl border border-border/75 bg-card shadow-xs ' +
                            (shouldVirtualize ? 'max-h-[70vh] overflow-auto' : 'overflow-x-auto')
                        }
                    >
                        {viewMode === 'grid' && entries.length > 0 && !showLoading ? (
                            visibleEntries.length === 0 ? (
                                <div className="space-y-3 p-10 text-center text-sm text-muted-foreground">
                                    <p>{t('No items match your current filter.', 'موردی با این فیلتر پیدا نشد.')}</p>
                                    <Button type="button" size="sm" variant="outline" onClick={clearFilters}>
                                        {t('Clear filter', 'پاک کردن فیلتر')}
                                    </Button>
                                </div>
                            ) : (
                                <FileGridView
                                    entries={visibleEntries}
                                    locale={locale}
                                    loading={loading}
                                    showLoading={showLoading}
                                    trash={trash}
                                    collection={collection}
                                    unavailable={unavailable}
                                    selected={selected}
                                    selectionCount={selection.length}
                                    pinnedFileIds={pinnedFileIds}
                                    clipboard={clipboard}
                                    dropTarget={dropTarget}
                                    activeTrackId={player.track?.id ?? null}
                                    isPlaying={player.playing}
                                    sizeLabel={sizeLabel}
                                    onChoose={choose}
                                    onOpenFolder={(id) => go(id, false)}
                                    onPreview={(file) => begin({ kind: 'preview', item: file })}
                                    onPlayAudio={playAudioFile}
                                    onToggleFavorite={(file) => void toggleFavorite(file)}
                                    onInspect={(entry) => setInspectorItem(entry)}
                                    onOpenMenu={openMenu}
                                    onStartDrag={startDrag}
                                    onEndDrag={() => {
                                        drag.current = [];
                                        setDropTarget(null);
                                    }}
                                    dropProps={dropProps}
                                />
                            )
                        ) : (
                            <table
                                ref={listRef}
                                className="w-full table-fixed text-start text-sm"
                                aria-busy={loading || showLoading}
                            >
                                <thead className="sticky top-0 z-10 border-b border-border/75 bg-muted/75 text-xs font-medium text-muted-foreground backdrop-blur-xs">
                                    {table.getHeaderGroups().map((headerGroup) => (
                                        <tr key={headerGroup.id}>
                                            {headerGroup.headers.map((header) => (
                                                <th
                                                    key={header.id}
                                                    scope="col"
                                                    className={headerClass(header.column.id)}
                                                >
                                                    {header.isPlaceholder
                                                        ? null
                                                        : flexRender(
                                                              header.column.columnDef.header,
                                                              header.getContext(),
                                                          )}
                                                </th>
                                            ))}
                                        </tr>
                                    ))}
                                </thead>
                                <tbody
                                    data-updating={loading && !showLoading}
                                    className="divide-y divide-border/60 transition-opacity duration-200 data-[updating=true]:opacity-60"
                                >
                                    {showLoading &&
                                        Array.from({ length: 5 }, (_, index) => {
                                            const nameWidths = ['w-3/5', 'w-1/2', 'w-2/3', 'w-2/5', 'w-3/4'];
                                            const subWidths = ['w-1/4', 'w-1/3', 'w-1/5', 'w-2/5', 'w-1/4'];
                                            const sizeWidths = ['w-10', 'w-12', 'w-14', 'w-9', 'w-12'];
                                            const typeWidths = ['w-14', 'w-20', 'w-16', 'w-24', 'w-14'];
                                            return (
                                                <tr
                                                    key={'loading-' + index}
                                                    aria-hidden="true"
                                                    className="h-11 border-b border-border/60 last:border-b-0"
                                                >
                                                    <td className="px-2.5 py-1.5">
                                                        <Skeleton className="size-3.5" />
                                                    </td>
                                                    <td className="px-2.5 py-1.5">
                                                        <div className="flex items-center gap-2.5">
                                                            <Skeleton className="size-7 shrink-0 rounded-md" />
                                                            <div className="w-full space-y-1.5">
                                                                <Skeleton className={'h-3 ' + nameWidths[index]} />
                                                                <Skeleton
                                                                    className={'h-2 xl:hidden ' + subWidths[index]}
                                                                />
                                                            </div>
                                                        </div>
                                                    </td>
                                                    <td className="hidden px-2.5 py-1.5 xl:table-cell">
                                                        <Skeleton className={'h-3 ' + sizeWidths[index]} />
                                                    </td>
                                                    <td className="hidden px-2.5 py-1.5 xl:table-cell">
                                                        <Skeleton className={'h-3 ' + typeWidths[index]} />
                                                    </td>
                                                    <td className="px-2 py-1.5">
                                                        <Skeleton className="ms-auto size-7 rounded-md" />
                                                    </td>
                                                </tr>
                                            );
                                        })}
                                    {topSpacerPx > 0 && (
                                        <tr aria-hidden="true">
                                            <td colSpan={5} style={{ height: topSpacerPx, padding: 0 }} />
                                        </tr>
                                    )}
                                    {!showLoading && visibleTableRows.map((row) => renderEntryRow(row))}
                                    {bottomSpacerPx > 0 && (
                                        <tr aria-hidden="true">
                                            <td colSpan={5} style={{ height: bottomSpacerPx, padding: 0 }} />
                                        </tr>
                                    )}
                                    {!loading && !showLoading && entries.length > 0 && !visibleEntries.length && (
                                        <tr>
                                            <td
                                                colSpan={5}
                                                className="px-4 py-10 text-center text-sm text-muted-foreground"
                                            >
                                                <div className="flex flex-col items-center gap-2.5">
                                                    <p>
                                                        {t(
                                                            'No items match your current filter.',
                                                            'موردی با این فیلتر پیدا نشد.',
                                                        )}
                                                    </p>
                                                    <Button
                                                        type="button"
                                                        size="sm"
                                                        variant="outline"
                                                        onClick={clearFilters}
                                                    >
                                                        {t('Clear filter', 'پاک کردن فیلتر')}
                                                    </Button>
                                                </div>
                                            </td>
                                        </tr>
                                    )}
                                    {!loading && !showLoading && !entries.length && (
                                        <tr>
                                            <td
                                                colSpan={5}
                                                className="content-arrive px-4 py-10 text-center text-muted-foreground"
                                            >
                                                <div className="mx-auto flex max-w-md flex-col items-center gap-3">
                                                    <IconBadge
                                                        icon={trash ? Trash2 : FolderOpen}
                                                        tone={trash ? 'rose' : 'amber'}
                                                        size="lg"
                                                    />
                                                    <div className="space-y-1">
                                                        <p className="text-sm font-medium text-foreground">
                                                            {error
                                                                ? t(
                                                                      'Unable to load entries.',
                                                                      'بارگذاری آیتم‌ها ناموفق بود.',
                                                                  )
                                                                : trash
                                                                  ? t('Trash is empty.', 'سطل زباله خالی است.')
                                                                  : collection
                                                                    ? t('No matching entries', 'نتیجه‌ای یافت نشد')
                                                                    : t('This folder is empty.', 'این پوشه خالی است.')}
                                                        </p>
                                                        {!error && !trash && !collection && (
                                                            <p className="text-xs text-muted-foreground">
                                                                {t(
                                                                    'Drag files here to upload, or create a folder to organize your space.',
                                                                    'فایل‌ها را اینجا بکشید و رها کنید یا برای نظم‌دهی یک پوشه بسازید.',
                                                                )}
                                                            </p>
                                                        )}
                                                    </div>
                                                    {!error && !trash && !collection && (
                                                        <div className="flex flex-wrap items-center justify-center gap-2 pt-1">
                                                            <Button
                                                                type="button"
                                                                size="sm"
                                                                disabled={unavailable || !!action}
                                                                onClick={() =>
                                                                    window.dispatchEvent(
                                                                        new Event('roxifile:open-upload'),
                                                                    )
                                                                }
                                                            >
                                                                <Upload className="size-3.5" aria-hidden="true" />
                                                                {t('Upload files', 'بارگذاری فایل')}
                                                            </Button>
                                                            <Button
                                                                type="button"
                                                                size="sm"
                                                                variant="outline"
                                                                disabled={unavailable || !!action}
                                                                onClick={() => begin({ kind: 'create' })}
                                                            >
                                                                <FolderPlus
                                                                    className="size-3.5 text-amber-600 dark:text-amber-300"
                                                                    aria-hidden="true"
                                                                />
                                                                {label('create')}
                                                            </Button>
                                                        </div>
                                                    )}
                                                    {!error && !trash && !collection && !directory && (
                                                        <div className="mt-2 grid w-full gap-2 rounded-xl border border-border/70 bg-muted/25 p-3 text-start text-xs sm:grid-cols-2">
                                                            <button
                                                                type="button"
                                                                onClick={() =>
                                                                    window.dispatchEvent(
                                                                        new Event('roxifile:open-onboarding'),
                                                                    )
                                                                }
                                                                className="interactive-card flex items-start gap-2 rounded-lg border border-border/60 bg-card/85 p-2.5 text-start hover:border-primary/40"
                                                            >
                                                                <IconBadge icon={Cloud} tone="sky" size="xs" />
                                                                <div className="min-w-0">
                                                                    <p className="font-medium text-foreground">
                                                                        {t(
                                                                            '1. Quick start (Telegram & first Drive)',
                                                                            '۱. راهنمای شروع سریع (تلگرام و اولین درایو)',
                                                                        )}
                                                                    </p>
                                                                    <p className="text-[11px] text-muted-foreground">
                                                                        {t(
                                                                            'Guided setup for Telegram, Drive, upload & music',
                                                                            'راه‌اندازی سادهٔ تلگرام، درایو، آپلود و موسیقی',
                                                                        )}
                                                                    </p>
                                                                </div>
                                                            </button>
                                                            <Link
                                                                href="/storage-network"
                                                                className="interactive-card flex items-start gap-2 rounded-lg border border-border/60 bg-card/85 p-2.5 hover:border-primary/40"
                                                            >
                                                                <IconBadge
                                                                    icon={HardDriveDownload}
                                                                    tone="emerald"
                                                                    size="xs"
                                                                />
                                                                <div className="min-w-0">
                                                                    <p className="font-medium text-foreground">
                                                                        {t(
                                                                            '2. Pair your devices',
                                                                            '۲. جفت‌سازی دستگاه‌ها',
                                                                        )}
                                                                    </p>
                                                                    <p className="text-[11px] text-muted-foreground">
                                                                        {t(
                                                                            'Scan QR to sync phone & desktop',
                                                                            'با اسکن QR گوشی و دسکتاپ را متصل کنید',
                                                                        )}
                                                                    </p>
                                                                </div>
                                                            </Link>
                                                        </div>
                                                    )}
                                                </div>
                                            </td>
                                        </tr>
                                    )}
                                </tbody>
                            </table>
                        )}
                        {(folders.next_cursor || files.next_cursor) && (
                            <div className="flex gap-2 p-3">
                                {folders.next_cursor && (
                                    <Button
                                        type="button"
                                        size="sm"
                                        variant="outline"
                                        loading={busy}
                                        disabled={unavailable}
                                        onClick={() => void more('folders')}
                                    >
                                        {t('More folders', 'پوشه‌های بیشتر')}
                                    </Button>
                                )}
                                {files.next_cursor && (
                                    <Button
                                        type="button"
                                        size="sm"
                                        variant="outline"
                                        loading={busy}
                                        disabled={unavailable}
                                        onClick={() => void more('files')}
                                    >
                                        {t('More files', 'فایل‌های بیشتر')}
                                    </Button>
                                )}
                            </div>
                        )}
                        {entries.length > 0 && (
                            <div className="flex flex-wrap items-center justify-between gap-2 border-t border-border/60 bg-muted/20 px-3 py-1.5 text-[11px] text-muted-foreground">
                                <span className="tabular-nums">
                                    {hasActiveFilter
                                        ? t(
                                              `Showing ${visibleEntries.length} of ${entries.length} loaded items`,
                                              `نمایش ${visibleEntries.length} از ${entries.length} مورد بارگذاری‌شده`,
                                          )
                                        : t(
                                              `${folderSummary.folderCount} folder(s) · ${folderSummary.fileCount} file(s)`,
                                              `${folderSummary.folderCount} پوشه · ${folderSummary.fileCount} فایل`,
                                          )}
                                </span>
                                {visibleSummary.fileCount > 0 && (
                                    <span dir="ltr" className="font-mono tabular-nums">
                                        {formatBigIntBytes(visibleSummary.totalBytes)}
                                    </span>
                                )}
                            </div>
                        )}
                        {(entries.length > 0 || filePage > 1) && (
                            <PaginationBar
                                collapsible
                                total={files.total ?? files.data.length}
                                page={filePage}
                                perPage={perPage}
                                loadedCount={files.data.length}
                                loadedToPage={loadedToPage}
                                hasMore={hasMoreFiles}
                                loadingMore={loadingMore}
                                autoLoadPaused={autoLoadPaused}
                                disabled={unavailable}
                                locale={locale}
                                onLoadMore={() => void loadMoreFiles()}
                                onPageChange={(next) => {
                                    setFilePage(next);
                                    scrollRef.current?.scrollTo({ top: 0, behavior: 'smooth' });
                                }}
                                onPerPageChange={handlePerPageChange}
                            />
                        )}
                    </div>
                }
                {trash && <DeletionRequests locale={locale} revision={revision} />}
                <FileInspectorSheet
                    item={inspectorItem}
                    locale={locale}
                    trash={trash}
                    offlineReady={offlineReady}
                    isPinned={Boolean(inspectorItem?.kind === 'file' && pinnedFileIds.has(inspectorItem.id))}
                    activeTrackId={player.track?.id ?? null}
                    isPlaying={player.playing}
                    sizeLabel={sizeLabel}
                    onClose={() => setInspectorItem(null)}
                    onPlayAudio={playAudioFile}
                    onPlayNextAudio={playNextAudioFile}
                    onOpenNowPlaying={() => player.openNowPlaying('audio')}
                    onPreview={(file) => begin({ kind: 'preview', item: file })}
                    onProperties={(file) => begin({ kind: 'properties', item: { ...file, kind: 'file' } })}
                    onVersions={(file) => begin({ kind: 'versions', item: file })}
                    onOffline={(file) => begin({ kind: 'offline', item: file })}
                    onRename={(entry) => begin({ kind: 'rename', item: entry })}
                    onTrashOrRestore={(entry) => bulk(trash ? 'restore' : 'trash', [entry])}
                />
                <details className="text-xs text-muted-foreground">
                    <summary className="cursor-pointer py-2">
                        {t('Keyboard shortcuts & download help', 'میان‌برها و راهنمای دانلود')}
                    </summary>
                    <p className="mt-2">
                        {t(
                            'Ctrl/⌘ + A: select loaded · Ctrl/⌘ + C/X/V: copy/cut/paste · Shift: range · F2: rename · Delete: trash · Shift+Delete in trash: permanent deletion · Alt+↑: parent · Esc: clear',
                            'Ctrl/⌘ + A: انتخاب · Ctrl/⌘ + C/X/V: کپی/برش/جای‌گذاری · Shift: انتخاب بازه · F2: تغییر نام · Delete: سطل زباله · Shift+Delete در سطل زباله: حذف دائمی · Alt+↑: پوشه والد · Esc: لغو انتخاب',
                        )}
                    </p>
                    <p className="mt-2">
                        {t(
                            'Prepare download requires the account worker when the content is not cached. Cache removal waits for safe cleanup.',
                            'آماده‌سازی دانلود برای محتوای بدون کش به Worker حساب نیاز دارد. حذف کش پس از پاک‌سازی ایمن انجام می‌شود.',
                        )}
                    </p>
                </details>
            </div>
            {menu && (
                <div
                    ref={menuRef}
                    role="menu"
                    aria-orientation="vertical"
                    aria-label={t('Entry actions', 'عملیات آیتم')}
                    onKeyDown={(e) => {
                        if (e.key === 'Escape') {
                            e.preventDefault();
                            closeMenu();
                            return;
                        }
                        if (e.key === 'Tab') {
                            closeMenu();
                            return;
                        }
                        const items = Array.from(
                            e.currentTarget.querySelectorAll<HTMLButtonElement>('[role="menuitem"]:not([disabled])'),
                        );
                        const idx = items.indexOf(document.activeElement as HTMLButtonElement);
                        const next = nextMenuFocusIndex(idx, items.length, e.key);
                        if (next !== null) {
                            e.preventDefault();
                            items[next]?.focus();
                        }
                    }}
                    className="menu-arrive fixed z-30 w-52 max-w-[calc(100vw-16px)] max-h-[min(80dvh,250px)] overflow-auto rounded-md border bg-popover text-popover-foreground p-1 shadow-md"
                    style={{ left: menu.x, top: menu.y }}
                >
                    <p className="px-3 py-1 text-xs text-muted-foreground">
                        {menu.items.length} {t('selected', 'انتخاب شده')}
                    </p>
                    {operationButtons(menu.items, true)}
                    <button
                        role="menuitem"
                        className="block w-full rounded-md px-3 py-2 text-start text-sm hover:bg-accent focus-visible:outline-2 focus-visible:outline-ring"
                        onClick={closeMenu}
                    >
                        {t('Close', 'بستن')}
                    </button>
                </div>
            )}
            {action && (
                <Modal
                    title={label(action.kind)}
                    busy={busy}
                    locale={locale}
                    size={
                        action.kind === 'preview'
                            ? 'lg'
                            : action.kind === 'properties' || action.kind === 'versions' || action.kind === 'offline'
                              ? 'md'
                              : 'sm'
                    }
                    onClose={() => setAction(null)}
                >
                    {error && (
                        <p
                            role="alert"
                            className="mb-3 rounded-lg border border-destructive/35 bg-destructive/10 px-3 py-2 text-sm text-danger-text"
                        >
                            {error}
                        </p>
                    )}
                    {'items' in action && (
                        <p className="mb-3 text-xs font-medium text-muted-foreground">
                            {action.items.length} {t('selected entries', 'آیتم انتخابی')}
                        </p>
                    )}
                    {action.kind === 'offline' && offline_owner ? (
                        <OfflinePins
                            owner={offline_owner}
                            file={action.item}
                            locale={locale}
                            onBusy={(v) => {
                                locked.current = v;
                                setBusy(v);
                            }}
                            onClose={() => setAction(null)}
                        />
                    ) : action.kind === 'offline' ? null : action.kind === 'versions' ? (
                        <FileVersions
                            id={action.item.id}
                            sources={files.data.filter((f) => f.id !== action.item.id && !f.trashed)}
                            locale={locale}
                            busy={busy}
                            onBusy={(v) => {
                                locked.current = v;
                                setBusy(v);
                            }}
                            onChanged={() => {
                                setAction(null);
                                setRevision((n) => n + 1);
                                window.dispatchEvent(new Event('roxifile:transfer-refresh'));
                            }}
                            onClose={() => setAction(null)}
                        />
                    ) : action.kind === 'preview' ? (
                        <FilePreview
                            key={action.item.id}
                            file={action.item}
                            ownerId={offline_owner}
                            locale={locale}
                            busy={busy}
                            onBusy={(v) => {
                                locked.current = v;
                                setBusy(v);
                            }}
                            onPlayInPlayer={
                                isPlayableAudioFile(action.item) ? () => playAudioFile(action.item) : undefined
                            }
                            onClose={() => setAction(null)}
                        />
                    ) : action.kind === 'bulk-metadata' ? (
                        <BulkMetadataForm
                            locale={locale}
                            busy={busy}
                            onClose={() => setAction(null)}
                            onSubmit={(key, fieldValue) =>
                                void perform(async () => {
                                    await mutate('/files/bulk-metadata', 'PATCH', {
                                        items: action.items.map((i) => ({ id: i.id, revision: i.metadata_revision })),
                                        key,
                                        action: fieldValue === null ? 'remove' : 'set',
                                        ...(fieldValue === null ? {} : { value: fieldValue }),
                                    });
                                    if (mounted.current) {
                                        setNotice(t('Metadata saved.', 'فراداده ذخیره شد.'));
                                        setAction(null);
                                        setRevision((n) => n + 1);
                                    }
                                })
                            }
                        />
                    ) : action.kind === 'properties' ? (
                        <FileProperties
                            onSnapshot={syncProperties}
                            key={action.item.id}
                            id={action.item.id}
                            locale={locale}
                            busy={busy}
                            onBusy={(v) => {
                                locked.current = v;
                                setBusy(v);
                            }}
                            onClose={() => setAction(null)}
                        />
                    ) : (action.kind === 'move' || action.kind === 'copy') && action.destination === undefined ? (
                        <>
                            {action.kind === 'copy' && action.items.length === 1 && action.items[0].kind === 'file' && (
                                <label className="mb-3 block text-sm">
                                    {t('Copy name', 'نام کپی')}
                                    <Input
                                        className="mt-1"
                                        value={value}
                                        maxLength={255}
                                        disabled={busy}
                                        onChange={(e) => setValue(e.target.value)}
                                    />
                                </label>
                            )}
                            <DestinationPicker
                                initial={directory}
                                initialCrumbs={crumbs}
                                forbidden={new Set(action.items.filter((i) => i.kind === 'directory').map((i) => i.id))}
                                locale={locale}
                                busy={busy}
                                invalidName={
                                    action.kind === 'copy' &&
                                    action.items.length === 1 &&
                                    action.items[0].kind === 'file' &&
                                    !value.trim()
                                }
                                onChoose={(id) => void apply(id)}
                                onCancel={() => setAction(null)}
                            />
                        </>
                    ) : (
                        <>
                            {(action.kind === 'create' || action.kind === 'rename') && (
                                <label className="block text-sm">
                                    {t('Name', 'نام')}
                                    <Input
                                        autoFocus
                                        className="mt-1"
                                        value={value}
                                        maxLength={255}
                                        disabled={busy}
                                        onChange={(e) => setValue(e.target.value)}
                                        onKeyDown={(e) => {
                                            if (e.key === 'Enter' && value.trim()) {
                                                e.preventDefault();
                                                void apply();
                                            }
                                        }}
                                    />
                                </label>
                            )}
                            {action.kind === 'move' && (
                                <p className="text-sm">
                                    {t('Move selected entries to ', 'انتقال آیتم‌ها به ')}
                                    <strong>{action.destinationName}</strong>?
                                </p>
                            )}
                            {action.kind === 'trash' && (
                                <p className="text-sm">
                                    {t(
                                        'Move selected entries to trash? Stored content is not deleted.',
                                        'آیتم‌های انتخاب‌شده به سطل زباله منتقل شوند؟ محتوا حذف نمی‌شود.',
                                    )}
                                </p>
                            )}
                            {action.kind === 'restore' && (
                                <p className="text-sm">
                                    {t(
                                        'Restore selected entries to their original location?',
                                        'آیتم‌ها به محل اصلی بازگردند؟',
                                    )}
                                </p>
                            )}
                            {action.kind === 'purge' && (
                                <div className="space-y-3 rounded-xl border border-destructive/35 bg-destructive/8 p-3.5">
                                    <p className="text-sm leading-relaxed text-danger-text">
                                        {t(
                                            'This permanently deletes catalog entries, including descendants. The last reference queues provider deletion. This cannot be undone. Telegram deletion is not yet confirmed.',
                                            'رکوردهای انتخابی و زیرمجموعه‌های آن‌ها برای همیشه حذف می‌شوند. آخرین Reference درخواست حذف از فضای ذخیره‌سازی ایجاد می‌کند. این عملیات قابل بازگشت نیست؛ حذف از تلگرام هنوز تأیید نشده است.',
                                        )}
                                    </p>
                                    <label className="block space-y-1.5 text-sm font-medium">
                                        <span>
                                            {t(
                                                'Type PERMANENTLY_DELETE to confirm',
                                                'برای تأیید عبارت PERMANENTLY_DELETE را وارد کنید',
                                            )}
                                        </span>
                                        <Input
                                            dir="ltr"
                                            autoComplete="off"
                                            value={value}
                                            disabled={busy}
                                            onChange={(e) => setValue(e.target.value)}
                                        />
                                    </label>
                                </div>
                            )}
                            <div className="mt-4 flex flex-wrap items-center justify-end gap-2 border-t border-border/60 pt-3">
                                <Button
                                    type="button"
                                    size="sm"
                                    variant="outline"
                                    disabled={busy}
                                    onClick={() => setAction(null)}
                                >
                                    {t('Cancel', 'انصراف')}
                                </Button>
                                <Button
                                    type="button"
                                    size="sm"
                                    variant={action.kind === 'purge' ? 'destructive' : 'default'}
                                    loading={busy}
                                    disabled={
                                        ((action.kind === 'rename' || action.kind === 'create') && !value.trim()) ||
                                        (action.kind === 'purge' && value !== 'PERMANENTLY_DELETE')
                                    }
                                    onClick={() => void apply()}
                                >
                                    {busy ? t('Saving…', 'در حال ذخیره…') : t('Confirm', 'تأیید')}
                                </Button>
                            </div>
                        </>
                    )}
                </Modal>
            )}
        </main>
    );
}
