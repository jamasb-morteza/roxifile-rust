import { Head, Link } from '@inertiajs/react';
import { useEffect, useState } from 'react';
import { parseByteCount } from '../../lib/byte-units';

type Props = { directory: string | null; trash: boolean };
type Folder = { id: string; name: string; parent_id: string | null; trashed: boolean };
type FileEntry = { id: string; name: string; original_name: string; size_bytes: string; mime_type: string; extension: string | null; sha256: string; directory_id: string | null; trashed: boolean };
type Page<T> = { data: T[]; next_cursor: string | null };
type Crumb = Pick<Folder, 'id' | 'name'>;
type DownloadStatus = { state: 'local' | 'missing' | 'queued' | 'retry_waiting' | 'paused' | 'removing' | 'ready' | 'failed'; confirmed_bytes: string; total_bytes: string };
type Action = { path: string; method: 'POST' | 'PATCH'; kind: 'create' | 'rename' | 'copy' | 'move' | 'trash' | 'restore'; label: string };
const empty = <T,>(): Page<T> => ({ data: [], next_cursor: null });
const button = 'rounded-md border border-zinc-300 px-3 py-1.5 text-sm font-medium hover:bg-zinc-100 disabled:opacity-50 dark:border-zinc-700 dark:hover:bg-zinc-800';

function url(path: string, directory: string | null, trash: boolean, before?: string) {
    const query = new URLSearchParams();
    if (directory) query.set('directory', directory);
    if (trash) query.set('trash', '1');
    if (before) query.set('before', before);
    return query.size ? path + '?' + query.toString() : path;
}

async function json<T>(path: string, init?: RequestInit): Promise<T> {
    const response = await fetch(path, { ...init, credentials: 'same-origin', headers: { Accept: 'application/json', ...init?.headers } });
    if (!response.ok) throw new Error('Request failed (' + response.status + '). Refresh or check your access.');
    if (response.status === 204) return undefined as T;
    return (await response.json()) as T;
}

function sizeLabel(value: string) {
    const size = parseByteCount(value);
    const units = ['B', 'KiB', 'MiB', 'GiB', 'TiB'];
    let divisor = 1n;
    let index = 0;
    while (index < units.length - 1 && size >= divisor * 1024n) { divisor *= 1024n; index++; }
    return index === 0 ? size.toString() + ' B' : (size / divisor).toString() + '.' + ((size % divisor) * 10n / divisor).toString() + ' ' + units[index];
}

export default function Index(props: Props) {
    return <FileManager key={(props.directory ?? "root") + ":" + String(props.trash)} {...props} />;
}

function FileManager({ directory, trash }: Props) {
    const [folders, setFolders] = useState<Page<Folder>>(empty);
    const [files, setFiles] = useState<Page<FileEntry>>(empty);
    const [crumbs, setCrumbs] = useState<Crumb[]>([]);
    const [loading, setLoading] = useState(true);
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState('');
    const [revision, setRevision] = useState(0);
    const [downloads, setDownloads] = useState<Record<string, DownloadStatus>>({});
    const [action, setAction] = useState<Action | null>(null);
    const [value, setValue] = useState('');
    useEffect(() => {
        const controller = new AbortController();
        const init = { signal: controller.signal };
        setLoading(true); setError(''); setAction(null); setFolders(empty()); setFiles(empty()); setCrumbs([]);
        void Promise.all([
            json<Page<Folder>>(url('/directories', directory, trash), init),
            json<Page<FileEntry>>(url('/files/verified', directory, trash), init),
            directory ? json<{ data: Crumb[] }>('/directories/' + directory + '/breadcrumbs', init) : Promise.resolve({ data: [] }),
        ]).then(([d, f, c]) => {
            if (!controller.signal.aborted) { setFolders(d); setFiles(f); setCrumbs(c.data); }
        }).catch((e: unknown) => { if (!controller.signal.aborted) setError(e instanceof Error ? e.message : 'Unable to load files.'); })
            .finally(() => { if (!controller.signal.aborted) setLoading(false); });
        return () => controller.abort();
    }, [directory, trash, revision]);

    function edit(path: string, kind: Action['kind'], label: string, initial = '', method: Action['method'] = 'PATCH') {
        setAction({ path, kind, label, method }); setValue(initial); setError('');
    }
    async function apply() {
        if (!action || busy) return;
        const token = document.querySelector<HTMLMetaElement>('meta[name="csrf-token"]')?.content;
        if (!token) { setError('Session token unavailable. Reload the page.'); return; }
        setBusy(true); setError('');
        try {
            const body = action.kind === 'create' ? { name: value, parent_id: directory }
                : action.kind === 'copy' ? { name: value, parent_id: directory }
                : action.kind === 'rename' ? { action: 'rename', name: value }
                : action.kind === 'move' ? { action: 'move', parent_id: value.trim() || null }
                : { action: action.kind };
            await json(action.path, { method: action.method, headers: { 'Content-Type': 'application/json', 'X-CSRF-TOKEN': token }, body: JSON.stringify(body) });
            setAction(null); setRevision((n) => n + 1);
        } catch (e: unknown) { setError(e instanceof Error ? e.message : 'Operation failed.'); }
        finally { setBusy(false); }
    }

    async function controlDownload(id: string, command: 'pause' | 'resume' | 'cancel' | 'evict') {
        if ((command === 'cancel' || command === 'evict') && !window.confirm('Remove the shared local download cache? The stored Telegram file is not deleted.')) return;
        const token = document.querySelector<HTMLMetaElement>('meta[name="csrf-token"]')?.content;
        if (!token) { setError('Session token unavailable. Reload the page.'); return; }
        try {
            const status = await json<DownloadStatus>('/files/' + id + '/download-status', { method: 'PATCH', headers: { 'Content-Type': 'application/json', 'X-CSRF-TOKEN': token }, body: JSON.stringify({ action: command }) });
            setDownloads((old) => ({ ...old, [id]: status }));
        } catch (e: unknown) { setError(e instanceof Error ? e.message : 'Cache action failed. Try again after the current batch finishes.'); }
    }

    async function prepareDownload(id: string) {
        const token = document.querySelector<HTMLMetaElement>('meta[name="csrf-token"]')?.content;
        if (!token) { setError('Session token unavailable. Reload the page.'); return; }
        try {
            const status = await json<DownloadStatus>('/files/' + id + '/download-status', { method: 'POST', headers: { 'X-CSRF-TOKEN': token } });
            setDownloads((old) => ({ ...old, [id]: status }));
        } catch (e: unknown) { setError(e instanceof Error ? e.message : 'Download preparation failed.'); }
    }

    useEffect(() => {
        const pending = Object.entries(downloads).filter(([, status]) => status.state === 'queued' || status.state === 'retry_waiting' || status.state === 'removing').map(([id]) => id);
        if (!pending.length) return;
        const controller = new AbortController();
        const timer = window.setTimeout(() => {
            void Promise.all(pending.map(async (id) => [id, await json<DownloadStatus>('/files/' + id + '/download-status', { signal: controller.signal })] as const))
                .then((entries) => { if (!controller.signal.aborted) setDownloads((old) => ({ ...old, ...Object.fromEntries(entries) })); })
                .catch((e: unknown) => { if (!controller.signal.aborted) setError(e instanceof Error ? e.message : 'Unable to refresh download status. Prepare again to retry.'); });
        }, 2000);
        return () => { controller.abort(); window.clearTimeout(timer); };
    }, [downloads]);

    async function more(kind: 'folders' | 'files') {
        if (busy) return;
        setBusy(true);
        try {
            if (kind === 'folders' && folders.next_cursor) {
                const page = await json<Page<Folder>>(url('/directories', directory, trash, folders.next_cursor));
                setFolders((old) => ({ data: [...old.data, ...page.data], next_cursor: page.next_cursor }));
            } else if (kind === 'files' && files.next_cursor) {
                const page = await json<Page<FileEntry>>(url('/files/verified', directory, trash, files.next_cursor));
                setFiles((old) => ({ data: [...old.data, ...page.data], next_cursor: page.next_cursor }));
            }
        } catch (e: unknown) { setError(e instanceof Error ? e.message : 'Unable to load more.'); }
        finally { setBusy(false); }
    }

    return (
        <main className="min-h-screen bg-zinc-50 text-zinc-900 dark:bg-zinc-950 dark:text-zinc-100">
            <Head title="Files — RoxiFile" />
            <div className="mx-auto max-w-6xl px-4 py-8 sm:px-8">
                <header className="flex flex-wrap items-center justify-between gap-4 border-b border-zinc-200 pb-5 dark:border-zinc-800">
                    <div><p className="text-sm font-semibold tracking-widest text-zinc-500 uppercase">RoxiFile</p><h1 className="text-2xl font-semibold">{trash ? 'Trash' : 'Files'}</h1></div>
                    <div className="flex flex-wrap gap-2">
                        <Link className={button} href={url('/files', directory, !trash)}>{trash ? 'Active files' : 'Trash'}</Link>
                        {!trash && <button className={button} disabled={busy || loading} onClick={() => edit('/directories', 'create', 'New folder', '', 'POST')}>New folder</button>}
                        <button className={button} disabled={busy} onClick={() => setRevision((n) => n + 1)}>Refresh</button>
                    </div>
                </header>
                <nav aria-label="Breadcrumbs" className="flex flex-wrap items-center gap-2 py-4 text-sm">
                    <Link href="/files" className="font-medium">My files</Link>
                    {crumbs.map((crumb) => <span className="flex items-center gap-2" key={crumb.id}><span aria-hidden="true">/</span><Link href={url('/files', crumb.id, false)}>{crumb.name}</Link></span>)}
                </nav>
                {error && <p role="alert" className="mb-4 rounded-md border border-red-300 p-3 text-sm text-red-700 dark:text-red-300">{error}</p>}
                {action && <section aria-label={action.label} className="mb-4 rounded-lg border border-zinc-300 bg-white p-4 dark:border-zinc-700 dark:bg-zinc-900">
                    <h2 className="font-medium">{action.label}</h2>
                    {['create', 'rename', 'copy', 'move'].includes(action.kind) ? <label className="mt-2 block text-sm">{action.kind === 'move' ? 'Destination folder ID (empty = root)' : 'Name'}<input className="mt-1 block w-full rounded-md border border-zinc-300 bg-transparent p-2 dark:border-zinc-700" value={value} maxLength={255} onChange={(e) => setValue(e.target.value)} /></label> : <p className="mt-2 text-sm text-zinc-500">{action.kind === 'trash' ? 'Move this entry to trash? Stored content is not deleted.' : 'Restore this entry?'}</p>}
                    <div className="mt-3 flex gap-2"><button className={button} disabled={busy} onClick={() => void apply()}>{busy ? 'Saving…' : 'Confirm'}</button><button className={button} disabled={busy} onClick={() => setAction(null)}>Cancel</button></div>
                </section>}
                {loading ? <p role="status" className="py-12 text-center text-zinc-500">Loading files…</p> : <div className="overflow-x-auto rounded-lg border border-zinc-200 bg-white dark:border-zinc-800 dark:bg-zinc-900">
                    <table className="w-full min-w-[600px] text-left text-sm">
                        <thead className="border-b border-zinc-200 text-zinc-500 dark:border-zinc-800"><tr><th className="p-3">Name</th><th className="p-3">Size</th><th className="p-3">Type</th><th className="p-3">Actions</th></tr></thead>
                        <tbody className="divide-y divide-zinc-100 dark:divide-zinc-800">
                            {folders.data.map((f) => <tr key={'d' + f.id}><td className="p-3 font-medium">{trash ? f.name : <Link className="hover:underline" href={url('/files', f.id, false)}>{f.name}</Link>}<span className="block text-xs text-zinc-500">Folder · {f.id}</span></td><td className="p-3">—</td><td className="p-3">Folder</td><td className="p-3"><div className="flex flex-wrap gap-2">{trash ? <button className={button} onClick={() => edit('/directories/' + f.id, 'restore', 'Restore ' + f.name)}>Restore</button> : <><button className={button} onClick={() => edit('/directories/' + f.id, 'rename', 'Rename folder', f.name)}>Rename</button><button className={button} onClick={() => edit('/directories/' + f.id, 'move', 'Move folder')}>Move</button><button className={button} onClick={() => edit('/directories/' + f.id, 'trash', 'Trash ' + f.name)}>Trash</button></>}</div></td></tr>)}
                            {files.data.map((f) => <tr key={'f' + f.id}><td className="p-3 font-medium">{f.name}<span className="block text-xs text-zinc-500">{f.original_name}</span></td><td className="p-3 tabular-nums">{sizeLabel(f.size_bytes)}</td><td className="p-3 break-all">{f.mime_type}</td><td className="p-3"><div className="flex flex-wrap gap-2">{trash ? <button className={button} onClick={() => edit('/files/' + f.id, 'restore', 'Restore ' + f.name)}>Restore</button> : <>{downloads[f.id]?.state === 'local' || downloads[f.id]?.state === 'ready'
                                    ? <a className={button} href={'/files/' + f.id + '/download'}>Download</a>
                                    : <button className={button} disabled={downloads[f.id]?.state === 'removing'} onClick={() => void prepareDownload(f.id)}>Prepare download</button>}
                                    {downloads[f.id]?.state === 'queued' && <button className={button} onClick={() => void controlDownload(f.id, 'pause')}>Pause</button>}
                                    {downloads[f.id]?.state === 'paused' && <button className={button} onClick={() => void controlDownload(f.id, 'resume')}>Resume</button>}
                                    {['queued','paused','failed'].includes(downloads[f.id]?.state ?? '') && <button className={button} onClick={() => void controlDownload(f.id, 'cancel')}>Cancel cache</button>}
                                    {downloads[f.id]?.state === 'ready' && <button className={button} onClick={() => void controlDownload(f.id, 'evict')}>Evict cache</button>}
                                    {downloads[f.id] && <span role="status" className="self-center text-xs text-zinc-500">{downloads[f.id].state.replace('_', ' ')} · {sizeLabel(downloads[f.id].confirmed_bytes)} / {sizeLabel(downloads[f.id].total_bytes)}</span>}<button className={button} onClick={() => edit('/files/' + f.id, 'rename', 'Rename file', f.name)}>Rename</button><button className={button} onClick={() => edit('/files/' + f.id, 'copy', 'Copy file', f.name, 'POST')}>Copy</button><button className={button} onClick={() => edit('/files/' + f.id, 'move', 'Move file')}>Move</button><button className={button} onClick={() => edit('/files/' + f.id, 'trash', 'Trash ' + f.name)}>Trash</button></>}</div></td></tr>)}
                            {folders.data.length + files.data.length === 0 && <tr><td colSpan={4} className="p-12 text-center text-zinc-500">{trash ? 'Trash is empty.' : 'This folder is empty.'}</td></tr>}
                        </tbody>
                    </table>
                    {(folders.next_cursor || files.next_cursor) && <div className="flex gap-2 p-3">{folders.next_cursor && <button className={button} disabled={busy} onClick={() => void more('folders')}>More folders</button>}{files.next_cursor && <button className={button} disabled={busy} onClick={() => void more('files')}>More files</button>}</div>}
                </div>}
                <p className="mt-4 text-xs text-zinc-500">Prepare download checks the verified source and requests cache retrieval if needed. The account worker must be running with download enabled. Cache removal waits for safe cleanup.</p>
            </div>
        </main>
    );
}
