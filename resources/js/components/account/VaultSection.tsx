import { Download, FileLock2, Lock, LockOpen, ShieldAlert, ShieldCheck } from 'lucide-react';
import { useCallback, useEffect, useState, useSyncExternalStore } from 'react';
import { AccountField, useAccountText } from '@/components/account/AccountFields';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { useNavigationGuard } from '@/layouts/navigation-guard';
import { RequestError, errorLabel, json, mutate } from '@/lib/catalog-ui';
import {
    ROXIF001_MIME,
    type RecoveryKit,
    type VaultContext,
    type VaultEnvelope,
    type VaultScope,
    changeVaultPassword,
    createRecoveryKit,
    createVault,
    decryptContents,
    encryptContents,
    readRecoveryKit,
    unlockVault,
} from '@/lib/roxif001-crypto';
import { vaultIrreversibleLossCopy } from '@/lib/trust-privacy';
import { useLocale } from '@/lib/ui-preferences';
import { getVaultKey, lockVault, rememberVaultKey, subscribeVaultLock } from '@/lib/vault-session';

const MAX_LOCAL_CRYPTO_BYTES = 64 * 1024 * 1024;

type VaultSummary = {
    scope?: VaultScope;
    connection_id: string;
    drive_id?: string;
    destination_kind?: 'direct_user' | 'channel' | 'group';
    drive_state?: 'active' | 'permission_lost';
    label: string;
    envelope: VaultEnvelope | null;
    updated_at_unix: string | null;
};

function vaultScope(vault: VaultSummary): VaultScope {
    return vault.scope === 'managed_drive' ? 'managed_drive' : 'connection';
}

function vaultKey(vault: VaultSummary): string {
    return `${vaultScope(vault)}:${vault.connection_id}`;
}

function vaultEndpoint(vault: VaultSummary): string {
    return vaultScope(vault) === 'managed_drive'
        ? `/protection/managed-vaults/${vault.drive_id ?? vault.connection_id}`
        : `/protection/vaults/${vault.connection_id}`;
}

function downloadBlob(blob: Blob, filename: string) {
    const href = URL.createObjectURL(blob);
    const link = document.createElement('a');
    link.href = href;
    link.download = filename;
    link.click();
    URL.revokeObjectURL(href);
}

function downloadRecoveryKit(kit: RecoveryKit) {
    const filename =
        kit.scope === 'managed_drive'
            ? `roxifile-managed-vault-recovery-kit-${kit.connectionId}.json`
            : `roxifile-recovery-kit-${kit.connectionId}.json`;
    downloadBlob(new Blob([JSON.stringify(kit, null, 2)], { type: 'application/json' }), filename);
}

async function putEnvelope(endpoint: string, envelope: VaultEnvelope) {
    const token = document.querySelector<HTMLMetaElement>('meta[name="csrf-token"]')?.content;
    if (!token) throw new RequestError(419);
    await json(endpoint, {
        method: 'PUT',
        headers: { 'X-CSRF-TOKEN': token, 'Content-Type': 'application/json' },
        body: JSON.stringify(envelope),
    });
}

function decryptedFilename(name: string): string {
    if (name.toLowerCase().endsWith('.roxif') && name.length > 6) {
        return name.slice(0, -6);
    }
    return `decrypted-${name}`;
}

export function VaultSection({ ownerId }: { ownerId?: string }) {
    const t = useAccountText();
    const locale = useLocale();
    const userId = Number(ownerId);
    const [vaults, setVaults] = useState<VaultSummary[]>([]);
    const [loading, setLoading] = useState(true);
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState<string | null>(null);
    const [message, setMessage] = useState<string | null>(null);
    const [password, setPassword] = useState('');
    const [newPassword, setNewPassword] = useState('');
    const [activeId, setActiveId] = useState<string | null>(null);
    const [lastDigest, setLastDigest] = useState<{ key: string; sha256: string; filename: string } | null>(null);
    useNavigationGuard(busy);
    useSyncExternalStore(subscribeVaultLock, () =>
        vaults.map((v) => (getVaultKey(contextFor(v)) ? '1' : '0')).join(''),
    );

    function contextFor(vault: VaultSummary): VaultContext {
        const scope = vaultScope(vault);
        return {
            userId,
            connectionId: Number(
                scope === 'managed_drive' ? (vault.drive_id ?? vault.connection_id) : vault.connection_id,
            ),
            scope,
        };
    }

    function scopeLabel(vault: VaultSummary): string {
        if (vaultScope(vault) !== 'managed_drive') {
            return t('Personal Telegram', 'تلگرام شخصی');
        }
        switch (vault.destination_kind) {
            case 'direct_user':
                return t('Managed Quick Drive', 'درایو سریع مدیریت‌شده');
            case 'channel':
                return t('Managed Channel Drive', 'درایو کانال مدیریت‌شده');
            case 'group':
                return t('Managed Group Drive', 'درایو گروه مدیریت‌شده');
            default:
                return t('Managed Drive', 'درایو مدیریت‌شده');
        }
    }

    const load = useCallback(async () => {
        setLoading(true);
        try {
            setVaults((await json<{ data: VaultSummary[] }>('/protection/vaults')).data);
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setLoading(false);
        }
    }, [locale]);

    useEffect(() => {
        void load();
    }, [load]);

    async function run(task: () => Promise<void>) {
        setBusy(true);
        setError(null);
        setMessage(null);
        try {
            await task();
        } catch (err) {
            if (err instanceof RequestError && err.status === 403) {
                setError(
                    t(
                        'Confirm your password first under Sensitive operations, then retry.',
                        'ابتدا در بخش «عملیات حساس» رمز عبور را تأیید کنید و دوباره تلاش کنید.',
                    ),
                );
            } else {
                setError(
                    err instanceof Error && !(err instanceof RequestError) ? err.message : errorLabel(err, locale),
                );
            }
        } finally {
            setBusy(false);
            setPassword('');
            setNewPassword('');
        }
    }

    if (!ownerId || !Number.isSafeInteger(userId)) return null;

    return (
        <div className="space-y-4">
            <p className="flex items-start gap-2 rounded-md border border-amber-500/30 bg-amber-500/10 p-3 text-xs text-foreground">
                <ShieldAlert className="mt-0.5 size-4 shrink-0 text-amber-600 dark:text-amber-400" aria-hidden="true" />
                <span>
                    {t(
                        'Plaintext Telegram disclosure: standard Telegram uploads and Inbox imports are visible in plaintext to the service account (and any channel/group participants). Private Vault files encrypted in this browser (.roxif / ROXIF001) are opaque ciphertext and excluded from server search, previews, Music, and Gallery projections.',
                        'اطلاعیهٔ شفافیت تلگرام: آپلودهای معمولی تلگرام و فایل‌های واردشده از صندوق ورودی به‌صورت رمزنشده برای حساب سرویس (و اعضای کانال/گروه) قابل مشاهده هستند. فایل‌های Vault خصوصی که در همین مرورگر رمزنگاری می‌شوند (‎.roxif / ROXIF001) به‌صورت رمزشده نگهداری می‌شوند و از جستجو، پیش‌نمایش، موزیک و گالری سرور خارج هستند.',
                    )}
                </span>
            </p>
            <p
                data-vault-irreversible-warning
                className="rounded-md border border-amber-500/35 bg-amber-500/5 p-3 text-xs font-medium text-foreground"
            >
                {vaultIrreversibleLossCopy(locale)}
            </p>
            <p className="text-sm text-muted-foreground">
                {t(
                    'Vault keys are created and used only in this browser. The server stores an opaque wrapped envelope and never sees your vault password or recovery secret. If you lose both, encrypted files cannot be recovered.',
                    'کلیدهای Vault فقط در همین مرورگر ساخته و استفاده می‌شوند. سرور فقط یک پوشش رمزشده را نگه می‌دارد و هرگز رمز Vault یا راز بازیابی را نمی‌بیند. اگر هر دو را از دست بدهید، فایل‌های رمزنگاری‌شده قابل بازیابی نیستند.',
                )}
            </p>
            {error && (
                <p role="alert" className="rounded-md border border-destructive/50 p-3 text-sm text-destructive">
                    {error}
                </p>
            )}
            {message && (
                <p role="status" className="rounded-md border bg-muted/50 p-3 text-sm">
                    {message}
                </p>
            )}
            {loading && <p className="text-sm text-muted-foreground">{t('Loading…', 'در حال بارگذاری…')}</p>}
            {!loading && vaults.length === 0 && (
                <p className="text-sm text-muted-foreground">
                    {t(
                        'No authorized Telegram connection or Managed Telegram drive yet. Connect one under Storage Network or Telegram connections first.',
                        'هنوز اتصال تلگرام تأییدشده یا درایو مدیریت‌شده‌ای وجود ندارد. ابتدا از بخش شبکه ذخیره‌سازی یا اتصال‌های تلگرام یکی اضافه کنید.',
                    )}
                </p>
            )}
            <ul className="space-y-3">
                {vaults.map((vault) => {
                    const context = contextFor(vault);
                    const key = vaultKey(vault);
                    const endpoint = vaultEndpoint(vault);
                    const isManaged = vaultScope(vault) === 'managed_drive';
                    const unlockedKey = getVaultKey(context);
                    const unlocked = unlockedKey !== null;
                    const open = activeId === key;
                    const invalidNewPassword = newPassword.length > 0 && newPassword.length < 12;
                    return (
                        <li key={key} data-vault-card={key} className="space-y-3 rounded-lg border p-4">
                            <div className="flex flex-wrap items-center justify-between gap-2">
                                <div className="flex flex-wrap items-center gap-2">
                                    <span className="text-sm font-medium">{vault.label}</span>
                                    <Badge variant="outline">{scopeLabel(vault)}</Badge>
                                    {isManaged && vault.drive_state === 'permission_lost' && (
                                        <Badge variant="destructive">{t('Permission lost', 'دسترسی قطع شده')}</Badge>
                                    )}
                                </div>
                                <Badge variant={vault.envelope ? (unlocked ? 'secondary' : 'outline') : 'outline'}>
                                    {!vault.envelope
                                        ? t('No vault', 'بدون Vault')
                                        : unlocked
                                          ? t('Unlocked', 'باز')
                                          : t('Locked', 'قفل')}
                                </Badge>
                            </div>
                            {vault.envelope === null && (
                                <form
                                    className="max-w-sm space-y-3"
                                    onSubmit={(event) => {
                                        event.preventDefault();
                                        void run(async () => {
                                            const created = await createVault(password, context);
                                            await mutate(endpoint, 'POST', created.envelope);
                                            downloadRecoveryKit({
                                                format: 'roxifile-recovery-v1',
                                                userId: context.userId,
                                                connectionId: context.connectionId,
                                                ...(isManaged ? { scope: 'managed_drive' as const } : {}),
                                                recoverySecret: created.recoverySecret,
                                                envelope: created.envelope,
                                            });
                                            rememberVaultKey(context, created.key);
                                            setMessage(
                                                t(
                                                    'Vault created and unlocked. Store the downloaded recovery kit somewhere safe.',
                                                    'Vault ساخته و باز شد. فایل کیت بازیابی دانلودشده را در جای امن نگه دارید.',
                                                ),
                                            );
                                            await load();
                                        });
                                    }}
                                >
                                    <AccountField
                                        id={`vault-create-${key}`}
                                        label={t(
                                            'New vault password (12+ characters)',
                                            'رمز Vault جدید (حداقل ۱۲ نویسه)',
                                        )}
                                        name="vault_password"
                                        type="password"
                                        autoComplete="new-password"
                                        value={password}
                                        onChange={(event) => setPassword(event.target.value)}
                                        required
                                    />
                                    <Button type="submit" disabled={busy || password.length < 12}>
                                        <ShieldCheck className="size-4" />
                                        {t('Create vault', 'ساخت Vault')}
                                    </Button>
                                </form>
                            )}
                            {vault.envelope !== null && !unlocked && (
                                <form
                                    className="max-w-sm space-y-3"
                                    onSubmit={(event) => {
                                        event.preventDefault();
                                        void run(async () => {
                                            rememberVaultKey(
                                                context,
                                                await unlockVault(vault.envelope!, password, context),
                                            );
                                            setMessage(t('Vault unlocked in this tab.', 'Vault در این برگه باز شد.'));
                                        });
                                    }}
                                >
                                    <AccountField
                                        id={`vault-unlock-${key}`}
                                        label={t('Vault password', 'رمز Vault')}
                                        name="vault_password"
                                        type="password"
                                        autoComplete="current-password"
                                        value={password}
                                        onChange={(event) => setPassword(event.target.value)}
                                        required
                                    />
                                    <div className="flex flex-wrap gap-2">
                                        <Button type="submit" disabled={busy || password.length === 0}>
                                            <LockOpen className="size-4" />
                                            {t('Unlock', 'باز کردن')}
                                        </Button>
                                        <label className="inline-flex cursor-pointer items-center gap-2 rounded-md border px-3 py-2 text-sm">
                                            {t('Unlock with recovery kit', 'باز کردن با کیت بازیابی')}
                                            <input
                                                type="file"
                                                accept="application/json"
                                                className="sr-only"
                                                onChange={(event) => {
                                                    const file = event.target.files?.[0];
                                                    event.target.value = '';
                                                    if (!file) return;
                                                    void run(async () => {
                                                        const secret = readRecoveryKit(await file.text(), context);
                                                        rememberVaultKey(
                                                            context,
                                                            await unlockVault(vault.envelope!, secret, context, true),
                                                        );
                                                        setMessage(
                                                            t(
                                                                'Vault unlocked with recovery kit.',
                                                                'Vault با کیت بازیابی باز شد.',
                                                            ),
                                                        );
                                                    });
                                                }}
                                            />
                                        </label>
                                    </div>
                                </form>
                            )}
                            {vault.envelope !== null && unlocked && unlockedKey && (
                                <div className="space-y-3">
                                    <div className="flex flex-wrap gap-2">
                                        <Button variant="outline" onClick={() => lockVault(context)}>
                                            <Lock className="size-4" />
                                            {t('Lock now', 'قفل کردن')}
                                        </Button>
                                        <Button variant="outline" onClick={() => setActiveId(open ? null : key)}>
                                            {t('Change password / new recovery kit', 'تغییر رمز / کیت بازیابی جدید')}
                                        </Button>
                                    </div>
                                    <div
                                        data-vault-workbench={key}
                                        className="space-y-2 rounded-md border border-border/75 bg-muted/30 p-3"
                                    >
                                        <div className="flex items-center gap-2 text-xs font-medium">
                                            <FileLock2 className="size-3.5 text-muted-foreground" aria-hidden="true" />
                                            {t(
                                                'Local browser encryption (.roxif / ROXIF001, max 64 MiB)',
                                                'رمزنگاری محلی مرورگر (‎.roxif / ROXIF001، حداکثر ۶۴ مگابایت)',
                                            )}
                                        </div>
                                        <p className="text-xs text-muted-foreground">
                                            {t(
                                                'Files are encrypted or decrypted strictly in this browser. Plaintext and vault keys never leave your device.',
                                                'فایل‌ها صرفاً داخل همین مرورگر رمزنگاری یا رمزگشایی می‌شوند. متن اصلی و کلید Vault هرگز دستگاه شما را ترک نمی‌کنند.',
                                            )}
                                        </p>
                                        <div className="flex flex-wrap gap-2">
                                            <label className="inline-flex cursor-pointer items-center gap-2 rounded-md border bg-background px-3 py-1.5 text-xs font-medium">
                                                <FileLock2 className="size-3.5" aria-hidden="true" />
                                                {t('Encrypt file locally (.roxif)', 'رمزنگاری محلی فایل (‎.roxif)')}
                                                <input
                                                    type="file"
                                                    disabled={busy}
                                                    className="sr-only"
                                                    onChange={(event) => {
                                                        const file = event.target.files?.[0];
                                                        event.target.value = '';
                                                        if (!file) return;
                                                        void run(async () => {
                                                            if (file.size > MAX_LOCAL_CRYPTO_BYTES) {
                                                                throw new Error(
                                                                    t(
                                                                        'File exceeds the 64 MiB browser workbench limit.',
                                                                        'حجم فایل از سقف ۶۴ مگابایت ابزار محلی مرورگر بیشتر است.',
                                                                    ),
                                                                );
                                                            }
                                                            const plain = new Uint8Array(await file.arrayBuffer());
                                                            const sealed = await encryptContents(
                                                                plain,
                                                                unlockedKey,
                                                                context,
                                                            );
                                                            const outName = `${file.name}.roxif`;
                                                            downloadBlob(
                                                                new Blob([sealed.ciphertext], { type: ROXIF001_MIME }),
                                                                outName,
                                                            );
                                                            setLastDigest({
                                                                key,
                                                                sha256: sealed.expectedSha256,
                                                                filename: outName,
                                                            });
                                                            setMessage(
                                                                t(
                                                                    `Encrypted ${file.name} locally to ${outName}.`,
                                                                    `فایل ${file.name} به‌صورت محلی به ${outName} رمزنگاری شد.`,
                                                                ),
                                                            );
                                                        });
                                                    }}
                                                />
                                            </label>
                                            <label className="inline-flex cursor-pointer items-center gap-2 rounded-md border bg-background px-3 py-1.5 text-xs font-medium">
                                                <LockOpen className="size-3.5" aria-hidden="true" />
                                                {t('Decrypt .roxif locally', 'رمزگشایی محلی ‎.roxif')}
                                                <input
                                                    type="file"
                                                    accept=".roxif,application/x-roxifile-encrypted,application/octet-stream"
                                                    disabled={busy}
                                                    className="sr-only"
                                                    onChange={(event) => {
                                                        const file = event.target.files?.[0];
                                                        event.target.value = '';
                                                        if (!file) return;
                                                        void run(async () => {
                                                            if (file.size > MAX_LOCAL_CRYPTO_BYTES + 16_384) {
                                                                throw new Error(
                                                                    t(
                                                                        'File exceeds the 64 MiB browser workbench limit.',
                                                                        'حجم فایل از سقف ۶۴ مگابایت ابزار محلی مرورگر بیشتر است.',
                                                                    ),
                                                                );
                                                            }
                                                            const cipher = new Uint8Array(await file.arrayBuffer());
                                                            const plain = await decryptContents(
                                                                cipher,
                                                                unlockedKey,
                                                                context,
                                                            );
                                                            const outName = decryptedFilename(file.name);
                                                            downloadBlob(
                                                                new Blob([plain], { type: 'application/octet-stream' }),
                                                                outName,
                                                            );
                                                            setMessage(
                                                                t(
                                                                    `Decrypted ${file.name} locally to ${outName}.`,
                                                                    `فایل ${file.name} به‌صورت محلی به ${outName} رمزگشایی شد.`,
                                                                ),
                                                            );
                                                        });
                                                    }}
                                                />
                                            </label>
                                        </div>
                                        {lastDigest && lastDigest.key === key && (
                                            <p className="font-mono text-[11px] break-all text-muted-foreground">
                                                {lastDigest.filename} · SHA-256: {lastDigest.sha256}
                                            </p>
                                        )}
                                    </div>
                                    {open && (
                                        <form
                                            className="max-w-sm space-y-3"
                                            onSubmit={(event) => {
                                                event.preventDefault();
                                                void run(async () => {
                                                    const envelope = vault.envelope!;
                                                    const changed = newPassword
                                                        ? await changeVaultPassword(
                                                              envelope,
                                                              password,
                                                              newPassword,
                                                              context,
                                                          )
                                                        : envelope;
                                                    const nextCredential = newPassword || password;
                                                    const kit = await createRecoveryKit(
                                                        changed,
                                                        nextCredential,
                                                        context,
                                                    );
                                                    await putEnvelope(endpoint, kit.envelope);
                                                    downloadRecoveryKit(kit);
                                                    setActiveId(null);
                                                    setMessage(
                                                        t(
                                                            'Vault updated. Previous recovery kits no longer work; keep the new one safe.',
                                                            'Vault به‌روزرسانی شد. کیت‌های بازیابی قبلی دیگر کار نمی‌کنند؛ کیت جدید را امن نگه دارید.',
                                                        ),
                                                    );
                                                    await load();
                                                });
                                            }}
                                        >
                                            <AccountField
                                                id={`vault-current-${key}`}
                                                label={t('Current vault password', 'رمز فعلی Vault')}
                                                name="vault_current"
                                                type="password"
                                                autoComplete="current-password"
                                                value={password}
                                                onChange={(event) => setPassword(event.target.value)}
                                                required
                                            />
                                            <AccountField
                                                id={`vault-new-${key}`}
                                                label={t(
                                                    'New password (optional, 12+ characters)',
                                                    'رمز جدید (اختیاری، حداقل ۱۲ نویسه)',
                                                )}
                                                name="vault_new"
                                                type="password"
                                                autoComplete="new-password"
                                                value={newPassword}
                                                onChange={(event) => setNewPassword(event.target.value)}
                                            />
                                            <Button
                                                type="submit"
                                                disabled={busy || password.length === 0 || invalidNewPassword}
                                            >
                                                <Download className="size-4" />
                                                {t('Save and download recovery kit', 'ذخیره و دانلود کیت بازیابی')}
                                            </Button>
                                        </form>
                                    )}
                                </div>
                            )}
                        </li>
                    );
                })}
            </ul>
        </div>
    );
}
