import {
    Activity,
    Ellipsis,
    Globe,
    LockKeyhole,
    Plus,
    RefreshCw,
    Settings2,
    Trash2,
    Power,
    CalendarClock,
    ChartNoAxesColumn,
} from 'lucide-react';
import { useCallback, useEffect, useState } from 'react';
import { useAccountText } from '@/components/account/AccountFields';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { SegmentedControl, SegmentedControlItem } from '@/components/ui/segmented-control';
import { IconBadge } from '@/components/ui/icon-badge';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { errorLabel, json, mutate } from '@/lib/catalog-ui';
import { useLocale } from '@/lib/ui-preferences';

import {
    DropdownMenu,
    DropdownMenuTrigger,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuSeparator,
} from '@/components/ui/dropdown-menu';
import { useNavigationGuard } from '@/layouts/navigation-guard';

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
    const [selectedDetail, setSelectedDetail] = useState<ProxyDetail | null>(null);
    const [loading, setLoading] = useState(false);
    const [busy, setBusy] = useState(false);
    const [notice, setNotice] = useState<string | null>(null);
    const [error, setError] = useState<string | null>(null);

    const [editorOpen, setEditorOpen] = useState(false);
    const [deleteTarget, setDeleteTarget] = useState<ProxySummary | null>(null);
    const [scheme, setScheme] = useState<'socks5' | 'http'>('socks5');
    const [name, setName] = useState('');
    const [host, setHost] = useState('');
    const [port, setPort] = useState('1080');
    const [username, setUsername] = useState('');
    const [password, setPassword] = useState('');

    const [editing, setEditing] = useState<ProxySummary | null>(null);
    const [replaceRoute, setReplaceRoute] = useState(false);
    useNavigationGuard(busy);

    const loadProxies = useCallback(async () => {
        setLoading(true);
        setError(null);
        try {
            const result = await json<{ data: ProxySummary[] }>('/account/proxies');
            setProxies(result.data);
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setLoading(false);
        }
    }, [locale]);

    useEffect(() => {
        void loadProxies();
    }, [loadProxies]);

    function openEditor(proxy: ProxySummary | null) {
        setError(null);
        setNotice(null);
        setEditing(proxy);
        setName(proxy?.name ?? '');
        setScheme(proxy?.scheme === 'http' ? 'http' : 'socks5');
        setHost(proxy?.host ?? '');
        setPort(String(proxy?.port ?? 1080));
        setReplaceRoute(!proxy);
        setEditorOpen(true);
    }

    function closeEditor() {
        setEditorOpen(false);
        setEditing(null);
        setUsername('');
        setPassword('');
        setError(null);
    }

    async function handleSaveProxy(event: React.FormEvent) {
        event.preventDefault();
        const payload: { name: string; url?: string } = { name: name.trim() };
        if (!payload.name) return;
        if (replaceRoute) {
            const cleanHost = host.trim();
            const parsedPort = Number(port.trim());
            if (
                !cleanHost ||
                /[\s/?#@\\]/.test(cleanHost) ||
                !Number.isInteger(parsedPort) ||
                parsedPort < 1 ||
                parsedPort > 65535
            ) {
                setError(t('Enter a valid proxy name, host, and port.', 'نام، هاست و پورت معتبر وارد کنید.'));
                return;
            }
            const hostAuthority = cleanHost.includes(':') && !cleanHost.startsWith('[') ? `[${cleanHost}]` : cleanHost;
            const authPrefix = username.trim()
                ? `${encodeURIComponent(username.trim())}:${encodeURIComponent(password)}@`
                : '';

            if (password && !username.trim()) {
                setError(t('Enter a username for this password.', 'نام کاربری این رمز را وارد کنید.'));
                return;
            }
            payload.url = `${scheme}://${authPrefix}${hostAuthority}:${parsedPort}`;
        }
        setBusy(true);
        setError(null);
        setNotice(null);
        try {
            if (editing) await mutate(`/account/proxies/${editing.id}`, 'PATCH', payload);
            else await mutate('/account/proxies', 'POST', payload);
            closeEditor();
            await loadProxies();
            setNotice(editing ? t('Proxy updated.', 'پروکسی به‌روز شد.') : t('Proxy added.', 'پروکسی اضافه شد.'));
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function handleToggleConfig(proxy: ProxySummary, nextEnabled: boolean, nextScheduled: boolean) {
        setBusy(true);
        setError(null);
        setNotice(null);
        try {
            await mutate<ProxySummary>(`/account/proxies/${proxy.id}/config`, 'PATCH', {
                enabled: nextEnabled,
                scheduled: nextScheduled,
            });
            await loadProxies();
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function handleProbe(proxy: ProxySummary, extended: boolean) {
        setBusy(true);
        setError(null);
        setNotice(t(`Testing ${proxy.name}…`, `در حال تست «${proxy.name}»…`));
        try {
            const res = await mutate<{ cooldown_or_busy: boolean; diagnostics: ProxyDetail }>(
                `/account/proxies/${proxy.id}/probe`,
                'POST',
                { extended },
            );
            setSelectedDetail(res.diagnostics);
            await loadProxies();
            setNotice(
                res.cooldown_or_busy
                    ? t(
                          `Probe skipped for "${proxy.name}" (cooldown or another probe is active).`,
                          `تست «${proxy.name}» به‌دلیل محدودیت فاصله زمانی یا تست فعال رد شد.`,
                      )
                    : t(`Probe completed for "${proxy.name}".`, `تست «${proxy.name}» کامل شد.`),
            );
        } catch (err) {
            setNotice(null);
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    async function handleOpenDiagnostics(proxyId: string) {
        setNotice(null);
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

            setDeleteTarget(null);
            await loadProxies();
            setNotice(t(`Deleted proxy "${proxy.name}".`, `پروکسی «${proxy.name}» حذف شد.`));
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    const feedback = (
        <>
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
        </>
    );
    return (
        <section className="space-y-4" aria-label={t('Proxy management', 'مدیریت پروکسی‌ها')}>
            <div className="flex flex-wrap items-center justify-between gap-3">
                <h3 className="sr-only items-center gap-2 text-sm font-semibold sm:not-sr-only sm:flex">
                    {t('Proxy routes', 'مسیرهای پروکسی')}
                    <Badge variant="secondary">{proxies.length}</Badge>
                </h3>
                <div className="flex flex-wrap items-center gap-1.5">
                    <Button
                        type="button"
                        size="sm"
                        className="text-xs"
                        disabled={busy || loading}
                        onClick={() => openEditor(null)}
                    >
                        <Plus />
                        {t('Add proxy', 'افزودن پروکسی')}
                    </Button>
                    <Button
                        type="button"
                        variant="ghost"
                        size="icon"
                        className="size-8"
                        disabled={busy || loading}
                        aria-label={t('Refresh proxies', 'به‌روزرسانی پروکسی‌ها')}
                        onClick={() => {
                            void loadProxies();
                        }}
                    >
                        <RefreshCw aria-hidden="true" className={loading ? 'animate-spin' : ''} />
                    </Button>
                </div>
            </div>
            {!editorOpen && !deleteTarget && !selectedDetail && feedback}

            <Dialog
                open={editorOpen}
                onOpenChange={(open) => {
                    if (!open && !busy) closeEditor();
                }}
            >
                <DialogContent
                    className="max-h-[90dvh] grid-cols-[minmax(0,1fr)] overflow-y-auto p-4 sm:p-6 sm:max-w-xl"
                    data-proxy-editor={editing?.id ?? 'create'}
                >
                    <DialogHeader className="pe-5 text-start">
                        <DialogTitle>
                            {editing ? t('Edit proxy', 'ویرایش پروکسی') : t('Add proxy', 'افزودن پروکسی')}
                        </DialogTitle>
                        <DialogDescription>
                            {editing ? (
                                <bdi dir="ltr" className="break-all">
                                    {editing.scheme}://{editing.host}:{editing.port}
                                </bdi>
                            ) : (
                                t(
                                    'Save an HTTP CONNECT or SOCKS5 proxy to use with your connections.',
                                    'یک پروکسی HTTP CONNECT یا SOCKS5 برای اتصال‌های خود ذخیره کنید.',
                                )
                            )}
                        </DialogDescription>
                    </DialogHeader>
                    {feedback}
                    <form className="space-y-4" onSubmit={handleSaveProxy}>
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

                        {editing && (
                            <label className="flex items-center gap-2 text-sm">
                                <input
                                    type="checkbox"
                                    checked={replaceRoute}
                                    onChange={(e) => setReplaceRoute(e.target.checked)}
                                />
                                {t('Replace address or credentials', 'تغییر آدرس یا اطلاعات ورود')}
                            </label>
                        )}
                        {replaceRoute && (
                            <>
                                {editing?.has_auth && (
                                    <p className="text-xs text-amber-700 dark:text-amber-300">
                                        {t(
                                            'Enter the credentials again. Leaving both fields blank removes authentication.',
                                            'اطلاعات ورود را دوباره وارد کنید. خالی گذاشتن هر دو فیلد، احراز هویت را حذف می‌کند.',
                                        )}
                                    </p>
                                )}
                                <SegmentedControl
                                    className="w-full"
                                    aria-label={t('Protocol', 'نوع پروکسی')}
                                    value={scheme}
                                    onValueChange={(value) => {
                                        if ((value === 'socks5' || value === 'http') && value !== scheme) {
                                            setScheme(value);
                                            setPort(value === 'http' ? '8080' : '1080');
                                        }
                                    }}
                                >
                                    <SegmentedControlItem value="socks5" className="flex-1 py-1.5">
                                        SOCKS5
                                    </SegmentedControlItem>
                                    <SegmentedControlItem value="http" className="flex-1 py-1.5">
                                        HTTP CONNECT
                                    </SegmentedControlItem>
                                </SegmentedControl>
                                <div className="grid gap-3 sm:grid-cols-2">
                                    <div className="grid grid-cols-[minmax(0,1fr)_6rem] gap-2 sm:col-span-2">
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
                                        <Label htmlFor="proxy-user">
                                            {t('Username (optional)', 'نام کاربری (اختیاری)')}
                                        </Label>
                                        <Input
                                            id="proxy-user"
                                            autoComplete="off"
                                            dir="ltr"
                                            value={username}
                                            onChange={(e) => setUsername(e.target.value)}
                                        />
                                    </div>
                                    <div className="space-y-1">
                                        <Label htmlFor="proxy-pass">
                                            {t('Password (optional)', 'رمز عبور (اختیاری)')}
                                        </Label>
                                        <Input
                                            id="proxy-pass"
                                            autoComplete="new-password"
                                            type="password"
                                            dir="ltr"
                                            value={password}
                                            onChange={(e) => setPassword(e.target.value)}
                                        />
                                    </div>
                                </div>
                            </>
                        )}
                        <div className="flex flex-wrap justify-end gap-2">
                            <Button type="button" size="sm" variant="ghost" disabled={busy} onClick={closeEditor}>
                                {t('Cancel', 'انصراف')}
                            </Button>
                            <Button
                                type="submit"
                                size="sm"
                                disabled={
                                    busy || !name.trim() || (!!editing && !replaceRoute && name.trim() === editing.name)
                                }
                            >
                                {t('Save proxy', 'ذخیره پروکسی')}
                            </Button>
                        </div>
                    </form>
                </DialogContent>
            </Dialog>

            {loading && proxies.length === 0 ? (
                <p role="status" className="text-sm text-muted-foreground">
                    {t('Loading proxies…', 'در حال دریافت پروکسی‌ها…')}
                </p>
            ) : proxies.length === 0 ? (
                !error && (
                    <p className="rounded-xl border border-dashed p-6 text-center text-sm text-muted-foreground">
                        {t('No proxy routes configured yet.', 'هنوز پروکسی اضافه نکرده‌اید.')}
                    </p>
                )
            ) : (
                <ul className="grid grid-cols-[repeat(auto-fill,minmax(min(100%,15rem),1fr))] gap-3" data-proxy-cards>
                    {proxies.map((proxy) => {
                        const result = proxy.mtproto && proxy.mtproto !== 'skipped' ? proxy.mtproto : proxy.latest;
                        const tested = result && result !== 'skipped';
                        const endpoint = proxy.host + ':' + proxy.port;
                        return (
                            <li
                                key={proxy.id}
                                data-proxy-card={proxy.id}
                                className="flex min-w-0 flex-col gap-2.5 rounded-xl border border-border/80 bg-card p-3.5 shadow-2xs"
                            >
                                <div className="flex min-w-0 items-center gap-2.5">
                                    <IconBadge icon={Globe} tone={proxy.enabled ? 'teal' : 'slate'} size="md" />
                                    <div className="min-w-0 flex-1">
                                        <h4 className="truncate text-sm font-semibold" title={proxy.name}>
                                            <bdi>{proxy.name}</bdi>
                                        </h4>
                                        <p className="mt-0.5 flex items-center gap-1.5 text-xs text-muted-foreground">
                                            <bdi>{proxy.scheme.toUpperCase()}</bdi>
                                            {proxy.has_auth && (
                                                <span title={t('Authentication enabled', 'دارای احراز هویت')}>
                                                    <LockKeyhole className="size-3.5" />
                                                </span>
                                            )}{' '}
                                            · {proxy.enabled ? t('Enabled', 'فعال') : t('Disabled', 'غیرفعال')}
                                        </p>
                                    </div>
                                    <DropdownMenu>
                                        <DropdownMenuTrigger
                                            render={
                                                <Button
                                                    type="button"
                                                    variant="ghost"
                                                    size="icon"
                                                    className="-me-1 size-8 shrink-0"
                                                />
                                            }
                                            disabled={busy || loading}
                                            aria-label={t(`Actions for ${proxy.name}`, `گزینه‌های ${proxy.name}`)}
                                            data-proxy-menu={proxy.id}
                                        >
                                            <Ellipsis />
                                        </DropdownMenuTrigger>
                                        <DropdownMenuContent align="end">
                                            <DropdownMenuItem
                                                onSelect={() => void handleOpenDiagnostics(proxy.id)}
                                                data-proxy-diagnostics={proxy.id}
                                            >
                                                <ChartNoAxesColumn />
                                                {t('Diagnostics', 'عیب‌یابی')}
                                            </DropdownMenuItem>
                                            <DropdownMenuItem
                                                onSelect={() =>
                                                    void handleToggleConfig(proxy, !proxy.enabled, proxy.scheduled)
                                                }
                                            >
                                                <Power />
                                                {proxy.enabled
                                                    ? t('Disable', 'غیرفعال کردن')
                                                    : t('Enable', 'فعال کردن')}
                                            </DropdownMenuItem>
                                            <DropdownMenuItem
                                                onSelect={() =>
                                                    void handleToggleConfig(proxy, proxy.enabled, !proxy.scheduled)
                                                }
                                                data-proxy-schedule={proxy.id}
                                            >
                                                <CalendarClock />
                                                {proxy.scheduled
                                                    ? t('Stop scheduled tests', 'توقف تست دوره‌ای')
                                                    : t('Schedule tests', 'فعال‌سازی تست دوره‌ای')}
                                            </DropdownMenuItem>
                                            <DropdownMenuSeparator />
                                            <DropdownMenuItem
                                                variant="destructive"
                                                data-proxy-delete={proxy.id}
                                                onSelect={() => {
                                                    setNotice(null);
                                                    setError(null);
                                                    setDeleteTarget(proxy);
                                                }}
                                            >
                                                <Trash2 />
                                                {t('Delete proxy', 'حذف پروکسی')}
                                            </DropdownMenuItem>
                                        </DropdownMenuContent>
                                    </DropdownMenu>
                                </div>
                                <div className="space-y-1.5 text-xs text-muted-foreground">
                                    <p className="flex flex-wrap items-center gap-1.5">
                                        <span
                                            className={`size-2 rounded-full ${!tested ? 'bg-muted-foreground' : result === 'ok' ? 'bg-emerald-500' : 'bg-rose-500'}`}
                                        />
                                        <span className="text-foreground">
                                            {!tested
                                                ? t('Untested', 'تست‌نشده')
                                                : result === 'ok'
                                                  ? t('Reachable', 'در دسترس')
                                                  : t('Probe failed', 'تست ناموفق')}
                                        </span>
                                        {proxy.availability_pct !== null && (
                                            <bdi dir="ltr">· {proxy.availability_pct.toFixed(0)}% (24h)</bdi>
                                        )}
                                        {proxy.scheduled && (
                                            <span title={t('Scheduled tests', 'تست دوره‌ای')}>
                                                <CalendarClock className="size-3.5" />
                                            </span>
                                        )}
                                    </p>
                                    <p className="truncate" title={endpoint}>
                                        <bdi dir="ltr">{endpoint}</bdi>
                                    </p>
                                </div>
                                <div className="mt-auto flex flex-wrap gap-2 border-t border-border/60 pt-2.5">
                                    <Button
                                        type="button"
                                        size="sm"
                                        className="flex-1 text-xs"
                                        variant="outline"
                                        data-proxy-edit={proxy.id}
                                        disabled={busy || loading}
                                        onClick={() => openEditor(proxy)}
                                    >
                                        <Settings2 />
                                        {t('Edit', 'ویرایش')}
                                    </Button>
                                    <Button
                                        type="button"
                                        size="sm"
                                        className="flex-1 text-xs"
                                        variant="secondary"
                                        data-proxy-test={proxy.id}
                                        disabled={busy || loading || !proxy.enabled}
                                        onClick={() => void handleProbe(proxy, false)}
                                    >
                                        <Activity />
                                        {t('Test', 'تست')}
                                    </Button>
                                </div>
                            </li>
                        );
                    })}
                </ul>
            )}
            <Dialog
                open={!!deleteTarget}
                onOpenChange={(open) => {
                    if (!open && !busy) {
                        setDeleteTarget(null);
                        setError(null);
                    }
                }}
            >
                <DialogContent className="sm:max-w-md" data-proxy-delete-dialog>
                    <DialogHeader className="pe-5 text-start">
                        <DialogTitle>{t('Delete proxy?', 'پروکسی حذف شود؟')}</DialogTitle>
                        <DialogDescription className="break-words">{deleteTarget?.name}</DialogDescription>
                    </DialogHeader>
                    {feedback}
                    {!!deleteTarget?.assigned_session_count && (
                        <p className="text-sm">
                            {t(
                                'Change the route for all linked accounts before deleting this proxy.',
                                'پیش از حذف، مسیر حساب‌های متصل به این پروکسی را تغییر دهید.',
                            )}
                        </p>
                    )}
                    <div className="flex flex-wrap justify-end gap-2">
                        <Button
                            type="button"
                            variant="ghost"
                            disabled={busy}
                            onClick={() => {
                                setDeleteTarget(null);
                                setError(null);
                            }}
                        >
                            {t('Cancel', 'انصراف')}
                        </Button>
                        <Button
                            type="button"
                            variant="destructive"
                            disabled={busy || !deleteTarget || !!deleteTarget.assigned_session_count}
                            onClick={() => deleteTarget && void handleDelete(deleteTarget)}
                        >
                            {t('Delete proxy', 'حذف پروکسی')}
                        </Button>
                    </div>
                </DialogContent>
            </Dialog>
            <Dialog
                open={!!selectedDetail}
                onOpenChange={(open) => {
                    if (!open && !busy) {
                        setSelectedDetail(null);
                        setNotice(null);
                        setError(null);
                    }
                }}
            >
                <DialogContent className="max-h-[85dvh] overflow-y-auto sm:max-w-xl" data-proxy-diagnostics-dialog>
                    <DialogHeader className="pe-5 text-start break-words">
                        <DialogTitle>
                            {selectedDetail
                                ? t(
                                      `Diagnostics: ${selectedDetail.proxy.name}`,
                                      `عیب‌یابی: ${selectedDetail.proxy.name}`,
                                  )
                                : t('Proxy diagnostics', 'عیب‌یابی پروکسی')}
                        </DialogTitle>
                        <DialogDescription>
                            {selectedDetail
                                ? t(
                                      `24h reachable: ${selectedDetail.availability.reachable} / unreachable: ${selectedDetail.availability.unreachable}`,
                                      `۲۴ ساعت گذشته: ${selectedDetail.availability.reachable} موفق / ${selectedDetail.availability.unreachable} ناموفق`,
                                  )
                                : ''}
                        </DialogDescription>
                    </DialogHeader>

                    {feedback}
                    {selectedDetail && (
                        <div className="space-y-2 text-xs">
                            {selectedDetail.samples.length > 0 && (
                                <div className="flex flex-wrap gap-1.5" dir="ltr">
                                    {selectedDetail.samples.slice(0, 8).map((s, idx) => (
                                        <Badge
                                            key={`${s.layer}-${idx}`}
                                            variant={s.outcome === 'ok' ? 'secondary' : 'outline'}
                                        >
                                            {s.layer}: {s.outcome} ({s.duration_ms}ms)
                                        </Badge>
                                    ))}
                                </div>
                            )}

                            <div className="flex flex-wrap gap-2 pt-2">
                                <Button
                                    type="button"
                                    variant="outline"
                                    size="sm"
                                    disabled={busy || !selectedDetail.proxy.enabled}
                                    onClick={() => void handleProbe(selectedDetail.proxy, false)}
                                >
                                    {t('Test', 'تست')}
                                </Button>
                                <Button
                                    type="button"
                                    size="sm"
                                    disabled={busy || !selectedDetail.proxy.enabled}
                                    onClick={() => void handleProbe(selectedDetail.proxy, true)}
                                >
                                    {t('Extended test', 'تست پیشرفته')}
                                </Button>
                            </div>
                        </div>
                    )}
                </DialogContent>
            </Dialog>
        </section>
    );
}
