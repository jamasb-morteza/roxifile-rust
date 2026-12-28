import { Link } from '@inertiajs/react';
import { KeyRound, LockKeyhole, ShieldAlert, Trash2, Upload } from 'lucide-react';
import { useCallback, useEffect, useState } from 'react';
import { useAccountText } from '@/components/account/AccountFields';
import type { TrustedRecipientSummary } from '@/components/account/DeviceKeysSection';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { RequestError, errorLabel, json, mutate, type FileEntry } from '@/lib/catalog-ui';
import { listStoredDeviceIds, loadDeviceKeyPair } from '@/lib/device-key-store';
import { MAX_BROWSER_E2EE_UPLOAD_BYTES, decryptedFilename, isEncryptedCatalogEntry } from '@/lib/protected-transfer';
import {
    buildEncryptedGrantScope,
    encodeRoxif001HeaderBase64,
    importPublicKeySpkiBase64,
    peekRoxif001Header,
    unlockVault,
    unwrapAndDecryptSharedFile,
    wrapSharedFileKey,
    type SharedFileKeyEnvelope,
    type VaultContext,
    type VaultEnvelope,
    type VaultScope,
} from '@/lib/roxif001-crypto';
import { useLocale } from '@/lib/ui-preferences';
import { getVaultKey, rememberVaultKey } from '@/lib/vault-session';

type EncryptedGrantSummary = {
    id: string;
    owner_id: string;
    file_id: string;
    recipient_user_id: string;
    recipient_device_id: string;
    recipient_fingerprint: string;
    header_b64: string;
    wrapped_key_envelope: SharedFileKeyEnvelope;
    replay_nonce: string;
    expires_at_unix: string | null;
    revoked_at_unix: string | null;
    access_count: number;
};

type EncryptedGrantLists = {
    outgoing: EncryptedGrantSummary[];
    incoming: EncryptedGrantSummary[];
};

type VaultOption = {
    scope?: VaultScope;
    connection_id: string;
    drive_id?: string;
    label: string;
    envelope: VaultEnvelope | null;
};

function instanceId(): string {
    const raw = typeof window !== 'undefined' ? window.location.hostname : 'roxifile';
    const clean = raw.replace(/[^a-zA-Z0-9_-]/g, '_').slice(0, 128);
    return clean || 'roxifile';
}

function downloadDecrypted(bytes: Uint8Array<ArrayBuffer>, filename: string) {
    const href = URL.createObjectURL(new Blob([bytes], { type: 'application/octet-stream' }));
    const link = document.createElement('a');
    link.href = href;
    link.download = filename;
    link.click();
    URL.revokeObjectURL(href);
}

function grantStatus(
    grant: EncryptedGrantSummary,
    t: (en: string, fa: string) => string,
): { text: string; variant: 'secondary' | 'outline' | 'destructive' } {
    if (grant.revoked_at_unix) return { text: t('Revoked', 'لغوشده'), variant: 'outline' };
    if (grant.expires_at_unix && Number(grant.expires_at_unix) * 1000 <= Date.now()) {
        return { text: t('Expired', 'منقضی'), variant: 'destructive' };
    }
    return { text: t('Active', 'فعال'), variant: 'secondary' };
}

export function EncryptedGrantsPanel({ ownerId, files }: { ownerId: string | null; files: FileEntry[] }) {
    const t = useAccountText();
    const locale = useLocale();
    const [outgoing, setOutgoing] = useState<EncryptedGrantSummary[]>([]);
    const [incoming, setIncoming] = useState<EncryptedGrantSummary[]>([]);
    const [recipients, setRecipients] = useState<TrustedRecipientSummary[]>([]);
    const [vaults, setVaults] = useState<VaultOption[]>([]);
    const [localDeviceIds, setLocalDeviceIds] = useState<Set<string>>(() => new Set());
    const [loading, setLoading] = useState(true);
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState<string | null>(null);
    const [notice, setNotice] = useState<string | null>(null);
    const [formOpen, setFormOpen] = useState(false);
    const [confirmRevokeId, setConfirmRevokeId] = useState<string | null>(null);

    // Create form state
    const [fileId, setFileId] = useState('');
    const [recipientId, setRecipientId] = useState('');
    const [expirySeconds, setExpirySeconds] = useState('86400');
    const [pickedHeaderFile, setPickedHeaderFile] = useState<File | null>(null);
    const [vaultPassword, setVaultPassword] = useState('');

    const sortedFiles = [...files].sort(
        (a, b) => Number(isEncryptedCatalogEntry(b)) - Number(isEncryptedCatalogEntry(a)),
    );

    const load = useCallback(async () => {
        setLoading(true);
        setError(null);
        try {
            const [grantsRes, recRes, vaultsRes, storedIds] = await Promise.all([
                json<EncryptedGrantLists>('/sharing/encrypted-grants'),
                json<{ data: TrustedRecipientSummary[] }>('/protection/trusted-recipients').catch(() => ({ data: [] })),
                json<{ data: VaultOption[] }>('/protection/vaults').catch(() => ({ data: [] })),
                ownerId
                    ? listStoredDeviceIds(ownerId).catch(() => new Set<string>())
                    : Promise.resolve(new Set<string>()),
            ]);
            setOutgoing(grantsRes.outgoing ?? []);
            setIncoming(grantsRes.incoming ?? []);
            setRecipients((recRes.data ?? []).filter((r) => r.device_status === 'active'));
            setVaults((vaultsRes.data ?? []).filter((v) => v.envelope !== null));
            setLocalDeviceIds(storedIds);
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setLoading(false);
        }
    }, [locale, ownerId]);

    useEffect(() => {
        void load();
    }, [load]);

    async function handleCreateGrant(event: React.FormEvent) {
        event.preventDefault();
        if (!ownerId || !fileId || !recipientId) return;
        const recipient = recipients.find((r) => r.id === recipientId);
        if (!recipient?.public_key_spki) {
            setError(
                t(
                    'Recipient public key is unavailable. Re-verify the trusted recipient under Account settings.',
                    'کلید عمومی گیرنده در دسترس نیست. دستگاه مورد اعتماد را در تنظیمات حساب بررسی کنید.',
                ),
            );
            return;
        }
        setBusy(true);
        setError(null);
        setNotice(null);
        try {
            let headerBytes: Uint8Array;
            if (pickedHeaderFile) {
                if (pickedHeaderFile.size < 80) throw new Error('Selected file is not a valid ROXIF001 file.');
                headerBytes = new Uint8Array(await pickedHeaderFile.slice(0, 64).arrayBuffer());
            } else {
                const res = await fetch(`/files/${encodeURIComponent(fileId)}/download`, {
                    method: 'GET',
                    credentials: 'same-origin',
                    headers: { Range: 'bytes=0-63' },
                });
                if (!res.ok) {
                    throw new Error(
                        t(
                            'Could not read the encrypted file header from server cache. Pick the local .roxif file instead.',
                            'خواندن هدر فایل رمزنگاری‌شده از کش سرور ممکن نشد. فایل محلی ‎.roxif را انتخاب کنید.',
                        ),
                    );
                }
                headerBytes = new Uint8Array((await res.arrayBuffer()).slice(0, 64));
            }
            const headerInfo = peekRoxif001Header(headerBytes);
            const headerB64 = encodeRoxif001HeaderBase64(headerBytes);
            const uid = Number(ownerId);
            const candidates = vaults
                .map((v) => {
                    const scope: VaultScope = v.scope === 'managed_drive' ? 'managed_drive' : 'connection';
                    const idNum = Number(scope === 'managed_drive' ? (v.drive_id ?? v.connection_id) : v.connection_id);
                    return {
                        vault: v,
                        context: {
                            userId: uid,
                            connectionId: idNum,
                            ...(scope === 'managed_drive' ? { scope: 'managed_drive' as const } : {}),
                        } satisfies VaultContext,
                    };
                })
                .filter((c) => c.context.connectionId === headerInfo.connectionId);

            if (candidates.length === 0) {
                throw new Error(
                    t(
                        'No Private Vault matches the connection embedded in this .roxif header.',
                        'هیچ Vault خصوصی با اتصال ثبت‌شده در هدر این فایل مطابقت ندارد.',
                    ),
                );
            }

            let chosen = candidates.find((c) => getVaultKey(c.context) !== null) ?? candidates[0];
            let vaultKey = getVaultKey(chosen.context);
            if (!vaultKey) {
                if (!vaultPassword) {
                    throw new Error(
                        t(
                            'Enter your Private Vault password to wrap the shared file key.',
                            'برای بسته‌بندی کلید فایل، رمز Vault خصوصی را وارد کنید.',
                        ),
                    );
                }
                for (const candidate of candidates) {
                    if (!candidate.vault.envelope) continue;
                    try {
                        const unlocked = await unlockVault(candidate.vault.envelope, vaultPassword, candidate.context);
                        rememberVaultKey(candidate.context, unlocked);
                        chosen = candidate;
                        vaultKey = unlocked;
                        break;
                    } catch {
                        /* Try next matching scope. */
                    }
                }
                if (!vaultKey) throw new Error(t('Incorrect vault password.', 'رمز Vault نادرست است.'));
            }

            const pubKey = await importPublicKeySpkiBase64(recipient.public_key_spki);
            const scope = buildEncryptedGrantScope({
                instance: instanceId(),
                ownerId: uid,
                connectionId: chosen.context.connectionId,
                scope: chosen.context.scope,
                fileId: Number(fileId),
                recipientId: Number(recipient.recipient_user_id),
                recipientDeviceId: Number(recipient.recipient_device_id),
                recipientFingerprint: recipient.verified_fingerprint,
                header: headerB64,
            });
            const wrappedEnvelope = await wrapSharedFileKey(vaultKey, pubKey, scope);
            const expNum = expirySeconds.trim() ? Number(expirySeconds.trim()) : null;
            await mutate<EncryptedGrantSummary>('/sharing/encrypted-grants', 'POST', {
                file_id: Number(fileId),
                recipient_user_id: Number(recipient.recipient_user_id),
                recipient_device_id: Number(recipient.recipient_device_id),
                recipient_fingerprint: recipient.verified_fingerprint,
                header_b64: headerB64,
                wrapped_key_envelope: wrappedEnvelope,
                ...(expNum && Number.isFinite(expNum) && expNum > 0 ? { expires_in_seconds: Math.floor(expNum) } : {}),
            });
            setFormOpen(false);
            setFileId('');
            setRecipientId('');
            setPickedHeaderFile(null);
            setVaultPassword('');
            setNotice(
                t(
                    'Encrypted grant created and pinned to the recipient device.',
                    'دسترسی رمزنگاری‌شده ایجاد و روی دستگاه گیرنده قفل شد.',
                ),
            );
            await load();
        } catch (err) {
            setError(err instanceof Error && !(err instanceof RequestError) ? err.message : errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function handleRevoke(grantId: string) {
        setBusy(true);
        setError(null);
        setNotice(null);
        try {
            await mutate<EncryptedGrantSummary>(`/sharing/encrypted-grants/${grantId}`, 'DELETE');
            setConfirmRevokeId(null);
            setNotice(t('Encrypted grant revoked.', 'دسترسی رمزنگاری‌شده لغو شد.'));
            await load();
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function handleConsume(grant: EncryptedGrantSummary) {
        setBusy(true);
        setError(null);
        setNotice(null);
        try {
            const res = await mutate<{ grant: EncryptedGrantSummary; next_replay_nonce: string }>(
                `/sharing/encrypted-grants/${grant.id}/consume`,
                'POST',
                { replay_nonce: grant.replay_nonce },
            );
            setIncoming((prev) =>
                prev.map((g) => (g.id === grant.id ? { ...res.grant, replay_nonce: res.next_replay_nonce } : g)),
            );
            setNotice(t('Grant verified and single-use nonce rotated.', 'دسترسی تأیید و کد یک‌بارمصرف بازنشانی شد.'));
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function handleDecryptIncoming(grant: EncryptedGrantSummary, file: File | undefined) {
        if (!file || !ownerId) return;
        if (file.size > MAX_BROWSER_E2EE_UPLOAD_BYTES) {
            setError(
                t(
                    'Browser decryption currently supports files up to 64 MiB.',
                    'رمزگشایی در مرورگر تا ۶۴ مگابایت پشتیبانی می‌شود.',
                ),
            );
            return;
        }
        setBusy(true);
        setError(null);
        setNotice(null);
        try {
            const pair = await loadDeviceKeyPair(ownerId, grant.recipient_device_id);
            if (!pair) {
                throw new Error(
                    t(
                        'This browser does not hold the private key for the target device.',
                        'کلید خصوصی دستگاه مقصد در این مرورگر موجود نیست.',
                    ),
                );
            }
            const res = await mutate<{ grant: EncryptedGrantSummary; next_replay_nonce: string }>(
                `/sharing/encrypted-grants/${grant.id}/consume`,
                'POST',
                { replay_nonce: grant.replay_nonce },
            );
            setIncoming((prev) =>
                prev.map((g) => (g.id === grant.id ? { ...res.grant, replay_nonce: res.next_replay_nonce } : g)),
            );
            const ciphertext = new Uint8Array(await file.arrayBuffer());
            const headerInfo = peekRoxif001Header(ciphertext.subarray(0, 64));
            let plaintext: Uint8Array<ArrayBuffer> | null = null;
            for (const candidateScope of ['connection', 'managed_drive'] as const) {
                try {
                    const scope = buildEncryptedGrantScope({
                        instance: instanceId(),
                        ownerId: Number(grant.owner_id),
                        connectionId: headerInfo.connectionId,
                        scope: candidateScope,
                        fileId: Number(grant.file_id),
                        recipientId: Number(grant.recipient_user_id),
                        recipientDeviceId: Number(grant.recipient_device_id),
                        recipientFingerprint: grant.recipient_fingerprint,
                        header: grant.header_b64,
                    });
                    plaintext = await unwrapAndDecryptSharedFile(
                        ciphertext,
                        pair.privateKey,
                        scope,
                        grant.wrapped_key_envelope,
                    );
                    break;
                } catch {
                    /* Try next scope domain. */
                }
            }
            if (!plaintext) {
                throw new Error(
                    t(
                        'Could not unwrap and decrypt this file with your device key.',
                        'باز کردن و رمزگشایی این فایل با کلید دستگاه شما ممکن نشد.',
                    ),
                );
            }
            downloadDecrypted(plaintext, decryptedFilename(file.name));
            setNotice(t('Shared file decrypted in your browser.', 'فایل اشتراکی در مرورگر رمزگشایی شد.'));
        } catch (err) {
            setError(err instanceof Error && !(err instanceof RequestError) ? err.message : errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    return (
        <section data-encrypted-grants-panel className="space-y-4">
            <div className="flex flex-wrap items-start justify-between gap-2 rounded-xl border border-emerald-500/30 bg-emerald-500/5 p-3 text-xs">
                <p className="flex items-start gap-2">
                    <ShieldAlert
                        className="mt-0.5 size-4 shrink-0 text-emerald-600 dark:text-emerald-400"
                        aria-hidden="true"
                    />
                    <span>
                        {t(
                            'End-to-end encrypted grants wrap file keys in this browser using RSA-OAEP-3072 pinned to a verified recipient device fingerprint. The server never sees plaintext file keys.',
                            'دسترسی‌های رمزنگاری‌شده کلید فایل را در همین مرورگر با RSA-OAEP-3072 روی اثر انگشت تأییدشدهٔ دستگاه گیرنده می‌بندند. سرور هرگز کلید اصلی فایل را نمی‌بیند.',
                        )}
                    </span>
                </p>
                <div className="flex shrink-0 items-center gap-2">
                    <Button type="button" size="sm" onClick={() => setFormOpen((open) => !open)} disabled={busy}>
                        <LockKeyhole className="size-3.5" aria-hidden="true" />
                        {formOpen ? t('Close form', 'بستن فرم') : t('New encrypted grant', 'دسترسی رمزنگاری‌شده جدید')}
                    </Button>
                </div>
            </div>

            {error && (
                <p role="alert" className="rounded-md border border-destructive/50 p-3 text-xs text-destructive">
                    {error}
                </p>
            )}
            {notice && (
                <p role="status" className="rounded-md border bg-muted/50 p-3 text-xs">
                    {notice}
                </p>
            )}

            {formOpen && (
                <form
                    data-encrypted-grant-form
                    onSubmit={(e) => void handleCreateGrant(e)}
                    className="space-y-3 rounded-xl border border-border/80 bg-card p-4"
                >
                    <h2 className="text-sm font-semibold">
                        {t('Create device-pinned encrypted grant', 'ایجاد دسترسی رمزنگاری‌شده روی دستگاه')}
                    </h2>
                    {recipients.length === 0 ? (
                        <p className="text-xs text-muted-foreground">
                            {t(
                                'No verified trusted recipient devices yet.',
                                'هنوز دستگاه مورد اعتماد تأییدشده‌ای ثبت نشده است.',
                            )}{' '}
                            <Link href="/account?section=encryption" className="font-medium text-foreground underline">
                                {t('Manage device keys', 'مدیریت کلیدهای دستگاه')}
                            </Link>
                        </p>
                    ) : (
                        <>
                            <div className="grid gap-3 sm:grid-cols-2">
                                <div className="space-y-1.5">
                                    <Label htmlFor="encrypted-grant-file" className="text-xs">
                                        {t('Encrypted file', 'فایل رمزنگاری‌شده')}
                                    </Label>
                                    <select
                                        id="encrypted-grant-file"
                                        required
                                        value={fileId}
                                        onChange={(e) => setFileId(e.target.value)}
                                        className="h-9 w-full rounded-md border border-input bg-background px-2.5 text-xs"
                                    >
                                        <option value="">{t('Select file…', 'انتخاب فایل…')}</option>
                                        {sortedFiles.map((f) => (
                                            <option key={f.id} value={f.id}>
                                                {f.name} (#{f.id})
                                            </option>
                                        ))}
                                    </select>
                                </div>
                                <div className="space-y-1.5">
                                    <Label htmlFor="encrypted-grant-recipient" className="text-xs">
                                        {t('Trusted recipient device', 'دستگاه مورد اعتماد گیرنده')}
                                    </Label>
                                    <select
                                        id="encrypted-grant-recipient"
                                        required
                                        value={recipientId}
                                        onChange={(e) => setRecipientId(e.target.value)}
                                        className="h-9 w-full rounded-md border border-input bg-background px-2.5 text-xs"
                                    >
                                        <option value="">{t('Select recipient…', 'انتخاب گیرنده…')}</option>
                                        {recipients.map((r) => (
                                            <option key={r.id} value={r.id}>
                                                {r.label || t('Trusted device', 'دستگاه مورد اعتماد')} · #
                                                {r.recipient_user_id}/#{r.recipient_device_id} ·{' '}
                                                {r.verified_fingerprint.slice(0, 10)}…
                                            </option>
                                        ))}
                                    </select>
                                </div>
                            </div>
                            <div className="grid gap-3 sm:grid-cols-2">
                                <div className="space-y-1.5">
                                    <Label htmlFor="encrypted-grant-expiry" className="text-xs">
                                        {t('Expiry (seconds, optional)', 'مدت اعتبار (ثانیه، اختیاری)')}
                                    </Label>
                                    <Input
                                        id="encrypted-grant-expiry"
                                        type="text"
                                        inputMode="numeric"
                                        value={expirySeconds}
                                        onChange={(e) => setExpirySeconds(e.target.value)}
                                        className="h-9 text-xs"
                                    />
                                </div>
                                <div className="space-y-1.5">
                                    <Label htmlFor="encrypted-grant-vault-password" className="text-xs">
                                        {t('Vault password (if locked)', 'رمز Vault (در صورت قفل بودن)')}
                                    </Label>
                                    <Input
                                        id="encrypted-grant-vault-password"
                                        type="password"
                                        autoComplete="off"
                                        value={vaultPassword}
                                        onChange={(e) => setVaultPassword(e.target.value)}
                                        className="h-9 text-xs"
                                    />
                                </div>
                            </div>
                            <label className="block space-y-1 text-xs">
                                <span className="font-medium">
                                    {t(
                                        'Optional local .roxif file (reads 64-byte header without fetching)',
                                        'فایل محلی ‎.roxif (اختیاری، فقط خواندن هدر ۶۴ بایتی)',
                                    )}
                                </span>
                                <input
                                    type="file"
                                    onChange={(e) => setPickedHeaderFile(e.target.files?.[0] ?? null)}
                                    className="block w-full text-xs text-muted-foreground"
                                />
                            </label>
                            <div className="flex flex-wrap gap-2">
                                <Button type="submit" size="sm" loading={busy} disabled={!fileId || !recipientId}>
                                    {t('Wrap key & create grant', 'بسته‌بندی کلید و ایجاد دسترسی')}
                                </Button>
                                <Button type="button" size="sm" variant="outline" onClick={() => setFormOpen(false)}>
                                    {t('Cancel', 'انصراف')}
                                </Button>
                            </div>
                        </>
                    )}
                </form>
            )}

            {loading ? (
                <p role="status" className="text-xs text-muted-foreground">
                    {t('Loading encrypted grants…', 'در حال بارگذاری دسترسی‌های رمزنگاری‌شده…')}
                </p>
            ) : (
                <div className="space-y-4">
                    <div className="space-y-2">
                        <h3 className="text-xs font-semibold uppercase tracking-wide text-muted-foreground">
                            {t('Outgoing encrypted grants', 'دسترسی‌های ارسالی رمزنگاری‌شده')} ({outgoing.length})
                        </h3>
                        {outgoing.length === 0 ? (
                            <p className="rounded-lg border bg-card p-4 text-xs text-muted-foreground">
                                {t('No outgoing encrypted grants yet.', 'هنوز دسترسی رمزنگاری‌شده‌ای ارسال نکرده‌اید.')}
                            </p>
                        ) : (
                            <ul className="divide-y rounded-xl border bg-card">
                                {outgoing.map((g) => {
                                    const st = grantStatus(g, t);
                                    return (
                                        <li
                                            key={g.id}
                                            data-encrypted-grant-id={g.id}
                                            className="flex flex-wrap items-center justify-between gap-2 p-3 text-xs"
                                        >
                                            <div className="min-w-0 space-y-0.5">
                                                <div className="flex flex-wrap items-center gap-2">
                                                    <span className="font-medium">
                                                        {t('File', 'فایل')} #{g.file_id} → {t('User', 'کاربر')} #
                                                        {g.recipient_user_id} / {t('Device', 'دستگاه')} #
                                                        {g.recipient_device_id}
                                                    </span>
                                                    <Badge variant={st.variant}>{st.text}</Badge>
                                                </div>
                                                <p dir="ltr" className="font-mono text-[11px] text-muted-foreground">
                                                    {g.recipient_fingerprint.slice(0, 16)}… · {t('uses', 'استفاده')}:{' '}
                                                    {g.access_count}
                                                </p>
                                            </div>
                                            {!g.revoked_at_unix && (
                                                <div className="flex items-center gap-1.5">
                                                    {confirmRevokeId === g.id ? (
                                                        <>
                                                            <Button
                                                                type="button"
                                                                size="sm"
                                                                variant="destructive"
                                                                disabled={busy}
                                                                onClick={() => void handleRevoke(g.id)}
                                                            >
                                                                {t('Confirm revoke', 'تأیید لغو')}
                                                            </Button>
                                                            <Button
                                                                type="button"
                                                                size="sm"
                                                                variant="outline"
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
                                                            onClick={() => setConfirmRevokeId(g.id)}
                                                        >
                                                            <Trash2 className="size-3.5" aria-hidden="true" />
                                                            {t('Revoke', 'لغو دسترسی')}
                                                        </Button>
                                                    )}
                                                </div>
                                            )}
                                        </li>
                                    );
                                })}
                            </ul>
                        )}
                    </div>

                    <div className="space-y-2">
                        <h3 className="text-xs font-semibold uppercase tracking-wide text-muted-foreground">
                            {t('Incoming encrypted grants', 'دسترسی‌های دریافتی رمزنگاری‌شده')} ({incoming.length})
                        </h3>
                        {incoming.length === 0 ? (
                            <p className="rounded-lg border bg-card p-4 text-xs text-muted-foreground">
                                {t('No incoming encrypted grants yet.', 'هنوز دسترسی رمزنگاری‌شده‌ای دریافت نکرده‌اید.')}
                            </p>
                        ) : (
                            <ul className="divide-y rounded-xl border bg-card">
                                {incoming.map((g) => {
                                    const hasLocalKey = localDeviceIds.has(g.recipient_device_id);
                                    return (
                                        <li
                                            key={g.id}
                                            data-incoming-encrypted-grant-id={g.id}
                                            className="flex flex-wrap items-center justify-between gap-2 p-3 text-xs"
                                        >
                                            <div className="min-w-0 space-y-0.5">
                                                <div className="flex flex-wrap items-center gap-2">
                                                    <span className="font-medium">
                                                        {t('From user', 'از کاربر')} #{g.owner_id} · {t('File', 'فایل')}{' '}
                                                        #{g.file_id} · {t('Device', 'دستگاه')} #{g.recipient_device_id}
                                                    </span>
                                                    <Badge variant={hasLocalKey ? 'secondary' : 'outline'}>
                                                        <KeyRound className="me-1 size-3" aria-hidden="true" />
                                                        {hasLocalKey
                                                            ? t('Key in this browser', 'کلید در این مرورگر')
                                                            : t('Key missing', 'کلید موجود نیست')}
                                                    </Badge>
                                                </div>
                                                <p dir="ltr" className="font-mono text-[11px] text-muted-foreground">
                                                    {g.recipient_fingerprint.slice(0, 16)}… · {t('uses', 'استفاده')}:{' '}
                                                    {g.access_count}
                                                </p>
                                            </div>
                                            <div className="flex flex-wrap items-center gap-2">
                                                <Button
                                                    type="button"
                                                    size="sm"
                                                    variant="outline"
                                                    disabled={busy}
                                                    onClick={() => void handleConsume(g)}
                                                >
                                                    {t('Consume & rotate nonce', 'مصرف و چرخش کد')}
                                                </Button>
                                                {hasLocalKey && (
                                                    <label className="inline-flex h-8 cursor-pointer items-center gap-1.5 rounded-md border border-input bg-background px-2.5 text-xs font-medium hover:bg-accent">
                                                        <Upload className="size-3.5" aria-hidden="true" />
                                                        {t('Decrypt .roxif file', 'رمزگشایی فایل ‎.roxif')}
                                                        <input
                                                            type="file"
                                                            className="sr-only"
                                                            disabled={busy}
                                                            onChange={(e) => {
                                                                void handleDecryptIncoming(g, e.target.files?.[0]);
                                                                e.target.value = '';
                                                            }}
                                                        />
                                                    </label>
                                                )}
                                            </div>
                                        </li>
                                    );
                                })}
                            </ul>
                        )}
                    </div>
                </div>
            )}
        </section>
    );
}
