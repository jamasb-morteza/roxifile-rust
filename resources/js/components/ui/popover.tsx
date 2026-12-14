import * as PopoverPrimitive from '@ui-sdk/react/popover';
import type * as React from 'react';
import { cn } from '@/lib/utils';

const Popover = PopoverPrimitive.Popover;
const PopoverTrigger = PopoverPrimitive.PopoverTrigger;
const PopoverClose = PopoverPrimitive.PopoverClose;

function PopoverContent({
    className,
    side = 'bottom',
    sideOffset = 6,
    align = 'start',
    children,
    ...props
}: Omit<React.ComponentProps<typeof PopoverPrimitive.PopoverContent>, 'className' | 'children'> & {
    className?: string;
    children?: React.ReactNode;
}) {
    return (
        <PopoverPrimitive.PopoverContent
            side={side}
            sideOffset={sideOffset}
            align={align}
            data-slot="popover-content"
            className={cn(
                'z-50 w-72 origin-(--transform-origin) rounded-xl border border-border/80 bg-popover p-3.5 text-popover-foreground shadow-lg outline-hidden',
                'data-open:animate-in data-closed:animate-out data-closed:fade-out-0 data-open:fade-in-0 data-closed:zoom-out-95 data-open:zoom-in-95',
                className,
            )}
            {...props}
        >
            {children}
        </PopoverPrimitive.PopoverContent>
    );
}

export { Popover, PopoverTrigger, PopoverContent, PopoverClose };
