import * as TabsPrimitive from '@ui-sdk/react/tabs';
import type * as React from 'react';
import { cn } from '@/lib/utils';

function Tabs<A extends string = string>({
    className,
    ...props
}: Omit<React.ComponentProps<typeof TabsPrimitive.Tabs<A>>, 'className'> & {
    className?: string;
}) {
    return <TabsPrimitive.Tabs data-slot="tabs" className={cn('flex flex-col gap-3', className)} {...props} />;
}

function TabsList({
    className,
    ...props
}: Omit<React.ComponentProps<typeof TabsPrimitive.TabsList>, 'className'> & {
    className?: string;
}) {
    return (
        <TabsPrimitive.TabsList
            data-slot="tabs-list"
            className={cn(
                'inline-flex flex-wrap items-center gap-1 rounded-xl border border-border/75 bg-muted/65 p-1 text-muted-foreground',
                className,
            )}
            {...props}
        />
    );
}

function TabsTrigger({
    className,
    ...props
}: Omit<React.ComponentProps<typeof TabsPrimitive.TabsTab>, 'className'> & {
    className?: string;
}) {
    return (
        <TabsPrimitive.TabsTab
            data-slot="tabs-trigger"
            className={cn(
                'inline-flex items-center justify-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium whitespace-nowrap transition-all outline-none',
                'hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring',
                'data-selected:bg-background data-selected:text-foreground data-selected:shadow-xs',
                'aria-selected:bg-background aria-selected:text-foreground aria-selected:shadow-xs',
                'disabled:pointer-events-none disabled:opacity-50',
                className,
            )}
            {...props}
        />
    );
}

function TabsContent({
    className,
    ...props
}: Omit<React.ComponentProps<typeof TabsPrimitive.TabsPanel>, 'className'> & {
    className?: string;
}) {
    return (
        <TabsPrimitive.TabsPanel
            data-slot="tabs-content"
            className={cn('min-w-0 outline-none focus-visible:ring-2 focus-visible:ring-ring', className)}
            {...props}
        />
    );
}

export { Tabs, TabsList, TabsTrigger, TabsContent, TabsTrigger as TabsTab, TabsContent as TabsPanel };
