import { buttonVariants } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { useEffect, useState } from 'react';
import { type Locale } from '../../lib/catalog-ui';

export type Rule =
    | { op: 'all' | 'any'; rules: Rule[] }
    | { op: 'text'; field: string; value: string; mode: 'exact' | 'prefix' | 'contains' }
    | { op: 'range'; field: string; min?: number; max?: number }
    | { op: 'metadata'; key: string; value: string };

const blank = (): Rule => ({ op: 'text', field: 'name', value: '', mode: 'contains' });
const root = (): Rule => ({ op: 'all', rules: [blank()] });
const button = buttonVariants({ variant: 'outline', size: 'sm' });
const field =
    'h-9 max-w-full min-w-0 rounded-md border border-input bg-background px-2 py-1 text-sm focus-visible:outline-2 focus-visible:outline-ring';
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
        case 'range':
            return (
                (rule.min != null || rule.max != null) &&
                (rule.min == null || rule.min >= 0) &&
                (rule.max == null || rule.max >= 0) &&
                (rule.min == null || rule.max == null || rule.min <= rule.max)
            );
    }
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
            return (
                <div className="min-w-0 space-y-2 rounded-md border bg-muted/20 p-2">
                    <label className="flex flex-wrap items-center gap-2 text-sm">
                        {t('Group matches', 'تطبیق گروه')}
                        <select
                            className={field}
                            value={rule.op}
                            onChange={(e) => update({ ...rule, op: e.target.value === 'all' ? 'all' : 'any' })}
                        >
                            <option value="all">{t('All (AND)', 'همه (AND)')}</option>
                            <option value="any">{t('Any (OR)', 'یکی (OR)')}</option>
                        </select>
                    </label>
                    {rule.rules.map((child, i) => (
                        <div key={i} className="flex items-start gap-2">
                            <div className="min-w-0 flex-1">
                                {editor(
                                    child,
                                    (next) =>
                                        update({ ...rule, rules: rule.rules.map((r, j) => (i === j ? next : r)) }),
                                    depth + 1,
                                )}
                            </div>
                            <button
                                className={button}
                                aria-label={t('Remove condition', 'حذف شرط')}
                                onClick={() => update({ ...rule, rules: rule.rules.filter((_, j) => j !== i) })}
                            >
                                ×
                            </button>
                        </div>
                    ))}
                    <div className="flex flex-wrap gap-2">
                        <button
                            className={button}
                            disabled={depth >= 4 || rule.rules.length >= 8}
                            onClick={() => update({ ...rule, rules: [...rule.rules, blank()] })}
                        >
                            {t('Add condition', 'افزودن شرط')}
                        </button>
                        <button
                            className={button}
                            disabled={depth >= 3 || rule.rules.length >= 8}
                            onClick={() => update({ ...rule, rules: [...rule.rules, root()] })}
                        >
                            {t('Add nested group', 'افزودن گروه تو‌در‌تو')}
                        </button>
                    </div>
                </div>
            );
        }
        const leaf = rule as Exclude<Rule, { rules: Rule[] }>;
        const choose = (op: string) =>
            update(
                op === 'metadata'
                    ? { op: 'metadata', key: '', value: '' }
                    : op === 'range'
                      ? { op: 'range', field: 'size' }
                      : blank(),
            );
        const number = (raw: string) =>
            raw === '' ? undefined : Number.isSafeInteger(Number(raw)) ? Number(raw) : undefined;
        return (
            <div className="flex flex-wrap gap-2">
                <select
                    className={field}
                    aria-label={t('Condition type', 'نوع شرط')}
                    value={leaf.op}
                    onChange={(e) => choose(e.target.value)}
                >
                    <option value="text">{t('Text', 'متن')}</option>
                    <option value="range">{t('Range', 'بازه')}</option>
                    <option value="metadata">{t('Metadata', 'فراداده')}</option>
                </select>
                {leaf.op === 'text' && (
                    <>
                        <select
                            className={field}
                            aria-label={t('Field', 'فیلد')}
                            value={leaf.field}
                            onChange={(e) => update({ ...leaf, field: e.target.value })}
                        >
                            {[
                                ['name', t('Name', 'نام')],
                                ['description', t('Description', 'توضیحات')],
                                ['mime', 'MIME'],
                                ['extension', t('Extension', 'پسوند')],
                                ['kind', t('Entry type', 'نوع آیتم')],
                                ['provider', t('Provider', 'ارائه‌دهنده')],
                            ].map(([v, label]) => (
                                <option key={v} value={v}>
                                    {label}
                                </option>
                            ))}
                        </select>
                        <select
                            className={field}
                            aria-label={t('Match mode', 'نوع تطبیق')}
                            value={leaf.mode}
                            onChange={(e) =>
                                update({ ...leaf, mode: e.target.value as 'exact' | 'prefix' | 'contains' })
                            }
                        >
                            <option value="contains">{t('Contains', 'شامل')}</option>
                            <option value="exact">{t('Exact', 'دقیق')}</option>
                            <option value="prefix">{t('Prefix', 'پیشوند')}</option>
                        </select>
                        <Input
                            className="max-w-full min-w-0 sm:w-auto"
                            aria-label={t('Value', 'مقدار')}
                            maxLength={256}
                            value={leaf.value}
                            onChange={(e) => update({ ...leaf, value: e.target.value })}
                        />
                    </>
                )}
                {leaf.op === 'metadata' && (
                    <>
                        <Input
                            className="max-w-full min-w-0 sm:w-auto"
                            aria-label={t('Metadata key', 'کلید فراداده')}
                            placeholder={t('Key', 'کلید')}
                            maxLength={64}
                            value={leaf.key}
                            onChange={(e) => update({ ...leaf, key: e.target.value })}
                        />
                        <Input
                            className="max-w-full min-w-0 sm:w-auto"
                            aria-label={t('Metadata value', 'مقدار فراداده')}
                            placeholder={t('Value', 'مقدار')}
                            maxLength={256}
                            value={leaf.value}
                            onChange={(e) => update({ ...leaf, value: e.target.value })}
                        />
                    </>
                )}
                {leaf.op === 'range' && (
                    <>
                        <select
                            className={field}
                            aria-label={t('Range field', 'فیلد بازه')}
                            value={leaf.field}
                            onChange={(e) => update({ ...leaf, field: e.target.value, min: undefined, max: undefined })}
                        >
                            <option value="size">{t('Bytes', 'بایت')}</option>
                            <option value="created">{t('Created (Unix seconds)', 'ایجاد (ثانیه یونیکس)')}</option>
                            <option value="updated">{t('Updated (Unix seconds)', 'ویرایش (ثانیه یونیکس)')}</option>
                        </select>
                        <Input
                            className="max-w-full min-w-0 sm:w-auto"
                            aria-label={t('Minimum', 'حداقل')}
                            placeholder={t('Min', 'حداقل')}
                            type="number"
                            min={0}
                            step={1}
                            value={String(leaf.min ?? '')}
                            onChange={(e) => update({ ...leaf, min: number(e.target.value) })}
                        />
                        <Input
                            className="max-w-full min-w-0 sm:w-auto"
                            aria-label={t('Maximum', 'حداکثر')}
                            placeholder={t('Max', 'حداکثر')}
                            type="number"
                            min={0}
                            step={1}
                            value={String(leaf.max ?? '')}
                            onChange={(e) => update({ ...leaf, max: number(e.target.value) })}
                        />
                    </>
                )}
            </div>
        );
    }
    return (
        <details className="min-w-0 space-y-3 rounded-md border p-3">
            <summary className="cursor-pointer text-sm font-medium">
                {t('Advanced AND/OR conditions', 'شرایط پیشرفته AND/OR')}
            </summary>
            <div className="pt-3">{editor(draft, setDraft, 1)}</div>
            <div className="flex flex-wrap gap-2">
                <button className={button} disabled={!valid(draft)} onClick={() => onApply(draft)}>
                    {t('Apply conditions', 'اعمال شرایط')}
                </button>
                <button
                    className={button}
                    onClick={() => {
                        setDraft(root());
                        onApply(undefined);
                    }}
                >
                    {t('Clear conditions', 'پاک کردن شرایط')}
                </button>
            </div>
            {value && (
                <p className="text-xs text-muted-foreground">
                    {t(
                        'Conditions are active. Apply again after editing.',
                        'شرایط فعال است؛ پس از ویرایش دوباره اعمال کنید.',
                    )}
                </p>
            )}
        </details>
    );
}
