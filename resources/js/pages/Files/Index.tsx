import { Head, Link, router } from '@inertiajs/react';
import { useCallback, useEffect, useRef, useState, type DragEvent, type MouseEvent, type ReactNode } from 'react';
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
    button,
    empty,
    errorLabel,
    json,
    mutate,
    url,
    type Crumb,
    type DownloadStatus,
    type FileEntry,
    type Folder,
    type Locale,
    type Page,
} from '../../lib/catalog-ui';
import DestinationPicker from '../../components/file-manager/DestinationPicker';
import DeletionRequests from '../../components/file-manager/DeletionRequests';

import FileProperties from '../../components/file-manager/FileProperties';

import FilePreview from '../../components/file-manager/FilePreview';

type Collection = 'favorites' | 'recent' | 'duplicates';
import FileVersions from '../../components/file-manager/FileVersions';
import OfflinePins from '../../components/file-manager/OfflinePins';
import { activateOfflineOwner, OFFLINE_OWNER_EVENT, OFFLINE_OWNER_KEY } from '../../lib/offline-pins';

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
        <div className="space-y-3">
            <p className="text-sm">
                {t(
                    'Set or remove one metadata field on every selected file. Other fields are preserved. Stale selections are rejected atomically; close and refresh before retrying.',
                    'یک فیلد فراداده را در فایل‌های انتخابی تنظیم یا حذف کنید. سایر فیلدها حفظ می‌شوند؛ در صورت تغییر همزمان، عملیات کامل رد می‌شود.',
                )}
            </p>
            <label className="block text-sm">
                {t('Key', 'کلید')}
                <input
                    className="mt-1 block w-full rounded border p-2"
                    dir="ltr"
                    value={key}
                    maxLength={64}
                    disabled={busy}
                    onChange={(e) => setKey(e.target.value)}
                />
            </label>
            <label className="flex items-center gap-2 text-sm">
                <input type="checkbox" checked={remove} disabled={busy} onChange={(e) => setRemove(e.target.checked)} />
                {t('Remove field', 'حذف فیلد')}
            </label>
            {!remove && (
                <label className="block text-sm">
                    {t('Value', 'مقدار')}
                    <input
                        className="mt-1 block w-full rounded border p-2"
                        value={value}
                        maxLength={256}
                        disabled={busy}
                        onChange={(e) => setValue(e.target.value)}
                    />
                </label>
            )}
            <div className="flex flex-wrap gap-2">
                <button
                    className={button}
                    disabled={busy || !valid}
                    onClick={() => onSubmit(key, remove ? null : value)}
                >
                    {t('Apply metadata', 'اعمال فراداده')}
                </button>
                <button className={button} disabled={busy} onClick={onClose}>
                    {t('Cancel', 'لغو')}
                </button>
            </div>
        </div>
    );
}

function Modal({
    children,
    title,
    busy,
    onClose,
}: {
    children: ReactNode;
    title: string;
    busy: boolean;
    onClose: () => void;
}) {
    const ref = useRef<HTMLDialogElement>(null);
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
            aria-label={title}
            onCancel={(e) => {
                e.preventDefault();
                if (!busy) onClose();
            }}
            className="m-auto max-h-[85vh] w-[min(94vw,36rem)] overflow-auto rounded-xl border border-zinc-300 bg-white p-5 text-zinc-900 shadow-xl backdrop:bg-black/40 dark:border-zinc-700 dark:bg-zinc-900 dark:text-zinc-100"
        >
            <h2 className="mb-4 text-lg font-semibold">{title}</h2>
            {children}
        </dialog>
    );
}

export default function Index(props: Props) {
    const [locale, setLocale] = useState<Locale>('en');
    useEffect(() => {
        try {
            if (localStorage.getItem('roxifile.locale') === 'fa') setLocale('fa');
        } catch {
            /* optional preference */
        }
    }, []);
    function changeLocale(next: Locale) {
        setLocale(next);
        try {
            localStorage.setItem('roxifile.locale', next);
            window.dispatchEvent(new Event('roxifile:locale-change'));
        } catch {
            /* optional preference */
        }
    }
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
            changeLocale={changeLocale}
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
    changeLocale,
}: Props & { locale: Locale; changeLocale: (locale: Locale) => void }) {
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const [offlineReady, setOfflineReady] = useState(false);
    useEffect(() => {
        if (!offline_owner) return;
        const c = new AbortController();
        const invalidate = () => {
            try {
                if (localStorage.getItem(OFFLINE_OWNER_KEY) !== offline_owner) setOfflineReady(false);
            } catch {
                setOfflineReady(false);
            }
        };
        window.addEventListener('storage', invalidate);
        window.addEventListener(OFFLINE_OWNER_EVENT, invalidate);
        void activateOfflineOwner(offline_owner, c.signal)
            .then((ok) => {
                if (!c.signal.aborted) setOfflineReady(ok);
            })
            .catch(() => {
                if (!c.signal.aborted) setOfflineReady(false);
            });
        return () => {
            c.abort();
            window.removeEventListener('storage', invalidate);
            window.removeEventListener(OFFLINE_OWNER_EVENT, invalidate);
        };
    }, [offline_owner]);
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
    const [anchor, setAnchor] = useState<string | null>(null);
    const [menu, setMenu] = useState<Menu | null>(null);
    const [dropTarget, setDropTarget] = useState<string | null>(null);
    const locked = useRef(false);
    const mounted = useRef(true);
    const drag = useRef<Entry[]>([]);
    const menuRef = useRef<HTMLDivElement>(null);
    const menuTrigger = useRef<HTMLElement | null>(null);
    const listRef = useRef<HTMLTableElement>(null);
    const mainRef = useRef<HTMLElement>(null);
    const headerCheck = useRef<HTMLInputElement>(null);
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
    const entries: Entry[] = [
        ...folders.data.map((f) => ({ ...f, kind: 'directory' as const })),
        ...files.data.map((f) => ({ ...f, kind: 'file' as const })),
    ];
    const keys = entries.map(itemKey);
    const selection = selectedItems(entries, selected);
    const parent = crumbs.length > 1 ? crumbs[crumbs.length - 2].id : null;
    const allCount = Math.min(entries.length, MAX_SELECTION);
    const allChecked = allCount > 0 && keys.slice(0, MAX_SELECTION).every((k) => selected.has(k));
    const unavailable = loading || busy;
    function filesUrl(before?: string) {
        const path = url('/files/verified', directory, trash, before, global_trash);
        return collection ? path + (path.includes('?') ? '&' : '?') + 'collection=' + collection : path;
    }

    useEffect(() => {
        mounted.current = true;
        return () => {
            mounted.current = false;
        };
    }, []);
    useEffect(() => {
        const controller = new AbortController();
        const init = { signal: controller.signal };
        setLoading(true);
        setError('');
        setAction(null);
        setMenu(null);
        setSelected(new Set());
        setAnchor(null);
        setDownloads({});
        setFolders(empty());
        setFiles(empty());
        setCrumbs([]);
        void Promise.all([
            collection
                ? Promise.resolve(empty<Folder>())
                : json<Page<Folder>>(url('/directories', directory, trash, undefined, global_trash), init),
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
    }, [directory, trash, global_trash, collection, revision, locale]);
    useEffect(() => {
        if (headerCheck.current) headerCheck.current.indeterminate = selection.length > 0 && !allChecked;
    }, [selection.length, allChecked]);
    useEffect(() => {
        if (!menu) return;
        menuRef.current?.querySelector('button')?.focus();
        function close(e: PointerEvent) {
            if (!menuRef.current?.contains(e.target as Node)) setMenu(null);
        }
        function reposition() {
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
            if ((e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === 'a') {
                e.preventDefault();
                selectAll();
            } else if (e.key === 'Escape') {
                e.preventDefault();
                clearSelection();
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
                entries.length
            ) {
                const focused =
                    target instanceof Element
                        ? target.closest<HTMLElement>('tr[data-entry]')?.dataset.entry
                        : undefined;
                const current = keys.indexOf(focused ?? anchor ?? '');
                const index = Math.max(
                    0,
                    Math.min(entries.length - 1, current < 0 ? 0 : current + (e.key === 'ArrowDown' ? 1 : -1)),
                );
                e.preventDefault();
                choose(entries[index], false, e.shiftKey);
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
                    url('/directories', directory, trash, folders.next_cursor, global_trash),
                );
                if (mounted.current)
                    setFolders((old) => ({
                        data: [...old.data, ...page.data.filter((f) => !old.data.some((x) => x.id === f.id))],
                        next_cursor: page.next_cursor,
                    }));
            } else if (kind === 'files' && files.next_cursor) {
                const page = await json<Page<FileEntry>>(filesUrl(files.next_cursor));
                if (mounted.current)
                    setFiles((old) => ({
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
    function operationButtons(items: Entry[], compact = false) {
        const cls = compact
            ? 'block w-full rounded-md px-3 py-2 text-start text-sm hover:bg-zinc-100 dark:hover:bg-zinc-800 disabled:opacity-50'
            : button;
        return (
            <>
                {!trash && items.length === 1 && items[0].kind === 'file' && (
                    <button
                        className={cls}
                        disabled={unavailable}
                        onClick={() => begin({ kind: 'preview', item: items[0] as FileEntry })}
                    >
                        {label('preview')}
                    </button>
                )}
                {items.length === 1 && items[0].kind === 'file' && (
                    <button
                        className={cls}
                        disabled={unavailable}
                        onClick={() => begin({ kind: 'properties', item: items[0] })}
                    >
                        {label('properties')}
                    </button>
                )}
                {items.length === 1 && items[0].kind === 'file' && (
                    <button
                        className={cls}
                        disabled={unavailable}
                        onClick={() => begin({ kind: 'versions', item: items[0] as FileEntry })}
                    >
                        {label('versions')}
                    </button>
                )}
                {!trash && offlineReady && items.length === 1 && items[0].kind === 'file' && (
                    <button
                        className={cls}
                        disabled={unavailable}
                        onClick={() => begin({ kind: 'offline', item: items[0] as FileEntry })}
                    >
                        {label('offline')}
                    </button>
                )}
                {!trash &&
                    items.length > 1 &&
                    items.every((i) => i.kind === 'file' && i.metadata_revision !== undefined) && (
                        <button
                            className={cls}
                            disabled={unavailable}
                            onClick={() => begin({ kind: 'bulk-metadata', items: items as FileEntry[] })}
                        >
                            {label('bulk-metadata')}
                        </button>
                    )}
                {!trash && items.length === 1 && (
                    <button
                        className={cls}
                        disabled={unavailable}
                        onClick={() => begin({ kind: 'rename', item: items[0] })}
                    >
                        {label('rename')}
                    </button>
                )}
                {(trash ? (['restore', 'purge'] as const) : (['move', 'copy', 'trash'] as const)).map((kind) => (
                    <button
                        key={kind}
                        className={cls + (kind === 'purge' ? ' text-red-600 dark:text-red-400' : '')}
                        disabled={unavailable}
                        onClick={() => bulk(kind, items)}
                    >
                        {label(kind)}
                    </button>
                ))}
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
                    'rounded px-2 py-1 hover:bg-zinc-100 dark:hover:bg-zinc-800 ' +
                    (active ? 'font-semibold' : '') +
                    (dropTarget === (target ?? 'root') ? ' ring-2 ring-sky-500' : '')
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

    return (
        <main
            ref={mainRef}
            dir={locale === 'fa' ? 'rtl' : 'ltr'}
            lang={locale}
            className="min-h-screen bg-zinc-50 text-zinc-900 dark:bg-zinc-950 dark:text-zinc-100"
        >
            <Head title={t('Files — RoxiFile', 'فایل‌ها — RoxiFile')} />
            <div className="mx-auto max-w-6xl px-4 py-8 sm:px-8">
                <header className="flex flex-wrap items-center justify-between gap-4 border-b border-zinc-200 pb-5 dark:border-zinc-800">
                    <div>
                        <p className="text-sm font-semibold tracking-widest text-zinc-500 uppercase">RoxiFile</p>
                        <h1 className="text-2xl font-semibold">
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
                    </div>
                    <div className="flex flex-wrap gap-2">
                        <Link
                            className={button}
                            href="/search"
                            onClick={(event) => {
                                if (unavailable || action) event.preventDefault();
                            }}
                        >
                            {t('Search', 'جستجو')}
                        </Link>
                        <Link
                            className={button}
                            href="/account"
                            onClick={(event) => {
                                if (unavailable || action) event.preventDefault();
                            }}
                        >
                            {t('Account', 'حساب کاربری')}
                        </Link>
                        <button
                            className={button}
                            disabled={unavailable || !!action}
                            onClick={() => {
                                if (trash) go(directory, false);
                                else if (!locked.current) router.visit(url('/files', null, true, undefined, true));
                            }}
                        >
                            {trash ? t('Active files', 'فایل‌های فعال') : t('Trash', 'سطل زباله')}
                        </button>
                        {!collection && !global_trash && (
                            <button
                                className={button}
                                disabled={unavailable || !!action}
                                onClick={() => {
                                    if (!locked.current)
                                        router.visit(
                                            trash
                                                ? url('/files', null, true, undefined, true)
                                                : url('/files', directory, true),
                                        );
                                }}
                            >
                                {trash ? t('Global trash', 'سطل زباله سراسری') : t('Folder trash', 'سطل زباله پوشه')}
                            </button>
                        )}
                        <button
                            className={button}
                            disabled={unavailable}
                            aria-pressed={collection === 'favorites'}
                            onClick={() =>
                                router.visit(collection === 'favorites' ? '/files' : '/files?collection=favorites')
                            }
                        >
                            {t('Favorites', 'علاقه‌مندی‌ها')}
                        </button>
                        <button
                            className={button}
                            disabled={unavailable}
                            aria-pressed={collection === 'recent'}
                            onClick={() =>
                                router.visit(collection === 'recent' ? '/files' : '/files?collection=recent')
                            }
                        >
                            {t('Recent additions', 'فایل‌های اخیر')}
                        </button>
                        <button
                            className={button}
                            disabled={unavailable}
                            aria-pressed={collection === 'duplicates'}
                            onClick={() =>
                                router.visit(collection === 'duplicates' ? '/files' : '/files?collection=duplicates')
                            }
                        >
                            {t('Matching content', 'محتوای مشابه')}
                        </button>
                        {!trash && !collection && (
                            <button className={button} disabled={unavailable} onClick={() => begin({ kind: 'create' })}>
                                {label('create')}
                            </button>
                        )}
                        <button className={button} disabled={busy} onClick={refresh}>
                            {t('Refresh', 'تازه‌سازی')}
                        </button>
                        <button
                            className={button}
                            disabled={unavailable}
                            onClick={() => changeLocale(locale === 'en' ? 'fa' : 'en')}
                        >
                            {locale === 'en' ? 'فارسی' : 'English'}
                        </button>
                    </div>
                </header>
                <nav
                    aria-label={t('Breadcrumbs', 'مسیر پوشه')}
                    className="flex flex-wrap items-center gap-1 py-4 text-sm"
                >
                    {directory && (
                        <button className={button} disabled={unavailable} onClick={() => go(parent)}>
                            {t('Up', 'بالا')}
                        </button>
                    )}
                    {navLink(null, t('My files', 'فایل‌های من'), 'root', !directory && !collection && !global_trash)}
                    {crumbs.map((c) => (
                        <span className="flex items-center gap-1" key={c.id}>
                            <span aria-hidden="true">/</span>
                            {navLink(c.id, c.name, c.id, c.id === directory)}
                        </span>
                    ))}
                </nav>
                {collection && (
                    <p className="mb-3 text-xs text-zinc-500">
                        {collection === 'recent'
                            ? t(
                                  'Newest catalog entries across visible folders, including copies.',
                                  'جدیدترین آیتم‌های فهرست در پوشه‌های قابل مشاهده، از جمله کپی‌ها.',
                              )
                            : collection === 'duplicates'
                              ? t(
                                    'Verified files with matching SHA-256 and size; includes logical copies. No content is merged or deleted.',
                                    'فایل‌های تأییدشده با هش و حجم یکسان؛ شامل کپی‌ها. هیچ محتوایی ادغام یا حذف نمی‌شود.',
                                )
                              : t('Starred files across visible folders.', 'فایل‌های ستاره‌دار در پوشه‌های قابل مشاهده.')}
                    </p>
                )}
                {trash && (
                    <p className="mb-3 text-xs text-zinc-500">
                        {global_trash
                            ? t(
                                  'Deleted entries across all active folders. Restore a deleted parent first to see its separately deleted children. Restoring returns entries to their original folder.',
                                  'آیتم‌های حذف‌شده در همه پوشه‌های فعال. برای مشاهده فرزندان جداگانه حذف‌شده، ابتدا پوشه والد را بازیابی کنید. بازیابی به پوشه اصلی انجام می‌شود.',
                              )
                            : t('Trash for this folder.', 'سطل زباله این پوشه.')}
                    </p>
                )}
                {error && (
                    <p
                        role="alert"
                        className="mb-4 rounded-md border border-red-300 p-3 text-sm text-red-700 dark:text-red-300"
                    >
                        {error}
                    </p>
                )}
                {notice && (
                    <p
                        role="status"
                        className="mb-4 rounded-md border border-zinc-300 p-3 text-sm dark:border-zinc-700"
                    >
                        {notice}
                    </p>
                )}
                <section
                    aria-label={t('Selection actions', 'عملیات انتخاب')}
                    className="mb-3 flex min-h-12 flex-wrap items-center gap-2 rounded-lg border border-zinc-200 bg-white p-2 dark:border-zinc-800 dark:bg-zinc-900"
                >
                    <span aria-live="polite" className="me-2 text-sm tabular-nums">
                        {selection.length} {t('selected', 'انتخاب شده')}
                    </span>
                    {selection.length ? (
                        <>
                            {operationButtons(selection)}
                            <button className={button} onClick={clearSelection} disabled={unavailable}>
                                {t('Clear', 'لغو انتخاب')}
                            </button>
                        </>
                    ) : (
                        <button className={button} disabled={unavailable || !entries.length} onClick={selectAll}>
                            {t('Select loaded', 'انتخاب موارد بارگذاری‌شده')}
                        </button>
                    )}
                    {entries.length > MAX_SELECTION && (
                        <span className="text-xs text-zinc-500">
                            {t('Up to 100 per operation', 'حداکثر ۱۰۰ مورد در هر عملیات')}
                        </span>
                    )}
                </section>
                {loading ? (
                    <p role="status" className="py-12 text-center text-zinc-500">
                        {t('Loading files…', 'در حال بارگذاری فایل‌ها…')}
                    </p>
                ) : (
                    <div className="overflow-x-auto rounded-lg border border-zinc-200 bg-white dark:border-zinc-800 dark:bg-zinc-900">
                        <table ref={listRef} className="w-full min-w-[560px] text-start text-sm">
                            <thead className="border-b border-zinc-200 text-zinc-500 dark:border-zinc-800">
                                <tr>
                                    <th scope="col" className="w-10 p-3">
                                        <input
                                            ref={headerCheck}
                                            type="checkbox"
                                            aria-label={t('Select loaded entries', 'انتخاب آیتم‌های بارگذاری‌شده')}
                                            checked={allChecked}
                                            disabled={unavailable || !entries.length}
                                            onChange={() => (allChecked ? clearSelection() : selectAll())}
                                        />
                                    </th>
                                    <th scope="col" className="p-3 text-start">
                                        {t('Name', 'نام')}
                                    </th>
                                    <th scope="col" className="p-3 text-start">
                                        {t('Size', 'حجم')}
                                    </th>
                                    <th scope="col" className="p-3 text-start">
                                        {t('Type', 'نوع')}
                                    </th>
                                    <th scope="col" className="p-3 text-end">
                                        {t('Actions', 'عملیات')}
                                    </th>
                                </tr>
                            </thead>
                            <tbody className="divide-y divide-zinc-100 dark:divide-zinc-800">
                                {entries.map((entry) => {
                                    const key = itemKey(entry);
                                    const checked = selected.has(key);
                                    const status = entry.kind === 'file' ? downloads[entry.id] : undefined;
                                    return (
                                        <tr
                                            key={key}
                                            data-entry={key}
                                            tabIndex={0}
                                            aria-selected={checked}
                                            className={
                                                'cursor-default outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-sky-500 ' +
                                                (checked
                                                    ? 'bg-sky-50 dark:bg-sky-950/50 '
                                                    : 'hover:bg-zinc-50 dark:hover:bg-zinc-800/50 ') +
                                                (entry.kind === 'directory' && dropTarget === entry.id
                                                    ? 'ring-2 ring-inset ring-sky-500'
                                                    : '')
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
                                                    choose(entry, true, e.shiftKey);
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
                                                            x: Math.max(
                                                                8,
                                                                Math.min(rect.left, window.innerWidth - 216),
                                                            ),
                                                            y: Math.max(
                                                                8,
                                                                Math.min(rect.bottom, window.innerHeight - 250),
                                                            ),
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
                                            <td className="p-3">
                                                <input
                                                    type="checkbox"
                                                    aria-label={t('Select ', 'انتخاب ') + entry.name}
                                                    checked={checked}
                                                    disabled={
                                                        unavailable || (!checked && selection.length >= MAX_SELECTION)
                                                    }
                                                    onChange={() => choose(entry, true)}
                                                />
                                            </td>
                                            <td className="max-w-[360px] p-3 font-medium">
                                                <div className="flex items-start gap-2">
                                                    <span aria-hidden="true">
                                                        {entry.kind === 'directory' ? '📁' : '📄'}
                                                    </span>
                                                    <div className="min-w-0 break-words">
                                                        {entry.kind === 'directory' && !trash ? (
                                                            <Link
                                                                className="hover:underline"
                                                                href={url('/files', entry.id)}
                                                                onClick={(e) => {
                                                                    if (unavailable) e.preventDefault();
                                                                }}
                                                            >
                                                                {entry.name}
                                                            </Link>
                                                        ) : (
                                                            entry.name
                                                        )}
                                                        <span className="block text-xs font-normal text-zinc-500">
                                                            {entry.kind === 'directory'
                                                                ? t('Folder', 'پوشه')
                                                                : entry.original_name}
                                                        </span>
                                                        {global_trash && entry.original_location !== undefined && (
                                                            <span className="block break-all text-xs font-normal text-zinc-500">
                                                                {t('Original location:', 'مسیر اصلی:')}{' '}
                                                                <bdi>{entry.original_location}</bdi>
                                                            </span>
                                                        )}
                                                        {entry.kind === 'file' && entry.tags.length > 0 && (
                                                            <span
                                                                className="mt-1 flex flex-wrap gap-1"
                                                                aria-label={t('Tags', 'برچسب‌ها')}
                                                            >
                                                                {entry.tags.map((tag, index) => (
                                                                    <span
                                                                        key={index}
                                                                        className="rounded-full bg-zinc-100 px-2 py-0.5 text-xs font-normal text-zinc-700 dark:bg-zinc-800 dark:text-zinc-300"
                                                                    >
                                                                        {tag}
                                                                    </span>
                                                                ))}
                                                            </span>
                                                        )}
                                                    </div>
                                                </div>
                                            </td>
                                            <td className="p-3 tabular-nums" dir="ltr">
                                                {entry.kind === 'file' ? sizeLabel(entry.size_bytes) : '—'}
                                            </td>
                                            <td className="p-3 break-all">
                                                {entry.kind === 'file' ? entry.mime_type : t('Folder', 'پوشه')}
                                            </td>
                                            <td className="p-3">
                                                <div className="flex flex-wrap justify-end gap-2">
                                                    {!trash && entry.kind === 'file' && (
                                                        <button
                                                            className={button}
                                                            aria-pressed={!!entry.favorite}
                                                            aria-label={
                                                                entry.favorite
                                                                    ? t('Remove favorite', 'حذف از علاقه‌مندی‌ها')
                                                                    : t('Add favorite', 'افزودن به علاقه‌مندی‌ها')
                                                            }
                                                            disabled={unavailable}
                                                            onClick={() => void toggleFavorite(entry)}
                                                        >
                                                            {entry.favorite ? '★' : '☆'}
                                                        </button>
                                                    )}
                                                    {!trash &&
                                                        entry.kind === 'file' &&
                                                        (status?.state === 'local' || status?.state === 'ready' ? (
                                                            <a
                                                                className={button}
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
                                                                {t('Download', 'دانلود')}
                                                            </a>
                                                        ) : (
                                                            <button
                                                                className={button}
                                                                disabled={unavailable || status?.state === 'removing'}
                                                                onClick={() => void prepareDownload(entry.id)}
                                                            >
                                                                {t('Prepare download', 'آماده‌سازی دانلود')}
                                                            </button>
                                                        ))}
                                                    {!trash && entry.kind === 'file' && status && (
                                                        <>
                                                            {status.state === 'queued' && (
                                                                <button
                                                                    className={button}
                                                                    disabled={unavailable}
                                                                    onClick={() =>
                                                                        void controlDownload(entry.id, 'pause')
                                                                    }
                                                                >
                                                                    {t('Pause', 'توقف')}
                                                                </button>
                                                            )}
                                                            {status.state === 'paused' && (
                                                                <button
                                                                    className={button}
                                                                    disabled={unavailable}
                                                                    onClick={() =>
                                                                        void controlDownload(entry.id, 'resume')
                                                                    }
                                                                >
                                                                    {t('Resume', 'ادامه')}
                                                                </button>
                                                            )}
                                                            {['queued', 'paused', 'failed'].includes(status.state) && (
                                                                <button
                                                                    className={button}
                                                                    disabled={unavailable}
                                                                    onClick={() =>
                                                                        void controlDownload(entry.id, 'cancel')
                                                                    }
                                                                >
                                                                    {t('Cancel cache', 'لغو کش')}
                                                                </button>
                                                            )}
                                                            {status.state === 'ready' && (
                                                                <button
                                                                    className={button}
                                                                    disabled={unavailable}
                                                                    onClick={() =>
                                                                        void controlDownload(entry.id, 'evict')
                                                                    }
                                                                >
                                                                    {t('Evict cache', 'حذف کش')}
                                                                </button>
                                                            )}
                                                            <span
                                                                role="status"
                                                                className="self-center text-xs text-zinc-500"
                                                            >
                                                                {statusName(status.state)} ·{' '}
                                                                {sizeLabel(status.confirmed_bytes)} /{' '}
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
                                                        ⋯
                                                    </button>
                                                </div>
                                            </td>
                                        </tr>
                                    );
                                })}
                                {!entries.length && (
                                    <tr>
                                        <td colSpan={5} className="p-12 text-center text-zinc-500">
                                            {trash
                                                ? t('Trash is empty.', 'سطل زباله خالی است.')
                                                : t('This folder is empty.', 'این پوشه خالی است.')}
                                        </td>
                                    </tr>
                                )}
                            </tbody>
                        </table>
                        {(folders.next_cursor || files.next_cursor) && (
                            <div className="flex gap-2 p-3">
                                {folders.next_cursor && (
                                    <button
                                        className={button}
                                        disabled={unavailable}
                                        onClick={() => void more('folders')}
                                    >
                                        {t('More folders', 'پوشه‌های بیشتر')}
                                    </button>
                                )}
                                {files.next_cursor && (
                                    <button
                                        className={button}
                                        disabled={unavailable}
                                        onClick={() => void more('files')}
                                    >
                                        {t('More files', 'فایل‌های بیشتر')}
                                    </button>
                                )}
                            </div>
                        )}
                    </div>
                )}
                {trash && <DeletionRequests locale={locale} revision={revision} />}
                <p className="mt-4 text-xs text-zinc-500">
                    {t(
                        'Ctrl/⌘ + A: select loaded · Shift: range · F2: rename · Delete: trash · Shift+Delete in trash: permanent deletion · Alt+↑: parent · Esc: clear',
                        'Ctrl/⌘ + A: انتخاب · Shift: انتخاب بازه · F2: تغییر نام · Delete: سطل زباله · Shift+Delete در سطل زباله: حذف دائمی · Alt+↑: پوشه والد · Esc: لغو انتخاب',
                    )}
                </p>
                <p className="mt-2 text-xs text-zinc-500">
                    {t(
                        'Prepare download requires the account worker when the content is not cached. Cache removal waits for safe cleanup.',
                        'آماده‌سازی دانلود برای محتوای بدون کش به Worker حساب نیاز دارد. حذف کش پس از پاک‌سازی ایمن انجام می‌شود.',
                    )}
                </p>
            </div>
            {menu && (
                <div
                    ref={menuRef}
                    role="group"
                    aria-label={t('Entry actions', 'عملیات آیتم')}
                    className="fixed z-30 w-52 max-h-[min(80vh,250px)] overflow-auto rounded-lg border border-zinc-200 bg-white p-1 shadow-xl dark:border-zinc-700 dark:bg-zinc-900"
                    style={{ left: menu.x, top: menu.y }}
                >
                    <p className="px-3 py-1 text-xs text-zinc-500">
                        {menu.items.length} {t('selected', 'انتخاب شده')}
                    </p>
                    {operationButtons(menu.items, true)}
                    <button
                        className="block w-full rounded-md px-3 py-2 text-start text-sm hover:bg-zinc-100 dark:hover:bg-zinc-800"
                        onClick={closeMenu}
                    >
                        {t('Close', 'بستن')}
                    </button>
                </div>
            )}
            {action && (
                <Modal title={label(action.kind)} busy={busy} onClose={() => setAction(null)}>
                    {error && (
                        <p role="alert" className="mb-3 text-sm text-red-600 dark:text-red-400">
                            {error}
                        </p>
                    )}
                    {'items' in action && (
                        <p className="mb-3 text-sm text-zinc-500">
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
                            locale={locale}
                            busy={busy}
                            onBusy={(v) => {
                                locked.current = v;
                                setBusy(v);
                            }}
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
                                    <input
                                        className="mt-1 block w-full rounded-md border border-zinc-300 bg-transparent p-2 dark:border-zinc-700"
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
                                    <input
                                        autoFocus
                                        className="mt-1 block w-full rounded-md border border-zinc-300 bg-transparent p-2 dark:border-zinc-700"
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
                                <div className="space-y-3">
                                    <p className="text-sm text-red-700 dark:text-red-400">
                                        {t(
                                            'This permanently deletes catalog entries, including descendants. The last reference queues provider deletion. This cannot be undone. Telegram deletion is not yet confirmed.',
                                            'رکوردهای انتخابی و زیرمجموعه‌های آن‌ها برای همیشه حذف می‌شوند. آخرین Reference درخواست حذف از فضای ذخیره‌سازی ایجاد می‌کند. این عملیات قابل بازگشت نیست؛ حذف از تلگرام هنوز تأیید نشده است.',
                                        )}
                                    </p>
                                    <label className="block text-sm">
                                        {t(
                                            'Type PERMANENTLY_DELETE to confirm',
                                            'برای تأیید عبارت PERMANENTLY_DELETE را وارد کنید',
                                        )}
                                        <input
                                            dir="ltr"
                                            autoComplete="off"
                                            className="mt-1 block w-full rounded-md border border-zinc-300 bg-transparent p-2 dark:border-zinc-700"
                                            value={value}
                                            disabled={busy}
                                            onChange={(e) => setValue(e.target.value)}
                                        />
                                    </label>
                                </div>
                            )}
                            <div className="mt-4 flex flex-wrap gap-2">
                                <button
                                    className={button}
                                    disabled={
                                        busy ||
                                        ((action.kind === 'rename' || action.kind === 'create') && !value.trim()) ||
                                        (action.kind === 'purge' && value !== 'PERMANENTLY_DELETE')
                                    }
                                    onClick={() => void apply()}
                                >
                                    {busy ? t('Saving…', 'در حال ذخیره…') : t('Confirm', 'تأیید')}
                                </button>
                                <button className={button} disabled={busy} onClick={() => setAction(null)}>
                                    {t('Cancel', 'انصراف')}
                                </button>
                            </div>
                        </>
                    )}
                </Modal>
            )}
        </main>
    );
}
