import { Download, ShieldAlert } from 'lucide-react';
import { useEffect, useState } from 'react';
import { useToastAlert } from '@/hooks/use-toast-feedback';
import { useAccountText } from '@/components/account/AccountFields';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { errorLabel, json } from '@/lib/catalog-ui';
import { storageSize } from '@/lib/storage-usage';
import { useLocale } from '@/lib/ui-preferences';

const endpoint = '/account/telegram-managed-export';

type BackupExport = {
    format: string;
    exported_at_unix: string;
    availability_notice: string;
    summary: {
        drive_count: number;
        file_count: number;
        total_bytes: string;
        protected_file_count: number;
        vault_count: number;
    };
};

function fmtBytes(raw: string): string {
    try {
        const val = BigInt(raw);
        return storageSize(val < 0n ? 0n : val);
    } catch {
        return raw;
    }
}

export function ManagedBackupExport() {
    const t = useAccountText();
    const locale = useLocale();
    const [data, setData] = useState<BackupExport | null>(null);
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState('');
    useToastAlert(error, { id: 'managed-backup-error', type: 'error', onClear: () => setError('') });

    useEffect(() => {
        const controller = new AbortController();
        void (async () => {
            try {
                const payload = await json<BackupExport>(endpoint, { signal: controller.signal });
                if (!controller.signal.aborted) {
                    setData(payload);
                }
            } catch {
                // Fail soft: omit the panel when unavailable or before a user owns managed drives.
            }
        })();
        return () => controller.abort();
    }, []);

    if (!data || data.summary.drive_count === 0) {
        return null;
    }

    async function downloadManifest() {
        setBusy(true);
        setError('');
        try {
            const payload = await json<BackupExport>(`${endpoint}?download=1`);
            setData(payload);
            const blob = new Blob([JSON.stringify(payload, null, 2)], { type: 'application/json' });
            const href = URL.createObjectURL(blob);
            const link = document.createElement('a');
            link.href = href;
            link.download = 'roxifile-managed-export.json';
            link.click();
            URL.revokeObjectURL(href);
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusy(false);
        }
    }

    return (
        <section
            data-managed-backup-export
            aria-labelledby="managed-backup-export-title"
            className="space-y-3 rounded-xl border border-border/75 bg-card p-4 shadow-xs"
        >
            <div className="flex flex-wrap items-center justify-between gap-2">
                <h2 id="managed-backup-export-title" className="text-sm font-semibold">
                    {t('Backup & catalog export', 'بکاپ مستقل و خروجی فهرست')}
                </h2>
                <Button
                    type="button"
                    size="sm"
                    variant="outline"
                    data-managed-export-download
                    disabled={busy}
                    onClick={() => void downloadManifest()}
                >
                    <Download className="size-3.5" aria-hidden="true" />
                    {t('Download backup manifest (JSON)', 'دانلود فهرست بکاپ (JSON)')}
                </Button>
            </div>
            <p className="flex items-start gap-2 rounded-md border border-amber-500/30 bg-amber-500/10 p-2.5 text-xs text-foreground">
                <ShieldAlert className="mt-0.5 size-4 shrink-0 text-amber-600 dark:text-amber-400" aria-hidden="true" />
                <span>
                    {t(
                        'Telegram availability is not guaranteed. Download your managed drive catalog manifest and keep independent backups plus offline ',
                        'پایداری و دسترسی همیشگی تلگرام تضمین‌شده نیست. فهرست فایل‌های درایو مدیریت‌شده را دانلود کنید و بکاپ مستقل و نسخه آفلاین کیت بازیابی ',
                    )}
                    <a href="/account?section=vault" className="underline underline-offset-2">
                        {t('Private Vault', 'Vault رمزنگاری‌شده')}
                    </a>
                    {t(' recovery kits.', ' را نگه دارید.')}
                </span>
            </p>
            <div className="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
                <Badge variant="secondary">
                    {t(`${data.summary.drive_count} drives`, `${data.summary.drive_count} درایو`)}
                </Badge>
                <Badge variant="secondary">
                    {t(`${data.summary.file_count} files`, `${data.summary.file_count} فایل`)}
                </Badge>
                <Badge variant="outline">
                    <bdi dir="ltr">{fmtBytes(data.summary.total_bytes)}</bdi>
                </Badge>
                <Badge variant="outline">
                    {t(`${data.summary.protected_file_count} encrypted`, `${data.summary.protected_file_count} رمزشده`)}
                </Badge>
                <Badge variant="outline">
                    {t(`${data.summary.vault_count} vaults`, `${data.summary.vault_count} Vault`)}
                </Badge>
            </div>
        </section>
    );
}
