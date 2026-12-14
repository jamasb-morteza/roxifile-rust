import * as SwitchPrimitive from '@ui-sdk/react/switch';
import type * as React from 'react';
import { cn } from '@/lib/utils';

function Switch({
    className,
    ...props
}: Omit<React.ComponentProps<typeof SwitchPrimitive.Switch>, 'className' | 'children'> & {
    className?: string;
}) {
    return (
        <SwitchPrimitive.Switch
            data-slot="switch"
            className={cn(
                'peer inline-flex h-5 w-9 shrink-0 cursor-pointer items-center rounded-full border border-transparent bg-input/70 p-0.5 shadow-xs transition-colors outline-none',
                'data-checked:bg-primary focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/50',
                'disabled:cursor-not-allowed disabled:opacity-50',
                className,
            )}
            {...props}
        >
            <SwitchPrimitive.SwitchThumb
                data-slot="switch-thumb"
                className={cn(
                    'pointer-events-none block size-4 rounded-full bg-background shadow-sm ring-0 transition-transform duration-150',
                    'ltr:data-checked:translate-x-4 rtl:data-checked:-translate-x-4',
                )}
            />
        </SwitchPrimitive.Switch>
    );
}

export { Switch };
