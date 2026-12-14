import { Badge } from '@/components/ui/badge';
import { Button, buttonVariants } from '@/components/ui/button';
import { IconBadge } from '@/components/ui/icon-badge';
import { Input } from '@/components/ui/input';
import { Skeleton } from '@/components/ui/skeleton';
import { useLoadingIndicator } from '@/hooks/use-loading-indicator';
import { useNavigationGuard } from '@/layouts/navigation-guard';
import { errorLabel, json, mutate, type Locale } from '@/lib/catalog-ui';
import { useLocale } from '@/lib/ui-preferences';
import { Head, Link } from '@inertiajs/react';
import { GitMerge, Pencil, Plus, RotateCcw, Search, Sparkles, Tag, Trash2, X } from 'lucide-react';
import { useEffect, useMemo, useState, type ReactNode } from 'react';

type TagSummary = {
    id: string;
    parent_id: string | null;
    name: string;
    category: string | null;
    color: string | null;
    aliases: string[];
    item_count: number;
};

type DuplicateCleanupResult = {
    merged_tags: number;
    reassigned_items: number;
};

const TAG_COLORS = ['slate', 'red', 'orange', 'amber', 'emerald', 'teal', 'sky', 'blue', 'violet', 'rose'] as const;

const COLOR_DOTS: Record<string, string> = {
    slate: 'bg-slate-500',
    red: 'bg-red-500',
    orange: 'bg-orange-500',
    amber: 'bg-amber-500',
    emerald: 'bg-emerald-500',
    teal: 'bg-teal-500',
    sky: 'bg-sky-500',
    blue: 'bg-blue-500',
    violet: 'bg-violet-500',
    rose: 'bg-rose-500',
};

const selectClass =
    'h-8 w-full min-w-0 rounded-md border border-input bg-background px-2.5 py-1 text-[13px] focus-visible:outline-2 focus-visible:outline-ring';

function parseParentId(raw: string): number | null {
    if (!raw.trim()) return null;
    const n = Number(raw);
    return Number.isSafeInteger(n) && n > 0 ? n : null;
}

function colorLabel(color: string, locale: Locale): string {
    if (locale !== 'fa') return color;
    const map: Record<string, string> = {
        slate: 'طوسی',
        red: 'قرمز',
        orange: 'نارنجی',
        amber: 'کهربایی',
        emerald: 'زمردی',
        teal: 'فیروزه‌ای',
        sky: 'آسمانی',
        blue: 'آبی',
        violet: 'بنفش',
        rose: 'صورتی',
    };
    return map[color] ?? color;
}

export default function TagExplorer() {
    const locale = useLocale();
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);

    const [tags, setTags] = useState<TagSummary[]>([]);
    const [loading, setLoading] = useState(true);
    const [error, setError] = useState('');
    const [notice, setNotice] = useState('');
    const [busyAction, setBusyAction] = useState(false);
    const [revision, setRevision] = useState(0);

    const [filterText, setFilterText] = useState('');
    const [categoryFilter, setCategoryFilter] = useState<string | null>(null);

    const [createOpen, setCreateOpen] = useState(false);
    const [newName, setNewName] = useState('');
    const [newCategory, setNewCategory] = useState('');
    const [newColor, setNewColor] = useState('');
    const [newParentId, setNewParentId] = useState('');

    const [editingId, setEditingId] = useState<string | null>(null);
    const [editName, setEditName] = useState('');
    const [editCategory, setEditCategory] = useState('');
    const [editColor, setEditColor] = useState('');
    const [editParentId, setEditParentId] = useState('');

    const [aliasTargetId, setAliasTargetId] = useState<string | null>(null);
    const [aliasDraft, setAliasDraft] = useState('');

    const [mergeSourceId, setMergeSourceId] = useState<string | null>(null);
    const [mergeTargetId, setMergeTargetId] = useState('');

    const [deleteConfirmId, setDeleteConfirmId] = useState<string | null>(null);

    const showLoading = useLoadingIndicator(loading && tags.length === 0);
    useNavigationGuard(busyAction);

    useEffect(() => {
        const controller = new AbortController();
        setLoading(true);
        setError('');
        json<{ data: TagSummary[] }>('/tags', { signal: controller.signal })
            .then((res) => {
                if (!controller.signal.aborted) setTags(res.data);
            })
            .catch((err) => {
                if (!controller.signal.aborted) setError(errorLabel(err, locale));
            })
            .finally(() => {
                if (!controller.signal.aborted) setLoading(false);
            });
        return () => controller.abort();
    }, [revision, locale]);

    const categories = useMemo(() => {
        const set = new Set<string>();
        for (const tag of tags) {
            if (tag.category?.trim()) set.add(tag.category.trim());
        }
        return Array.from(set).sort((a, b) => a.localeCompare(b));
    }, [tags]);

    const visibleTags = useMemo(() => {
        const q = filterText.trim().toLowerCase();
        return tags.filter((tag) => {
            if (categoryFilter && (tag.category ?? '') !== categoryFilter) return false;
            if (!q) return true;
            return (
                tag.name.toLowerCase().includes(q) ||
                (tag.category?.toLowerCase().includes(q) ?? false) ||
                tag.aliases.some((alias) => alias.toLowerCase().includes(q))
            );
        });
    }, [tags, filterText, categoryFilter]);

    const childrenByParent = useMemo(() => {
        const map = new Map<string, TagSummary[]>();
        const visibleIds = new Set(visibleTags.map((tag) => tag.id));
        const roots: TagSummary[] = [];

        for (const tag of visibleTags) {
            if (tag.parent_id && visibleIds.has(tag.parent_id) && tag.parent_id !== tag.id) {
                const list = map.get(tag.parent_id) ?? [];
                list.push(tag);
                map.set(tag.parent_id, list);
            } else {
                roots.push(tag);
            }
        }
        return { roots, map };
    }, [visibleTags]);

    async function runMutation(action: () => Promise<void>) {
        if (busyAction) return;
        setBusyAction(true);
        setError('');
        setNotice('');
        try {
            await action();
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setBusyAction(false);
        }
    }

    async function handleCreate(e: React.FormEvent) {
        e.preventDefault();
        if (!newName.trim()) return;
        await runMutation(async () => {
            await mutate<TagSummary>('/tags', 'POST', {
                name: newName.trim(),
                category: newCategory.trim() || null,
                color: newColor || null,
                parent_id: parseParentId(newParentId),
            });
            setNewName('');
            setNewCategory('');
            setNewColor('');
            setNewParentId('');
            setCreateOpen(false);
            setNotice(t('Tag created.', 'برچسب ایجاد شد.'));
            setRevision((v) => v + 1);
        });
    }

    async function handleUpdate(e: React.FormEvent, id: string) {
        e.preventDefault();
        if (!editName.trim()) return;
        await runMutation(async () => {
            await mutate<TagSummary>('/tags/' + encodeURIComponent(id), 'PATCH', {
                name: editName.trim(),
                category: editCategory.trim() || null,
                color: editColor || null,
                parent_id: parseParentId(editParentId),
            });
            setEditingId(null);
            setNotice(t('Tag updated.', 'برچسب به‌روزرسانی شد.'));
            setRevision((v) => v + 1);
        });
    }

    async function handleDelete(id: string) {
        await runMutation(async () => {
            await mutate('/tags/' + encodeURIComponent(id), 'DELETE');
            setDeleteConfirmId(null);
            if (editingId === id) setEditingId(null);
            setNotice(t('Tag deleted.', 'برچسب حذف شد.'));
            setRevision((v) => v + 1);
        });
    }

    async function handleAddAlias(e: React.FormEvent, tagId: string) {
        e.preventDefault();
        if (!aliasDraft.trim()) return;
        await runMutation(async () => {
            await mutate<TagSummary>('/tags/' + encodeURIComponent(tagId) + '/aliases', 'POST', {
                alias: aliasDraft.trim(),
            });
            setAliasDraft('');
            setAliasTargetId(null);
            setNotice(t('Alias added.', 'نام مستعار افزوده شد.'));
            setRevision((v) => v + 1);
        });
    }

    async function handleRemoveAlias(tagId: string, alias: string) {
        await runMutation(async () => {
            await mutate<TagSummary>('/tags/' + encodeURIComponent(tagId) + '/aliases', 'DELETE', { alias });
            setNotice(t('Alias removed.', 'نام مستعار حذف شد.'));
            setRevision((v) => v + 1);
        });
    }

    async function handleMerge(e: React.FormEvent, sourceId: string) {
        e.preventDefault();
        const target = parseParentId(mergeTargetId);
        if (!target || String(target) === sourceId) return;
        await runMutation(async () => {
            await mutate<TagSummary>('/tags/' + encodeURIComponent(sourceId) + '/merge', 'POST', {
                target_id: target,
            });
            setMergeSourceId(null);
            setMergeTargetId('');
            setNotice(t('Tag merged.', 'برچسب ادغام شد.'));
            setRevision((v) => v + 1);
        });
    }

    async function handleCleanupDuplicates() {
        await runMutation(async () => {
            const result = await mutate<DuplicateCleanupResult>('/tags/cleanup-duplicates', 'POST');
            setNotice(
                t(
                    `Cleanup finished: ${result.merged_tags} tags merged, ${result.reassigned_items} assignments kept.`,
                    `پاک‌سازی انجام شد: ${result.merged_tags} برچسب ادغام و ${result.reassigned_items} تخصیص منتقل شد.`,
                ),
            );
            setRevision((v) => v + 1);
        });
    }

    function beginEdit(tag: TagSummary) {
        setEditingId(tag.id);
        setEditName(tag.name);
        setEditCategory(tag.category ?? '');
        setEditColor(tag.color ?? '');
        setEditParentId(tag.parent_id ?? '');
        setMergeSourceId(null);
        setDeleteConfirmId(null);
    }

    function renderNode(tag: TagSummary, depth: number, visited: Set<string>): ReactNode {
        if (visited.has(tag.id) || depth > 8) return null;
        const nextVisited = new Set(visited);
        nextVisited.add(tag.id);
        const children = childrenByParent.map.get(tag.id) ?? [];
        const dotClass = tag.color ? (COLOR_DOTS[tag.color] ?? 'bg-muted-foreground') : 'bg-muted-foreground/60';
        const mergeCandidates = tags.filter((candidate) => candidate.id !== tag.id);

        return (
            <div key={tag.id} className={depth > 0 ? 'ms-4 border-s border-border/70 ps-3' : ''}>
                <article className="rounded-xl border border-border/75 bg-card px-3.5 py-3 shadow-xs">
                    <div className="flex flex-wrap items-center justify-between gap-2">
                        <div className="flex min-w-0 flex-wrap items-center gap-2">
                            <span className={'size-2.5 shrink-0 rounded-full ' + dotClass} aria-hidden="true" />
                            <span className="min-w-0 text-sm font-medium wrap-anywhere">{tag.name}</span>
                            {tag.category && (
                                <Badge variant="outline" className="text-[11px]">
                                    {tag.category}
                                </Badge>
                            )}
                            <Badge variant="secondary" className="tabular-nums text-[11px]">
                                {tag.item_count} {t('items', 'آیتم')}
                            </Badge>
                        </div>

                        <div className="flex flex-wrap items-center gap-1">
                            <Link
                                href={'/search?tag=' + encodeURIComponent(tag.name)}
                                className={buttonVariants({ variant: 'ghost', size: 'sm' })}
                            >
                                <Search className="size-3.5" aria-hidden="true" />
                                {t('Filter in search', 'جست‌وجو با برچسب')}
                            </Link>
                            <Button
                                type="button"
                                variant="ghost"
                                size="sm"
                                disabled={busyAction}
                                aria-label={t('Edit tag', 'ویرایش برچسب') + ': ' + tag.name}
                                onClick={() => (editingId === tag.id ? setEditingId(null) : beginEdit(tag))}
                            >
                                <Pencil className="size-3.5" aria-hidden="true" />
                                {t('Edit', 'ویرایش')}
                            </Button>
                            {mergeCandidates.length > 0 && (
                                <Button
                                    type="button"
                                    variant="ghost"
                                    size="sm"
                                    disabled={busyAction}
                                    aria-label={t('Merge tag', 'ادغام برچسب') + ': ' + tag.name}
                                    onClick={() => {
                                        if (mergeSourceId === tag.id) {
                                            setMergeSourceId(null);
                                        } else {
                                            setMergeSourceId(tag.id);
                                            setMergeTargetId(mergeCandidates[0]?.id ?? '');
                                            setEditingId(null);
                                            setDeleteConfirmId(null);
                                        }
                                    }}
                                >
                                    <GitMerge className="size-3.5" aria-hidden="true" />
                                    {t('Merge', 'ادغام')}
                                </Button>
                            )}
                            {deleteConfirmId === tag.id ? (
                                <>
                                    <Button
                                        type="button"
                                        variant="destructive"
                                        size="sm"
                                        disabled={busyAction}
                                        onClick={() => void handleDelete(tag.id)}
                                    >
                                        {t('Confirm delete', 'تأیید حذف')}
                                    </Button>
                                    <Button
                                        type="button"
                                        variant="ghost"
                                        size="sm"
                                        disabled={busyAction}
                                        onClick={() => setDeleteConfirmId(null)}
                                    >
                                        {t('Cancel', 'انصراف')}
                                    </Button>
                                </>
                            ) : (
                                <Button
                                    type="button"
                                    variant="ghost"
                                    size="sm"
                                    disabled={busyAction}
                                    aria-label={t('Delete tag', 'حذف برچسب') + ': ' + tag.name}
                                    onClick={() => {
                                        setDeleteConfirmId(tag.id);
                                        setEditingId(null);
                                        setMergeSourceId(null);
                                    }}
                                >
                                    <Trash2 className="size-3.5" aria-hidden="true" />
                                    {t('Delete', 'حذف')}
                                </Button>
                            )}
                        </div>
                    </div>

                    <div className="mt-2 flex flex-wrap items-center gap-1.5">
                        {tag.aliases.map((alias) => (
                            <span
                                key={alias}
                                className="inline-flex items-center gap-1 rounded-md border border-border/70 bg-muted/40 px-1.5 py-0.5 text-[11px]"
                            >
                                <span>{alias}</span>
                                <button
                                    type="button"
                                    disabled={busyAction}
                                    className="rounded text-muted-foreground hover:text-foreground focus-visible:outline-2 focus-visible:outline-ring"
                                    aria-label={t('Remove alias', 'حذف نام مستعار') + ': ' + alias}
                                    onClick={() => void handleRemoveAlias(tag.id, alias)}
                                >
                                    <X className="size-3" aria-hidden="true" />
                                </button>
                            </span>
                        ))}

                        {aliasTargetId === tag.id ? (
                            <form
                                className="inline-flex items-center gap-1"
                                onSubmit={(e) => void handleAddAlias(e, tag.id)}
                            >
                                <Input
                                    className="h-7 w-32 text-xs"
                                    aria-label={t('Alias name', 'نام مستعار')}
                                    placeholder={t('Alias…', 'نام مستعار…')}
                                    maxLength={64}
                                    value={aliasDraft}
                                    disabled={busyAction}
                                    onChange={(e) => setAliasDraft(e.target.value)}
                                />
                                <Button
                                    type="submit"
                                    size="sm"
                                    className="h-7 px-2 text-xs"
                                    disabled={busyAction || !aliasDraft.trim()}
                                >
                                    {t('Add alias', 'افزودن')}
                                </Button>
                                <Button
                                    type="button"
                                    variant="ghost"
                                    size="sm"
                                    className="h-7 px-2 text-xs"
                                    onClick={() => {
                                        setAliasTargetId(null);
                                        setAliasDraft('');
                                    }}
                                >
                                    {t('Cancel', 'لغو')}
                                </Button>
                            </form>
                        ) : (
                            <Button
                                type="button"
                                variant="ghost"
                                size="sm"
                                className="h-6 px-2 text-[11px] text-muted-foreground hover:text-foreground"
                                disabled={busyAction}
                                onClick={() => {
                                    setAliasTargetId(tag.id);
                                    setAliasDraft('');
                                }}
                            >
                                <Plus className="size-3" aria-hidden="true" />
                                {t('Alias', 'نام مستعار')}
                            </Button>
                        )}
                    </div>

                    {editingId === tag.id && (
                        <form
                            className="mt-2.5 grid gap-2 border-t border-border/60 pt-2.5 sm:grid-cols-2 lg:grid-cols-5"
                            onSubmit={(e) => void handleUpdate(e, tag.id)}
                        >
                            <Input
                                className="h-8 text-xs"
                                aria-label={t('Edit tag name', 'ویرایش نام برچسب')}
                                value={editName}
                                maxLength={64}
                                required
                                disabled={busyAction}
                                onChange={(e) => setEditName(e.target.value)}
                            />
                            <Input
                                className="h-8 text-xs"
                                aria-label={t('Edit category', 'ویرایش دسته')}
                                placeholder={t('Category', 'دسته')}
                                maxLength={48}
                                value={editCategory}
                                disabled={busyAction}
                                onChange={(e) => setEditCategory(e.target.value)}
                            />
                            <select
                                className={selectClass}
                                aria-label={t('Edit color', 'ویرایش رنگ')}
                                value={editColor}
                                disabled={busyAction}
                                onChange={(e) => setEditColor(e.target.value)}
                            >
                                <option value="">{t('No color', 'بدون رنگ')}</option>
                                {TAG_COLORS.map((c) => (
                                    <option key={c} value={c}>
                                        {colorLabel(c, locale)}
                                    </option>
                                ))}
                            </select>
                            <select
                                className={selectClass}
                                aria-label={t('Edit parent tag', 'ویرایش برچسب والد')}
                                value={editParentId}
                                disabled={busyAction}
                                onChange={(e) => setEditParentId(e.target.value)}
                            >
                                <option value="">{t('No parent', 'بدون والد')}</option>
                                {tags
                                    .filter((candidate) => candidate.id !== tag.id)
                                    .map((candidate) => (
                                        <option key={candidate.id} value={candidate.id}>
                                            {candidate.name}
                                        </option>
                                    ))}
                            </select>
                            <div className="flex items-center gap-1.5">
                                <Button type="submit" size="sm" className="h-8 text-xs" disabled={busyAction}>
                                    {t('Save', 'ذخیره')}
                                </Button>
                                <Button
                                    type="button"
                                    variant="ghost"
                                    size="sm"
                                    className="h-8 text-xs"
                                    onClick={() => setEditingId(null)}
                                >
                                    {t('Cancel', 'لغو')}
                                </Button>
                            </div>
                        </form>
                    )}

                    {mergeSourceId === tag.id && (
                        <form
                            className="mt-2.5 flex flex-wrap items-center gap-2 border-t border-border/60 pt-2.5"
                            onSubmit={(e) => void handleMerge(e, tag.id)}
                        >
                            <span className="text-xs text-muted-foreground">{t('Merge into:', 'ادغام در:')}</span>
                            <select
                                className={selectClass + ' sm:w-48'}
                                aria-label={t('Merge target tag', 'برچسب مقصد ادغام')}
                                value={mergeTargetId}
                                disabled={busyAction}
                                onChange={(e) => setMergeTargetId(e.target.value)}
                            >
                                {mergeCandidates.map((candidate) => (
                                    <option key={candidate.id} value={candidate.id}>
                                        {candidate.name}
                                    </option>
                                ))}
                            </select>
                            <Button
                                type="submit"
                                size="sm"
                                className="h-8 text-xs"
                                disabled={busyAction || !mergeTargetId}
                            >
                                {t('Confirm merge', 'تأیید ادغام')}
                            </Button>
                            <Button
                                type="button"
                                variant="ghost"
                                size="sm"
                                className="h-8 text-xs"
                                onClick={() => setMergeSourceId(null)}
                            >
                                {t('Cancel', 'لغو')}
                            </Button>
                        </form>
                    )}
                </article>

                {children.length > 0 && (
                    <div className="mt-2 space-y-2">
                        {children.map((child) => renderNode(child, depth + 1, nextVisited))}
                    </div>
                )}
            </div>
        );
    }

    return (
        <main dir={locale === 'fa' ? 'rtl' : 'ltr'} lang={locale} className="min-h-full">
            <Head title={t('Tag explorer', 'کاوشگر برچسب‌ها')} />
            <div className="workspace-frame workspace-page">
                <header className="workspace-heading">
                    <div className="flex min-w-0 flex-wrap items-center gap-2">
                        <h1 className="page-title">{t('Tag explorer', 'کاوشگر برچسب‌ها')}</h1>
                        <Badge variant="secondary" className="tabular-nums">
                            {tags.length}
                        </Badge>
                    </div>
                    <div className="flex flex-wrap items-center gap-2">
                        <Button
                            type="button"
                            variant="outline"
                            size="sm"
                            disabled={busyAction || loading || tags.length < 2}
                            onClick={() => void handleCleanupDuplicates()}
                        >
                            <Sparkles className="size-3.5" aria-hidden="true" />
                            {t('Clean up duplicates', 'پاک‌سازی تکراری‌ها')}
                        </Button>
                        <Button
                            type="button"
                            size="sm"
                            aria-expanded={createOpen}
                            onClick={() => setCreateOpen((v) => !v)}
                        >
                            <Plus className="size-3.5" aria-hidden="true" />
                            {t('New tag', 'برچسب جدید')}
                        </Button>
                    </div>
                </header>

                {createOpen && (
                    <form
                        className="space-y-3 rounded-xl border border-border/75 bg-card p-3.5 shadow-xs"
                        onSubmit={(e) => void handleCreate(e)}
                    >
                        <div className="flex items-center gap-2">
                            <IconBadge icon={Tag} tone="violet" size="sm" />
                            <h2 className="text-sm font-semibold">{t('Create a new tag', 'ساخت برچسب جدید')}</h2>
                        </div>
                        <div className="grid gap-2.5 sm:grid-cols-2 lg:grid-cols-5">
                            <Input
                                className="h-8 text-xs"
                                aria-label={t('Tag name', 'نام برچسب')}
                                placeholder={t('Tag name…', 'نام برچسب…')}
                                maxLength={64}
                                required
                                value={newName}
                                disabled={busyAction}
                                onChange={(e) => setNewName(e.target.value)}
                            />
                            <Input
                                className="h-8 text-xs"
                                aria-label={t('Tag category', 'دسته برچسب')}
                                placeholder={t('Category (optional)', 'دسته (اختیاری)')}
                                maxLength={48}
                                value={newCategory}
                                disabled={busyAction}
                                onChange={(e) => setNewCategory(e.target.value)}
                            />
                            <select
                                className={selectClass}
                                aria-label={t('Tag color', 'رنگ برچسب')}
                                value={newColor}
                                disabled={busyAction}
                                onChange={(e) => setNewColor(e.target.value)}
                            >
                                <option value="">{t('No color', 'بدون رنگ')}</option>
                                {TAG_COLORS.map((c) => (
                                    <option key={c} value={c}>
                                        {colorLabel(c, locale)}
                                    </option>
                                ))}
                            </select>
                            <select
                                className={selectClass}
                                aria-label={t('Parent tag', 'برچسب والد')}
                                value={newParentId}
                                disabled={busyAction}
                                onChange={(e) => setNewParentId(e.target.value)}
                            >
                                <option value="">{t('No parent', 'بدون والد')}</option>
                                {tags.map((candidate) => (
                                    <option key={candidate.id} value={candidate.id}>
                                        {candidate.name}
                                    </option>
                                ))}
                            </select>
                            <Button
                                type="submit"
                                size="sm"
                                className="h-8 text-xs"
                                disabled={busyAction || !newName.trim()}
                            >
                                {t('Create tag', 'ساخت برچسب')}
                            </Button>
                        </div>
                    </form>
                )}

                <div className="flex flex-wrap items-center gap-2">
                    <div className="relative min-w-0 flex-1 sm:max-w-72">
                        <Tag
                            className="pointer-events-none absolute start-2.5 top-1/2 size-3.5 -translate-y-1/2 text-muted-foreground"
                            aria-hidden="true"
                        />
                        <Input
                            type="search"
                            className="h-8 ps-8 text-xs"
                            aria-label={t('Filter tags', 'فیلتر برچسب‌ها')}
                            placeholder={t('Filter tags, categories, aliases…', 'فیلتر برچسب، دسته، نام مستعار…')}
                            value={filterText}
                            onChange={(e) => setFilterText(e.target.value)}
                        />
                    </div>
                    {categories.length > 0 && (
                        <div
                            className="flex flex-wrap items-center gap-1"
                            role="group"
                            aria-label={t('Categories', 'دسته‌ها')}
                        >
                            <Button
                                type="button"
                                variant={categoryFilter === null ? 'secondary' : 'ghost'}
                                size="sm"
                                className="h-7 px-2 text-xs"
                                onClick={() => setCategoryFilter(null)}
                            >
                                {t('All', 'همه')}
                            </Button>
                            {categories.map((cat) => (
                                <Button
                                    key={cat}
                                    type="button"
                                    variant={categoryFilter === cat ? 'secondary' : 'ghost'}
                                    size="sm"
                                    className="h-7 px-2 text-xs"
                                    onClick={() => setCategoryFilter(categoryFilter === cat ? null : cat)}
                                >
                                    {cat}
                                </Button>
                            ))}
                        </div>
                    )}
                </div>

                {error && (
                    <div
                        role="alert"
                        className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-destructive/40 bg-destructive/5 px-3 py-2 text-sm text-danger-text"
                    >
                        <span>{error}</span>
                        <Button type="button" variant="outline" size="sm" onClick={() => setRevision((v) => v + 1)}>
                            <RotateCcw className="size-3.5" aria-hidden="true" />
                            {t('Retry', 'تلاش مجدد')}
                        </Button>
                    </div>
                )}

                {notice && (
                    <p role="status" className="text-sm text-muted-foreground">
                        {notice}
                    </p>
                )}

                {showLoading ? (
                    <div className="space-y-2">
                        {[0, 1, 2].map((i) => (
                            <div
                                key={i}
                                className="flex items-center gap-3 rounded-lg border border-border/75 bg-card p-3"
                            >
                                <Skeleton className="size-3 rounded-full" />
                                <Skeleton className="h-4 w-36" />
                                <Skeleton className="h-4 w-16" />
                            </div>
                        ))}
                    </div>
                ) : !loading && visibleTags.length === 0 ? (
                    <div className="rounded-xl border border-border/75 bg-card px-4 py-8 text-center text-sm text-muted-foreground shadow-xs">
                        <IconBadge icon={Tag} tone="violet" size="lg" className="mx-auto mb-2.5" />
                        <p>
                            {tags.length === 0
                                ? t(
                                      'No tags yet. Create your first tag to organize files and folders.',
                                      'هنوز برچسبی وجود ندارد. اولین برچسب خود را بسازید.',
                                  )
                                : t('No tags match your filter.', 'برچسبی مطابق فیلتر پیدا نشد.')}
                        </p>
                    </div>
                ) : (
                    <section aria-label={t('Tag hierarchy', 'ساختار سلسله‌مراتبی برچسب‌ها')} className="space-y-2">
                        {childrenByParent.roots.map((rootTag) => renderNode(rootTag, 0, new Set()))}
                    </section>
                )}
            </div>
        </main>
    );
}
