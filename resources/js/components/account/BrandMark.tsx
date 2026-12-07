export default function BrandMark({ className = 'size-5' }: { className?: string }) {
    return (
        <svg
            viewBox="0 0 24 24"
            fill="none"
            aria-hidden="true"
            className={className}
            xmlns="http://www.w3.org/2000/svg"
        >
            <rect x="2.5" y="2.5" width="19" height="19" rx="5.5" className="fill-primary" />
            <path
                d="M7.5 9.25C7.5 8.56 8.06 8 8.75 8H11.1c.34 0 .66.14.9.38l.85.87c.24.24.56.38.9.38h1.5c.69 0 1.25.56 1.25 1.25v3.87c0 .69-.56 1.25-1.25 1.25h-6.5c-.69 0-1.25-.56-1.25-1.25V9.25Z"
                className="fill-primary-foreground"
            />
            <path d="M9.5 12.75h5" strokeWidth="1.4" strokeLinecap="round" className="stroke-primary" />
        </svg>
    );
}
