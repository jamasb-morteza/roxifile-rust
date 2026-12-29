import { Award, Bot, Copy, Eye, FolderLock, Music, ShieldAlert, ShieldCheck, Trash2, UploadCloud } from 'lucide-react';
import { useCallback, useEffect, useState } from 'react';
import { useAccountText } from '@/components/account/AccountFields';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { AppSelect } from '@/components/ui/select';
import { Switch } from '@/components/ui/switch';
import { errorLabel, json, mutate } from '@/lib/catalog-ui';
import {
    AI_MCP_ACCESS_MODE_LABELS,
    type AiMcpAccessMode,
    CONSENT_PURPOSE_CARDS,
    type ConsentPurposeKey,
    TRUST_GUIDING_PRINCIPLE,
    VOLUNTARY_BADGE_META,
} from '@/lib/trust-privacy';
import { useLocale } from '@/lib/ui-preferences';

interface ConsentPurposeStatus {
    purpose_key: ConsentPurposeKey;
    current_policy_version: number;
    accepted_policy_version: number | null;
    state: string;
    granted: boolean;
    requires_reconsent: boolean;
    scope_json: Record<string, unknown>;
    granted_at_unix: string | null;
    revoked_at_unix: string | null;
}

interface MusicTasteSignalSummary {
    genre: string;
    artist_normalized: string;
    play_weight: number;
    completion_ratio_bp: number;
    updated_at_unix: string;
}

interface MusicTasteStatus {
    personal_signal_count: number;
    aggregate_bucket_count: number;
    personal_signals: MusicTasteSignalSummary[];
    withdrawal_note: string;
}

interface VoluntaryContributionItem {
    id: string;
    file_id: string;
    file_name: string;
    share_metadata_only: boolean;
    points_awarded: number;
    rating_average: number | null;
    rating_count: number;
    created_at_unix: string;
}

interface ContributionsSummary {
    total_points: number;
    active_contributions: number;
    badges: string[];
    core_features_gated: boolean;
    items: VoluntaryContributionItem[];
}

interface AiMcpTokenSummary {
    id: string;
    name: string;
    token_prefix: string;
    access_mode: AiMcpAccessMode;
    scopes: string[];
    scoped_directory_ids: string[];
    allow_model_training: boolean;
    max_uses: number | null;
    use_count: number;
    last_used_at_unix: string | null;
    expires_at_unix: string | null;
    revoked_at_unix: string | null;
}

interface CreatedAiMcpToken {
    token: AiMcpTokenSummary;
    plain_text_token: string;
}

interface AiMcpPreview {
    access_mode: AiMcpAccessMode;
    scoped_directory_ids: string[];
    accessible_standard_files: number;
    excluded_protected_files: number;
    excludes_telegram_sessions: boolean;
    excludes_encryption_keys: boolean;
    model_training_enabled: boolean;
}

interface AiMcpAuditLogItem {
    id: string;
    token_id: string | null;
    tool_name: string;
    access_mode: string;
    directory_id: string | null;
    returned_items_count: number;
    excluded_protected_count: number;
    status: string;
    reason: string | null;
    created_at_unix: string;
}

interface ConsentDirectoryOption {
    id: string;
    name: string;
}

interface ConsentFileOption {
    id: string;
    name: string;
    protected: boolean;
}

interface ConsentCenterResponse {
    core_features_gated: boolean;
    purposes: ConsentPurposeStatus[];
    music_taste: MusicTasteStatus;
    contributions: ContributionsSummary;
    ai_mcp_tokens: AiMcpTokenSummary[];
    ai_mcp_audit_logs: AiMcpAuditLogItem[];
    directories: ConsentDirectoryOption[];
    candidate_files: ConsentFileOption[];
}

export function ConsentCenterSection({ onPendingChange }: { onPendingChange?: (pending: boolean) => void }) {
    const t = useAccountText();
    const locale = useLocale();
    const [data, setData] = useState<ConsentCenterResponse | null>(null);
    const [loading, setLoading] = useState(true);
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState('');
    const [notice, setNotice] = useState('');

    // Voluntary file contributions state
    const [selectedFileId, setSelectedFileId] = useState('');
    const [metadataOnly, setMetadataOnly] = useState(true);

    // Scoped AI / MCP token form state
    const [tokenName, setTokenName] = useState('');
    const [accessMode, setAccessMode] = useState<AiMcpAccessMode>('mcp_read');
    const [selectedDirs, setSelectedDirs] = useState<string[]>([]);
    const [expiresDays, setExpiresDays] = useState('14');
    const [maxUses, setMaxUses] = useState('');
    const [allowModelTraining, setAllowModelTraining] = useState(false);
    const [preview, setPreview] = useState<AiMcpPreview | null>(null);
    const [revealedToken, setRevealedToken] = useState<string | null>(null);

    const setWorking = useCallback(
        (next: boolean) => {
            setBusy(next);
            onPendingChange?.(next);
        },
        [onPendingChange],
    );

    const load = useCallback(async () => {
        setLoading(true);
        setError('');
        try {
            const payload = await json<ConsentCenterResponse>('/account/consent-center');
            setData(payload);
            setSelectedFileId((prev) => {
                if (prev && payload.candidate_files.some((f) => f.id === prev && !f.protected)) {
                    return prev;
                }
                return payload.candidate_files.find((f) => !f.protected)?.id ?? '';
            });
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setLoading(false);
        }
    }, [locale]);

    useEffect(() => {
        void load();
    }, [load]);

    const formatDate = (unix: string) => new Date(Number(unix) * 1000).toLocaleString(locale === 'fa' ? 'fa-IR' : 'en');

    const purposeMap = new Map<string, ConsentPurposeStatus>((data?.purposes ?? []).map((p) => [p.purpose_key, p]));
    const isGranted = (key: ConsentPurposeKey) => Boolean(purposeMap.get(key)?.granted);
    const trainingAllowed = isGranted('ai_model_training');
    const isAiMode = accessMode === 'ai_per_task' || accessMode === 'ai_folder_scoped';

    const togglePurpose = async (purposeKey: ConsentPurposeKey, nextGranted: boolean) => {
        const current = purposeMap.get(purposeKey);
        setWorking(true);
        setError('');
        setNotice('');
        try {
            await mutate<ConsentPurposeStatus>(
                `/account/consent-center/purposes/${encodeURIComponent(purposeKey)}`,
                'PUT',
                {
                    granted: nextGranted,
                    policy_version: current?.current_policy_version ?? 1,
                },
            );
            setNotice(
                nextGranted
                    ? t('Optional permission enabled.', 'مجوز اختیاری فعال شد.')
                    : t('Permission revoked and linked access updated.', 'مجوز لغو شد و دسترسی‌های وابسته متوقف شدند.'),
            );
            if (!nextGranted && purposeKey === 'ai_model_training') {
                setAllowModelTraining(false);
            }
            setPreview(null);
            await load();
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setWorking(false);
        }
    };

    const handleRevokeAll = async () => {
        setWorking(true);
        setError('');
        setNotice('');
        try {
            const payload = await mutate<ConsentCenterResponse>('/account/consent-center/revoke-all', 'POST', {});
            setData(payload);
            setAllowModelTraining(false);
            setPreview(null);
            setRevealedToken(null);
            setNotice(
                t(
                    'All optional consents revoked. Linked AI/MCP tokens and personal music signals were stopped or cleared.',
                    'همهٔ رضایت‌های اختیاری لغو شدند؛ توکن‌های AI/MCP و سیگنال‌های شخصی موسیقی متوقف یا پاک شدند.',
                ),
            );
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setWorking(false);
        }
    };

    const handleSyncMusic = async () => {
        setWorking(true);
        setError('');
        setNotice('');
        try {
            await mutate('/account/consent-center/music-taste/sync', 'POST', {});
            setNotice(
                t(
                    'Pseudonymized music taste signals updated (Protected tracks excluded).',
                    'سیگنال‌های شبه‌ناشناس سلیقهٔ موسیقی به‌روزرسانی شدند (فایل‌های محافظت‌شده مستثنی هستند).',
                ),
            );
            await load();
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setWorking(false);
        }
    };

    const handleWithdrawMusic = async () => {
        setWorking(true);
        setError('');
        setNotice('');
        try {
            await mutate('/account/consent-center/music-taste', 'DELETE', {});
            setNotice(
                t(
                    'Personal music taste records deleted and consent revoked.',
                    'رکوردهای شخصی سلیقهٔ موسیقی حذف و مجوز آن لغو شد.',
                ),
            );
            await load();
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setWorking(false);
        }
    };

    const handleContribute = async () => {
        if (!selectedFileId) {
            return;
        }
        setWorking(true);
        setError('');
        setNotice('');
        try {
            await mutate('/account/consent-center/contributions', 'POST', {
                file_id: Number(selectedFileId),
                share_metadata_only: metadataOnly,
            });
            setNotice(t('Selected file contribution recorded.', 'مشارکت فایل انتخاب‌شده ثبت شد.'));
            await load();
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setWorking(false);
        }
    };

    const handleRemoveContribution = async (fileId: string) => {
        setWorking(true);
        setError('');
        setNotice('');
        try {
            await mutate(`/account/consent-center/contributions/${encodeURIComponent(fileId)}`, 'DELETE', {});
            setNotice(t('Contribution removed.', 'مشارکت حذف شد.'));
            await load();
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setWorking(false);
        }
    };

    const toggleDirectory = (dirId: string, checked: boolean) => {
        setPreview(null);
        setSelectedDirs((prev) => {
            if (checked) {
                return prev.includes(dirId) ? prev : [...prev, dirId];
            }
            return prev.filter((id) => id !== dirId);
        });
    };

    const handlePreview = async () => {
        setWorking(true);
        setError('');
        setNotice('');
        try {
            const params = new URLSearchParams({
                access_mode: accessMode,
                directory_ids: selectedDirs.join(','),
                allow_model_training: String(allowModelTraining && isAiMode),
            });
            const result = await json<AiMcpPreview>(`/account/consent-center/ai-mcp/preview?${params.toString()}`);
            setPreview(result);
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setWorking(false);
        }
    };

    const handleCreateToken = async () => {
        setWorking(true);
        setError('');
        setNotice('');
        setRevealedToken(null);
        try {
            const parsedMaxUses = maxUses.trim() ? Number(maxUses.trim()) : null;
            const created = await mutate<CreatedAiMcpToken>('/account/consent-center/ai-mcp/tokens', 'POST', {
                name: tokenName.trim(),
                access_mode: accessMode,
                scoped_directory_ids: selectedDirs.map((id) => Number(id)),
                allow_model_training: allowModelTraining && isAiMode,
                expires_in_days: Number(expiresDays) || 14,
                max_uses: parsedMaxUses,
            });
            setRevealedToken(created.plain_text_token);
            setTokenName('');
            setMaxUses('');
            setPreview(null);
            setNotice(
                t(
                    'Scoped token created. Copy it now—it will not be shown again.',
                    'توکن محدود ساخته شد. همین حالا کپی کنید؛ دوباره نمایش داده نمی‌شود.',
                ),
            );
            await load();
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setWorking(false);
        }
    };

    const handleRevokeToken = async (tokenId: string) => {
        setWorking(true);
        setError('');
        setNotice('');
        try {
            await mutate(`/account/consent-center/ai-mcp/tokens/${encodeURIComponent(tokenId)}`, 'DELETE', {});
            setNotice(t('AI/MCP token revoked immediately.', 'توکن AI/MCP فوراً باطل شد.'));
            await load();
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setWorking(false);
        }
    };

    const copyRevealedToken = async () => {
        if (!revealedToken) {
            return;
        }
        try {
            await navigator.clipboard.writeText(revealedToken);
            setNotice(t('Token copied to clipboard.', 'توکن در حافظهٔ کلیپ‌بورد کپی شد.'));
        } catch {
            setError(
                t('Could not copy automatically. Select and copy the token.', 'کپی خودکار انجام نشد؛ دستی کپی کنید.'),
            );
        }
    };

    if (loading && !data) {
        return (
            <p className="text-sm text-muted-foreground">
                {t('Loading Consent Center…', 'در حال بارگذاری مرکز رضایت…')}
            </p>
        );
    }

    const standardFiles = (data?.candidate_files ?? []).filter((f) => !f.protected);

    return (
        <div className="space-y-6">
            <div className="space-y-3 rounded-xl border border-emerald-500/30 bg-emerald-500/8 p-4">
                <div className="flex flex-wrap items-start justify-between gap-3">
                    <div className="space-y-1">
                        <div className="flex items-center gap-2 text-sm font-semibold">
                            <ShieldCheck className="size-4 text-emerald-600 dark:text-emerald-400" aria-hidden="true" />
                            <span>
                                {t(
                                    'Consent Center (all optional switches default OFF)',
                                    'مرکز رضایت (همهٔ گزینه‌ها پیش‌فرض خاموش)',
                                )}
                            </span>
                        </div>
                        <p className="text-xs leading-6 text-foreground/85">
                            {t(TRUST_GUIDING_PRINCIPLE.en, TRUST_GUIDING_PRINCIPLE.fa)}
                        </p>
                        <p className="text-xs text-muted-foreground">
                            {t(
                                'Zero privacy penalty: core storage, sync, Music, Gallery, and Private Vault features never require opting in.',
                                'بدون هیچ جریمهٔ حریم خصوصی: امکانات اصلی ذخیره‌سازی، همگام‌سازی، موزیک، گالری و Vault خصوصی هرگز به رضایت اختیاری وابسته نیستند.',
                            )}
                        </p>
                    </div>
                    <Button
                        type="button"
                        variant="destructive"
                        size="sm"
                        data-consent-revoke-all=""
                        disabled={busy}
                        onClick={() => void handleRevokeAll()}
                    >
                        {t('Revoke all optional consents', 'لغو همهٔ مجوزهای اختیاری')}
                    </Button>
                </div>
            </div>

            {error && (
                <div
                    role="alert"
                    className="rounded-lg border border-destructive/40 bg-destructive/10 px-3 py-2 text-xs text-destructive"
                >
                    {error}
                </div>
            )}
            {notice && (
                <div
                    role="status"
                    className="rounded-lg border border-emerald-500/30 bg-emerald-500/10 px-3 py-2 text-xs text-emerald-800 dark:text-emerald-200"
                >
                    {notice}
                </div>
            )}

            <section className="space-y-3" aria-labelledby="consent-purposes-heading">
                <h3 id="consent-purposes-heading" className="text-sm font-semibold">
                    {t('Independent opt-in purposes', 'مجوزهای مستقل و اختیاری')}
                </h3>
                <div className="grid gap-3 md:grid-cols-2">
                    {CONSENT_PURPOSE_CARDS.map((card) => {
                        const status = purposeMap.get(card.purposeKey);
                        const granted = Boolean(status?.granted);
                        const needsReconsent = Boolean(status?.requires_reconsent);
                        return (
                            <article
                                key={card.purposeKey}
                                data-consent-card={card.purposeKey}
                                className="flex flex-col gap-3 rounded-xl border border-border/80 bg-muted/15 p-3.5"
                            >
                                <div className="flex items-start justify-between gap-3">
                                    <div className="min-w-0 space-y-1">
                                        <p className="text-sm font-semibold">{t(card.title.en, card.title.fa)}</p>
                                        <div className="flex flex-wrap items-center gap-1.5">
                                            <Badge variant="outline" className="text-[11px]">
                                                v{status?.current_policy_version ?? 1}
                                            </Badge>
                                            <Badge
                                                variant={granted ? 'default' : 'secondary'}
                                                className={
                                                    granted
                                                        ? 'border-emerald-500/30 bg-emerald-500/15 text-emerald-800 dark:text-emerald-200'
                                                        : ''
                                                }
                                            >
                                                {granted ? t('Granted', 'فعال') : t('Off', 'خاموش')}
                                            </Badge>
                                            {needsReconsent && (
                                                <Badge
                                                    variant="outline"
                                                    className="border-amber-500/40 bg-amber-500/15 text-amber-800 dark:text-amber-200"
                                                >
                                                    {t('Re-consent required', 'نیاز به تأیید مجدد')}
                                                </Badge>
                                            )}
                                        </div>
                                    </div>
                                    <Switch
                                        aria-label={t(card.title.en, card.title.fa)}
                                        checked={granted}
                                        disabled={busy}
                                        onCheckedChange={(checked) => void togglePurpose(card.purposeKey, checked)}
                                    />
                                </div>
                                <dl className="space-y-1.5 text-xs leading-5">
                                    <div>
                                        <dt className="inline font-semibold text-foreground">
                                            {t('What is shared: ', 'چه چیزی به اشتراک گذاشته می‌شود: ')}
                                        </dt>
                                        <dd className="inline text-muted-foreground">
                                            {t(card.whatShared.en, card.whatShared.fa)}
                                        </dd>
                                    </div>
                                    <div>
                                        <dt className="inline font-semibold text-foreground">
                                            {t('Never shared: ', 'هرگز به اشتراک گذاشته نمی‌شود: ')}
                                        </dt>
                                        <dd className="inline text-muted-foreground">
                                            {t(card.neverShared.en, card.neverShared.fa)}
                                        </dd>
                                    </div>
                                    <div>
                                        <dt className="inline font-semibold text-foreground">
                                            {t('Why & where used: ', 'چرا و کجا استفاده می‌شود: ')}
                                        </dt>
                                        <dd className="inline text-muted-foreground">
                                            {t(card.whyUsed.en, card.whyUsed.fa)}
                                        </dd>
                                    </div>
                                    <div>
                                        <dt className="inline font-semibold text-foreground">
                                            {t('How to disable/delete: ', 'نحوهٔ غیرفعال‌سازی و حذف: ')}
                                        </dt>
                                        <dd className="inline text-muted-foreground">
                                            {t(card.howToDisable.en, card.howToDisable.fa)}
                                        </dd>
                                    </div>
                                </dl>
                            </article>
                        );
                    })}
                </div>
            </section>

            {/* Music taste pseudonymized sharing panel */}
            <section data-consent-music-panel="" className="space-y-3 rounded-xl border border-border/80 bg-card p-4">
                <div className="flex flex-wrap items-center justify-between gap-2">
                    <div className="flex items-center gap-2 text-sm font-semibold">
                        <Music className="size-4 text-sky-600 dark:text-sky-400" aria-hidden="true" />
                        <h3>{t('Pseudonymized music taste sharing', 'اشتراک شبه‌ناشناس سلیقهٔ موسیقی')}</h3>
                    </div>
                    <div className="flex flex-wrap gap-2">
                        <Button
                            type="button"
                            size="sm"
                            variant="outline"
                            disabled={busy || !isGranted('music_taste_insights')}
                            onClick={() => void handleSyncMusic()}
                        >
                            {t('Sync music tastes', 'همگام‌سازی سلیقهٔ موسیقی')}
                        </Button>
                        <Button
                            type="button"
                            size="sm"
                            variant="ghost"
                            disabled={busy}
                            onClick={() => void handleWithdrawMusic()}
                        >
                            <Trash2 className="size-3.5" aria-hidden="true" />
                            {t('Withdraw & delete personal signals', 'لغو و حذف رکوردهای شخصی')}
                        </Button>
                    </div>
                </div>
                <div className="flex flex-wrap gap-3 text-xs text-muted-foreground">
                    <span>
                        {t('Personal signals: ', 'سیگنال‌های شخصی: ')}
                        <strong className="text-foreground">{data?.music_taste.personal_signal_count ?? 0}</strong>
                    </span>
                    <span>
                        {t('Non-identifiable aggregate buckets: ', 'دسته‌های تجمیعی غیرقابل‌شناسایی: ')}
                        <strong className="text-foreground">{data?.music_taste.aggregate_bucket_count ?? 0}</strong>
                    </span>
                </div>
                <p className="text-xs leading-5 text-muted-foreground">
                    {t(
                        data?.music_taste.withdrawal_note ??
                            'Withdrawing deletes your personal pseudonymized music-taste rows immediately and blocks future syncs.',
                        'با لغو این مجوز، رکوردهای شبه‌ناشناس شخصی شما بلافاصله حذف و همگام‌سازی‌های بعدی متوقف می‌شوند. آمار تجمیعی غیرقابل‌شناسایی از هویت شما جدا باقی می‌ماند.',
                    )}
                </p>
            </section>

            {/* Voluntary contributions & badges panel */}
            <section
                data-consent-contributions-panel=""
                className="space-y-3 rounded-xl border border-border/80 bg-card p-4"
            >
                <div className="flex flex-wrap items-center justify-between gap-2">
                    <div className="flex items-center gap-2 text-sm font-semibold">
                        <Award className="size-4 text-amber-600 dark:text-amber-400" aria-hidden="true" />
                        <h3>{t('Voluntary contributions, points & badges', 'مشارکت داوطلبانه، امتیازها و نشان‌ها')}</h3>
                    </div>
                    <Badge variant="outline">
                        {t('Points: ', 'امتیاز: ')}
                        {data?.contributions.total_points ?? 0}
                    </Badge>
                </div>

                {data && data.contributions.badges.length > 0 && (
                    <div className="flex flex-wrap gap-2">
                        {data.contributions.badges.map((badgeKey) => {
                            const meta = VOLUNTARY_BADGE_META[badgeKey];
                            return (
                                <Badge
                                    key={badgeKey}
                                    variant="secondary"
                                    title={meta ? t(meta.description.en, meta.description.fa) : badgeKey}
                                >
                                    {meta ? t(meta.label.en, meta.label.fa) : badgeKey}
                                </Badge>
                            );
                        })}
                    </div>
                )}

                <div className="flex flex-wrap items-end gap-3">
                    <div className="min-w-[200px] flex-1 space-y-1">
                        <Label htmlFor="contrib-file-select" className="text-xs">
                            {t(
                                'Select a standard file (Protected ROXIF001 files are blocked)',
                                'انتخاب فایل معمولی (فایل‌های محافظت‌شده ROXIF001 مسدودند)',
                            )}
                        </Label>
                        <AppSelect
                            id="contrib-file-select"
                            value={selectedFileId}
                            disabled={busy || !isGranted('selected_file_contributions') || standardFiles.length === 0}
                            onValueChange={setSelectedFileId}
                            options={
                                standardFiles.length === 0
                                    ? [
                                          {
                                              value: '',
                                              label: t(
                                                  'No eligible standard files',
                                                  'فایل معمولی واجد شرایطی موجود نیست',
                                              ),
                                          },
                                      ]
                                    : standardFiles.map((f) => ({ value: f.id, label: f.name }))
                            }
                        />
                    </div>
                    <label className="flex items-center gap-2 pb-2 text-xs">
                        <Checkbox
                            checked={metadataOnly}
                            onCheckedChange={(checked) => setMetadataOnly(checked === true)}
                        />
                        <span>{t('Share metadata only (+10 pts)', 'فقط فراداده (+۱۰ امتیاز)')}</span>
                    </label>
                    <Button
                        type="button"
                        size="sm"
                        disabled={busy || !isGranted('selected_file_contributions') || !selectedFileId}
                        onClick={() => void handleContribute()}
                    >
                        <UploadCloud className="size-3.5" aria-hidden="true" />
                        {t('Contribute selected file', 'ثبت مشارکت فایل انتخاب‌شده')}
                    </Button>
                </div>

                {(data?.contributions.items ?? []).length > 0 && (
                    <ul className="divide-y divide-border/60 rounded-lg border border-border/70">
                        {data!.contributions.items.map((item) => (
                            <li
                                key={item.id}
                                className="flex flex-wrap items-center justify-between gap-2 px-3 py-2 text-xs"
                            >
                                <div className="min-w-0 space-y-0.5">
                                    <p className="truncate font-medium">{item.file_name}</p>
                                    <p className="text-muted-foreground">
                                        {item.share_metadata_only
                                            ? t('Metadata only', 'فقط فراداده')
                                            : t('Selected standard item', 'فایل معمولی منتخب')}{' '}
                                        · +{item.points_awarded} {t('pts', 'امتیاز')}
                                    </p>
                                </div>
                                <Button
                                    type="button"
                                    size="sm"
                                    variant="ghost"
                                    disabled={busy}
                                    onClick={() => void handleRemoveContribution(item.file_id)}
                                >
                                    <Trash2 className="size-3.5" aria-hidden="true" />
                                    {t('Remove', 'حذف')}
                                </Button>
                            </li>
                        ))}
                    </ul>
                )}
            </section>

            {/* Scoped AI & MCP token manager */}
            <section data-consent-ai-mcp-panel="" className="space-y-4 rounded-xl border border-border/80 bg-card p-4">
                <div className="space-y-1">
                    <div className="flex items-center gap-2 text-sm font-semibold">
                        <Bot className="size-4 text-indigo-600 dark:text-indigo-400" aria-hidden="true" />
                        <h3>{t('Scoped AI & MCP access tokens', 'توکن‌های محدود دسترسی AI و MCP')}</h3>
                    </div>
                    <p className="text-xs leading-5 text-muted-foreground">
                        {t(
                            'Built on hashed, expiring, revocable tokens isolated from normal REST API scopes. Protected (ROXIF001) files, Telegram sessions, and encryption keys are always excluded automatically.',
                            'بر پایهٔ توکن‌های هش‌شده، منقضی‌شونده و قابل باطل‌سازی جدا از دسترسی‌های REST عادی. فایل‌های محافظت‌شده (ROXIF001)، نشست‌های تلگرام و کلیدهای رمزنگاری همیشه به‌صورت خودکار مسدودند.',
                        )}
                    </p>
                </div>

                <div className="grid gap-3 sm:grid-cols-2">
                    <div className="space-y-1">
                        <Label htmlFor="ai-mcp-token-name" className="text-xs">
                            {t('Token label', 'نام توکن')}
                        </Label>
                        <Input
                            id="ai-mcp-token-name"
                            value={tokenName}
                            maxLength={100}
                            placeholder={t('e.g. Research Folder Assistant', 'مثلاً دستیار پوشه پژوهش')}
                            onChange={(e) => setTokenName(e.target.value)}
                        />
                    </div>
                    <div className="space-y-1">
                        <Label htmlFor="ai-mcp-mode" className="text-xs">
                            {t('Access mode', 'حالت دسترسی')}
                        </Label>
                        <AppSelect
                            id="ai-mcp-mode"
                            value={accessMode}
                            onValueChange={(value) => {
                                const next = value as AiMcpAccessMode;
                                setAccessMode(next);
                                setPreview(null);
                                if (next !== 'ai_per_task' && next !== 'ai_folder_scoped') {
                                    setAllowModelTraining(false);
                                }
                            }}
                            options={(Object.keys(AI_MCP_ACCESS_MODE_LABELS) as AiMcpAccessMode[]).map((mode) => ({
                                value: mode,
                                label: t(AI_MCP_ACCESS_MODE_LABELS[mode].en, AI_MCP_ACCESS_MODE_LABELS[mode].fa),
                            }))}
                        />
                    </div>
                    <div className="space-y-1">
                        <Label htmlFor="ai-mcp-expiry" className="text-xs">
                            {t('Expires in (days, 1–90)', 'انقضا (روز، ۱ تا ۹۰)')}
                        </Label>
                        <Input
                            id="ai-mcp-expiry"
                            type="number"
                            min={1}
                            max={90}
                            value={expiresDays}
                            onChange={(e) => setExpiresDays(e.target.value)}
                        />
                    </div>
                    <div className="space-y-1">
                        <Label htmlFor="ai-mcp-max-uses" className="text-xs">
                            {t(
                                'Max uses (optional; default 1 for per-task)',
                                'حداکثر استفاده (اختیاری؛ پیش‌فرض ۱ برای موردی)',
                            )}
                        </Label>
                        <Input
                            id="ai-mcp-max-uses"
                            type="number"
                            min={1}
                            max={10000}
                            value={maxUses}
                            placeholder={
                                accessMode === 'ai_per_task' ? '1' : t('Unlimited until expiry', 'نامحدود تا انقضا')
                            }
                            onChange={(e) => setMaxUses(e.target.value)}
                        />
                    </div>
                </div>

                <div className="space-y-2">
                    <div className="flex items-center gap-1.5 text-xs font-medium">
                        <FolderLock className="size-3.5 text-muted-foreground" aria-hidden="true" />
                        <span>
                            {t(
                                'Allowed folders (required for folder-scoped & MCP modes)',
                                'پوشه‌های مجاز (برای حالت محدود به پوشه و MCP الزامی)',
                            )}
                        </span>
                    </div>
                    {(data?.directories ?? []).length === 0 ? (
                        <p className="text-xs text-muted-foreground">
                            {t('No folders created yet.', 'هنوز پوشه‌ای ساخته نشده است.')}
                        </p>
                    ) : (
                        <div className="flex max-h-36 flex-wrap gap-2 overflow-y-auto rounded-lg border border-border/70 p-2.5">
                            {data!.directories.map((dir) => (
                                <label key={dir.id} className="flex items-center gap-1.5 text-xs">
                                    <Checkbox
                                        checked={selectedDirs.includes(dir.id)}
                                        onCheckedChange={(checked) => toggleDirectory(dir.id, checked === true)}
                                    />
                                    <span>{dir.name}</span>
                                </label>
                            ))}
                        </div>
                    )}
                </div>

                <label className="flex items-start gap-2 rounded-lg border border-amber-500/30 bg-amber-500/8 p-2.5 text-xs">
                    <Checkbox
                        checked={allowModelTraining && isAiMode && trainingAllowed}
                        disabled={!isAiMode || !trainingAllowed || busy}
                        onCheckedChange={(checked) => setAllowModelTraining(checked === true)}
                    />
                    <span className="leading-5">
                        {t(
                            'Allow eligible non-protected signals for model training (default OFF; requires the separate "AI model training opt-in" toggle above).',
                            'اجازهٔ استفاده از سیگنال‌های غیرمحافظت‌شده برای آموزش مدل (پیش‌فرض خاموش؛ نیازمند فعال‌سازی مجوز جداگانهٔ آموزش مدل در بالا).',
                        )}
                    </span>
                </label>

                <div className="flex flex-wrap gap-2">
                    <Button
                        type="button"
                        size="sm"
                        variant="outline"
                        disabled={busy}
                        onClick={() => void handlePreview()}
                    >
                        <Eye className="size-3.5" aria-hidden="true" />
                        {t('Preview access', 'پیش‌نمایش دسترسی')}
                    </Button>
                    <Button
                        type="button"
                        size="sm"
                        disabled={busy || tokenName.trim().length === 0}
                        onClick={() => void handleCreateToken()}
                    >
                        {t('Create scoped token', 'ساخت توکن محدود')}
                    </Button>
                </div>

                {preview && (
                    <div className="space-y-1 rounded-lg border border-sky-500/30 bg-sky-500/8 p-3 text-xs">
                        <p className="font-semibold">{t('Pre-grant access preview', 'پیش‌نمایش پیش از صدور مجوز')}</p>
                        <p>
                            {t(
                                `This token can access ${preview.accessible_standard_files} standard file(s); ${preview.excluded_protected_files} Protected (ROXIF001) file(s) are automatically excluded.`,
                                `این توکن به ${preview.accessible_standard_files} فایل معمولی دسترسی دارد؛ ${preview.excluded_protected_files} فایل محافظت‌شده (ROXIF001) به‌طور خودکار مستثنی شده‌اند.`,
                            )}
                        </p>
                        <p className="text-muted-foreground">
                            {t(
                                `Telegram sessions excluded: ${preview.excludes_telegram_sessions ? 'yes' : 'no'} · Encryption keys excluded: ${preview.excludes_encryption_keys ? 'yes' : 'no'} · Model training: ${preview.model_training_enabled ? 'enabled' : 'disabled'}.`,
                                `حذف نشست‌های تلگرام: بله · حذف کلیدهای رمزنگاری: بله · آموزش مدل: ${preview.model_training_enabled ? 'فعال' : 'غیرفعال'}.`,
                            )}
                        </p>
                    </div>
                )}

                {revealedToken && (
                    <div className="space-y-2 rounded-lg border border-amber-500/40 bg-amber-500/10 p-3 text-xs">
                        <div className="flex items-center gap-2 font-semibold">
                            <ShieldAlert className="size-4 text-amber-600 dark:text-amber-400" aria-hidden="true" />
                            <span>
                                {t(
                                    'Copy your new token now (shown once)',
                                    'توکن جدید را همین حالا کپی کنید (فقط یک‌بار نمایش داده می‌شود)',
                                )}
                            </span>
                        </div>
                        <div className="flex flex-wrap items-center gap-2">
                            <code
                                dir="ltr"
                                className="min-w-0 flex-1 break-all rounded bg-background/80 px-2 py-1 font-mono text-[11px]"
                            >
                                {revealedToken}
                            </code>
                            <Button type="button" size="sm" variant="outline" onClick={() => void copyRevealedToken()}>
                                <Copy className="size-3.5" aria-hidden="true" />
                                {t('Copy', 'کپی')}
                            </Button>
                        </div>
                    </div>
                )}

                {(data?.ai_mcp_tokens ?? []).length > 0 && (
                    <div className="space-y-2">
                        <h4 className="text-xs font-semibold">
                            {t('Active & revoked AI/MCP tokens', 'توکن‌های AI/MCP فعال و باطل‌شده')}
                        </h4>
                        <ul className="divide-y divide-border/60 rounded-lg border border-border/70">
                            {data!.ai_mcp_tokens.map((tok) => (
                                <li
                                    key={tok.id}
                                    className="flex flex-wrap items-center justify-between gap-2 px-3 py-2 text-xs"
                                >
                                    <div className="min-w-0 space-y-0.5">
                                        <p className="font-medium">
                                            {tok.name}{' '}
                                            <code dir="ltr" className="text-[11px] text-muted-foreground">
                                                {tok.token_prefix}…
                                            </code>
                                        </p>
                                        <p className="text-muted-foreground">
                                            {t(
                                                AI_MCP_ACCESS_MODE_LABELS[tok.access_mode]?.en ?? tok.access_mode,
                                                AI_MCP_ACCESS_MODE_LABELS[tok.access_mode]?.fa ?? tok.access_mode,
                                            )}{' '}
                                            · {t('Uses:', 'استفاده:')} {tok.use_count}
                                            {tok.max_uses != null ? `/${tok.max_uses}` : ''}
                                            {tok.expires_at_unix
                                                ? ` · ${t('Expires:', 'انقضا:')} ${formatDate(tok.expires_at_unix)}`
                                                : ''}
                                            {tok.allow_model_training ? ` · ${t('Training ON', 'آموزش فعال')}` : ''}
                                        </p>
                                    </div>
                                    {tok.revoked_at_unix ? (
                                        <Badge variant="secondary">{t('Revoked', 'باطل‌شده')}</Badge>
                                    ) : (
                                        <Button
                                            type="button"
                                            size="sm"
                                            variant="outline"
                                            disabled={busy}
                                            onClick={() => void handleRevokeToken(tok.id)}
                                        >
                                            {t('Revoke', 'باطل‌کردن')}
                                        </Button>
                                    )}
                                </li>
                            ))}
                        </ul>
                    </div>
                )}

                {(data?.ai_mcp_audit_logs ?? []).length > 0 && (
                    <div className="space-y-2">
                        <h4 className="text-xs font-semibold">
                            {t('Per-call AI/MCP access audit log', 'گزارش هر فراخوانی AI/MCP')}
                        </h4>
                        <div className="overflow-x-auto rounded-lg border border-border/70">
                            <table className="w-full min-w-[540px] border-collapse text-start text-xs">
                                <thead className="border-b border-border/70 bg-muted/40 text-muted-foreground">
                                    <tr>
                                        <th scope="col" className="p-2 text-start">
                                            {t('Tool', 'ابزار')}
                                        </th>
                                        <th scope="col" className="p-2 text-start">
                                            {t('Mode', 'حالت')}
                                        </th>
                                        <th scope="col" className="p-2 text-start">
                                            {t('Status', 'وضعیت')}
                                        </th>
                                        <th scope="col" className="p-2 text-start">
                                            {t('Returned / Excluded', 'بازگشتی / مستثنی')}
                                        </th>
                                        <th scope="col" className="p-2 text-start">
                                            {t('Time', 'زمان')}
                                        </th>
                                    </tr>
                                </thead>
                                <tbody className="divide-y divide-border/50">
                                    {data!.ai_mcp_audit_logs.map((entry) => (
                                        <tr key={entry.id}>
                                            <td className="p-2 font-mono text-[11px]">{entry.tool_name}</td>
                                            <td className="p-2 text-muted-foreground">{entry.access_mode}</td>
                                            <td className="p-2">
                                                <Badge
                                                    variant={entry.status === 'allowed' ? 'outline' : 'secondary'}
                                                    className={
                                                        entry.status === 'denied'
                                                            ? 'border-destructive/30 bg-destructive/10 text-destructive'
                                                            : ''
                                                    }
                                                >
                                                    {entry.status}
                                                    {entry.reason ? ` (${entry.reason})` : ''}
                                                </Badge>
                                            </td>
                                            <td className="p-2">
                                                {entry.returned_items_count} / {entry.excluded_protected_count}
                                            </td>
                                            <td className="p-2 text-muted-foreground">
                                                {formatDate(entry.created_at_unix)}
                                            </td>
                                        </tr>
                                    ))}
                                </tbody>
                            </table>
                        </div>
                    </div>
                )}
            </section>
        </div>
    );
}
