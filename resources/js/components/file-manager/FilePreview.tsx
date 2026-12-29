import { buttonVariants } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Link } from '@inertiajs/react';
import { LockKeyhole, Play } from 'lucide-react';
import { lazy, Suspense, useEffect, useRef, useState } from 'react';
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
    return (
        <div className="space-y-3">
            <p className="break-all font-medium">{file.name}</p>
            <p dir="ltr" className="text-xs text-muted-foreground">
                {file.mime_type} · {file.size_bytes} B
            </p>
            {mode === 'unsupported' && (
                <p className="text-sm">
                    {t(
                        'This format or size is not supported for preview. Download the original file.',
                        'پیش‌نمایش این نوع یا حجم فایل پشتیبانی نمی‌شود. فایل اصلی را دانلود کنید.',
                    )}
                </p>
            )}
            {error && (
                <p role="alert" className="text-sm text-danger-text">
                    {error}
                </p>
            )}
            {(loading || checking) && (
                <p role="status">{t('Checking verified source…', 'در حال بررسی منبع تأییدشده…')}</p>
            )}
            {statusLabel && (
                <p role="status" className="text-sm">
                    {statusLabel} ·{' '}
                    <span dir="ltr">
                        {status?.confirmed_bytes} / {status?.total_bytes} B
                    </span>
                </p>
            )}
            {!available && status && ['missing', 'failed'].includes(status.state) && (
                <button className={button} disabled={busy || loading || checking} onClick={() => void prepare()}>
                    {t('Prepare preview', 'آماده‌سازی پیش‌نمایش')}
                </button>
            )}
            {status?.state === 'paused' && (
                <p className="text-sm">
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
                    className="space-y-2.5 rounded-lg border border-border bg-muted/20 p-3"
                >
                    <p className="flex items-center gap-1.5 text-xs font-medium">
                        <LockKeyhole className="size-3.5 text-emerald-600 dark:text-emerald-400" aria-hidden="true" />
                        {t(
                            'Unlock your Private Vault to decrypt and preview this file in your browser.',
                            'برای رمزگشایی و پیش‌نمایش این فایل در مرورگر، Vault خصوصی را باز کنید.',
                        )}
                    </p>
                    {encryptedVaultCandidates.length > 1 && (
                        <select
                            aria-label={t('Select Private Vault', 'انتخاب Vault خصوصی')}
                            value={selectedVaultKey}
                            onChange={(e) => setSelectedVaultKey(e.target.value)}
                            className="h-8 w-full rounded-md border border-input bg-background px-2 text-xs"
                        >
                            {encryptedVaultCandidates.map((c) => {
                                const k = `${c.context.scope ?? 'connection'}:${c.context.connectionId}`;
                                return (
                                    <option key={k} value={k}>
                                        {c.vault.label} (
                                        {c.context.scope === 'managed_drive'
                                            ? t('Managed', 'مدیریت‌شده')
                                            : t('Personal', 'شخصی')}
                                        )
                                    </option>
                                );
                            })}
                        </select>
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
                        <button type="submit" className={button} disabled={unlocking || !vaultPassword}>
                            {unlocking
                                ? t('Decrypting…', 'در حال رمزگشایی…')
                                : t('Unlock & decrypt', 'باز کردن و رمزگشایی')}
                        </button>
                        <Link href="/account?section=vault" className="text-xs underline underline-offset-2">
                            {t('Vault settings', 'تنظیمات Vault')}
                        </Link>
                    </div>
                </form>
            )}
            {ready && available && (
                <div className="rounded-lg border border-border p-2 ">
                    {mode === 'encrypted' && decryptedUrl && (
                        <div className="space-y-2.5">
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
                                    {t('Download decrypted file', 'دانلود فایل رمزگشایی‌شده')}
                                </a>
                            </p>
                            {text !== null ? (
                                <pre
                                    dir="auto"
                                    className="max-h-[50vh] overflow-auto whitespace-pre-wrap wrap-anywhere rounded border border-border/60 bg-background p-2 text-sm"
                                >
                                    {text}
                                </pre>
                            ) : decryptedMime.startsWith('image/') ? (
                                <img
                                    src={decryptedUrl}
                                    alt={decryptedName}
                                    className="mx-auto max-h-[55vh] max-w-full object-contain"
                                />
                            ) : decryptedMime.startsWith('audio/') ? (
                                <audio controls src={decryptedUrl} className="w-full" />
                            ) : decryptedMime === 'video/mp4' ? (
                                <video controls src={decryptedUrl} className="max-h-[55vh] w-full" />
                            ) : decryptedMime === 'application/pdf' ? (
                                <Suspense
                                    fallback={
                                        <p role="status">{t('Loading PDF viewer…', 'در حال بارگذاری نمایشگر PDF…')}</p>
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
                        <img
                            src={base + '/preview' + pin}
                            alt={file.name}
                            className="mx-auto max-h-[60vh] max-w-full object-contain"
                            onError={fail}
                        />
                    )}
                    {mode === 'audio' && (
                        <audio
                            ref={audio}
                            controls
                            preload="metadata"
                            src={base + '/preview' + pin}
                            className="w-full"
                            onError={fail}
                        />
                    )}
                    {mode === 'video' && (
                        <video
                            controls
                            preload="metadata"
                            src={base + '/preview' + pin}
                            className="max-h-[60vh] w-full"
                            onError={fail}
                        />
                    )}
                    {mode === 'pdf' && (
                        <Suspense
                            fallback={<p role="status">{t('Loading PDF viewer…', 'در حال بارگذاری نمایشگر PDF…')}</p>}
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
                                <p role="status">{t('Loading document viewer…', 'در حال بارگذاری نمایشگر سند…')}</p>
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
                        <pre
                            dir="auto"
                            className="max-h-[55vh] overflow-auto whitespace-pre-wrap wrap-anywhere text-sm"
                        >
                            {text}
                        </pre>
                    )}
                </div>
            )}
            <p className="text-xs text-muted-foreground">
                {t(
                    'Preview uses the verified local source or download cache. Preparing it may transfer the full file; closing the dialog does not cancel the cache job.',
                    'پیش‌نمایش از منبع محلی تأییدشده یا کش دانلود استفاده می‌کند؛ آماده‌سازی ممکن است کل فایل را دریافت کند و بستن پنجره کش را لغو نمی‌کند.',
                )}
            </p>
            <div className="flex flex-wrap gap-2">
                {mode === 'audio' && available && onPlayInPlayer && (
                    <button
                        type="button"
                        className={buttonVariants({ variant: 'default', size: 'sm' })}
                        onClick={() => {
                            onPlayInPlayer();
                            onClose();
                        }}
                    >
                        <Play className="size-3.5 fill-current" aria-hidden="true" />
                        {t('Open in Media Player', 'پخش در موزیک‌پلیر')}
                    </button>
                )}
                {mode !== 'unsupported' && (
                    <button
                        className={button}
                        disabled={busy || loading || checking}
                        onClick={() => setReload((n) => n + 1)}
                    >
                        {t('Retry / refresh', 'تلاش دوباره / تازه‌سازی')}
                    </button>
                )}
                <a className={button} href={base + '/download' + pin} download={file.name}>
                    {t('Download original', 'دانلود فایل اصلی')}
                </a>
                <button className={button} disabled={busy} onClick={onClose}>
                    {t('Close', 'بستن')}
                </button>
            </div>
        </div>
    );
}
