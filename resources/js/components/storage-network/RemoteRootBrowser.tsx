import {
    ArrowUp,
    Download,
    File as FileIcon,
    Folder,
    FolderOpen,
    RefreshCw,
    Trash2,
    Wifi,
    WifiOff,
    X,
} from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { useAccountText } from '@/components/account/AccountFields';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { errorLabel, json, mutate } from '@/lib/catalog-ui';
import {
    type ConfinedFileEntry,
    MeshRemoteFsClient,
    type MeshSignalEnvelope,
    MeshWebRtcSession,
    type WebRtcConnectionState,
} from '@/lib/mesh-webrtc';
import { storageSize } from '@/lib/storage-usage';
import { useLocale } from '@/lib/ui-preferences';

export type RemoteBrowseTarget = {
    deviceId: string;
    deviceName: string;
    online: boolean;
    rootId: string;
    rootLabel: string;
    available: boolean;
    allowRead: boolean;
    allowDelete: boolean;
};

type RemoteRootBrowserProps = {
    target: RemoteBrowseTarget;
    existingSession: MeshWebRtcSession | null;
    onSessionReady: (deviceId: string, session: MeshWebRtcSession, state: WebRtcConnectionState) => void;
    onClose: () => void;
};

function parentDir(path: string): string {
    const idx = path.lastIndexOf('/');
    return idx >= 0 ? path.slice(0, idx) : '';
}

export function RemoteRootBrowser({ target, existingSession, onSessionReady, onClose }: RemoteRootBrowserProps) {
    const t = useAccountText();
    const locale = useLocale();
    const [relPath, setRelPath] = useState('');
    const [entries, setEntries] = useState<ConfinedFileEntry[]>([]);
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState<string | null>(null);
    const [status, setStatus] = useState<string | null>(null);
    const [connected, setConnected] = useState(() => existingSession?.getDataChannel() !== null);
    const clientRef = useRef<MeshRemoteFsClient | null>(null);

    const ensureClient = useCallback(async (): Promise<MeshRemoteFsClient> => {
        const existingChannel = existingSession?.getDataChannel();
        if (existingChannel) {
            if (!clientRef.current) {
                clientRef.current = new MeshRemoteFsClient(existingChannel);
            }
            setConnected(true);
            return clientRef.current;
        }
        const session = new MeshWebRtcSession();
        const channel = await session.connectToDevice(target.deviceId, {
            onStateChange: (state) => {
                onSessionReady(target.deviceId, session, state);
            },
            sendSignal: async (req) => {
                await mutate('/storage-network/signals', 'POST', req);
            },
            pollSignals: async () => {
                const res = await json<{ data: MeshSignalEnvelope[] }>('/storage-network/signals');
                return res.data;
            },
        });
        const client = new MeshRemoteFsClient(channel);
        clientRef.current = client;
        setConnected(true);
        return client;
    }, [existingSession, onSessionReady, target.deviceId]);

    const loadDirectory = useCallback(
        async (path: string) => {
            if (!target.allowRead) {
                setError(
                    t('Read access is disabled for this shared root.', 'دسترسی خواندن برای این مسیر غیرفعال است.'),
                );
                return;
            }
            if (!target.online || !target.available) {
                setError(
                    t(
                        'Device or mounted storage root is offline. Start the agent or plug in the drive to browse.',
                        'دستگاه یا درایو متصل خاموش/قطع است. برای مرور فایل‌ها، سرویس دستگاه یا درایو را متصل کنید.',
                    ),
                );
                setEntries([]);
                return;
            }
            setBusy(true);
            setError(null);
            setStatus(null);
            try {
                const client = await ensureClient();
                const list = await client.listDir(Number(target.rootId), path || null);
                setEntries(list);
                setRelPath(path);
            } catch (err) {
                setConnected(false);
                setError(err instanceof Error ? err.message : errorLabel(err, locale));
            } finally {
                setBusy(false);
            }
        },
        [ensureClient, locale, t, target.allowRead, target.available, target.online, target.rootId],
    );

    useEffect(() => {
        setRelPath('');
        setEntries([]);
        clientRef.current = null;
        if (target.online && target.available && target.allowRead && existingSession?.getDataChannel()) {
            void loadDirectory('');
        }
    }, [
        target.deviceId,
        target.rootId,
        target.online,
        target.available,
        target.allowRead,
        existingSession,
        loadDirectory,
    ]);

    async function handleDownload(entry: ConfinedFileEntry) {
        setBusy(true);
        setError(null);
        setStatus(null);
        try {
            const client = await ensureClient();
            const bytes = await client.downloadFile(
                Number(target.rootId),
                entry.relative_path,
                entry.size_bytes,
                (done, total) => {
                    setStatus(`${entry.name}: ${storageSize(BigInt(done))} / ${storageSize(BigInt(total))}`);
                },
            );
            const blob = new Blob([bytes as BlobPart], { type: 'application/octet-stream' });
            const href = URL.createObjectURL(blob);
            const a = document.createElement('a');
            a.href = href;
            a.download = entry.name;
            a.click();
            URL.revokeObjectURL(href);
            setStatus(t(`Downloaded ${entry.name} via direct P2P.`, `فایل ${entry.name} مستقیماً از P2P دریافت شد.`));
        } catch (err) {
            setError(err instanceof Error ? err.message : errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function handleDelete(entry: ConfinedFileEntry) {
        if (!target.allowDelete || entry.is_dir) return;
        setBusy(true);
        setError(null);
        setStatus(null);
        try {
            const client = await ensureClient();
            await client.deleteFile(Number(target.rootId), entry.relative_path);
            setStatus(t(`Deleted ${entry.name}.`, `فایل ${entry.name} حذف شد.`));
            await loadDirectory(relPath);
        } catch (err) {
            setError(err instanceof Error ? err.message : errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    const segments = relPath ? relPath.split('/').filter(Boolean) : [];

    return (
        <section
            aria-label={t('Remote file browser', 'مرورگر فایل از راه دور')}
            className="space-y-4 rounded-xl border border-border/80 bg-card p-5"
        >
            <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex flex-wrap items-center gap-2">
                    <FolderOpen className="size-4 text-primary" aria-hidden="true" />
                    <h2 className="text-base font-medium">
                        {target.deviceName} · {target.rootLabel}
                    </h2>
                    <Badge variant={target.online && target.available ? 'secondary' : 'destructive'}>
                        {target.online && target.available ? (
                            <span className="inline-flex items-center gap-1">
                                <Wifi className="size-3" aria-hidden="true" />
                                {connected ? t('P2P Ready', 'P2P متصل') : t('Online', 'آنلاین')}
                            </span>
                        ) : (
                            <span className="inline-flex items-center gap-1">
                                <WifiOff className="size-3" aria-hidden="true" />
                                {t('Offline', 'آفلاین')}
                            </span>
                        )}
                    </Badge>
                </div>
                <div className="flex items-center gap-2">
                    <Button
                        type="button"
                        size="sm"
                        variant="outline"
                        disabled={busy || !target.online || !target.available}
                        onClick={() => void loadDirectory(relPath)}
                    >
                        <RefreshCw className="size-3.5" aria-hidden="true" />
                        {connected ? t('Refresh', 'بروزرسانی') : t('Connect & browse', 'اتصال و مرور')}
                    </Button>
                    <Button
                        type="button"
                        size="sm"
                        variant="ghost"
                        onClick={onClose}
                        aria-label={t('Close browser', 'بستن')}
                    >
                        <X className="size-4" aria-hidden="true" />
                    </Button>
                </div>
            </div>

            <div className="flex flex-wrap items-center gap-1.5 text-xs text-muted-foreground" dir="ltr">
                <Button
                    type="button"
                    size="sm"
                    variant="ghost"
                    className="h-7 px-2"
                    disabled={busy}
                    onClick={() => void loadDirectory('')}
                >
                    /
                </Button>
                {segments.map((seg, i) => {
                    const prefix = segments.slice(0, i + 1).join('/');
                    return (
                        <span key={prefix} className="inline-flex items-center gap-1">
                            <span>/</span>
                            <Button
                                type="button"
                                size="sm"
                                variant="ghost"
                                className="h-7 px-2 font-mono"
                                disabled={busy}
                                onClick={() => void loadDirectory(prefix)}
                            >
                                {seg}
                            </Button>
                        </span>
                    );
                })}
                {relPath && (
                    <Button
                        type="button"
                        size="sm"
                        variant="outline"
                        className="ms-auto h-7 px-2"
                        disabled={busy}
                        onClick={() => void loadDirectory(parentDir(relPath))}
                    >
                        <ArrowUp className="size-3" aria-hidden="true" />
                        {t('Up', 'بالا')}
                    </Button>
                )}
            </div>

            {error && (
                <p role="alert" className="rounded-md border border-destructive/50 p-3 text-xs text-destructive">
                    {error}
                </p>
            )}
            {status && (
                <p role="status" className="rounded-md border bg-muted/40 p-3 text-xs">
                    {status}
                </p>
            )}

            {entries.length === 0 ? (
                <p className="text-xs text-muted-foreground">
                    {connected
                        ? t('Folder is empty.', 'این پوشه خالی است.')
                        : t(
                              'Click "Connect & browse" to open an encrypted direct WebRTC DataChannel (zero server bandwidth).',
                              'برای باز کردن کانال رمزنگاری‌شدهٔ مستقیم WebRTC (بدون مصرف پهنای باند سرور)، روی «اتصال و مرور» بزنید.',
                          )}
                </p>
            ) : (
                <ul className="divide-y rounded-lg border border-border/60">
                    {entries.map((entry) => (
                        <li
                            key={entry.relative_path}
                            className="flex flex-wrap items-center justify-between gap-2 px-3 py-2 text-xs"
                        >
                            <div className="flex min-w-0 items-center gap-2">
                                {entry.is_dir ? (
                                    <Folder className="size-4 shrink-0 text-amber-500" aria-hidden="true" />
                                ) : (
                                    <FileIcon className="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
                                )}
                                {entry.is_dir ? (
                                    <button
                                        type="button"
                                        className="truncate font-mono font-medium hover:underline"
                                        dir="ltr"
                                        disabled={busy}
                                        onClick={() => void loadDirectory(entry.relative_path)}
                                    >
                                        {entry.name}/
                                    </button>
                                ) : (
                                    <span className="truncate font-mono" dir="ltr">
                                        {entry.name}
                                    </span>
                                )}
                            </div>
                            <div className="flex items-center gap-2">
                                {!entry.is_dir && (
                                    <span className="font-mono text-muted-foreground" dir="ltr">
                                        {storageSize(BigInt(entry.size_bytes))}
                                    </span>
                                )}
                                {!entry.is_dir && target.allowRead && (
                                    <Button
                                        type="button"
                                        size="sm"
                                        variant="outline"
                                        disabled={busy}
                                        onClick={() => void handleDownload(entry)}
                                    >
                                        <Download className="size-3.5" aria-hidden="true" />
                                        {t('Download', 'دانلود')}
                                    </Button>
                                )}
                                {!entry.is_dir && target.allowDelete && (
                                    <Button
                                        type="button"
                                        size="sm"
                                        variant="ghost"
                                        disabled={busy}
                                        onClick={() => void handleDelete(entry)}
                                        aria-label={t('Delete remote file', 'حذف فایل از راه دور')}
                                    >
                                        <Trash2 className="size-3.5 text-destructive" aria-hidden="true" />
                                    </Button>
                                )}
                            </div>
                        </li>
                    ))}
                </ul>
            )}
        </section>
    );
}
