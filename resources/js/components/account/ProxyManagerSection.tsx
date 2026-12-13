import { Activity, Plus, RefreshCw, ShieldCheck, Trash2 } from 'lucide-react';
import { useCallback, useEffect, useState } from 'react';
import { useAccountText } from '@/components/account/AccountFields';
import type { TelegramConnectionItem } from '@/components/account/TelegramConnectionsSection';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { errorLabel, json, mutate } from '@/lib/catalog-ui';
import { useLocale } from '@/lib/ui-preferences';

type ProxySummary = {
    id: string;
    name: string;
    scheme: string;
    host: string;
    port: number;
    has_auth: boolean;
    enabled: boolean;
    scheduled: boolean;
    revision: number;
    latest: string | null;
    mtproto: string | null;
    availability_pct: number | null;
    assigned_session_count: number;
};

type ProbeRunItem = {
    token: string;
    revision: number;
    source: string;
    mode: string;
    state: string;
    result: string | null;
    failure_layer: string | null;
    failure_code: string | null;
    started_ms: number;
    finished_ms: number | null;
    duration_ms: number | null;
};

type ProbeSampleItem = {
    layer: string;
    outcome: string;
    destination: string;
    duration_ms: number;
    finished_ms: number;
    http_status: number | null;
};

type ProxyDetail = {
    proxy: ProxySummary;
    availability: {
        reachable: number;
        unreachable: number;
        unknown: number;
        running: number;
        percent: number | null;
    };
    runs: ProbeRunItem[];
    samples: ProbeSampleItem[];
};

export function ProxyManagerSection() {
    const t = useAccountText();
    const locale = useLocale();

    const [proxies, setProxies] = useState<ProxySummary[]>([]);
    const [connections, setConnections] = useState<TelegramConnectionItem[]>([]);
    const [selectedDetail, setSelectedDetail] = useState<ProxyDetail | null>(null);
    const [loading, setLoading] = useState(false);
    const [busy, setBusy] = useState(false);
    const [notice, setNotice] = useState<string | null>(null);
    const [error, setError] = useState<string | null>(null);

    const [createOpen, setCreateOpen] = useState(false);
    const [scheme, setScheme] = useState<'socks5' | 'http'>('socks5');
    const [name, setName] = useState('');
    const [host, setHost] = useState('');
    const [port, setPort] = useState('1080');
    const [username, setUsername] = useState('');
    const [password, setPassword] = useState('');

    const loadAll = useCallback(async () => {
        setLoading(true);
        try {
            const emptyConn: { connections?: TelegramConnectionItem[]; data?: TelegramConnectionItem[] } = {
                connections: [],
            };
            const [proxyRes, connRes] = await Promise.all([
                json<{ data: ProxySummary[] }>('/account/proxies').catch(() => ({ data: [] as ProxySummary[] })),
                json<{ connections?: TelegramConnectionItem[]; data?: TelegramConnectionItem[] }>(
                    '/account/telegram-connections',
                ).catch(() => emptyConn),
            ]);
            setProxies(proxyRes.data);
            setConnections(connRes.connections ?? connRes.data ?? []);
        } finally {
            setLoading(false);
        }
    }, []);

    useEffect(() => {
        void loadAll();
    }, [loadAll]);

    async function handleCreateProxy(event: React.FormEvent) {
        event.preventDefault();
        const cleanHost = host.trim();
        const parsedPort = Number(port.trim());
        if (!name.trim() || !cleanHost || !Number.isInteger(parsedPort) || parsedPort < 1 || parsedPort > 65535) {
            setError(t('Enter a valid proxy name, host, and port.', 'نام، هاست و پورت معتبر وارد کنید.'));
            return;
        }
        const hostAuthority = cleanHost.includes(':') && !cleanHost.startsWith('[') ? `[${cleanHost}]` : cleanHost;
        const authPrefix = username.trim()
            ? `${encodeURIComponent(username.trim())}:${encodeURIComponent(password)}@`
            : '';
        const url = `${scheme}://${authPrefix}${hostAuthority}:${parsedPort}`;

        setBusy(true);
        setError(null);
        setNotice(null);
        try {
            const created = await mutate<ProxySummary>('/account/proxies', 'POST', {
                name: name.trim(),
                url,
            });
            setName('');
            setHost('');
            setUsername('');
            setPassword('');
            setCreateOpen(false);
            await loadAll();
            setNotice(t(`Added proxy "${created.name}".`, `پروکسی «${created.name}» ثبت شد.`));
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function handleToggleConfig(proxy: ProxySummary, nextEnabled: boolean, nextScheduled: boolean) {
        setBusy(true);
        setError(null);
        try {
            await mutate<ProxySummary>(`/account/proxies/${proxy.id}/config`, 'PATCH', {
                enabled: nextEnabled,
                scheduled: nextScheduled,
            });
            await loadAll();
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function handleProbe(proxy: ProxySummary, extended: boolean) {
        setBusy(true);
        setError(null);
        setNotice(null);
        try {
            const res = await mutate<{ cooldown_or_busy: boolean; diagnostics: ProxyDetail }>(
                `/account/proxies/${proxy.id}/probe`,
                'POST',
                { extended },
            );
            setSelectedDetail(res.diagnostics);
            await loadAll();
            setNotice(
                res.cooldown_or_busy
                    ? t(
                          `Probe skipped for "${proxy.name}" (cooldown or another probe is active).`,
                          `تست «${proxy.name}» به‌دلیل محدودیت فاصله زمانی یا تست فعال رد شد.`,
                      )
                    : t(`Probe completed for "${proxy.name}".`, `تست «${proxy.name}» کامل شد.`),
            );
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function handleOpenDiagnostics(proxyId: string) {
        if (selectedDetail?.proxy.id === proxyId) {
            setSelectedDetail(null);
            return;
        }
        setBusy(true);
        setError(null);
        try {
            const detail = await json<ProxyDetail>(`/account/proxies/${proxyId}/diagnostics`);
            setSelectedDetail(detail);
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function handleDelete(proxy: ProxySummary) {
        setBusy(true);
        setError(null);
        setNotice(null);
        try {
            await mutate(`/account/proxies/${proxy.id}`, 'DELETE', {});
            if (selectedDetail?.proxy.id === proxy.id) {
                setSelectedDetail(null);
            }
            await loadAll();
            setNotice(t(`Deleted proxy "${proxy.name}".`, `پروکسی «${proxy.name}» حذف شد.`));
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function handleAssignConnection(connectionId: string, proxyIdRaw: string) {
        setBusy(true);
        setError(null);
        setNotice(null);
        try {
            await mutate(`/account/telegram-connections/${connectionId}/proxy`, 'PATCH', {
                proxy_id: proxyIdRaw ? Number(proxyIdRaw) : null,
            });
            await loadAll();
            setNotice(t('Updated connection proxy route.', 'مسیر پروکسی این اتصال تلگرام به‌روزرسانی شد.'));
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    return (
        <section aria-label={t('Telegram proxy management', 'مدیریت پروکسی تلگرام')} className="space-y-4">
            <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="min-w-0">
                    <h3 className="text-base font-medium">
                        {t('Proxy routes & diagnostics', 'مسیرهای پروکسی و عیب‌یابی')}
                    </h3>
                    <p className="text-xs text-muted-foreground">
                        {t(
                            'Manage encrypted SOCKS5 and HTTP CONNECT proxies, run MTProto reachability probes, and assign routes per connection.',
                            'مدیریت پروکسی‌های رمزگذاری‌شده SOCKS5 و HTTP CONNECT، تست دسترسی MTProto و تخصیص به هر اتصال.',
                        )}
                    </p>
                </div>
                <div className="flex flex-wrap items-center gap-1.5">
                    <Button
                        type="button"
                        size="sm"
                        variant="outline"
                        disabled={loading || busy}
                        onClick={() => void loadAll()}
                    >
                        <RefreshCw className={`size-3.5 ${loading ? 'animate-spin' : ''}`} aria-hidden="true" />
                        {t('Refresh', 'تازه‌سازی')}
                    </Button>
                    <Button type="button" size="sm" disabled={busy} onClick={() => setCreateOpen((v) => !v)}>
                        <Plus className="size-3.5" aria-hidden="true" />
                        {t('Add proxy', 'افزودن پروکسی')}
                    </Button>
                </div>
            </div>

            {notice && (
                <p role="status" className="rounded border bg-muted/40 px-3 py-2 text-xs">
                    {notice}
                </p>
            )}
            {error && (
                <p
                    role="alert"
                    className="rounded border border-destructive/40 bg-destructive/10 px-3 py-2 text-xs text-danger-text"
                >
                    {error}
                </p>
            )}

            {createOpen && (
                <form className="grid gap-3 rounded-lg border bg-card p-3 sm:grid-cols-2" onSubmit={handleCreateProxy}>
                    <div className="space-y-1">
                        <Label htmlFor="proxy-name">{t('Label', 'نام')}</Label>
                        <Input
                            id="proxy-name"
                            value={name}
                            maxLength={64}
                            placeholder={t('Main EU SOCKS5', 'پروکسی اصلی')}
                            onChange={(e) => setName(e.target.value)}
                            required
                        />
                    </div>
                    <div className="space-y-1">
                        <Label htmlFor="proxy-scheme">{t('Protocol', 'پروتکل')}</Label>
                        <select
                            id="proxy-scheme"
                            className="h-9 w-full rounded-md border bg-background px-2 text-sm"
                            value={scheme}
                            onChange={(e) => {
                                const next = e.target.value === 'http' ? 'http' : 'socks5';
                                setScheme(next);
                                setPort(next === 'http' ? '8080' : '1080');
                            }}
                        >
                            <option value="socks5">SOCKS5</option>
                            <option value="http">HTTP CONNECT</option>
                        </select>
                    </div>
                    <div className="space-y-1">
                        <Label htmlFor="proxy-host">{t('Host / IP', 'هاست / آی‌پی')}</Label>
                        <Input
                            id="proxy-host"
                            dir="ltr"
                            value={host}
                            placeholder="127.0.0.1"
                            onChange={(e) => setHost(e.target.value)}
                            required
                        />
                    </div>
                    <div className="space-y-1">
                        <Label htmlFor="proxy-port">{t('Port', 'پورت')}</Label>
                        <Input
                            id="proxy-port"
                            dir="ltr"
                            inputMode="numeric"
                            value={port}
                            onChange={(e) => setPort(e.target.value)}
                            required
                        />
                    </div>
                    <div className="space-y-1">
                        <Label htmlFor="proxy-user">{t('Username (optional)', 'نام کاربری (اختیاری)')}</Label>
                        <Input
                            id="proxy-user"
                            dir="ltr"
                            value={username}
                            onChange={(e) => setUsername(e.target.value)}
                        />
                    </div>
                    <div className="space-y-1">
                        <Label htmlFor="proxy-pass">{t('Password (optional)', 'رمز عبور (اختیاری)')}</Label>
                        <Input
                            id="proxy-pass"
                            type="password"
                            dir="ltr"
                            value={password}
                            onChange={(e) => setPassword(e.target.value)}
                        />
                    </div>
                    <div className="flex flex-wrap justify-end gap-2 sm:col-span-2">
                        <Button type="button" size="sm" variant="ghost" onClick={() => setCreateOpen(false)}>
                            {t('Cancel', 'انصراف')}
                        </Button>
                        <Button type="submit" size="sm" disabled={busy}>
                            {t('Save proxy', 'ذخیره پروکسی')}
                        </Button>
                    </div>
                </form>
            )}

            {proxies.length === 0 ? (
                <p className="rounded-lg border border-dashed px-3 py-4 text-center text-xs text-muted-foreground">
                    {t('No proxy routes configured yet.', 'هنوز هیچ مسیر پروکسی ثبت نشده است.')}
                </p>
            ) : (
                <div className="divide-y rounded-lg border bg-card">
                    {proxies.map((proxy) => (
                        <div key={proxy.id} className="space-y-2 p-3 text-xs">
                            <div className="flex flex-wrap items-center justify-between gap-2">
                                <div className="min-w-0 space-y-0.5">
                                    <div className="flex flex-wrap items-center gap-1.5 font-medium">
                                        <ShieldCheck className="size-3.5 text-muted-foreground" aria-hidden="true" />
                                        <span>{proxy.name}</span>
                                        <Badge variant="outline">{proxy.scheme.toUpperCase()}</Badge>
                                        {proxy.has_auth && <Badge variant="secondary">{t('Auth', 'احراز هویت')}</Badge>}
                                        <Badge variant={proxy.enabled ? 'default' : 'outline'}>
                                            {proxy.enabled ? t('Enabled', 'فعال') : t('Disabled', 'غیرفعال')}
                                        </Badge>
                                    </div>
                                    <div dir="ltr" className="font-mono text-muted-foreground">
                                        {proxy.scheme}://{proxy.host}:{proxy.port} · rev {proxy.revision}
                                        {proxy.availability_pct !== null
                                            ? ` · ${proxy.availability_pct.toFixed(0)}% 24h`
                                            : ''}
                                        {proxy.mtproto ? ` · mtproto:${proxy.mtproto}` : ''}
                                    </div>
                                </div>
                                <div className="flex flex-wrap items-center gap-1.5">
                                    <Button
                                        type="button"
                                        size="sm"
                                        variant="outline"
                                        disabled={busy || !proxy.enabled}
                                        onClick={() => void handleProbe(proxy, false)}
                                    >
                                        <Activity className="size-3.5" aria-hidden="true" />
                                        {t('Probe', 'تست')}
                                    </Button>
                                    <Button
                                        type="button"
                                        size="sm"
                                        variant="ghost"
                                        disabled={busy}
                                        onClick={() => void handleOpenDiagnostics(proxy.id)}
                                    >
                                        {t('Diagnostics', 'جزئیات')}
                                    </Button>
                                    <Button
                                        type="button"
                                        size="sm"
                                        variant="ghost"
                                        disabled={busy}
                                        onClick={() => void handleToggleConfig(proxy, !proxy.enabled, proxy.scheduled)}
                                    >
                                        {proxy.enabled ? t('Disable', 'غیرفعال') : t('Enable', 'فعال')}
                                    </Button>
                                    <Button
                                        type="button"
                                        size="icon"
                                        variant="ghost"
                                        aria-label={t('Delete proxy', 'حذف پروکسی')}
                                        disabled={busy}
                                        onClick={() => void handleDelete(proxy)}
                                    >
                                        <Trash2 className="size-3.5" aria-hidden="true" />
                                    </Button>
                                </div>
                            </div>
                        </div>
                    ))}
                </div>
            )}

            {selectedDetail && (
                <div className="space-y-2 rounded-lg border bg-muted/20 p-3 text-xs">
                    <div className="flex flex-wrap items-center justify-between gap-2">
                        <span className="font-medium">
                            {t(`Diagnostics: ${selectedDetail.proxy.name}`, `عیب‌یابی: ${selectedDetail.proxy.name}`)}
                        </span>
                        <span className="text-muted-foreground">
                            {t(
                                `24h reachable: ${selectedDetail.availability.reachable} / unreachable: ${selectedDetail.availability.unreachable}`,
                                `۲۴ ساعت گذشته: ${selectedDetail.availability.reachable} موفق / ${selectedDetail.availability.unreachable} ناموفق`,
                            )}
                        </span>
                    </div>
                    {selectedDetail.samples.length > 0 && (
                        <div className="flex flex-wrap gap-1.5">
                            {selectedDetail.samples.slice(0, 8).map((s, idx) => (
                                <Badge key={`${s.layer}-${idx}`} variant={s.outcome === 'ok' ? 'secondary' : 'outline'}>
                                    {s.layer}: {s.outcome} ({s.duration_ms}ms)
                                </Badge>
                            ))}
                        </div>
                    )}
                </div>
            )}

            {connections.length > 0 && (
                <div className="space-y-2">
                    <h4 className="text-xs font-medium text-muted-foreground">
                        {t('Connection proxy assignment', 'تخصیص پروکسی به اتصال‌ها')}
                    </h4>
                    <div className="divide-y rounded-lg border bg-card">
                        {connections.map((conn) => (
                            <div
                                key={conn.id}
                                className="flex flex-wrap items-center justify-between gap-2 px-3 py-2 text-xs"
                            >
                                <span className="truncate font-medium">{conn.label || `${conn.kind} #${conn.id}`}</span>
                                <select
                                    aria-label={t(
                                        `Proxy route for ${conn.label || conn.id}`,
                                        `مسیر پروکسی برای ${conn.label || conn.id}`,
                                    )}
                                    className="h-8 max-w-full rounded border bg-background px-2 text-xs"
                                    value={conn.proxy_id ?? ''}
                                    disabled={busy}
                                    onChange={(e) => void handleAssignConnection(conn.id, e.target.value)}
                                >
                                    <option value="">{t('Direct (only if allowed)', 'مستقیم (در صورت مجوز)')}</option>
                                    {proxies
                                        .filter((p) => p.enabled)
                                        .map((p) => (
                                            <option key={p.id} value={p.id}>
                                                {p.name} ({p.scheme}://{p.host}:{p.port})
                                            </option>
                                        ))}
                                </select>
                            </div>
                        ))}
                    </div>
                </div>
            )}
        </section>
    );
}
