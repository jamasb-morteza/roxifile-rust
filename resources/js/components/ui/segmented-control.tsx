import * as SegmentedPrimitive from '@ui-sdk/react/segmented-control';
import type * as React from 'react';
import { cn } from '@/lib/utils';

function SegmentedControl<T extends string = string>({
    className,
    children,
    ...props
}: Omit<React.ComponentProps<typeof SegmentedPrimitive.SegmentedControl<T>>, 'className' | 'children'> & {
    className?: string;
    children?: React.ReactNode;
}) {
    return (
        <SegmentedPrimitive.SegmentedControl
            data-slot="segmented-control"
            className={cn(
                'inline-flex max-w-full flex-wrap items-center gap-0.5 rounded-lg border border-border/80 bg-muted/55 p-0.5 text-muted-foreground shadow-2xs',
                className,
            )}
            {...props}
        >
            {children}
        </SegmentedPrimitive.SegmentedControl>
    );
}

function SegmentedControlItem({
    className,
    children,
    ...props
}: Omit<React.ComponentProps<typeof SegmentedPrimitive.SegmentedControlItem>, 'className' | 'children'> & {
    className?: string;
    children?: React.ReactNode;
}) {
    return (
        <SegmentedPrimitive.SegmentedControlItem
            data-slot="segmented-control-item"
            className={cn(
                'inline-flex cursor-pointer items-center justify-center gap-1.5 rounded-md px-2.5 py-1 text-xs font-medium whitespace-nowrap transition-all outline-none',
                'hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring',
                'data-checked:bg-background data-checked:text-foreground data-checked:shadow-xs',
                'aria-checked:bg-background aria-checked:text-foreground aria-checked:shadow-xs',
                'disabled:pointer-events-none disabled:opacity-50',
                className,
            )}
            {...props}
        >
            {children}
        </SegmentedPrimitive.SegmentedControlItem>
    );
}

export { SegmentedControl, SegmentedControlItem };
