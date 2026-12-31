import { Head, Link } from '@inertiajs/react';
import { Disc3, ExternalLink, Heart, Music2, Smartphone, Users } from 'lucide-react';
import PublicHeader from '@/components/account/PublicHeader';
import { Badge } from '@/components/ui/badge';
import { buttonVariants } from '@/components/ui/button';
import { useLocale } from '@/lib/ui-preferences';

interface PublicTrack {
    title: string;
    artist: string;
    album: string;
    duration_seconds: number | null;
    copy_authorized: boolean;
}

interface PublicPlaylistData {
    id: string;
    name: string;
    description: string;
    curator_name: string;
    curator_handle?: string | null;
    tags: string[];
    track_count: number;
    total_duration_seconds: number;
    follower_count: number;
    like_count: number;
    allow_guest_playback: boolean;
    subscriber_only?: boolean;
    subscriber_locked?: boolean;
    deep_link_uri: string;
    tracks: PublicTrack[];
}

interface Props {
    playlist: PublicPlaylistData;
    app_download_url: string;
    android_apk_available: boolean;
}

function formatDuration(secs: number | null): string {
    if (!secs || secs <= 0) return '—';
    const m = Math.floor(secs / 60);
    const s = secs % 60;
    return `${m}:${String(s).padStart(2, '0')}`;
}

export default function PublicPlaylistPage({ playlist, app_download_url, android_apk_available }: Props) {
    const locale = useLocale();
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);

    return (
        <div
            className="flex min-h-dvh flex-col bg-background text-foreground"
            lang={locale}
            dir={locale === 'fa' ? 'rtl' : 'ltr'}
        >
            <Head title={`${playlist.name} · RoxiFile`} />
            <PublicHeader />

            <main className="page-gutter mx-auto flex w-full max-w-3xl flex-1 flex-col gap-6 py-8 sm:py-12">
                <section className="space-y-4 rounded-2xl border border-border/80 bg-card p-6 shadow-xs">
                    <div className="flex flex-wrap items-start justify-between gap-4">
                        <div className="flex items-start gap-3">
                            <div className="flex size-12 shrink-0 items-center justify-center rounded-xl bg-emerald-500/10 text-emerald-600 dark:text-emerald-400">
                                <Disc3 className="size-6" aria-hidden="true" />
                            </div>
                            <div className="space-y-1">
                                <h1 className="text-xl font-semibold sm:text-2xl">{playlist.name}</h1>
                                <p className="text-xs text-muted-foreground">
                                    {playlist.curator_handle ? (
                                        <Link href={`/c/${playlist.curator_handle}`} className="hover:underline">
                                            {t(
                                                `Curated by ${playlist.curator_name}`,
                                                `گردآوری‌شده توسط ${playlist.curator_name}`,
                                            )}
                                        </Link>
                                    ) : (
                                        t(
                                            `Curated by ${playlist.curator_name}`,
                                            `گردآوری‌شده توسط ${playlist.curator_name}`,
                                        )
                                    )}{' '}
                                    · {playlist.track_count} {t('tracks', 'قطعه')}
                                </p>
                            </div>
                        </div>
                        <div className="flex items-center gap-3 text-xs text-muted-foreground">
                            <span className="inline-flex items-center gap-1">
                                <Users className="size-3.5" aria-hidden="true" />
                                {playlist.follower_count}
                            </span>
                            <span className="inline-flex items-center gap-1">
                                <Heart className="size-3.5" aria-hidden="true" />
                                {playlist.like_count}
                            </span>
                        </div>
                    </div>

                    {playlist.description && (
                        <p className="text-sm leading-6 text-muted-foreground">{playlist.description}</p>
                    )}

                    {playlist.tags.length > 0 && (
                        <div className="flex flex-wrap gap-1.5">
                            {playlist.tags.map((tag) => (
                                <Badge key={tag} variant="secondary" className="text-[11px]">
                                    #{tag}
                                </Badge>
                            ))}
                        </div>
                    )}

                    <div className="flex flex-wrap gap-2 pt-1">
                        <a href={playlist.deep_link_uri} className={buttonVariants({ size: 'sm' })}>
                            <ExternalLink aria-hidden="true" />
                            {t('Open in RoxiFile App', 'باز کردن در اپ RoxiFile')}
                        </a>
                        <Link href={app_download_url} className={buttonVariants({ size: 'sm', variant: 'outline' })}>
                            <Smartphone aria-hidden="true" />
                            {android_apk_available
                                ? t('Download Android APK', 'دانلود مستقیم APK اندروید')
                                : t('Get the App', 'دریافت اپ')}
                        </Link>
                    </div>
                </section>

                <section className="overflow-hidden rounded-2xl border border-border/80 bg-card shadow-xs">
                    <div className="border-b border-border/70 px-4 py-3 text-xs font-medium text-muted-foreground">
                        {t(
                            'Track preview (ROXIF001 protected tracks are never exposed)',
                            'پیش‌نمایش قطعات (موارد محافظت‌شده ROXIF001 هرگز نمایش داده نمی‌شوند)',
                        )}
                    </div>
                    {playlist.subscriber_locked ? (
                        <div className="space-y-3 p-6 text-center">
                            <p className="text-sm font-medium">
                                {t(
                                    'This playlist is reserved for curator subscribers.',
                                    'این پلی‌لیست ویژه مشترکین کیوریتور است.',
                                )}
                            </p>
                            {playlist.curator_handle && (
                                <Link href={`/c/${playlist.curator_handle}`} className={buttonVariants({ size: 'sm' })}>
                                    {t('View curator profile', 'مشاهده پروفایل کیوریتور')}
                                </Link>
                            )}
                        </div>
                    ) : playlist.tracks.length === 0 ? (
                        <p className="p-6 text-center text-sm text-muted-foreground">
                            {t('No public tracks listed yet.', 'هنوز قطعهٔ عمومی در این پلی‌لیست وجود ندارد.')}
                        </p>
                    ) : (
                        <ul className="divide-y divide-border/60">
                            {playlist.tracks.map((track, idx) => (
                                <li
                                    key={`${idx}-${track.title}`}
                                    className="flex items-center justify-between gap-3 px-4 py-3"
                                >
                                    <div className="flex min-w-0 items-center gap-3">
                                        <span className="w-5 text-center text-xs text-muted-foreground tabular-nums">
                                            {idx + 1}
                                        </span>
                                        <Music2 className="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
                                        <div className="min-w-0">
                                            <p className="truncate text-sm font-medium">{track.title}</p>
                                            <p className="truncate text-xs text-muted-foreground">
                                                {[track.artist, track.album].filter(Boolean).join(' · ') || '—'}
                                            </p>
                                        </div>
                                    </div>
                                    <div className="flex shrink-0 items-center gap-2">
                                        {track.copy_authorized && (
                                            <Badge variant="outline" className="text-[10px]">
                                                {t('Copy OK', 'قابل کپی')}
                                            </Badge>
                                        )}
                                        <span dir="ltr" className="text-xs text-muted-foreground tabular-nums">
                                            {formatDuration(track.duration_seconds)}
                                        </span>
                                    </div>
                                </li>
                            ))}
                        </ul>
                    )}
                </section>
            </main>
        </div>
    );
}
