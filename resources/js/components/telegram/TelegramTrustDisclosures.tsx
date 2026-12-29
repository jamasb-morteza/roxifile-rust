import { Link } from '@inertiajs/react';
import { CheckCircle2, Info, Lock, ShieldAlert, ShieldCheck, Smartphone, Zap } from 'lucide-react';
import { Badge } from '@/components/ui/badge';
import { buttonVariants } from '@/components/ui/button';
import { IconBadge } from '@/components/ui/icon-badge';
import type { Locale } from '@/lib/catalog-ui';
import {
    disconnectStatusPresentation,
    TELEGRAM_CONNECTION_TIERS,
    TELEGRAM_MTPROTO_DISCLOSURES,
    TELEGRAM_SESSION_DEVICE_NAME,
} from '@/lib/trust-privacy';

export function TelegramManagedTierBanner({
    locale,
    onSelectManaged,
    href = '/storage-network?tab=telegram#quick-drive-title',
}: {
    locale: Locale;
    onSelectManaged?: () => void;
    href?: string;
}) {
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const tier = TELEGRAM_CONNECTION_TIERS[0];

    return (
        <div
            data-telegram-tier="managed"
            className="flex flex-col gap-2.5 rounded-xl border border-emerald-500/35 bg-emerald-500/[0.06] p-3.5 text-start sm:flex-row sm:items-center sm:justify-between"
        >
            <div className="flex min-w-0 items-start gap-3">
                <IconBadge icon={Zap} tone="emerald" size="md" className="mt-0.5 shrink-0" />
                <div className="min-w-0 space-y-1">
                    <div className="flex flex-wrap items-center gap-1.5">
                        <span className="text-sm font-semibold text-foreground">{t(tier.title.en, tier.title.fa)}</span>
                        <Badge
                            variant="outline"
                            className="border-emerald-500/35 bg-emerald-500/10 text-[11px] text-emerald-800 dark:text-emerald-200"
                        >
                            {t(tier.badge.en, tier.badge.fa)} · {t('Recommended', 'پیشنهادی')}
                        </Badge>
                    </div>
                    <p className="text-xs leading-5 text-muted-foreground">
                        {t(tier.description.en, tier.description.fa)}
                    </p>
                </div>
            </div>
            {onSelectManaged ? (
                <button
                    type="button"
                    data-telegram-tier-managed-action
                    onClick={onSelectManaged}
                    className={buttonVariants({ variant: 'outline', size: 'sm', className: 'shrink-0 text-xs' })}
                >
                    {t('Use Quick Drive', 'استفاده از درایو سریع')}
                </button>
            ) : (
                <Link
                    href={href}
                    data-telegram-tier-managed-action
                    className={buttonVariants({ variant: 'outline', size: 'sm', className: 'shrink-0 text-xs' })}
                >
                    {t('Open Quick Drive', 'باز کردن درایو سریع')}
                </Link>
            )}
        </div>
    );
}

export function TelegramMtprotoDisclosureCard({ locale, compact = false }: { locale: Locale; compact?: boolean }) {
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);

    return (
        <section
            data-telegram-mtproto-disclosure
            aria-label={t('Before you sign in to Telegram', 'پیش از ورود به تلگرام')}
            className="space-y-2 rounded-xl border border-amber-500/35 bg-amber-500/[0.07] p-3 text-xs leading-5 text-foreground"
        >
            <div className="flex flex-wrap items-center justify-between gap-2">
                <h4 className="flex items-center gap-1.5 font-semibold text-amber-900 dark:text-amber-100">
                    <ShieldAlert className="size-4 shrink-0 text-amber-600 dark:text-amber-400" aria-hidden="true" />
                    {t('Before you sign in with MTProto', 'شفافیت فنی پیش از ورود با MTProto')}
                </h4>
                <Badge variant="outline" className="border-amber-500/35 text-[11px] font-normal">
                    <Smartphone className="me-1 size-3" aria-hidden="true" />
                    <bdi dir="ltr">{TELEGRAM_SESSION_DEVICE_NAME}</bdi>
                </Badge>
            </div>
            <ul className={`list-disc space-y-1 ps-4 text-foreground/90 ${compact ? 'text-[11px] leading-4.5' : ''}`}>
                {TELEGRAM_MTPROTO_DISCLOSURES.map((item, idx) => (
                    <li key={idx}>{t(item.en, item.fa)}</li>
                ))}
            </ul>
            <div className="flex flex-wrap items-center gap-x-3 gap-y-1 pt-0.5 text-[11px]">
                <Link
                    href="/privacy"
                    className="inline-flex items-center gap-1 font-medium text-foreground underline underline-offset-2"
                >
                    <ShieldCheck className="size-3.5" aria-hidden="true" />
                    {t('Read privacy boundaries', 'مطالعهٔ مرزهای حریم خصوصی')}
                </Link>
                <Link
                    href="/account?section=vault"
                    className="inline-flex items-center gap-1 font-medium text-foreground underline underline-offset-2"
                >
                    <Lock className="size-3.5" aria-hidden="true" />
                    {t('Open Private Vault (ROXIF001)', 'تنظیمات Vault خصوصی (ROXIF001)')}
                </Link>
            </div>
        </section>
    );
}

export function TelegramDisconnectGuidance({
    locale,
    reasonCode,
    sessionName = TELEGRAM_SESSION_DEVICE_NAME,
    compact = false,
}: {
    locale: Locale;
    reasonCode: string | null | undefined;
    sessionName?: string;
    compact?: boolean;
}) {
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const info = disconnectStatusPresentation(reasonCode, locale, sessionName);
    const toneClass =
        info.tone === 'warning'
            ? 'border-amber-500/40 bg-amber-500/10 text-amber-950 dark:text-amber-100'
            : info.tone === 'positive'
              ? 'border-emerald-500/35 bg-emerald-500/10 text-emerald-950 dark:text-emerald-100'
              : 'border-border/80 bg-muted/40 text-foreground';
    const Icon = info.tone === 'warning' ? ShieldAlert : info.tone === 'positive' ? CheckCircle2 : Info;

    return (
        <section
            data-telegram-disconnect-guidance
            data-connection-reason
            data-disconnect-status-kind={info.kind}
            className={`space-y-1.5 rounded-xl border p-3 text-xs leading-5 ${toneClass}`}
        >
            <div className="flex flex-wrap items-center gap-2">
                <Icon className="size-4 shrink-0" aria-hidden="true" />
                <span className="font-semibold">{info.badgeLabel}</span>
                <Badge variant="outline" className="text-[11px] font-normal">
                    <bdi dir="ltr">{sessionName}</bdi>
                </Badge>
            </div>
            <p className={compact ? 'text-[11px]' : undefined}>{info.summary}</p>
            <p className={compact ? 'text-[11px] font-medium' : 'font-medium'}>{info.deviceSteps}</p>
            {info.requiresManualDeviceCheck && (
                <p className="text-[11px] opacity-90">
                    {t(
                        'Path in Telegram: Settings → Devices → Terminate Session.',
                        'مسیر در تلگرام: Settings → Devices → Terminate Session.',
                    )}
                </p>
            )}
        </section>
    );
}
