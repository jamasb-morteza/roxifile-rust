import { Star } from 'lucide-react';
import { useState } from 'react';
import { cn } from '@/lib/utils';
import type { Locale } from '@/lib/catalog-ui';

export function StarRatingControl({
    value,
    onChange,
    disabled = false,
    size = 'sm',
    locale = 'en',
    className,
}: {
    value: number | null;
    onChange: (next: number | null) => void;
    disabled?: boolean;
    size?: 'sm' | 'md';
    locale?: Locale;
    className?: string;
}) {
    const [hovered, setHovered] = useState<number | null>(null);
    const activeLevel = hovered ?? value ?? 0;
    const iconSize = size === 'md' ? 'size-5' : 'size-3.5';
    const btnSize = size === 'md' ? 'size-7' : 'size-5';

    return (
        <div
            role="group"
            aria-label={locale === 'fa' ? 'امتیاز ۱ تا ۵ ستاره' : 'Rate 1 to 5 stars'}
            onMouseLeave={() => setHovered(null)}
            className={cn('inline-flex items-center gap-0.5', className)}
        >
            {[1, 2, 3, 4, 5].map((star) => {
                const filled = activeLevel >= star;
                const isSelected = value === star;
                return (
                    <button
                        key={star}
                        type="button"
                        disabled={disabled}
                        aria-pressed={isSelected}
                        aria-label={
                            isSelected
                                ? locale === 'fa'
                                    ? `حذف امتیاز ${star} ستاره`
                                    : `Clear ${star}-star rating`
                                : locale === 'fa'
                                  ? `امتیاز ${star} از ۵`
                                  : `Rate ${star} of 5`
                        }
                        data-star-rate={star}
                        onMouseEnter={() => setHovered(star)}
                        onClick={() => onChange(isSelected ? null : star)}
                        className={cn(
                            'inline-flex items-center justify-center rounded-sm transition-transform hover:scale-110 focus-visible:outline-2 focus-visible:outline-ring disabled:pointer-events-none disabled:opacity-50',
                            btnSize,
                        )}
                    >
                        <Star
                            className={cn(
                                iconSize,
                                filled
                                    ? 'fill-amber-400 text-amber-500'
                                    : 'text-muted-foreground/55 hover:text-amber-400',
                            )}
                            aria-hidden="true"
                        />
                    </button>
                );
            })}
        </div>
    );
}
