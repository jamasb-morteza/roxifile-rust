import { Download, Lock, LockOpen, ShieldCheck } from 'lucide-react';
import { useCallback, useEffect, useState, useSyncExternalStore } from 'react';
import { AccountField, useAccountText } from '@/components/account/AccountFields';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { useNavigationGuard } from '@/layouts/navigation-guard';
import { RequestError, errorLabel, json, mutate } from '@/lib/catalog-ui';
import {
    type RecoveryKit,
    type VaultContext,
    type VaultEnvelope,
    changeVaultPassword,
    createRecoveryKit,
    createVault,
    readRecoveryKit,
    unlockVault,
} from '@/lib/roxif001-crypto';
import { useLocale } from '@/lib/ui-preferences';
import { getVaultKey, lockVault, rememberVaultKey, subscribeVaultLock } from '@/lib/vault-session';

type VaultSummary = {
    connection_id: string;
    label: string;
    envelope: VaultEnvelope | null;
    updated_at_unix: string | null;
};

function downloadRecoveryKit(kit: RecoveryKit) {
    const blob = new Blob([JSON.stringify(kit, null, 2)], { type: 'application/json' });
    const href = URL.createObjectURL(blob);
    const link = document.createElement('a');
    link.href = href;
    link.download = `roxifile-recovery-kit-${kit.connectionId}.json`;
    link.click();
    URL.revokeObjectURL(href);
}

async function putEnvelope(connectionId: string, envelope: VaultEnvelope) {
    const token = document.querySelector<HTMLMetaElement>('meta[name="csrf-token"]')?.content;
    if (!token) throw new RequestError(419);
    await json(`/protection/vaults/${connectionId}`, {
        method: 'PUT',
        headers: { 'X-CSRF-TOKEN': token, 'Content-Type': 'application/json' },
        body: JSON.stringify(envelope),
    });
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
    useNavigationGuard(busy);
    useSyncExternalStore(subscribeVaultLock, () =>
        vaults.map((v) => (getVaultKey(contextFor(v)) ? '1' : '0')).join(''),
    );

    function contextFor(vault: VaultSummary): VaultContext {
        return { userId, connectionId: Number(vault.connection_id) };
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
                        'No authorized storage connection yet. Add one under Telegram connections first.',
                        'هنوز اتصال ذخیره‌سازی تأییدشده‌ای وجود ندارد. ابتدا از بخش اتصال‌های تلگرام یکی اضافه کنید.',
                    )}
                </p>
            )}
            <ul className="space-y-3">
                {vaults.map((vault) => {
                    const context = contextFor(vault);
                    const unlocked = getVaultKey(context) !== null;
                    const open = activeId === vault.connection_id;
                    return (
                        <li key={vault.connection_id} className="space-y-3 rounded-lg border p-4">
                            <div className="flex flex-wrap items-center justify-between gap-2">
                                <span className="text-sm font-medium">{vault.label}</span>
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
                                            await mutate(
                                                `/protection/vaults/${vault.connection_id}`,
                                                'POST',
                                                created.envelope,
                                            );
                                            downloadRecoveryKit({
                                                format: 'roxifile-recovery-v1',
                                                ...context,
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
                                        id={`vault-create-${vault.connection_id}`}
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
                                        id={`vault-unlock-${vault.connection_id}`}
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
                            {vault.envelope !== null && unlocked && (
                                <div className="space-y-3">
                                    <div className="flex flex-wrap gap-2">
                                        <Button variant="outline" onClick={() => lockVault(context)}>
                                            <Lock className="size-4" />
                                            {t('Lock now', 'قفل کردن')}
                                        </Button>
                                        <Button
                                            variant="outline"
                                            onClick={() => setActiveId(open ? null : vault.connection_id)}
                                        >
                                            {t('Change password / new recovery kit', 'تغییر رمز / کیت بازیابی جدید')}
                                        </Button>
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
                                                    const kit = await createRecoveryKit(changed, password, context);
                                                    await putEnvelope(vault.connection_id, kit.envelope);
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
                                                id={`vault-current-${vault.connection_id}`}
                                                label={t('Current vault password', 'رمز فعلی Vault')}
                                                name="vault_current"
                                                type="password"
                                                autoComplete="current-password"
                                                value={password}
                                                onChange={(event) => setPassword(event.target.value)}
                                                required
                                            />
                                            <AccountField
                                                id={`vault-new-${vault.connection_id}`}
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
                                            <Button type="submit" disabled={busy || password.length === 0}>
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
