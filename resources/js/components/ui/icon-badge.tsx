import type { LucideIcon } from 'lucide-react';
import { cn } from '@/lib/utils';

export type IconTone =
    | 'primary'
    | 'sky'
    | 'indigo'
    | 'emerald'
    | 'teal'
    | 'amber'
    | 'rose'
    | 'violet'
    | 'orange'
    | 'slate';

const BADGE_TONES: Record<IconTone, string> = {
    primary: 'bg-primary/12 text-primary ring-primary/20 dark:bg-primary/18 dark:ring-primary/30',
    sky: 'bg-sky-500/12 text-sky-600 ring-sky-500/20 dark:bg-sky-400/15 dark:text-sky-300 dark:ring-sky-400/25',
    indigo: 'bg-indigo-500/12 text-indigo-600 ring-indigo-500/20 dark:bg-indigo-400/15 dark:text-indigo-300 dark:ring-indigo-400/25',
    emerald:
        'bg-emerald-500/12 text-emerald-600 ring-emerald-500/20 dark:bg-emerald-400/15 dark:text-emerald-300 dark:ring-emerald-400/25',
    teal: 'bg-teal-500/12 text-teal-600 ring-teal-500/20 dark:bg-teal-400/15 dark:text-teal-300 dark:ring-teal-400/25',
    amber: 'bg-amber-500/12 text-amber-600 ring-amber-500/20 dark:bg-amber-400/15 dark:text-amber-300 dark:ring-amber-400/25',
    rose: 'bg-rose-500/12 text-rose-600 ring-rose-500/20 dark:bg-rose-400/15 dark:text-rose-300 dark:ring-rose-400/25',
    violet: 'bg-violet-500/12 text-violet-600 ring-violet-500/20 dark:bg-violet-400/15 dark:text-violet-300 dark:ring-violet-400/25',
    orange: 'bg-orange-500/12 text-orange-600 ring-orange-500/20 dark:bg-orange-400/15 dark:text-orange-300 dark:ring-orange-400/25',
    slate: 'bg-slate-500/12 text-slate-600 ring-slate-500/20 dark:bg-slate-400/15 dark:text-slate-300 dark:ring-slate-400/25',
};

const ICON_TONES: Record<IconTone, string> = {
    primary: 'text-primary',
    sky: 'text-sky-600 dark:text-sky-300',
    indigo: 'text-indigo-600 dark:text-indigo-300',
    emerald: 'text-emerald-600 dark:text-emerald-300',
    teal: 'text-teal-600 dark:text-teal-300',
    amber: 'text-amber-600 dark:text-amber-300',
    rose: 'text-rose-600 dark:text-rose-300',
    violet: 'text-violet-600 dark:text-violet-300',
    orange: 'text-orange-600 dark:text-orange-300',
    slate: 'text-slate-600 dark:text-slate-300',
};

const SIZES = {
    xs: { box: 'size-6 rounded-md', icon: 'size-3.5' },
    sm: { box: 'size-7 rounded-lg', icon: 'size-3.5' },
    md: { box: 'size-9 rounded-xl', icon: 'size-4' },
    lg: { box: 'size-11 rounded-2xl', icon: 'size-5' },
} as const;

export function iconToneClass(tone: IconTone): string {
    return ICON_TONES[tone];
}

export function IconBadge({
    icon: Icon,
    tone = 'primary',
    size = 'md',
    className,
}: {
    icon: LucideIcon;
    tone?: IconTone;
    size?: keyof typeof SIZES;
    className?: string;
}) {
    const dims = SIZES[size];
    return (
        <span
            aria-hidden="true"
            className={cn(
                'inline-flex shrink-0 items-center justify-center ring-1 ring-inset transition-colors',
                dims.box,
                BADGE_TONES[tone],
                className,
            )}
        >
            <Icon className={dims.icon} />
        </span>
    );
}
