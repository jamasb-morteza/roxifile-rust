import * as ProgressPrimitive from '@ui-sdk/react/progress';
import type * as React from 'react';
import { cn } from '@/lib/utils';

function Progress({
    className,
    indicatorClassName,
    value,
    max = 100,
    ...props
}: Omit<React.ComponentProps<typeof ProgressPrimitive.Progress>, 'className' | 'children'> & {
    className?: string;
    indicatorClassName?: string;
}) {
    const safeMax = max > 0 ? max : 100;
    const pct = value == null ? 0 : Math.min(100, Math.max(0, (Number(value) / safeMax) * 100));

    return (
        <ProgressPrimitive.Progress
            value={value}
            max={max}
            data-slot="progress"
            className={cn('relative w-full overflow-hidden rounded-full bg-muted', className)}
            {...props}
        >
            <ProgressPrimitive.ProgressTrack className="h-2 w-full overflow-hidden rounded-full bg-muted">
                <ProgressPrimitive.ProgressIndicator
                    className={cn(
                        'h-full rounded-full bg-primary transition-[width] duration-300 ease-out',
                        indicatorClassName,
                    )}
                    style={{ width: `${pct}%` }}
                />
            </ProgressPrimitive.ProgressTrack>
        </ProgressPrimitive.Progress>
    );
}

export { Progress };
