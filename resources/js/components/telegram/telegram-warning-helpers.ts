export const TELEGRAM_ATTENTION_EVENT = 'roxifile:telegram-attention';
export const TELEGRAM_CONNECTIONS_CHANGED_EVENT = 'roxifile:telegram-connections-changed';

export type WarningConnection = {
    id: string;
    kind: string;
    label: string;
    state: string;
    account_id: string | null;
    has_verified_phone?: boolean;
    managed?: boolean;
    home_dc: number | null;
    in_use: boolean;
    proxy_id: string | null;
    proxy_ids?: string[];
    authentication_required: boolean;
    dc_migration_required: boolean;
    circuit_state: string;
    cooldown_remaining_ms: number | null;
    cooldown_reason: string | null;
    flood_remaining_ms: number | null;
};

export type WarningConnectionsPayload = {
    live_auth_enabled: boolean;
    direct_login_allowed: boolean;
    is_admin?: boolean;
    connections: WarningConnection[];
};

export type WarningRouteStatus = {
    id: string;
    in_use: boolean;
    mode: string;
    active_proxies: { id: string; name: string }[];
};

export type StepStatus = 'done' | 'active' | 'warning' | 'error' | 'pending';

export type ConnectionStep = {
    id: 'route' | 'session' | 'signin' | 'ready';
    status: StepStatus;
    title: string;
    detail: string;
};

export type ConnectionRecoveryAction =
    | 'configure_route'
    | 'reconnect'
    | 'sign_in'
    | 'reset_circuit'
    | 'release_lock'
    | 'review_migration'
    | 'wait_flood'
    | 'retry_playback'
    | 'none';

type AccountConnection = Pick<
    WarningConnection,
    'id' | 'account_id' | 'kind' | 'state' | 'managed' | 'authentication_required' | 'dc_migration_required'
>;

export function activeTelegramConnection<T extends AccountConnection>(connections: T[], current: AccountConnection) {
    if (!current.account_id || current.kind !== 'personal' || current.managed) return undefined;
    return connections.find(
        (candidate) =>
            candidate.id !== current.id &&
            candidate.account_id === current.account_id &&
            candidate.kind === 'personal' &&
            !candidate.managed &&
            candidate.state === 'authorized' &&
            !candidate.authentication_required &&
            !candidate.dc_migration_required,
    );
}

export function connectionNeedsAttention(conn: WarningConnection, playbackState?: string | null): boolean {
    if (conn.state === 'invalidated' || conn.state === 'invalid_session' || conn.state === 'pending') return true;
    if (conn.authentication_required || conn.dc_migration_required) return true;
    if (conn.circuit_state && conn.circuit_state !== 'closed') return true;
    if ((conn.cooldown_remaining_ms ?? 0) > 0) return true;
    if ((conn.flood_remaining_ms ?? 0) > 0) return true;
    if (playbackState === 'busy' && conn.in_use) return true;
    return false;
}

export function pickWarningConnection(
    connections: WarningConnection[],
    targetId?: string | null,
    playbackState?: string | null,
): WarningConnection | null {
    if (targetId) {
        const matched = connections.find((c) => c.id === targetId);
        if (matched) return matched;
    }
    return connections.find((c) => connectionNeedsAttention(c, playbackState)) ?? null;
}

export function buildConnectionSteps(
    conn: WarningConnection,
    opts: {
        directLoginAllowed: boolean;
        liveAuthEnabled: boolean;
        routeStatus?: WarningRouteStatus | null;
        playbackState?: string | null;
        locale: 'en' | 'fa';
    },
): { steps: ConnectionStep[]; primaryAction: ConnectionRecoveryAction; summary: string } {
    const t = (en: string, fa: string) => (opts.locale === 'fa' ? fa : en);
    const hasProxy = (conn.proxy_ids?.length ?? 0) > 0 || Boolean(conn.proxy_id);
    const routeAvailable = hasProxy || opts.directLoginAllowed;
    const isAuthorized = conn.state === 'authorized';
    const isPending = conn.state === 'pending';
    const isDisconnected = conn.state === 'invalidated' || conn.state === 'invalid_session';
    const circuitBlocked = Boolean(conn.circuit_state && conn.circuit_state !== 'closed');
    const cooldownSec = Math.ceil((conn.cooldown_remaining_ms ?? 0) / 1000);
    const floodSec = Math.ceil((conn.flood_remaining_ms ?? 0) / 1000);
    const isBusy = opts.playbackState === 'busy' && conn.in_use;

    const routeDetail = !routeAvailable
        ? t(
              'Direct sign-in is disabled and no proxy is assigned.',
              'ورود مستقیم غیرفعال است و هیچ پروکسی انتخاب نشده است.',
          )
        : conn.dc_migration_required
          ? t('Telegram reported a data center redirect requiring review.', 'تلگرام تغییر مرکز داده را گزارش کرده است.')
          : opts.routeStatus?.mode === 'proxy' && opts.routeStatus.active_proxies.length > 0
            ? t(
                  `Using proxy: ${opts.routeStatus.active_proxies.map((p) => p.name).join(', ')}`,
                  `پروکسی فعال: ${opts.routeStatus.active_proxies.map((p) => p.name).join('، ')}`,
              )
            : hasProxy
              ? t('Assigned proxy route is configured.', 'مسیر پروکسی تنظیم شده است.')
              : t('Direct connection permitted by server.', 'اتصال مستقیم توسط سرور مجاز است.');

    const routeStep: ConnectionStep = {
        id: 'route',
        status: !routeAvailable ? 'error' : conn.dc_migration_required ? 'warning' : 'done',
        title: t('Network route & proxy', 'مسیر شبکه و پروکسی'),
        detail: routeDetail,
    };

    let sessionStep: ConnectionStep;
    let primaryAction: ConnectionRecoveryAction = 'none';
    let summary = t('Connection is healthy.', 'اتصال تلگرام سالم است.');

    if (isDisconnected || conn.authentication_required) {
        sessionStep = {
            id: 'session',
            status: 'error',
            title: t('Telegram session', 'وضعیت نشست تلگرام'),
            detail:
                conn.state === 'invalidated'
                    ? t('This session was disconnected.', 'این نشست قطع شده است.')
                    : conn.state === 'invalid_session'
                      ? t(
                            'This Telegram session expired or became invalid.',
                            'این نشست تلگرام نامعتبر یا منقضی شده است.',
                        )
                      : t(
                            'Telegram requires re-authentication for this session.',
                            'تلگرام نیاز به ورود مجدد برای این نشست دارد.',
                        ),
        };
        primaryAction = 'reconnect';
        summary = t('Reconnect this account to sign in again.', 'برای ادامه، این حساب را دوباره متصل و وارد شوید.');
    } else if (conn.dc_migration_required) {
        sessionStep = {
            id: 'session',
            status: 'warning',
            title: t('Telegram session', 'وضعیت نشست تلگرام'),
            detail: t('Data center change requires administrator review.', 'تغییر مرکز داده نیاز به بررسی مدیر دارد.'),
        };
        primaryAction = 'review_migration';
        summary = t('A Telegram data center change requires review.', 'تغییر مرکز دادهٔ تلگرام نیاز به بررسی دارد.');
    } else if (floodSec > 0) {
        sessionStep = {
            id: 'session',
            status: 'warning',
            title: t('Telegram session', 'وضعیت نشست تلگرام'),
            detail: t(
                `Rate-limited by Telegram (${floodSec}s left).`,
                `محدودیت موقت تلگرام (${floodSec} ثانیه باقی مانده).`,
            ),
        };
        primaryAction = 'wait_flood';
        summary = t(`Wait ${floodSec}s before retrying.`, `لطفاً ${floodSec} ثانیه دیگر دوباره تلاش کنید.`);
    } else if (circuitBlocked || cooldownSec > 0) {
        sessionStep = {
            id: 'session',
            status: 'warning',
            title: t('Telegram session', 'وضعیت نشست تلگرام'),
            detail:
                cooldownSec > 0
                    ? t(
                          `Connection paused after errors (${cooldownSec}s cooldown).`,
                          `اتصال پس از خطا موقتاً متوقف است (${cooldownSec} ثانیه).`,
                      )
                    : t('Circuit breaker is open for this connection.', 'مدار حفاظتی این اتصال باز شده است.'),
        };
        primaryAction = 'reset_circuit';
        summary = t('Reset protection state to resume requests.', 'برای ادامه، وضعیت حفاظتی اتصال را بازنشانی کنید.');
    } else if (isBusy) {
        sessionStep = {
            id: 'session',
            status: 'warning',
            title: t('Telegram session', 'وضعیت نشست تلگرام'),
            detail: t(
                'Another process is currently holding this connection.',
                'فرآیند دیگری هم‌اکنون از این اتصال استفاده می‌کند.',
            ),
        };
        primaryAction = 'release_lock';
        summary = t(
            'Wait briefly or release a stale lock if stuck.',
            'کمی صبر کنید یا در صورت گیر کردن، قفل را آزاد کنید.',
        );
    } else if (isPending) {
        sessionStep = {
            id: 'session',
            status: 'active',
            title: t('Telegram session', 'وضعیت نشست تلگرام'),
            detail: t('Ready for interactive sign-in.', 'آمادهٔ ورود تعاملی به تلگرام.'),
        };
        primaryAction = routeAvailable && opts.liveAuthEnabled ? 'sign_in' : 'configure_route';
        summary = routeAvailable
            ? t('Finish signing in right here.', 'ورود به تلگرام را همین‌جا کامل کنید.')
            : t('Select a proxy before signing in.', 'پیش از ورود، یک پروکسی تنظیم کنید.');
    } else if (isAuthorized) {
        sessionStep = {
            id: 'session',
            status: 'done',
            title: t('Telegram session', 'وضعیت نشست تلگرام'),
            detail: conn.home_dc
                ? t(`Authorized on DC${conn.home_dc}.`, `تأییدشده روی DC${conn.home_dc}.`)
                : t('Authorized session active.', 'نشست تأییدشده فعال است.'),
        };
    } else {
        sessionStep = {
            id: 'session',
            status: 'warning',
            title: t('Telegram session', 'وضعیت نشست تلگرام'),
            detail: t('Check connection status in settings.', 'وضعیت اتصال را در تنظیمات بررسی کنید.'),
        };
    }

    const signInStep: ConnectionStep = {
        id: 'signin',
        status:
            isAuthorized && !conn.authentication_required && !conn.dc_migration_required
                ? 'done'
                : isPending
                  ? routeAvailable && opts.liveAuthEnabled
                      ? 'active'
                      : 'warning'
                  : 'pending',
        title: t('Sign in & verify', 'ورود و تأیید حساب'),
        detail:
            isAuthorized && !conn.authentication_required && !conn.dc_migration_required
                ? t('Account identity verified.', 'هویت حساب تأیید شده است.')
                : isPending
                  ? opts.liveAuthEnabled
                      ? t('Verify with phone code or Telegram link.', 'با کد پیامکی یا لینک تلگرام وارد شوید.')
                      : t('Live sign-in is disabled on this server.', 'ورود زنده روی این سرور غیرفعال است.')
                  : t('Available after reconnecting the session.', 'پس از اتصال مجدد نشست فعال می‌شود.'),
    };

    const isHealthy =
        isAuthorized &&
        !conn.authentication_required &&
        !conn.dc_migration_required &&
        !circuitBlocked &&
        cooldownSec <= 0 &&
        floodSec <= 0 &&
        !isBusy;

    if (isHealthy) {
        primaryAction = 'retry_playback';
    }

    const readyStep: ConnectionStep = {
        id: 'ready',
        status: isHealthy ? 'done' : 'pending',
        title: t('Ready for playback & files', 'آماده برای پخش و فایل‌ها'),
        detail: isHealthy
            ? t(
                  'You can play tracks and access files now.',
                  'اکنون می‌توانید موسیقی پخش کنید و به فایل‌ها دسترسی داشته باشید.',
              )
            : t(
                  'Playback resumes once the steps above are green.',
                  'پس از سبز شدن مراحل بالا، پخش دوباره برقرار می‌شود.',
              ),
    };

    return {
        steps: [routeStep, sessionStep, signInStep, readyStep],
        primaryAction,
        summary,
    };
}
