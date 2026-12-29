import { Head, Link } from '@inertiajs/react';
import { FileCode2, KeyRound, Lock, Server, ShieldAlert, ShieldCheck } from 'lucide-react';
import PublicHeader from '@/components/account/PublicHeader';
import { Badge } from '@/components/ui/badge';
import { buttonVariants } from '@/components/ui/button';
import { OPEN_TRUST_LIMITATIONS, TRUST_BOUNDARY_ROWS, TRUST_GUIDING_PRINCIPLE } from '@/lib/trust-privacy';
import { useLocale } from '@/lib/ui-preferences';

interface Props {
    security_txt_url?: string;
}

export default function PrivacyIndex({ security_txt_url = '/.well-known/security.txt' }: Props) {
    const locale = useLocale();
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);

    return (
        <div
            className="flex min-h-dvh flex-col bg-background text-foreground"
            lang={locale}
            dir={locale === 'fa' ? 'rtl' : 'ltr'}
        >
            <Head title={t('Security & Privacy · RoxiFile', 'امنیت و حریم خصوصی · RoxiFile')} />
            <PublicHeader />

            <main className="page-gutter mx-auto flex w-full max-w-5xl flex-1 flex-col gap-8 py-8 sm:py-12">
                <header className="space-y-3">
                    <Badge
                        variant="outline"
                        className="border-emerald-500/30 bg-emerald-500/10 text-emerald-700 dark:text-emerald-300"
                    >
                        <ShieldCheck className="me-1 size-3.5" aria-hidden="true" />
                        {t('Verifiable Trust & Privacy', 'شفافیت و حریم خصوصی قابل راستی‌آزمایی')}
                    </Badge>
                    <h1 className="text-2xl font-semibold tracking-tight sm:text-3xl">
                        {t('Honest security & privacy boundaries', 'مرزهای صادقانهٔ امنیت و حریم خصوصی')}
                    </h1>
                    <blockquote className="rounded-xl border border-border/80 bg-muted/30 p-4 text-sm leading-7 text-foreground/90">
                        {t(TRUST_GUIDING_PRINCIPLE.en, TRUST_GUIDING_PRINCIPLE.fa)}
                    </blockquote>
                </header>

                <section className="space-y-3" aria-labelledby="boundary-table-heading">
                    <h2 id="boundary-table-heading" className="text-lg font-semibold">
                        {t('What RoxiFile can and cannot see', 'RoxiFile چه چیزی را می‌بیند و چه چیزی را نمی‌بیند')}
                    </h2>
                    <div className="overflow-x-auto rounded-xl border border-border/80 bg-card">
                        <table className="w-full min-w-[640px] border-collapse text-start text-sm">
                            <thead className="border-b border-border/80 bg-muted/50 text-xs font-medium text-muted-foreground">
                                <tr>
                                    <th scope="col" className="p-3 text-start">
                                        {t('Data category', 'دستهٔ داده')}
                                    </th>
                                    <th scope="col" className="p-3 text-start">
                                        {t('Where stored', 'محل نگهداری')}
                                    </th>
                                    <th scope="col" className="p-3 text-start">
                                        {t('Server / admin technical visibility', 'دید فنی سرور / مدیر')}
                                    </th>
                                </tr>
                            </thead>
                            <tbody className="divide-y divide-border/60">
                                {TRUST_BOUNDARY_ROWS.map((row) => (
                                    <tr key={row.id} className="align-top">
                                        <td className="p-3 font-medium">{t(row.category.en, row.category.fa)}</td>
                                        <td className="p-3 text-muted-foreground">
                                            {t(row.whereStored.en, row.whereStored.fa)}
                                        </td>
                                        <td className="p-3 leading-6 text-foreground/90">
                                            {t(row.visibility.en, row.visibility.fa)}
                                        </td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    </div>
                </section>

                <section className="grid gap-4 sm:grid-cols-2" aria-label={t('Key boundaries', 'مرزهای کلیدی')}>
                    <article className="space-y-2 rounded-xl border border-border/80 bg-card p-4">
                        <div className="flex items-center gap-2 text-sm font-semibold">
                            <Lock className="size-4 text-emerald-600 dark:text-emerald-400" aria-hidden="true" />
                            <h3>{t('Protected (ROXIF001) vs. Standard', 'محافظت‌شده (ROXIF001) در برابر معمولی')}</h3>
                        </div>
                        <p className="text-sm leading-6 text-muted-foreground">
                            {t(
                                'Protected uploads encrypt file bytes and metadata in your browser using AES-256-GCM before upload. Standard uploads stay server-readable so full-text search, previews, Music, and Gallery can work.',
                                'آپلودهای محافظت‌شده بایت‌های فایل و فراداده را پیش از ارسال در مرورگر با AES-256-GCM رمزنگاری می‌کنند. آپلودهای معمولی برای جستجو، پیش‌نمایش، موزیک و گالری در دسترس سرور می‌مانند.',
                            )}
                        </p>
                    </article>

                    <article className="space-y-2 rounded-xl border border-border/80 bg-card p-4">
                        <div className="flex items-center gap-2 text-sm font-semibold">
                            <KeyRound className="size-4 text-sky-600 dark:text-sky-400" aria-hidden="true" />
                            <h3>{t('Telegram MTProto session reality', 'واقعیت فنی نشست‌های MTProto تلگرام')}</h3>
                        </div>
                        <p className="text-sm leading-6 text-muted-foreground">
                            {t(
                                'Connected personal Telegram sessions are encrypted at rest with the server APP_KEY—not zero-knowledge while active—so the runtime can execute Telegram RPCs on your behalf. 2FA passwords are never stored. Connect with the lowest access you need: (1) Managed Quick Drive/Channel, (2) Bot Token, or (3) Personal MTProto (appears as "RoxiFile Web" in Telegram → Settings → Devices). Disconnecting erases the local snapshot and clearly shows whether remote Telegram sign-out was confirmed.',
                                'نشست‌های متصل تلگرام شخصی در حالت سکون با APP_KEY سرور رمزنگاری می‌شوند — در زمان فعالیت zero-knowledge نیستند — تا سرور درخواست‌های شما را به تلگرام ارسال کند. رمز دومرحله‌ای هرگز ذخیره نمی‌شود. می‌توانید با کمترین دسترسی متصل شوید: (۱) درایو سریع/کانال مدیریت‌شده، (۲) توکن ربات یا (۳) MTProto شخصی (با نام «RoxiFile Web» در Telegram → Settings → Devices). قطع اتصال، نسخهٔ محلی را پاک می‌کند و صریحاً نشان می‌دهد آیا خروج از سمت تلگرام تأیید شده است یا نه.',
                            )}
                        </p>
                    </article>
                </section>

                <section
                    className="space-y-3 rounded-xl border border-amber-500/35 bg-amber-500/10 p-4"
                    aria-labelledby="limitations-heading"
                >
                    <div className="flex items-center gap-2 text-sm font-semibold text-foreground">
                        <ShieldAlert className="size-4 text-amber-600 dark:text-amber-400" aria-hidden="true" />
                        <h2 id="limitations-heading">
                            {t('Known limitations & open gates', 'محدودیت‌های شناخته‌شده و دروازه‌های باز')}
                        </h2>
                    </div>
                    <ul className="list-disc space-y-1.5 ps-5 text-sm leading-6 text-foreground/90">
                        {OPEN_TRUST_LIMITATIONS.map((item, idx) => (
                            <li key={idx}>{t(item.en, item.fa)}</li>
                        ))}
                    </ul>
                </section>

                <section className="space-y-3 rounded-xl border border-border/80 bg-card p-4">
                    <div className="flex items-center gap-2 text-sm font-semibold">
                        <Server className="size-4 text-indigo-600 dark:text-indigo-400" aria-hidden="true" />
                        <h2>{t('Verifiable security & self-hosting', 'امنیت قابل ممیزی و میزبانی شخصی')}</h2>
                    </div>
                    <p className="text-sm leading-6 text-muted-foreground">
                        {t(
                            'For maximum control, you can self-host RoxiFile on your own infrastructure (docs/SELF-HOSTING.md) and inspect the browser encryption engine (resources/js/lib/roxif001-crypto.ts) and Telegram runtime (src/domains/telegram/services/{session,runtime}.rs).',
                            'برای بیشترین کنترل می‌توانید RoxiFile را روی سرور خودتان میزبانی کنید (docs/SELF-HOSTING.md) و کد رمزنگاری مرورگر (resources/js/lib/roxif001-crypto.ts) و راه‌حل اتصال تلگرام (src/domains/telegram/services/{session,runtime}.rs) را بررسی کنید.',
                        )}
                    </p>
                    <div className="flex flex-wrap gap-2 pt-1">
                        <a
                            href={security_txt_url}
                            className={buttonVariants({ variant: 'outline', size: 'sm' })}
                            target="_blank"
                            rel="noreferrer"
                        >
                            <FileCode2 className="size-3.5" aria-hidden="true" />
                            security.txt
                        </a>
                        <Link
                            href="/account?section=activity"
                            className={buttonVariants({ variant: 'outline', size: 'sm' })}
                        >
                            {t('Account security & data export', 'امنیت حساب و خروجی داده')}
                        </Link>
                        <Link
                            href="/account?section=consent"
                            className={buttonVariants({ variant: 'outline', size: 'sm' })}
                        >
                            {t('Consent Center & AI/MCP', 'مرکز رضایت و AI/MCP')}
                        </Link>
                        <Link
                            href="/account?section=vault"
                            className={buttonVariants({ variant: 'outline', size: 'sm' })}
                        >
                            {t('Private Vault settings', 'تنظیمات Vault خصوصی')}
                        </Link>
                    </div>
                </section>
            </main>
        </div>
    );
}
