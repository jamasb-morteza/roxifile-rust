import type { ComponentProps } from 'react';
import type { LucideIcon } from 'lucide-react';
import { Button, type ButtonFx } from './button';
import { Tooltip, TooltipContent, TooltipTrigger } from './tooltip';
import { cn } from '@/lib/utils';

type Props = Omit<ComponentProps<typeof Button>, 'children' | 'aria-label' | 'render'> & {
    label: string;
    icon: LucideIcon;
    fx?: ButtonFx;
};

export function IconButton({ label, icon: Icon, className, variant = 'ghost', fx, ...props }: Props) {
    return (
        <Tooltip delay={400}>
            <TooltipTrigger
                render={
                    <Button
                        type="button"
                        variant={variant}
                        size="icon"
                        fx={fx}
                        className={cn('relative size-8 shrink-0', className)}
                        aria-label={label}
                        {...props}
                    />
                }
            >
                <Icon className="size-4" aria-hidden="true" />
                <span className="sr-only">{label}</span>
            </TooltipTrigger>
            <TooltipContent>{label}</TooltipContent>
        </Tooltip>
    );
}
