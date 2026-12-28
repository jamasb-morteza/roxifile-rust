import { KeyRound, RefreshCw, ShieldAlert, Trash2 } from 'lucide-react';
import { useCallback, useEffect, useState } from 'react';
import { AccountField, useAccountText } from '@/components/account/AccountFields';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { useNavigationGuard } from '@/layouts/navigation-guard';
import { errorLabel, json, mutate } from '@/lib/catalog-ui';
import {
    deleteDeviceKeyPair,
    isDeviceKeyStoreSupported,
    listStoredDeviceIds,
    saveDeviceKeyPair,
} from '@/lib/device-key-store';
import {
    computeDeviceProofDigest,
    createSharingDeviceKey,
    exportPublicKeySpkiBase64,
    sharingDeviceFingerprint,
} from '@/lib/roxif001-crypto';
import { useLocale } from '@/lib/ui-preferences';

export type DeviceSummary = {
    id: string;
    name: string;
    fingerprint: string;
    public_key_spki: string;
    algorithm: string;
    status: string;
    challenge_nonce: string | null;
    verified_at_unix: string | null;
    revoked_at_unix: string | null;
    rotated_from_device_id: string | null;
};

export type TrustedRecipientSummary = {
    id: string;
    recipient_user_id: string;
    recipient_device_id: string;
    verified_fingerprint: string;
    public_key_spki?: string;
    label: string | null;
    device_status: string;
};

export function DeviceKeysSection({ ownerId }: { ownerId?: string }) {
    const t = useAccountText();
    const locale = useLocale();
    const [devices, setDevices] = useState<DeviceSummary[]>([]);
    const [recipients, setRecipients] = useState<TrustedRecipientSummary[]>([]);
    const [localKeys, setLocalKeys] = useState<Set<string>>(() => new Set());
    const [loading, setLoading] = useState(true);
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState<string | null>(null);
    const [statusMessage, setStatusMessage] = useState<string | null>(null);
    const [deviceName, setDeviceName] = useState('');
    const [confirmRevokeId, setConfirmRevokeId] = useState<string | null>(null);
    const [rotatingId, setRotatingId] = useState<string | null>(null);
    const [rotateName, setRotateName] = useState('');

    useNavigationGuard(busy);
    const cryptoSupported = isDeviceKeyStoreSupported();

    const loadAll = useCallback(async () => {
        setLoading(true);
        setError(null);
        try {
            const [devRes, recRes, storedIds] = await Promise.all([
                json<{ data: DeviceSummary[] }>('/protection/devices'),
                json<{ data: TrustedRecipientSummary[] }>('/protection/trusted-recipients'),
                ownerId ? listStoredDeviceIds(ownerId) : Promise.resolve(new Set<string>()),
            ]);
            setDevices(devRes.data);
            setRecipients(recRes.data);
            setLocalKeys(storedIds);
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setLoading(false);
        }
    }, [locale, ownerId]);

    useEffect(() => {
        void loadAll();
    }, [loadAll]);

    function statusLabel(status: string): string {
        const labels: Record<string, [string, string]> = {
            active: ['Active', 'فعال'],
            pending_proof: ['Pending verification', 'در انتظار تأیید'],
            rotated: ['Rotated', 'چرخانده‌شده'],
            revoked: ['Revoked', 'لغوشده'],
        };
        return labels[status] ? t(...labels[status]) : status;
    }

    async function handleRegister(event: React.FormEvent) {
        event.preventDefault();
        if (!cryptoSupported || !ownerId || !deviceName.trim()) return;
        setBusy(true);
        setError(null);
        setStatusMessage(null);
        try {
            const pair = await createSharingDeviceKey();
            const [spki, fingerprint] = await Promise.all([
                exportPublicKeySpkiBase64(pair.publicKey),
                sharingDeviceFingerprint(pair.publicKey),
            ]);
            const created = await mutate<DeviceSummary>('/protection/devices', 'POST', {
                name: deviceName.trim(),
                fingerprint,
                public_key_spki: spki,
            });
            await saveDeviceKeyPair(ownerId, created.id, pair);
            if (created.challenge_nonce) {
                const proofDigest = await computeDeviceProofDigest(ownerId, fingerprint, created.challenge_nonce);
                await mutate<DeviceSummary>(`/protection/devices/${created.id}/verify`, 'POST', {
                    proof_digest: proofDigest,
                });
                setStatusMessage(
                    t(
                        'Device key registered and verified in this browser.',
                        'کلید دستگاه در این مرورگر ثبت و تأیید شد.',
                    ),
                );
            } else {
                setStatusMessage(t('Device key registered.', 'کلید دستگاه ثبت شد.'));
            }
            setDeviceName('');
            await loadAll();
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function handleVerify(device: DeviceSummary) {
        if (!cryptoSupported || !ownerId || !device.challenge_nonce) return;
        setBusy(true);
        setError(null);
        setStatusMessage(null);
        try {
            const proofDigest = await computeDeviceProofDigest(ownerId, device.fingerprint, device.challenge_nonce);
            await mutate<DeviceSummary>(`/protection/devices/${device.id}/verify`, 'POST', {
                proof_digest: proofDigest,
            });
            setStatusMessage(t('Device key verified.', 'کلید دستگاه تأیید شد.'));
            await loadAll();
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function handleRotate(event: React.FormEvent, device: DeviceSummary) {
        event.preventDefault();
        if (!cryptoSupported || !ownerId || !rotateName.trim()) return;
        setBusy(true);
        setError(null);
        setStatusMessage(null);
        try {
            const pair = await createSharingDeviceKey();
            const [spki, fingerprint] = await Promise.all([
                exportPublicKeySpkiBase64(pair.publicKey),
                sharingDeviceFingerprint(pair.publicKey),
            ]);
            const rotated = await mutate<DeviceSummary>(`/protection/devices/${device.id}/rotate`, 'POST', {
                name: rotateName.trim(),
                fingerprint,
                public_key_spki: spki,
            });
            await saveDeviceKeyPair(ownerId, rotated.id, pair);
            if (rotated.challenge_nonce) {
                const proofDigest = await computeDeviceProofDigest(ownerId, fingerprint, rotated.challenge_nonce);
                await mutate<DeviceSummary>(`/protection/devices/${rotated.id}/verify`, 'POST', {
                    proof_digest: proofDigest,
                });
            }
            setRotatingId(null);
            setRotateName('');
            setStatusMessage(t('Device key rotated and verified.', 'کلید دستگاه چرخانده و تأیید شد.'));
            await loadAll();
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function handleRevoke(deviceId: string) {
        setBusy(true);
        setError(null);
        setStatusMessage(null);
        try {
            await mutate<DeviceSummary>(`/protection/devices/${deviceId}`, 'DELETE');
            if (ownerId) await deleteDeviceKeyPair(ownerId, deviceId);
            setConfirmRevokeId(null);
            setStatusMessage(t('Device key revoked.', 'کلید دستگاه لغو شد.'));
            await loadAll();
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function handleRemoveRecipient(recipientId: string) {
        setBusy(true);
        setError(null);
        setStatusMessage(null);
        try {
            await mutate<{ revoked: boolean }>(`/protection/trusted-recipients/${recipientId}`, 'DELETE');
            setStatusMessage(t('Trusted recipient removed.', 'گیرنده مورد اعتماد حذف شد.'));
            await loadAll();
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    return (
        <div className="space-y-5">
            {statusMessage && (
                <p role="status" className="rounded-md border bg-muted/50 p-3 text-sm">
                    {statusMessage}
                </p>
            )}
            {error && (
                <p
                    role="alert"
                    className="rounded-md border border-destructive/40 bg-destructive/10 p-3 text-sm text-danger-text"
                >
                    {error}
                </p>
            )}

            {!cryptoSupported || !ownerId ? (
                <div className="flex items-start gap-2.5 rounded-md border bg-muted/40 p-3 text-xs text-muted-foreground">
                    <ShieldAlert className="mt-0.5 size-4 shrink-0" aria-hidden="true" />
                    <p>
                        {t(
                            'Browser key generation requires a secure context with WebCrypto and IndexedDB. You can still inspect and revoke existing devices below.',
                            'تولید کلید در مرورگر نیازمند بستر امن با WebCrypto و IndexedDB است. همچنان می‌توانید دستگاه‌های موجود را در ادامه بررسی و لغو کنید.',
                        )}
                    </p>
                </div>
            ) : (
                <form className="max-w-sm space-y-3" onSubmit={(e) => void handleRegister(e)}>
                    <AccountField
                        id="device-key-name"
                        label={t('Device name for this browser', 'نام دستگاه برای این مرورگر')}
                        name="device_name"
                        value={deviceName}
                        onChange={(e) => setDeviceName(e.target.value)}
                        placeholder={t('e.g. Work laptop', 'مثلاً لپ‌تاپ کاری')}
                        required
                        maxLength={80}
                    />
                    <Button type="submit" size="sm" disabled={busy || !deviceName.trim()}>
                        <KeyRound className="size-3.5" aria-hidden="true" />
                        {t('Register this browser', 'ثبت این مرورگر')}
                    </Button>
                </form>
            )}

            <div className="space-y-2 border-t pt-4">
                <div className="flex items-center justify-between gap-2">
                    <h3 className="text-sm font-semibold">{t('Registered devices', 'دستگاه‌های ثبت‌شده')}</h3>
                    <Button
                        type="button"
                        variant="outline"
                        size="sm"
                        onClick={() => void loadAll()}
                        disabled={loading || busy}
                    >
                        <RefreshCw className={`size-3.5 ${loading ? 'animate-spin' : ''}`} aria-hidden="true" />
                        {t('Refresh', 'تازه‌سازی')}
                    </Button>
                </div>
                {loading && devices.length === 0 ? (
                    <p className="text-sm text-muted-foreground">
                        {t('Loading devices…', 'در حال بارگذاری دستگاه‌ها…')}
                    </p>
                ) : devices.length === 0 ? (
                    <p className="text-sm text-muted-foreground">
                        {t('No device keys registered yet.', 'هنوز کلید دستگاهی ثبت نشده است.')}
                    </p>
                ) : (
                    <ul className="divide-y rounded-md border">
                        {devices.map((device) => {
                            const hasLocal = localKeys.has(device.id);
                            return (
                                <li key={device.id} className="min-w-0 space-y-2 p-3 text-sm">
                                    <div className="flex flex-wrap items-center justify-between gap-2">
                                        <div className="flex min-w-0 flex-wrap items-center gap-2">
                                            <span className="font-medium break-all">{device.name}</span>
                                            <Badge variant={device.status === 'active' ? 'secondary' : 'outline'}>
                                                {statusLabel(device.status)}
                                            </Badge>
                                            {hasLocal && (
                                                <Badge variant="outline">{t('In this browser', 'در این مرورگر')}</Badge>
                                            )}
                                        </div>
                                        {device.status !== 'revoked' && (
                                            <div className="flex flex-wrap items-center gap-1.5">
                                                {device.status === 'pending_proof' &&
                                                    device.challenge_nonce &&
                                                    cryptoSupported &&
                                                    ownerId && (
                                                        <Button
                                                            type="button"
                                                            size="sm"
                                                            variant="outline"
                                                            disabled={busy}
                                                            onClick={() => void handleVerify(device)}
                                                        >
                                                            {t('Verify', 'تأیید')}
                                                        </Button>
                                                    )}
                                                {device.status === 'active' && cryptoSupported && ownerId && (
                                                    <Button
                                                        type="button"
                                                        size="sm"
                                                        variant="outline"
                                                        disabled={busy}
                                                        onClick={() => {
                                                            setConfirmRevokeId(null);
                                                            setRotateName(device.name);
                                                            setRotatingId(rotatingId === device.id ? null : device.id);
                                                        }}
                                                    >
                                                        {rotatingId === device.id
                                                            ? t('Cancel', 'انصراف')
                                                            : t('Rotate', 'چرخش کلید')}
                                                    </Button>
                                                )}
                                                {confirmRevokeId === device.id ? (
                                                    <>
                                                        <Button
                                                            type="button"
                                                            size="sm"
                                                            variant="destructive"
                                                            disabled={busy}
                                                            onClick={() => void handleRevoke(device.id)}
                                                        >
                                                            {t('Confirm revoke', 'تأیید لغو')}
                                                        </Button>
                                                        <Button
                                                            type="button"
                                                            size="sm"
                                                            variant="ghost"
                                                            disabled={busy}
                                                            onClick={() => setConfirmRevokeId(null)}
                                                        >
                                                            {t('Cancel', 'انصراف')}
                                                        </Button>
                                                    </>
                                                ) : (
                                                    <Button
                                                        type="button"
                                                        size="sm"
                                                        variant="outline"
                                                        disabled={busy}
                                                        onClick={() => {
                                                            setRotatingId(null);
                                                            setConfirmRevokeId(device.id);
                                                        }}
                                                    >
                                                        {t('Revoke', 'لغو')}
                                                    </Button>
                                                )}
                                            </div>
                                        )}
                                    </div>
                                    <p
                                        dir="ltr"
                                        className="break-all text-start font-mono text-xs text-muted-foreground"
                                    >
                                        {device.fingerprint}
                                    </p>
                                    {rotatingId === device.id && (
                                        <form
                                            className="max-w-sm space-y-2.5 rounded-md border p-3"
                                            onSubmit={(e) => void handleRotate(e, device)}
                                        >
                                            <AccountField
                                                id={`rotate-name-${device.id}`}
                                                label={t('New device label', 'برچسب دستگاه جدید')}
                                                name="rotate_name"
                                                value={rotateName}
                                                onChange={(e) => setRotateName(e.target.value)}
                                                required
                                                maxLength={80}
                                            />
                                            <Button type="submit" size="sm" disabled={busy || !rotateName.trim()}>
                                                {t('Generate & rotate key', 'تولید و چرخش کلید')}
                                            </Button>
                                        </form>
                                    )}
                                </li>
                            );
                        })}
                    </ul>
                )}
            </div>

            <div className="space-y-2 border-t pt-4">
                <h3 className="text-sm font-semibold">{t('Trusted recipients', 'گیرندگان مورد اعتماد')}</h3>
                {recipients.length === 0 ? (
                    <p className="text-sm text-muted-foreground">
                        {t('No trusted recipient devices pinned.', 'هیچ دستگاه گیرنده مورد اعتمادی پین نشده است.')}
                    </p>
                ) : (
                    <ul className="divide-y rounded-md border">
                        {recipients.map((recipient) => (
                            <li
                                key={recipient.id}
                                className="flex min-w-0 flex-wrap items-center justify-between gap-2 p-3 text-sm"
                            >
                                <div className="min-w-0 space-y-1">
                                    <div className="flex flex-wrap items-center gap-2">
                                        <span className="font-medium break-all">
                                            {recipient.label ||
                                                t(
                                                    `User #${recipient.recipient_user_id} · Device #${recipient.recipient_device_id}`,
                                                    `کاربر #${recipient.recipient_user_id} · دستگاه #${recipient.recipient_device_id}`,
                                                )}
                                        </span>
                                        <Badge variant="outline">{statusLabel(recipient.device_status)}</Badge>
                                    </div>
                                    <p
                                        dir="ltr"
                                        className="break-all text-start font-mono text-xs text-muted-foreground"
                                    >
                                        {recipient.verified_fingerprint}
                                    </p>
                                </div>
                                <Button
                                    type="button"
                                    size="sm"
                                    variant="outline"
                                    disabled={busy}
                                    onClick={() => void handleRemoveRecipient(recipient.id)}
                                >
                                    <Trash2 className="size-3.5" aria-hidden="true" />
                                    {t('Remove', 'حذف')}
                                </Button>
                            </li>
                        ))}
                    </ul>
                )}
            </div>
        </div>
    );
}
