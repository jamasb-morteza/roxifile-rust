import { Toast, ToastAction, ToastClose, ToastDescription, ToastRegion, ToastTitle } from '@ui-sdk/react/toast';
import { CircleAlertIcon, CircleCheckIcon, InfoIcon, LoaderCircleIcon, TriangleAlertIcon, XIcon } from 'lucide-react';
import type * as React from 'react';
import { useFlashToast } from '@/hooks/use-flash-toast';
import { useLocale } from '@/lib/ui-preferences';
import { cn } from '@/lib/utils';

const icons = {
    success: CircleCheckIcon,
    info: InfoIcon,
    warning: TriangleAlertIcon,
    error: CircleAlertIcon,
    loading: LoaderCircleIcon,
} as const;

const toneBorderClass: Record<string, string> = {
    success: 'border-s-4 border-s-emerald-500 border-emerald-500/25',
    info: 'border-s-4 border-s-sky-500 border-sky-500/25',
    warning: 'border-s-4 border-s-amber-500 border-amber-500/30',
    error: 'border-s-4 border-s-destructive border-destructive/30',
    loading: 'border-s-4 border-s-primary border-primary/25',
    default: 'border-s-4 border-s-primary',
};

const toneIconClass: Record<string, string> = {
    success: 'text-emerald-600 dark:text-emerald-400',
    info: 'text-sky-600 dark:text-sky-400',
    warning: 'text-amber-600 dark:text-amber-400',
    error: 'text-destructive',
    loading: 'animate-spin text-primary',
    default: 'text-primary',
};

const toneBarClass: Record<string, string> = {
    success: 'bg-emerald-500',
    info: 'bg-sky-500',
    warning: 'bg-amber-500',
    error: 'bg-destructive',
    default: 'bg-primary',
};

function Toaster({
    className,
    side = 'bottom',
    align = 'end',
    maxVisible = 4,
    ...props
}: Omit<React.ComponentProps<typeof ToastRegion>, 'className' | 'children'> & {
    className?: string;
}) {
    useFlashToast();
    const locale = useLocale();
    const dismissLabel = locale === 'fa' ? 'بستن اعلان' : 'Dismiss notification';
    const isTop = side === 'top';

    return (
        <ToastRegion
            side={side}
            align={align}
            maxVisible={maxVisible}
            aria-label={locale === 'fa' ? 'اعلان‌ها' : 'Notifications'}
            className={cn(
                'toaster group h-(--toast-front-height) w-[min(23rem,calc(100vw-2rem))] data-expanded:h-[calc(var(--toast-stack-height)+(var(--toast-count)-1)*14px)] max-sm:inset-x-4 max-sm:w-auto',
                isTop ? 'top-14 max-sm:top-13' : 'bottom-6 max-sm:bottom-16',
                align === 'start' ? 'start-5' : 'end-5',
                className,
            )}
            {...props}
        >
            {(item) => {
                const Icon = item.type === 'default' ? null : icons[item.type];
                const hasTimer = Number.isFinite(item.duration) && item.duration > 0 && item.type !== 'loading';

                return (
                    <Toast
                        dir={locale === 'fa' ? 'rtl' : 'ltr'}
                        lang={locale}
                        className={cn(
                            'absolute inset-x-0 z-[calc(100-var(--toast-index))] flex min-h-(--toast-height) items-start gap-2.5 overflow-hidden rounded-xl border bg-popover/98 px-3.5 py-3 text-[13px] text-popover-foreground shadow-[0_12px_32px_-12px_rgba(15,23,42,0.28)] backdrop-blur-md transition-[translate,scale,opacity,height] duration-300 [scale:calc(1-var(--toast-index)*0.04)] [translate:var(--toast-swipe-x,0px)_calc(var(--y)+var(--toast-swipe-y,0px))] not-data-front:not-data-expanded:h-(--toast-front-height) data-expanded:[scale:1] data-ending-style:opacity-0 data-starting-style:transition-none data-starting-style:not-data-front:opacity-0 data-swiping:transition-none motion-reduce:transition-opacity dark:shadow-[0_14px_38px_-12px_rgba(0,0,0,0.6)]',
                            isTop
                                ? 'top-0 [--y:calc(var(--toast-index)*12px)] data-expanded:[--y:calc(var(--toast-offset)+var(--toast-index)*12px)] data-starting-style:data-front:[--y:-100%]'
                                : 'bottom-0 [--y:calc(var(--toast-index)*-12px)] data-expanded:[--y:calc(-1*(var(--toast-offset)+var(--toast-index)*12px))] data-starting-style:data-front:[--y:100%]',
                            toneBorderClass[item.type] ?? toneBorderClass.default,
                        )}
                    >
                        {Icon && (
                            <Icon
                                aria-hidden="true"
                                className={cn(
                                    'mt-0.5 size-4 shrink-0',
                                    toneIconClass[item.type] ?? toneIconClass.default,
                                )}
                            />
                        )}
                        <div className="flex min-w-0 flex-1 flex-col gap-1 select-text">
                            <ToastTitle className="leading-snug font-medium break-words" />
                            <ToastDescription className="text-xs leading-snug text-muted-foreground break-words" />
                            {(item.action || item.cancel) && (
                                <div className="mt-1 flex flex-wrap items-center gap-1.5">
                                    {item.action && (
                                        <ToastAction className="inline-flex h-6 shrink-0 cursor-pointer items-center rounded-md bg-primary px-2.5 text-[11px] font-medium text-primary-foreground transition-opacity hover:opacity-90 focus-visible:outline-2 focus-visible:outline-ring" />
                                    )}
                                    {item.cancel && (
                                        <ToastClose
                                            action={item.cancel.onCancel}
                                            className="inline-flex h-6 shrink-0 cursor-pointer items-center rounded-md border border-border bg-muted px-2.5 text-[11px] font-medium text-foreground transition-colors hover:bg-accent focus-visible:outline-2 focus-visible:outline-ring"
                                        >
                                            {item.cancel.label}
                                        </ToastClose>
                                    )}
                                </div>
                            )}
                        </div>
                        <ToastClose
                            aria-label={dismissLabel}
                            title={dismissLabel}
                            data-toast-close
                            className="ms-auto -me-1 -mt-0.5 flex size-6 shrink-0 cursor-pointer items-center justify-center rounded-md text-muted-foreground transition-colors hover:bg-muted hover:text-foreground focus-visible:outline-2 focus-visible:outline-ring"
                        >
                            <XIcon className="size-3.5" aria-hidden="true" />
                        </ToastClose>
                        {hasTimer && (
                            <div
                                key={item.version}
                                aria-hidden="true"
                                data-toast-countdown
                                style={{ animationDuration: `${item.duration}ms` }}
                                className={cn(
                                    'toast-countdown-bar pointer-events-none absolute inset-x-0 bottom-0 h-[3px]',
                                    toneBarClass[item.type] ?? toneBarClass.default,
                                )}
                            />
                        )}
                    </Toast>
                );
            }}
        </ToastRegion>
    );
}

export { Toaster };
