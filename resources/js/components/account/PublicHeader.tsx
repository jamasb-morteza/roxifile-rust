import { Link } from '@inertiajs/react';
import AppearanceControls from './AppearanceControls';
import BrandMark from './BrandMark';

export default function PublicHeader() {
    return (
        <header className="page-gutter relative z-10 border-b border-border/60 bg-background/85 backdrop-blur-sm">
            <div className="mx-auto flex h-13 max-w-5xl items-center justify-between gap-2">
                <Link
                    href="/"
                    className="inline-flex items-center gap-2 rounded-md text-sm font-semibold tracking-tight hover:opacity-85"
                >
                    <BrandMark className="size-6 shrink-0" />
                    <span>RoxiFile</span>
                </Link>
                <AppearanceControls />
            </div>
        </header>
    );
}
