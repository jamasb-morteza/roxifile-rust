import { ArrowDown, ArrowUp, Trash2, Waypoints } from 'lucide-react';
import { Button } from '@/components/ui/button';
import { Label } from '@/components/ui/label';
import { AppSelect } from '@/components/ui/select';
import { useAccountText } from '@/components/account/AccountFields';

export interface TelegramProxyOption {
    id: string;
    name: string;
    enabled: boolean;
    host: string;
    port: number;
}

type Props = {
    connectionId: string;
    options: TelegramProxyOption[];
    status: 'loading' | 'ready' | 'failed';
    directLoginAllowed?: boolean;
    onReload: () => void;
    value: string[];
    failureLimit: number;
    disabled?: boolean;
    onChange: (ids: string[]) => void;
    onFailureLimitChange: (limit: number) => void;
};

export function TelegramProxyRouteEditor({
    connectionId,
    options,
    status,
    directLoginAllowed,
    onReload,
    value,
    failureLimit,
    disabled = false,
    onChange,
    onFailureLimitChange,
}: Props) {
    const t = useAccountText();
    const eligible = options.filter((proxy) => proxy.enabled);
    const remaining = eligible.filter((proxy) => !value.includes(proxy.id));

    function move(index: number, direction: -1 | 1) {
        const next = index + direction;
        if (next < 0 || next >= value.length) return;
        const ids = [...value];
        [ids[index], ids[next]] = [ids[next], ids[index]];
        onChange(ids);
    }

    return (
        <fieldset
            className="space-y-3 rounded-xl border border-border/75 bg-muted/20 p-3"
            data-telegram-proxy-list={connectionId}
        >
            <legend className="px-1 text-sm font-medium">{t('Connection routes', 'مسیرهای اتصال')}</legend>
            {status === 'failed' && (
                <div
                    role="alert"
                    className="flex flex-wrap items-center justify-between gap-2 text-xs text-destructive"
                >
                    {t('Could not load saved proxies.', 'فهرست پروکسی‌ها دریافت نشد.')}
                    <Button type="button" size="sm" variant="outline" onClick={onReload} disabled={disabled}>
                        {t('Retry', 'تلاش دوباره')}
                    </Button>
                </div>
            )}
            <p className="text-xs text-muted-foreground" aria-live="polite">
                {value.length
                    ? t(
                          'Proxies are tried in order. If all fail, the connection stops.',
                          'پروکسی‌ها به‌ترتیب امتحان می‌شوند. اگر هیچ‌کدام وصل نشوند، اتصال متوقف می‌شود.',
                      )
                    : directLoginAllowed === false
                      ? t(
                            'Direct sign-in is disabled. Select an active proxy before signing in.',
                            'ورود مستقیم غیرفعال است. پیش از ورود، یک پروکسی فعال انتخاب کنید.',
                        )
                      : directLoginAllowed
                        ? t(
                              'With no proxy selected, Telegram sign-in uses a direct connection.',
                              'اگر پروکسی انتخاب نکنید، ورود به تلگرام با اتصال مستقیم انجام می‌شود.',
                          )
                        : t('Direct sign-in requires server permission.', 'ورود مستقیم به اجازهٔ سرور نیاز دارد.')}
            </p>
            <ol className="space-y-1.5" aria-label={t('Proxy priority order', 'ترتیب اولویت پروکسی‌ها')}>
                {value.map((id, index) => {
                    const proxy = options.find((item) => item.id === id);
                    return (
                        <li
                            key={id}
                            className="flex min-w-0 items-center gap-2 rounded-lg border border-border/70 bg-card px-2 py-1.5 text-xs"
                            data-telegram-proxy-route={id}
                        >
                            <span className="grid size-5 shrink-0 place-items-center rounded-full bg-primary/10 font-semibold text-primary">
                                {index + 1}
                            </span>
                            <span className="min-w-0 flex-1 truncate" dir="auto">
                                {proxy?.name ?? t(`Proxy #${id}`, `پروکسی شمارهٔ ${id}`)}
                            </span>
                            {proxy && !proxy.enabled && (
                                <span className="shrink-0 text-amber-700 dark:text-amber-300">
                                    {t('Disabled', 'غیرفعال')}
                                </span>
                            )}
                            {!proxy && status === 'ready' && (
                                <span className="shrink-0 text-destructive">{t('Unavailable', 'ناموجود')}</span>
                            )}
                            <span className="hidden max-w-32 truncate text-muted-foreground sm:inline" dir="ltr">
                                {proxy ? `${proxy.host}:${proxy.port}` : ''}
                            </span>
                            <Button
                                type="button"
                                size="icon"
                                className="size-7"
                                variant="ghost"
                                aria-label={t('Move up', 'انتقال به بالا')}
                                data-telegram-proxy-up={id}
                                disabled={disabled || index === 0}
                                onClick={() => move(index, -1)}
                            >
                                <ArrowUp />
                            </Button>
                            <Button
                                type="button"
                                size="icon"
                                className="size-7"
                                variant="ghost"
                                aria-label={t('Move down', 'انتقال به پایین')}
                                data-telegram-proxy-down={id}
                                disabled={disabled || index === value.length - 1}
                                onClick={() => move(index, 1)}
                            >
                                <ArrowDown />
                            </Button>
                            <Button
                                type="button"
                                size="icon"
                                className="size-7"
                                variant="ghost"
                                aria-label={t('Remove proxy', 'حذف پروکسی')}
                                data-telegram-proxy-remove={id}
                                disabled={disabled}
                                onClick={() => onChange(value.filter((item) => item !== id))}
                            >
                                <Trash2 />
                            </Button>
                        </li>
                    );
                })}
            </ol>
            <div className="flex flex-wrap items-end gap-2">
                <div className="min-w-40 flex-1 space-y-1">
                    <Label htmlFor={`tg-proxy-add-${connectionId}`} className="text-xs">
                        {t('Add proxy', 'افزودن پروکسی')}
                    </Label>
                    <AppSelect
                        id={`tg-proxy-add-${connectionId}`}
                        data-telegram-proxy-add
                        aria-label={t('Add proxy', 'افزودن پروکسی')}
                        disabled={disabled || status !== 'ready' || remaining.length === 0 || value.length >= 10}
                        value=""
                        onValueChange={(nextValue) => {
                            if (nextValue) onChange([...value, nextValue]);
                        }}
                        options={[
                            {
                                value: '',
                                label:
                                    status === 'loading'
                                        ? t('Loading…', 'در حال دریافت…')
                                        : status === 'failed'
                                          ? t('List unavailable', 'فهرست در دسترس نیست')
                                          : value.length >= 10
                                            ? t('10 proxies selected', '۱۰ پروکسی انتخاب شده')
                                            : remaining.length
                                              ? t('Choose a saved proxy', 'انتخاب پروکسی ذخیره‌شده')
                                              : t('No more enabled proxies', 'پروکسی فعال دیگری نیست'),
                            },
                            ...remaining.map((proxy) => ({
                                value: proxy.id,
                                label: `${proxy.name} (${proxy.host}:${proxy.port})`,
                            })),
                        ]}
                    />
                </div>
                {status === 'ready' && !options.length && (
                    <span className="inline-flex items-center gap-1 text-xs text-muted-foreground">
                        <Waypoints className="size-3.5" />
                        {t(
                            'Create a proxy profile in the Proxies section first.',
                            'ابتدا در بخش پروکسی‌ها یک پروفایل بسازید.',
                        )}
                    </span>
                )}
                <div className="w-32 space-y-1">
                    <Label htmlFor={`tg-proxy-failure-limit-${connectionId}`} className="text-xs">
                        {t('Attempts per proxy', 'تلاش برای هر پروکسی')}
                    </Label>
                    <input
                        id={`tg-proxy-failure-limit-${connectionId}`}
                        data-telegram-proxy-failure-limit
                        type="number"
                        min={1}
                        max={10}
                        step={1}
                        key={connectionId}
                        defaultValue={failureLimit}
                        required
                        disabled={disabled}
                        onChange={(event) => {
                            if (event.target.validity.valid) onFailureLimitChange(event.target.valueAsNumber);
                        }}
                        className="h-9 w-full rounded-lg border border-input bg-background px-2 text-sm"
                    />
                </div>
            </div>
            <p className="text-[11px] text-muted-foreground">
                {t(
                    'Choose 1 to 10 attempts per proxy. The default is 3.',
                    'بعد از این تعداد تلاش ناموفق، نوبت پروکسی بعدی است. از ۱ تا ۱۰، پیش‌فرض ۳.',
                )}
            </p>
        </fieldset>
    );
}
