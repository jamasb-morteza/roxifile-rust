import { Activity, Globe, LockKeyhole, Plus, RefreshCw, ShieldCheck, Trash2 } from 'lucide-react';
import { useCallback, useEffect, useState } from 'react';
import { useAccountText } from '@/components/account/AccountFields';
import type { TelegramConnectionItem } from '@/components/account/TelegramConnectionsSection';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { ChoiceCard, ChoiceCardGroup } from '@/components/ui/choice-card';
import { IconBadge } from '@/components/ui/icon-badge';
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
        const onChanged = () => {
            void loadAll();
        };
        window.addEventListener('roxifile:telegram-connections-changed', onChanged);
        return () => window.removeEventListener('roxifile:telegram-connections-changed', onChanged);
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
            await mutate(`/account/proxies/${proxy.id}`, 'DELETE');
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
        <section
            aria-label={t('Telegram proxy management', 'مدیریت پروکسی تلگرام')}
            className="space-y-4 rounded-xl border border-border/75 bg-muted/15 p-4"
        >
            <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex min-w-0 items-start gap-2.5">
                    <IconBadge icon={Globe} tone="teal" size="sm" className="mt-0.5" />
                    <div className="min-w-0 space-y-0.5">
                        <h3 className="text-sm font-semibold">{t('Network proxy routes', 'مسیرهای پروکسی شبکه')}</h3>
                        <p className="text-xs text-muted-foreground">
                            {t(
                                'Optional: add a SOCKS5 or HTTP proxy only if Telegram is restricted on your network.',
                                'اختیاری: تنها در صورتی که دسترسی مستقیم به تلگرام محدود است یک پروکسی SOCKS5 یا HTTP اضافه کنید.',
                            )}
                        </p>
                    </div>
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
                <p
                    role="status"
                    className="rounded-xl border border-emerald-500/25 bg-emerald-500/10 px-3 py-2 text-xs text-emerald-800 dark:text-emerald-200"
                >
                    {notice}
                </p>
            )}
            {error && (
                <p
                    role="alert"
                    className="rounded-xl border border-destructive/40 bg-destructive/10 px-3 py-2 text-xs text-danger-text"
                >
                    {error}
                </p>
            )}

            {createOpen && (
                <form
                    className="space-y-3 rounded-xl border border-primary/25 bg-card p-4 shadow-2xs"
                    onSubmit={handleCreateProxy}
                >
                    <div className="space-y-1.5">
                        <Label className="text-xs font-medium text-muted-foreground">
                            {t('Protocol', 'نوع پروکسی')}
                        </Label>
                        <ChoiceCardGroup label={t('Protocol', 'نوع پروکسی')} columns={2}>
                            <ChoiceCard
                                selected={scheme === 'socks5'}
                                onSelect={() => {
                                    setScheme('socks5');
                                    setPort('1080');
                                }}
                                title="SOCKS5"
                                badge={t('Recommended', 'پیشنهادی')}
                                description={t(
                                    'Best speed and full Telegram MTProto support',
                                    'بهترین سرعت و سازگاری کامل با تلگرام',
                                )}
                                icon={ShieldCheck}
                                tone="teal"
                            />
                            <ChoiceCard
                                selected={scheme === 'http'}
                                onSelect={() => {
                                    setScheme('http');
                                    setPort('8080');
                                }}
                                title="HTTP CONNECT"
                                description={t(
                                    'Standard web tunnel proxy when SOCKS5 is unavailable',
                                    'تونل استاندارد HTTP در صورت نبودن SOCKS5',
                                )}
                                icon={LockKeyhole}
                                tone="sky"
                            />
                        </ChoiceCardGroup>
                    </div>
                    <div className="grid gap-3 sm:grid-cols-2">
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
                        <div className="grid grid-cols-[1fr_7rem] gap-2">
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
                    </div>
                    <div className="flex flex-wrap justify-end gap-2">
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
                <p className="rounded-xl border border-dashed bg-card/50 px-3 py-5 text-center text-xs text-muted-foreground">
                    {t('No proxy routes configured yet.', 'هنوز هیچ مسیر پروکسی ثبت نشده است.')}
                </p>
            ) : (
                <div className="space-y-2">
                    {proxies.map((proxy) => (
                        <div
                            key={proxy.id}
                            className="space-y-2 rounded-xl border border-border/75 bg-card p-3.5 text-xs shadow-2xs"
                        >
                            <div className="flex flex-wrap items-center justify-between gap-2">
                                <div className="flex min-w-0 items-center gap-2.5">
                                    <IconBadge
                                        icon={ShieldCheck}
                                        tone={
                                            proxy.mtproto === 'reachable'
                                                ? 'emerald'
                                                : proxy.mtproto === 'unreachable'
                                                  ? 'rose'
                                                  : 'amber'
                                        }
                                        size="sm"
                                    />
                                    <div className="min-w-0 space-y-0.5">
                                        <div className="flex flex-wrap items-center gap-1.5 font-medium">
                                            <span className="text-sm">{proxy.name}</span>
                                            <Badge variant="outline">{proxy.scheme.toUpperCase()}</Badge>
                                            {proxy.has_auth && (
                                                <Badge variant="secondary">{t('Auth', 'احراز هویت')}</Badge>
                                            )}
                                            <Badge
                                                variant="outline"
                                                className={
                                                    proxy.enabled
                                                        ? 'border-emerald-500/25 bg-emerald-500/12 text-emerald-700 dark:text-emerald-300'
                                                        : 'opacity-70'
                                                }
                                            >
                                                {proxy.enabled ? t('Enabled', 'فعال') : t('Disabled', 'غیرفعال')}
                                            </Badge>
                                            {proxy.mtproto && (
                                                <Badge
                                                    variant="outline"
                                                    className={
                                                        proxy.mtproto === 'reachable'
                                                            ? 'border-emerald-500/25 bg-emerald-500/12 text-emerald-700 dark:text-emerald-300'
                                                            : 'border-rose-500/25 bg-rose-500/12 text-rose-700 dark:text-rose-300'
                                                    }
                                                >
                                                    {proxy.mtproto === 'reachable'
                                                        ? t('Reachable', 'در دسترس')
                                                        : t('Unreachable', 'ناموفق')}
                                                </Badge>
                                            )}
                                        </div>
                                        <div dir="ltr" className="font-mono text-[11px] text-muted-foreground">
                                            {proxy.scheme}://{proxy.host}:{proxy.port}
                                            {proxy.availability_pct !== null
                                                ? ` · ${proxy.availability_pct.toFixed(0)}% 24h`
                                                : ''}
                                        </div>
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

            {connections.some((conn) => conn.state !== 'invalidated') && (
                <div className="space-y-2">
                    <h4 className="text-xs font-medium text-muted-foreground">
                        {t('Connection proxy assignment', 'تخصیص پروکسی به اتصال‌ها')}
                    </h4>
                    <div className="divide-y rounded-xl border border-border/75 bg-card shadow-2xs">
                        {connections
                            .filter((conn) => conn.state !== 'invalidated')
                            .map((conn) => (
                                <div
                                    key={conn.id}
                                    className="flex flex-wrap items-center justify-between gap-2 px-3.5 py-2.5 text-xs"
                                >
                                    <span className="truncate font-medium">
                                        {conn.label || `${conn.kind} #${conn.id}`}
                                    </span>
                                    <select
                                        aria-label={t(
                                            `Proxy route for ${conn.label || conn.id}`,
                                            `مسیر پروکسی برای ${conn.label || conn.id}`,
                                        )}
                                        className="h-8 max-w-full rounded-lg border border-input bg-background px-2.5 text-xs"
                                        value={conn.proxy_id ?? ''}
                                        disabled={busy}
                                        onChange={(e) => void handleAssignConnection(conn.id, e.target.value)}
                                    >
                                        <option value="">
                                            {t('Direct (only if allowed)', 'مستقیم (در صورت مجوز)')}
                                        </option>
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
