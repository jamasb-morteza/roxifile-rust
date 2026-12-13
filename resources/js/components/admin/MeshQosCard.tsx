import { useEffect, useState } from 'react';
import { useAccountText } from '@/components/account/AccountFields';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { json, mutate, RequestError } from '@/lib/catalog-ui';
import { storageSize } from '@/lib/storage-usage';

type Policy = {
    revision: number;
    global_limit: number;
    account_limit: number;
    direction_limit: number;
    peer_limit: number;
    free_reserve_mib: number;
    upload_mib: number;
    download_mib: number;
    adaptive_enabled: boolean;
    fleet_mib: number;
};
type Snapshot = {
    policy: Policy;
    sampled_at: number;
    occupied: number;
    available: number;
    draining: number;
    queued: number;
    queued_high: number;
    queued_normal: number;
    queued_low: number;
    backpressure_agents: number;
    interactive_agents: number;
    fleet_agents: number;
    bandwidth_leases: number;
    lease_wait_agents: number;
    leased_upload_bps: string;
    leased_download_bps: string;
    music_agents: number;
    music_risk_agents: number;
    admitted: number;
    reserved_bytes: string;
    transferred_bytes: string;
    saturated_accounts: number;
    saturated_outgoing: number;
    saturated_incoming: number;
    saturated_peers: number;
    online_quic_agents: number;
    reporting_agents: number;
    outdated_agents: number;
    upload_bps: string | null;
    download_bps: string | null;
    min_upload_limit: number | null;
    max_upload_limit: number | null;
    min_download_limit: number | null;
    max_download_limit: number | null;
    paced_agents: number;
    locally_paced_agents: number;
    centrally_paced_agents: number;
};

function rate(value: string | number | null) {
    return value == null ? '—' : storageSize(BigInt(value)) + '/s';
}
function rateRange(min: number | null, max: number | null) {
    return min === max ? rate(min) : rate(min) + ' – ' + rate(max);
}

export default function MeshQosCard() {
    const t = useAccountText();
    const [sample, setSample] = useState<Snapshot | null>(null);
    const [draft, setDraft] = useState<Policy | null>(null);
    const [password, setPassword] = useState('');
    const [saving, setSaving] = useState(false);
    const [stale, setStale] = useState(false);
    const [message, setMessage] = useState('');
    useEffect(() => {
        let stopped = false;
        let timer: ReturnType<typeof setTimeout>;
        const controller = new AbortController();
        async function poll() {
            if (!document.hidden) {
                try {
                    const value = await json<Snapshot>('/admin/mesh-qos', {
                        signal: controller.signal,
                        cache: 'no-store',
                    });
                    if (!stopped) {
                        setSample(value);
                        setStale(false);
                    }
                } catch {
                    if (!stopped) setStale(true);
                }
            }
            if (!stopped) timer = setTimeout(poll, 5000);
        }
        void poll();
        return () => {
            stopped = true;
            clearTimeout(timer);
            controller.abort();
        };
    }, []);
    const fields = [
        ['global_limit', t('Global slots', 'ظرفیت سراسری'), 1, 256],
        ['account_limit', t('Per account', 'هر حساب'), 1, 256],
        ['direction_limit', t('Per device direction', 'هر جهت دستگاه'), 1, 256],
        ['peer_limit', t('Per peer pair', 'هر جفت دستگاه'), 1, 256],
        ['upload_mib', t('Agent upload ceiling (MiB/s)', 'سقف ارسال Agent (MiB/s)'), 1, 1024],
        ['download_mib', t('Agent download ceiling (MiB/s)', 'سقف دریافت Agent (MiB/s)'), 1, 1024],
        [
            'fleet_mib',
            t(
                'Fleet budget per direction (MiB/s; 0 = off, 32+ = on)',
                'بودجه سراسری هر جهت (MiB/s؛ ۰ خاموش، حداقل ۳۲)',
            ),
            0,
            16384,
        ],
        ['free_reserve_mib', t('Free space floor (MiB)', 'حداقل فضای آزاد (MiB)'), 64, 1048576],
    ] as const;
    async function save(event: React.FormEvent) {
        event.preventDefault();
        if (!draft || saving) return;
        setSaving(true);
        setMessage('');
        try {
            await mutate<Policy>('/admin/mesh-qos', 'PATCH', { ...draft, password });
            setDraft(null);
            setMessage(
                t(
                    'Saved. New admissions use the policy; existing reservations are preserved.',
                    'ذخیره شد. سیاست جدید برای پذیرش‌های بعدی اعمال می‌شود.',
                ),
            );
            setStale(true);
        } catch (error) {
            setMessage(
                error instanceof RequestError && error.status === 409
                    ? t(
                          'Policy changed. Cancel and reopen the editor.',
                          'سیاست تغییر کرده است. ویرایش را لغو و دوباره باز کنید.',
                      )
                    : t(
                          'Save failed. Check your password and limits.',
                          'ذخیره ناموفق بود. رمز عبور و سقف‌ها را بررسی کنید.',
                      ),
            );
        } finally {
            setPassword('');
            setSaving(false);
        }
    }
    const metrics = sample
        ? [
              [t('Occupied / configured', 'اشغال‌شده / تنظیم‌شده'), `${sample.occupied} / ${sample.policy.global_limit}`],
              [t('Available global slots', 'ظرفیت آزاد سراسری'), sample.available],
              [t('Queued (scoped Mesh)', 'در صف (Mesh محافظت‌شده)'), sample.queued],
              [t('Admitted (scoped Mesh)', 'پذیرفته‌شده (Mesh محافظت‌شده)'), sample.admitted],
              [t('Draining reservations', 'رزروهای در حال تخلیه'), sample.draining],
              [t('Reserved payload', 'حجم رزروشده'), storageSize(BigInt(sample.reserved_bytes))],
              [
                  t('Reported progress (active)', 'پیشرفت گزارش‌شده (فعال)'),
                  storageSize(BigInt(sample.transferred_bytes)),
              ],
              [t('Saturated accounts', 'حساب‌های اشباع'), sample.saturated_accounts],
              [
                  t('Saturated device directions (out / in)', 'جهت‌های اشباع (خروجی / ورودی)'),
                  `${sample.saturated_outgoing} / ${sample.saturated_incoming}`,
              ],
              [t('Saturated peer pairs', 'جفت دستگاه‌های اشباع'), sample.saturated_peers],
              [
                  t('Reporting / online QUIC agents', 'Agentهای گزارش‌دهنده / آنلاین'),
                  `${sample.reporting_agents} / ${sample.online_quic_agents}`,
              ],
              [t('Outdated policy reports', 'گزارش با سیاست قدیمی'), sample.outdated_agents],
              [t('Reported QUIC upload', 'سرعت ارسال گزارش‌شده QUIC'), rate(sample.upload_bps)],
              [t('Reported QUIC download', 'سرعت دریافت گزارش‌شده QUIC'), rate(sample.download_bps)],
              [
                  t('Effective upload limits', 'سقف مؤثر ارسال'),
                  rateRange(sample.min_upload_limit, sample.max_upload_limit),
              ],
              [
                  t('Effective download limits', 'سقف مؤثر دریافت'),
                  rateRange(sample.min_download_limit, sample.max_download_limit),
              ],
              [
                  t('Queue high / normal / low', 'صف زیاد / عادی / کم'),
                  `${sample.queued_high} / ${sample.queued_normal} / ${sample.queued_low}`,
              ],
              [t('I/O backpressure', 'فشار ورودی/خروجی'), sample.backpressure_agents],
              [t('Interactive read protection', 'حفاظت خواندن تعاملی'), sample.interactive_agents],
              [t('Fleet share binding', 'محدودیت سهم سراسری'), sample.fleet_agents],
              [t('Held bandwidth leases', 'رزروهای معتبر پهنای باند'), sample.bandwidth_leases],
              [t('Agents with an ungranted lane', 'Agentهای دارای جهت بدون سهم'), sample.lease_wait_agents],
              [t('Leased upload', 'سهم رزروشده ارسال'), rate(sample.leased_upload_bps)],
              [t('Leased download', 'سهم رزروشده دریافت'), rate(sample.leased_download_bps)],
              [
                  t('Music protection / risk', 'حفاظت موسیقی / خطر بافر'),
                  `${sample.music_agents} / ${sample.music_risk_agents}`,
              ],
              [t('Agents pacing payload', 'Agentهای محدودکننده جریان'), sample.paced_agents],
              [
                  t('Local / central pacing', 'محدودسازی محلی / مرکزی'),
                  `${sample.locally_paced_agents} / ${sample.centrally_paced_agents}`,
              ],
          ]
        : [];
    return (
        <section className="space-y-3 rounded-lg border border-border/75 bg-card p-3">
            <div className="flex flex-wrap items-center justify-between gap-2">
                <h2 className="text-sm font-semibold">
                    {t('Mesh live monitoring & QoS', 'مانیتورینگ زنده و QoS شبکه Mesh')}
                </h2>
                <span className="text-xs text-muted-foreground" role="status">
                    {stale
                        ? t('Stale / unavailable', 'داده قدیمی یا ناموجود')
                        : sample
                          ? new Date(sample.sampled_at * 1000).toLocaleTimeString()
                          : t('Loading…', 'در حال دریافت…')}
                </span>
            </div>
            {sample && (
                <>
                    <dl className="grid gap-2 sm:grid-cols-2 lg:grid-cols-3">
                        {metrics.map(([label, value]) => (
                            <div key={label} className="flex justify-between gap-2 text-xs">
                                <dt className="text-muted-foreground">{label}</dt>
                                <dd className="font-medium tabular-nums" dir="ltr">
                                    {value}
                                </dd>
                            </div>
                        ))}
                    </dl>
                    <p className="text-xs text-muted-foreground">
                        {t(
                            'Admission counts include scoped LAN and QUIC. Rates are QUIC-only agent-reported payload averages over recent, independent windows (not wire speed). Missing or old-revision reports are excluded.',
                            'پذیرش شامل LAN محافظت‌شده و QUIC است؛ سرعت فقط در QUIC، میانگین بایت‌های payload در بازه‌های مستقل گزارش Agent است، نه سرعت فیزیکی لینک. گزارش‌های ناموجود یا قدیمی محاسبه نمی‌شوند.',
                        )}
                    </p>
                    {!draft && (
                        <div className="flex flex-wrap items-center gap-3">
                            {fields.map(([key, label]) => (
                                <span className="text-xs" key={key}>
                                    {label}: <b>{sample.policy[key]}</b>
                                </span>
                            ))}
                            <span className="text-xs">
                                {t('Adaptive QoS', 'QoS تطبیقی')}:{' '}
                                <b>{sample.policy.adaptive_enabled ? t('On', 'فعال') : t('Off', 'غیرفعال')}</b>
                            </span>
                            <Button
                                size="sm"
                                variant="outline"
                                disabled={stale}
                                onClick={() => {
                                    setDraft(sample.policy);
                                    setMessage('');
                                }}
                            >
                                {t('Edit policy', 'ویرایش سیاست')}
                            </Button>
                        </div>
                    )}
                    {draft && (
                        <form className="space-y-3 border-t pt-3" onSubmit={save}>
                            {draft.revision !== sample.policy.revision && (
                                <p className="text-xs text-destructive">
                                    {t(
                                        'Policy changed remotely; reopen the editor.',
                                        'سیاست تغییر کرده است؛ ویرایش را دوباره باز کنید.',
                                    )}
                                </p>
                            )}
                            <label className="flex items-center gap-2 text-xs">
                                <input
                                    type="checkbox"
                                    checked={draft.adaptive_enabled}
                                    disabled={saving}
                                    onChange={(e) => setDraft({ ...draft, adaptive_enabled: e.target.checked })}
                                />
                                {t(
                                    'Adaptive I/O pacing & interactive read protection (Linux QUIC)',
                                    'تنظیم تطبیقی I/O و حفاظت خواندن تعاملی (Linux QUIC)',
                                )}
                            </label>
                            <div className="grid gap-2 sm:grid-cols-3">
                                {fields.map(([key, label, min, max]) => (
                                    <label key={key} className="space-y-1 text-xs">
                                        <span>{label}</span>
                                        <Input
                                            type="number"
                                            min={min}
                                            max={max}
                                            required
                                            value={Number.isFinite(draft[key]) ? String(draft[key]) : ''}
                                            disabled={saving}
                                            onChange={(e) =>
                                                setDraft({
                                                    ...draft,
                                                    [key]: e.target.value === '' ? NaN : Number(e.target.value),
                                                })
                                            }
                                        />
                                    </label>
                                ))}
                                <label className="space-y-1 text-xs">
                                    <span>{t('Current password', 'رمز عبور فعلی')}</span>
                                    <Input
                                        type="password"
                                        autoComplete="current-password"
                                        required
                                        value={password}
                                        disabled={saving}
                                        onChange={(e) => setPassword(e.target.value)}
                                    />
                                </label>
                            </div>
                            <div className="flex gap-2">
                                <Button
                                    size="sm"
                                    type="submit"
                                    disabled={saving || stale || draft.revision !== sample.policy.revision}
                                >
                                    {t('Save', 'ذخیره')}
                                </Button>
                                <Button
                                    size="sm"
                                    type="button"
                                    variant="outline"
                                    disabled={saving}
                                    onClick={() => {
                                        setDraft(null);
                                        setPassword('');
                                    }}
                                >
                                    {t('Cancel', 'لغو')}
                                </Button>
                            </div>
                        </form>
                    )}
                </>
            )}
            {message && (
                <p className="text-xs" role="status">
                    {message}
                </p>
            )}
        </section>
    );
}
