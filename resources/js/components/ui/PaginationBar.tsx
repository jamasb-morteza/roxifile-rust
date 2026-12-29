import { ChevronDown, ChevronLeft, ChevronRight } from 'lucide-react';
import { useEffect, useId, useRef, useState, type FormEvent } from 'react';

import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import { AppSelect } from '@/components/ui/select';
import { Spinner } from '@/components/ui/spinner';
import {
    PAGE_SIZE_OPTIONS,
    buildPageWindow,
    computePagination,
    parsePageInput,
    type Locale,
    type PageSizeOption,
} from '@/lib/catalog-ui';
import { cn } from '@/lib/utils';

type Props = {
    total: number;
    page: number;
    perPage: PageSizeOption;
    disabled?: boolean;
    locale: Locale;
    loadedCount?: number;
    loadedToPage?: number;
    hasMore?: boolean;
    loadingMore?: boolean;
    autoLoadPaused?: boolean;
    collapsible?: boolean;
    defaultExpanded?: boolean;
    onLoadMore?: () => void;
    onPageChange: (page: number) => void;
    onPerPageChange: (perPage: PageSizeOption) => void;
};

export function PaginationBar({
    total,
    page,
    perPage,
    disabled = false,
    locale,
    loadedCount,
    loadedToPage,
    hasMore = false,
    loadingMore = false,
    autoLoadPaused = false,
    collapsible = false,
    defaultExpanded = false,
    onLoadMore,
    onPageChange,
    onPerPageChange,
}: Props) {
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const { totalPages, currentPage, hasPrev, hasNext, start, end } = computePagination(total, page, perPage);
    const [jumpValue, setJumpValue] = useState(String(currentPage));
    const [expanded, setExpanded] = useState(() => (collapsible ? Boolean(defaultExpanded) : true));
    const panelId = useId();
    const sentinelRef = useRef<HTMLDivElement | null>(null);
    const firingRef = useRef(false);
    const onLoadMoreRef = useRef(onLoadMore);
    onLoadMoreRef.current = onLoadMore;

    useEffect(() => {
        setJumpValue(String(currentPage));
    }, [currentPage]);

    useEffect(() => {
        if (!loadingMore) firingRef.current = false;
    }, [loadingMore, loadedToPage, loadedCount]);

    useEffect(() => {
        if (!onLoadMoreRef.current || !hasMore || disabled || loadingMore || autoLoadPaused) return;
        const node = sentinelRef.current;
        if (!node || typeof IntersectionObserver === 'undefined') return;
        const observer = new IntersectionObserver(
            (entries) => {
                if (entries.some((entry) => entry.isIntersecting) && !firingRef.current) {
                    firingRef.current = true;
                    onLoadMoreRef.current?.();
                }
            },
            { rootMargin: '240px 0px' },
        );
        observer.observe(node);
        return () => observer.disconnect();
    }, [hasMore, disabled, loadingMore, autoLoadPaused, loadedToPage, loadedCount]);

    function handleJump(e: FormEvent) {
        e.preventDefault();
        const target = parsePageInput(jumpValue, totalPages);
        if (target !== null && target !== currentPage) {
            onPageChange(target);
        }
    }

    const parsedJump = parsePageInput(jumpValue, totalPages);
    const effectiveEnd =
        loadedCount !== undefined && loadedToPage !== undefined && loadedToPage > currentPage
            ? Math.min(total, start + loadedCount - 1)
            : end;
    const pageWindow = buildPageWindow(currentPage, totalPages);
    const showControls = !collapsible || expanded;

    return (
        <div
            data-testid="pagination-bar"
            className="border-t border-border/75 bg-muted/20 text-xs text-muted-foreground"
        >
            {onLoadMore && hasMore && <div ref={sentinelRef} aria-hidden="true" className="h-px w-full" />}

            <div className="flex flex-wrap items-center justify-between gap-2 px-3 py-2">
                <div className="flex flex-wrap items-center gap-2">
                    {total > 0 && (
                        <span className="tabular-nums">
                            {t(`${start}–${effectiveEnd} of ${total}`, `${start} تا ${effectiveEnd} از ${total}`)}
                        </span>
                    )}
                    {loadingMore && (
                        <span className="inline-flex items-center gap-1.5 text-foreground" role="status">
                            <Spinner className="size-3.5 text-primary" aria-hidden="true" />
                            <span>{t('Loading more…', 'در حال بارگذاری بیشتر…')}</span>
                        </span>
                    )}
                    {!loadingMore && hasMore && onLoadMore && (
                        <Button
                            type="button"
                            size="sm"
                            variant="outline"
                            data-testid="pagination-load-more"
                            className="h-6 rounded-full px-2.5 text-[11px]"
                            disabled={disabled}
                            onClick={() => {
                                if (!firingRef.current) {
                                    firingRef.current = true;
                                    onLoadMore();
                                }
                            }}
                        >
                            {t('Load more', 'بارگذاری بیشتر')}
                        </Button>
                    )}
                </div>

                {collapsible && (
                    <Button
                        type="button"
                        size="sm"
                        variant="ghost"
                        data-testid="pagination-caret"
                        aria-expanded={expanded}
                        aria-controls={panelId}
                        onClick={() => setExpanded((prev) => !prev)}
                        className="h-7 gap-1.5 rounded-lg px-2 text-xs text-foreground"
                    >
                        <span className="tabular-nums">
                            {totalPages > 1
                                ? t(`Page ${currentPage} / ${totalPages}`, `صفحه ${currentPage} از ${totalPages}`)
                                : t('Pages', 'صفحه‌بندی')}
                        </span>
                        <ChevronDown
                            className={cn('size-3.5 transition-transform duration-200', expanded && 'rotate-180')}
                            aria-hidden="true"
                        />
                    </Button>
                )}
            </div>

            {showControls && (
                <div
                    id={panelId}
                    data-testid="pagination-controls"
                    className={cn(
                        'flex flex-wrap items-center justify-between gap-2 px-3 py-2',
                        collapsible && 'border-t border-border/60 bg-background/50',
                    )}
                >
                    <div className="relative flex items-center gap-1.5">
                        <span>{t('Rows', 'تعداد')}</span>
                        <AppSelect
                            data-testid="page-size-select"
                            aria-label={t('Rows per page', 'تعداد در صفحه')}
                            size="sm"
                            className="h-7 w-18 px-2 text-xs text-foreground"
                            disabled={disabled}
                            value={String(perPage)}
                            onValueChange={(nextValue) => {
                                const next = Number(nextValue) as PageSizeOption;
                                if (next !== perPage) onPerPageChange(next);
                            }}
                            options={PAGE_SIZE_OPTIONS.map((option) => ({
                                value: String(option),
                                label: String(option),
                            }))}
                        />
                    </div>

                    {totalPages > 1 && (
                        <div className="flex flex-wrap items-center gap-2">
                            <div className="flex flex-wrap items-center gap-1">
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
                                {pageWindow.map((entry, idx) =>
                                    entry === 'ellipsis' ? (
                                        <span key={`gap-${idx}`} className="px-1 text-muted-foreground">
                                            …
                                        </span>
                                    ) : (
                                        <Button
                                            key={entry}
                                            type="button"
                                            size="sm"
                                            variant={entry === currentPage ? 'secondary' : 'ghost'}
                                            aria-current={entry === currentPage ? 'page' : undefined}
                                            className="h-7 min-w-7 px-2 text-xs tabular-nums"
                                            disabled={disabled}
                                            onClick={() => {
                                                if (entry !== currentPage) onPageChange(entry);
                                            }}
                                        >
                                            {entry}
                                        </Button>
                                    ),
                                )}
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
            )}
        </div>
    );
}
