import { Loader2Icon } from 'lucide-react';

import { cn } from '@/lib/utils';

function Spinner({ className, ...props }: React.ComponentProps<'svg'>) {
    const decorative = props['aria-hidden'] === true || props['aria-hidden'] === 'true';
    return (
        <Loader2Icon
            role={decorative ? undefined : 'status'}
            aria-label={decorative ? undefined : 'Loading'}
            className={cn('size-4 animate-spin motion-reduce:animate-none', className)}
            {...props}
        />
    );
}

export { Spinner };
