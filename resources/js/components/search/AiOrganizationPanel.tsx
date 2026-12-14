import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { IconBadge } from '@/components/ui/icon-badge';
import { Input } from '@/components/ui/input';
import { json, mutate } from '@/lib/catalog-ui';
import { useLocale } from '@/lib/ui-preferences';
import { FolderTree, Lock, RefreshCw, Search, Sparkles, Tag, Wand2 } from 'lucide-react';
import { useEffect, useState } from 'react';

type AiPreferences = {
    enabled: boolean;
    provider: 'ollama' | 'local_lexical';
    base_url: string;
    embedding_model: string;
    chat_model: string;
    auto_tag_enabled: boolean;
    encrypted_excluded: boolean;
};

type SemanticHit = {
    file_id: string;
    name: string;
    mime_type: string | null;
    size_bytes: number;
    score: number;
    matched_keywords: string[];
    provider: string;
};

type TagSuggestion = {
    file_id: string;
    file_name: string;
    tag: string;
    confidence: number;
    applied: boolean;
};

type SmartPlanItem = {
    file_id: string;
    file_name: string;
    target_folder: string;
    confidence: number;
    reason: string;
};

const fieldClass =
    'h-8 w-full min-w-0 rounded-md border border-input bg-background px-2.5 py-1 text-[13px] focus-visible:outline-2 focus-visible:outline-ring';

export default function AiOrganizationPanel({ onOrganized }: { onOrganized?: () => void }) {
    const locale = useLocale();
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);

    const [prefs, setPrefs] = useState<AiPreferences>({
        enabled: false,
        provider: 'ollama',
        base_url: 'http://127.0.0.1:11434',
        embedding_model: 'nomic-embed-text',
        chat_model: 'llama3.2:3b',
        auto_tag_enabled: false,
        encrypted_excluded: true,
    });
    const [loadingPrefs, setLoadingPrefs] = useState(true);
    const [busy, setBusy] = useState(false);
    const [notice, setNotice] = useState('');
    const [error, setError] = useState('');
    const [semanticQuery, setSemanticQuery] = useState('');
    const [hits, setHits] = useState<SemanticHit[]>([]);
    const [tagSuggestions, setTagSuggestions] = useState<TagSuggestion[]>([]);
    const [orgPlan, setOrgPlan] = useState<SmartPlanItem[]>([]);

    useEffect(() => {
        const controller = new AbortController();
        json<AiPreferences>('/ai/preferences', { signal: controller.signal })
            .then((data) => {
                if (!controller.signal.aborted) {
                    setPrefs(data);
                }
            })
            .catch(() => {
                if (!controller.signal.aborted) {
                    setError(t('Could not load AI preferences.', 'بارگذاری تنظیمات هوش مصنوعی ناموفق بود.'));
                }
            })
            .finally(() => {
                if (!controller.signal.aborted) setLoadingPrefs(false);
            });
        return () => controller.abort();
    }, []);

    async function savePrefs(nextPrefs: AiPreferences) {
        setBusy(true);
        setError('');
        setNotice('');
        try {
            const updated = await mutate<AiPreferences>('/ai/preferences', 'PATCH', nextPrefs);
            setPrefs(updated);
            setNotice(t('AI preferences saved.', 'تنظیمات هوش مصنوعی ذخیره شد.'));
        } catch (err) {
            setError(
                err instanceof Error ? err.message : t('Failed to save preferences.', 'ذخیره تنظیمات ناموفق بود.'),
            );
        } finally {
            setBusy(false);
        }
    }

    async function runReindex() {
        setBusy(true);
        setError('');
        setNotice('');
        try {
            const res = await mutate<{
                indexed_count: number;
                skipped_encrypted: number;
                provider_used: string;
            }>('/ai/index', 'POST', {});
            setNotice(
                t(
                    `Indexed ${res.indexed_count} files (${res.skipped_encrypted} encrypted excluded, provider: ${res.provider_used}).`,
                    `${res.indexed_count} فایل ایندکس شد (${res.skipped_encrypted} فایل رمزنگاری‌شده مستثنی شد، ارائه‌دهنده: ${res.provider_used}).`,
                ),
            );
        } catch (err) {
            setError(err instanceof Error ? err.message : t('Indexing failed.', 'ایندکس محتوا ناموفق بود.'));
        } finally {
            setBusy(false);
        }
    }

    async function runSemanticSearch() {
        const q = semanticQuery.trim();
        if (!q) return;
        setBusy(true);
        setError('');
        setNotice('');
        try {
            const res = await json<{ hits: SemanticHit[]; provider_used: string }>(
                `/ai/search?q=${encodeURIComponent(q)}&limit=12`,
            );
            setHits(res.hits);
            if (res.hits.length === 0) {
                setNotice(t('No semantic matches found.', 'نتیجه معنایی پیدا نشد.'));
            }
        } catch (err) {
            setError(err instanceof Error ? err.message : t('Semantic search failed.', 'جست‌وجوی معنایی ناموفق بود.'));
        } finally {
            setBusy(false);
        }
    }

    async function runAutoTag(apply: boolean) {
        setBusy(true);
        setError('');
        setNotice('');
        try {
            const res = await mutate<{
                suggestions: TagSuggestion[];
                applied_count: number;
                skipped_encrypted: number;
            }>('/ai/auto-tag', 'POST', { apply });
            setTagSuggestions(res.suggestions);
            setNotice(
                apply
                    ? t(
                          `Applied ${res.applied_count} tags (${res.skipped_encrypted} encrypted excluded).`,
                          `${res.applied_count} برچسب اعمال شد (${res.skipped_encrypted} فایل رمزنگاری‌شده مستثنی شد).`,
                      )
                    : t(
                          `Generated ${res.suggestions.length} tag suggestions.`,
                          `${res.suggestions.length} پیشنهاد برچسب تولید شد.`,
                      ),
            );
        } catch (err) {
            setError(err instanceof Error ? err.message : t('Auto-tagging failed.', 'برچسب‌گذاری خودکار ناموفق بود.'));
        } finally {
            setBusy(false);
        }
    }

    async function loadSmartOrgPlan() {
        setBusy(true);
        setError('');
        setNotice('');
        try {
            const res = await json<{ items: SmartPlanItem[]; skipped_encrypted: number }>('/ai/organize/plan');
            setOrgPlan(res.items);
            setNotice(
                t(
                    `${res.items.length} root files can be organized (${res.skipped_encrypted} encrypted excluded).`,
                    `${res.items.length} فایل در ریشه آماده دسته‌بندی است (${res.skipped_encrypted} فایل رمزنگاری‌شده مستثنی شد).`,
                ),
            );
        } catch (err) {
            setError(
                err instanceof Error
                    ? err.message
                    : t('Failed to build organization plan.', 'ساخت برنامه سازماندهی ناموفق بود.'),
            );
        } finally {
            setBusy(false);
        }
    }

    async function applySmartOrg() {
        setBusy(true);
        setError('');
        setNotice('');
        try {
            const res = await mutate<{ moved_count: number; created_folders: string[] }>('/ai/organize/apply', 'POST', {
                file_ids: orgPlan.map((item) => Number(item.file_id)).filter((id) => Number.isFinite(id) && id > 0),
            });
            setOrgPlan([]);
            setNotice(
                t(
                    `Organized ${res.moved_count} files into ${res.created_folders.length} new folders.`,
                    `${res.moved_count} فایل در ${res.created_folders.length} پوشه جدید مرتب شد.`,
                ),
            );
            onOrganized?.();
        } catch (err) {
            setError(
                err instanceof Error
                    ? err.message
                    : t('Smart organization failed.', 'اعمال سازماندهی هوشمند ناموفق بود.'),
            );
        } finally {
            setBusy(false);
        }
    }

    return (
        <section className="content-arrive space-y-3 rounded-xl border border-border/75 bg-card p-3.5 shadow-xs">
            <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex items-center gap-2">
                    <IconBadge icon={Wand2} tone="violet" size="sm" />
                    <div>
                        <h2 className="text-sm font-medium">
                            {t('Local AI Assistant (Opt-In Ollama)', 'دستیار هوش مصنوعی محلی (Ollama اختیاری)')}
                        </h2>
                        <p className="text-xs text-muted-foreground">
                            {t(
                                'Runs semantic indexing, auto-tagging, and folder planning locally on your machine.',
                                'ایندکس معنایی، برچسب‌گذاری و پیشنهاد پوشه به‌صورت محلی و فقط در صورت فعال‌سازی انجام می‌شود.',
                            )}
                        </p>
                    </div>
                </div>
                <Badge variant="outline" className="gap-1 text-xs">
                    <Lock className="size-3" aria-hidden="true" />
                    {t('Encrypted files excluded', 'فایل‌های رمزنگاری‌شده مستثنی هستند')}
                </Badge>
            </div>

            {!loadingPrefs && (
                <div className="grid gap-2.5 sm:grid-cols-2 lg:grid-cols-4">
                    <label className="flex items-center gap-2 text-xs font-medium">
                        <input
                            type="checkbox"
                            checked={prefs.enabled}
                            disabled={busy}
                            onChange={(e) => {
                                const next = { ...prefs, enabled: e.target.checked };
                                setPrefs(next);
                                void savePrefs(next);
                            }}
                        />
                        {t('Enable local AI organization', 'فعال‌سازی هوش مصنوعی محلی')}
                    </label>
                    <label className="block space-y-1 text-xs">
                        <span className="text-muted-foreground">{t('Engine', 'موتور')}</span>
                        <select
                            className={fieldClass}
                            value={prefs.provider}
                            disabled={busy}
                            onChange={(e) =>
                                setPrefs((p) => ({ ...p, provider: e.target.value as 'ollama' | 'local_lexical' }))
                            }
                        >
                            <option value="ollama">
                                {t('Local Ollama + fallback', 'Ollama محلی + پشتیبان آفلاین')}
                            </option>
                            <option value="local_lexical">{t('Built-in lexical engine', 'موتور آفلاین داخلی')}</option>
                        </select>
                    </label>
                    <label className="block space-y-1 text-xs">
                        <span className="text-muted-foreground">{t('Ollama URL', 'آدرس Ollama')}</span>
                        <Input
                            className={fieldClass}
                            dir="ltr"
                            value={prefs.base_url}
                            disabled={busy}
                            onChange={(e) => setPrefs((p) => ({ ...p, base_url: e.target.value }))}
                        />
                    </label>
                    <label className="block space-y-1 text-xs">
                        <span className="text-muted-foreground">{t('Embedding model', 'مدل برداری')}</span>
                        <div className="flex gap-1.5">
                            <Input
                                className={fieldClass}
                                dir="ltr"
                                value={prefs.embedding_model}
                                disabled={busy}
                                onChange={(e) => setPrefs((p) => ({ ...p, embedding_model: e.target.value }))}
                            />
                            <Button
                                type="button"
                                size="sm"
                                variant="outline"
                                disabled={busy}
                                onClick={() => void savePrefs(prefs)}
                            >
                                {t('Save', 'ذخیره')}
                            </Button>
                        </div>
                    </label>
                </div>
            )}

            {prefs.enabled && (
                <div className="space-y-3 border-t border-border/60 pt-3">
                    <div className="flex flex-wrap items-center gap-2">
                        <div className="flex min-w-56 flex-1 items-center gap-1.5">
                            <Input
                                type="search"
                                className={fieldClass}
                                placeholder={t(
                                    'Semantic concept search (e.g. billing pdf, chill music)…',
                                    'جست‌وجوی معنایی (مثلاً فاکتور مالی یا موسیقی آرام)…',
                                )}
                                value={semanticQuery}
                                onChange={(e) => setSemanticQuery(e.target.value)}
                                onKeyDown={(e) => {
                                    if (e.key === 'Enter') {
                                        e.preventDefault();
                                        void runSemanticSearch();
                                    }
                                }}
                            />
                            <Button
                                type="button"
                                size="sm"
                                variant="secondary"
                                disabled={busy}
                                onClick={() => void runSemanticSearch()}
                            >
                                <Search className="size-3.5" aria-hidden="true" />
                                {t('Semantic', 'معنایی')}
                            </Button>
                        </div>
                        <Button
                            type="button"
                            size="sm"
                            variant="outline"
                            disabled={busy}
                            onClick={() => void runReindex()}
                        >
                            <RefreshCw className="size-3.5" aria-hidden="true" />
                            {t('Reindex', 'بازسازی ایندکس')}
                        </Button>
                        <Button
                            type="button"
                            size="sm"
                            variant="outline"
                            disabled={busy}
                            onClick={() => void runAutoTag(false)}
                        >
                            <Tag className="size-3.5" aria-hidden="true" />
                            {t('Suggest tags', 'پیشنهاد برچسب')}
                        </Button>
                        <Button
                            type="button"
                            size="sm"
                            variant="outline"
                            disabled={busy}
                            onClick={() => void runAutoTag(true)}
                        >
                            <Sparkles className="size-3.5" aria-hidden="true" />
                            {t('Apply tags', 'اعمال برچسب')}
                        </Button>
                        <Button
                            type="button"
                            size="sm"
                            variant="outline"
                            disabled={busy}
                            onClick={() => void loadSmartOrgPlan()}
                        >
                            <FolderTree className="size-3.5" aria-hidden="true" />
                            {t('Smart organize', 'پیشنهاد پوشه')}
                        </Button>
                    </div>

                    {hits.length > 0 && (
                        <ul className="divide-y rounded-lg border border-border/60 text-xs">
                            {hits.map((hit) => (
                                <li
                                    key={hit.file_id}
                                    className="flex flex-wrap items-center justify-between gap-2 px-3 py-2"
                                >
                                    <span className="font-medium" dir="auto">
                                        {hit.name}
                                    </span>
                                    <div className="flex items-center gap-1.5 text-muted-foreground">
                                        {hit.matched_keywords.slice(0, 3).map((kw) => (
                                            <Badge key={kw} variant="secondary" className="text-[11px]">
                                                {kw}
                                            </Badge>
                                        ))}
                                        <span>{Math.round(hit.score * 100)}%</span>
                                    </div>
                                </li>
                            ))}
                        </ul>
                    )}

                    {tagSuggestions.length > 0 && (
                        <div className="flex flex-wrap gap-1.5 text-xs">
                            {tagSuggestions.slice(0, 12).map((s) => (
                                <Badge key={`${s.file_id}:${s.tag}`} variant={s.applied ? 'default' : 'outline'}>
                                    {s.file_name}: #{s.tag}
                                </Badge>
                            ))}
                        </div>
                    )}

                    {orgPlan.length > 0 && (
                        <div className="space-y-2 rounded-lg border border-border/60 p-2.5 text-xs">
                            <div className="flex items-center justify-between">
                                <span className="font-medium">
                                    {t('Proposed folder moves (unencrypted root files)', 'پیشنهاد انتقال فایل‌های ریشه')}
                                </span>
                                <Button type="button" size="sm" disabled={busy} onClick={() => void applySmartOrg()}>
                                    {t('Apply moves', 'اعمال انتقال‌ها')}
                                </Button>
                            </div>
                            <ul className="space-y-1 text-muted-foreground">
                                {orgPlan.slice(0, 8).map((item) => (
                                    <li key={item.file_id} className="flex justify-between gap-2">
                                        <span dir="auto">{item.file_name}</span>
                                        <span>→ {item.target_folder}</span>
                                    </li>
                                ))}
                            </ul>
                        </div>
                    )}
                </div>
            )}

            {(error || notice) && (
                <p className={`text-xs ${error ? 'text-destructive' : 'text-muted-foreground'}`}>{error || notice}</p>
            )}
        </section>
    );
}
