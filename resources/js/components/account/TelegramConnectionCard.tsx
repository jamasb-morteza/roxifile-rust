import {
    Bot,
    Ellipsis,
    HardDrive,
    Info,
    LogIn,
    Plus,
    RefreshCw,
    Settings2,
    ShieldAlert,
    Star,
    Trash2,
    Unlock,
    UserRound,
    Waypoints,
} from 'lucide-react';
import { useAccountText } from '@/components/account/AccountFields';
import type { TelegramConnectionItem, TelegramRouteStatus } from '@/components/account/TelegramConnectionsSection';
import { Button } from '@/components/ui/button';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuSeparator,
    DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { IconBadge } from '@/components/ui/icon-badge';
import { disconnectStatusPresentation } from '@/lib/trust-privacy';
import { useLocale } from '@/lib/ui-preferences';

export type ConnectionView = 'details' | 'edit' | 'sign-in' | 'disconnect' | 'delete' | 'drives' | 'add-drive';

type Props = {
    connection: TelegramConnectionItem;
    routeStatus?: TelegramRouteStatus;
    destination: string;
    driveCount: number;
    busy: boolean;
    onOpen: (view: ConnectionView) => void;
    onRelease: () => void;
    onResume: () => void;
    onReconnect: () => void;
};

export function TelegramConnectionCard({
    connection,
    routeStatus,
    destination,
    driveCount,
    busy,
    onOpen,
    onRelease,
    onResume,
    onReconnect,
}: Props) {
    const t = useAccountText();
    const locale = useLocale();
    const { id, state } = connection;
    const inUse = routeStatus?.in_use ?? connection.in_use;
    const proxyCount = connection.proxy_ids?.length ?? (connection.proxy_id ? 1 : 0);
    const personal = connection.kind === 'personal';
    const type = personal ? t('Personal', 'شخصی') : t('Bot', 'ربات');
    const title = connection.label || (personal ? t('Personal account', 'حساب شخصی') : t('Bot account', 'حساب ربات'));
    const paused =
        Boolean(connection.circuit_state && connection.circuit_state !== 'closed') ||
        (connection.cooldown_remaining_ms ?? 0) > 0;
    const delay = Math.ceil((connection.cooldown_remaining_ms ?? 0) / 1000);
    const flood = Math.ceil((connection.flood_remaining_ms ?? 0) / 1000);
    const disconnected = state === 'invalidated';
    const disconnectInfo = disconnected
        ? disconnectStatusPresentation(connection.disconnect_reason_code, locale)
        : null;
    const needsReauth = state === 'invalid_session' || (state === 'authorized' && connection.authentication_required);
    const connected = state === 'authorized' && !connection.authentication_required;
    const mode = routeStatus?.mode ?? 'unknown';
    const proxies = mode === 'proxy' ? (routeStatus?.active_proxies ?? []) : [];
    const routeLabel = {
        direct: t('Direct mode', 'حالت مستقیم'),
        external: t('External proxy', 'پروکسی خارجی'),
        idle: t('Idle', 'بدون اتصال فعال'),
        unknown: t('Unavailable', 'نامشخص'),
        proxy: t('Active proxy', 'پروکسی فعال'),
    }[mode];
    const status = connected
        ? t('Signed in', 'ورود تأیید شده')
        : state === 'pending'
          ? t('Sign-in required', 'در انتظار ورود')
          : disconnected && disconnectInfo
            ? disconnectInfo.shortLabel
            : t('Needs re-auth', 'نیاز به ورود مجدد');
    const dotClass = connected
        ? 'bg-emerald-500'
        : disconnected
          ? disconnectInfo?.tone === 'warning'
              ? 'bg-amber-500'
              : disconnectInfo?.tone === 'positive'
                ? 'bg-emerald-500/70'
                : 'bg-muted-foreground'
          : 'bg-amber-500';

    return (
        <li
            id={`telegram-connection-${id}`}
            tabIndex={-1}
            data-telegram-card={id}
            className="flex min-w-0 scroll-mt-3 flex-col gap-2 rounded-xl border border-border/80 bg-card px-3.5 py-2.5 sm:py-3 shadow-2xs focus-visible:ring-2 focus-visible:ring-ring"
        >
            <div className="flex min-w-0 items-center gap-2.5">
                <IconBadge
                    icon={personal ? UserRound : Bot}
                    tone={disconnected ? 'slate' : personal ? 'sky' : 'violet'}
                    size="md"
                />
                <div className="min-w-0 flex-1">
                    <h4 className="flex items-center text-sm font-semibold">
                        <bdi className="truncate" title={title}>
                            {title}
                        </bdi>
                    </h4>
                    <p className="mt-0.5 flex items-center gap-1 text-xs text-muted-foreground">
                        {type} · <bdi dir="ltr">#{id}</bdi>
                        {connection.is_default && (
                            <span title={t('Default', 'پیش‌فرض')}>
                                <Star aria-hidden="true" className="size-3.5 fill-amber-400 text-amber-500" />
                                <span className="sr-only">{t('Default', 'پیش‌فرض')}</span>
                            </span>
                        )}
                    </p>
                </div>
                <DropdownMenu>
                    <DropdownMenuTrigger
                        render={<Button type="button" variant="ghost" size="icon" className="-me-1 size-8 shrink-0" />}
                        disabled={busy}
                        data-telegram-menu={id}
                        aria-label={t(`Actions for ${title}`, `گزینه‌های ${title}`)}
                    >
                        <Ellipsis aria-hidden="true" />
                    </DropdownMenuTrigger>
                    <DropdownMenuContent align="end">
                        <DropdownMenuItem onSelect={() => onOpen('details')} data-telegram-details={id}>
                            <Info />
                            {t('Connection details', 'جزئیات اتصال')}
                        </DropdownMenuItem>
                        {connected && (
                            <DropdownMenuItem onSelect={() => onOpen('add-drive')}>
                                <Plus />
                                {t('Add Drive', 'افزودن درایو')}
                            </DropdownMenuItem>
                        )}
                        {!connected && !disconnected && (
                            <DropdownMenuItem onSelect={() => onOpen('drives')}>
                                <HardDrive />
                                {t('Drives', 'درایوها')}
                            </DropdownMenuItem>
                        )}
                        {paused && !disconnected && (
                            <DropdownMenuItem onSelect={onResume}>
                                <RefreshCw />
                                {t('Resume now', 'تلاش مجدد')}
                            </DropdownMenuItem>
                        )}
                        {inUse && (
                            <DropdownMenuItem onSelect={onRelease}>
                                <Unlock />
                                {t('Release lock', 'آزادسازی قفل نشست')}
                            </DropdownMenuItem>
                        )}
                        <DropdownMenuSeparator />
                        {disconnected ? (
                            <DropdownMenuItem variant="destructive" disabled={inUse} onSelect={() => onOpen('delete')}>
                                <Trash2 />
                                {t('Delete', 'حذف')}
                            </DropdownMenuItem>
                        ) : (
                            <DropdownMenuItem
                                variant="destructive"
                                data-telegram-disconnect={id}
                                onSelect={() => onOpen('disconnect')}
                            >
                                <ShieldAlert />
                                {t('Disconnect', 'قطع اتصال')}
                            </DropdownMenuItem>
                        )}
                    </DropdownMenuContent>
                </DropdownMenu>
            </div>
            <div className="space-y-1 text-xs text-muted-foreground">
                <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
                    <span
                        data-telegram-disconnect-status={disconnectInfo?.kind}
                        title={disconnectInfo?.summary}
                        className="inline-flex items-center gap-1.5 text-foreground"
                    >
                        <span className={`size-2 rounded-full ${dotClass}`} />
                        {status}
                    </span>
                    {proxyCount > 0 && (
                        <span data-telegram-proxy-count={proxyCount}>
                            · {t(proxyCount === 1 ? '1 proxy' : `${proxyCount} proxies`, `${proxyCount} پروکسی`)}
                        </span>
                    )}
                    {inUse && mode !== 'proxy' && <span>· {t('In use', 'در حال استفاده')}</span>}
                    {connection.shared_enabled && <span>· {t('Shared', 'اشتراکی')}</span>}
                </div>
                <p className="truncate" title={destination}>
                    {destination}
                </p>
                <div
                    className="flex min-w-0 items-center gap-1.5 text-xs"
                    data-telegram-active-proxy={mode}
                    title={proxies.map((proxy) => proxy.name).join(' · ') || undefined}
                >
                    <Waypoints className="size-3.5 shrink-0" aria-hidden="true" />
                    <span className="shrink-0">{proxies.length ? routeLabel : t('Route', 'مسیر')}</span>
                    {proxies.length ? (
                        <span className="flex min-w-0 flex-wrap gap-1">
                            {proxies.map((proxy) => (
                                <bdi
                                    key={proxy.id}
                                    className="max-w-full truncate rounded-md bg-emerald-500/10 px-1.5 py-0.5 font-medium text-emerald-800 dark:text-emerald-300"
                                >
                                    {proxy.name}
                                </bdi>
                            ))}
                        </span>
                    ) : (
                        <span className="truncate text-foreground">{routeLabel}</span>
                    )}
                </div>
                {paused && (
                    <p className="text-amber-700 dark:text-amber-300">
                        {connection.circuit_state === 'half_open'
                            ? t('Checking', 'در حال بررسی')
                            : t('Temporarily paused', 'توقف موقت')}{' '}
                        {delay > 0 && t(`(${delay}s)`, `(${delay} ثانیه)`)}
                    </p>
                )}
                {flood > 0 && <p>{t(`Rate limit ${flood}s`, `محدودیت موقت ${flood} ثانیه`)}</p>}
            </div>
            <div className="mt-auto flex flex-wrap items-center gap-2 border-t border-border/60 pt-2">
                {disconnected ? (
                    <Button
                        type="button"
                        variant="outline"
                        size="sm"
                        className="flex-1 text-xs"
                        disabled={busy || inUse}
                        onClick={onReconnect}
                    >
                        <RefreshCw />
                        {t('Reconnect', 'اتصال مجدد')}
                    </Button>
                ) : (
                    <>
                        <Button
                            type="button"
                            size="sm"
                            className="flex-1 text-xs"
                            disabled={busy}
                            variant="outline"
                            data-telegram-edit={id}
                            onClick={() => onOpen('edit')}
                        >
                            <Settings2 />
                            {t('Edit', 'ویرایش')}
                        </Button>
                        {connected ? (
                            <Button
                                type="button"
                                variant="secondary"
                                className="flex-1 text-xs"
                                size="sm"
                                disabled={busy}
                                data-telegram-drives={id}
                                onClick={() => onOpen('drives')}
                            >
                                <HardDrive />
                                {t('Drives', 'درایوها')} ({driveCount})
                            </Button>
                        ) : state === 'pending' ? (
                            <Button
                                type="button"
                                className="flex-1 text-xs"
                                size="sm"
                                disabled={busy}
                                onClick={() => onOpen('sign-in')}
                            >
                                <LogIn />
                                {t('Sign in', 'ورود')}
                            </Button>
                        ) : needsReauth ? (
                            <Button
                                type="button"
                                className="flex-1 text-xs"
                                size="sm"
                                disabled={busy}
                                data-telegram-reconnect={id}
                                onClick={onReconnect}
                            >
                                <RefreshCw />
                                {t('Reconnect', 'اتصال مجدد')}
                            </Button>
                        ) : (
                            <Button
                                type="button"
                                variant="secondary"
                                className="flex-1 text-xs"
                                size="sm"
                                disabled={busy}
                                onClick={() => onOpen('details')}
                            >
                                <Info />
                                {t('Details', 'جزئیات')}
                            </Button>
                        )}
                    </>
                )}
            </div>
        </li>
    );
}
