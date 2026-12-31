import { cn } from '@/lib/utils';

type SvgProps = {
    className?: string;
};

/** Double-stroke hand-drawn perimeter frame overlay for featured Welcome sections. */
export function SketchFrame({ className }: SvgProps) {
    return (
        <svg
            aria-hidden="true"
            viewBox="0 0 400 200"
            fill="none"
            preserveAspectRatio="none"
            className={cn('pointer-events-none absolute inset-0 h-full w-full', className)}
        >
            <path
                d="M14 4 C105 1, 292 6, 386 4 C394 4, 397 10, 396 22 C398 76, 395 138, 397 179 C397 192, 391 197, 378 196 C276 199, 121 194, 18 196 C8 196, 3 190, 4 176 C2 122, 5 66, 3 22 C3 10, 7 5, 14 4 Z"
                stroke="currentColor"
                strokeWidth="1.75"
                strokeLinecap="round"
                strokeLinejoin="round"
                vectorEffect="non-scaling-stroke"
            />
            <path
                d="M19 7 C118 4, 279 9, 382 6 C391 6, 394 12, 393 24 C394 82, 392 132, 394 175 C394 188, 388 194, 375 193 C280 196, 118 191, 21 193 C10 193, 6 187, 7 173 C5 118, 8 64, 6 24 C6 12, 11 7, 19 7 Z"
                stroke="currentColor"
                strokeOpacity="0.28"
                strokeWidth="1.15"
                strokeDasharray="10 7"
                strokeLinecap="round"
                vectorEffect="non-scaling-stroke"
            />
        </svg>
    );
}

/** Organic wavy double-stroke marker underline under key headline words. */
export function SketchUnderline({ className }: SvgProps) {
    return (
        <svg
            aria-hidden="true"
            viewBox="0 0 220 18"
            fill="none"
            preserveAspectRatio="none"
            className={cn('pointer-events-none absolute inset-x-0 -bottom-1.5 h-3 w-full', className)}
        >
            <path
                d="M3 10 C42 4, 88 15, 134 8 C166 3, 194 12, 217 7"
                stroke="currentColor"
                strokeWidth="3.2"
                strokeLinecap="round"
                vectorEffect="non-scaling-stroke"
            />
            <path
                d="M10 15 C54 11, 108 17, 162 12 C186 10, 204 14, 213 13"
                stroke="currentColor"
                strokeOpacity="0.45"
                strokeWidth="1.8"
                strokeLinecap="round"
                vectorEffect="non-scaling-stroke"
            />
        </svg>
    );
}

/** Loose hand-drawn oval highlighter loop around a punchline phrase. */
export function SketchLoop({ className }: SvgProps) {
    return (
        <svg
            aria-hidden="true"
            viewBox="0 0 220 74"
            fill="none"
            preserveAspectRatio="none"
            className={cn(
                'pointer-events-none absolute -inset-x-2.5 -inset-y-1 h-[calc(100%+8px)] w-[calc(100%+20px)]',
                className,
            )}
        >
            <path
                d="M28 15 C78 3, 166 5, 204 20 C222 28, 219 52, 192 61 C146 74, 58 72, 18 58 C-2 50, 2 24, 34 15 C64 7, 114 5, 146 9"
                stroke="currentColor"
                strokeWidth="2.4"
                strokeLinecap="round"
                strokeLinejoin="round"
                vectorEffect="non-scaling-stroke"
            />
        </svg>
    );
}

/** Curved doodle arrow pointing toward the primary Login button (auto-mirrors in RTL). */
export function SketchArrow({ className }: SvgProps) {
    return (
        <svg
            aria-hidden="true"
            viewBox="0 0 64 34"
            fill="none"
            className={cn('pointer-events-none h-7 w-14 shrink-0 rtl:-scale-x-100', className)}
        >
            <path
                d="M60 8 C46 4, 26 9, 8 22"
                stroke="currentColor"
                strokeWidth="2.3"
                strokeLinecap="round"
                strokeDasharray="1 0"
            />
            <path
                d="M17 26 L6 23 L12 13"
                stroke="currentColor"
                strokeWidth="2.3"
                strokeLinecap="round"
                strokeLinejoin="round"
            />
        </svg>
    );
}

/** Full-width hand-drawn wavy divider with a tiny central doodle star. */
export function SketchDivider({ className }: SvgProps) {
    return (
        <div aria-hidden="true" className={cn('flex items-center gap-3 text-border', className)}>
            <svg viewBox="0 0 280 12" fill="none" preserveAspectRatio="none" className="h-3 flex-1">
                <path
                    d="M2 7 C40 2, 76 11, 118 6 C160 1, 202 10, 242 5 C258 3, 270 7, 278 6"
                    stroke="currentColor"
                    strokeWidth="1.6"
                    strokeLinecap="round"
                    strokeDasharray="6 4 14 4"
                    vectorEffect="non-scaling-stroke"
                />
            </svg>
            <SketchSparkle className="size-4 shrink-0 text-primary/70" />
            <svg viewBox="0 0 280 12" fill="none" preserveAspectRatio="none" className="h-3 flex-1">
                <path
                    d="M2 6 C38 11, 78 2, 122 7 C164 11, 206 2, 248 7 C262 8, 272 5, 278 6"
                    stroke="currentColor"
                    strokeWidth="1.6"
                    strokeLinecap="round"
                    strokeDasharray="12 4 6 4"
                    vectorEffect="non-scaling-stroke"
                />
            </svg>
        </div>
    );
}

/** Hand-drawn 4-point sparkle burst accent. */
export function SketchSparkle({ className }: SvgProps) {
    return (
        <svg aria-hidden="true" viewBox="0 0 24 24" fill="none" className={cn('pointer-events-none', className)}>
            <path
                d="M12 2.5 C12.4 7.8, 13.6 10.6, 21.5 12 C13.8 13.2, 12.4 15.8, 12 21.5 C11.6 15.8, 10.2 13.2, 2.5 12 C10.4 10.6, 11.6 7.8, 12 2.5 Z"
                stroke="currentColor"
                strokeWidth="1.8"
                strokeLinecap="round"
                strokeLinejoin="round"
            />
        </svg>
    );
}

/** Playful translucent masking-tape strip for hand-drawn notebook cards. */
export function SketchTape({ className }: SvgProps) {
    return (
        <span
            aria-hidden="true"
            className={cn(
                'sketch-tape pointer-events-none absolute -top-2.5 left-1/2 h-5 w-16 -translate-x-1/2 rounded-[3px]',
                className,
            )}
        />
    );
}
