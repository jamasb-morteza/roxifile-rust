import { formatByteCount } from '../../lib/byte-units';

type Scope = { configured: number; granted: number | null };

export type ConcurrencyObservation = {
    requested: number;
    worker_cap: number;
    effective: number;
    adaptive_target: number | null;
    reasons: string[];
    music_pressure: string;
    music_cap: number | null;
    measured_batch?: { acknowledged_bytes: number; elapsed_ms: number; bytes_per_second: number } | null;
    global: Scope;
    account: Scope;
    connection: Scope;
    dc: Scope;
};

const reasons: Record<string, [string, string]> = {
    adaptive_warmup: ['Adaptive warm-up', 'شروع محافظه‌کارانه تطبیقی'],
    adaptive_feedback: ['Adaptive feedback', 'بازخورد تطبیقی'],
    adaptive_probe: ['Adaptive probe', 'آزمون ظرفیت تطبیقی'],
    retry_history: ['Retry history', 'سابقه تلاش مجدد'],
    route_changed: ['Route changed', 'تغییر مسیر'],
    memory_pressure: ['Memory pressure', 'فشار حافظه'],
    proxy_degraded: ['Proxy degraded', 'افت کیفیت پراکسی'],
    music_playback: ['Music playback', 'پخش موسیقی'],
    music_buffer_risk: ['Music buffer at risk', 'خطر کمبود بافر موسیقی'],
    transfer_window: ['Transfer window', 'پنجره انتقال'],
    configured_scope_cap: ['Configured scope cap', 'سقف تنظیم‌شده محدوده'],
    ready_parts_or_window: ['Ready parts / transfer window', 'بخش‌های آماده / پنجره انتقال'],
    competing_upload: ['Competing upload', 'آپلود همزمان دیگر'],
    flood_wait: ['Flood wait', 'انتظار محدودیت تلگرام'],
    provider_review: ['Provider review', 'بررسی سرویس‌دهنده'],
    capacity_feedback: ['Capacity feedback', 'بازخورد ظرفیت'],
    throughput_feedback: ['Throughput feedback', 'بازخورد نرخ انتقال'],
    probe_backoff: ['Probe backoff', 'عقب‌نشینی آزمون ظرفیت'],
    batch_cap: ['Batch cap', 'سقف دسته'],
    connection_capacity: ['Connection capacity', 'ظرفیت اتصال'],
    account_capacity: ['Account capacity', 'ظرفیت حساب'],
    dc_capacity: ['DC capacity', 'ظرفیت دیتاسنتر'],
    global_capacity: ['Global capacity', 'ظرفیت سراسری'],
};

export default function ConcurrencyDetails({
    configured,
    claims,
    observation,
    age,
    t,
}: {
    configured: number;
    claims: number;
    observation?: ConcurrencyObservation | null;
    age?: number | null;
    t: (en: string, fa: string) => string;
}) {
    const unavailable = t('Unavailable', 'در دسترس نیست');
    const scopes = [
        ['Global', 'سراسری', observation?.global],
        ['Account', 'حساب', observation?.account],
        ['Connection', 'اتصال', observation?.connection],
        ['DC', 'دیتاسنتر', observation?.dc],
    ] as const;
    return (
        <div className="mt-2 space-y-2 text-muted-foreground">
            <p>
                {t('Configured concurrency', 'همزمانی تنظیم‌شده')}: {configured} ·{' '}
                <span
                    title={t(
                        'Unacknowledged claims under the current unexpired transfer lease; may remain visible until the lease expires after worker interruption.',
                        'ادعاهای تأییدنشده در اجاره فعال انتقال؛ پس از قطع کارگر ممکن است تا پایان اجاره باقی بماند.',
                    )}
                >
                    {t('Active part claims', 'ادعاهای فعال بخش')}: {claims}
                </span>
            </p>
            <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-3 gap-y-1">
                <dt>{t('Effective concurrency', 'همزمانی مؤثر')}</dt>
                <dd className="font-medium tabular-nums text-foreground">{observation?.effective ?? unavailable}</dd>
                {observation && (
                    <>
                        <dt>{t('Adaptive concurrency', 'همزمانی تطبیقی')}</dt>
                        <dd>{observation.adaptive_target ?? t('Fixed mode', 'حالت ثابت')}</dd>
                        <dt>{t('Worker cap', 'سقف کارگر')}</dt>
                        <dd>{observation.worker_cap}</dd>
                        <dt>{t('Requested width', 'عرض درخواستی')}</dt>
                        <dd>{observation.requested}</dd>
                        <dt>{t('Reduction reasons', 'دلایل کاهش')}</dt>
                        <dd>
                            {observation.reasons.length
                                ? observation.reasons
                                      .map((reason) => (reasons[reason] ? t(...reasons[reason]) : reason))
                                      .join(' · ')
                                : t('None observed', 'موردی مشاهده نشد')}
                        </dd>
                        <dt>{t('Music playback', 'پخش موسیقی')}</dt>
                        <dd>
                            {observation.music_pressure === 'at_risk'
                                ? t('Buffer at risk', 'خطر کمبود بافر')
                                : observation.music_pressure === 'active'
                                  ? t('Active', 'فعال')
                                  : observation.music_pressure === 'idle'
                                    ? t('No pressure observed', 'بدون فشار مشاهده‌شده')
                                    : t('Not applied', 'اعمال نشده')}
                            {observation.music_cap != null
                                ? ' · ' + t('Width cap', 'سقف همزمانی') + ': ' + observation.music_cap
                                : ''}
                        </dd>
                        {observation.measured_batch && (
                            <>
                                <dt>{t('Measured batch speed', 'سرعت اندازه‌گیری‌شده دسته')}</dt>
                                <dd dir="ltr" className="text-start tabular-nums">
                                    {formatByteCount(BigInt(observation.measured_batch.bytes_per_second))}/s
                                </dd>
                            </>
                        )}
                    </>
                )}
            </dl>
            {observation ? (
                <>
                    <p>{t('Scope limits (granted / configured)', 'محدودیت‌ها (مجوز گرفته‌شده / تنظیم‌شده)')}</p>
                    <dl className="grid grid-cols-2 gap-x-3 gap-y-1">
                        {scopes.map(([en, fa, scope]) => (
                            <div key={en} className="flex items-center justify-between gap-1">
                                <dt>{t(en, fa)}</dt>
                                <dd className="tabular-nums" dir="ltr">
                                    {scope?.granted ?? '—'} / {scope?.configured ?? '—'}
                                </dd>
                            </div>
                        ))}
                    </dl>
                    <p>
                        {t(
                            'Last worker admission, not live RPC count. Measured speed does not quantify music-caused loss.',
                            'آخرین تصمیم واقعی کارگر، نه تعداد لحظه‌ای RPC. سرعت اندازه‌گیری‌شده میزان افت ناشی از موسیقی را مشخص نمی‌کند.',
                        )}
                        {age != null ? ' · ' + age + ' ' + t('s ago', 'ثانیه قبل') : ''}
                    </p>
                </>
            ) : (
                <p>{t('No recent worker observation.', 'مشاهده اخیر از کارگر در دسترس نیست.')}</p>
            )}
        </div>
    );
}
