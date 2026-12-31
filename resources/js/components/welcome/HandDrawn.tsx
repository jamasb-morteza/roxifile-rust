import { cn } from '@/lib/utils';

type SvgProps = {
    className?: string;
};

/**
 * Hand-drawn black graphite rectangle with trembling double passes and slight
 * corner overshoots so frames look genuinely sketched without a ruler.
 */
export function PencilFrame({
    className,
    variant = 'a',
    dashedAccent = false,
}: SvgProps & { variant?: 'a' | 'b'; dashedAccent?: boolean }) {
    const outer =
        variant === 'a'
            ? 'M6 5 L128 3.2 L264 5.4 L396 3.8 M394 1.5 L396.4 64 L394.6 138 L396.2 198 M398.5 195.2 L272 196.8 L134 194.6 L2 196.2 M4.6 198.2 L3.1 132 L5.1 66 L3.8 1.5'
            : 'M2 3.8 L112 5.2 L248 2.9 L397.8 4.8 M395.5 2 L394.1 72 L396.8 144 L394.8 198.5 M397.5 196.1 L286 194.2 L148 197.2 L2.8 194.8 M5.1 197.8 L3.8 124 L2.9 56 L4.6 2';
    const secondPass =
        variant === 'a'
            ? 'M10 6.8 L184 5.4 L391 6.6 M392.4 7 L393.8 106 L392.2 192.5 M391 193.2 L212 194.6 L9 193 M7.2 192 L6 98 L7.4 7.5'
            : 'M9 6.2 L198 7.1 L391.5 5.4 M392.2 7.5 L393.4 94 L391.8 192 M390.5 192.8 L194 193.8 L8.5 192.4 M7 192.5 L6.2 88 L7.8 6.8';

    return (
        <svg
            aria-hidden="true"
            viewBox="0 0 400 200"
            fill="none"
            preserveAspectRatio="none"
            className={cn('pointer-events-none absolute inset-0 h-full w-full text-[var(--sketch-ink)]', className)}
        >
            <path
                d={outer}
                stroke="currentColor"
                strokeOpacity="0.82"
                strokeWidth="1.65"
                strokeLinecap="round"
                strokeLinejoin="round"
                vectorEffect="non-scaling-stroke"
            />
            <path
                d={secondPass}
                stroke="currentColor"
                strokeOpacity={dashedAccent ? '0.32' : '0.24'}
                strokeWidth="1.05"
                strokeDasharray={dashedAccent ? '9 6 16 5' : undefined}
                strokeLinecap="round"
                vectorEffect="non-scaling-stroke"
            />
        </svg>
    );
}

/** Short multi-stroke colored-pencil underline (back-and-forth quick strokes). */
export function PencilUnderline({ className }: SvgProps) {
    return (
        <svg
            aria-hidden="true"
            viewBox="0 0 240 20"
            fill="none"
            preserveAspectRatio="none"
            className={cn('pointer-events-none absolute inset-x-0 -bottom-1.5 h-3.5 w-full', className)}
        >
            <path
                d="M1 10 L46 7.5 L96 10.5 L154 7 L206 9.5 L239 7.8"
                stroke="currentColor"
                strokeOpacity="0.92"
                strokeWidth="3.2"
                strokeLinecap="round"
                strokeLinejoin="round"
                vectorEffect="non-scaling-stroke"
            />
            <path
                d="M6 14 L58 12.2 L118 14.8 L178 11.8 L233 13.5"
                stroke="currentColor"
                strokeOpacity="0.58"
                strokeWidth="2.1"
                strokeLinecap="round"
                vectorEffect="non-scaling-stroke"
            />
            <path
                d="M14 6.2 L82 5.2 L148 5.8 L224 4.8"
                stroke="currentColor"
                strokeOpacity="0.28"
                strokeWidth="1.3"
                strokeLinecap="round"
                vectorEffect="non-scaling-stroke"
            />
        </svg>
    );
}

/** Red-pencil hand-drawn spiral loop around a punchline phrase. */
export function PencilLoop({ className }: SvgProps) {
    return (
        <svg
            aria-hidden="true"
            viewBox="0 0 220 78"
            fill="none"
            preserveAspectRatio="none"
            className={cn(
                'pointer-events-none absolute -inset-x-3 -inset-y-1.5 h-[calc(100%+12px)] w-[calc(100%+24px)]',
                className,
            )}
        >
            <path
                d="M36 14 C86 3, 174 5, 206 22 C222 31, 217 55, 188 64 C140 76, 52 73, 17 59 C-2 50, 3 23, 38 14 C78 4, 134 6, 172 13"
                stroke="currentColor"
                strokeOpacity="0.92"
                strokeWidth="2.6"
                strokeLinecap="round"
                strokeLinejoin="round"
                vectorEffect="non-scaling-stroke"
            />
            <path
                d="M44 19 C92 8, 168 10, 198 25 C212 33, 208 51, 182 59 C138 70, 62 67, 26 55 C9 48, 12 27, 46 18"
                stroke="currentColor"
                strokeOpacity="0.42"
                strokeWidth="1.4"
                strokeLinecap="round"
                vectorEffect="non-scaling-stroke"
            />
        </svg>
    );
}

/** Playful red-pencil scribble strike-through crossing out clutter words. */
export function PencilStrike({ className }: SvgProps) {
    return (
        <svg
            aria-hidden="true"
            viewBox="0 0 120 18"
            fill="none"
            preserveAspectRatio="none"
            className={cn('pointer-events-none absolute inset-x-0 top-1/2 h-4 w-full -translate-y-1/2', className)}
        >
            <path
                d="M2 11 L32 8 L66 10 L96 7 L118 9"
                stroke="currentColor"
                strokeOpacity="0.88"
                strokeWidth="2.1"
                strokeLinecap="round"
                vectorEffect="non-scaling-stroke"
            />
            <path
                d="M6 13 L42 6 L78 12 L114 6"
                stroke="currentColor"
                strokeOpacity="0.45"
                strokeWidth="1.25"
                strokeLinecap="round"
                vectorEffect="non-scaling-stroke"
            />
        </svg>
    );
}

/** Colored-pencil doodle arrow pointing directly at the primary Login button (auto-mirrors in RTL). */
export function PencilArrow({ className }: SvgProps) {
    return (
        <svg
            aria-hidden="true"
            viewBox="0 0 68 38"
            fill="none"
            className={cn('pointer-events-none h-8 w-14 shrink-0 rtl:-scale-x-100', className)}
        >
            <path
                d="M64 10 C50 4, 28 9, 9 23"
                stroke="currentColor"
                strokeOpacity="0.92"
                strokeWidth="2.4"
                strokeLinecap="round"
            />
            <path
                d="M62 12 C48 7, 29 12, 11 25"
                stroke="currentColor"
                strokeOpacity="0.38"
                strokeWidth="1.2"
                strokeLinecap="round"
            />
            <path
                d="M19 27 L7 24 L13 13"
                stroke="currentColor"
                strokeOpacity="0.92"
                strokeWidth="2.4"
                strokeLinecap="round"
                strokeLinejoin="round"
            />
            <path
                d="M17 28 L8 25 L14 15"
                stroke="currentColor"
                strokeOpacity="0.35"
                strokeWidth="1.1"
                strokeLinecap="round"
            />
        </svg>
    );
}

/** Black-graphite horizontal freehand divider with a small scribbled star loop. */
export function PencilDivider({ className }: SvgProps) {
    return (
        <div aria-hidden="true" className={cn('flex items-center gap-3 text-[var(--sketch-ink)]', className)}>
            <svg viewBox="0 0 320 14" fill="none" preserveAspectRatio="none" className="h-3.5 flex-1">
                <path
                    d="M2 8 L64 6 L132 8.4 L204 5.8 L272 7.8 L318 6.4"
                    stroke="currentColor"
                    strokeOpacity="0.58"
                    strokeWidth="1.45"
                    strokeLinecap="round"
                    vectorEffect="non-scaling-stroke"
                />
                <path
                    d="M14 9.5 L98 7.8 L194 9.2 L306 7.4"
                    stroke="currentColor"
                    strokeOpacity="0.22"
                    strokeWidth="0.95"
                    strokeDasharray="12 6 20 8"
                    strokeLinecap="round"
                    vectorEffect="non-scaling-stroke"
                />
            </svg>
            <PencilStar className="size-4 shrink-0 text-[var(--sketch-ink)] opacity-75" />
            <svg viewBox="0 0 320 14" fill="none" preserveAspectRatio="none" className="h-3.5 flex-1">
                <path
                    d="M2 6.8 L58 8.6 L138 6.2 L214 8.8 L286 6.5 L318 7.8"
                    stroke="currentColor"
                    strokeOpacity="0.58"
                    strokeWidth="1.45"
                    strokeLinecap="round"
                    vectorEffect="non-scaling-stroke"
                />
                <path
                    d="M12 8.6 L112 6.8 L226 8.4 L310 6.8"
                    stroke="currentColor"
                    strokeOpacity="0.22"
                    strokeWidth="0.95"
                    strokeDasharray="18 7 10 6"
                    strokeLinecap="round"
                    vectorEffect="non-scaling-stroke"
                />
            </svg>
        </div>
    );
}

/** 5-point hand-sketched graphite star doodle. */
export function PencilStar({ className }: SvgProps) {
    return (
        <svg aria-hidden="true" viewBox="0 0 24 24" fill="none" className={cn('pointer-events-none', className)}>
            <path
                d="M12 2.5 L14.4 9 L21.4 9.4 L15.9 13.7 L17.6 20.5 L11.8 16.6 L6.1 20.6 L8 13.8 L2.6 9.3 L9.5 9 Z"
                stroke="currentColor"
                strokeWidth="1.5"
                strokeLinecap="round"
                strokeLinejoin="round"
            />
        </svg>
    );
}

/** Tiny hand-drawn paper-plane doodle (great margin accent beside Telegram). */
export function PencilPlane({ className }: SvgProps) {
    return (
        <svg aria-hidden="true" viewBox="0 0 32 32" fill="none" className={cn('pointer-events-none', className)}>
            <path
                d="M4 15.5 L28 6 L22 26 L15 18.5 L4 15.5 Z M15 18.5 L28 6 M15 18.5 L14.5 25 L19 21.5"
                stroke="currentColor"
                strokeWidth="1.6"
                strokeLinecap="round"
                strokeLinejoin="round"
            />
        </svg>
    );
}

/** Tiny hand-drawn music-note doodle. */
export function PencilNote({ className }: SvgProps) {
    return (
        <svg aria-hidden="true" viewBox="0 0 28 28" fill="none" className={cn('pointer-events-none', className)}>
            <path
                d="M10 21 V7 L22 4.5 V18.5 M10 11 L22 8.5 M7.5 21.5 C7.5 19.6 9.2 18.5 10.2 19 C11 19.5 10.5 22 8.8 22.8 C7.8 23.2 7.5 22.5 7.5 21.5 Z M19.5 19 C19.5 17.2 21.2 16 22.2 16.6 C23 17.1 22.5 19.6 20.8 20.3 C19.8 20.7 19.5 20 19.5 19 Z"
                stroke="currentColor"
                strokeWidth="1.55"
                strokeLinecap="round"
                strokeLinejoin="round"
            />
        </svg>
    );
}

/** Tiny hand-drawn doodle checkmark inside a quick loop (used with green pencil). */
export function PencilCheck({ className }: SvgProps) {
    return (
        <svg aria-hidden="true" viewBox="0 0 20 20" fill="none" className={cn('pointer-events-none', className)}>
            <path
                d="M3.5 10.5 L8 15 L17 4.8"
                stroke="currentColor"
                strokeWidth="2.4"
                strokeLinecap="round"
                strokeLinejoin="round"
            />
        </svg>
    );
}

/** Torn masking-tape strip holding sketchbook sheets in place. */
export function SketchTape({ className }: SvgProps) {
    return (
        <span
            aria-hidden="true"
            className={cn(
                'sketch-tape pointer-events-none absolute -top-2.5 left-1/2 h-5 w-16 -translate-x-1/2',
                className,
            )}
        />
    );
}
