import { router } from '@inertiajs/react';
import { Fingerprint, KeyRound, Trash2 } from 'lucide-react';
import { useEffect, useState } from 'react';
import { useAccountText } from '@/components/account/AccountFields';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { errorLabel, json, mutate } from '@/lib/catalog-ui';
import { useLocale } from '@/lib/ui-preferences';

type PasskeySummary = {
    id: string;
    label: string;
    credential_id: string;
    sign_count: number;
    transports: string[];
    last_used_at_unix: string | null;
    created_at_unix: string;
};

type RegistrationOptionsResponse = {
    challenge: string;
    rp: { name: string };
    user: { id: string; name: string; display_name: string };
    pub_key_cred_params: Array<{ type: 'public-key'; alg: number }>;
    exclude_credentials: Array<{ type: 'public-key'; id: string }>;
};

type AuthOptionsResponse = {
    challenge: string;
    allow_credentials: Array<{ type: 'public-key'; id: string }>;
};

function base64UrlToBytes(b64u: string): Uint8Array<ArrayBuffer> {
    const padded = b64u.replace(/-/g, '+').replace(/_/g, '/') + '==='.slice((b64u.length + 3) % 4);
    const bin = atob(padded);
    const out = new Uint8Array(new ArrayBuffer(bin.length));
    for (let i = 0; i < bin.length; i += 1) {
        out[i] = bin.charCodeAt(i);
    }
    return out;
}

function bytesToBase64Url(buf: ArrayBuffer | Uint8Array): string {
    const bytes = buf instanceof Uint8Array ? buf : new Uint8Array(buf);
    let bin = '';
    for (const b of bytes) {
        bin += String.fromCharCode(b);
    }
    return btoa(bin).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
}

export function PasskeysSection({ onPendingChange }: { onPendingChange?: (pending: boolean) => void }) {
    const t = useAccountText();
    const locale = useLocale();
    const [items, setItems] = useState<PasskeySummary[]>([]);
    const [label, setLabel] = useState('');
    const [password, setPassword] = useState('');
    const [deletePassword, setDeletePassword] = useState('');
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState<string | null>(null);
    const [notice, setNotice] = useState<string | null>(null);

    const webauthnAvailable = typeof window !== 'undefined' && typeof navigator?.credentials?.create === 'function';

    async function refresh() {
        try {
            const res = await json<{ data: PasskeySummary[] }>('/account/passkeys');
            setItems(res.data);
        } catch (err) {
            setError(errorLabel(err, locale));
        }
    }

    useEffect(() => {
        void refresh();
    }, []);

    function markBusy(value: boolean) {
        setBusy(value);
        onPendingChange?.(value);
    }

    async function handleRegister(event: React.FormEvent) {
        event.preventDefault();
        if (!webauthnAvailable) {
            setError(
                t(
                    'WebAuthn / Passkeys are unavailable in this browser context.',
                    'مرورگر شما در این محیط از Passkey پشتیبانی نمی‌کند.',
                ),
            );
            return;
        }
        setError(null);
        setNotice(null);
        markBusy(true);
        try {
            const opts = await mutate<RegistrationOptionsResponse>('/account/passkeys/register/options', 'POST', {
                current_password: password,
            });
            const created = (await navigator.credentials.create({
                publicKey: {
                    challenge: base64UrlToBytes(opts.challenge),
                    rp: opts.rp,
                    user: {
                        id: base64UrlToBytes(opts.user.id),
                        name: opts.user.name,
                        displayName: opts.user.display_name,
                    },
                    pubKeyCredParams: opts.pub_key_cred_params,
                    excludeCredentials: opts.exclude_credentials.map((cred) => ({
                        type: cred.type,
                        id: base64UrlToBytes(cred.id),
                    })),
                    authenticatorSelection: { residentKey: 'preferred', userVerification: 'preferred' },
                    timeout: 60000,
                },
            })) as PublicKeyCredential | null;

            if (!created) {
                throw new Error('Passkey registration was cancelled.');
            }
            const response = created.response as AuthenticatorAttestationResponse;
            const pubKeySpki = response.getPublicKey?.();
            if (!pubKeySpki) {
                throw new Error('Authenticator did not return an ECDSA P-256 public key.');
            }

            await mutate('/account/passkeys/register', 'POST', {
                label: label.trim() || 'Passkey',
                challenge: opts.challenge,
                credential_id: bytesToBase64Url(created.rawId),
                public_key_spki_b64: bytesToBase64Url(pubKeySpki),
                client_data_b64: bytesToBase64Url(response.clientDataJSON),
                transports: response.getTransports?.() ?? [],
            });
            setLabel('');
            setPassword('');
            setNotice(t('Passkey registered.', 'کلید عبور (Passkey) ثبت شد.'));
            await refresh();
        } catch (err) {
            setPassword('');
            setError(errorLabel(err, locale));
        } finally {
            markBusy(false);
        }
    }

    async function handleDelete(id: string) {
        if (!deletePassword) {
            setError(
                t('Enter your current password to remove a passkey.', 'برای حذف Passkey رمز عبور فعلی را وارد کنید.'),
            );
            return;
        }
        setError(null);
        setNotice(null);
        markBusy(true);
        try {
            await mutate(`/account/passkeys/${id}`, 'DELETE', { current_password: deletePassword });
            setDeletePassword('');
            setNotice(t('Passkey removed.', 'Passkey حذف شد.'));
            await refresh();
        } catch (err) {
            setDeletePassword('');
            setError(errorLabel(err, locale));
        } finally {
            markBusy(false);
        }
    }

    return (
        <div className="space-y-4 border-t pt-4">
            <div className="flex flex-wrap items-center gap-2 text-sm">
                <Fingerprint className="size-4 text-muted-foreground" aria-hidden="true" />
                <span className="font-medium">
                    {t('Passkeys (WebAuthn ES256)', 'کلیدهای عبور (Passkeys / WebAuthn)')}
                </span>
                <Badge variant="outline">{items.length}</Badge>
            </div>

            {error && (
                <p role="alert" className="text-sm text-danger-text">
                    {error}
                </p>
            )}
            {notice && (
                <p role="status" className="text-sm text-muted-foreground">
                    {notice}
                </p>
            )}

            <form onSubmit={handleRegister} className="grid max-w-lg gap-3 sm:grid-cols-2">
                <div className="space-y-1.5">
                    <Label htmlFor="passkey-label" className="text-xs">
                        {t('Passkey label', 'نام کلید عبور')}
                    </Label>
                    <Input
                        id="passkey-label"
                        value={label}
                        onChange={(e) => setLabel(e.target.value)}
                        placeholder={t('Work Laptop / Pixel', 'مثلاً لپتاپ یا گوشی')}
                        maxLength={100}
                        required
                    />
                </div>
                <div className="space-y-1.5">
                    <Label htmlFor="passkey-password" className="text-xs">
                        {t('Current password', 'رمز عبور فعلی')}
                    </Label>
                    <Input
                        id="passkey-password"
                        type="password"
                        autoComplete="current-password"
                        value={password}
                        onChange={(e) => setPassword(e.target.value)}
                        required
                    />
                </div>
                <div className="sm:col-span-2">
                    <Button type="submit" disabled={busy || !webauthnAvailable}>
                        <KeyRound className="size-4" aria-hidden="true" />
                        {t('Register passkey', 'ثبت Passkey جدید')}
                    </Button>
                </div>
            </form>

            {items.length > 0 && (
                <div className="space-y-2">
                    <div className="max-w-xs space-y-1">
                        <Label htmlFor="passkey-delete-password" className="text-xs">
                            {t('Password required to remove passkeys', 'رمز عبور فعلی برای حذف Passkey')}
                        </Label>
                        <Input
                            id="passkey-delete-password"
                            type="password"
                            autoComplete="current-password"
                            value={deletePassword}
                            onChange={(e) => setDeletePassword(e.target.value)}
                        />
                    </div>
                    <ul className="divide-y rounded-md border">
                        {items.map((pk) => (
                            <li key={pk.id} className="flex flex-wrap items-center justify-between gap-2 p-2.5 text-xs">
                                <div className="space-y-0.5">
                                    <span className="font-medium">{pk.label}</span>
                                    <p dir="ltr" className="font-mono text-muted-foreground">
                                        {pk.credential_id.slice(0, 18)}… · counter {pk.sign_count}
                                    </p>
                                </div>
                                <Button
                                    type="button"
                                    size="sm"
                                    variant="ghost"
                                    disabled={busy}
                                    onClick={() => handleDelete(pk.id)}
                                    aria-label={t('Remove passkey', 'حذف Passkey')}
                                >
                                    <Trash2 className="size-3.5" aria-hidden="true" />
                                </Button>
                            </li>
                        ))}
                    </ul>
                </div>
            )}
        </div>
    );
}

export function PasskeyLoginButton({ email }: { email?: string }) {
    const t = useAccountText();
    const locale = useLocale();
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState<string | null>(null);

    if (typeof window !== 'undefined' && typeof navigator?.credentials?.get !== 'function') {
        return null;
    }

    async function handlePasskeySignIn() {
        setError(null);
        setBusy(true);
        try {
            const opts = await mutate<AuthOptionsResponse>('/auth/passkey/options', 'POST', {
                email: email?.trim() || null,
            });
            const credential = (await navigator.credentials.get({
                publicKey: {
                    challenge: base64UrlToBytes(opts.challenge),
                    allowCredentials: opts.allow_credentials.map((cred) => ({
                        type: cred.type,
                        id: base64UrlToBytes(cred.id),
                    })),
                    userVerification: 'preferred',
                    timeout: 60000,
                },
            })) as PublicKeyCredential | null;

            if (!credential) {
                throw new Error('Passkey sign-in cancelled.');
            }
            const response = credential.response as AuthenticatorAssertionResponse;
            const res = await mutate<{ authenticated: boolean; redirect?: string }>('/auth/passkey/verify', 'POST', {
                challenge: opts.challenge,
                credential_id: bytesToBase64Url(credential.rawId),
                client_data_b64: bytesToBase64Url(response.clientDataJSON),
                authenticator_data_b64: bytesToBase64Url(response.authenticatorData),
                signature_b64: bytesToBase64Url(response.signature),
            });
            router.visit(res.redirect ?? '/files');
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    return (
        <div className="space-y-2">
            <Button
                type="button"
                variant="outline"
                className="h-10 w-full"
                disabled={busy}
                onClick={handlePasskeySignIn}
            >
                <Fingerprint className="size-4" aria-hidden="true" />
                {t('Sign in with a Passkey', 'ورود با Passkey (اثر انگشت / سخت‌افزار)')}
            </Button>
            {error && (
                <p role="alert" className="text-xs text-danger-text">
                    {error}
                </p>
            )}
        </div>
    );
}
