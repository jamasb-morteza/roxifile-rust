import { Head, Link, router, usePage } from '@inertiajs/react';
import { toast } from '@ui-sdk/react/toast';
import {
    ArrowRightLeft,
    CheckCircle2,
    Clipboard,
    Cloud,
    Copy,
    Database,
    FolderOpen,
    HardDrive,
    KeyRound,
    Laptop,
    Monitor,
    MoreHorizontal,
    Plus,
    Radio,
    RefreshCw,
    Server,
    ShieldAlert,
    Smartphone,
    Trash2,
    Wifi,
    XCircle,
    Zap,
} from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { useAccountText } from '@/components/account/AccountFields';
import { CrossProviderTransferPanel } from '@/components/storage-network/CrossProviderTransferPanel';
import { PairingQrCard } from '@/components/storage-network/PairingQrCard';
import { RemoteRootBrowser, type RemoteBrowseTarget } from '@/components/storage-network/RemoteRootBrowser';
import { TelegramDrivesTab } from '@/components/storage-network/TelegramDrivesTab';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { ChoiceCard, ChoiceCardGroup } from '@/components/ui/choice-card';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogHeader,
    DialogTitle,
    DialogTrigger,
} from '@/components/ui/dialog';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuSeparator,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { IconBadge, type IconTone } from '@/components/ui/icon-badge';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { AppSelect } from '@/components/ui/select';
import { SegmentedControl, SegmentedControlItem } from '@/components/ui/segmented-control';
import { Switch } from '@/components/ui/switch';
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs';
import { errorLabel, json, mutate } from '@/lib/catalog-ui';
import { type MeshSignalEnvelope, MeshWebRtcSession, type WebRtcConnectionState } from '@/lib/mesh-webrtc';
import type { ClientDownloadsCatalog } from '@/lib/pairing-link';
import { RealtimeSubscriptionClient, readBrowserCsrfToken, readBrowserReverbConfig } from '@/lib/realtime';
import { storageSize } from '@/lib/storage-usage';
import { transferProgressPercent } from '@/lib/transfer-ui-helpers';
import { useLocale } from '@/lib/ui-preferences';

export type StorageProviderDescriptor = {
    id: string;
    provider_kind: string;
    name: string;
    platform: string;
    online: boolean;
    connection_type: string;
    can_read: boolean;
    can_write: boolean;
    can_delete: boolean;
    supports_range_read: boolean;
    supports_resumable_write: boolean;
    supports_direct_p2p: boolean;
    total_bytes: string | null;
    free_bytes: string | null;
};

export type MeshSharedRootSummary = {
    id: string;
    device_id: string;
    label: string;
    root_kind: string;
    mount_identity: string | null;
    relative_label_path: string;
    allow_read: boolean;
    allow_write: boolean;
    allow_delete: boolean;
    total_bytes: string | null;
    free_bytes: string | null;
    available: boolean;
};

export type MeshDeviceSummary = {
    id: string;
    name: string;
    platform: string;
    agent_version: string | null;
    iroh_node_id: string | null;
    relay_url: string | null;
    lan_addrs: string[];
    connection_type: string;
    online: boolean;
    revoked: boolean;
    last_seen_unix: string | null;
    roots: MeshSharedRootSummary[];
};

export type MeshPairingTokenSummary = {
    id: string;
    label: string;
    platform: string;
    expires_at_unix: string;
};

export type MeshTransferSummary = {
    priority: string;
    id: string;
    source_device_id: string;
    source_device_name: string;
    source_root_id: string;
    source_path: string;
    dest_device_id: string;
    dest_device_name: string;
    dest_root_id: string;
    dest_path: string;
    size_bytes: string | null;
    transferred_bytes: string;
    expected_sha256: string | null;
    verified_sha256: string | null;
    transport_mode: string;
    status: string;
    publication_authorized?: boolean;
    lan_scoped?: boolean;
    error_message: string | null;
    expires_at_unix: string;
    created_at_unix: string;
    completed_at_unix: string | null;
};

export type MeshClipboardItemSummary = {
    id: string;
    source_device_id: string | null;
    source_device_name: string | null;
    target_device_id: string | null;
    content_kind: string;
    body: string;
    expires_at_unix: string;
    created_at_unix: string;
};

export type S3ConnectionSummary = {
    id: string;
    label: string;
    endpoint_url: string;
    region: string;
    bucket: string;
    key_prefix: string;
    access_key_id_masked: string;
    path_style: boolean;
    enabled: boolean;
    last_probe_ok: boolean | null;
    last_probe_at_unix: string | null;
};

export type StorageNetworkOverview = {
    providers: StorageProviderDescriptor[];
    devices: MeshDeviceSummary[];
    active_pairings: MeshPairingTokenSummary[];
    transfers: MeshTransferSummary[];
    clipboard_items: MeshClipboardItemSummary[];
    s3_connections: S3ConnectionSummary[];
};

function formatBytesText(raw: string | null): string {
    if (!raw) return '—';
    try {
        const val = BigInt(raw);
        return storageSize(val < 0n ? 0n : val);
    } catch {
        return raw;
    }
}

export default function StorageNetworkIndex({
    network,
    clients,
}: {
    network: StorageNetworkOverview;
    clients?: ClientDownloadsCatalog;
}) {
    const t = useAccountText();
    const locale = useLocale();
    const playbackOwner = usePage<{ playbackOwner?: string | null }>().props.playbackOwner ?? null;

    useEffect(() => {
        if (!playbackOwner) return;
        const config = readBrowserReverbConfig();
        if (!config) return;
        const reloadNetwork = () => {
            router.reload({ only: ['network'] });
        };
        const client = new RealtimeSubscriptionClient({
            config,
            channelName: `private-users.${playbackOwner}`,
            csrfToken: readBrowserCsrfToken,
            onEvent: (eventName) => {
                if (eventName === 'StorageNetworkUpdated') {
                    reloadNetwork();
                }
            },
            onSnapshotResync: reloadNetwork,
        });
        client.start();
        return () => client.stop();
    }, [playbackOwner]);

    const [label, setLabel] = useState('');
    const [platform, setPlatform] = useState('linux');
    const [pairingBusy, setPairingBusy] = useState(false);
    const [issuedPairingCode, setIssuedPairingCode] = useState<string | null>(null);
    const [rotatedToken, setRotatedToken] = useState<{ deviceId: string; token: string } | null>(null);
    const [rotateDevice, setRotateDevice] = useState<string | null>(null);
    const [rotatePassword, setRotatePassword] = useState('');
    const [reenrollDevice, setReenrollDevice] = useState<string | null>(null);
    const [reenrollPassword, setReenrollPassword] = useState('');

    const [actionError, setActionError] = useState<string | null>(null);
    const [copiedValue, setCopiedValue] = useState<string | null>(null);

    const [rootFormDevice, setRootFormDevice] = useState<string | null>(null);
    const [rootLabel, setRootLabel] = useState('');
    const [rootKind, setRootKind] = useState('external_drive');
    const [rootPath, setRootPath] = useState('');
    const [rootMount, setRootMount] = useState('');
    const [rootRead, setRootRead] = useState(true);
    const [rootWrite, setRootWrite] = useState(true);
    const [rootDelete, setRootDelete] = useState(false);
    const [busyKey, setBusyKey] = useState<string | null>(null);
    const [browseTarget, setBrowseTarget] = useState<RemoteBrowseTarget | null>(null);

    const activeDevices = network.devices.filter((d) => !d.revoked);
    const readableRoots = activeDevices.flatMap((d) =>
        d.roots.filter((r) => r.allow_read).map((r) => ({ device: d, root: r })),
    );
    const writableRoots = activeDevices.flatMap((d) =>
        d.roots.filter((r) => r.allow_write).map((r) => ({ device: d, root: r })),
    );

    const [srcSelection, setSrcSelection] = useState(() =>
        readableRoots[0] ? `${readableRoots[0].device.id}:${readableRoots[0].root.id}` : '',
    );
    const [srcPath, setSrcPath] = useState('');
    const [dstSelection, setDstSelection] = useState(() =>
        writableRoots[0] ? `${writableRoots[0].device.id}:${writableRoots[0].root.id}` : '',
    );
    const [dstPath, setDstPath] = useState('');
    const [transportMode, setTransportMode] = useState('auto');
    const [transferPriority, setTransferPriority] = useState('normal');
    const [clipboardBody, setClipboardBody] = useState('');
    const [clipboardTarget, setClipboardTarget] = useState('');
    const [clipboardTtl, setClipboardTtl] = useState('900');
    const [s3Label, setS3Label] = useState('');
    const [s3Endpoint, setS3Endpoint] = useState('');
    const [s3Region, setS3Region] = useState('us-east-1');
    const [s3Bucket, setS3Bucket] = useState('');
    const [s3Prefix, setS3Prefix] = useState('');
    const [s3AccessKey, setS3AccessKey] = useState('');
    const [s3SecretKey, setS3SecretKey] = useState('');
    const [pairDialogOpen, setPairDialogOpen] = useState(
        () => typeof window !== 'undefined' && new URLSearchParams(window.location.search).get('action') === 'pair',
    );
    const [telegramDialogOpen, setTelegramDialogOpen] = useState(false);
    const [s3DialogOpen, setS3DialogOpen] = useState(false);
    const [activeTab, setActiveTab] = useState(() => {
        if (typeof window !== 'undefined') {
            const tab = new URLSearchParams(window.location.search).get('tab');
            if (tab && ['devices', 'telegram', 'transfers', 'clipboard', 's3'].includes(tab)) return tab;
        }
        return 'devices';
    });
    const [pairedBaselineIds, setPairedBaselineIds] = useState<string[] | null>(null);
    const [connectedDeviceName, setConnectedDeviceName] = useState<string | null>(null);
    const [webrtcStates, setWebrtcStates] = useState<Record<string, WebRtcConnectionState>>({});
    const webrtcSessions = useRef<Record<string, MeshWebRtcSession>>({});

    const telegramProviders = network.providers.filter((p) => {
        const k = p.provider_kind.toLowerCase();
        return k === 'telegram' || k === 'telegram_managed';
    });
    const telegramOnline = telegramProviders.some((p) => p.online);
    const onlineDeviceCount = activeDevices.filter((d) => d.online).length;
    const totalRootCount = activeDevices.reduce((sum, d) => sum + d.roots.length, 0);

    function defaultDeviceLabel(kind: string): string {
        const names: Record<string, [string, string]> = {
            linux: ['Linux Device', 'دستگاه لینوکس'],
            windows: ['Windows PC', 'رایانه ویندوز'],
            macos: ['Mac', 'مک'],
            android: ['Android Phone', 'گوشی اندروید'],
            ios: ['iPhone / iPad', 'آیفون / آیپد'],
            nas: ['NAS Server', 'سرور NAS'],
        };
        return names[kind] ? t(...names[kind]) : t('My Device', 'دستگاه من');
    }

    function openAddDeviceDialog() {
        setActionError(null);
        setIssuedPairingCode(null);
        setConnectedDeviceName(null);
        setPairedBaselineIds(null);
        setPairDialogOpen(true);
    }

    function closePairDialog() {
        setPairDialogOpen(false);
        setIssuedPairingCode(null);
        setConnectedDeviceName(null);
        setPairedBaselineIds(null);
    }

    useEffect(() => {
        if (!pairDialogOpen || !issuedPairingCode || connectedDeviceName) return;
        const baseline = new Set(pairedBaselineIds ?? []);
        let cancelled = false;
        const timer = window.setInterval(() => {
            void json<StorageNetworkOverview>('/storage-network/overview')
                .then((next) => {
                    if (cancelled) return;
                    const fresh = next.devices.find((d) => !d.revoked && !baseline.has(d.id));
                    if (fresh) {
                        setConnectedDeviceName(fresh.name);
                        toast.success(
                            t(`Device "${fresh.name}" connected!`, `دستگاه «${fresh.name}» با موفقیت متصل شد!`),
                        );
                        router.reload({ only: ['network'] });
                    }
                })
                .catch(() => {
                    /* Background polling ignores transient errors. */
                });
        }, 3000);
        return () => {
            cancelled = true;
            window.clearInterval(timer);
        };
    }, [pairDialogOpen, issuedPairingCode, connectedDeviceName, pairedBaselineIds, t]);

    function platformLabel(kind: string): string {
        const labels: Record<string, [string, string]> = {
            telegram: ['Telegram Cloud', 'فضای ابری تلگرام'],
            linux: ['Linux', 'لینوکس'],
            windows: ['Windows', 'ویندوز'],
            macos: ['macOS', 'مک‌اواس'],
            android: ['Android', 'اندروید'],
            ios: ['iOS', 'آیفون / آیپد'],
            nas: ['NAS / Server', 'سرور / NAS'],
            s3: ['S3 Object', 'ذخیره‌ساز S3'],
        };
        return labels[kind] ? t(...labels[kind]) : kind;
    }

    function connectionLabel(kind: string): string {
        const labels: Record<string, [string, string]> = {
            mtproto: ['MTProto', 'MTProto'],
            managed_mtproto: ['Managed MTProto', 'MTProto مدیریت‌شده'],
            direct: ['Iroh QUIC P2P', 'مستقیم Iroh P2P'],
            lan: ['LAN Direct', 'شبکه محلی'],
            relay: ['Relay Fallback', 'رله'],
            https_wss: ['HTTPS/WSS Fallback', 'HTTPS/WSS'],
            offline: ['Offline', 'آفلاین'],
        };
        return labels[kind] ? t(...labels[kind]) : kind;
    }

    function rootKindLabel(kind: string): string {
        const labels: Record<string, [string, string]> = {
            internal_drive: ['Internal drive', 'درایو داخلی'],
            external_drive: ['External drive', 'هارد اکسترنال'],
            removable: ['Removable volume', 'حافظه جداشدنی'],
            nas: ['NAS volume', 'شبکه NAS'],
            mobile_storage: ['Mobile storage', 'حافظه موبایل'],
            directory: ['Shared folder', 'پوشه اشتراکی'],
        };
        return labels[kind] ? t(...labels[kind]) : kind;
    }

    function transportModeLabel(mode: string): string {
        const labels: Record<string, [string, string]> = {
            auto: ['Automatic (direct)', 'خودکار (مستقیم)'],
            lan_direct: ['LAN Direct (E2EE)', 'شبکه محلی مستقیم (E2EE)'],
            iroh_p2p: ['Iroh QUIC P2P', 'مستقیم Iroh P2P'],
            webrtc: ['WebRTC DataChannel', 'WebRTC DataChannel'],
            relay: ['Relay Fallback', 'رله اضطراری'],
        };
        return labels[mode] ? t(...labels[mode]) : mode;
    }

    function transferStatusLabel(status: string): string {
        const labels: Record<string, [string, string]> = {
            pending: ['Pending peer', 'در انتظار دستگاه'],
            in_progress: ['Transferring', 'در حال انتقال'],
            completed: ['Verified & completed', 'تایید و تکمیل شد'],
            failed: ['Failed', 'ناموفق'],
            cancelled: ['Cancelled', 'لغو شد'],
        };
        return labels[status] ? t(...labels[status]) : status;
    }

    async function copyText(text: string) {
        try {
            await navigator.clipboard.writeText(text);
            setCopiedValue(text);
        } catch {
            setCopiedValue(null);
        }
    }

    async function handleCreatePairing(event: React.FormEvent) {
        event.preventDefault();
        setActionError(null);
        setPairingBusy(true);
        const deviceLabel = label.trim() || defaultDeviceLabel(platform);
        try {
            const res = await mutate<{ pairing_code: string }>('/storage-network/pairings', 'POST', {
                label: deviceLabel,
                platform,
            });
            setPairedBaselineIds(network.devices.filter((d) => !d.revoked).map((d) => d.id));
            setConnectedDeviceName(null);
            setIssuedPairingCode(res.pairing_code);
            setLabel('');
            toast.success(t('Pairing link generated.', 'لینک اتصال ساخته شد.'));
            router.reload({ only: ['network'] });
        } catch (error) {
            const msg = errorLabel(error, locale);
            setActionError(msg);
            toast.error(msg);
        } finally {
            setPairingBusy(false);
        }
    }

    async function handleRotate(event: React.FormEvent, deviceId: string) {
        event.preventDefault();
        setActionError(null);
        setBusyKey(`rotate-${deviceId}`);
        try {
            const res = await mutate<{ device_id: string; auth_token: string }>(
                `/storage-network/devices/${deviceId}/rotate`,
                'POST',
                {
                    password: rotatePassword,
                },
            );
            setRotatedToken({ deviceId: res.device_id, token: res.auth_token });
            setRotateDevice(null);
            router.reload({ only: ['network'] });
        } catch (error) {
            setActionError(errorLabel(error, locale));
        } finally {
            setRotatePassword('');
            setBusyKey(null);
        }
    }

    async function handleReenroll(event: React.FormEvent, deviceId: string) {
        event.preventDefault();
        setActionError(null);
        setBusyKey(`reenroll-${deviceId}`);
        try {
            const res = await mutate<{ pairing_code: string }>(
                `/storage-network/devices/${deviceId}/reenroll`,
                'POST',
                {
                    password: reenrollPassword,
                },
            );
            setPairedBaselineIds(network.devices.filter((d) => !d.revoked).map((d) => d.id));
            setConnectedDeviceName(null);
            setIssuedPairingCode(res.pairing_code);
            setPairDialogOpen(true);
            setReenrollDevice(null);
            setRotatedToken(null);
            router.reload({ only: ['network'] });
        } catch (error) {
            setActionError(errorLabel(error, locale));
        } finally {
            setReenrollPassword('');
            setBusyKey(null);
        }
    }

    async function handleRevoke(deviceId: string) {
        setActionError(null);
        setBusyKey(`revoke-${deviceId}`);
        try {
            await mutate(`/storage-network/devices/${deviceId}`, 'DELETE', {});
            router.reload({ only: ['network'] });
        } catch (error) {
            setActionError(errorLabel(error, locale));
        } finally {
            setBusyKey(null);
        }
    }

    async function handleCreateRoot(event: React.FormEvent, deviceId: string) {
        event.preventDefault();
        setActionError(null);
        setBusyKey(`root-add-${deviceId}`);
        try {
            await mutate(`/storage-network/devices/${deviceId}/roots`, 'POST', {
                label: rootLabel,
                root_kind: rootKind,
                relative_label_path: rootPath,
                mount_identity: rootMount.trim() || null,
                allow_read: rootRead,
                allow_write: rootWrite,
                allow_delete: rootDelete,
            });
            setRootFormDevice(null);
            setRootLabel('');
            setRootPath('');
            setRootMount('');
            router.reload({ only: ['network'] });
        } catch (error) {
            setActionError(errorLabel(error, locale));
        } finally {
            setBusyKey(null);
        }
    }

    async function toggleRootGrant(root: MeshSharedRootSummary, field: 'allow_read' | 'allow_write' | 'allow_delete') {
        setActionError(null);
        setBusyKey(`grant-${root.id}-${field}`);
        try {
            await mutate(`/storage-network/devices/${root.device_id}/roots/${root.id}`, 'PATCH', {
                allow_read: field === 'allow_read' ? !root.allow_read : root.allow_read,
                allow_write: field === 'allow_write' ? !root.allow_write : root.allow_write,
                allow_delete: field === 'allow_delete' ? !root.allow_delete : root.allow_delete,
            });
            router.reload({ only: ['network'] });
        } catch (error) {
            setActionError(errorLabel(error, locale));
        } finally {
            setBusyKey(null);
        }
    }

    async function handleDeleteRoot(root: MeshSharedRootSummary) {
        setActionError(null);
        setBusyKey(`root-del-${root.id}`);
        try {
            await mutate(`/storage-network/devices/${root.device_id}/roots/${root.id}`, 'DELETE', {});
            router.reload({ only: ['network'] });
        } catch (error) {
            setActionError(errorLabel(error, locale));
        } finally {
            setBusyKey(null);
        }
    }

    const effectiveSrc = readableRoots.some((x) => `${x.device.id}:${x.root.id}` === srcSelection)
        ? srcSelection
        : readableRoots[0]
          ? `${readableRoots[0].device.id}:${readableRoots[0].root.id}`
          : '';
    const effectiveDst = writableRoots.some((x) => `${x.device.id}:${x.root.id}` === dstSelection)
        ? dstSelection
        : writableRoots[0]
          ? `${writableRoots[0].device.id}:${writableRoots[0].root.id}`
          : '';

    async function handleCreateTransfer(event: React.FormEvent) {
        event.preventDefault();
        if (!effectiveSrc || !effectiveDst) return;
        const [sourceDeviceId, sourceRootId] = effectiveSrc.split(':').map(Number);
        const [destDeviceId, destRootId] = effectiveDst.split(':').map(Number);
        setActionError(null);
        setBusyKey('transfer-create');
        try {
            await mutate('/storage-network/transfers', 'POST', {
                source_device_id: sourceDeviceId,
                source_root_id: sourceRootId,
                source_path: srcPath,
                dest_device_id: destDeviceId,
                dest_root_id: destRootId,
                dest_path: dstPath,
                transport_mode: transportMode,
                priority: transferPriority,
            });
            setSrcPath('');
            setDstPath('');
            router.reload({ only: ['network'] });
        } catch (error) {
            setActionError(errorLabel(error, locale));
        } finally {
            setBusyKey(null);
        }
    }

    async function handleCancelTransfer(transferId: string) {
        setActionError(null);
        setBusyKey(`transfer-cancel-${transferId}`);
        try {
            await mutate(`/storage-network/transfers/${transferId}/cancel`, 'POST', {});
            router.reload({ only: ['network'] });
        } catch (error) {
            setActionError(errorLabel(error, locale));
        } finally {
            setBusyKey(null);
        }
    }

    async function handleToggleWebRtc(deviceId: string) {
        const current = webrtcStates[deviceId];
        if (current === 'connected' || current === 'signaling') {
            webrtcSessions.current[deviceId]?.close();
            delete webrtcSessions.current[deviceId];
            setWebrtcStates((prev) => ({ ...prev, [deviceId]: 'closed' }));
            return;
        }
        setActionError(null);
        const session = new MeshWebRtcSession();
        webrtcSessions.current[deviceId] = session;
        try {
            await session.connectToDevice(deviceId, {
                onStateChange: (state) => {
                    setWebrtcStates((prev) => ({ ...prev, [deviceId]: state }));
                },
                sendSignal: async (req) => {
                    await mutate('/storage-network/signals', 'POST', req);
                },
                pollSignals: async () => {
                    const res = await json<{ data: MeshSignalEnvelope[] }>('/storage-network/signals');
                    return res.data;
                },
            });
        } catch (error) {
            setActionError(errorLabel(error, locale));
        }
    }

    async function handleCreateClipboard(event: React.FormEvent) {
        event.preventDefault();
        setActionError(null);
        setBusyKey('clipboard-send');
        try {
            const trimmed = clipboardBody.trim();
            const isLink = trimmed.startsWith('https://') || trimmed.startsWith('http://');
            await mutate('/storage-network/clipboard', 'POST', {
                target_device_id: clipboardTarget ? Number(clipboardTarget) : null,
                content_kind: isLink ? 'link' : 'text',
                body: clipboardBody,
                ttl_seconds: Number(clipboardTtl),
            });
            setClipboardBody('');
            router.reload({ only: ['network'] });
        } catch (error) {
            setActionError(errorLabel(error, locale));
        } finally {
            setBusyKey(null);
        }
    }

    async function handleDeleteClipboard(itemId: string) {
        setActionError(null);
        setBusyKey(`clipboard-del-${itemId}`);
        try {
            await mutate(`/storage-network/clipboard/${itemId}`, 'DELETE', {});
            router.reload({ only: ['network'] });
        } catch (error) {
            setActionError(errorLabel(error, locale));
        } finally {
            setBusyKey(null);
        }
    }

    async function handleCreateS3(event: React.FormEvent) {
        event.preventDefault();
        setActionError(null);
        setBusyKey('s3-create');
        try {
            await mutate('/storage-network/s3', 'POST', {
                label: s3Label,
                endpoint_url: s3Endpoint,
                region: s3Region,
                bucket: s3Bucket,
                key_prefix: s3Prefix,
                access_key_id: s3AccessKey,
                secret_access_key: s3SecretKey,
                path_style: true,
            });
            setS3Label('');
            setS3Endpoint('');
            setS3Bucket('');
            setS3Prefix('');
            setS3AccessKey('');
            setS3SecretKey('');
            setS3DialogOpen(false);
            toast.success(t('S3 bucket connected.', 'باکت S3 اضافه شد.'));
            router.reload({ only: ['network'] });
        } catch (error) {
            const msg = errorLabel(error, locale);
            setActionError(msg);
            toast.error(msg);
        } finally {
            setBusyKey(null);
        }
    }

    async function handleProbeS3(id: string) {
        setActionError(null);
        setBusyKey(`s3-probe-${id}`);
        try {
            await mutate(`/storage-network/s3/${id}/probe`, 'POST', {});
            router.reload({ only: ['network'] });
        } catch (error) {
            setActionError(errorLabel(error, locale));
        } finally {
            setBusyKey(null);
        }
    }

    async function handleDeleteS3(id: string) {
        setActionError(null);
        setBusyKey(`s3-del-${id}`);
        try {
            await mutate(`/storage-network/s3/${id}`, 'DELETE', {});
            router.reload({ only: ['network'] });
        } catch (error) {
            setActionError(errorLabel(error, locale));
        } finally {
            setBusyKey(null);
        }
    }

    return (
        <main lang={locale} dir={locale === 'fa' ? 'rtl' : 'ltr'} className="min-h-full">
            <Head title={t('Storage network', 'شبکه ذخیره‌سازی')} />
            <div className="workspace-frame workspace-page">
                <header className="workspace-heading">
                    <div className="min-w-0 space-y-1">
                        <h1 className="page-title">{t('Storage network', 'شبکه ذخیره‌سازی')}</h1>
                        <p className="text-sm text-muted-foreground">
                            {t(
                                'Manage your Telegram cloud, S3 buckets, and connected devices in one place.',
                                'فضای ابری تلگرام، سرویس S3 و دستگاه‌های متصل خود را یکجا مدیریت کنید.',
                            )}
                        </p>
                    </div>
                    <Button
                        type="button"
                        variant="outline"
                        size="sm"
                        onClick={() => router.reload({ only: ['network'] })}
                    >
                        <RefreshCw className="size-3.5" aria-hidden="true" />
                        {t('Refresh', 'تازه‌سازی')}
                    </Button>
                </header>

                {actionError && (
                    <p
                        role="alert"
                        className="rounded-md border border-danger-text/30 bg-muted/40 p-3 text-sm text-danger-text"
                    >
                        {actionError}
                    </p>
                )}

                <section
                    aria-label={t('Network summary', 'خلاصه وضعیت شبکه')}
                    className="flex flex-wrap items-center gap-2 rounded-xl border border-border/75 bg-card px-3.5 py-2.5 text-xs shadow-2xs"
                >
                    <Link
                        href="/account?section=connections"
                        className="inline-flex items-center gap-1.5 rounded-lg border border-border/70 bg-muted/35 px-2.5 py-1 font-medium hover:bg-accent"
                    >
                        <Cloud className="size-3.5 text-sky-600 dark:text-sky-300" aria-hidden="true" />
                        <span>{t('Telegram Cloud', 'فضای ابری تلگرام')}</span>
                        <span
                            className={
                                'size-2 rounded-full ' + (telegramOnline ? 'bg-emerald-500' : 'bg-muted-foreground')
                            }
                            aria-hidden="true"
                        />
                    </Link>
                    <span className="inline-flex items-center gap-1.5 rounded-lg bg-muted/40 px-2.5 py-1 text-muted-foreground">
                        <Laptop className="size-3.5 text-teal-600 dark:text-teal-300" aria-hidden="true" />
                        <span className="font-medium text-foreground tabular-nums">
                            {onlineDeviceCount}/{activeDevices.length}
                        </span>
                        <span>{t('devices online', 'دستگاه آنلاین')}</span>
                    </span>
                    <span className="inline-flex items-center gap-1.5 rounded-lg bg-muted/40 px-2.5 py-1 text-muted-foreground">
                        <FolderOpen className="size-3.5" aria-hidden="true" />
                        <span className="font-medium text-foreground tabular-nums">{totalRootCount}</span>
                        <span>{t('shared folders', 'پوشه اشتراکی')}</span>
                    </span>
                    <Button
                        type="button"
                        size="sm"
                        className="ms-auto h-7 gap-1 px-2.5 text-xs"
                        onClick={() => {
                            if (activeTab === 'telegram') setTelegramDialogOpen(true);
                            else if (activeTab === 's3') setS3DialogOpen(true);
                            else openAddDeviceDialog();
                        }}
                    >
                        <Plus className="size-3.5" aria-hidden="true" />
                        {activeTab === 'telegram'
                            ? t('Add Drive', 'افزودن درایو')
                            : activeTab === 's3'
                              ? t('Add bucket', 'افزودن باکت')
                              : t('Add device', 'افزودن دستگاه')}
                    </Button>
                </section>

                {rotatedToken && (
                    <div role="status" className="space-y-2 rounded-lg border bg-muted/40 p-3 text-sm">
                        <div className="flex flex-wrap items-center justify-between gap-2">
                            <p className="font-medium">
                                {t(
                                    `New bearer token for device #${rotatedToken.deviceId} (shown once):`,
                                    `توکن جدید دستگاه #${rotatedToken.deviceId} (فقط همین یک بار نمایش داده می‌شود):`,
                                )}
                            </p>
                            <Button
                                type="button"
                                variant="outline"
                                size="sm"
                                onClick={() => copyText(rotatedToken.token)}
                            >
                                <Copy className="size-3.5" aria-hidden="true" />
                                {copiedValue === rotatedToken.token
                                    ? t('Copied', 'کپی شد')
                                    : t('Copy token', 'کپی توکن')}
                            </Button>
                        </div>
                        <pre dir="ltr" className="overflow-x-auto rounded bg-background p-2 font-mono text-xs">
                            {rotatedToken.token}
                        </pre>
                    </div>
                )}

                <Tabs value={activeTab} onValueChange={(v) => v && setActiveTab(v)} className="space-y-4">
                    <TabsList aria-label={t('Storage network sections', 'بخش‌های شبکه ذخیره‌سازی')}>
                        <TabsTrigger value="devices" data-storage-tab="devices">
                            <Laptop className="size-3.5" aria-hidden="true" />
                            {t('Devices', 'دستگاه‌ها')}
                            <Badge variant="secondary" className="ms-1 px-1.5 text-[10px]">
                                {activeDevices.length}
                            </Badge>
                        </TabsTrigger>
                        <TabsTrigger value="telegram" data-storage-tab="telegram">
                            <Cloud className="size-3.5" aria-hidden="true" />
                            {t('Telegram Drives', 'درایوهای تلگرام')}
                            <Badge variant="secondary" className="ms-1 px-1.5 text-[10px]">
                                {telegramProviders.filter((provider) => provider.id !== 'telegram:default').length}
                            </Badge>
                        </TabsTrigger>
                        <TabsTrigger value="transfers" data-storage-tab="transfers">
                            <ArrowRightLeft className="size-3.5" aria-hidden="true" />
                            {t('Transfers', 'انتقال‌ها')}
                        </TabsTrigger>
                        <TabsTrigger value="clipboard" data-storage-tab="clipboard">
                            <Clipboard className="size-3.5" aria-hidden="true" />
                            {t('Clipboard', 'کلیپ‌بورد')}
                        </TabsTrigger>
                        <TabsTrigger value="s3" data-storage-tab="s3">
                            <Database className="size-3.5" aria-hidden="true" />
                            S3 / MinIO
                            <Badge variant="secondary" className="ms-1 px-1.5 text-[10px]">
                                {network.s3_connections.length}
                            </Badge>
                        </TabsTrigger>
                    </TabsList>

                    <Dialog
                        open={pairDialogOpen}
                        onOpenChange={(next) => {
                            if (!next) closePairDialog();
                            else setPairDialogOpen(true);
                        }}
                    >
                        <DialogContent
                            data-pair-device-dialog
                            dir={locale === 'fa' ? 'rtl' : 'ltr'}
                            lang={locale}
                            className="max-h-[90dvh] overflow-y-auto sm:max-w-xl"
                        >
                            <DialogHeader className="text-start">
                                <DialogTitle className="flex items-center gap-2">
                                    <IconBadge icon={Laptop} tone="teal" size="sm" />
                                    {issuedPairingCode
                                        ? t('Connect your device', 'اتصال دستگاه')
                                        : t('Add a new device', 'افزودن دستگاه جدید')}
                                </DialogTitle>
                                <DialogDescription>
                                    {issuedPairingCode
                                        ? t(
                                              'Step 2 of 2 — paste this link inside the RoxiFile client on your device.',
                                              'مرحله ۲ از ۲ — لینک زیر را در کلاینت RoxiFile روی دستگاه خود وارد کنید.',
                                          )
                                        : t(
                                              'Step 1 of 2 — choose your device platform to generate a one-time pairing link.',
                                              'مرحله ۱ از ۲ — نوع دستگاه را انتخاب کنید تا لینک اتصال یک‌بارمصرف ساخته شود.',
                                          )}
                                </DialogDescription>
                            </DialogHeader>

                            {!issuedPairingCode ? (
                                <form onSubmit={handleCreatePairing} className="space-y-4">
                                    <div className="space-y-1.5">
                                        <p className="text-xs font-medium text-muted-foreground">
                                            {t('Platform', 'نوع دستگاه')}
                                        </p>
                                        <ChoiceCardGroup label={t('Platform', 'نوع دستگاه')} columns={3}>
                                            {(
                                                [
                                                    ['linux', Server, 'amber' as IconTone],
                                                    ['windows', Monitor, 'sky' as IconTone],
                                                    ['macos', Laptop, 'slate' as IconTone],
                                                    ['android', Smartphone, 'emerald' as IconTone],
                                                    ['ios', Smartphone, 'indigo' as IconTone],
                                                    ['nas', HardDrive, 'violet' as IconTone],
                                                ] as const
                                            ).map(([value, PlatformIcon, tone]) => (
                                                <ChoiceCard
                                                    key={value}
                                                    selected={platform === value}
                                                    onSelect={() => setPlatform(value)}
                                                    title={platformLabel(value)}
                                                    icon={PlatformIcon}
                                                    tone={tone}
                                                />
                                            ))}
                                        </ChoiceCardGroup>
                                    </div>
                                    <div className="space-y-1.5">
                                        <Label htmlFor="mesh-device-label" className="text-xs">
                                            {t('Device name (optional)', 'نام دستگاه (اختیاری)')}
                                        </Label>
                                        <Input
                                            id="mesh-device-label"
                                            value={label}
                                            onChange={(e) => setLabel(e.target.value)}
                                            placeholder={defaultDeviceLabel(platform)}
                                            maxLength={100}
                                        />
                                    </div>
                                    <div className="flex justify-end gap-2">
                                        <Button type="button" variant="ghost" size="sm" onClick={closePairDialog}>
                                            {t('Cancel', 'انصراف')}
                                        </Button>
                                        <Button type="submit" size="sm" loading={pairingBusy}>
                                            <Plus className="size-4" aria-hidden="true" />
                                            {t('Create pairing link', 'ساخت لینک اتصال')}
                                        </Button>
                                    </div>
                                </form>
                            ) : (
                                <div className="space-y-3">
                                    {connectedDeviceName && (
                                        <div
                                            role="status"
                                            className="flex items-center gap-2 rounded-xl border border-emerald-500/35 bg-emerald-500/12 px-3.5 py-2.5 text-xs font-medium text-emerald-800 dark:text-emerald-200"
                                        >
                                            <CheckCircle2 className="size-4 shrink-0" aria-hidden="true" />
                                            <span>
                                                {t(
                                                    `Connected: ${connectedDeviceName}`,
                                                    `اتصال برقرار شد: ${connectedDeviceName}`,
                                                )}
                                            </span>
                                        </div>
                                    )}
                                    <PairingQrCard
                                        compact
                                        platform={platform}
                                        clients={clients}
                                        pairingCode={issuedPairingCode}
                                        copiedValue={copiedValue}
                                        onCopy={copyText}
                                    />
                                    <div className="flex items-center justify-between gap-2 border-t border-border/60 pt-2.5">
                                        <span className="text-xs text-muted-foreground">
                                            {connectedDeviceName
                                                ? t(
                                                      'You can close this window now.',
                                                      'اکنون می‌توانید این پنجره را ببندید.',
                                                  )
                                                : t(
                                                      'Waiting for your device to connect…',
                                                      'در انتظار اتصال دستگاه شما…',
                                                  )}
                                        </span>
                                        <Button type="button" size="sm" variant="outline" onClick={closePairDialog}>
                                            {t('Done', 'بستن')}
                                        </Button>
                                    </div>
                                </div>
                            )}
                        </DialogContent>
                    </Dialog>

                    <TabsContent value="devices" className="space-y-4">
                        <section aria-label={t('Mesh devices', 'دستگاه‌های متصل')} className="space-y-3">
                            <div className="grid gap-3.5 sm:grid-cols-2 lg:grid-cols-3">
                                {network.devices.map((device) => (
                                    <article
                                        key={device.id}
                                        data-mesh-device-card={device.id}
                                        className="flex min-w-0 flex-col gap-3 rounded-xl border border-border/75 bg-card p-4 shadow-xs"
                                    >
                                        <div className="flex items-start justify-between gap-2">
                                            <div className="flex min-w-0 items-center gap-2.5">
                                                <IconBadge
                                                    icon={
                                                        device.platform === 'android' || device.platform === 'ios'
                                                            ? Smartphone
                                                            : device.platform === 'linux' || device.platform === 'nas'
                                                              ? Server
                                                              : device.platform === 'windows'
                                                                ? Monitor
                                                                : Laptop
                                                    }
                                                    tone={device.revoked ? 'slate' : device.online ? 'emerald' : 'teal'}
                                                    size="sm"
                                                />
                                                <div className="min-w-0">
                                                    <h3 className="truncate text-sm font-semibold">{device.name}</h3>
                                                    <p className="text-xs text-muted-foreground">
                                                        {platformLabel(device.platform)} ·{' '}
                                                        {connectionLabel(device.connection_type)}
                                                    </p>
                                                </div>
                                            </div>
                                            <Badge
                                                variant={
                                                    device.revoked
                                                        ? 'destructive'
                                                        : device.online
                                                          ? 'secondary'
                                                          : 'outline'
                                                }
                                                className={
                                                    !device.revoked && device.online
                                                        ? 'shrink-0 border-emerald-500/25 bg-emerald-500/12 text-emerald-700 dark:text-emerald-300'
                                                        : 'shrink-0'
                                                }
                                            >
                                                {device.revoked
                                                    ? t('Revoked', 'لغوشده')
                                                    : device.online
                                                      ? t('Online', 'آنلاین')
                                                      : t('Offline', 'آفلاین')}
                                            </Badge>
                                        </div>

                                        {webrtcStates[device.id] && webrtcStates[device.id] !== 'idle' && (
                                            <Badge
                                                variant={
                                                    webrtcStates[device.id] === 'connected'
                                                        ? 'secondary'
                                                        : webrtcStates[device.id] === 'failed'
                                                          ? 'destructive'
                                                          : 'outline'
                                                }
                                                className="w-fit"
                                            >
                                                WebRTC: {webrtcStates[device.id]}
                                            </Badge>
                                        )}

                                        {device.roots.length === 0 ? (
                                            <p className="rounded-lg border border-dashed px-3 py-2.5 text-xs text-muted-foreground">
                                                {t('No shared folders yet.', 'هنوز پوشه اشتراکی تعریف نشده است.')}
                                            </p>
                                        ) : (
                                            <ul className="divide-y rounded-lg border border-border/60">
                                                {device.roots.map((root) => (
                                                    <li key={root.id} className="space-y-1.5 p-2.5 text-xs">
                                                        <div className="flex flex-wrap items-center justify-between gap-1.5">
                                                            <span className="truncate font-medium">{root.label}</span>
                                                            <Badge
                                                                variant={root.available ? 'secondary' : 'destructive'}
                                                            >
                                                                {root.available
                                                                    ? t('Mounted', 'متصل')
                                                                    : t('Unplugged', 'قطع')}
                                                            </Badge>
                                                        </div>
                                                        <p
                                                            dir="ltr"
                                                            className="truncate font-mono text-[11px] text-muted-foreground"
                                                        >
                                                            /{root.relative_label_path}
                                                            {root.total_bytes
                                                                ? ` · ${formatBytesText(root.free_bytes)}`
                                                                : ''}
                                                        </p>
                                                        {!device.revoked && (
                                                            <div className="flex flex-wrap items-center gap-1">
                                                                {root.allow_read && (
                                                                    <Button
                                                                        type="button"
                                                                        size="sm"
                                                                        variant="outline"
                                                                        className="h-7 px-2 text-xs"
                                                                        onClick={() =>
                                                                            setBrowseTarget({
                                                                                deviceId: device.id,
                                                                                deviceName: device.name,
                                                                                online: device.online,
                                                                                rootId: root.id,
                                                                                rootLabel: root.label,
                                                                                available: root.available,
                                                                                allowRead: root.allow_read,
                                                                                allowDelete: root.allow_delete,
                                                                            })
                                                                        }
                                                                    >
                                                                        <FolderOpen
                                                                            className="size-3"
                                                                            aria-hidden="true"
                                                                        />
                                                                        {t('Browse', 'مرور')}
                                                                    </Button>
                                                                )}
                                                                <Button
                                                                    type="button"
                                                                    size="sm"
                                                                    className="h-7 px-2 text-[11px]"
                                                                    variant={root.allow_read ? 'secondary' : 'outline'}
                                                                    onClick={() => toggleRootGrant(root, 'allow_read')}
                                                                >
                                                                    {t('Read', 'خواندن')}
                                                                </Button>
                                                                <Button
                                                                    type="button"
                                                                    size="sm"
                                                                    className="h-7 px-2 text-[11px]"
                                                                    variant={root.allow_write ? 'secondary' : 'outline'}
                                                                    onClick={() => toggleRootGrant(root, 'allow_write')}
                                                                >
                                                                    {t('Write', 'نوشتن')}
                                                                </Button>
                                                                <Button
                                                                    type="button"
                                                                    size="sm"
                                                                    className="h-7 px-2 text-[11px]"
                                                                    variant={
                                                                        root.allow_delete ? 'destructive' : 'outline'
                                                                    }
                                                                    onClick={() =>
                                                                        toggleRootGrant(root, 'allow_delete')
                                                                    }
                                                                >
                                                                    {t('Delete', 'حذف')}
                                                                </Button>
                                                                <Button
                                                                    type="button"
                                                                    size="icon"
                                                                    variant="ghost"
                                                                    className="ms-auto size-7"
                                                                    onClick={() => handleDeleteRoot(root)}
                                                                    aria-label={t(
                                                                        'Remove shared root',
                                                                        'حذف مسیر اشتراکی',
                                                                    )}
                                                                >
                                                                    <Trash2 className="size-3.5" aria-hidden="true" />
                                                                </Button>
                                                            </div>
                                                        )}
                                                    </li>
                                                ))}
                                            </ul>
                                        )}

                                        {rotateDevice === device.id && !device.revoked && (
                                            <form
                                                onSubmit={(event) => handleRotate(event, device.id)}
                                                className="space-y-2.5 rounded-lg border border-border bg-muted/20 p-3"
                                            >
                                                <p className="text-xs text-muted-foreground">
                                                    {t(
                                                        'Rotate the bearer token while keeping the pinned identity and shared folders.',
                                                        'توکن دسترسی دستگاه با حفظ هویت و پوشه‌های اشتراکی چرخش می‌یابد.',
                                                    )}
                                                </p>
                                                <div className="space-y-1">
                                                    <Label htmlFor={`rotate-password-${device.id}`} className="text-xs">
                                                        {t('Current password', 'رمز عبور فعلی')}
                                                    </Label>
                                                    <Input
                                                        id={`rotate-password-${device.id}`}
                                                        type="password"
                                                        autoComplete="current-password"
                                                        value={rotatePassword}
                                                        onChange={(event) => setRotatePassword(event.target.value)}
                                                        required
                                                    />
                                                </div>
                                                <div className="flex flex-wrap gap-2">
                                                    <Button
                                                        type="submit"
                                                        size="sm"
                                                        loading={busyKey === `rotate-${device.id}`}
                                                        disabled={!rotatePassword}
                                                    >
                                                        {t('Confirm rotation', 'تأیید چرخش')}
                                                    </Button>
                                                    <Button
                                                        type="button"
                                                        size="sm"
                                                        variant="outline"
                                                        onClick={() => {
                                                            setRotatePassword('');
                                                            setRotateDevice(null);
                                                        }}
                                                    >
                                                        {t('Cancel', 'انصراف')}
                                                    </Button>
                                                </div>
                                            </form>
                                        )}

                                        {reenrollDevice === device.id && !device.revoked && (
                                            <form
                                                onSubmit={(event) => handleReenroll(event, device.id)}
                                                className="space-y-2.5 rounded-lg border border-border bg-muted/20 p-3"
                                            >
                                                <p className="text-xs text-muted-foreground">
                                                    {t(
                                                        'Retire this device and issue a fresh pairing link. Published files stay safe.',
                                                        'دستگاه بازنشسته می‌شود و لینک اتصال جدید صادر می‌شود. فایل‌ها حفظ می‌شوند.',
                                                    )}
                                                </p>
                                                <div className="space-y-1">
                                                    <Label
                                                        htmlFor={`reenroll-password-${device.id}`}
                                                        className="text-xs"
                                                    >
                                                        {t('Current password', 'رمز عبور فعلی')}
                                                    </Label>
                                                    <Input
                                                        id={`reenroll-password-${device.id}`}
                                                        type="password"
                                                        autoComplete="current-password"
                                                        value={reenrollPassword}
                                                        onChange={(event) => setReenrollPassword(event.target.value)}
                                                        required
                                                    />
                                                </div>
                                                <div className="flex flex-wrap gap-2">
                                                    <Button
                                                        variant="destructive"
                                                        size="sm"
                                                        type="submit"
                                                        loading={busyKey === `reenroll-${device.id}`}
                                                        disabled={!reenrollPassword}
                                                    >
                                                        {t('Retire & re-enroll', 'بازنشستگی و ثبت مجدد')}
                                                    </Button>
                                                    <Button
                                                        type="button"
                                                        size="sm"
                                                        variant="outline"
                                                        onClick={() => {
                                                            setReenrollPassword('');
                                                            setReenrollDevice(null);
                                                        }}
                                                    >
                                                        {t('Cancel', 'انصراف')}
                                                    </Button>
                                                </div>
                                            </form>
                                        )}

                                        {rootFormDevice === device.id && !device.revoked && (
                                            <form
                                                onSubmit={(e) => handleCreateRoot(e, device.id)}
                                                className="space-y-2.5 rounded-lg border border-border/60 bg-muted/20 p-3"
                                            >
                                                <div className="grid gap-2.5">
                                                    <div className="space-y-1">
                                                        <Label htmlFor={`rl-${device.id}`} className="text-xs">
                                                            {t('Folder label', 'نام پوشه')}
                                                        </Label>
                                                        <Input
                                                            id={`rl-${device.id}`}
                                                            value={rootLabel}
                                                            onChange={(e) => setRootLabel(e.target.value)}
                                                            placeholder="Media Vault"
                                                            required
                                                            maxLength={100}
                                                        />
                                                    </div>
                                                    <div className="space-y-1">
                                                        <Label htmlFor={`rk-${device.id}`} className="text-xs">
                                                            {t('Kind', 'نوع حافظه')}
                                                        </Label>
                                                        <AppSelect
                                                            id={`rk-${device.id}`}
                                                            aria-label={t('Kind', 'نوع حافظه')}
                                                            value={rootKind}
                                                            onValueChange={setRootKind}
                                                            options={[
                                                                {
                                                                    value: 'directory',
                                                                    label: rootKindLabel('directory'),
                                                                },
                                                                {
                                                                    value: 'external_drive',
                                                                    label: rootKindLabel('external_drive'),
                                                                },
                                                                {
                                                                    value: 'internal_drive',
                                                                    label: rootKindLabel('internal_drive'),
                                                                },
                                                                {
                                                                    value: 'removable',
                                                                    label: rootKindLabel('removable'),
                                                                },
                                                                { value: 'nas', label: rootKindLabel('nas') },
                                                                {
                                                                    value: 'mobile_storage',
                                                                    label: rootKindLabel('mobile_storage'),
                                                                },
                                                            ]}
                                                        />
                                                    </div>
                                                    <div className="space-y-1">
                                                        <Label htmlFor={`rp-${device.id}`} className="text-xs">
                                                            {t('Confined path', 'مسیر مجاز نسبی')}
                                                        </Label>
                                                        <Input
                                                            id={`rp-${device.id}`}
                                                            dir="ltr"
                                                            value={rootPath}
                                                            onChange={(e) => setRootPath(e.target.value)}
                                                            placeholder="RoxiFile"
                                                            required
                                                            maxLength={255}
                                                        />
                                                    </div>
                                                    <div className="space-y-1">
                                                        <Label htmlFor={`rm-${device.id}`} className="text-xs">
                                                            {t('Mount ID (optional)', 'شناسه Mount (اختیاری)')}
                                                        </Label>
                                                        <Input
                                                            id={`rm-${device.id}`}
                                                            dir="ltr"
                                                            value={rootMount}
                                                            onChange={(e) => setRootMount(e.target.value)}
                                                            placeholder="uuid:..."
                                                            maxLength={255}
                                                        />
                                                    </div>
                                                </div>
                                                <div className="flex flex-wrap items-center gap-3 text-xs">
                                                    <label className="flex cursor-pointer items-center gap-1.5">
                                                        <Switch
                                                            checked={rootRead}
                                                            onCheckedChange={(v) => setRootRead(Boolean(v))}
                                                            aria-label={t('Read', 'خواندن')}
                                                        />
                                                        {t('Read', 'خواندن')}
                                                    </label>
                                                    <label className="flex cursor-pointer items-center gap-1.5">
                                                        <Switch
                                                            checked={rootWrite}
                                                            onCheckedChange={(v) => setRootWrite(Boolean(v))}
                                                            aria-label={t('Write', 'نوشتن')}
                                                        />
                                                        {t('Write', 'نوشتن')}
                                                    </label>
                                                    <label className="flex cursor-pointer items-center gap-1.5">
                                                        <Switch
                                                            checked={rootDelete}
                                                            onCheckedChange={(v) => setRootDelete(Boolean(v))}
                                                            aria-label={t('Delete', 'حذف')}
                                                        />
                                                        {t('Delete', 'حذف')}
                                                    </label>
                                                </div>
                                                <div className="flex gap-2">
                                                    <Button
                                                        type="submit"
                                                        size="sm"
                                                        loading={busyKey === `root-add-${device.id}`}
                                                    >
                                                        {t('Save folder', 'ثبت پوشه')}
                                                    </Button>
                                                    <Button
                                                        type="button"
                                                        size="sm"
                                                        variant="ghost"
                                                        onClick={() => setRootFormDevice(null)}
                                                    >
                                                        {t('Cancel', 'انصراف')}
                                                    </Button>
                                                </div>
                                            </form>
                                        )}

                                        {!device.revoked && (
                                            <div className="mt-auto flex flex-wrap items-center gap-2 border-t border-border/60 pt-2.5">
                                                <Button
                                                    type="button"
                                                    variant="outline"
                                                    size="sm"
                                                    className="flex-1 text-xs"
                                                    onClick={() =>
                                                        setRootFormDevice((prev) =>
                                                            prev === device.id ? null : device.id,
                                                        )
                                                    }
                                                >
                                                    <Plus className="size-3.5" aria-hidden="true" />
                                                    {t('Add folder', 'افزودن پوشه')}
                                                </Button>
                                                {device.online && (
                                                    <Button
                                                        type="button"
                                                        variant="outline"
                                                        size="sm"
                                                        className="text-xs"
                                                        onClick={() => handleToggleWebRtc(device.id)}
                                                    >
                                                        <Radio className="size-3.5" aria-hidden="true" />
                                                        {webrtcStates[device.id] === 'connected' ||
                                                        webrtcStates[device.id] === 'signaling'
                                                            ? t('Close P2P', 'قطع P2P')
                                                            : t('WebRTC', 'WebRTC')}
                                                    </Button>
                                                )}
                                                <DropdownMenu>
                                                    <DropdownMenuTrigger
                                                        render={
                                                            <Button
                                                                type="button"
                                                                variant="ghost"
                                                                size="icon"
                                                                className="size-8 shrink-0"
                                                                aria-label={t('Security actions', 'تنظیمات امنیتی')}
                                                            />
                                                        }
                                                    >
                                                        <MoreHorizontal className="size-4" aria-hidden="true" />
                                                    </DropdownMenuTrigger>
                                                    <DropdownMenuContent align="end">
                                                        <DropdownMenuItem
                                                            onSelect={() => {
                                                                setRotatePassword('');
                                                                setReenrollPassword('');
                                                                setReenrollDevice(null);
                                                                setRotateDevice(device.id);
                                                            }}
                                                        >
                                                            <KeyRound className="size-3.5" aria-hidden="true" />
                                                            {t('Rotate token', 'چرخش توکن')}
                                                        </DropdownMenuItem>
                                                        <DropdownMenuItem
                                                            onSelect={() => {
                                                                setRotatePassword('');
                                                                setRotateDevice(null);
                                                                setReenrollPassword('');
                                                                setReenrollDevice(device.id);
                                                            }}
                                                        >
                                                            <RefreshCw className="size-3.5" aria-hidden="true" />
                                                            {t('Replace identity', 'جایگزینی هویت')}
                                                        </DropdownMenuItem>
                                                        <DropdownMenuSeparator />
                                                        <DropdownMenuItem
                                                            variant="destructive"
                                                            disabled={busyKey === `revoke-${device.id}`}
                                                            onSelect={() => void handleRevoke(device.id)}
                                                        >
                                                            <ShieldAlert className="size-3.5" aria-hidden="true" />
                                                            {t('Revoke device', 'لغو فوری')}
                                                        </DropdownMenuItem>
                                                    </DropdownMenuContent>
                                                </DropdownMenu>
                                            </div>
                                        )}
                                    </article>
                                ))}

                                <button
                                    type="button"
                                    data-add-device-slot
                                    onClick={openAddDeviceDialog}
                                    className="flex min-h-44 flex-col items-center justify-center gap-2 rounded-xl border-2 border-dashed border-border/85 bg-muted/15 p-6 text-center transition-colors hover:border-primary/50 hover:bg-primary/5 focus-visible:outline-2 focus-visible:outline-ring"
                                >
                                    <span className="flex size-10 items-center justify-center rounded-full border border-primary/30 bg-primary/10 text-primary">
                                        <Plus className="size-5" aria-hidden="true" />
                                    </span>
                                    <span className="text-sm font-semibold text-foreground">
                                        {t('Add new device', 'افزودن دستگاه جدید')}
                                    </span>
                                    <span className="max-w-56 text-xs text-muted-foreground">
                                        {t(
                                            'Linux, Windows, macOS or Android — with one pairing link.',
                                            'لینوکس، ویندوز، مک یا اندروید — با یک لینک اتصال',
                                        )}
                                    </span>
                                </button>
                            </div>
                        </section>

                        {browseTarget && (
                            <RemoteRootBrowser
                                target={browseTarget}
                                existingSession={webrtcSessions.current[browseTarget.deviceId] ?? null}
                                onSessionReady={(devId, session, state) => {
                                    webrtcSessions.current[devId] = session;
                                    setWebrtcStates((prev) => ({ ...prev, [devId]: state }));
                                }}
                                onClose={() => setBrowseTarget(null)}
                            />
                        )}
                    </TabsContent>

                    <TabsContent value="telegram" className="space-y-4">
                        <TelegramDrivesTab
                            telegramProviders={telegramProviders}
                            addDialogOpen={telegramDialogOpen}
                            onAddDialogOpenChange={setTelegramDialogOpen}
                            onNetworkChanged={() => router.reload({ only: ['network'] })}
                        />
                    </TabsContent>

                    <TabsContent value="transfers" className="space-y-5">
                        <section
                            aria-label={t('Direct P2P & LAN transfers', 'انتقال مستقیم P2P و شبکه محلی')}
                            className="space-y-4 rounded-2xl border border-border/75 bg-card p-5 shadow-xs"
                        >
                            <div className="flex items-start gap-2.5">
                                <IconBadge icon={ArrowRightLeft} tone="emerald" size="sm" />
                                <div className="space-y-1">
                                    <h2 className="text-sm font-semibold">
                                        {t(
                                            'Direct P2P / LAN transfer (0 server bandwidth)',
                                            'انتقال مستقیم بین دستگاه‌ها (بدون مصرف پهنای باند سرور)',
                                        )}
                                    </h2>
                                    <p className="text-xs text-muted-foreground">
                                        {t(
                                            'The server issues a signed one-time transfer ticket and signaling hint only; encrypted file bytes flow directly over LAN or Iroh QUIC P2P.',
                                            'سرور فقط بلیت امضاشده و اطلاعات هماهنگی را ارسال می‌کند؛ بایت‌های رمزنگاری‌شده فایل مستقیماً در شبکه محلی یا P2P بین دستگاه‌ها منتقل می‌شوند.',
                                        )}
                                    </p>
                                </div>
                            </div>

                            {readableRoots.length > 0 && writableRoots.length > 0 ? (
                                <form onSubmit={handleCreateTransfer} className="grid gap-3 md:grid-cols-2">
                                    <div className="space-y-2 rounded-xl border border-border/70 bg-muted/15 p-3.5">
                                        <Label htmlFor="mesh-xfer-src-root" className="text-xs font-medium">
                                            {t('Source device & root', 'مبدا (دستگاه و مسیر خواندنی)')}
                                        </Label>
                                        <AppSelect
                                            id="mesh-xfer-src-root"
                                            aria-label={t('Source device & root', 'مبدا (دستگاه و مسیر خواندنی)')}
                                            value={effectiveSrc}
                                            onValueChange={setSrcSelection}
                                            options={readableRoots.map(({ device, root }) => ({
                                                value: `${device.id}:${root.id}`,
                                                label: `${device.name} · ${root.label} (/${root.relative_label_path})`,
                                            }))}
                                        />
                                        <Input
                                            aria-label={t('Source relative file path', 'مسیر فایل در مبدا')}
                                            dir="ltr"
                                            value={srcPath}
                                            onChange={(e) => setSrcPath(e.target.value)}
                                            placeholder="photos/vacation.jpg"
                                            required
                                            maxLength={512}
                                        />
                                    </div>

                                    <div className="space-y-2 rounded-xl border border-border/70 bg-muted/15 p-3.5">
                                        <Label htmlFor="mesh-xfer-dst-root" className="text-xs font-medium">
                                            {t('Destination device & root', 'مقصد (دستگاه و مسیر نوشتنی)')}
                                        </Label>
                                        <AppSelect
                                            id="mesh-xfer-dst-root"
                                            aria-label={t('Destination device & root', 'مقصد (دستگاه و مسیر نوشتنی)')}
                                            value={effectiveDst}
                                            onValueChange={setDstSelection}
                                            options={writableRoots.map(({ device, root }) => ({
                                                value: `${device.id}:${root.id}`,
                                                label: `${device.name} · ${root.label} (/${root.relative_label_path})`,
                                            }))}
                                        />
                                        <Input
                                            aria-label={t('Destination relative file path', 'مسیر مقصد')}
                                            dir="ltr"
                                            value={dstPath}
                                            onChange={(e) => setDstPath(e.target.value)}
                                            placeholder="backup/vacation.jpg"
                                            required
                                            maxLength={512}
                                        />
                                    </div>

                                    <div className="space-y-3 md:col-span-2">
                                        <div className="space-y-1.5">
                                            <p className="text-xs font-medium text-muted-foreground">
                                                {t('Preferred transport', 'مسیر انتقال ترجیحی')}
                                            </p>
                                            <ChoiceCardGroup
                                                label={t('Preferred transport', 'مسیر انتقال ترجیحی')}
                                                columns={3}
                                            >
                                                <ChoiceCard
                                                    selected={transportMode === 'auto'}
                                                    onSelect={() => setTransportMode('auto')}
                                                    icon={Zap}
                                                    tone="emerald"
                                                    badge={t('Auto', 'خودکار')}
                                                    title={transportModeLabel('auto')}
                                                    description={t(
                                                        'Picks LAN first, then direct P2P.',
                                                        'انتخاب خودکار سریع‌ترین مسیر',
                                                    )}
                                                />
                                                <ChoiceCard
                                                    selected={transportMode === 'lan_direct'}
                                                    onSelect={() => setTransportMode('lan_direct')}
                                                    icon={Wifi}
                                                    tone="sky"
                                                    title={transportModeLabel('lan_direct')}
                                                    description={t(
                                                        'Local network high-speed tunnel.',
                                                        'انتقال مستقیم روی شبکه محلی',
                                                    )}
                                                />
                                                <ChoiceCard
                                                    selected={transportMode === 'iroh_p2p'}
                                                    onSelect={() => setTransportMode('iroh_p2p')}
                                                    icon={Radio}
                                                    tone="violet"
                                                    title={transportModeLabel('iroh_p2p')}
                                                    description={t(
                                                        'End-to-end QUIC over WAN/NAT.',
                                                        'انتقال رمزنگاری‌شده همتا‌به‌همتا',
                                                    )}
                                                />
                                            </ChoiceCardGroup>
                                        </div>
                                        <div className="flex flex-wrap items-end justify-between gap-3">
                                            <div className="space-y-1.5">
                                                <p className="text-xs font-medium text-muted-foreground">
                                                    {t('Priority', 'اولویت')}
                                                </p>
                                                <SegmentedControl
                                                    aria-label={t('Priority', 'اولویت')}
                                                    value={transferPriority}
                                                    onValueChange={(v) => v && setTransferPriority(v)}
                                                >
                                                    <SegmentedControlItem value="low">
                                                        {t('Low', 'کم')}
                                                    </SegmentedControlItem>
                                                    <SegmentedControlItem value="normal">
                                                        {t('Normal', 'عادی')}
                                                    </SegmentedControlItem>
                                                    <SegmentedControlItem value="high">
                                                        {t('High', 'زیاد')}
                                                    </SegmentedControlItem>
                                                </SegmentedControl>
                                            </div>
                                            <Button type="submit" disabled={busyKey === 'transfer-create'}>
                                                <ArrowRightLeft className="size-4" aria-hidden="true" />
                                                {t('Start direct transfer', 'شروع انتقال مستقیم')}
                                            </Button>
                                        </div>
                                    </div>
                                </form>
                            ) : (
                                <p className="text-xs text-muted-foreground">
                                    {t(
                                        'Pair devices with at least one readable source root and one writable destination root to trigger direct transfers.',
                                        'برای شروع انتقال مستقیم، حداقل یک مسیر خواندنی در مبدا و یک مسیر نوشتنی در مقصد لازم است.',
                                    )}
                                </p>
                            )}

                            {network.transfers.length > 0 && (
                                <ul className="space-y-2.5">
                                    {network.transfers.map((xfer) => {
                                        const isActive = xfer.status === 'pending' || xfer.status === 'in_progress';
                                        const isPublishing = isActive && xfer.publication_authorized;
                                        const needsReceipt = xfer.status === 'failed' && xfer.publication_authorized;
                                        const pct = xfer.size_bytes
                                            ? transferProgressPercent(
                                                  xfer.transferred_bytes || '0',
                                                  xfer.size_bytes,
                                                  xfer.status === 'completed',
                                              )
                                            : xfer.status === 'completed'
                                              ? 100
                                              : 0;
                                        return (
                                            <li
                                                key={xfer.id}
                                                className={
                                                    'flex flex-wrap items-start justify-between gap-3 rounded-xl border p-3.5 text-xs shadow-2xs ' +
                                                    (xfer.status === 'completed'
                                                        ? 'border-emerald-500/30 bg-card dark:border-emerald-400/35'
                                                        : xfer.status === 'failed'
                                                          ? 'border-destructive/40 bg-card dark:border-red-400/45'
                                                          : isActive
                                                            ? 'border-sky-500/30 bg-card dark:border-sky-400/35'
                                                            : 'border-border/75 bg-card')
                                                }
                                            >
                                                <div className="min-w-0 flex-1 space-y-2">
                                                    <div className="flex flex-wrap items-center gap-1.5">
                                                        <span className="inline-flex items-center gap-1 rounded-full border border-border/70 bg-background px-2 py-0.5 font-medium">
                                                            <ArrowRightLeft
                                                                className="size-3 text-emerald-600 dark:text-emerald-400"
                                                                aria-hidden="true"
                                                            />
                                                            {xfer.source_device_name} → {xfer.dest_device_name}
                                                        </span>
                                                        <Badge
                                                            variant={
                                                                xfer.status === 'completed'
                                                                    ? 'secondary'
                                                                    : xfer.status === 'failed'
                                                                      ? 'destructive'
                                                                      : 'outline'
                                                            }
                                                            className={
                                                                xfer.status === 'completed'
                                                                    ? 'bg-emerald-500/12 text-emerald-700 dark:text-emerald-300'
                                                                    : isActive
                                                                      ? 'border-sky-500/30 bg-sky-500/10 text-sky-700 dark:text-sky-300'
                                                                      : ''
                                                            }
                                                        >
                                                            {isPublishing
                                                                ? t('Publishing', 'در حال ثبت فایل')
                                                                : needsReceipt
                                                                  ? t(
                                                                        'Awaiting publication receipt',
                                                                        'در انتظار تأیید انتشار',
                                                                    )
                                                                  : transferStatusLabel(xfer.status)}
                                                        </Badge>
                                                        <Badge variant="outline">
                                                            {xfer.lan_scoped
                                                                ? t('Scoped LAN', 'شبکه محلی محافظت‌شده')
                                                                : transportModeLabel(xfer.transport_mode)}
                                                        </Badge>
                                                        <span className="text-muted-foreground">
                                                            {xfer.priority === 'high'
                                                                ? t('High priority', 'اولویت زیاد')
                                                                : xfer.priority === 'low'
                                                                  ? t('Low priority', 'اولویت کم')
                                                                  : t('Normal priority', 'اولویت عادی')}
                                                        </span>
                                                    </div>
                                                    <div className="space-y-1">
                                                        <div className="flex flex-wrap items-center justify-between gap-2 font-mono text-[11px] text-muted-foreground">
                                                            <p dir="ltr" className="break-all">
                                                                {xfer.source_path} → {xfer.dest_path}
                                                                {xfer.verified_sha256
                                                                    ? ` · sha256:${xfer.verified_sha256.slice(0, 12)}`
                                                                    : ''}
                                                            </p>
                                                            <span dir="ltr" className="shrink-0 tabular-nums">
                                                                {formatBytesText(xfer.transferred_bytes)}
                                                                {xfer.size_bytes
                                                                    ? ` / ${formatBytesText(xfer.size_bytes)} · ${pct}%`
                                                                    : ''}
                                                            </span>
                                                        </div>
                                                        {(xfer.size_bytes || xfer.status === 'completed') && (
                                                            <div
                                                                aria-hidden="true"
                                                                className="h-1.5 w-full overflow-hidden rounded-full bg-muted"
                                                            >
                                                                <div
                                                                    className={
                                                                        'h-full rounded-full transition-[width] duration-300 ' +
                                                                        (xfer.status === 'completed'
                                                                            ? 'bg-emerald-500'
                                                                            : xfer.status === 'failed'
                                                                              ? 'bg-destructive'
                                                                              : 'bg-gradient-to-r from-emerald-500 to-sky-500')
                                                                    }
                                                                    style={{ width: `${pct}%` }}
                                                                />
                                                            </div>
                                                        )}
                                                    </div>
                                                    {xfer.error_message && (
                                                        <p className="text-danger-text">{xfer.error_message}</p>
                                                    )}
                                                </div>
                                                {isActive && !isPublishing && (
                                                    <Button
                                                        type="button"
                                                        variant="ghost"
                                                        size="sm"
                                                        disabled={busyKey === `transfer-cancel-${xfer.id}`}
                                                        onClick={() => handleCancelTransfer(xfer.id)}
                                                    >
                                                        <XCircle className="size-3.5" aria-hidden="true" />
                                                        {t('Cancel', 'لغو')}
                                                    </Button>
                                                )}
                                            </li>
                                        );
                                    })}
                                </ul>
                            )}
                        </section>

                        <CrossProviderTransferPanel
                            s3Count={network.s3_connections.length}
                            deviceCount={network.devices.length}
                        />
                    </TabsContent>

                    <TabsContent value="clipboard" className="space-y-5">
                        <section
                            aria-label={t('Cross-device clipboard', 'کلیپ‌بورد اشتراکی بین دستگاه‌ها')}
                            className="space-y-3 rounded-lg border border-border/75 bg-card p-4"
                        >
                            <div className="space-y-1">
                                <div className="flex flex-wrap items-center gap-2">
                                    <Clipboard className="size-4 text-muted-foreground" aria-hidden="true" />
                                    <h2 className="text-sm font-semibold">
                                        {t(
                                            'Send from Clipboard (opt-in, auto-expiring)',
                                            'کلیپ‌بورد اشتراکی (ارسال دستی و موقت)',
                                        )}
                                    </h2>
                                </div>
                                <p className="text-xs text-muted-foreground">
                                    {t(
                                        'Explicitly share snippets or URLs across your paired devices with short TTLs. No background clipboard scraping.',
                                        'متن یا لینک‌ها را به‌صورت کاملاً اختیاری و با زمان انقضای کوتاه بین دستگاه‌های خود ارسال کنید (بدون خواندن خودکار کلیپ‌بورد در پس‌زمینه).',
                                    )}
                                </p>
                            </div>

                            <form onSubmit={handleCreateClipboard} className="space-y-3">
                                <textarea
                                    aria-label={t('Clipboard snippet or URL', 'متن یا لینک برای ارسال')}
                                    value={clipboardBody}
                                    onChange={(e) => setClipboardBody(e.target.value)}
                                    placeholder={t(
                                        'Paste text or URL to send to another device…',
                                        'متن یا لینک را برای ارسال به دستگاه دیگر اینجا قرار دهید…',
                                    )}
                                    rows={2}
                                    maxLength={65536}
                                    required
                                    className="w-full rounded-md border border-input bg-background px-3 py-2 text-sm shadow-xs"
                                />
                                <div className="flex flex-wrap items-end justify-between gap-2">
                                    <div className="flex flex-wrap gap-2">
                                        <div className="w-48">
                                            <AppSelect
                                                aria-label={t('Target device', 'دستگاه مقصد')}
                                                value={clipboardTarget}
                                                onValueChange={setClipboardTarget}
                                                options={[
                                                    { value: '', label: t('All paired devices', 'همه دستگاه‌های متصل') },
                                                    ...activeDevices.map((d) => ({
                                                        value: d.id,
                                                        label: `${d.name} (${platformLabel(d.platform)})`,
                                                    })),
                                                ]}
                                            />
                                        </div>
                                        <div className="w-40">
                                            <AppSelect
                                                aria-label={t('Expiration', 'زمان انقضا')}
                                                value={clipboardTtl}
                                                onValueChange={setClipboardTtl}
                                                options={[
                                                    { value: '900', label: t('Expires in 15m', 'انقضا: ۱۵ دقیقه') },
                                                    { value: '3600', label: t('Expires in 1h', 'انقضا: ۱ ساعت') },
                                                    { value: '86400', label: t('Expires in 24h', 'انقضا: ۲۴ ساعت') },
                                                ]}
                                            />
                                        </div>
                                    </div>
                                    <Button type="submit" size="sm" loading={busyKey === 'clipboard-send'}>
                                        <Clipboard className="size-3.5" aria-hidden="true" />
                                        {t('Send snippet', 'ارسال به کلیپ‌بورد شبکه')}
                                    </Button>
                                </div>
                            </form>

                            {network.clipboard_items.length > 0 && (
                                <ul className="divide-y rounded-md border border-border/60">
                                    {network.clipboard_items.map((item) => (
                                        <li
                                            key={item.id}
                                            className="flex flex-wrap items-start justify-between gap-2 p-2.5 text-xs"
                                        >
                                            <div className="min-w-0 flex-1 space-y-1">
                                                <div className="flex flex-wrap items-center gap-1.5">
                                                    <Badge variant="outline">{item.content_kind}</Badge>
                                                    <span className="text-muted-foreground">
                                                        {item.source_device_name ?? t('Web browser', 'مرورگر وب')}
                                                    </span>
                                                </div>
                                                <p dir="auto" className="break-words font-mono text-xs">
                                                    {item.body}
                                                </p>
                                            </div>
                                            <div className="flex items-center gap-1">
                                                <Button
                                                    type="button"
                                                    size="sm"
                                                    variant="ghost"
                                                    onClick={() => copyText(item.body)}
                                                    aria-label={t('Copy snippet', 'کپی متن')}
                                                >
                                                    <Copy className="size-3.5" aria-hidden="true" />
                                                </Button>
                                                <Button
                                                    type="button"
                                                    size="sm"
                                                    variant="ghost"
                                                    disabled={busyKey === `clipboard-del-${item.id}`}
                                                    onClick={() => handleDeleteClipboard(item.id)}
                                                    aria-label={t('Delete snippet', 'حذف متن')}
                                                >
                                                    <Trash2 className="size-3.5" aria-hidden="true" />
                                                </Button>
                                            </div>
                                        </li>
                                    ))}
                                </ul>
                            )}
                        </section>
                    </TabsContent>

                    <TabsContent value="s3" className="space-y-5">
                        <section
                            aria-label={t('S3-compatible object storage', 'ذخیره‌سازی S3-Compatible')}
                            className="space-y-3 rounded-lg border border-border/75 bg-card p-4"
                        >
                            <div className="flex flex-wrap items-center justify-between gap-2">
                                <div className="space-y-1">
                                    <h2 className="text-sm font-semibold">
                                        {t(
                                            'S3-Compatible Object Storage (MinIO / R2 / AWS)',
                                            'فضای ذخیره‌سازی S3-Compatible (MinIO / R2 / آروان)',
                                        )}
                                    </h2>
                                    <p className="text-xs text-muted-foreground">
                                        {t(
                                            'Connect S3-compatible buckets with AWS SigV4 authentication alongside your Storage Mesh.',
                                            'باکت‌های سازگار با S3 و امضای AWS SigV4 را کنار شبکه Storage Mesh متصل و بررسی کنید.',
                                        )}
                                    </p>
                                </div>
                                <Dialog open={s3DialogOpen} onOpenChange={setS3DialogOpen}>
                                    <DialogTrigger render={<Button type="button" size="sm" />}>
                                        <Plus className="size-3.5" aria-hidden="true" />
                                        {t('Add S3 bucket', 'افزودن باکت S3')}
                                    </DialogTrigger>
                                    <DialogContent className="max-w-lg">
                                        <DialogHeader>
                                            <DialogTitle>
                                                {t('Connect S3-compatible bucket', 'اتصال باکت S3')}
                                            </DialogTitle>
                                            <DialogDescription>
                                                {t(
                                                    'Credentials are stored encrypted and never returned in plaintext.',
                                                    'اطلاعات دسترسی به صورت رمزنگاری‌شده ذخیره می‌شوند.',
                                                )}
                                            </DialogDescription>
                                        </DialogHeader>
                                        <form onSubmit={handleCreateS3} className="grid gap-3 sm:grid-cols-2">
                                            <Input
                                                aria-label={t('S3 connection label', 'نام اتصال S3')}
                                                value={s3Label}
                                                onChange={(e) => setS3Label(e.target.value)}
                                                placeholder={t('Archive Bucket', 'مثلاً بکاپ MinIO')}
                                                required
                                            />
                                            <Input
                                                aria-label={t('S3 endpoint URL', 'آدرس Endpoint')}
                                                dir="ltr"
                                                value={s3Endpoint}
                                                onChange={(e) => setS3Endpoint(e.target.value)}
                                                placeholder="https://s3.example.com"
                                                required
                                            />
                                            <Input
                                                aria-label={t('Bucket name', 'نام Bucket')}
                                                dir="ltr"
                                                value={s3Bucket}
                                                onChange={(e) => setS3Bucket(e.target.value)}
                                                placeholder="roxifile-archive"
                                                required
                                            />
                                            <Input
                                                aria-label={t('Region', 'منطقه (Region)')}
                                                dir="ltr"
                                                value={s3Region}
                                                onChange={(e) => setS3Region(e.target.value)}
                                                placeholder="us-east-1"
                                                required
                                            />
                                            <Input
                                                aria-label={t('Key prefix (optional)', 'پیشوند مسیر (اختیاری)')}
                                                dir="ltr"
                                                value={s3Prefix}
                                                onChange={(e) => setS3Prefix(e.target.value)}
                                                placeholder="vault/prefix"
                                            />
                                            <Input
                                                aria-label={t('Access Key ID', 'Access Key ID')}
                                                dir="ltr"
                                                value={s3AccessKey}
                                                onChange={(e) => setS3AccessKey(e.target.value)}
                                                placeholder="AKIA..."
                                                required
                                            />
                                            <Input
                                                aria-label={t('Secret Access Key', 'Secret Access Key')}
                                                type="password"
                                                dir="ltr"
                                                className="sm:col-span-2"
                                                value={s3SecretKey}
                                                onChange={(e) => setS3SecretKey(e.target.value)}
                                                placeholder="Secret key"
                                                required
                                            />
                                            <div className="flex justify-end gap-2 sm:col-span-2">
                                                <Button
                                                    type="button"
                                                    variant="ghost"
                                                    size="sm"
                                                    onClick={() => setS3DialogOpen(false)}
                                                >
                                                    {t('Cancel', 'انصراف')}
                                                </Button>
                                                <Button type="submit" size="sm" disabled={busyKey === 's3-create'}>
                                                    <Plus className="size-3.5" aria-hidden="true" />
                                                    {t('Add S3 bucket', 'افزودن باکت S3')}
                                                </Button>
                                            </div>
                                        </form>
                                    </DialogContent>
                                </Dialog>
                            </div>

                            {network.s3_connections.length > 0 && (
                                <ul className="divide-y rounded-md border border-border/60">
                                    {network.s3_connections.map((conn) => (
                                        <li
                                            key={conn.id}
                                            className="flex flex-wrap items-center justify-between gap-2 p-2.5 text-xs"
                                        >
                                            <div className="min-w-0 space-y-0.5">
                                                <div className="flex flex-wrap items-center gap-1.5">
                                                    <span className="font-medium">{conn.label}</span>
                                                    <Badge
                                                        variant={
                                                            conn.last_probe_ok === true
                                                                ? 'secondary'
                                                                : conn.last_probe_ok === false
                                                                  ? 'destructive'
                                                                  : 'outline'
                                                        }
                                                    >
                                                        {conn.last_probe_ok === true
                                                            ? t('Reachable', 'متصل')
                                                            : conn.last_probe_ok === false
                                                              ? t('Probe failed', 'خطای اتصال')
                                                              : t('Not probed', 'بررسی‌نشده')}
                                                    </Badge>
                                                </div>
                                                <p dir="ltr" className="break-all font-mono text-muted-foreground">
                                                    {conn.endpoint_url}/{conn.bucket} ({conn.region}) ·{' '}
                                                    {conn.access_key_id_masked}
                                                </p>
                                            </div>
                                            <div className="flex items-center gap-1.5">
                                                <Button
                                                    type="button"
                                                    size="sm"
                                                    variant="outline"
                                                    disabled={busyKey === `s3-probe-${conn.id}`}
                                                    onClick={() => handleProbeS3(conn.id)}
                                                >
                                                    {t('Probe', 'تست اتصال')}
                                                </Button>
                                                <Button
                                                    type="button"
                                                    size="sm"
                                                    variant="ghost"
                                                    disabled={busyKey === `s3-del-${conn.id}`}
                                                    onClick={() => handleDeleteS3(conn.id)}
                                                    aria-label={t('Delete S3 connection', 'حذف باکت S3')}
                                                >
                                                    <Trash2 className="size-3.5" aria-hidden="true" />
                                                </Button>
                                            </div>
                                        </li>
                                    ))}
                                </ul>
                            )}
                        </section>
                    </TabsContent>
                </Tabs>
            </div>
        </main>
    );
}
