import { useId } from 'react';

export default function BrandMark({ className = 'size-5' }: { className?: string }) {
    const uid = useId().replaceAll(':', '');
    const bgId = `${uid}-bg`;
    const folderId = `${uid}-folder`;
    const accentId = `${uid}-accent`;

    return (
        <svg
            viewBox="0 0 64 64"
            fill="none"
            aria-hidden="true"
            className={className}
            xmlns="http://www.w3.org/2000/svg"
        >
            <defs>
                <linearGradient id={bgId} x1="6" y1="4" x2="58" y2="60" gradientUnits="userSpaceOnUse">
                    <stop offset="0%" stopColor="#0f172a" />
                    <stop offset="52%" stopColor="#1d4ed8" />
                    <stop offset="100%" stopColor="#06b6d4" />
                </linearGradient>
                <linearGradient id={accentId} x1="25" y1="27" x2="43" y2="45" gradientUnits="userSpaceOnUse">
                    <stop offset="0%" stopColor="#34d399" />
                    <stop offset="100%" stopColor="#22d3ee" />
                </linearGradient>
                <linearGradient id={folderId} x1="16" y1="18" x2="48" y2="48" gradientUnits="userSpaceOnUse">
                    <stop offset="0%" stopColor="#ffffff" />
                    <stop offset="100%" stopColor="#e0f2fe" />
                </linearGradient>
            </defs>
            <rect x="2" y="2" width="60" height="60" rx="16" fill={`url(#${bgId})`} />
            <rect
                x="2.75"
                y="2.75"
                width="58.5"
                height="58.5"
                rx="15.25"
                stroke="#ffffff"
                strokeOpacity="0.22"
                strokeWidth="1.5"
            />
            <path
                d="M18 20.5C18 18.015 20.015 16 22.5 16H28.8C30.08 16 31.3 16.54 32.16 17.48L34.3 19.8H44C46.485 19.8 48.5 21.815 48.5 24.3V26.2H18V20.5Z"
                fill="#bae6fd"
                fillOpacity="0.45"
            />
            <path
                d="M14.5 23.5C14.5 20.739 16.739 18.5 19.5 18.5H27.1C28.48 18.5 29.8 19.07 30.74 20.08L32.8 22.3C33.18 22.71 33.71 22.95 34.27 22.95H44.5C47.261 22.95 49.5 25.189 49.5 27.95V42C49.5 44.761 47.261 47 44.5 47H19.5C16.739 47 14.5 44.761 14.5 42V23.5Z"
                fill={`url(#${folderId})`}
            />
            <path
                d="M24.2 35.6L32 27.6L39.8 35.6"
                stroke={`url(#${accentId})`}
                strokeWidth="4"
                strokeLinecap="round"
                strokeLinejoin="round"
            />
            <path d="M32 28.8V41.2" stroke={`url(#${accentId})`} strokeWidth="4" strokeLinecap="round" />
            <circle cx="44" cy="27.8" r="2.3" fill="#10b981" />
        </svg>
    );
}
