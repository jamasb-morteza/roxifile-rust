import { Ban, Check } from 'lucide-react';
import { cn } from '@/lib/utils';

export type TagColorOption = {
    value: string;
    label: [string, string];
    swatchClass: string;
};

export const TAG_COLOR_SWATCHES: readonly TagColorOption[] = [
    { value: 'slate', label: ['Slate', 'خاکستری'], swatchClass: 'bg-slate-500' },
    { value: 'red', label: ['Red', 'قرمز'], swatchClass: 'bg-red-500' },
    { value: 'orange', label: ['Orange', 'نارنجی'], swatchClass: 'bg-orange-500' },
    { value: 'amber', label: ['Amber', 'کهربایی'], swatchClass: 'bg-amber-500' },
    { value: 'emerald', label: ['Emerald', 'زمردی'], swatchClass: 'bg-emerald-500' },
    { value: 'teal', label: ['Teal', 'فیروزه‌ای'], swatchClass: 'bg-teal-500' },
    { value: 'sky', label: ['Sky', 'آبی آسمانی'], swatchClass: 'bg-sky-500' },
    { value: 'blue', label: ['Blue', 'آبی'], swatchClass: 'bg-blue-500' },
    { value: 'violet', label: ['Violet', 'بنفش'], swatchClass: 'bg-violet-500' },
    { value: 'rose', label: ['Rose', 'گلبهی'], swatchClass: 'bg-rose-500' },
];

export function ColorSwatchPicker({
    value,
    onChange,
    locale,
    label,
    disabled,
    compact = false,
}: {
    value: string;
    onChange: (next: string) => void;
    locale: 'en' | 'fa';
    label: string;
    disabled?: boolean;
    compact?: boolean;
}) {
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const size = compact ? 'size-6' : 'size-7';

    return (
        <div role="radiogroup" aria-label={label} className="flex flex-wrap items-center gap-1.5">
            <button
                type="button"
                role="radio"
                aria-checked={value === ''}
                aria-label={t('No color', 'بدون رنگ')}
                title={t('No color', 'بدون رنگ')}
                disabled={disabled}
                onClick={() => onChange('')}
                className={cn(
                    size,
                    'inline-flex items-center justify-center rounded-full border border-border bg-background text-muted-foreground transition-transform hover:scale-105 focus-visible:outline-2 focus-visible:outline-ring disabled:opacity-50',
                    value === '' && 'border-primary ring-2 ring-primary/35 text-primary',
                )}
            >
                <Ban className="size-3.5" aria-hidden="true" />
            </button>
            {TAG_COLOR_SWATCHES.map((item) => {
                const selected = value === item.value;
                return (
                    <button
                        key={item.value}
                        type="button"
                        role="radio"
                        aria-checked={selected}
                        aria-label={t(...item.label)}
                        title={t(...item.label)}
                        disabled={disabled}
                        onClick={() => onChange(item.value)}
                        className={cn(
                            size,
                            item.swatchClass,
                            'inline-flex items-center justify-center rounded-full text-white shadow-2xs transition-transform hover:scale-105 focus-visible:outline-2 focus-visible:outline-ring disabled:opacity-50',
                            selected && 'ring-2 ring-foreground ring-offset-2 ring-offset-background scale-105',
                        )}
                    >
                        {selected && <Check className="size-3.5 stroke-[2.5]" aria-hidden="true" />}
                    </button>
                );
            })}
        </div>
    );
}
