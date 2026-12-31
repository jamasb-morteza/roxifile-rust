import { Link, usePage } from '@inertiajs/react';
import { ArrowUpRight, LogIn } from 'lucide-react';
import { buttonVariants } from '@/components/ui/button';
import { useLocale } from '../../lib/ui-preferences';
import AppearanceControls from './AppearanceControls';
import BrandMark from './BrandMark';

export default function PublicHeader({ sketch = false }: { sketch?: boolean } = {}) {
    const locale = useLocale();
    const page = usePage<{ profileName?: string | null }>();
    const profileName = page.props?.profileName;
    const isLoginPage = page.url.startsWith('/login');

    return (
        <header
            className={
                sketch
                    ? 'pencil-header page-gutter relative z-10 backdrop-blur-xs'
                    : 'page-gutter relative z-10 border-b border-border/60 bg-background/85 backdrop-blur-sm'
            }
        >
            <div className="mx-auto flex h-14 max-w-6xl items-center justify-between gap-2">
                <div className="flex min-w-0 items-center gap-3 sm:gap-5">
                    <Link
                        href="/"
                        className="inline-flex shrink-0 items-center gap-2 rounded-md text-sm font-semibold tracking-tight hover:opacity-85"
                    >
                        <BrandMark className="size-6 shrink-0" />
                        <span>RoxiFile</span>
                    </Link>
                    <Link
                        href="/app"
                        className={
                            sketch
                                ? 'hidden text-xs font-medium text-[var(--sketch-muted)] transition-colors hover:text-[var(--sketch-ink)] sm:inline-flex'
                                : 'hidden text-xs font-medium text-muted-foreground transition-colors hover:text-foreground sm:inline-flex'
                        }
                    >
                        {locale === 'fa' ? 'اپلیکیشن' : 'App'}
                    </Link>
                    <Link
                        href="/privacy"
                        className={
                            sketch
                                ? 'hidden text-xs font-medium text-[var(--sketch-muted)] transition-colors hover:text-[var(--sketch-ink)] sm:inline-flex'
                                : 'hidden text-xs font-medium text-muted-foreground transition-colors hover:text-foreground sm:inline-flex'
                        }
                    >
                        {locale === 'fa' ? 'امنیت و حریم خصوصی' : 'Privacy'}
                    </Link>
                </div>
                <div className="flex shrink-0 items-center gap-1.5 sm:gap-2">
                    <AppearanceControls />
                    {profileName ? (
                        <Link
                            href="/files"
                            className={buttonVariants({
                                size: 'sm',
                                className: sketch
                                    ? 'pencil-btn-login h-8.5 gap-1.5 bg-transparent px-3 text-xs font-bold hover:bg-transparent'
                                    : 'sketch-btn-primary h-8.5 gap-1.5 px-3 text-xs font-semibold',
                            })}
                        >
                            <span>{locale === 'fa' ? 'فضای کاری' : 'Workspace'}</span>
                            <ArrowUpRight className="size-3.5 rtl:-rotate-90" aria-hidden="true" />
                        </Link>
                    ) : !isLoginPage ? (
                        <Link
                            href="/login"
                            className={buttonVariants({
                                size: 'sm',
                                className: sketch
                                    ? 'pencil-btn-login h-8.5 gap-1.5 bg-transparent px-3.5 text-xs font-bold hover:bg-transparent'
                                    : 'sketch-btn-primary h-8.5 gap-1.5 px-3.5 text-xs font-bold',
                            })}
                        >
                            <LogIn className="size-3.5 rtl:rotate-180" aria-hidden="true" />
                            <span>{locale === 'fa' ? 'ورود' : 'Sign in'}</span>
                        </Link>
                    ) : null}
                </div>
            </div>
        </header>
    );
}
