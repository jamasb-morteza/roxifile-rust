import * as SelectPrimitive from '@ui-sdk/react/select';
import { CheckIcon, ChevronDownIcon, ChevronUpIcon } from 'lucide-react';
import * as React from 'react';

import { decodeSelectValue, encodeSelectValue } from '@/components/ui/select-value';
import { cn } from '@/lib/utils';

const Select = SelectPrimitive.Select;

function SelectGroup({ ...props }: React.ComponentProps<typeof SelectPrimitive.SelectGroup>) {
    return <SelectPrimitive.SelectGroup {...props} />;
}

function SelectValue({ ...props }: React.ComponentProps<typeof SelectPrimitive.SelectValue>) {
    return <SelectPrimitive.SelectValue {...props} />;
}

function SelectTrigger({
    className,
    size = 'default',
    children,
    ...props
}: Omit<React.ComponentProps<typeof SelectPrimitive.SelectTrigger>, 'className' | 'children'> & {
    className?: string;
    children?: React.ReactNode;
    size?: 'sm' | 'default';
}) {
    return (
        <SelectPrimitive.SelectTrigger
            data-size={size}
            className={cn(
                "border-input data-placeholder:text-muted-foreground [&_svg:not([class*='text-'])]:text-muted-foreground focus-visible:border-ring focus-visible:ring-ring/50 aria-invalid:ring-destructive/20 dark:aria-invalid:ring-destructive/40 aria-invalid:border-destructive dark:bg-input/30 dark:hover:bg-input/50 flex w-fit items-center justify-between gap-2 rounded-md border bg-transparent px-3 py-2 text-sm whitespace-nowrap shadow-xs transition-[color,box-shadow] outline-none focus-visible:ring-[3px] disabled:cursor-not-allowed disabled:opacity-50 data-[size=default]:h-9 data-[size=sm]:h-8 *:data-[slot=select-value]:line-clamp-1 *:data-[slot=select-value]:flex *:data-[slot=select-value]:items-center *:data-[slot=select-value]:gap-2 [&_svg]:pointer-events-none [&_svg]:shrink-0 [&_svg:not([class*='size-'])]:size-4",
                className,
            )}
            {...props}
        >
            {children}
            <ChevronDownIcon aria-hidden="true" className="size-4 opacity-50" />
        </SelectPrimitive.SelectTrigger>
    );
}

function SelectContent({
    className,
    children,
    side = 'bottom',
    sideOffset = 4,
    align = 'center',
    ...props
}: Omit<React.ComponentProps<typeof SelectPrimitive.SelectContent>, 'className' | 'children'> & {
    className?: string;
    children?: React.ReactNode;
}) {
    return (
        <SelectPrimitive.SelectContent
            className={cn(
                'bg-popover text-popover-foreground data-open:animate-in data-closed:animate-out data-closed:fill-mode-forwards data-closed:fade-out-0 data-open:fade-in-0 data-closed:zoom-out-95 data-open:zoom-in-95 data-[side=bottom]:slide-in-from-top-2 data-[side=left]:slide-in-from-right-2 data-[side=right]:slide-in-from-left-2 data-[side=top]:slide-in-from-bottom-2 relative z-[70] flex max-h-(--available-height) min-w-[8rem] origin-(--transform-origin) flex-col overflow-hidden rounded-xl border border-border/85 shadow-lg',
                className,
            )}
            side={side}
            sideOffset={sideOffset}
            align={align}
            alignItemWithTrigger={false}
            {...props}
        >
            <SelectScrollUpButton />
            <SelectPrimitive.SelectList className="min-h-0 w-full min-w-(--anchor-width) flex-1 scroll-my-1 overflow-y-auto p-1">
                {children}
            </SelectPrimitive.SelectList>
            <SelectScrollDownButton />
        </SelectPrimitive.SelectContent>
    );
}

function SelectLabel({
    className,
    ...props
}: Omit<React.ComponentProps<typeof SelectPrimitive.SelectGroupLabel>, 'className'> & {
    className?: string;
}) {
    return (
        <SelectPrimitive.SelectGroupLabel
            className={cn('text-muted-foreground px-2 py-1.5 text-xs', className)}
            {...props}
        />
    );
}

function SelectItem({
    className,
    children,
    ...props
}: Omit<React.ComponentProps<typeof SelectPrimitive.SelectItem>, 'className' | 'children'> & {
    className?: string;
    children?: React.ReactNode;
}) {
    return (
        <SelectPrimitive.SelectItem
            className={cn(
                "data-highlighted:bg-accent data-highlighted:text-accent-foreground [&_svg:not([class*='text-'])]:text-muted-foreground relative flex w-full cursor-default items-center gap-2 rounded-lg py-1.5 pe-8 ps-2 text-start text-sm outline-hidden select-none data-[disabled]:pointer-events-none data-[disabled]:opacity-50 [&_svg]:pointer-events-none [&_svg]:shrink-0 [&_svg:not([class*='size-'])]:size-4 *:[span]:last:flex *:[span]:last:items-center *:[span]:last:gap-2",
                className,
            )}
            {...props}
        >
            <span className="absolute end-2 flex size-3.5 items-center justify-center">
                <SelectPrimitive.SelectItemIndicator>
                    <CheckIcon className="size-4 text-primary" />
                </SelectPrimitive.SelectItemIndicator>
            </span>
            <SelectPrimitive.SelectItemText>{children}</SelectPrimitive.SelectItemText>
        </SelectPrimitive.SelectItem>
    );
}

function SelectSeparator({
    className,
    ...props
}: Omit<React.ComponentProps<typeof SelectPrimitive.SelectSeparator>, 'className'> & {
    className?: string;
}) {
    return (
        <SelectPrimitive.SelectSeparator
            className={cn('bg-border pointer-events-none -mx-1 my-1 h-px', className)}
            {...props}
        />
    );
}

function SelectScrollUpButton({
    className,
    ...props
}: Omit<React.ComponentProps<typeof SelectPrimitive.SelectScrollUpArrow>, 'className' | 'children'> & {
    className?: string;
}) {
    return (
        <SelectPrimitive.SelectScrollUpArrow
            className={cn('flex cursor-default items-center justify-center py-1', className)}
            {...props}
        >
            <ChevronUpIcon className="size-4" />
        </SelectPrimitive.SelectScrollUpArrow>
    );
}

function SelectScrollDownButton({
    className,
    ...props
}: Omit<React.ComponentProps<typeof SelectPrimitive.SelectScrollDownArrow>, 'className' | 'children'> & {
    className?: string;
}) {
    return (
        <SelectPrimitive.SelectScrollDownArrow
            className={cn('flex cursor-default items-center justify-center py-1', className)}
            {...props}
        >
            <ChevronDownIcon className="size-4" />
        </SelectPrimitive.SelectScrollDownArrow>
    );
}

export type AppSelectOption = {
    value: string;
    label: string;
    disabled?: boolean;
    description?: string;
};

type AppSelectProps = {
    options: readonly AppSelectOption[];
    value: string;
    onValueChange: (value: string) => void;
    placeholder?: string;
    disabled?: boolean;
    size?: 'sm' | 'default';
    id?: string;
    name?: string;
    'aria-label'?: string;
    'aria-labelledby'?: string;
    'aria-describedby'?: string;
    'aria-invalid'?: boolean | 'true' | 'false';
    className?: string;
    contentClassName?: string;
    container?: HTMLElement | null;
    dir?: 'ltr' | 'rtl';
    align?: 'start' | 'center' | 'end';
    side?: 'top' | 'bottom' | 'left' | 'right';
    required?: boolean;
    'data-testid'?: string;
    [key: `data-${string}`]: string | number | boolean | undefined;
};

function AppSelect({
    options,
    value,
    onValueChange,
    placeholder,
    disabled,
    size = 'default',
    id,
    name,
    className,
    contentClassName,
    container,
    dir,
    align = 'start',
    side = 'bottom',
    required,
    ...triggerProps
}: AppSelectProps) {
    const encodedValue = encodeSelectValue(value);
    const hasMatch = options.some((opt) => opt.value === value);
    const selectedOption = hasMatch ? options.find((opt) => opt.value === value) : undefined;
    const selectValueProp = hasMatch ? encodedValue : null;
    const [labelEscapeContainer, setLabelEscapeContainer] = React.useState<HTMLElement | null>(null);
    const triggerRef = React.useCallback((node: HTMLButtonElement | null) => {
        if (!node) return;
        const ancestorLabel = node.closest('label');
        setLabelEscapeContainer(ancestorLabel?.parentElement ?? null);
    }, []);
    const resolvedContainer = container ?? labelEscapeContainer ?? undefined;

    return (
        <Select
            value={selectValueProp}
            name={name}
            disabled={disabled}
            required={required}
            container={resolvedContainer}
            onValueChange={(next) => {
                onValueChange(decodeSelectValue(next));
            }}
        >
            <SelectTrigger
                ref={triggerRef}
                id={id}
                size={size}
                dir={dir}
                data-select-value={value}
                className={cn('w-full min-w-0 rounded-lg bg-background', className)}
                {...triggerProps}
            >
                <SelectValue placeholder={placeholder}>
                    {selectedOption ? <span className="truncate">{selectedOption.label}</span> : undefined}
                </SelectValue>
            </SelectTrigger>
            <SelectContent
                dir={dir}
                align={align}
                side={side}
                container={resolvedContainer}
                className={cn('max-w-[calc(100vw-1rem)]', contentClassName)}
            >
                {options.map((option) => (
                    <SelectItem
                        key={option.value === '' ? '__empty__' : option.value}
                        value={encodeSelectValue(option.value)}
                        disabled={option.disabled}
                        data-select-option-value={option.value}
                    >
                        {option.description ? (
                            <span className="flex min-w-0 flex-col items-start text-start">
                                <span className="truncate">{option.label}</span>
                                <span className="text-[11px] font-normal text-muted-foreground">
                                    {option.description}
                                </span>
                            </span>
                        ) : (
                            <span className="truncate">{option.label}</span>
                        )}
                    </SelectItem>
                ))}
            </SelectContent>
        </Select>
    );
}

export {
    AppSelect,
    Select,
    SelectContent,
    SelectGroup,
    SelectItem,
    SelectLabel,
    SelectScrollDownButton,
    SelectScrollUpButton,
    SelectSeparator,
    SelectTrigger,
    SelectValue,
    decodeSelectValue,
    encodeSelectValue,
};
