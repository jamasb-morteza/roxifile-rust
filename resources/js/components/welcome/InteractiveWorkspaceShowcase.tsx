import {
    CheckCircle2,
    Cloud,
    FileCode2,
    Film,
    Folder,
    HardDrive,
    Image as ImageIcon,
    LayoutGrid,
    List,
    Lock,
    Music,
    Pause,
    Play,
    Search,
    Send,
    Smartphone,
    Sparkles,
    UploadCloud,
} from 'lucide-react';
import { useEffect, useState } from 'react';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Skeleton } from '@/components/ui/skeleton';
import { useLocale } from '@/lib/ui-preferences';
import { cn } from '@/lib/utils';

type ShowcaseTab = 'files' | 'music' | 'gallery' | 'mesh';
type FilesViewMode = 'grid' | 'list';
type GalleryFilter = 'all' | 'photo' | 'video';
type MeshNodeId = 'device' | 'telegram' | 's3' | 'mobile';

const FILE_SKELETON_ITEMS = [
    { id: 'f1', kind: 'folder', wTitle: 'w-24', wSub: 'w-14', chunks: 4, tone: 'amber' },
    { id: 'f2', kind: 'folder', wTitle: 'w-28', wSub: 'w-16', chunks: 6, tone: 'sky' },
    { id: 'f3', kind: 'doc', wTitle: 'w-20', wSub: 'w-12', chunks: 3, tone: 'emerald' },
    { id: 'f4', kind: 'media', wTitle: 'w-24', wSub: 'w-14', chunks: 5, tone: 'indigo' },
    { id: 'f5', kind: 'code', wTitle: 'w-22', wSub: 'w-10', chunks: 2, tone: 'violet' },
    { id: 'f6', kind: 'doc', wTitle: 'w-28', wSub: 'w-16', chunks: 7, tone: 'primary' },
] as const;

const GALLERY_SKELETON_TILES: ReadonlyArray<{
    id: string;
    type: 'photo' | 'video';
    aspect: string;
    accent: string;
}> = [
    { id: 'g1', type: 'photo', aspect: 'aspect-[4/3]', accent: 'from-sky-500/20 to-indigo-500/10' },
    { id: 'g2', type: 'video', aspect: 'aspect-[4/3]', accent: 'from-emerald-500/20 to-teal-500/10' },
    { id: 'g3', type: 'photo', aspect: 'aspect-[4/3]', accent: 'from-amber-500/20 to-orange-500/10' },
    { id: 'g4', type: 'photo', aspect: 'aspect-[4/3]', accent: 'from-violet-500/20 to-fuchsia-500/10' },
    { id: 'g5', type: 'video', aspect: 'aspect-[4/3]', accent: 'from-cyan-500/20 to-sky-500/10' },
    { id: 'g6', type: 'photo', aspect: 'aspect-[4/3]', accent: 'from-rose-500/20 to-pink-500/10' },
];

const MUSIC_SKELETON_TRACKS = [
    { id: 'm1', wTitle: 'w-32', wArtist: 'w-20', bars: [45, 85, 60, 95, 50] },
    { id: 'm2', wTitle: 'w-28', wArtist: 'w-16', bars: [70, 40, 90, 55, 75] },
    { id: 'm3', wTitle: 'w-36', wArtist: 'w-24', bars: [55, 95, 45, 80, 65] },
] as const;

export function InteractiveWorkspaceShowcase() {
    const locale = useLocale();
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);

    const [activeTab, setActiveTab] = useState<ShowcaseTab>('files');
    const [filesView, setFilesView] = useState<FilesViewMode>('grid');
    const [selectedFileId, setSelectedFileId] = useState<string>('f1');
    const [uploadStep, setUploadStep] = useState<0 | 1 | 2 | 3>(0);

    const [isPlaying, setIsPlaying] = useState(true);
    const [selectedTrackId, setSelectedTrackId] = useState<string>('m1');
    const [trackProgress, setTrackProgress] = useState(38);

    const [galleryFilter, setGalleryFilter] = useState<GalleryFilter>('all');
    const [selectedTileId, setSelectedTileId] = useState<string>('g1');

    const [selectedNode, setSelectedNode] = useState<MeshNodeId>('telegram');

    useEffect(() => {
        if (uploadStep === 0 || uploadStep === 3) return;
        const timer = window.setTimeout(() => {
            setUploadStep((prev) => (prev < 3 ? ((prev + 1) as 0 | 1 | 2 | 3) : 3));
        }, 700);
        return () => window.clearTimeout(timer);
    }, [uploadStep]);

    useEffect(() => {
        if (uploadStep !== 3) return;
        const timer = window.setTimeout(() => {
            setUploadStep(0);
        }, 1800);
        return () => window.clearTimeout(timer);
    }, [uploadStep]);

    useEffect(() => {
        if (activeTab !== 'music' || !isPlaying) return;
        const interval = window.setInterval(() => {
            setTrackProgress((prev) => (prev >= 100 ? 12 : prev + 2));
        }, 250);
        return () => window.clearInterval(interval);
    }, [activeTab, isPlaying]);

    const selectedFile = FILE_SKELETON_ITEMS.find((item) => item.id === selectedFileId) ?? FILE_SKELETON_ITEMS[0];
    const visibleTiles = GALLERY_SKELETON_TILES.filter(
        (tile) => galleryFilter === 'all' || tile.type === galleryFilter,
    );

    const tabs: ReadonlyArray<{ id: ShowcaseTab; label: string; icon: typeof Folder }> = [
        { id: 'files', label: t('Files', 'فایل‌ها'), icon: Folder },
        { id: 'music', label: t('Music', 'موزیک'), icon: Music },
        { id: 'gallery', label: t('Gallery', 'گالری'), icon: ImageIcon },
        { id: 'mesh', label: t('Mesh', 'شبکه'), icon: Cloud },
    ];

    const meshNodes: ReadonlyArray<{
        id: MeshNodeId;
        label: string;
        sub: string;
        icon: typeof HardDrive;
        tone: string;
    }> = [
        {
            id: 'device',
            label: t('Local Vault', 'دستگاه اصلی'),
            sub: t('E2EE Chunk Buffer', 'بافر رمزنگاری‌شده'),
            icon: HardDrive,
            tone: 'border-amber-500/35 bg-amber-500/10 text-amber-600 dark:text-amber-300',
        },
        {
            id: 'telegram',
            label: t('Telegram MTProto', 'تلگرام MTProto'),
            sub: t('Encrypted Channel Mirror', 'کانال خصوصی رمزنگاری‌شده'),
            icon: Send,
            tone: 'border-sky-500/35 bg-sky-500/10 text-sky-600 dark:text-sky-300',
        },
        {
            id: 's3',
            label: t('Object Storage / S3', 'فضای ابری S3'),
            sub: t('Verified Replica Pool', 'نسخه پشتیبان همگام'),
            icon: Cloud,
            tone: 'border-emerald-500/35 bg-emerald-500/10 text-emerald-600 dark:text-emerald-300',
        },
        {
            id: 'mobile',
            label: t('Paired Mobile', 'موبایل جفت‌شده'),
            sub: t('P2P WebRTC Sync', 'همگام‌سازی مستقیم P2P'),
            icon: Smartphone,
            tone: 'border-violet-500/35 bg-violet-500/10 text-violet-600 dark:text-violet-300',
        },
    ];

    const activeNodeMeta = meshNodes.find((n) => n.id === selectedNode) ?? meshNodes[1];

    return (
        <div className="relative overflow-hidden rounded-3xl border border-border/80 bg-card/90 shadow-2xl ring-1 ring-primary/10 backdrop-blur-md">
            {/* Subtle top glass bar */}
            <div className="flex flex-wrap items-center justify-between gap-3 border-b border-border/70 bg-muted/35 px-4 py-2.5">
                <div className="flex items-center gap-2">
                    <span className="flex items-center gap-1.5" aria-hidden="true">
                        <span className="size-2.5 rounded-full bg-rose-400/75" />
                        <span className="size-2.5 rounded-full bg-amber-400/75" />
                        <span className="size-2.5 rounded-full bg-emerald-400/75" />
                    </span>
                    <span className="ms-1 hidden items-center gap-1.5 rounded-lg border border-border/70 bg-background/80 px-2.5 py-1 text-[11px] font-medium text-muted-foreground sm:inline-flex">
                        <Search className="size-3" aria-hidden="true" />
                        <span className="inline-block h-2 w-16 rounded-full bg-muted-foreground/20" />
                        <kbd className="rounded bg-muted px-1 py-0.2 font-mono text-[10px]">Ctrl+K</kbd>
                    </span>
                </div>

                {/* Interactive Segmented Control */}
                <div
                    role="tablist"
                    aria-label={t('Interactive workspace preview', 'پیش‌نمایش تعاملی فضای کاری')}
                    className="inline-flex items-center gap-1 rounded-xl border border-border/70 bg-background/85 p-1 shadow-2xs"
                >
                    {tabs.map((tab) => {
                        const Icon = tab.icon;
                        const active = activeTab === tab.id;
                        return (
                            <button
                                key={tab.id}
                                type="button"
                                role="tab"
                                aria-selected={active}
                                onClick={() => setActiveTab(tab.id)}
                                className={cn(
                                    'inline-flex cursor-pointer items-center gap-1.5 rounded-lg px-2.5 py-1 text-xs font-medium transition-all',
                                    active
                                        ? 'bg-primary text-primary-foreground shadow-xs'
                                        : 'text-muted-foreground hover:bg-muted/70 hover:text-foreground',
                                )}
                            >
                                <Icon className="size-3.5" aria-hidden="true" />
                                <span>{tab.label}</span>
                            </button>
                        );
                    })}
                </div>

                <Badge
                    variant="outline"
                    className="hidden gap-1 border-emerald-500/30 bg-emerald-500/10 text-[11px] text-emerald-700 dark:text-emerald-300 md:inline-flex"
                >
                    <Sparkles className="size-3" aria-hidden="true" />
                    {t('Interactive Wireframe', 'نمای تعاملی')}
                </Badge>
            </div>

            {/* Body: Mini Skeleton Sidebar + Active Interactive Workspace Canvas */}
            <div className="grid min-h-[340px] md:grid-cols-[170px_1fr]">
                {/* Left Sidebar Skeleton */}
                <aside
                    aria-hidden="true"
                    className="hidden flex-col justify-between border-e border-border/60 bg-muted/20 p-3.5 md:flex"
                >
                    <div className="space-y-3">
                        <div className="flex items-center gap-2 px-1">
                            <Skeleton className="size-5 rounded-md" />
                            <Skeleton className="h-3 w-16 rounded-full" />
                        </div>
                        <div className="space-y-1.5 pt-2">
                            {tabs.map((tab) => (
                                <button
                                    key={tab.id}
                                    type="button"
                                    tabIndex={-1}
                                    onClick={() => setActiveTab(tab.id)}
                                    className={cn(
                                        'flex w-full items-center gap-2 rounded-lg px-2 py-1.5 transition-colors',
                                        activeTab === tab.id ? 'bg-primary/12' : 'opacity-70 hover:opacity-100',
                                    )}
                                >
                                    <span
                                        className={cn(
                                            'size-2 rounded-full',
                                            activeTab === tab.id ? 'bg-primary' : 'bg-muted-foreground/35',
                                        )}
                                    />
                                    <Skeleton
                                        className={cn('h-2.5 rounded-full', activeTab === tab.id ? 'w-20' : 'w-16')}
                                    />
                                </button>
                            ))}
                        </div>
                    </div>

                    {/* Storage Meter Wireframe */}
                    <div className="space-y-2 rounded-xl border border-border/60 bg-background/70 p-2.5">
                        <div className="flex items-center justify-between">
                            <Skeleton className="h-2 w-12 rounded-full" />
                            <Skeleton className="h-2 w-6 rounded-full" />
                        </div>
                        <div className="h-1.5 w-full overflow-hidden rounded-full bg-muted">
                            <div className="h-full w-2/3 rounded-full bg-gradient-to-r from-primary to-cyan-400 transition-all duration-500" />
                        </div>
                        <div className="flex items-center gap-1.5 pt-0.5">
                            <Skeleton className="size-4 rounded-full" />
                            <Skeleton className="h-2 w-16 rounded-full" />
                        </div>
                    </div>
                </aside>

                {/* Main Interactive Skeleton Viewport */}
                <div className="relative flex flex-col justify-between p-4 sm:p-5">
                    {activeTab === 'files' && (
                        <div className="space-y-4">
                            <div className="flex flex-wrap items-center justify-between gap-2">
                                <div className="flex items-center gap-2">
                                    <Skeleton className="h-3.5 w-24 rounded-full" />
                                    <Badge variant="secondary" className="text-[11px]">
                                        <Lock className="me-1 size-3 text-emerald-500" aria-hidden="true" />
                                        {t('Vault Active', 'گاوصندوق فعال')}
                                    </Badge>
                                </div>
                                <div className="flex items-center gap-1.5">
                                    <Button
                                        type="button"
                                        size="sm"
                                        variant={uploadStep > 0 ? 'secondary' : 'outline'}
                                        onClick={() => setUploadStep(uploadStep === 0 ? 1 : 0)}
                                        className="h-7 rounded-lg px-2.5 text-xs"
                                    >
                                        <UploadCloud className="size-3.5 text-primary" aria-hidden="true" />
                                        {uploadStep === 0
                                            ? t('Simulate upload', 'شبیه‌سازی آپلود')
                                            : uploadStep === 1
                                              ? t('Encrypting…', 'رمزنگاری…')
                                              : uploadStep === 2
                                                ? t('Syncing…', 'ارسال امن…')
                                                : t('Synced ✓', 'تکمیل شد ✓')}
                                    </Button>
                                    <div className="inline-flex rounded-lg border border-border/70 bg-background/70 p-0.5">
                                        <button
                                            type="button"
                                            aria-label={t('Grid view', 'نمای شبکه‌ای')}
                                            onClick={() => setFilesView('grid')}
                                            className={cn(
                                                'cursor-pointer rounded-md p-1 transition-colors',
                                                filesView === 'grid'
                                                    ? 'bg-primary text-primary-foreground'
                                                    : 'text-muted-foreground hover:text-foreground',
                                            )}
                                        >
                                            <LayoutGrid className="size-3.5" />
                                        </button>
                                        <button
                                            type="button"
                                            aria-label={t('List view', 'نمای لیستی')}
                                            onClick={() => setFilesView('list')}
                                            className={cn(
                                                'cursor-pointer rounded-md p-1 transition-colors',
                                                filesView === 'list'
                                                    ? 'bg-primary text-primary-foreground'
                                                    : 'text-muted-foreground hover:text-foreground',
                                            )}
                                        >
                                            <List className="size-3.5" />
                                        </button>
                                    </div>
                                </div>
                            </div>

                            {uploadStep > 0 && (
                                <div className="space-y-1.5 rounded-xl border border-primary/25 bg-primary/[0.05] px-3 py-2">
                                    <div className="flex items-center justify-between text-[11px] font-medium">
                                        <span className="inline-flex items-center gap-1.5">
                                            {uploadStep === 3 ? (
                                                <CheckCircle2
                                                    className="size-3.5 text-emerald-500"
                                                    aria-hidden="true"
                                                />
                                            ) : (
                                                <Lock
                                                    className="size-3.5 animate-pulse text-primary"
                                                    aria-hidden="true"
                                                />
                                            )}
                                            {uploadStep === 1
                                                ? t(
                                                      'Step 1/3 · Client-side zero-knowledge encryption',
                                                      'گام ۱ از ۳ · رمزنگاری سمت کلاینت',
                                                  )
                                                : uploadStep === 2
                                                  ? t(
                                                        'Step 2/3 · Chunking across Telegram & S3',
                                                        'گام ۲ از ۳ · تکه‌بندی روی تلگرام و S3',
                                                    )
                                                  : t(
                                                        'Step 3/3 · Verified digest persisted',
                                                        'گام ۳ از ۳ · با موفقیت ذخیره و تأیید شد',
                                                    )}
                                        </span>
                                        <span className="tabular-nums text-muted-foreground">
                                            {uploadStep === 1 ? '34%' : uploadStep === 2 ? '78%' : '100%'}
                                        </span>
                                    </div>
                                    <div className="h-1.5 w-full overflow-hidden rounded-full bg-muted">
                                        <div
                                            className={cn(
                                                'h-full rounded-full transition-all duration-500',
                                                uploadStep === 3
                                                    ? 'w-full bg-emerald-500'
                                                    : uploadStep === 2
                                                      ? 'w-4/5 bg-primary'
                                                      : 'w-1/3 bg-primary',
                                            )}
                                        />
                                    </div>
                                </div>
                            )}

                            <div className="grid gap-3 lg:grid-cols-[1fr_185px]">
                                {/* Skeleton Grid or List */}
                                <div
                                    className={cn(
                                        filesView === 'grid'
                                            ? 'grid grid-cols-2 gap-2.5 sm:grid-cols-3'
                                            : 'flex flex-col gap-2',
                                    )}
                                >
                                    {FILE_SKELETON_ITEMS.map((item) => {
                                        const selected = item.id === selectedFileId;
                                        const ItemIcon =
                                            item.kind === 'folder'
                                                ? Folder
                                                : item.kind === 'media'
                                                  ? ImageIcon
                                                  : FileCode2;
                                        return (
                                            <button
                                                key={item.id}
                                                type="button"
                                                aria-label={t(
                                                    `Preview ${item.kind} ${item.id}`,
                                                    `پیش‌نمایش آیتم ${item.id}`,
                                                )}
                                                aria-pressed={selected}
                                                onClick={() => setSelectedFileId(item.id)}
                                                className={cn(
                                                    'group cursor-pointer rounded-xl border p-2.5 text-start transition-all',
                                                    filesView === 'list' &&
                                                        'flex items-center justify-between gap-3 py-2',
                                                    selected
                                                        ? 'border-primary/50 bg-primary/[0.06] shadow-xs ring-1 ring-primary/20'
                                                        : 'border-border/65 bg-background/65 hover:border-primary/30 hover:bg-background',
                                                )}
                                            >
                                                <div
                                                    className={cn(
                                                        'flex items-center gap-2.5',
                                                        filesView === 'grid' && 'flex-col items-start gap-2',
                                                    )}
                                                >
                                                    <div className="flex size-8 items-center justify-center rounded-lg border border-border/60 bg-muted/60 text-muted-foreground group-hover:text-primary">
                                                        <ItemIcon className="size-4" aria-hidden="true" />
                                                    </div>
                                                    <div className="space-y-1.5">
                                                        <Skeleton className={cn('h-2.5 rounded-full', item.wTitle)} />
                                                        <Skeleton
                                                            className={cn('h-2 rounded-full opacity-70', item.wSub)}
                                                        />
                                                    </div>
                                                </div>
                                                {filesView === 'list' && (
                                                    <Skeleton className="h-2 w-10 rounded-full opacity-60" />
                                                )}
                                            </button>
                                        );
                                    })}
                                </div>

                                {/* Live Skeleton Inspector Drawer */}
                                <div className="flex flex-col justify-between gap-3 rounded-2xl border border-border/70 bg-muted/25 p-3">
                                    <div className="space-y-3">
                                        <div className="flex items-center justify-between">
                                            <span className="text-[11px] font-medium text-muted-foreground">
                                                {t('Inspector', 'جزئیات فایل')}
                                            </span>
                                            <Lock className="size-3.5 text-emerald-500" aria-hidden="true" />
                                        </div>
                                        <div className="flex h-16 items-center justify-center rounded-xl border border-dashed border-border bg-background/75">
                                            <Skeleton className="size-8 rounded-lg" />
                                        </div>
                                        <div className="space-y-2">
                                            <Skeleton className={cn('h-3 rounded-full', selectedFile.wTitle)} />
                                            <Skeleton className="h-2 w-full rounded-full opacity-70" />
                                            <Skeleton className="h-2 w-4/5 rounded-full opacity-60" />
                                        </div>
                                    </div>
                                    <div className="space-y-1.5 border-t border-border/60 pt-2">
                                        <div className="flex items-center justify-between text-[10px] text-muted-foreground">
                                            <span>{t('Encrypted chunks', 'تکه‌های رمزنگاری‌شده')}</span>
                                            <span className="tabular-nums">{selectedFile.chunks}</span>
                                        </div>
                                        <div className="flex gap-1">
                                            {Array.from({ length: 6 }).map((_, idx) => (
                                                <span
                                                    key={idx}
                                                    className={cn(
                                                        'h-1.5 flex-1 rounded-full transition-colors',
                                                        idx < selectedFile.chunks ? 'bg-emerald-500/80' : 'bg-muted',
                                                    )}
                                                />
                                            ))}
                                        </div>
                                    </div>
                                </div>
                            </div>
                        </div>
                    )}

                    {activeTab === 'music' && (
                        <div className="space-y-4">
                            <div className="flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-border/70 bg-muted/25 p-3.5">
                                <div className="flex items-center gap-3">
                                    <div className="relative flex size-14 shrink-0 items-center justify-center overflow-hidden rounded-xl border border-primary/25 bg-gradient-to-br from-primary/20 via-indigo-500/15 to-cyan-500/20">
                                        <Music className="size-6 text-primary" aria-hidden="true" />
                                    </div>
                                    <div className="space-y-2">
                                        <Skeleton className="h-3.5 w-32 rounded-full" />
                                        <Skeleton className="h-2.5 w-20 rounded-full opacity-75" />
                                        <div className="flex h-4 items-end gap-1" aria-hidden="true">
                                            {[1, 2, 3, 4, 5, 6].map((bar) => (
                                                <span
                                                    key={bar}
                                                    className={cn(
                                                        'w-1 rounded-full bg-primary/80 transition-all',
                                                        isPlaying ? 'welcome-eq-bar' : 'h-1.5 opacity-40',
                                                    )}
                                                    style={{ animationDelay: `${bar * 110}ms` }}
                                                />
                                            ))}
                                        </div>
                                    </div>
                                </div>
                                <Button
                                    type="button"
                                    size="sm"
                                    onClick={() => setIsPlaying((prev) => !prev)}
                                    className="rounded-xl"
                                >
                                    {isPlaying ? (
                                        <>
                                            <Pause className="size-3.5" aria-hidden="true" />
                                            {t('Pause', 'توقف')}
                                        </>
                                    ) : (
                                        <>
                                            <Play className="size-3.5" aria-hidden="true" />
                                            {t('Play preview', 'پخش نمونه')}
                                        </>
                                    )}
                                </Button>
                            </div>

                            <div className="space-y-2">
                                {MUSIC_SKELETON_TRACKS.map((track, idx) => {
                                    const active = track.id === selectedTrackId;
                                    return (
                                        <button
                                            key={track.id}
                                            type="button"
                                            aria-label={t(`Preview track ${idx + 1}`, `پیش‌نمایش قطعه ${idx + 1}`)}
                                            aria-pressed={active}
                                            onClick={() => {
                                                setSelectedTrackId(track.id);
                                                setIsPlaying(true);
                                            }}
                                            className={cn(
                                                'flex w-full cursor-pointer items-center justify-between gap-3 rounded-xl border px-3 py-2.5 transition-all',
                                                active
                                                    ? 'border-primary/45 bg-primary/[0.06] shadow-2xs'
                                                    : 'border-border/65 bg-background/65 hover:border-primary/30',
                                            )}
                                        >
                                            <div className="flex items-center gap-3">
                                                <span className="w-4 text-center font-mono text-xs text-muted-foreground">
                                                    {idx + 1}
                                                </span>
                                                <div className="space-y-1.5">
                                                    <Skeleton className={cn('h-2.5 rounded-full', track.wTitle)} />
                                                    <Skeleton
                                                        className={cn('h-2 rounded-full opacity-70', track.wArtist)}
                                                    />
                                                </div>
                                            </div>
                                            <div className="flex items-center gap-2">
                                                <div className="hidden items-end gap-0.5 sm:flex" aria-hidden="true">
                                                    {track.bars.map((pct, bIdx) => (
                                                        <span
                                                            key={bIdx}
                                                            className={cn(
                                                                'w-1 rounded-full',
                                                                active ? 'bg-primary' : 'bg-muted-foreground/30',
                                                            )}
                                                            style={{ height: `${Math.max(5, Math.round(pct / 6))}px` }}
                                                        />
                                                    ))}
                                                </div>
                                                <Skeleton className="h-2 w-8 rounded-full opacity-60" />
                                            </div>
                                        </button>
                                    );
                                })}
                            </div>

                            {/* Live Skeleton Scrub Bar */}
                            <div className="space-y-1.5 rounded-xl border border-border/60 bg-background/80 px-3 py-2">
                                <div className="flex items-center justify-between text-[11px] text-muted-foreground">
                                    <span>
                                        {isPlaying
                                            ? t('Streaming encrypted audio…', 'در حال استریم رمزنگاری‌شده…')
                                            : t('Paused', 'متوقف‌شده')}
                                    </span>
                                    <span className="tabular-nums">{trackProgress}%</span>
                                </div>
                                <div className="h-1.5 w-full overflow-hidden rounded-full bg-muted">
                                    <div
                                        className="h-full rounded-full bg-gradient-to-r from-primary to-cyan-400 transition-all duration-200"
                                        style={{ width: `${trackProgress}%` }}
                                    />
                                </div>
                            </div>
                        </div>
                    )}

                    {activeTab === 'gallery' && (
                        <div className="space-y-4">
                            <div className="flex flex-wrap items-center justify-between gap-2">
                                <div className="inline-flex items-center gap-1 rounded-xl border border-border/70 bg-background/70 p-1">
                                    {(
                                        [
                                            ['all', t('All media', 'همه')],
                                            ['photo', t('Photos', 'تصاویر')],
                                            ['video', t('Videos', 'ویدیو')],
                                        ] as const
                                    ).map(([key, label]) => (
                                        <button
                                            key={key}
                                            type="button"
                                            onClick={() => setGalleryFilter(key)}
                                            className={cn(
                                                'cursor-pointer rounded-lg px-2.5 py-1 text-xs font-medium transition-colors',
                                                galleryFilter === key
                                                    ? 'bg-primary text-primary-foreground'
                                                    : 'text-muted-foreground hover:text-foreground',
                                            )}
                                        >
                                            {label}
                                        </button>
                                    ))}
                                </div>
                                <Skeleton className="h-2.5 w-20 rounded-full" />
                            </div>

                            {/* Wireframe Image/Video Skeleton Tiles (No real product photos) */}
                            <div className="grid grid-cols-2 gap-2.5 sm:grid-cols-3">
                                {visibleTiles.map((tile) => {
                                    const active = tile.id === selectedTileId;
                                    return (
                                        <button
                                            key={tile.id}
                                            type="button"
                                            aria-label={t(
                                                `Preview ${tile.type} ${tile.id}`,
                                                `پیش‌نمایش رسانه ${tile.id}`,
                                            )}
                                            aria-pressed={active}
                                            onClick={() => setSelectedTileId(tile.id)}
                                            className={cn(
                                                'group relative flex cursor-pointer flex-col justify-between overflow-hidden rounded-xl border p-2.5 transition-all',
                                                tile.aspect,
                                                `bg-gradient-to-br ${tile.accent}`,
                                                active
                                                    ? 'border-primary ring-2 ring-primary/25'
                                                    : 'border-border/70 hover:border-primary/40',
                                            )}
                                        >
                                            <div className="flex w-full items-center justify-between">
                                                <Skeleton className="h-2 w-10 rounded-full" />
                                                <span className="flex size-5 items-center justify-center rounded-md bg-background/75 text-muted-foreground">
                                                    {tile.type === 'video' ? (
                                                        <Film className="size-3" aria-hidden="true" />
                                                    ) : (
                                                        <ImageIcon className="size-3" aria-hidden="true" />
                                                    )}
                                                </span>
                                            </div>
                                            {/* Wireframe geometric mountain/sun placeholder */}
                                            <svg
                                                viewBox="0 0 120 56"
                                                fill="none"
                                                aria-hidden="true"
                                                className="my-auto w-full opacity-55 transition-transform duration-300 group-hover:scale-[1.03]"
                                            >
                                                <circle cx="28" cy="18" r="7" className="fill-foreground/15" />
                                                <path
                                                    d="M8 50L38 24L58 40L78 20L112 50H8Z"
                                                    className="fill-foreground/12 stroke-foreground/20"
                                                    strokeWidth="1.5"
                                                    strokeLinejoin="round"
                                                />
                                            </svg>
                                            <div className="flex w-full items-center gap-1.5">
                                                <Skeleton className="h-2 w-14 rounded-full" />
                                                <Skeleton className="ms-auto h-2 w-6 rounded-full opacity-70" />
                                            </div>
                                        </button>
                                    );
                                })}
                            </div>
                        </div>
                    )}

                    {activeTab === 'mesh' && (
                        <div className="space-y-4">
                            <div className="flex flex-wrap items-center justify-between gap-2">
                                <span className="text-xs font-medium text-muted-foreground">
                                    {t(
                                        'Click any storage node to inspect its encrypted sync path',
                                        'روی هر گره کلیک کنید تا مسیر همگام‌سازی رمزنگاری‌شده نمایش داده شود',
                                    )}
                                </span>
                                <Badge variant="outline" className="text-[11px]">
                                    <span className="me-1.5 size-1.5 rounded-full bg-emerald-500" />
                                    {t('Multi-provider routing', 'مسیریابی چندارائه‌دهنده')}
                                </Badge>
                            </div>

                            <div className="relative grid grid-cols-2 gap-3 sm:grid-cols-4">
                                {meshNodes.map((node) => {
                                    const Icon = node.icon;
                                    const selected = node.id === selectedNode;
                                    return (
                                        <button
                                            key={node.id}
                                            type="button"
                                            onClick={() => setSelectedNode(node.id)}
                                            className={cn(
                                                'flex cursor-pointer flex-col items-start gap-2.5 rounded-2xl border p-3 text-start transition-all',
                                                selected
                                                    ? 'border-primary bg-primary/[0.06] shadow-sm ring-1 ring-primary/25'
                                                    : 'border-border/70 bg-background/70 hover:border-primary/35',
                                            )}
                                        >
                                            <div
                                                className={cn(
                                                    'flex size-9 items-center justify-center rounded-xl border',
                                                    node.tone,
                                                )}
                                            >
                                                <Icon className="size-4" aria-hidden="true" />
                                            </div>
                                            <div className="w-full space-y-1.5">
                                                <p className="text-xs font-semibold">{node.label}</p>
                                                <Skeleton className="h-2 w-full rounded-full opacity-75" />
                                                <Skeleton className="h-2 w-2/3 rounded-full opacity-55" />
                                            </div>
                                        </button>
                                    );
                                })}
                            </div>

                            {/* Animated Mesh Topology Strip */}
                            <div className="space-y-2.5 rounded-2xl border border-border/70 bg-muted/25 p-3.5">
                                <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
                                    <span className="font-semibold">{activeNodeMeta.label}</span>
                                    <span className="text-muted-foreground">{activeNodeMeta.sub}</span>
                                </div>
                                <svg viewBox="0 0 360 28" className="h-6 w-full" aria-hidden="true">
                                    <line
                                        x1="14"
                                        y1="14"
                                        x2="346"
                                        y2="14"
                                        stroke="currentColor"
                                        strokeOpacity="0.18"
                                        strokeWidth="2"
                                    />
                                    <line
                                        x1="14"
                                        y1="14"
                                        x2="346"
                                        y2="14"
                                        stroke="var(--primary)"
                                        strokeWidth="2.5"
                                        strokeDasharray="8 8"
                                        className="welcome-flow-line"
                                    />
                                    {[14, 124, 236, 346].map((cx, i) => (
                                        <circle
                                            key={cx}
                                            cx={cx}
                                            cy="14"
                                            r={meshNodes[i]?.id === selectedNode ? 6 : 4}
                                            fill={
                                                meshNodes[i]?.id === selectedNode
                                                    ? 'var(--primary)'
                                                    : 'var(--background)'
                                            }
                                            stroke="var(--primary)"
                                            strokeWidth="2"
                                        />
                                    ))}
                                </svg>
                                <div className="grid grid-cols-3 gap-2">
                                    <Skeleton className="h-2.5 rounded-full" />
                                    <Skeleton className="h-2.5 rounded-full" />
                                    <Skeleton className="h-2.5 rounded-full" />
                                </div>
                            </div>
                        </div>
                    )}

                    {/* Subtle Footer Legend */}
                    <div className="mt-4 flex flex-wrap items-center justify-between gap-2 border-t border-border/50 pt-3 text-[11px] text-muted-foreground">
                        <span>
                            {t(
                                'Architectural skeleton preview — switch tabs, play tracks, or simulate encrypted uploads.',
                                'پیش‌نمایش اسکلتون تعاملی — تب‌ها را جابه‌جا کنید، موزیک بزنید یا آپلود امن را آزمایش کنید.',
                            )}
                        </span>
                        <span className="font-mono text-[10px] opacity-75">v0.1 · E2EE</span>
                    </div>
                </div>
            </div>
        </div>
    );
}
