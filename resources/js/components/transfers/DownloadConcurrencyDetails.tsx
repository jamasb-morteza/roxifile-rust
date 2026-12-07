import { formatByteCount } from '../../lib/byte-units';

export type DownloadObservation = {
    configured: number;
    effective: number;
    phase: 'dispatched' | 'drained';
    committed_bytes: number | null;
    elapsed_ms: number | null;
    bytes_per_second: number | null;
};

export default function DownloadConcurrencyDetails({
    observation,
    age,
    t,
}: {
    observation?: DownloadObservation | null;
    age?: number | null;
    t: (en: string, fa: string) => string;
}) {
    if (!observation)
        return <p>{t('No recent download worker observation.', 'مشاهده اخیر از کارگر دانلود در دسترس نیست.')}</p>;
    const na = t('Not applied to download reads', 'برای خواندن دانلود اعمال نمی‌شود');
    return (
        <div className="mt-2 space-y-2">
            <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-3 gap-y-1">
                <dt>{t('Configured concurrency', 'همزمانی تنظیم‌شده')}</dt>
                <dd>{observation.configured}</dd>
                <dt>{t('Effective concurrency', 'همزمانی مؤثر')}</dt>
                <dd>{observation.effective}</dd>
                <dt>{t('Batch status', 'وضعیت دسته')}</dt>
                <dd>
                    {observation.phase === 'drained'
                        ? t('Drained', 'پایان‌یافته')
                        : t('Dispatched (last observed)', 'ارسال‌شده (آخرین مشاهده)')}
                </dd>
                <dt>{t('Reduction reason', 'دلیل کاهش')}</dt>
                <dd>
                    {observation.effective < observation.configured
                        ? t('Remaining chunks', 'قطعه‌های باقی‌مانده')
                        : t('None observed', 'موردی مشاهده نشد')}
                </dd>
                <dt>{t('Active part claims', 'ادعاهای فعال بخش')}</dt>
                <dd>{t('Not applicable — read-only', 'نامرتبط — فقط خواندن')}</dd>
                <dt>{t('Adaptive concurrency', 'همزمانی تطبیقی')}</dt>
                <dd>{t('Fixed read width', 'عرض ثابت خواندن')}</dd>
                <dt>{t('Global / Account / Connection / DC', 'سراسری / حساب / اتصال / دیتاسنتر')}</dt>
                <dd>{na}</dd>
                <dt>{t('Music playback', 'پخش موسیقی')}</dt>
                <dd>{na}</dd>
                {observation.bytes_per_second != null && (
                    <>
                        <dt>{t('Measured batch speed', 'سرعت اندازه‌گیری‌شده دسته')}</dt>
                        <dd dir="ltr" className="text-start">
                            {formatByteCount(BigInt(observation.bytes_per_second))}/s
                        </dd>
                    </>
                )}
            </dl>
            <p>
                {t(
                    'Last observed remote read batch, not a live socket count.',
                    'آخرین دسته خواندن از تلگرام، نه تعداد لحظه‌ای سوکت‌ها.',
                )}
                {age != null ? ' · ' + age + ' ' + t('s ago', 'ثانیه قبل') : ''}
            </p>
        </div>
    );
}
