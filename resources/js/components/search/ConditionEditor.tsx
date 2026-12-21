import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { AppSelect } from '@/components/ui/select';
import { Layers, ListFilter, Plus, RotateCcw, X } from 'lucide-react';
import { useEffect, useState } from 'react';
import { type Locale } from '../../lib/catalog-ui';

export type Rule =
    | { op: 'all' | 'any'; rules: Rule[] }
    | { op: 'text'; field: string; value: string; mode: 'exact' | 'prefix' | 'contains' }
    | { op: 'range'; field: string; min?: number; max?: number }
    | { op: 'metadata'; key: string; value: string }
    | { op: 'tag'; value: string; negate?: boolean };

const blank = (): Rule => ({ op: 'text', field: 'name', value: '', mode: 'contains' });
const root = (): Rule => ({ op: 'all', rules: [blank()] });

function valid(rule: Rule, depth = 1, count = { n: 0 }): boolean {
    count.n++;
    if (depth > 4 || count.n > 32) return false;
    switch (rule.op) {
        case 'all':
        case 'any':
            return (
                rule.rules.length > 0 &&
                rule.rules.length <= 8 &&
                rule.rules.every((child) => valid(child, depth + 1, count))
            );
        case 'text':
            return rule.value.trim().length > 0;
        case 'metadata':
            return rule.key.trim().length > 0 && rule.value.trim().length > 0;
        case 'tag':
            return rule.value.trim().length > 0;
        case 'range':
            return (
                (rule.min != null || rule.max != null) &&
                (rule.min == null || rule.min >= 0) &&
                (rule.max == null || rule.max >= 0) &&
                (rule.min == null || rule.max == null || rule.min <= rule.max)
            );
    }
}

function countLeaves(rule: Rule): number {
    if (rule.op === 'all' || rule.op === 'any') {
        return rule.rules.reduce((sum, child) => sum + countLeaves(child), 0);
    }
    return 1;
}

function fieldKey(rule: Exclude<Rule, { rules: Rule[] }>): string {
    if (rule.op === 'metadata') return 'metadata:custom';
    if (rule.op === 'tag') return 'tag:tag';
    return `${rule.op}:${rule.field}`;
}

export default function ConditionEditor({
    value,
    onApply,
    locale,
}: {
    value?: Rule;
    onApply: (value: Rule | undefined) => void;
    locale: Locale;
}) {
    const [draft, setDraft] = useState<Rule>(() => value ?? root());
    useEffect(() => {
        setDraft(value ?? root());
    }, [value]);
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);

    function editor(rule: Rule, update: (next: Rule) => void, depth: number) {
        if (rule.op === 'all' || rule.op === 'any') {
            const connector = rule.op === 'all' ? t('AND', 'و') : t('OR', 'یا');
            const nested = depth > 1;
            return (
                <div className={nested ? 'min-w-0 space-y-2 border-s-2 border-primary/25 ps-3' : 'min-w-0 space-y-2.5'}>
                    <div className="flex flex-wrap items-center justify-between gap-2">
                        <div className="flex flex-wrap items-center gap-2">
                            <span className="text-xs font-medium text-muted-foreground">{t('Match', 'تطبیق')}</span>
                            <div
                                role="group"
                                aria-label={t('Group match logic', 'منطق تطبیق گروه')}
                                className="inline-flex items-center rounded-md border border-border/80 bg-muted/50 p-0.5"
                            >
                                {(
                                    [
                                        ['all', t('All (AND)', 'همه (AND)')],
                                        ['any', t('Any (OR)', 'یکی (OR)')],
                                    ] as const
                                ).map(([op, label]) => {
                                    const active = rule.op === op;
                                    return (
                                        <button
                                            key={op}
                                            type="button"
                                            aria-pressed={active}
                                            onClick={() => update({ ...rule, op })}
                                            className={
                                                'rounded px-2 py-0.5 text-xs font-medium transition-colors focus-visible:outline-2 focus-visible:outline-ring ' +
                                                (active
                                                    ? 'bg-background text-foreground shadow-2xs'
                                                    : 'text-muted-foreground hover:text-foreground')
                                            }
                                        >
                                            {label}
                                        </button>
                                    );
                                })}
                            </div>
                        </div>
                        <span className="text-[11px] tabular-nums text-muted-foreground">{rule.rules.length}/8</span>
                    </div>

                    <div className="space-y-1.5">
                        {rule.rules.map((child, i) => (
                            <div key={i} className="space-y-1.5">
                                {i > 0 && (
                                    <div className="flex items-center gap-2 px-1">
                                        <span className="inline-flex items-center rounded bg-muted px-1.5 py-0.5 text-[10px] font-semibold tracking-wide text-muted-foreground uppercase">
                                            {connector}
                                        </span>
                                        <span className="h-px flex-1 bg-border/60" aria-hidden="true" />
                                    </div>
                                )}
                                <div className="flex items-start gap-1.5">
                                    <div className="min-w-0 flex-1">
                                        {editor(
                                            child,
                                            (next) =>
                                                update({
                                                    ...rule,
                                                    rules: rule.rules.map((r, j) => (i === j ? next : r)),
                                                }),
                                            depth + 1,
                                        )}
                                    </div>
                                    <Button
                                        type="button"
                                        variant="ghost"
                                        size="icon"
                                        className="mt-0.5 size-8 shrink-0 text-muted-foreground hover:text-foreground"
                                        aria-label={t('Remove condition', 'حذف شرط')}
                                        title={t('Remove condition', 'حذف شرط')}
                                        onClick={() => update({ ...rule, rules: rule.rules.filter((_, j) => j !== i) })}
                                    >
                                        <X className="size-3.5" aria-hidden="true" />
                                    </Button>
                                </div>
                            </div>
                        ))}
                    </div>

                    <div className="flex flex-wrap items-center gap-1.5 pt-0.5">
                        <Button
                            type="button"
                            variant="outline"
                            size="sm"
                            className="h-7 gap-1 px-2.5 text-xs"
                            disabled={depth >= 4 || rule.rules.length >= 8}
                            onClick={() => update({ ...rule, rules: [...rule.rules, blank()] })}
                        >
                            <Plus className="size-3.5" aria-hidden="true" />
                            {t('Add condition', 'افزودن شرط')}
                        </Button>
                        {depth < 3 && (
                            <Button
                                type="button"
                                variant="ghost"
                                size="sm"
                                className="h-7 gap-1 px-2.5 text-xs text-muted-foreground hover:text-foreground"
                                disabled={rule.rules.length >= 8}
                                onClick={() => update({ ...rule, rules: [...rule.rules, root()] })}
                            >
                                <Layers className="size-3.5" aria-hidden="true" />
                                {t('Add group', 'افزودن گروه')}
                            </Button>
                        )}
                    </div>
                </div>
            );
        }

        const leaf = rule as Exclude<Rule, { rules: Rule[] }>;
        const chooseField = (nextKey: string) => {
            const [kind, fieldName] = nextKey.split(':');
            if (kind === 'metadata') {
                update({
                    op: 'metadata',
                    key: leaf.op === 'metadata' ? leaf.key : '',
                    value: leaf.op === 'metadata' ? leaf.value : '',
                });
            } else if (kind === 'tag') {
                update({
                    op: 'tag',
                    value: leaf.op === 'tag' ? leaf.value : '',
                    negate: leaf.op === 'tag' ? leaf.negate : false,
                });
            } else if (kind === 'range') {
                update({
                    op: 'range',
                    field: fieldName,
                    min: leaf.op === 'range' && leaf.field === fieldName ? leaf.min : undefined,
                    max: leaf.op === 'range' && leaf.field === fieldName ? leaf.max : undefined,
                });
            } else {
                update({
                    op: 'text',
                    field: fieldName,
                    mode: leaf.op === 'text' ? leaf.mode : 'contains',
                    value: leaf.op === 'text' ? leaf.value : '',
                });
            }
        };
        const number = (raw: string) =>
            raw === '' ? undefined : Number.isSafeInteger(Number(raw)) ? Number(raw) : undefined;

        return (
            <div className="flex flex-wrap items-center gap-1.5 rounded-lg border border-border/75 bg-card p-1.5">
                <div className="w-full sm:w-44">
                    <AppSelect
                        aria-label={t('Field', 'فیلد')}
                        size="sm"
                        className="h-8 text-xs"
                        value={fieldKey(leaf)}
                        onValueChange={chooseField}
                        options={[
                            { value: 'text:name', label: t('Name', 'نام') },
                            { value: 'text:extension', label: t('Extension', 'پسوند') },
                            { value: 'text:description', label: t('Description', 'توضیحات') },
                            { value: 'text:mime', label: 'MIME' },
                            { value: 'text:kind', label: t('Entry type', 'نوع آیتم') },
                            { value: 'text:provider', label: t('Provider', 'ارائه‌دهنده') },
                            { value: 'range:size', label: t('Size (bytes)', 'حجم (بایت)') },
                            { value: 'range:created', label: t('Created (Unix s)', 'ایجاد (یونیکس)') },
                            { value: 'range:updated', label: t('Updated (Unix s)', 'ویرایش (یونیکس)') },
                            { value: 'metadata:custom', label: t('Custom metadata', 'فراداده دلخواه') },
                            { value: 'tag:tag', label: t('Tag', 'برچسب') },
                        ]}
                    />
                </div>

                {leaf.op === 'text' && (
                    <>
                        <div className="w-full sm:w-28">
                            <AppSelect
                                aria-label={t('Match mode', 'نوع تطبیق')}
                                size="sm"
                                className="h-8 text-xs"
                                value={leaf.mode}
                                onValueChange={(nextValue) =>
                                    update({ ...leaf, mode: nextValue as 'exact' | 'prefix' | 'contains' })
                                }
                                options={[
                                    { value: 'contains', label: t('Contains', 'شامل') },
                                    { value: 'exact', label: t('Exact', 'دقیق') },
                                    { value: 'prefix', label: t('Prefix', 'پیشوند') },
                                ]}
                            />
                        </div>
                        <Input
                            className="h-8 min-w-0 flex-1 text-xs sm:min-w-36"
                            aria-label={t('Value', 'مقدار')}
                            placeholder={t('Value…', 'مقدار…')}
                            maxLength={256}
                            value={leaf.value}
                            onChange={(e) => update({ ...leaf, value: e.target.value })}
                        />
                    </>
                )}

                {leaf.op === 'metadata' && (
                    <>
                        <Input
                            className="h-8 min-w-0 flex-1 text-xs sm:max-w-36"
                            aria-label={t('Metadata key', 'کلید فراداده')}
                            placeholder={t('Key', 'کلید')}
                            maxLength={64}
                            value={leaf.key}
                            onChange={(e) => update({ ...leaf, key: e.target.value })}
                        />
                        <span aria-hidden="true" className="text-xs text-muted-foreground">
                            =
                        </span>
                        <Input
                            className="h-8 min-w-0 flex-1 text-xs sm:min-w-32"
                            aria-label={t('Metadata value', 'مقدار فراداده')}
                            placeholder={t('Value', 'مقدار')}
                            maxLength={256}
                            value={leaf.value}
                            onChange={(e) => update({ ...leaf, value: e.target.value })}
                        />
                    </>
                )}

                {leaf.op === 'tag' && (
                    <>
                        <div className="w-full sm:w-40">
                            <AppSelect
                                aria-label={t('Tag match', 'تطبیق برچسب')}
                                size="sm"
                                className="h-8 text-xs"
                                value={leaf.negate ? 'exclude' : 'include'}
                                onValueChange={(nextValue) => update({ ...leaf, negate: nextValue === 'exclude' })}
                                options={[
                                    { value: 'include', label: t('Has tag', 'دارای برچسب') },
                                    { value: 'exclude', label: t('Does not have tag', 'فاقد برچسب') },
                                ]}
                            />
                        </div>
                        <Input
                            className="h-8 min-w-0 flex-1 text-xs sm:min-w-36"
                            aria-label={t('Tag value', 'مقدار برچسب')}
                            placeholder={t('Tag name…', 'نام برچسب…')}
                            maxLength={64}
                            value={leaf.value}
                            onChange={(e) => update({ ...leaf, value: e.target.value })}
                        />
                    </>
                )}

                {leaf.op === 'range' && (
                    <div className="flex min-w-0 flex-1 flex-wrap items-center gap-1.5">
                        <Input
                            className="h-8 min-w-0 flex-1 text-xs sm:min-w-24"
                            aria-label={t('Minimum', 'حداقل')}
                            placeholder={t('Min', 'حداقل')}
                            type="number"
                            min={0}
                            step={1}
                            value={String(leaf.min ?? '')}
                            onChange={(e) => update({ ...leaf, min: number(e.target.value) })}
                        />
                        <span aria-hidden="true" className="text-xs text-muted-foreground">
                            –
                        </span>
                        <Input
                            className="h-8 min-w-0 flex-1 text-xs sm:min-w-24"
                            aria-label={t('Maximum', 'حداکثر')}
                            placeholder={t('Max', 'حداکثر')}
                            type="number"
                            min={0}
                            step={1}
                            value={String(leaf.max ?? '')}
                            onChange={(e) => update({ ...leaf, max: number(e.target.value) })}
                        />
                    </div>
                )}
            </div>
        );
    }

    const activeCount = value ? countLeaves(value) : 0;

    return (
        <details className="min-w-0 rounded-lg border border-border/75 bg-card/60 px-3 py-2">
            <summary className="flex cursor-pointer list-none items-center gap-2 text-sm font-medium">
                <ListFilter className="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
                <span>{t('Advanced AND/OR conditions', 'شرایط پیشرفته AND/OR')}</span>
                {activeCount > 0 && (
                    <Badge variant="secondary" className="ms-auto tabular-nums text-[11px]">
                        {activeCount}
                    </Badge>
                )}
            </summary>
            <div className="mt-3 space-y-3 border-t border-border/60 pt-3">
                {editor(draft, setDraft, 1)}
                <div className="flex flex-wrap items-center justify-between gap-2 border-t border-border/60 pt-2.5">
                    <div className="flex flex-wrap items-center gap-2">
                        <Button type="button" size="sm" disabled={!valid(draft)} onClick={() => onApply(draft)}>
                            {t('Apply conditions', 'اعمال شرایط')}
                        </Button>
                        <Button
                            type="button"
                            variant="ghost"
                            size="sm"
                            onClick={() => {
                                setDraft(root());
                                onApply(undefined);
                            }}
                        >
                            <RotateCcw className="size-3.5" aria-hidden="true" />
                            {t('Clear conditions', 'پاک کردن شرایط')}
                        </Button>
                    </div>
                    {value && (
                        <p className="inline-flex items-center gap-1.5 text-xs text-muted-foreground">
                            <span className="size-1.5 rounded-full bg-emerald-500" aria-hidden="true" />
                            {t(
                                'Conditions are active. Apply again after editing.',
                                'شرایط فعال است؛ پس از ویرایش دوباره اعمال کنید.',
                            )}
                        </p>
                    )}
                </div>
            </div>
        </details>
    );
}
