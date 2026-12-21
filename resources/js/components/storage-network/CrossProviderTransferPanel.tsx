import { ArrowRightLeft, CheckCircle2, RefreshCw, ShieldCheck, XCircle } from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { useAccountText } from '@/components/account/AccountFields';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { errorLabel, type FileEntry, json, mutate, type Page } from '@/lib/catalog-ui';
import { localizeServerError } from '@/lib/localized-errors';
import { storageSize } from '@/lib/storage-usage';
import { useLocale } from '@/lib/ui-preferences';
import { operationForRoute, waitingMessage, type TransferRoute } from './cross-provider-transfer-state';

export type ProviderCapabilities = {
    provider_kind: string;
    label: string;
    random_access: boolean;
    range_reads: boolean;
    multipart_uploads: boolean;
    resumable_uploads: boolean;
    server_side_copy: boolean;
    native_folders: boolean;
    native_metadata: boolean;
    remote_deletion: boolean;
    max_object_size_bytes: string | null;
    integrity_verification: string;
    quota_discovery: boolean;
};

export type TelegramTargetSummary = {
    id: string;
    kind: string;
    label: string;
    account_id: string | null;
    home_dc: number | null;
    destination_kind: string;
    quota_bytes: string | null;
    max_upload_bytes: string | null;
};

export type MeshRootOption = {
    allow_read: boolean;
    allow_write: boolean;
    id: string;
    label: string;
};

export type MeshDeviceOption = {
    id: string;
    name: string;
    revoked: boolean;
    platform: string;
    roots: MeshRootOption[];
};

export type S3ConnectionOption = {
    id: string;
    label: string;
    bucket: string;
    enabled: boolean;
};

export type ProviderCapabilitiesOverview = {
    capabilities: ProviderCapabilities[];
    telegram_connections: TelegramTargetSummary[];
    s3_connections: S3ConnectionOption[];
    mesh_devices: MeshDeviceOption[];
};

export type CrossProviderTransferSummary = {
    id: string;
    request_id: string;
    operation: string;
    source_kind: string;
    source_ref: string;
    source_file_id: string | null;
    destination_kind: string;
    destination_ref: string;
    destination_object_key: string | null;
    destination_file_id: string | null;
    bytes_total: string;
    bytes_transferred: string;
    source_sha256: string | null;
    destination_sha256: string | null;
    verified: boolean;
    status: string;
    error_message: string | null;
    created_at_unix: string;
    completed_at_unix: string | null;
};

export type S3ReplicaSummary = {
    id: string;
    s3_connection_id: string;
    file_id: string | null;
    object_key: string;
    size_bytes: string;
    sha256_hex: string;
    verified_at_unix: string;
};

type Props = {
    s3Count: number;
    deviceCount: number;
};

export function CrossProviderTransferPanel({ s3Count, deviceCount }: Props) {
    const t = useAccountText();
    const locale = useLocale();

    const [overview, setOverview] = useState<ProviderCapabilitiesOverview | null>(null);
    const [transfers, setTransfers] = useState<CrossProviderTransferSummary[]>([]);
    const [replicas, setReplicas] = useState<S3ReplicaSummary[]>([]);
    const [files, setFiles] = useState<FileEntry[]>([]);
    const [loading, setLoading] = useState(false);
    const [busyKey, setBusyKey] = useState<string | null>(null);
    const [errorText, setErrorText] = useState<string | null>(null);
    const [refreshError, setRefreshError] = useState<string | null>(null);

    const [routeMode, setRouteMode] = useState<TransferRoute>('telegram_to_mesh');
    const [operation, setOperation] = useState<'copy' | 'move' | 'migrate'>('copy');
    const [sourceFileId, setSourceFileId] = useState('');
    const [sourceS3Id, setSourceS3Id] = useState('');
    const [sourceObjectKey, setSourceObjectKey] = useState('');
    const [destS3Id, setDestS3Id] = useState('');
    const [destObjectKey, setDestObjectKey] = useState('');
    const [destTelegramId, setDestTelegramId] = useState('');
    const [destFileName, setDestFileName] = useState('');
    const [meshDeviceId, setMeshDeviceId] = useState('');
    const [meshRootId, setMeshRootId] = useState('');

    const refreshGeneration = useRef(0);
    const pendingRequest = useRef<{ signature: string; id: string } | null>(null);
    const refreshData = useCallback(
        async (statusOnly = false) => {
            const generation = ++refreshGeneration.current;
            setLoading(true);
            try {
                const [capsRes, transfersRes, filesRes] = await Promise.all([
                    statusOnly
                        ? null
                        : json<ProviderCapabilitiesOverview>('/storage-network/capabilities').catch(() => null),
                    json<{ data: CrossProviderTransferSummary[]; replicas: S3ReplicaSummary[] }>(
                        '/storage-network/cross-transfers',
                    ).catch(() => null),
                    statusOnly ? null : json<Page<FileEntry>>('/files/verified').catch(() => null),
                ]);
                if (generation !== refreshGeneration.current) return;
                if (!transfersRes || (!statusOnly && (!capsRes || !filesRes))) {
                    setRefreshError(
                        locale === 'fa'
                            ? 'وضعیت انتقال‌ها به‌روز نشد. اتصال را بررسی کنید و دوباره تلاش کنید.'
                            : 'Could not refresh transfer status. Check your connection and try again.',
                    );
                } else setRefreshError(null);
                if (capsRes) {
                    setOverview(capsRes);
                    if (capsRes.s3_connections.length > 0) {
                        setDestS3Id((cur) => cur || capsRes.s3_connections[0].id);
                        setSourceS3Id((cur) => cur || capsRes.s3_connections[0].id);
                    }
                    if (capsRes.telegram_connections.length > 0) {
                        setDestTelegramId((cur) => cur || capsRes.telegram_connections[0].id);
                    }
                    const firstActiveDevice = capsRes.mesh_devices.find((d) => !d.revoked && d.roots.length > 0);
                    if (firstActiveDevice) {
                        setMeshDeviceId((cur) => cur || firstActiveDevice.id);
                        setMeshRootId((cur) => cur || firstActiveDevice.roots[0]?.id || '');
                    }
                }
                if (transfersRes) {
                    setTransfers(transfersRes.data);
                    setReplicas(transfersRes.replicas);
                }
                if (filesRes) {
                    setFiles(filesRes.data);
                    if (filesRes.data.length > 0) {
                        setSourceFileId((cur) => cur || filesRes.data[0].id);
                    }
                }
            } finally {
                if (generation === refreshGeneration.current) setLoading(false);
            }
        },
        [locale],
    );

    useEffect(() => {
        void refreshData();
    }, [refreshData, s3Count, deviceCount]);

    const active = transfers.some((item) => ['pending', 'in_progress', 'verified'].includes(item.status));
    useEffect(() => {
        if (!active || loading) return;
        const poll = () => {
            if (!document.hidden) void refreshData(true);
        };
        const interval = window.setInterval(poll, 3000);
        document.addEventListener('visibilitychange', poll);
        return () => {
            window.clearInterval(interval);
            document.removeEventListener('visibilitychange', poll);
        };
    }, [active, loading, refreshData]);

    const activeDevices = (overview?.mesh_devices ?? []).filter((d) => !d.revoked && d.platform === 'linux');
    const selectedDevice = activeDevices.find((d) => d.id === meshDeviceId) ?? activeDevices[0] ?? null;
    const roots = (selectedDevice?.roots ?? []).filter((root) =>
        routeMode === 'mesh_to_telegram' ? root.allow_read : root.allow_write,
    );
    const selectedRoot = roots.find((r) => r.id === meshRootId) ?? roots[0];
    const meshRoute = routeMode === 'mesh_to_telegram' || routeMode === 'telegram_to_mesh';
    const transferStatus = (item: CrossProviderTransferSummary) => {
        if (item.status === 'pending') {
            return t('Queued', 'در صف');
        }
        if (item.status === 'in_progress' && item.destination_kind === 'mesh') {
            return t('Waiting for Mesh agent', 'در انتظار عامل Mesh');
        }
        if (waitingMessage(item) === 'mesh_source') {
            return t('Reading from Mesh', 'در حال خواندن از Mesh');
        }
        if (item.status === 'in_progress' && item.destination_kind === 'telegram') {
            return t('Uploading to Telegram', 'در حال بارگذاری در تلگرام');
        }
        if (item.status === 'verified') {
            return t('Verified', 'تأیید شد');
        }
        if (item.status === 'completed') {
            return t('Completed', 'تکمیل شد');
        }
        if (item.status === 'failed') {
            return t('Failed', 'ناموفق');
        }
        if (item.status === 'cancelled') {
            return t('Cancelled', 'لغو شد');
        }
        return item.status;
    };

    function handleRouteChange(next: TransferRoute) {
        setRouteMode(next);
        setErrorText(null);
        setSourceObjectKey('');
        setDestObjectKey('');
        setOperation((current) => operationForRoute(next, current));
    }

    async function handleCreateTransfer(event: React.FormEvent) {
        event.preventDefault();
        setErrorText(null);
        setBusyKey('create');
        try {
            const requestId =
                typeof crypto !== 'undefined' && 'randomUUID' in crypto
                    ? crypto.randomUUID()
                    : `${Date.now().toString(16).slice(-8).padStart(8, '0')}-0000-4000-8000-${Math.random()
                          .toString(16)
                          .slice(2, 14)
                          .padEnd(12, '0')}`;

            const payload: Record<string, unknown> = {
                request_id: requestId,
                operation: operationForRoute(routeMode, operation),
            };

            if (routeMode === 'telegram_to_s3') {
                payload.source_kind = 'telegram';
                payload.destination_kind = 's3';
                payload.source_file_id = Number(sourceFileId) || undefined;
                payload.destination_connection_id = Number(destS3Id) || undefined;
                if (destObjectKey.trim()) payload.destination_object_key = destObjectKey.trim();
            } else if (routeMode === 's3_to_telegram') {
                payload.source_kind = 's3';
                payload.destination_kind = 'telegram';
                payload.source_connection_id = Number(sourceS3Id) || undefined;
                payload.source_object_key = sourceObjectKey.trim();
                payload.destination_connection_id = Number(destTelegramId) || undefined;
                if (destFileName.trim()) payload.destination_name = destFileName.trim();
            } else if (routeMode === 'telegram_to_mesh') {
                payload.source_kind = 'telegram';
                payload.destination_kind = 'mesh';
                payload.source_file_id = Number(sourceFileId) || undefined;
                payload.destination_device_id = Number(selectedDevice?.id ?? meshDeviceId) || undefined;
                payload.destination_root_id = Number(selectedRoot?.id) || undefined;
                if (destObjectKey.trim()) payload.destination_object_key = destObjectKey.trim();
            } else if (routeMode === 'mesh_to_telegram') {
                payload.source_kind = 'mesh';
                payload.destination_kind = 'telegram';
                payload.source_device_id = Number(selectedDevice?.id ?? meshDeviceId) || undefined;
                payload.source_root_id = Number(selectedRoot?.id) || undefined;
                payload.source_object_key = sourceObjectKey.trim();
                payload.destination_connection_id = Number(destTelegramId) || undefined;
            } else {
                payload.source_kind = 'telegram';
                payload.destination_kind = 'telegram';
                payload.source_file_id = Number(sourceFileId) || undefined;
                payload.destination_connection_id = Number(destTelegramId) || undefined;
            }

            // Retrying an ambiguous response must resume the same copy.
            if (meshRoute || routeMode === 'telegram_migrate') {
                const signature = JSON.stringify({ ...payload, request_id: undefined });
                if (pendingRequest.current?.signature === signature) payload.request_id = pendingRequest.current.id;
                else pendingRequest.current = { signature, id: requestId };
            }
            await mutate('/storage-network/cross-transfers', 'POST', payload);
            pendingRequest.current = null;
            await refreshData();
        } catch (error) {
            setErrorText(errorLabel(error, locale));
        } finally {
            setBusyKey(null);
        }
    }

    async function handleExecute(id: string) {
        setErrorText(null);
        setBusyKey(`exec-${id}`);
        try {
            await mutate(`/storage-network/cross-transfers/${id}/execute`, 'POST', {});
            await refreshData();
        } catch (error) {
            setErrorText(errorLabel(error, locale));
        } finally {
            setBusyKey(null);
        }
    }

    async function handleCancel(id: string) {
        setErrorText(null);
        setBusyKey(`cancel-${id}`);
        try {
            await mutate(`/storage-network/cross-transfers/${id}/cancel`, 'POST', {});
            await refreshData();
        } catch (error) {
            setErrorText(errorLabel(error, locale));
        } finally {
            setBusyKey(null);
        }
    }

    return (
        <section
            aria-label={t('Cross-provider storage transfers', 'انتقال بین ارائه‌دهندگان ذخیره‌سازی')}
            className="space-y-4 rounded-xl border border-border/70 bg-card p-4"
        >
            <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="space-y-1">
                    <div className="flex items-center gap-2">
                        <ArrowRightLeft className="size-4 text-primary" aria-hidden="true" />
                        <h2 className="text-sm font-semibold">
                            {t(
                                'Cross-Provider Transfers & Capability Matrix',
                                'انتقال بین ارائه‌دهندگان و ماتریس قابلیت‌ها',
                            )}
                        </h2>
                    </div>
                    <p className="text-xs text-muted-foreground">
                        {t(
                            'Copy files between Telegram accounts and connected Mesh devices.',
                            'کپی فایل بین حساب‌های تلگرام و دستگاه‌های متصل به Mesh.',
                        )}
                    </p>
                </div>
                <Button type="button" size="sm" variant="outline" disabled={loading} onClick={() => void refreshData()}>
                    <RefreshCw className="size-3.5" aria-hidden="true" />
                    {t('Refresh', 'بروزرسانی')}
                </Button>
            </div>

            {overview && overview.capabilities.length > 0 && (
                <div className="grid gap-2.5 sm:grid-cols-3">
                    {overview.capabilities.map((cap) => (
                        <div key={cap.provider_kind} className="space-y-1.5 rounded-lg border border-border/60 p-3">
                            <div className="flex items-center justify-between gap-2">
                                <span className="text-xs font-medium">{cap.label}</span>
                                <Badge variant="secondary" className="font-mono text-[10px]">
                                    {cap.provider_kind}
                                </Badge>
                            </div>
                            <div className="flex flex-wrap gap-1 text-[10px]">
                                <Badge variant={cap.range_reads ? 'outline' : 'secondary'}>
                                    {cap.range_reads
                                        ? t('Range reads', 'خواندن بازه‌ای')
                                        : t('Full stream', 'جریان کامل')}
                                </Badge>
                                <Badge variant={cap.resumable_uploads ? 'outline' : 'secondary'}>
                                    {cap.resumable_uploads
                                        ? t('Resumable', 'ادامه‌پذیر')
                                        : t('Single PUT', 'آپلود یکجا')}
                                </Badge>
                                {cap.native_folders && <Badge variant="outline">{t('Folders', 'پوشه بومی')}</Badge>}
                                {cap.quota_discovery && <Badge variant="outline">{t('Quota', 'سهمیه')}</Badge>}
                            </div>
                            <p dir="ltr" className="font-mono text-[11px] text-muted-foreground">
                                {cap.integrity_verification}
                                {cap.max_object_size_bytes
                                    ? ` · max ${storageSize(BigInt(cap.max_object_size_bytes))}`
                                    : ''}
                            </p>
                        </div>
                    ))}
                </div>
            )}

            <form onSubmit={handleCreateTransfer} className="space-y-3 rounded-lg border border-border/60 p-3">
                <div className="grid gap-2.5 sm:grid-cols-2 lg:grid-cols-4">
                    <div className="space-y-1">
                        <Label htmlFor="cross-route-select" className="text-xs">
                            {t('Route', 'مسیر انتقال')}
                        </Label>
                        <select
                            id="cross-route-select"
                            value={routeMode}
                            onChange={(e) => handleRouteChange(e.target.value as TransferRoute)}
                            className="flex h-9 w-full rounded-md border border-input bg-background px-2.5 text-xs"
                        >
                            <option value="telegram_to_s3">{t('Telegram -> S3 Bucket', 'تلگرام به باکت S3')}</option>
                            <option value="s3_to_telegram">{t('S3 Bucket -> Telegram', 'باکت S3 به تلگرام')}</option>
                            <option value="telegram_to_mesh">
                                {t('Telegram -> Storage Mesh', 'تلگرام به شبکه Mesh')}
                            </option>
                            <option value="mesh_to_telegram">
                                {t('Storage Mesh -> Telegram', 'شبکه Mesh به تلگرام')}
                            </option>
                            <option value="telegram_migrate">
                                {t('Telegram Account A -> B', 'مهاجرت بین حساب تلگرام')}
                            </option>
                        </select>
                    </div>

                    {routeMode !== 'telegram_migrate' && (
                        <div className="space-y-1">
                            <Label htmlFor="cross-op-select" className="text-xs">
                                {t('Operation', 'عملیات')}
                            </Label>
                            <select
                                id="cross-op-select"
                                value={operation}
                                onChange={(e) => setOperation(e.target.value as 'copy' | 'move')}
                                className="flex h-9 w-full rounded-md border border-input bg-background px-2.5 text-xs"
                            >
                                <option value="copy">{t('Copy (verified)', 'کپی تاییدشده')}</option>
                                {routeMode !== 'telegram_to_mesh' && routeMode !== 'mesh_to_telegram' && (
                                    <option value="move">
                                        {t('Move (trash source)', 'انتقال (حذف مبدا پس از تایید)')}
                                    </option>
                                )}
                            </select>
                        </div>
                    )}

                    {(routeMode === 'telegram_to_s3' ||
                        routeMode === 'telegram_to_mesh' ||
                        routeMode === 'telegram_migrate') && (
                        <div className="space-y-1">
                            <Label htmlFor="cross-source-file" className="text-xs">
                                {t('Verified Telegram File', 'فایل تاییدشده تلگرام')}
                            </Label>
                            <select
                                id="cross-source-file"
                                value={sourceFileId}
                                onChange={(e) => setSourceFileId(e.target.value)}
                                className="flex h-9 w-full rounded-md border border-input bg-background px-2.5 text-xs"
                            >
                                {files.length === 0 ? (
                                    <option value="">{t('No verified files', 'فایل تاییدشده‌ای نیست')}</option>
                                ) : (
                                    files.map((file) => (
                                        <option key={file.id} value={file.id}>
                                            #{file.id} · {file.name}
                                        </option>
                                    ))
                                )}
                            </select>
                        </div>
                    )}

                    {routeMode === 's3_to_telegram' && (
                        <>
                            <div className="space-y-1">
                                <Label htmlFor="cross-src-s3" className="text-xs">
                                    {t('Source S3 Bucket', 'باکت S3 مبدا')}
                                </Label>
                                <select
                                    id="cross-src-s3"
                                    value={sourceS3Id}
                                    onChange={(e) => setSourceS3Id(e.target.value)}
                                    className="flex h-9 w-full rounded-md border border-input bg-background px-2.5 text-xs"
                                >
                                    {(overview?.s3_connections ?? []).map((conn) => (
                                        <option key={conn.id} value={conn.id}>
                                            {conn.label} ({conn.bucket})
                                        </option>
                                    ))}
                                </select>
                            </div>
                            <div className="space-y-1">
                                <Label htmlFor="cross-src-key" className="text-xs">
                                    {t('Source Object Key', 'کلید شیء مبدا')}
                                </Label>
                                <Input
                                    id="cross-src-key"
                                    dir="ltr"
                                    value={sourceObjectKey}
                                    onChange={(e) => setSourceObjectKey(e.target.value)}
                                    placeholder="folder/archive.bin"
                                    required
                                />
                            </div>
                        </>
                    )}

                    {routeMode === 'telegram_to_s3' && (
                        <>
                            <div className="space-y-1">
                                <Label htmlFor="cross-dst-s3" className="text-xs">
                                    {t('Destination S3 Bucket', 'باکت S3 مقصد')}
                                </Label>
                                <select
                                    id="cross-dst-s3"
                                    value={destS3Id}
                                    onChange={(e) => setDestS3Id(e.target.value)}
                                    className="flex h-9 w-full rounded-md border border-input bg-background px-2.5 text-xs"
                                >
                                    {(overview?.s3_connections ?? []).map((conn) => (
                                        <option key={conn.id} value={conn.id}>
                                            {conn.label} ({conn.bucket})
                                        </option>
                                    ))}
                                </select>
                            </div>
                            <div className="space-y-1">
                                <Label htmlFor="cross-dst-key" className="text-xs">
                                    {t('Destination Object Key (optional)', 'کلید شیء مقصد (اختیاری)')}
                                </Label>
                                <Input
                                    id="cross-dst-key"
                                    dir="ltr"
                                    value={destObjectKey}
                                    onChange={(e) => setDestObjectKey(e.target.value)}
                                    placeholder="backups/file.bin"
                                />
                            </div>
                        </>
                    )}

                    {(routeMode === 's3_to_telegram' ||
                        routeMode === 'mesh_to_telegram' ||
                        routeMode === 'telegram_migrate') && (
                        <div className="space-y-1">
                            <Label htmlFor="cross-dst-tg" className="text-xs">
                                {t('Destination Telegram Connection', 'اتصال تلگرام مقصد')}
                            </Label>
                            <select
                                id="cross-dst-tg"
                                value={destTelegramId}
                                onChange={(e) => setDestTelegramId(e.target.value)}
                                className="flex h-9 w-full rounded-md border border-input bg-background px-2.5 text-xs"
                            >
                                {(overview?.telegram_connections ?? []).map((tg) => (
                                    <option key={tg.id} value={tg.id}>
                                        {tg.label} ({tg.destination_kind})
                                    </option>
                                ))}
                            </select>
                        </div>
                    )}

                    {routeMode === 's3_to_telegram' && (
                        <div className="space-y-1">
                            <Label htmlFor="cross-dst-name" className="text-xs">
                                {t('Catalog Filename (optional)', 'نام فایل کاتالوگ (اختیاری)')}
                            </Label>
                            <Input
                                id="cross-dst-name"
                                value={destFileName}
                                onChange={(e) => setDestFileName(e.target.value)}
                                placeholder="imported.bin"
                            />
                        </div>
                    )}

                    {(routeMode === 'telegram_to_mesh' || routeMode === 'mesh_to_telegram') && (
                        <>
                            <div className="space-y-1">
                                <Label htmlFor="cross-mesh-device" className="text-xs">
                                    {t('Mesh Device', 'دستگاه Mesh')}
                                </Label>
                                <select
                                    id="cross-mesh-device"
                                    value={selectedDevice?.id ?? ''}
                                    onChange={(e) => {
                                        const dev = activeDevices.find((d) => d.id === e.target.value);
                                        setMeshDeviceId(e.target.value);
                                        setMeshRootId(dev?.roots[0]?.id ?? '');
                                    }}
                                    className="flex h-9 w-full rounded-md border border-input bg-background px-2.5 text-xs"
                                >
                                    {activeDevices.map((dev) => (
                                        <option key={dev.id} value={dev.id}>
                                            {dev.name}
                                        </option>
                                    ))}
                                </select>
                            </div>
                            <div className="space-y-1">
                                <Label htmlFor="cross-mesh-root" className="text-xs">
                                    {t('Mesh Root', 'مسیر مشترک Mesh')}
                                </Label>
                                <select
                                    id="cross-mesh-root"
                                    value={selectedRoot?.id ?? ''}
                                    onChange={(e) => setMeshRootId(e.target.value)}
                                    className="flex h-9 w-full rounded-md border border-input bg-background px-2.5 text-xs"
                                >
                                    {roots.map((root) => (
                                        <option key={root.id} value={root.id}>
                                            {root.label}
                                        </option>
                                    ))}
                                </select>
                            </div>
                            <div className="space-y-1">
                                <Label htmlFor="cross-mesh-path" className="text-xs">
                                    {t('Relative Mesh Path', 'مسیر فایل در Mesh')}
                                </Label>
                                <Input
                                    id="cross-mesh-path"
                                    dir="ltr"
                                    value={routeMode === 'mesh_to_telegram' ? sourceObjectKey : destObjectKey}
                                    onChange={(e) =>
                                        routeMode === 'mesh_to_telegram'
                                            ? setSourceObjectKey(e.target.value)
                                            : setDestObjectKey(e.target.value)
                                    }
                                    required={routeMode === 'mesh_to_telegram'}
                                    placeholder="exports/file.bin"
                                />
                            </div>
                        </>
                    )}
                </div>

                {(routeMode === 'telegram_to_mesh' || routeMode === 'mesh_to_telegram') && (
                    <p className="text-xs text-muted-foreground">
                        {!selectedRoot
                            ? t(
                                  'Select a Linux device with a shared folder that allows this operation.',
                                  'یک دستگاه لینوکسی با پوشهٔ مشترک و دسترسی مناسب انتخاب کنید.',
                              )
                            : t(
                                  'The Linux Mesh agent copies through the server when the folder is online. The source is kept.',
                                  'عامل لینوکس Mesh پس از اتصال پوشه، فایل را از طریق سرور کپی می‌کند. فایل مبدأ باقی می‌ماند.',
                              )}
                    </p>
                )}
                {errorText && <p className="text-xs text-destructive">{errorText}</p>}
                {refreshError && (
                    <p role="status" className="text-xs text-destructive">
                        {refreshError}
                    </p>
                )}

                <div className="flex justify-end">
                    <Button
                        type="submit"
                        size="sm"
                        disabled={
                            busyKey === 'create' ||
                            (meshRoute &&
                                (!selectedRoot || (routeMode === 'mesh_to_telegram' ? !destTelegramId : !sourceFileId)))
                        }
                    >
                        <ShieldCheck className="size-3.5" aria-hidden="true" />
                        {t('Start transfer', 'شروع انتقال')}
                    </Button>
                </div>
            </form>

            {transfers.length > 0 && (
                <ul className="divide-y rounded-md border border-border/60">
                    {transfers.map((item) => (
                        <li key={item.id} className="flex flex-wrap items-center justify-between gap-2 p-2.5 text-xs">
                            <div className="min-w-0 space-y-0.5">
                                <div className="flex flex-wrap items-center gap-1.5">
                                    <Badge variant="outline" className="font-mono text-[10px]">
                                        {item.operation}
                                    </Badge>
                                    <span className="font-medium">
                                        {item.source_kind} → {item.destination_kind}
                                    </span>
                                    <Badge
                                        variant={
                                            item.status === 'completed'
                                                ? 'secondary'
                                                : item.status === 'failed'
                                                  ? 'destructive'
                                                  : 'outline'
                                        }
                                    >
                                        {transferStatus(item)}
                                    </Badge>
                                    {item.verified && (
                                        <Badge
                                            variant="outline"
                                            className="gap-1 text-emerald-600 dark:text-emerald-400"
                                        >
                                            <CheckCircle2 className="size-3" aria-hidden="true" />
                                            SHA-256
                                        </Badge>
                                    )}
                                </div>
                                <p dir="ltr" className="break-all font-mono text-[11px] text-muted-foreground">
                                    {item.source_ref} → {item.destination_ref}
                                    {item.destination_object_key ? ` (${item.destination_object_key})` : ''} ·{' '}
                                    {storageSize(BigInt(item.bytes_transferred || '0'))} /{' '}
                                    {storageSize(BigInt(item.bytes_total || '0'))}
                                </p>
                                {!item.error_message && waitingMessage(item) && (
                                    <p className="text-muted-foreground">
                                        {waitingMessage(item) === 'mesh_destination'
                                            ? t(
                                                  'Waiting for the Mesh agent to transfer and confirm the file.',
                                                  'در انتظار انتقال و تأیید فایل توسط عامل Mesh.',
                                              )
                                            : waitingMessage(item) === 'mesh_source'
                                              ? t(
                                                    'Waiting for the Mesh agent to read and send the file.',
                                                    'در انتظار خواندن و ارسال فایل توسط عامل Mesh.',
                                                )
                                              : waitingMessage(item) === 'telegram_destination'
                                                ? t(
                                                      'Waiting for Telegram upload and destination confirmation.',
                                                      'در انتظار بارگذاری تلگرام و تأیید مقصد.',
                                                  )
                                                : t('Transfer is in progress.', 'انتقال در حال انجام است.')}
                                    </p>
                                )}
                                {item.error_message && (
                                    <p className="text-destructive">
                                        {localizeServerError(null, item.error_message, locale)}
                                    </p>
                                )}
                            </div>
                            <div className="flex items-center gap-1.5">
                                {item.status === 'pending' && (
                                    <Button
                                        type="button"
                                        size="sm"
                                        variant="outline"
                                        disabled={busyKey === `exec-${item.id}`}
                                        onClick={() => void handleExecute(item.id)}
                                    >
                                        <ArrowRightLeft className="size-3.5" aria-hidden="true" />
                                        {t('Execute', 'اجرا')}
                                    </Button>
                                )}
                                {(item.status === 'pending' ||
                                    item.status === 'in_progress' ||
                                    item.status === 'verified') && (
                                    <Button
                                        type="button"
                                        size="sm"
                                        variant="ghost"
                                        disabled={busyKey === `cancel-${item.id}`}
                                        onClick={() => void handleCancel(item.id)}
                                    >
                                        <XCircle className="size-3.5" aria-hidden="true" />
                                        {t('Cancel', 'لغو')}
                                    </Button>
                                )}
                            </div>
                        </li>
                    ))}
                </ul>
            )}

            {replicas.length > 0 && (
                <div className="space-y-1.5">
                    <p className="text-xs font-medium text-muted-foreground">
                        {t('Verified S3 Replicas', 'نسخه‌های تاییدشده S3')}
                    </p>
                    <ul className="divide-y rounded-md border border-border/60">
                        {replicas.slice(0, 8).map((rep) => (
                            <li key={rep.id} className="flex flex-wrap items-center justify-between gap-2 p-2 text-xs">
                                <span dir="ltr" className="break-all font-mono">
                                    {rep.object_key}
                                </span>
                                <span dir="ltr" className="font-mono text-[11px] text-muted-foreground">
                                    {storageSize(BigInt(rep.size_bytes || '0'))} · {rep.sha256_hex.slice(0, 16)}…
                                </span>
                            </li>
                        ))}
                    </ul>
                </div>
            )}
        </section>
    );
}
