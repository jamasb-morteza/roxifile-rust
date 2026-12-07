import { Head, router } from '@inertiajs/react';
import { Copy, HardDrive, KeyRound, Laptop, Plus, RefreshCw, ShieldAlert, Trash2 } from 'lucide-react';
import { useState } from 'react';
import { useAccountText } from '@/components/account/AccountFields';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { errorLabel, mutate } from '@/lib/catalog-ui';
import { storageSize } from '@/lib/storage-usage';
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

export type StorageNetworkOverview = {
    providers: StorageProviderDescriptor[];
    devices: MeshDeviceSummary[];
    active_pairings: MeshPairingTokenSummary[];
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

export default function StorageNetworkIndex({ network }: { network: StorageNetworkOverview }) {
    const t = useAccountText();
    const locale = useLocale();

    const [label, setLabel] = useState('');
    const [platform, setPlatform] = useState('linux');
    const [pairingBusy, setPairingBusy] = useState(false);
    const [issuedPairingCode, setIssuedPairingCode] = useState<string | null>(null);
    const [rotatedToken, setRotatedToken] = useState<{ deviceId: string; token: string } | null>(null);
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

    function platformLabel(kind: string): string {
        const labels: Record<string, [string, string]> = {
            telegram: ['Telegram Cloud', 'فضای ابری تلگرام'],
            linux: ['Linux', 'لینوکس'],
            windows: ['Windows', 'ویندوز'],
            macos: ['macOS', 'مک‌اواس'],
            android: ['Android', 'اندروید'],
            ios: ['iOS', 'آیفون / آیپد'],
            nas: ['NAS / Server', 'سرور / NAS'],
        };
        return labels[kind] ? t(...labels[kind]) : kind;
    }

    function connectionLabel(kind: string): string {
        const labels: Record<string, [string, string]> = {
            mtproto: ['MTProto', 'MTProto'],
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
        try {
            const res = await mutate<{ pairing_code: string }>('/storage-network/pairings', 'POST', {
                label,
                platform,
            });
            setIssuedPairingCode(res.pairing_code);
            setLabel('');
            router.reload({ only: ['network'] });
        } catch (error) {
            setActionError(errorLabel(error, locale));
        } finally {
            setPairingBusy(false);
        }
    }

    async function handleRotate(deviceId: string) {
        setActionError(null);
        setBusyKey(`rotate-${deviceId}`);
        try {
            const res = await mutate<{ device_id: string; auth_token: string }>(
                `/storage-network/devices/${deviceId}/rotate`,
                'POST',
                {},
            );
            setRotatedToken({ deviceId: res.device_id, token: res.auth_token });
            router.reload({ only: ['network'] });
        } catch (error) {
            setActionError(errorLabel(error, locale));
        } finally {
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

    return (
        <main lang={locale} dir={locale === 'fa' ? 'rtl' : 'ltr'} className="min-h-full">
            <Head title={t('Storage network', 'شبکه ذخیره‌سازی')} />
            <div className="workspace-frame workspace-page">
                <header className="workspace-heading">
                    <div className="min-w-0 space-y-1">
                        <h1 className="page-title">{t('Storage network (Mesh)', 'شبکه ذخیره‌سازی (Storage Mesh)')}</h1>
                        <p className="text-sm text-muted-foreground">
                            {t(
                                'Unified storage across Telegram and your paired Linux, Windows, macOS, NAS, and mobile devices over Iroh QUIC P2P.',
                                'ذخیره‌سازی یکپارچه بین تلگرام و دستگاه‌های متصل (لینوکس، ویندوز، مک، NAS و موبایل) با ارتباط مستقیم رمزنگاری‌شده Iroh QUIC.',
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

                {issuedPairingCode && (
                    <div role="status" className="space-y-2 rounded-lg border bg-muted/40 p-3 text-sm">
                        <div className="flex flex-wrap items-center justify-between gap-2">
                            <p className="font-medium">
                                {t(
                                    'One-time device pairing code (expires in 10 minutes):',
                                    'کد جفت‌سازی یک‌بارمصرف دستگاه (اعتبار ۱۰ دقیقه):',
                                )}
                            </p>
                            <Button
                                type="button"
                                variant="outline"
                                size="sm"
                                onClick={() => copyText(issuedPairingCode)}
                            >
                                <Copy className="size-3.5" aria-hidden="true" />
                                {copiedValue === issuedPairingCode ? t('Copied', 'کپی شد') : t('Copy code', 'کپی کد')}
                            </Button>
                        </div>
                        <pre dir="ltr" className="overflow-x-auto rounded bg-background p-2 font-mono text-xs">
                            {issuedPairingCode}
                        </pre>
                        <p dir="ltr" className="text-xs text-muted-foreground">
                            POST /api/v1/mesh/pair ·{' '}
                            {`{"pairing_code":"${issuedPairingCode}","device_name":"My Device","iroh_node_id":"..."}`}
                        </p>
                    </div>
                )}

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

                <section
                    aria-label={t('Unified storage providers', 'ارائه‌دهندگان یکپارچه ذخیره‌سازی')}
                    className="space-y-2"
                >
                    <h2 className="text-sm font-semibold">{t('Storage providers', 'ارائه‌دهندگان ذخیره‌سازی فعال')}</h2>
                    <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
                        {network.providers.map((provider) => (
                            <article
                                key={provider.id}
                                className="space-y-2 rounded-lg border border-border/75 bg-card p-3"
                            >
                                <div className="flex flex-wrap items-center justify-between gap-2">
                                    <div className="flex min-w-0 items-center gap-2">
                                        <HardDrive
                                            className="size-4 shrink-0 text-muted-foreground"
                                            aria-hidden="true"
                                        />
                                        <h3 className="truncate text-sm font-medium">{provider.name}</h3>
                                    </div>
                                    <Badge variant={provider.online ? 'secondary' : 'outline'}>
                                        {provider.online ? t('Online', 'آنلاین') : t('Offline', 'آفلاین')}
                                    </Badge>
                                </div>
                                <div className="flex flex-wrap gap-1.5 text-xs">
                                    <Badge variant="outline">{platformLabel(provider.platform)}</Badge>
                                    <Badge variant="outline">{connectionLabel(provider.connection_type)}</Badge>
                                    {provider.supports_direct_p2p && (
                                        <Badge variant="secondary">{t('Direct P2P', 'P2P مستقیم')}</Badge>
                                    )}
                                </div>
                                <dl className="grid grid-cols-2 gap-2 border-t border-border/60 pt-2 text-xs">
                                    <div>
                                        <dt className="text-muted-foreground">{t('Free', 'فضای آزاد')}</dt>
                                        <dd dir="ltr" className="font-medium tabular-nums">
                                            {formatBytesText(provider.free_bytes)}
                                        </dd>
                                    </div>
                                    <div>
                                        <dt className="text-muted-foreground">{t('Capacity', 'ظرفیت کل')}</dt>
                                        <dd dir="ltr" className="font-medium tabular-nums">
                                            {formatBytesText(provider.total_bytes)}
                                        </dd>
                                    </div>
                                </dl>
                            </article>
                        ))}
                    </div>
                </section>

                <section
                    aria-label={t('Pair new device', 'جفت‌سازی دستگاه جدید')}
                    className="space-y-3 rounded-lg border border-border/75 bg-card p-4"
                >
                    <h2 className="text-sm font-semibold">{t('Pair a new device', 'جفت‌سازی دستگاه جدید')}</h2>
                    <form
                        onSubmit={handleCreatePairing}
                        className="grid gap-3 sm:grid-cols-[minmax(0,1fr)_12rem_auto] sm:items-end"
                    >
                        <div className="space-y-1.5">
                            <Label htmlFor="mesh-device-label" className="text-xs">
                                {t('Device label', 'نام دستگاه')}
                            </Label>
                            <Input
                                id="mesh-device-label"
                                value={label}
                                onChange={(e) => setLabel(e.target.value)}
                                placeholder={t('Home Linux NAS', 'مثلاً لپتاپ یا سرور خانگی')}
                                required
                                maxLength={100}
                            />
                        </div>
                        <div className="space-y-1.5">
                            <Label htmlFor="mesh-device-platform" className="text-xs">
                                {t('Platform', 'پلتفرم')}
                            </Label>
                            <select
                                id="mesh-device-platform"
                                value={platform}
                                onChange={(e) => setPlatform(e.target.value)}
                                className="flex h-9 w-full rounded-md border border-input bg-background px-3 py-1 text-sm shadow-xs"
                            >
                                <option value="linux">{platformLabel('linux')}</option>
                                <option value="windows">{platformLabel('windows')}</option>
                                <option value="macos">{platformLabel('macos')}</option>
                                <option value="android">{platformLabel('android')}</option>
                                <option value="ios">{platformLabel('ios')}</option>
                                <option value="nas">{platformLabel('nas')}</option>
                            </select>
                        </div>
                        <Button type="submit" disabled={pairingBusy}>
                            <Plus className="size-4" aria-hidden="true" />
                            {t('Generate pairing code', 'تولید کد جفت‌سازی')}
                        </Button>
                    </form>
                </section>

                <section aria-label={t('Mesh devices', 'دستگاه‌های متصل')} className="space-y-3">
                    <h2 className="text-sm font-semibold">
                        {t('Paired devices & shared roots', 'دستگاه‌ها و مسیرهای اشتراکی')}
                    </h2>
                    {network.devices.length === 0 ? (
                        <p className="rounded-lg border border-dashed p-4 text-sm text-muted-foreground">
                            {t(
                                'No mesh devices paired yet. Generate a pairing code above to connect a Linux, Windows, macOS, NAS, or mobile storage agent.',
                                'هنوز دستگاهی متصل نشده است. از بالا یک کد جفت‌سازی بسازید تا ایجنت لینوکس، ویندوز، مک، NAS یا موبایل خود را متصل کنید.',
                            )}
                        </p>
                    ) : (
                        <div className="space-y-3">
                            {network.devices.map((device) => (
                                <article
                                    key={device.id}
                                    className="space-y-3 rounded-lg border border-border/75 bg-card p-4"
                                >
                                    <div className="flex flex-wrap items-start justify-between gap-2 border-b border-border/60 pb-2.5">
                                        <div className="space-y-1">
                                            <div className="flex flex-wrap items-center gap-2">
                                                <Laptop className="size-4 text-muted-foreground" aria-hidden="true" />
                                                <h3 className="text-sm font-semibold">{device.name}</h3>
                                                <Badge variant="outline">{platformLabel(device.platform)}</Badge>
                                                <Badge
                                                    variant={
                                                        device.revoked
                                                            ? 'destructive'
                                                            : device.online
                                                              ? 'secondary'
                                                              : 'outline'
                                                    }
                                                >
                                                    {device.revoked
                                                        ? t('Revoked', 'لغوشده')
                                                        : device.online
                                                          ? t('Online', 'آنلاین')
                                                          : t('Offline', 'آفلاین')}
                                                </Badge>
                                                <Badge variant="outline">
                                                    {connectionLabel(device.connection_type)}
                                                </Badge>
                                            </div>
                                            {device.iroh_node_id && (
                                                <p
                                                    dir="ltr"
                                                    className="break-all font-mono text-xs text-muted-foreground"
                                                >
                                                    Iroh Node: {device.iroh_node_id}
                                                </p>
                                            )}
                                        </div>

                                        {!device.revoked && (
                                            <div className="flex flex-wrap items-center gap-2">
                                                <Button
                                                    type="button"
                                                    variant="outline"
                                                    size="sm"
                                                    disabled={busyKey === `rotate-${device.id}`}
                                                    onClick={() => handleRotate(device.id)}
                                                >
                                                    <KeyRound className="size-3.5" aria-hidden="true" />
                                                    {t('Rotate token', 'چرخش توکن')}
                                                </Button>
                                                <Button
                                                    type="button"
                                                    variant="outline"
                                                    size="sm"
                                                    disabled={busyKey === `add-open-${device.id}`}
                                                    onClick={() =>
                                                        setRootFormDevice((prev) =>
                                                            prev === device.id ? null : device.id,
                                                        )
                                                    }
                                                >
                                                    <Plus className="size-3.5" aria-hidden="true" />
                                                    {t('Add shared root', 'افزودن مسیر اشتراکی')}
                                                </Button>
                                                <Button
                                                    type="button"
                                                    variant="destructive"
                                                    size="sm"
                                                    disabled={busyKey === `revoke-${device.id}`}
                                                    onClick={() => handleRevoke(device.id)}
                                                >
                                                    <ShieldAlert className="size-3.5" aria-hidden="true" />
                                                    {t('Revoke', 'لغو فوری')}
                                                </Button>
                                            </div>
                                        )}
                                    </div>

                                    {rootFormDevice === device.id && !device.revoked && (
                                        <form
                                            onSubmit={(e) => handleCreateRoot(e, device.id)}
                                            className="space-y-3 rounded-md border border-border/60 bg-muted/20 p-3"
                                        >
                                            <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
                                                <div className="space-y-1">
                                                    <Label htmlFor={`rl-${device.id}`} className="text-xs">
                                                        {t('Root label', 'برچسب مسیر')}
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
                                                    <select
                                                        id={`rk-${device.id}`}
                                                        value={rootKind}
                                                        onChange={(e) => setRootKind(e.target.value)}
                                                        className="flex h-9 w-full rounded-md border border-input bg-background px-3 py-1 text-sm shadow-xs"
                                                    >
                                                        <option value="external_drive">
                                                            {rootKindLabel('external_drive')}
                                                        </option>
                                                        <option value="internal_drive">
                                                            {rootKindLabel('internal_drive')}
                                                        </option>
                                                        <option value="removable">{rootKindLabel('removable')}</option>
                                                        <option value="nas">{rootKindLabel('nas')}</option>
                                                        <option value="mobile_storage">
                                                            {rootKindLabel('mobile_storage')}
                                                        </option>
                                                        <option value="directory">{rootKindLabel('directory')}</option>
                                                    </select>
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
                                                        placeholder="drives/backup-1"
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
                                            <div className="flex flex-wrap items-center gap-4 text-xs">
                                                <label className="flex items-center gap-1.5">
                                                    <input
                                                        type="checkbox"
                                                        checked={rootRead}
                                                        onChange={(e) => setRootRead(e.target.checked)}
                                                        className="size-4 accent-primary"
                                                    />
                                                    {t('Read', 'خواندن')}
                                                </label>
                                                <label className="flex items-center gap-1.5">
                                                    <input
                                                        type="checkbox"
                                                        checked={rootWrite}
                                                        onChange={(e) => setRootWrite(e.target.checked)}
                                                        className="size-4 accent-primary"
                                                    />
                                                    {t('Write', 'نوشتن')}
                                                </label>
                                                <label className="flex items-center gap-1.5">
                                                    <input
                                                        type="checkbox"
                                                        checked={rootDelete}
                                                        onChange={(e) => setRootDelete(e.target.checked)}
                                                        className="size-4 accent-primary"
                                                    />
                                                    {t('Delete', 'حذف')}
                                                </label>
                                                <Button
                                                    type="submit"
                                                    size="sm"
                                                    disabled={busyKey === `root-add-${device.id}`}
                                                >
                                                    {t('Save shared root', 'ثبت مسیر اشتراکی')}
                                                </Button>
                                            </div>
                                        </form>
                                    )}

                                    {device.roots.length === 0 ? (
                                        <p className="text-xs text-muted-foreground">
                                            {t(
                                                'No shared roots configured for this device.',
                                                'هنوز مسیر اشتراکی برای این دستگاه تعریف نشده است.',
                                            )}
                                        </p>
                                    ) : (
                                        <ul className="divide-y rounded-md border border-border/60">
                                            {device.roots.map((root) => (
                                                <li
                                                    key={root.id}
                                                    className="flex flex-wrap items-center justify-between gap-2 p-2.5 text-xs"
                                                >
                                                    <div className="min-w-0 space-y-0.5">
                                                        <div className="flex flex-wrap items-center gap-2">
                                                            <span className="font-medium">{root.label}</span>
                                                            <Badge variant="outline">
                                                                {rootKindLabel(root.root_kind)}
                                                            </Badge>
                                                            <Badge
                                                                variant={root.available ? 'secondary' : 'destructive'}
                                                            >
                                                                {root.available
                                                                    ? t('Mounted', 'متصل')
                                                                    : t('Unplugged', 'قطع‌شده')}
                                                            </Badge>
                                                        </div>
                                                        <p
                                                            dir="ltr"
                                                            className="break-all font-mono text-muted-foreground"
                                                        >
                                                            /{root.relative_label_path}
                                                            {root.total_bytes
                                                                ? ` · ${formatBytesText(root.free_bytes)} / ${formatBytesText(root.total_bytes)}`
                                                                : ''}
                                                        </p>
                                                    </div>
                                                    {!device.revoked && (
                                                        <div className="flex flex-wrap items-center gap-1.5">
                                                            <Button
                                                                type="button"
                                                                size="sm"
                                                                variant={root.allow_read ? 'secondary' : 'outline'}
                                                                onClick={() => toggleRootGrant(root, 'allow_read')}
                                                            >
                                                                {t('Read', 'خواندن')}
                                                            </Button>
                                                            <Button
                                                                type="button"
                                                                size="sm"
                                                                variant={root.allow_write ? 'secondary' : 'outline'}
                                                                onClick={() => toggleRootGrant(root, 'allow_write')}
                                                            >
                                                                {t('Write', 'نوشتن')}
                                                            </Button>
                                                            <Button
                                                                type="button"
                                                                size="sm"
                                                                variant={root.allow_delete ? 'destructive' : 'outline'}
                                                                onClick={() => toggleRootGrant(root, 'allow_delete')}
                                                            >
                                                                {t('Delete', 'حذف')}
                                                            </Button>
                                                            <Button
                                                                type="button"
                                                                size="sm"
                                                                variant="ghost"
                                                                onClick={() => handleDeleteRoot(root)}
                                                                aria-label={t('Remove shared root', 'حذف مسیر اشتراکی')}
                                                            >
                                                                <Trash2 className="size-3.5" aria-hidden="true" />
                                                            </Button>
                                                        </div>
                                                    )}
                                                </li>
                                            ))}
                                        </ul>
                                    )}
                                </article>
                            ))}
                        </div>
                    )}
                </section>
            </div>
        </main>
    );
}
