import { useState } from 'react';
import { cn } from '@/lib/utils';

const sleeves = [
    ['#a3cad7', '#247384', '#123e55'],
    ['#fec8a4', '#da7650', '#86393f'],
    ['#b8b6ec', '#7164b7', '#393669'],
    ['#a2d6be', '#3d937e', '#194e51'],
    ['#edafc5', '#ba5479', '#693359'],
    ['#f5d590', '#c78639', '#764932'],
    ['#adc9f8', '#5277c2', '#2c4277'],
];

// Keep tracks from the same album visually grouped when a cover is unavailable.
function RecordSleeve({ seed }: { seed: string }) {
    let variant = 0;
    for (const letter of seed) variant = (variant * 31 + letter.charCodeAt(0)) >>> 0;
    const [paper, ink, dark] = sleeves[variant % sleeves.length];
    return (
        <svg viewBox="0 0 100 100" className="size-full" fill={paper}>
            <path d="M0 0H100V100H0Z" />
            <g transform={`rotate(${(variant % 4) * 90} 50 50)`}>
                <path d="M0 78 78 0H100V100H0Z" fill={ink} />
                <path d="M24 100 100 24V100Z" fill={dark} opacity=".45" />
                <circle cx="51" cy="53" r="37" fill={dark} opacity=".35" />
                <circle cx="50" cy="50" r="37" fill={dark} />
                <g fill="none" stroke={paper} opacity=".28">
                    <circle cx="50" cy="50" r="33" />
                    <circle cx="50" cy="50" r="28" />
                    <circle cx="50" cy="50" r="23" />
                </g>
                <path d="M50 50 17 36A36 36 0 0 1 36 17ZM50 50 83 64A36 36 0 0 1 64 83Z" fill={paper} opacity=".2" />
                <circle cx="50" cy="50" r="14" />
                <circle cx="50" cy="50" r="4" fill={dark} />
            </g>
        </svg>
    );
}

export default function Artwork({
    source,
    seed = '',
    className,
}: {
    source?: string;
    seed?: string;
    className?: string;
}) {
    const [failed, setFailed] = useState<string>();
    return (
        <span
            aria-hidden="true"
            className={cn(
                'flex size-10 shrink-0 items-center justify-center overflow-hidden rounded-md bg-muted',
                className,
            )}
        >
            {source && failed !== source ? (
                <img
                    src={source}
                    alt=""
                    className="size-full object-cover"
                    loading="lazy"
                    onError={() => setFailed(source)}
                />
            ) : (
                <RecordSleeve seed={seed} />
            )}
        </span>
    );
}
