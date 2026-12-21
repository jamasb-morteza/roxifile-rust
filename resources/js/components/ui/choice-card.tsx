import { Check, type LucideIcon } from 'lucide-react';
import type { ReactNode } from 'react';
import { IconBadge, type IconTone } from '@/components/ui/icon-badge';
import { cn } from '@/lib/utils';

export function ChoiceCardGroup({
    label,
    columns = 2,
    className,
    children,
}: {
    label: string;
    columns?: 1 | 2 | 3;
    className?: string;
    children: ReactNode;
}) {
    const gridCols =
        columns === 3 ? 'grid-cols-1 sm:grid-cols-3' : columns === 2 ? 'grid-cols-1 sm:grid-cols-2' : 'grid-cols-1';
    return (
        <div role="radiogroup" aria-label={label} className={cn('grid gap-2.5', gridCols, className)}>
            {children}
        </div>
    );
}

export function ChoiceCard({
    selected,
    onSelect,
    title,
    description,
    icon,
    tone = 'primary',
    badge,
    disabled,
    preview,
    className,
    testId,
    ...dataProps
}: {
    selected: boolean;
    onSelect: () => void;
    title: string;
    description?: string;
    icon?: LucideIcon;
    tone?: IconTone;
    badge?: string;
    disabled?: boolean;
    preview?: ReactNode;
    className?: string;
    testId?: string;
    [key: `data-${string}`]: string | number | boolean | undefined;
}) {
    return (
        <button
            type="button"
            role="radio"
            aria-checked={selected}
            disabled={disabled}
            data-testid={testId}
            data-selected={selected ? 'true' : undefined}
            onClick={onSelect}
            {...dataProps}
            className={cn(
                'interactive-card group relative flex min-w-0 items-start gap-3 rounded-xl border p-3.5 text-start transition-all outline-none',
                'focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/50',
                'disabled:pointer-events-none disabled:opacity-50',
                selected
                    ? 'border-primary bg-primary/[0.06] ring-2 ring-primary/25 shadow-xs dark:bg-primary/[0.12]'
                    : 'border-border/80 bg-card hover:border-primary/45 hover:bg-accent/35',
                className,
            )}
        >
            {preview ? (
                <div className="shrink-0">{preview}</div>
            ) : icon ? (
                <IconBadge icon={icon} tone={tone} size="md" className="mt-0.5" />
            ) : null}
            <div className="min-w-0 flex-1 space-y-1">
                <div className="flex flex-wrap items-center gap-1.5 pe-6">
                    <span className="text-sm font-semibold text-foreground">{title}</span>
                    {badge && (
                        <span className="inline-flex items-center rounded-full bg-primary/12 px-2 py-0.5 text-[11px] font-medium text-primary dark:bg-primary/20">
                            {badge}
                        </span>
                    )}
                </div>
                {description && <p className="text-xs leading-relaxed text-muted-foreground">{description}</p>}
            </div>
            <span
                aria-hidden="true"
                className={cn(
                    'absolute top-3.5 end-3.5 flex size-5 items-center justify-center rounded-full border transition-all',
                    selected
                        ? 'border-primary bg-primary text-primary-foreground shadow-2xs'
                        : 'border-border bg-background/80 text-transparent group-hover:border-primary/45',
                )}
            >
                <Check className="size-3 stroke-[2.5]" />
            </span>
        </button>
    );
}
