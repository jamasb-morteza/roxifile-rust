import { ChevronLeft, ChevronRight } from 'lucide-react';
import { useEffect, useState, type FormEvent } from 'react';

import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import {
    PAGE_SIZE_OPTIONS,
    computePagination,
    parsePageInput,
    type Locale,
    type PageSizeOption,
} from '@/lib/catalog-ui';

type Props = {
    total: number;
    page: number;
    perPage: PageSizeOption;
    disabled?: boolean;
    locale: Locale;
    onPageChange: (page: number) => void;
    onPerPageChange: (perPage: PageSizeOption) => void;
};

export function PaginationBar({
    total,
    page,
    perPage,
    disabled = false,
    locale,
    onPageChange,
    onPerPageChange,
}: Props) {
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const { totalPages, currentPage, hasPrev, hasNext, start, end } = computePagination(total, page, perPage);
    const [jumpValue, setJumpValue] = useState(String(currentPage));

    useEffect(() => {
        setJumpValue(String(currentPage));
    }, [currentPage]);

    function handleJump(e: FormEvent) {
        e.preventDefault();
        const target = parsePageInput(jumpValue, totalPages);
        if (target !== null && target !== currentPage) {
            onPageChange(target);
        }
    }

    const parsedJump = parsePageInput(jumpValue, totalPages);

    return (
        <div
            data-testid="pagination-bar"
            className="flex flex-wrap items-center justify-between gap-2 border-t border-border/75 bg-muted/20 px-3 py-2 text-xs text-muted-foreground"
        >
            <div className="flex flex-wrap items-center gap-2">
                <label className="flex items-center gap-1.5">
                    <span>{t('Rows', 'تعداد')}</span>
                    <select
                        data-testid="page-size-select"
                        aria-label={t('Rows per page', 'تعداد در صفحه')}
                        className="h-7 rounded-md border border-input bg-background px-1.5 text-xs text-foreground focus-visible:outline-2 focus-visible:outline-ring"
                        disabled={disabled}
                        value={perPage}
                        onChange={(e) => {
                            const next = Number(e.target.value) as PageSizeOption;
                            if (next !== perPage) onPerPageChange(next);
                        }}
                    >
                        {PAGE_SIZE_OPTIONS.map((option) => (
                            <option key={option} value={option}>
                                {option}
                            </option>
                        ))}
                    </select>
                </label>
                {total > 0 && (
                    <span className="tabular-nums">
                        {t(`${start}–${end} of ${total}`, `${start} تا ${end} از ${total}`)}
                    </span>
                )}
            </div>

            {totalPages > 1 && (
                <div className="flex flex-wrap items-center gap-2">
                    <div className="flex items-center gap-1">
                        <Button
                            type="button"
                            size="sm"
                            variant="outline"
                            className="h-7 px-2 text-xs"
                            aria-label={t('Previous page', 'صفحه قبلی')}
                            disabled={disabled || !hasPrev}
                            onClick={() => onPageChange(currentPage - 1)}
                        >
                            <ChevronLeft className="size-3.5 rtl:rotate-180" aria-hidden="true" />
                        </Button>
                        <span className="px-1.5 tabular-nums text-foreground">
                            {t(`Page ${currentPage} of ${totalPages}`, `صفحه ${currentPage} از ${totalPages}`)}
                        </span>
                        <Button
                            type="button"
                            size="sm"
                            variant="outline"
                            className="h-7 px-2 text-xs"
                            aria-label={t('Next page', 'صفحه بعدی')}
                            disabled={disabled || !hasNext}
                            onClick={() => onPageChange(currentPage + 1)}
                        >
                            <ChevronRight className="size-3.5 rtl:rotate-180" aria-hidden="true" />
                        </Button>
                    </div>
                    <form onSubmit={handleJump} className="flex items-center gap-1">
                        <Input
                            data-testid="goto-page-input"
                            type="number"
                            min={1}
                            max={totalPages}
                            inputMode="numeric"
                            aria-label={t('Go to page', 'رفتن به صفحه')}
                            disabled={disabled}
                            value={jumpValue}
                            onChange={(e) => setJumpValue(e.target.value)}
                            className="h-7 w-14 px-1.5 text-center text-xs tabular-nums"
                        />
                        <Button
                            data-testid="goto-page-submit"
                            type="submit"
                            size="sm"
                            variant="outline"
                            className="h-7 px-2 text-xs"
                            disabled={disabled || parsedJump === null || parsedJump === currentPage}
                        >
                            {t('Go', 'برو')}
                        </Button>
                    </form>
                </div>
            )}
        </div>
    );
}
