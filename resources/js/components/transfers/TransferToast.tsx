import { Link } from '@inertiajs/react';
import {
    AlertTriangle,
    ArrowDownToLine,
    ChevronDown,
    ChevronUp,
    CircleCheck,
    CloudUpload,
    GripHorizontal,
    History,
    Maximize2,
    Minimize2,
    Sparkles,
    X,
} from 'lucide-react';
import {
    useCallback,
    useEffect,
    useLayoutEffect,
    useRef,
    useState,
    type KeyboardEvent as ReactKeyboardEvent,
    type PointerEvent as ReactPointerEvent,
} from 'react';
import { createPortal } from 'react-dom';
import type { Locale } from '../../lib/catalog-ui';
import { cn } from '@/lib/utils';
import {
    clampToastPosition,
    formatPlayfulToastHeadline,
    nudgeToastPosition,
    readStoredToastCompact,
    readStoredToastPosition,
    writeStoredToastCompact,
    writeStoredToastPosition,
    type ToastPosition,
    type TransferToastSummary,
} from './transfer-toast-helpers';

export type ToastQueuePreviewItem = {
    key: string;
    name: string;
    stateLabel: string;
    percent: number;
    tone: 'active' | 'waiting' | 'complete' | 'danger' | 'neutral';
};

function formatCompactRate(rate: bigint): string {
    if (rate <= 0n) return '';
    const units = ['B/s', 'KiB/s', 'MiB/s', 'GiB/s'];
    let divisor = 1n;
    let i = 0;
    while (i < units.length - 1 && rate >= divisor * 1024n) {
        divisor *= 1024n;
        i++;
    }
    const whole = (rate / divisor).toString();
    const frac = i > 0 ? '.' + (((rate % divisor) * 10n) / divisor).toString() : '';
    return `${whole}${frac} ${units[i]}`;
}

export function TransferToast({
    summary,
    previewItems,
    stale,
    locale,
    hidden,
    onDismiss,
    onResetCompletion,
    onPauseChange,
}: {
    summary: TransferToastSummary;
    previewItems: readonly ToastQueuePreviewItem[];
    stale: boolean;
    locale: Locale;
    hidden: boolean;
    onDismiss: () => void;
    onResetCompletion?: () => void;
    onPauseChange?: (paused: boolean) => void;
}) {
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const toastRef = useRef<HTMLDivElement>(null);
    const [compact, setCompact] = useState<boolean>(() => readStoredToastCompact());
    const [queueOpen, setQueueOpen] = useState(false);
    const [position, setPosition] = useState<ToastPosition | null>(() => readStoredToastPosition());
    const [dragging, setDragging] = useState(false);
    const [paused, setPaused] = useState(false);
    const [playerOffset, setPlayerOffset] = useState(false);
    const dragRef = useRef<{
        pointerId: number;
        startX: number;
        startY: number;
        origX: number;
        origY: number;
        moved: boolean;
    } | null>(null);
    const suppressClickRef = useRef(false);

    useEffect(() => {
        writeStoredToastCompact(compact);
    }, [compact]);

    useEffect(() => {
        if (typeof document === 'undefined') return;
        const checkPlayer = () => {
            const bar = document.querySelector<HTMLElement>('[data-music-player]');
            setPlayerOffset(Boolean(bar && bar.getClientRects().length > 0 && bar.offsetHeight > 0));
        };
        checkPlayer();
        const observer = new MutationObserver(checkPlayer);
        observer.observe(document.body, {
            childList: true,
            subtree: true,
            attributes: true,
            attributeFilter: ['hidden'],
        });
        window.addEventListener('resize', checkPlayer);
        return () => {
            observer.disconnect();
            window.removeEventListener('resize', checkPlayer);
        };
    }, []);

    const clampCurrent = useCallback(() => {
        const el = toastRef.current;
        if (!el || !position) return;
        const rect = el.getBoundingClientRect();
        const next = clampToastPosition(
            position,
            { width: rect.width || 240, height: rect.height || 64 },
            { width: window.innerWidth, height: window.innerHeight },
        );
        if (next.x !== position.x || next.y !== position.y) {
            setPosition(next);
            writeStoredToastPosition(next);
        }
    }, [position]);

    useLayoutEffect(() => {
        if (!hidden && position) clampCurrent();
    }, [hidden, compact, queueOpen, position, clampCurrent]);

    useEffect(() => {
        if (!position) return;
        const onResize = () => clampCurrent();
        window.addEventListener('resize', onResize);
        return () => window.removeEventListener('resize', onResize);
    }, [position, clampCurrent]);

    if (hidden || typeof document === 'undefined') return null;

    const headline = formatPlayfulToastHeadline(summary, locale);
    const rateText = formatCompactRate(summary.aggregateRate);
    const badgeCount = summary.activeUploadCount + summary.activeDownloadCount || summary.attentionCount;
    const isUploading = summary.tone === 'uploading';
    const isDownloading = summary.tone === 'downloading';
    const isComplete = summary.tone === 'complete';
    const isAttention = summary.tone === 'attention';
    const displayPercent = isComplete ? 100 : summary.confirmedPercent;
    const ringRadius = 11;
    const ringCircumference = 2 * Math.PI * ringRadius;
    const ringConfirmedOffset = ringCircumference * (1 - displayPercent / 100);
    const ringIngressOffset = ringCircumference * (1 - summary.ingressPercent / 100);

    function startDrag(event: ReactPointerEvent<HTMLElement>) {
        if (event.button !== 0 && event.pointerType === 'mouse') return;
        const el = toastRef.current;
        if (!el) return;
        const rect = el.getBoundingClientRect();
        dragRef.current = {
            pointerId: event.pointerId,
            startX: event.clientX,
            startY: event.clientY,
            origX: rect.left,
            origY: rect.top,
            moved: false,
        };
        suppressClickRef.current = false;
        event.currentTarget.setPointerCapture(event.pointerId);
    }

    function moveDrag(event: ReactPointerEvent<HTMLElement>) {
        const drag = dragRef.current;
        const el = toastRef.current;
        if (!drag || !el || drag.pointerId !== event.pointerId) return;
        const dx = event.clientX - drag.startX;
        const dy = event.clientY - drag.startY;
        if (!drag.moved && Math.hypot(dx, dy) < 5) return;
        if (!drag.moved) {
            drag.moved = true;
            setDragging(true);
        }
        const rect = el.getBoundingClientRect();
        const next = clampToastPosition(
            { x: drag.origX + dx, y: drag.origY + dy },
            { width: rect.width, height: rect.height },
            { width: window.innerWidth, height: window.innerHeight },
        );
        setPosition(next);
    }

    function endDrag(event: ReactPointerEvent<HTMLElement>) {
        const drag = dragRef.current;
        if (!drag || drag.pointerId !== event.pointerId) return;
        dragRef.current = null;
        if (event.currentTarget.hasPointerCapture(event.pointerId)) {
            event.currentTarget.releasePointerCapture(event.pointerId);
        }
        if (drag.moved) {
            setDragging(false);
            setPosition((current) => {
                if (current) writeStoredToastPosition(current);
                return current;
            });
            if (compact) {
                suppressClickRef.current = true;
                window.setTimeout(() => {
                    suppressClickRef.current = false;
                }, 0);
            }
        }
    }

    function resetPosition() {
        setPosition(null);
        writeStoredToastPosition(null);
    }

    function handleHandleKeyDown(event: ReactKeyboardEvent<HTMLElement>) {
        if (event.key === 'Home') {
            event.preventDefault();
            resetPosition();
            return;
        }
        const el = toastRef.current;
        if (!el) return;
        const rect = el.getBoundingClientRect();
        const current = position ?? { x: rect.left, y: rect.top };
        const step = event.shiftKey ? 40 : 16;
        const next = nudgeToastPosition(
            current,
            event.key,
            step,
            { width: rect.width, height: rect.height },
            { width: window.innerWidth, height: window.innerHeight },
        );
        if (next) {
            event.preventDefault();
            setPosition(next);
            writeStoredToastPosition(next);
        }
    }

    const iconNode = isComplete ? (
        <span className="relative flex size-8 shrink-0 items-center justify-center rounded-xl bg-emerald-500/14 text-emerald-600 dark:text-emerald-400">
            <CircleCheck className="size-4.5 transfer-icon-pop" aria-hidden="true" />
            <span className="transfer-burst" aria-hidden="true">
                <i />
                <i />
                <i />
                <i />
            </span>
        </span>
    ) : isAttention ? (
        <span className="flex size-8 shrink-0 items-center justify-center rounded-xl bg-amber-500/16 text-amber-700 dark:text-amber-300">
            <AlertTriangle className="size-4.5 transfer-icon-wobble" aria-hidden="true" />
        </span>
    ) : isDownloading ? (
        <span className="flex size-8 shrink-0 items-center justify-center rounded-xl bg-emerald-500/14 text-emerald-600 dark:text-emerald-400">
            <ArrowDownToLine className="size-4.5 transfer-icon-download" aria-hidden="true" />
        </span>
    ) : (
        <span className="relative flex size-8 shrink-0 items-center justify-center rounded-xl bg-sky-500/15 text-sky-600 dark:text-sky-300">
            <CloudUpload className="size-4.5 transfer-icon-fly" aria-hidden="true" />
            <Sparkles
                className="pointer-events-none absolute -end-0.5 -top-0.5 size-2.5 text-amber-500 transfer-spark-twinkle"
                aria-hidden="true"
            />
        </span>
    );

    const toneBorder = isComplete
        ? 'border-emerald-500/35'
        : isAttention
          ? 'border-amber-500/40'
          : isDownloading
            ? 'border-emerald-500/30'
            : 'border-sky-500/35';

    const style = position
        ? {
              left: `${position.x}px`,
              top: `${position.y}px`,
              bottom: 'auto',
              insetInlineEnd: 'auto',
          }
        : undefined;

    const defaultPositionClass = position
        ? ''
        : playerOffset
          ? 'bottom-36 end-3 lg:bottom-24 lg:end-5'
          : 'bottom-20 end-3 lg:bottom-5 lg:end-5';

    return createPortal(
        <div
            ref={toastRef}
            dir={locale === 'fa' ? 'rtl' : 'ltr'}
            lang={locale}
            role="status"
            aria-live="polite"
            aria-label={t('Active transfers', 'انتقال‌های فعال')}
            data-transfer-toast
            data-transfer-toast-compact={compact ? 'true' : 'false'}
            data-dragging={dragging ? 'true' : undefined}
            data-paused={paused ? 'true' : undefined}
            data-tone={summary.tone}
            style={style}
            onPointerEnter={() => {
                setPaused(true);
                onPauseChange?.(true);
            }}
            onPointerLeave={() => {
                setPaused(false);
                onPauseChange?.(false);
            }}
            onFocusCapture={() => {
                setPaused(true);
                onPauseChange?.(true);
            }}
            onBlurCapture={(event) => {
                if (!event.currentTarget.contains(event.relatedTarget as Node | null)) {
                    setPaused(false);
                    onPauseChange?.(false);
                }
            }}
            className={cn(
                'fixed z-45 select-none overflow-hidden rounded-2xl border bg-popover/95 text-popover-foreground backdrop-blur-md transition-[box-shadow,transform,border-color] duration-200 motion-reduce:transition-none',
                'transfer-toast-arrive',
                toneBorder,
                defaultPositionClass,
                dragging
                    ? 'scale-[1.02] -rotate-[0.8deg] shadow-2xl ring-2 ring-primary/35'
                    : 'shadow-[0_14px_38px_-14px_rgba(15,23,42,0.28)] dark:shadow-[0_14px_38px_-12px_rgba(0,0,0,0.55)]',
                compact ? 'rounded-full px-2 py-1.5' : 'w-[min(21.5rem,calc(100vw-1.5rem))] p-3',
            )}
        >
            {compact ? (
                <div className="flex items-center gap-2">
                    <button
                        type="button"
                        data-transfer-toast-handle
                        aria-label={t(
                            'Drag transfer indicator or click to expand',
                            'برای جابه‌جایی بکشید یا برای باز کردن کلیک کنید',
                        )}
                        title={t(
                            'Drag to move · double-click to reset · click to expand',
                            'بکشید تا جابه‌جا شود · دوبار کلیک برای بازنشانی · کلیک برای باز کردن',
                        )}
                        onPointerDown={startDrag}
                        onPointerMove={moveDrag}
                        onPointerUp={endDrag}
                        onPointerCancel={endDrag}
                        onDoubleClick={resetPosition}
                        onKeyDown={handleHandleKeyDown}
                        onClick={() => {
                            if (suppressClickRef.current) {
                                suppressClickRef.current = false;
                                return;
                            }
                            setCompact(false);
                        }}
                        className="flex cursor-grab items-center gap-2 rounded-full pe-1 text-xs font-semibold touch-none active:cursor-grabbing focus-visible:outline-2 focus-visible:outline-ring"
                    >
                        <span className="relative flex size-7 shrink-0 items-center justify-center">
                            <svg className="size-7 -rotate-90" viewBox="0 0 28 28" aria-hidden="true">
                                <circle
                                    cx="14"
                                    cy="14"
                                    r={ringRadius}
                                    fill="none"
                                    stroke="currentColor"
                                    strokeWidth="2.5"
                                    className="text-muted"
                                />
                                {summary.ingressPercent > displayPercent && (
                                    <circle
                                        cx="14"
                                        cy="14"
                                        r={ringRadius}
                                        fill="none"
                                        stroke="currentColor"
                                        strokeWidth="2.5"
                                        strokeDasharray={ringCircumference}
                                        strokeDashoffset={ringIngressOffset}
                                        strokeLinecap="round"
                                        className="text-sky-400/55 transition-[stroke-dashoffset] duration-300"
                                    />
                                )}
                                <circle
                                    cx="14"
                                    cy="14"
                                    r={ringRadius}
                                    fill="none"
                                    stroke="currentColor"
                                    strokeWidth="2.5"
                                    strokeDasharray={ringCircumference}
                                    strokeDashoffset={ringConfirmedOffset}
                                    strokeLinecap="round"
                                    className={cn(
                                        'transition-[stroke-dashoffset] duration-300',
                                        isComplete
                                            ? 'text-emerald-500'
                                            : isAttention
                                              ? 'text-amber-500'
                                              : 'text-primary',
                                    )}
                                />
                            </svg>
                            <span className="absolute inset-0 flex items-center justify-center">
                                {isComplete ? (
                                    <CircleCheck className="size-3.5 text-emerald-500" aria-hidden="true" />
                                ) : isAttention ? (
                                    <AlertTriangle className="size-3.5 text-amber-500" aria-hidden="true" />
                                ) : isDownloading ? (
                                    <ArrowDownToLine
                                        className="size-3 text-emerald-600 transfer-icon-download dark:text-emerald-400"
                                        aria-hidden="true"
                                    />
                                ) : (
                                    <CloudUpload
                                        className="size-3 text-sky-600 transfer-icon-fly dark:text-sky-300"
                                        aria-hidden="true"
                                    />
                                )}
                            </span>
                        </span>
                        <bdi dir="ltr" className="font-mono text-xs tabular-nums">
                            {isAttention && badgeCount > 0 ? `! ${badgeCount}` : `${displayPercent}%`}
                        </bdi>
                        {badgeCount > 0 && (
                            <span
                                dir="ltr"
                                className="rounded-full bg-primary/12 px-1.5 py-0.5 text-[10px] font-semibold tabular-nums text-primary"
                            >
                                {summary.queuedCount > 0 ? `${badgeCount} (+${summary.queuedCount})` : badgeCount}
                            </span>
                        )}
                    </button>
                    <button
                        type="button"
                        onClick={() => setCompact(false)}
                        aria-label={t('Expand transfer toast', 'باز کردن کارت انتقال‌ها')}
                        title={t('Expand', 'بزرگ‌نمایی')}
                        className="flex size-6 items-center justify-center rounded-full text-muted-foreground hover:bg-muted hover:text-foreground focus-visible:outline-2 focus-visible:outline-ring"
                    >
                        <Maximize2 className="size-3" aria-hidden="true" />
                    </button>
                </div>
            ) : (
                <div className="space-y-2.5">
                    <div className="flex items-start gap-2.5">
                        {iconNode}
                        <div className="min-w-0 flex-1 space-y-0.5">
                            <div className="flex items-center gap-1.5">
                                <p className="min-w-0 flex-1 truncate text-[13px] font-semibold text-foreground">
                                    {headline}
                                </p>
                            </div>
                            {summary.primaryName && (
                                <p className="truncate text-[11px] text-muted-foreground" title={summary.primaryName}>
                                    {summary.primaryName}
                                    {stale && ` · ${t('reconnecting…', 'در حال اتصال مجدد…')}`}
                                </p>
                            )}
                        </div>
                        <div className="flex shrink-0 items-center gap-0.5">
                            <button
                                type="button"
                                data-transfer-toast-handle
                                aria-label={t('Drag to reposition', 'برای جابه‌جایی بکشید')}
                                title={t(
                                    'Drag to move · arrow keys nudge · double-click resets',
                                    'بکشید برای جابه‌جایی · کلیدهای جهت · دوبار کلیک بازنشانی',
                                )}
                                onPointerDown={startDrag}
                                onPointerMove={moveDrag}
                                onPointerUp={endDrag}
                                onPointerCancel={endDrag}
                                onDoubleClick={resetPosition}
                                onKeyDown={handleHandleKeyDown}
                                className="flex size-6 cursor-grab items-center justify-center rounded-md text-muted-foreground touch-none hover:bg-muted hover:text-foreground active:cursor-grabbing focus-visible:outline-2 focus-visible:outline-ring"
                            >
                                <GripHorizontal className="size-3.5" aria-hidden="true" />
                            </button>
                            <button
                                type="button"
                                data-transfer-toast-compact-toggle
                                aria-label={t('Compact transfer toast', 'حالت جمع‌وجور')}
                                title={t('Compact', 'جمع‌وجور')}
                                onClick={() => setCompact(true)}
                                className="flex size-6 items-center justify-center rounded-md text-muted-foreground hover:bg-muted hover:text-foreground focus-visible:outline-2 focus-visible:outline-ring"
                            >
                                <Minimize2 className="size-3.5" aria-hidden="true" />
                            </button>
                            <button
                                type="button"
                                data-transfer-toast-dismiss
                                aria-label={t('Dismiss transfer toast', 'بستن اعلان انتقال')}
                                title={t('Dismiss', 'بستن')}
                                onClick={() => {
                                    onDismiss();
                                    if (isComplete) onResetCompletion?.();
                                }}
                                className="flex size-6 items-center justify-center rounded-md text-muted-foreground hover:bg-muted hover:text-foreground focus-visible:outline-2 focus-visible:outline-ring"
                            >
                                <X className="size-3.5" aria-hidden="true" />
                            </button>
                        </div>
                    </div>

                    <div className="space-y-1.5">
                        <div className="relative h-2.5 w-full overflow-hidden rounded-full bg-muted" aria-hidden="true">
                            {summary.ingressPercent > 0 && !isComplete && (
                                <div
                                    className="transfer-stripe-bar absolute inset-y-0 start-0 rounded-full bg-sky-400/55 transition-[width] duration-300"
                                    style={{ width: `${summary.ingressPercent}%` }}
                                />
                            )}
                            <div
                                className={cn(
                                    'absolute inset-y-0 start-0 rounded-full transition-[width] duration-300',
                                    isComplete
                                        ? 'bg-emerald-500'
                                        : isAttention
                                          ? 'bg-amber-500'
                                          : isDownloading
                                            ? 'bg-gradient-to-r from-emerald-500 to-teal-500'
                                            : 'bg-gradient-to-r from-sky-500 to-primary',
                                    (isUploading || isDownloading) && 'transfer-progress-glow',
                                )}
                                style={{ width: `${displayPercent}%` }}
                            />
                        </div>
                        <progress
                            className="sr-only"
                            aria-label={t('Overall transfer progress', 'پیشرفت کلی انتقال‌ها')}
                            max={100}
                            value={displayPercent}
                        />
                        <div className="flex flex-wrap items-center justify-between gap-2 text-[11px]">
                            <div className="flex flex-wrap items-center gap-1.5 text-muted-foreground">
                                <span dir="ltr" className="font-mono font-semibold tabular-nums text-foreground">
                                    {displayPercent}%
                                </span>
                                {rateText && (
                                    <bdi dir="ltr" className="font-mono tabular-nums">
                                        · {rateText}
                                    </bdi>
                                )}
                                {summary.totalBatchFiles > 1 && (
                                    <span className="rounded-full bg-muted px-1.5 py-0.5 text-[10px] font-medium tabular-nums text-foreground/85">
                                        {t(
                                            `${summary.completedCount}/${summary.totalBatchFiles} done`,
                                            `${summary.completedCount} از ${summary.totalBatchFiles} تأیید`,
                                        )}
                                    </span>
                                )}
                                {summary.queuedCount > 0 && (
                                    <span className="rounded-full bg-sky-500/12 px-1.5 py-0.5 text-[10px] font-medium tabular-nums text-sky-700 dark:text-sky-300">
                                        {t(`${summary.queuedCount} queued`, `${summary.queuedCount} در صف`)}
                                    </span>
                                )}
                                {summary.activeDownloadCount > 0 && summary.activeUploadCount > 0 && (
                                    <span className="rounded-full bg-emerald-500/12 px-1.5 py-0.5 text-[10px] font-medium tabular-nums text-emerald-700 dark:text-emerald-300">
                                        {t(`↓ ${summary.activeDownloadCount}`, `↓ ${summary.activeDownloadCount}`)}
                                    </span>
                                )}
                            </div>
                            <Link
                                href="/account?section=history"
                                data-transfer-toast-history-link
                                className="inline-flex items-center gap-1 rounded-md px-1.5 py-0.5 text-[11px] font-medium text-primary hover:bg-primary/10 focus-visible:outline-2 focus-visible:outline-ring"
                            >
                                <History className="size-3" aria-hidden="true" />
                                <span>{t('History', 'تاریخچه')}</span>
                            </Link>
                        </div>
                    </div>

                    {previewItems.length > 1 && (
                        <div className="border-t border-border/55 pt-1.5">
                            <button
                                type="button"
                                aria-expanded={queueOpen}
                                onClick={() => setQueueOpen((prev) => !prev)}
                                className="flex w-full items-center justify-between gap-2 rounded-md px-1 py-0.5 text-[11px] font-medium text-muted-foreground hover:bg-muted/60 hover:text-foreground focus-visible:outline-2 focus-visible:outline-ring"
                            >
                                <span>
                                    {t(
                                        `Queue & active (${previewItems.length})`,
                                        `صف و فایل‌های فعال (${previewItems.length})`,
                                    )}
                                </span>
                                {queueOpen ? (
                                    <ChevronUp className="size-3.5" aria-hidden="true" />
                                ) : (
                                    <ChevronDown className="size-3.5" aria-hidden="true" />
                                )}
                            </button>
                            {queueOpen && (
                                <ul className="mt-1.5 max-h-36 space-y-1.5 overflow-y-auto pe-0.5">
                                    {previewItems.slice(0, 12).map((item) => (
                                        <li
                                            key={item.key}
                                            className="rounded-lg border border-border/55 bg-muted/35 px-2 py-1.5 text-[11px]"
                                        >
                                            <div className="flex items-center justify-between gap-2">
                                                <span className="min-w-0 truncate font-medium text-foreground">
                                                    {item.name}
                                                </span>
                                                <span
                                                    dir="ltr"
                                                    className="shrink-0 font-mono text-[10px] tabular-nums text-muted-foreground"
                                                >
                                                    {item.percent}%
                                                </span>
                                            </div>
                                            <div className="mt-1 flex items-center gap-2">
                                                <div className="h-1 flex-1 overflow-hidden rounded-full bg-background/80">
                                                    <div
                                                        className={cn(
                                                            'h-full rounded-full transition-[width] duration-300',
                                                            item.tone === 'complete'
                                                                ? 'bg-emerald-500'
                                                                : item.tone === 'danger'
                                                                  ? 'bg-destructive'
                                                                  : item.tone === 'waiting'
                                                                    ? 'bg-amber-500'
                                                                    : 'bg-primary',
                                                        )}
                                                        style={{ width: `${item.percent}%` }}
                                                    />
                                                </div>
                                                <span className="shrink-0 text-[10px] text-muted-foreground">
                                                    {item.stateLabel}
                                                </span>
                                            </div>
                                        </li>
                                    ))}
                                </ul>
                            )}
                        </div>
                    )}
                </div>
            )}
            {isComplete && (
                <div
                    key={summary.completionSignature}
                    aria-hidden="true"
                    data-toast-countdown
                    style={{ animationDuration: '5500ms' }}
                    className="toast-countdown-bar pointer-events-none absolute inset-x-0 bottom-0 h-[3px] bg-emerald-500"
                />
            )}
        </div>,
        document.body,
    );
}
