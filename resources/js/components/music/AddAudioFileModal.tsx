import { Plus, UploadCloud } from 'lucide-react';
import { useEffect, useState } from 'react';
import { AccountField, useAccountText } from '@/components/account/AccountFields';
import { Button } from '@/components/ui/button';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import { IconBadge } from '@/components/ui/icon-badge';
import { AppSelect } from '@/components/ui/select';
import { errorLabel, json, mutate, type FileEntry, type Page as CatalogPage } from '@/lib/catalog-ui';
import { useLocale } from '@/lib/ui-preferences';

export function AddAudioFileModal({
    open,
    onOpenChange,
    onRegistered,
}: {
    open: boolean;
    onOpenChange: (open: boolean) => void;
    onRegistered: () => Promise<void> | void;
}) {
    const t = useAccountText();
    const locale = useLocale();
    const [audioFiles, setAudioFiles] = useState<FileEntry[]>([]);
    const [loadingFiles, setLoadingFiles] = useState(false);
    const [submitting, setSubmitting] = useState(false);
    const [error, setError] = useState<string | null>(null);
    const [regFileId, setRegFileId] = useState('');
    const [regTitle, setRegTitle] = useState('');
    const [regArtist, setRegArtist] = useState('');
    const [regAlbum, setRegAlbum] = useState('');
    const [regGenre, setRegGenre] = useState('');

    useEffect(() => {
        if (!open) {
            setError(null);
            setSubmitting(false);
            return;
        }
        const controller = new AbortController();
        setLoadingFiles(true);
        setError(null);
        void json<CatalogPage<FileEntry>>('/files/verified', { signal: controller.signal })
            .then((result) => {
                if (!controller.signal.aborted) setAudioFiles(result.data.filter((file) => !file.trashed));
            })
            .catch((err) => {
                if (!controller.signal.aborted) setError(errorLabel(err, locale));
            })
            .finally(() => {
                if (!controller.signal.aborted) setLoadingFiles(false);
            });
        return () => controller.abort();
    }, [open, locale]);

    function resetFields() {
        setRegFileId('');
        setRegTitle('');
        setRegArtist('');
        setRegAlbum('');
        setRegGenre('');
        setError(null);
    }

    async function handleSubmit(event: React.FormEvent) {
        event.preventDefault();
        const fid = Number(regFileId.trim());
        if (!Number.isSafeInteger(fid) || fid <= 0 || !regTitle.trim() || submitting) return;
        setSubmitting(true);
        setError(null);
        try {
            await mutate('/media/tracks/from-file', 'POST', {
                file_id: fid,
                title: regTitle.trim(),
                artist: regArtist.trim() || null,
                album: regAlbum.trim() || null,
                genre: regGenre.trim() || null,
                duration_seconds: 0,
            });
            resetFields();
            onOpenChange(false);
            await onRegistered();
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setSubmitting(false);
        }
    }

    return (
        <Dialog
            open={open}
            onOpenChange={(next) => {
                if (!submitting) onOpenChange(next);
            }}
        >
            <DialogContent
                dir={locale === 'fa' ? 'rtl' : 'ltr'}
                lang={locale}
                className="max-h-[90dvh] w-[min(32rem,calc(100vw-1rem))] max-w-lg overflow-y-auto"
            >
                <DialogHeader>
                    <DialogTitle className="flex items-center gap-2 pe-6 text-base">
                        <IconBadge icon={Plus} tone="violet" size="sm" />
                        {t('Register audio file from library', 'ثبت فایل صوتی از کتابخانه')}
                    </DialogTitle>
                    <DialogDescription>
                        {t(
                            'Choose a verified file from your storage and add it to your music library.',
                            'یک فایل تأییدشده از فضای ذخیره‌سازی انتخاب کنید تا به کتابخانه موسیقی اضافه شود.',
                        )}
                    </DialogDescription>
                </DialogHeader>

                {error && (
                    <p
                        role="alert"
                        className="rounded-lg border border-destructive/40 bg-destructive/10 p-3 text-xs text-danger-text"
                    >
                        {error}
                    </p>
                )}

                <form className="space-y-3.5 text-sm" onSubmit={(e) => void handleSubmit(e)}>
                    <div className="grid gap-3 sm:grid-cols-2">
                        <div className="block space-y-1 text-xs">
                            <span className="font-medium">{t('Verified file', 'فایل تأییدشده')}</span>
                            <AppSelect
                                data-add-audio-file-select
                                aria-label={t('Verified file', 'فایل تأییدشده')}
                                value={regFileId}
                                disabled={loadingFiles || submitting}
                                placeholder={
                                    loadingFiles
                                        ? t('Loading files…', 'در حال بارگذاری فایل‌ها…')
                                        : t('Choose file…', 'انتخاب فایل…')
                                }
                                onValueChange={(id) => {
                                    setRegFileId(id);
                                    const found = audioFiles.find((f) => f.id === id);
                                    if (found && !regTitle) setRegTitle(found.name.replace(/\.[^.]+$/, ''));
                                }}
                                options={[
                                    {
                                        value: '',
                                        label: loadingFiles
                                            ? t('Loading files…', 'در حال بارگذاری فایل‌ها…')
                                            : t('Choose file…', 'انتخاب فایل…'),
                                    },
                                    ...audioFiles.map((f) => ({
                                        value: f.id,
                                        label: `${f.name} (#${f.id})`,
                                    })),
                                ]}
                            />
                        </div>
                        <AccountField
                            id="music-reg-file-id"
                            label={t('File ID', 'شناسه فایل')}
                            dir="ltr"
                            inputMode="numeric"
                            value={regFileId}
                            disabled={submitting}
                            onChange={(e) => setRegFileId(e.target.value)}
                            required
                        />
                        <AccountField
                            id="music-reg-title"
                            label={t('Track title', 'عنوان قطعه')}
                            value={regTitle}
                            maxLength={255}
                            disabled={submitting}
                            onChange={(e) => setRegTitle(e.target.value)}
                            required
                        />
                        <AccountField
                            id="music-reg-artist"
                            label={t('Artist (optional)', 'هنرمند (اختیاری)')}
                            value={regArtist}
                            maxLength={255}
                            disabled={submitting}
                            onChange={(e) => setRegArtist(e.target.value)}
                        />
                        <AccountField
                            id="music-reg-album"
                            label={t('Album (optional)', 'آلبوم (اختیاری)')}
                            value={regAlbum}
                            maxLength={255}
                            disabled={submitting}
                            onChange={(e) => setRegAlbum(e.target.value)}
                        />
                        <AccountField
                            id="music-reg-genre"
                            label={t('Genre (optional)', 'سبک (اختیاری)')}
                            value={regGenre}
                            maxLength={128}
                            disabled={submitting}
                            onChange={(e) => setRegGenre(e.target.value)}
                        />
                    </div>
                    <div className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-dashed border-border/75 bg-muted/25 px-3 py-2 text-xs">
                        <span className="text-muted-foreground">
                            {t("Haven't uploaded your audio file yet?", 'فایل صوتی هنوز آپلود نشده؟')}
                        </span>
                        <Button
                            type="button"
                            size="sm"
                            variant="outline"
                            className="h-7 gap-1.5 text-xs"
                            disabled={submitting}
                            onClick={() => {
                                onOpenChange(false);
                                window.dispatchEvent(new Event('roxifile:open-upload'));
                            }}
                        >
                            <UploadCloud className="size-3.5" aria-hidden="true" />
                            {t('Upload audio file', 'آپلود فایل صوتی')}
                        </Button>
                    </div>
                    <DialogFooter className="pt-1">
                        <Button
                            type="button"
                            size="sm"
                            variant="outline"
                            disabled={submitting}
                            onClick={() => onOpenChange(false)}
                        >
                            {t('Cancel', 'انصراف')}
                        </Button>
                        <Button
                            type="submit"
                            size="sm"
                            loading={submitting}
                            disabled={!regFileId.trim() || !regTitle.trim()}
                        >
                            {t('Add track', 'افزودن قطعه')}
                        </Button>
                    </DialogFooter>
                </form>
            </DialogContent>
        </Dialog>
    );
}
