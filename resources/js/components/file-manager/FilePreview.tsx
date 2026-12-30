import { Badge } from '@/components/ui/badge';
import { Button, buttonVariants } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { AppSelect } from '@/components/ui/select';
import { Spinner } from '@/components/ui/spinner';
import { Link } from '@inertiajs/react';
import { Download, LockKeyhole, Play, RefreshCw } from 'lucide-react';
import { lazy, Suspense, useEffect, useRef, useState } from 'react';
import CatalogIcon from './CatalogIcon';
import { parseByteCount } from '../../lib/byte-units';
import { storageSize } from '../../lib/storage-usage';
import { watchPlayback } from '../../lib/playback-feedback';
const PdfPreview = lazy(() => import('./PdfPreview'));
const DocumentPreview = lazy(() => import('./DocumentPreview'));
import { errorLabel, json, mutate, type DownloadStatus, type FileEntry, type Locale } from '../../lib/catalog-ui';
import {
    MAX_BROWSER_E2EE_UPLOAD_BYTES,
    decryptedFilename,
    isEncryptedCatalogEntry,
} from '../../lib/protected-transfer';
import {
    decryptContents,
    peekRoxif001Header,
    unlockVault,
    type VaultContext,
    type VaultEnvelope,
    type VaultScope,
} from '../../lib/roxif001-crypto';
import { getVaultKey, rememberVaultKey } from '../../lib/vault-session';

const button = buttonVariants({ variant: 'outline', size: 'sm' });
type Kind = 'image' | 'audio' | 'video' | 'pdf' | 'text' | 'document' | 'encrypted' | 'unsupported';
type PreviewVaultSummary = {
    scope?: VaultScope;
    connection_id: string;
    drive_id?: string;
    label: string;
    envelope: VaultEnvelope | null;
};
function kind(file: FileEntry): Kind {
    const size = BigInt(file.size_bytes);
    const mime = file.mime_type;
    if (isEncryptedCatalogEntry(file))
        return size <= BigInt(MAX_BROWSER_E2EE_UPLOAD_BYTES) ? 'encrypted' : 'unsupported';
    if (['image/png', 'image/jpeg', 'image/gif', 'image/webp', 'image/avif'].includes(mime))
        return size <= 32n * 1024n * 1024n ? 'image' : 'unsupported';
    if (mime === 'application/pdf') return size <= 32n * 1024n * 1024n ? 'pdf' : 'unsupported';
    if (['audio/mpeg', 'audio/flac', 'audio/wav', 'application/ogg'].includes(mime)) return 'audio';
    if (mime === 'application/mp4') return 'video';
    if (
        mime === 'application/zip' &&
        ['docx', 'odt', 'xlsx', 'ods', 'pptx', 'odp'].includes(file.extension ?? '') &&
        size <= 8n * 1024n * 1024n
    )
        return 'document';
    return size <= 1024n * 1024n && ['application/octet-stream', 'text/plain'].includes(mime) ? 'text' : 'unsupported';
}

function sniffDecryptedMime(bytes: Uint8Array, name: string): string {
    if (bytes.byteLength >= 8 && bytes[0] === 0x89 && bytes[1] === 0x50 && bytes[2] === 0x4e && bytes[3] === 0x47)
        return 'image/png';
    if (bytes.byteLength >= 3 && bytes[0] === 0xff && bytes[1] === 0xd8 && bytes[2] === 0xff) return 'image/jpeg';
    if (bytes.byteLength >= 4 && bytes[0] === 0x25 && bytes[1] === 0x50 && bytes[2] === 0x44 && bytes[3] === 0x46)
        return 'application/pdf';
    if (bytes.byteLength >= 4 && bytes[0] === 0x47 && bytes[1] === 0x49 && bytes[2] === 0x46) return 'image/gif';
    const lower = name.toLowerCase();
    if (lower.endsWith('.txt') || lower.endsWith('.md') || lower.endsWith('.json') || lower.endsWith('.csv'))
        return 'text/plain';
    if (lower.endsWith('.webp')) return 'image/webp';
    if (lower.endsWith('.mp3')) return 'audio/mpeg';
    if (lower.endsWith('.wav')) return 'audio/wav';
    if (lower.endsWith('.mp4')) return 'video/mp4';
    return 'application/octet-stream';
}

function safeHumanSize(raw: string): string | null {
    try {
        return storageSize(parseByteCount(raw));
    } catch {
        return null;
    }
}

function statusBadgeClass(state: DownloadStatus['state']): string {
    switch (state) {
        case 'local':
        case 'ready':
            return 'border-emerald-500/35 bg-emerald-500/12 text-emerald-700 dark:text-emerald-300';
        case 'queued':
        case 'retry_waiting':
            return 'border-amber-500/35 bg-amber-500/12 text-amber-700 dark:text-amber-300';
        case 'failed':
        case 'removing':
            return 'border-destructive/35 bg-destructive/12 text-danger-text';
        default:
            return 'border-border/80 bg-muted/50 text-muted-foreground';
    }
}

function statusProgressPercent(status: DownloadStatus): number | null {
    try {
        const total = parseByteCount(status.total_bytes);
        const confirmed = parseByteCount(status.confirmed_bytes);
        if (total <= 0n || confirmed >= total) return null;
        return Number((confirmed * 100n) / total);
    } catch {
        return null;
    }
}

export default function FilePreview({
    file,
    ownerId,
    locale,
    busy,
    onBusy,
    onClose,
    onPlayInPlayer,
}: {
    file: FileEntry;
    ownerId?: string | null;
    locale: Locale;
    busy: boolean;
    onBusy: (busy: boolean) => void;
    onClose: () => void;
    onPlayInPlayer?: () => void;
}) {
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const mode = kind(file);
    const base = '/files/' + file.id;
    const pin = file.current_version === undefined ? '' : '?version=' + file.current_version;
    const [status, setStatus] = useState<DownloadStatus | null>(null);
    const [error, setError] = useState('');
    const [loading, setLoading] = useState(mode !== 'unsupported');
    const [checking, setChecking] = useState(false);
    const [text, setText] = useState<string | null>(null);
    const [ready, setReady] = useState(false);
    const [musicAware, setMusicAware] = useState(false);
    const [encryptedBytes, setEncryptedBytes] = useState<Uint8Array | null>(null);
    const [encryptedVaultCandidates, setEncryptedVaultCandidates] = useState<
        Array<{ vault: PreviewVaultSummary; context: VaultContext }>
    >([]);
    const [selectedVaultKey, setSelectedVaultKey] = useState('');
    const [vaultPassword, setVaultPassword] = useState('');
    const [unlocking, setUnlocking] = useState(false);
    const [decryptedUrl, setDecryptedUrl] = useState<string | null>(null);
    const [decryptedMime, setDecryptedMime] = useState('');
    const [decryptedSize, setDecryptedSize] = useState(0);
    const [decryptedName] = useState(() => decryptedFilename(file.name));
    const audio = useRef<HTMLAudioElement>(null);
    const [reload, setReload] = useState(0);
    const locked = useRef(false);
    const mounted = useRef(true);
    const available = status?.state === 'local' || status?.state === 'ready';
    useEffect(() => {
        mounted.current = true;
        return () => {
            mounted.current = false;
        };
    }, []);
    useEffect(() => {
        return () => {
            if (decryptedUrl) URL.revokeObjectURL(decryptedUrl);
        };
    }, [decryptedUrl]);
    async function tryDecrypt(
        ciphertext: Uint8Array,
        candidates: Array<{ vault: PreviewVaultSummary; context: VaultContext }>,
    ): Promise<boolean> {
        for (const candidate of candidates) {
            const key = getVaultKey(candidate.context);
            if (!key) continue;
            try {
                const plain = await decryptContents(ciphertext, key, candidate.context);
                if (!mounted.current) return true;
                const mime = sniffDecryptedMime(plain, decryptedName);
                setDecryptedSize(plain.byteLength);
                setDecryptedMime(mime);
                if (mime === 'text/plain' && plain.byteLength <= 1024 * 1024) {
                    setText(new TextDecoder('utf-8', { fatal: false }).decode(plain));
                } else {
                    setText(null);
                }
                const blobUrl = URL.createObjectURL(new Blob([plain], { type: mime }));
                setDecryptedUrl((prev) => {
                    if (prev) URL.revokeObjectURL(prev);
                    return blobUrl;
                });
                setReady(true);
                setError('');
                return true;
            } catch {
                /* Try next matching scope/vault candidate. */
            }
        }
        return false;
    }
    useEffect(() => {
        if (mode === 'unsupported') return;
        const c = new AbortController();
        setLoading(true);
        setError('');
        setStatus(null);
        setReady(false);
        setMusicAware(false);
        setText(null);
        void json<DownloadStatus>(base + '/download-status' + pin, { signal: c.signal })
            .then((s) => {
                if (!c.signal.aborted) setStatus(s);
            })
            .catch((e: unknown) => {
                if (!c.signal.aborted) setError(errorLabel(e, locale));
            })
            .finally(() => {
                if (!c.signal.aborted) setLoading(false);
            });
        return () => c.abort();
    }, [base, pin, mode, reload, locale]);
    useEffect(() => {
        if (!status || !['queued', 'retry_waiting', 'removing'].includes(status.state) || busy) return;
        const c = new AbortController();
        const timer = window.setTimeout(() => {
            void json<DownloadStatus>(base + '/download-status' + pin, { signal: c.signal })
                .then((s) => {
                    if (!c.signal.aborted) setStatus(s);
                })
                .catch((e: unknown) => {
                    if (!c.signal.aborted) setError(errorLabel(e, locale));
                });
        }, 2000);
        return () => {
            c.abort();
            window.clearTimeout(timer);
        };
    }, [base, pin, status, busy, locale]);
    useEffect(() => {
        if (!available || mode === 'unsupported') return;
        const c = new AbortController();
        setChecking(true);
        setError('');
        setReady(false);
        setText(null);
        const load = async () => {
            if (mode === 'encrypted') {
                const res = await fetch(base + '/download' + pin, {
                    method: 'GET',
                    credentials: 'same-origin',
                    signal: c.signal,
                    headers: { Accept: '*/*' },
                });
                if (!res.ok) throw new Error('Encrypted source unavailable');
                const bytes = new Uint8Array(await res.arrayBuffer());
                if (c.signal.aborted) return;
                const headerInfo = peekRoxif001Header(bytes.subarray(0, 64));
                const vaultRes = await json<{ data: PreviewVaultSummary[] }>('/protection/vaults', {
                    signal: c.signal,
                });
                const uid = ownerId ? Number(ownerId) : NaN;
                const candidates: Array<{ vault: PreviewVaultSummary; context: VaultContext }> = [];
                if (Number.isSafeInteger(uid) && uid > 0) {
                    for (const v of vaultRes.data ?? []) {
                        if (!v.envelope) continue;
                        const scope: VaultScope = v.scope === 'managed_drive' ? 'managed_drive' : 'connection';
                        const idNum = Number(
                            scope === 'managed_drive' ? (v.drive_id ?? v.connection_id) : v.connection_id,
                        );
                        if (idNum === headerInfo.connectionId) {
                            candidates.push({
                                vault: v,
                                context: {
                                    userId: uid,
                                    connectionId: idNum,
                                    ...(scope === 'managed_drive' ? { scope: 'managed_drive' as const } : {}),
                                },
                            });
                        }
                    }
                }
                if (c.signal.aborted) return;
                setEncryptedBytes(bytes);
                setEncryptedVaultCandidates(candidates);
                if (candidates[0]) {
                    const firstScope = candidates[0].context.scope ?? 'connection';
                    setSelectedVaultKey(`${firstScope}:${candidates[0].context.connectionId}`);
                }
                const opened = await tryDecrypt(bytes, candidates);
                if (!opened && !c.signal.aborted && candidates.length === 0) {
                    setError(
                        t(
                            'No matching Private Vault was found for this encrypted file.',
                            'Vault خصوصی منطبق با این فایل رمزنگاری‌شده یافت نشد.',
                        ),
                    );
                }
                return;
            }
            if (mode === 'text') {
                const result = await json<{ text: string }>(base + '/preview-text' + pin, { signal: c.signal });
                if (!c.signal.aborted) {
                    setText(result.text);
                    setReady(true);
                }
            } else {
                const r = await fetch(base + (mode === 'document' ? '/download' : '/preview') + pin, {
                    method: 'HEAD',
                    credentials: 'same-origin',
                    signal: c.signal,
                    headers: { Accept: '*/*' },
                });
                const mime = r.headers.get('content-type')?.split(';')[0];
                const expected =
                    mode === 'document'
                        ? 'application/octet-stream'
                        : file.mime_type === 'application/mp4'
                          ? 'video/mp4'
                          : file.mime_type;
                if (!r.ok || mime !== expected || r.redirected) throw new Error('Preview unavailable');
                if (!c.signal.aborted) {
                    setMusicAware(mode === 'audio' && r.headers.get('X-Roxi-Music-Aware') === '1');
                    setReady(true);
                }
            }
        };
        void load()
            .catch(() => {
                if (!c.signal.aborted)
                    setError(
                        t(
                            'Preview unavailable. The format, size or verified source may not be supported.',
                            'پیش‌نمایش در دسترس نیست؛ ممکن است نوع، حجم یا منبع تأییدشده پشتیبانی نشود.',
                        ),
                    );
            })
            .finally(() => {
                if (!c.signal.aborted) setChecking(false);
            });
        return () => c.abort();
    }, [available, base, pin, mode, locale, reload, file.mime_type]);
    useEffect(() => {
        if (!musicAware || !ready || !available || mode !== 'audio' || !audio.current) return;
        return watchPlayback(audio.current, (sample, signal) => {
            const token = document.querySelector<HTMLMetaElement>('meta[name="csrf-token"]')?.content;
            if (!token) return Promise.resolve();
            return json<void>(base + '/playback-feedback' + pin, {
                method: 'POST',
                headers: { 'X-CSRF-TOKEN': token, 'Content-Type': 'application/json' },
                body: JSON.stringify(sample),
                signal,
            });
        });
    }, [musicAware, ready, available, mode, base, pin]);
    async function prepare() {
        if (locked.current || busy || loading || checking) return;
        locked.current = true;
        onBusy(true);
        setError('');
        try {
            const s = await mutate<DownloadStatus>(base + '/download-status' + pin, 'POST');
            if (mounted.current) setStatus(s);
        } catch (e: unknown) {
            if (mounted.current) setError(errorLabel(e, locale));
        } finally {
            locked.current = false;
            onBusy(false);
        }
    }
    async function handleUnlockEncrypted(event: React.FormEvent) {
        event.preventDefault();
        if (!encryptedBytes || !vaultPassword) return;
        const chosen =
            encryptedVaultCandidates.find(
                (c) => `${c.context.scope ?? 'connection'}:${c.context.connectionId}` === selectedVaultKey,
            ) ?? encryptedVaultCandidates[0];
        if (!chosen || !chosen.vault.envelope) return;
        setUnlocking(true);
        setError('');
        try {
            const key = await unlockVault(chosen.vault.envelope, vaultPassword, chosen.context);
            rememberVaultKey(chosen.context, key);
            setVaultPassword('');
            const opened = await tryDecrypt(encryptedBytes, [chosen]);
            if (!opened) {
                setError(
                    t(
                        'Decryption failed. The ciphertext may be corrupted or encrypted with a different vault key.',
                        'رمزگشایی انجام نشد. ممکن است فایل مخدوش باشد یا با کلید دیگری رمزنگاری شده باشد.',
                    ),
                );
            }
        } catch {
            setError(t('Incorrect vault password or corrupted file.', 'رمز Vault نادرست است یا فایل مخدوش شده است.'));
        } finally {
            setUnlocking(false);
        }
    }
    const fail = () =>
        setError(
            t(
                'The browser could not decode this media. Download the file or retry when ready.',
                'مرورگر نتوانست رسانه را نمایش دهد. فایل را دانلود کنید یا دوباره تلاش کنید.',
            ),
        );
    const statusLabel = status
        ? {
              local: t('Local', 'محلی'),
              ready: t('Ready', 'آماده'),
              missing: t('Not cached', 'بدون کش'),
              queued: t('Queued', 'در صف'),
              retry_waiting: t('Waiting to retry', 'در انتظار تلاش'),
              paused: t('Paused', 'متوقف'),
              failed: t('Failed', 'ناموفق'),
              removing: t('Removing cache', 'در حال حذف کش'),
          }[status.state]
        : null;
    const humanSize = safeHumanSize(file.size_bytes);
    const progressPercent = status ? statusProgressPercent(status) : null;
    return (
        <div className="space-y-3.5">
            <div className="flex items-start gap-3 rounded-xl border border-border/75 bg-muted/25 p-3">
                <CatalogIcon kind="file" mime={file.mime_type} size="md" encrypted={mode === 'encrypted'} />
                <div className="min-w-0 flex-1 space-y-1">
                    <div className="flex flex-wrap items-start justify-between gap-2">
                        <p dir="auto" className="min-w-0 break-all text-sm font-semibold leading-snug text-foreground">
                            {file.name}
                        </p>
                        {statusLabel && status && (
                            <Badge variant="outline" className={statusBadgeClass(status.state)}>
                                {statusLabel}
                            </Badge>
                        )}
                    </div>
                    <p
                        dir="ltr"
                        className="flex flex-wrap items-center gap-x-2 gap-y-0.5 text-xs text-muted-foreground"
                    >
                        {humanSize && <span className="font-medium text-foreground/85 tabular-nums">{humanSize}</span>}
                        <span className="font-mono tabular-nums">{file.size_bytes} B</span>
                        <span aria-hidden="true">·</span>
                        <span className="truncate">{file.mime_type}</span>
                    </p>
                </div>
            </div>
            {mode === 'unsupported' && (
                <p className="rounded-xl border border-border/70 bg-muted/30 px-3.5 py-2.5 text-sm text-muted-foreground">
                    {t(
                        'This format or size is not supported for preview. Download the original file.',
                        'پیش‌نمایش این نوع یا حجم فایل پشتیبانی نمی‌شود. فایل اصلی را دانلود کنید.',
                    )}
                </p>
            )}
            {error && (
                <p
                    role="alert"
                    className="rounded-lg border border-destructive/35 bg-destructive/10 px-3 py-2 text-sm text-danger-text"
                >
                    {error}
                </p>
            )}
            {(loading || checking) && (
                <p
                    role="status"
                    className="flex items-center gap-2 rounded-lg border border-border/60 bg-muted/25 px-3 py-2 text-sm text-muted-foreground"
                >
                    <Spinner className="size-3.5 shrink-0" aria-hidden="true" />
                    <span>{t('Checking verified source…', 'در حال بررسی منبع تأییدشده…')}</span>
                </p>
            )}
            {statusLabel && status && (
                <div className="space-y-2 rounded-xl border border-border/70 bg-muted/20 px-3 py-2.5">
                    <p role="status" className="flex flex-wrap items-center justify-between gap-2 text-xs">
                        <span className="font-medium text-foreground">{statusLabel}</span>
                        <span dir="ltr" className="font-mono tabular-nums text-muted-foreground">
                            {status.confirmed_bytes} / {status.total_bytes} B
                        </span>
                    </p>
                    {progressPercent !== null && (
                        <div className="h-1.5 w-full overflow-hidden rounded-full bg-muted">
                            <div
                                className="h-full rounded-full bg-primary transition-[width]"
                                style={{ width: `${Math.max(2, Math.min(100, progressPercent))}%` }}
                            />
                        </div>
                    )}
                </div>
            )}
            {!available && status && ['missing', 'failed'].includes(status.state) && (
                <Button type="button" size="sm" disabled={busy || loading || checking} onClick={() => void prepare()}>
                    {t('Prepare preview', 'آماده‌سازی پیش‌نمایش')}
                </Button>
            )}
            {status?.state === 'paused' && (
                <p className="rounded-lg border border-amber-500/30 bg-amber-500/10 px-3 py-2 text-xs text-amber-800 dark:text-amber-200">
                    {t(
                        'Resume the cache from the file manager download controls.',
                        'کش را از کنترل‌های دانلود مدیریت فایل ادامه دهید.',
                    )}
                </p>
            )}
            {mode === 'encrypted' && available && !ready && encryptedBytes && encryptedVaultCandidates.length > 0 && (
                <form
                    data-preview-vault-unlock
                    onSubmit={(e) => void handleUnlockEncrypted(e)}
                    className="space-y-3 rounded-xl border border-emerald-500/35 bg-emerald-500/[0.06] p-3.5"
                >
                    <p className="flex items-center gap-2 text-xs font-medium text-emerald-800 dark:text-emerald-200">
                        <LockKeyhole
                            className="size-4 shrink-0 text-emerald-600 dark:text-emerald-400"
                            aria-hidden="true"
                        />
                        <span>
                            {t(
                                'Unlock your Private Vault to decrypt and preview this file in your browser.',
                                'برای رمزگشایی و پیش‌نمایش این فایل در مرورگر، Vault خصوصی را باز کنید.',
                            )}
                        </span>
                    </p>
                    {encryptedVaultCandidates.length > 1 && (
                        <AppSelect
                            aria-label={t('Select Private Vault', 'انتخاب Vault خصوصی')}
                            value={selectedVaultKey}
                            onValueChange={setSelectedVaultKey}
                            options={encryptedVaultCandidates.map((c) => {
                                const k = `${c.context.scope ?? 'connection'}:${c.context.connectionId}`;
                                return {
                                    value: k,
                                    label: `${c.vault.label} (${
                                        c.context.scope === 'managed_drive'
                                            ? t('Managed', 'مدیریت‌شده')
                                            : t('Personal', 'شخصی')
                                    })`,
                                };
                            })}
                        />
                    )}
                    <div className="flex flex-wrap items-center gap-2">
                        <Input
                            type="password"
                            autoComplete="off"
                            placeholder={t('Vault password', 'رمز Vault')}
                            value={vaultPassword}
                            onChange={(e) => setVaultPassword(e.target.value)}
                            className="h-8 min-w-[160px] flex-1 text-xs"
                        />
                        <Button type="submit" size="sm" disabled={unlocking || !vaultPassword}>
                            {unlocking
                                ? t('Decrypting…', 'در حال رمزگشایی…')
                                : t('Unlock & decrypt', 'باز کردن و رمزگشایی')}
                        </Button>
                        <Link
                            href="/account?section=vault"
                            className="text-xs font-medium text-emerald-700 underline underline-offset-2 dark:text-emerald-300"
                        >
                            {t('Vault settings', 'تنظیمات Vault')}
                        </Link>
                    </div>
                </form>
            )}
            {ready && available && (
                <div className="space-y-2.5">
                    {mode === 'encrypted' && decryptedUrl && (
                        <div className="space-y-2.5 rounded-xl border border-emerald-500/35 bg-emerald-500/[0.04] p-3">
                            <p className="flex flex-wrap items-center justify-between gap-2 text-xs text-muted-foreground">
                                <span className="inline-flex items-center gap-1.5 font-medium text-emerald-700 dark:text-emerald-300">
                                    <LockKeyhole className="size-3.5" aria-hidden="true" />
                                    {t('Decrypted in this browser only', 'فقط در همین مرورگر رمزگشایی شد')} ·{' '}
                                    <bdi>{decryptedName}</bdi> ({decryptedSize} B)
                                </span>
                                <a
                                    data-preview-decrypted-download
                                    className={button}
                                    href={decryptedUrl}
                                    download={decryptedName}
                                >
                                    <Download className="size-3.5" aria-hidden="true" />
                                    {t('Download decrypted file', 'دانلود فایل رمزگشایی‌شده')}
                                </a>
                            </p>
                            {text !== null ? (
                                <pre
                                    dir="auto"
                                    className="max-h-[50vh] overflow-auto whitespace-pre-wrap wrap-anywhere rounded-lg border border-border/60 bg-background p-3 font-mono text-xs leading-relaxed"
                                >
                                    {text}
                                </pre>
                            ) : decryptedMime.startsWith('image/') ? (
                                <div className="rounded-lg bg-zinc-950/95 p-2">
                                    <img
                                        src={decryptedUrl}
                                        alt={decryptedName}
                                        className="mx-auto max-h-[55vh] max-w-full rounded object-contain"
                                    />
                                </div>
                            ) : decryptedMime.startsWith('audio/') ? (
                                <div className="rounded-lg border border-border/60 bg-background p-3">
                                    <audio controls src={decryptedUrl} className="w-full" />
                                </div>
                            ) : decryptedMime === 'video/mp4' ? (
                                <div className="rounded-lg bg-zinc-950/95 p-2">
                                    <video controls src={decryptedUrl} className="max-h-[55vh] w-full rounded" />
                                </div>
                            ) : decryptedMime === 'application/pdf' ? (
                                <Suspense
                                    fallback={
                                        <p
                                            role="status"
                                            className="flex items-center gap-2 text-xs text-muted-foreground"
                                        >
                                            <Spinner className="size-3.5" aria-hidden="true" />
                                            {t('Loading PDF viewer…', 'در حال بارگذاری نمایشگر PDF…')}
                                        </p>
                                    }
                                >
                                    <PdfPreview
                                        key={decryptedUrl}
                                        url={decryptedUrl}
                                        size={String(decryptedSize)}
                                        locale={locale}
                                    />
                                </Suspense>
                            ) : null}
                        </div>
                    )}
                    {mode === 'image' && (
                        <div className="overflow-hidden rounded-xl border border-border/75 bg-zinc-950/95 p-2.5">
                            <img
                                src={base + '/preview' + pin}
                                alt={file.name}
                                className="mx-auto max-h-[60vh] max-w-full rounded object-contain"
                                onError={fail}
                            />
                        </div>
                    )}
                    {mode === 'audio' && (
                        <div className="rounded-xl border border-border/75 bg-muted/25 p-4">
                            <audio
                                ref={audio}
                                controls
                                preload="metadata"
                                src={base + '/preview' + pin}
                                className="w-full"
                                onError={fail}
                            />
                        </div>
                    )}
                    {mode === 'video' && (
                        <div className="overflow-hidden rounded-xl border border-border/75 bg-zinc-950/95 p-2.5">
                            <video
                                controls
                                preload="metadata"
                                src={base + '/preview' + pin}
                                className="max-h-[60vh] w-full rounded"
                                onError={fail}
                            />
                        </div>
                    )}
                    {mode === 'pdf' && (
                        <Suspense
                            fallback={
                                <p role="status" className="flex items-center gap-2 text-xs text-muted-foreground">
                                    <Spinner className="size-3.5" aria-hidden="true" />
                                    {t('Loading PDF viewer…', 'در حال بارگذاری نمایشگر PDF…')}
                                </p>
                            }
                        >
                            <PdfPreview
                                key={base + ':' + reload}
                                url={base + '/preview' + pin}
                                size={file.size_bytes}
                                locale={locale}
                            />
                        </Suspense>
                    )}
                    {mode === 'document' && (
                        <Suspense
                            fallback={
                                <p role="status" className="flex items-center gap-2 text-xs text-muted-foreground">
                                    <Spinner className="size-3.5" aria-hidden="true" />
                                    {t('Loading document viewer…', 'در حال بارگذاری نمایشگر سند…')}
                                </p>
                            }
                        >
                            <DocumentPreview
                                key={base + ':' + reload}
                                url={base + '/download' + pin}
                                size={file.size_bytes}
                                extension={file.extension ?? ''}
                                locale={locale}
                            />
                        </Suspense>
                    )}
                    {mode === 'text' && (
                        <div className="rounded-xl border border-border/75 bg-muted/20 p-3">
                            <pre
                                dir="auto"
                                className="max-h-[55vh] overflow-auto whitespace-pre-wrap wrap-anywhere font-mono text-xs leading-relaxed"
                            >
                                {text}
                            </pre>
                        </div>
                    )}
                </div>
            )}
            <p className="text-[11px] leading-relaxed text-muted-foreground">
                {t(
                    'Preview uses the verified local source or download cache. Preparing it may transfer the full file; closing the dialog does not cancel the cache job.',
                    'پیش‌نمایش از منبع محلی تأییدشده یا کش دانلود استفاده می‌کند؛ آماده‌سازی ممکن است کل فایل را دریافت کند و بستن پنجره کش را لغو نمی‌کند.',
                )}
            </p>
            <div className="flex flex-wrap items-center justify-between gap-2 border-t border-border/60 pt-3">
                <div className="flex flex-wrap items-center gap-2">
                    {mode === 'audio' && available && onPlayInPlayer && (
                        <Button
                            type="button"
                            size="sm"
                            onClick={() => {
                                onPlayInPlayer();
                                onClose();
                            }}
                        >
                            <Play className="size-3.5 fill-current" aria-hidden="true" />
                            {t('Open in Media Player', 'پخش در موزیک‌پلیر')}
                        </Button>
                    )}
                    {mode !== 'unsupported' && (
                        <Button
                            type="button"
                            size="sm"
                            variant="outline"
                            disabled={busy || loading || checking}
                            onClick={() => setReload((n) => n + 1)}
                        >
                            <RefreshCw className="size-3.5" aria-hidden="true" />
                            {t('Retry / refresh', 'تلاش دوباره / تازه‌سازی')}
                        </Button>
                    )}
                    <a className={button} href={base + '/download' + pin} download={file.name}>
                        <Download className="size-3.5" aria-hidden="true" />
                        {t('Download original', 'دانلود فایل اصلی')}
                    </a>
                </div>
                <Button type="button" size="sm" variant="outline" disabled={busy} onClick={onClose}>
                    {t('Close', 'بستن')}
                </Button>
            </div>
        </div>
    );
}
