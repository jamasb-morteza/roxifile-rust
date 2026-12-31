import * as ButtonPrimitive from '@ui-sdk/react/button';
import { cva, type VariantProps } from 'class-variance-authority';
import * as React from 'react';

import { Spinner } from '@/components/ui/spinner';
import { cn } from '@/lib/utils';

export type ButtonFx =
    | 'pop'
    | 'play'
    | 'heart'
    | 'star'
    | 'next'
    | 'prev'
    | 'shuffle'
    | 'repeat'
    | 'upload'
    | 'download'
    | 'refresh'
    | 'trash';

const buttonVariants = cva(
    "inline-flex items-center justify-center gap-2 whitespace-nowrap rounded-md text-sm font-medium transition-[color,box-shadow] disabled:pointer-events-none disabled:opacity-50 [&_svg]:pointer-events-none [&_svg:not([class*='size-'])]:size-4 [&_svg]:shrink-0 outline-none focus-visible:border-ring focus-visible:ring-ring/50 focus-visible:ring-[3px] aria-invalid:ring-destructive/20 dark:aria-invalid:ring-destructive/40 aria-invalid:border-destructive",
    {
        variants: {
            variant: {
                default: 'bg-primary text-primary-foreground shadow-xs hover:bg-primary/90',
                destructive:
                    'bg-destructive text-white shadow-xs hover:bg-destructive/90 focus-visible:ring-destructive/20 dark:focus-visible:ring-destructive/40',
                outline: 'border border-input bg-background shadow-xs hover:bg-accent hover:text-accent-foreground',
                secondary: 'bg-secondary text-secondary-foreground shadow-xs hover:bg-secondary/80',
                ghost: 'hover:bg-accent hover:text-accent-foreground',
                link: 'text-primary underline-offset-4 hover:underline',
            },
            size: {
                default: 'h-9 px-4 py-2 has-[>svg]:px-3',
                sm: 'h-8 rounded-md px-3 has-[>svg]:px-2.5',
                lg: 'h-10 rounded-md px-6 has-[>svg]:px-4',
                icon: 'size-9',
            },
        },
        defaultVariants: {
            variant: 'default',
            size: 'default',
        },
    },
);

function Button({
    className,
    variant,
    size,
    loading = false,
    disabled,
    fx,
    onClick,
    children,
    ...props
}: Omit<React.ComponentProps<typeof ButtonPrimitive.Button>, 'className'> &
    VariantProps<typeof buttonVariants> & {
        className?: string;
        loading?: boolean;
        fx?: ButtonFx;
    }) {
    const content =
        typeof children === 'function' ? (
            (state: Parameters<typeof children>[0]) => (
                <>
                    {loading && <Spinner className="size-3.5 shrink-0" aria-hidden="true" />}
                    {children(state)}
                </>
            )
        ) : (
            <>
                {loading && <Spinner className="size-3.5 shrink-0" aria-hidden="true" />}
                {children}
            </>
        );
    return (
        <ButtonPrimitive.Button
            className={cn(buttonVariants({ variant, size, className }))}
            disabled={Boolean(disabled || loading)}
            aria-busy={loading || undefined}
            data-loading={loading ? 'true' : undefined}
            data-fx={fx}
            onClick={(event, details) => {
                if (fx && !disabled && !loading) {
                    const el = event.currentTarget;
                    el.dataset.fxTick = el.dataset.fxTick === 'a' ? 'b' : 'a';
                }
                onClick?.(event, details);
            }}
            {...props}
        >
            {content}
        </ButtonPrimitive.Button>
    );
}

export { Button, buttonVariants };
