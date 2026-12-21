import {
    CheckCircle2,
    FileUp,
    HardDrive,
    Loader2,
    Music,
    Pause,
    Play,
    Radio,
    RotateCcw,
    Search,
    UploadCloud,
    Volume2,
} from 'lucide-react';
import { useEffect, useState } from 'react';
import {
    TUTORIAL_SCENE_DURATION_MS,
    clampTutorialScene,
    getTutorialScenes,
    nextTutorialScene,
    type TutorialMode,
} from './tutorial-clip-state';

function toDisplayDigits(value: number, locale: 'en' | 'fa'): string {
    return locale === 'fa' ? value.toLocaleString('fa-IR') : String(value);
}

export function OnboardingTutorialClip({
    mode,
    locale,
    compact = false,
}: {
    mode: TutorialMode;
    locale: 'en' | 'fa';
    compact?: boolean;
}) {
    const t = (en: string, fa: string) => (locale === 'fa' ? fa : en);
    const scenes = getTutorialScenes(mode);
    const [sceneIndex, setSceneIndex] = useState(0);
    const [playing, setPlaying] = useState(() => {
        if (typeof window === 'undefined' || !window.matchMedia) return true;
        return !window.matchMedia('(prefers-reduced-motion: reduce)').matches;
    });
    const [elapsed, setElapsed] = useState(0);

    useEffect(() => {
        setSceneIndex(0);
        setElapsed(0);
        if (typeof window !== 'undefined' && window.matchMedia) {
            setPlaying(!window.matchMedia('(prefers-reduced-motion: reduce)').matches);
        }
    }, [mode]);

    useEffect(() => {
        if (!playing) return;
        const startedAt = Date.now() - elapsed;
        const interval = window.setInterval(() => {
            const nextElapsed = Date.now() - startedAt;
            if (nextElapsed >= TUTORIAL_SCENE_DURATION_MS) {
                setSceneIndex((current) => nextTutorialScene(current, scenes.length));
                setElapsed(0);
            } else {
                setElapsed(nextElapsed);
            }
        }, 80);
        return () => window.clearInterval(interval);
        // Only restart timer when playback state or scene changes.
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [playing, sceneIndex, scenes.length]);

    const currentScene = scenes[clampTutorialScene(sceneIndex, scenes.length)];
    const progressPct = Math.min(100, Math.round((elapsed / TUTORIAL_SCENE_DURATION_MS) * 100));

    function jumpToScene(index: number) {
        setSceneIndex(clampTutorialScene(index, scenes.length));
        setElapsed(0);
    }

    function replay() {
        setSceneIndex(0);
        setElapsed(0);
        setPlaying(true);
    }

    return (
        <figure
            data-tutorial-clip={mode}
            dir={locale === 'fa' ? 'rtl' : 'ltr'}
            lang={locale}
            className="min-w-0 overflow-hidden rounded-2xl border border-border/80 bg-card shadow-sm"
        >
            <div className="flex items-center justify-between gap-2 border-b border-border/65 bg-muted/40 px-3 py-1.5 text-[11px]">
                <div className="flex min-w-0 items-center gap-2">
                    <span
                        className={
                            'size-2 shrink-0 rounded-full ' +
                            (playing ? 'bg-emerald-500 motion-safe:animate-pulse' : 'bg-muted-foreground/50')
                        }
                        aria-hidden="true"
                    />
                    <span className="truncate font-medium text-foreground">
                        {mode === 'upload'
                            ? t('Short upload walkthrough', 'آموزش کوتاه آپلود فایل')
                            : t('Short music walkthrough', 'آموزش کوتاه موسیقی')}
                    </span>
                </div>
                <span className="shrink-0 rounded-full border border-border/70 bg-background/80 px-1.5 py-0.5 font-mono text-[10px] tabular-nums text-muted-foreground">
                    0:10
                </span>
            </div>

            <div
                className={
                    'relative flex flex-col justify-center overflow-hidden bg-muted/20 px-3 py-4 sm:px-5 ' +
                    (compact ? 'min-h-[154px]' : 'min-h-[168px] sm:min-h-[188px]')
                }
            >
                {mode === 'upload' && currentScene.id === 'pick' && (
                    <div
                        key="upload-pick"
                        className="tab-panel-arrive mx-auto flex w-full max-w-sm flex-col items-center gap-2.5 rounded-xl border-2 border-dashed border-primary/50 bg-primary/5 p-3.5 text-center"
                    >
                        <div className="flex items-center gap-2 rounded-lg border border-border/80 bg-card px-2.5 py-1.5 text-xs shadow-xs motion-safe:animate-bounce">
                            <FileUp className="size-3.5 shrink-0 text-primary" aria-hidden="true" />
                            <span dir="ltr" className="truncate font-medium">
                                photo.jpg · 2.4 MB
                            </span>
                        </div>
                        <UploadCloud className="size-6 text-primary" aria-hidden="true" />
                        <span className="inline-flex items-center rounded-lg bg-primary px-3 py-1 text-[11px] font-medium text-primary-foreground shadow-2xs">
                            {t('Choose files', 'انتخاب فایل')}
                        </span>
                    </div>
                )}

                {mode === 'upload' && currentScene.id === 'transfer' && (
                    <div
                        key="upload-transfer"
                        className="tab-panel-arrive mx-auto w-full max-w-sm space-y-2.5 rounded-xl border border-border/80 bg-card p-3.5 shadow-xs"
                    >
                        <div className="flex items-center justify-between gap-2 text-xs">
                            <span className="inline-flex min-w-0 items-center gap-1.5 font-medium">
                                <HardDrive className="size-3.5 shrink-0 text-sky-600 dark:text-sky-400" />
                                <span dir="ltr" className="truncate">
                                    RoxiFile Drive ★
                                </span>
                            </span>
                            <span className="shrink-0 font-mono text-[11px] tabular-nums text-primary">
                                {playing ? Math.max(18, Math.min(96, progressPct)) : 68}%
                            </span>
                        </div>
                        <div className="h-2 w-full overflow-hidden rounded-full bg-muted">
                            <div
                                className="h-full rounded-full bg-primary transition-[width] duration-150"
                                style={{ width: `${playing ? Math.max(18, Math.min(96, progressPct)) : 68}%` }}
                            />
                        </div>
                        <p className="truncate text-[11px] text-muted-foreground">
                            {t('Uploading vacation-photo.jpg quietly…', 'در حال ارسال آرام vacation-photo.jpg…')}
                        </p>
                    </div>
                )}

                {mode === 'upload' && currentScene.id === 'ready' && (
                    <div
                        key="upload-ready"
                        className="tab-panel-arrive mx-auto w-full max-w-sm space-y-2 rounded-xl border border-emerald-500/35 bg-card p-3.5 shadow-xs"
                    >
                        <div className="text-[11px] font-medium text-muted-foreground">
                            {t('My files', 'فایل‌های من')}
                        </div>
                        <div className="flex items-center justify-between gap-2 rounded-lg border border-emerald-500/25 bg-emerald-500/10 px-2.5 py-2">
                            <span dir="ltr" className="truncate text-xs font-medium text-foreground">
                                photo.jpg
                            </span>
                            <span className="inline-flex shrink-0 items-center gap-1 rounded-full bg-emerald-500/15 px-2 py-0.5 text-[11px] font-medium text-emerald-700 dark:text-emerald-300">
                                <CheckCircle2 className="size-3.5" aria-hidden="true" />
                                {t('Verified', 'تأییدشده')}
                            </span>
                        </div>
                    </div>
                )}

                {mode === 'music' && currentScene.id === 'sync' && (
                    <div
                        key="music-sync"
                        className="tab-panel-arrive mx-auto w-full max-w-sm space-y-2 rounded-xl border border-border/80 bg-card p-3 shadow-xs"
                    >
                        <div className="flex items-center gap-1.5 rounded-lg border border-input bg-background px-2.5 py-1.5 text-xs">
                            <Search className="size-3.5 shrink-0 text-muted-foreground" aria-hidden="true" />
                            <span dir="ltr" className="truncate font-mono text-[11px]">
                                @lofi_radio
                            </span>
                        </div>
                        <div className="flex items-center justify-between gap-2 rounded-lg bg-primary/10 px-2.5 py-1.5 text-xs">
                            <span className="inline-flex min-w-0 items-center gap-1.5 font-medium">
                                <Radio className="size-3.5 shrink-0 text-sky-600 dark:text-sky-400" />
                                <span dir="ltr" className="truncate">
                                    Lo-Fi Radio
                                </span>
                            </span>
                            <CheckCircle2 className="size-3.5 shrink-0 text-emerald-600 dark:text-emerald-400" />
                        </div>
                        <div className="flex items-center gap-1.5 text-[11px] text-muted-foreground">
                            <Loader2 className="size-3 shrink-0 motion-safe:animate-spin" aria-hidden="true" />
                            <span className="truncate">
                                {t('Loading remaining channels automatically…', 'بارگذاری خودکار بقیه کانال‌ها…')}
                            </span>
                        </div>
                    </div>
                )}

                {mode === 'music' && currentScene.id === 'upload-audio' && (
                    <div
                        key="music-upload"
                        className="tab-panel-arrive mx-auto flex w-full max-w-sm flex-col gap-2 rounded-xl border border-border/80 bg-card p-3 shadow-xs sm:flex-row sm:items-center sm:justify-between"
                    >
                        <div className="flex min-w-0 items-center gap-2 rounded-lg border border-border/70 bg-muted/40 px-2.5 py-2 text-[11px]">
                            <UploadCloud className="size-4 shrink-0 text-sky-600 dark:text-sky-400" />
                            <span className="truncate font-medium">
                                {t('Upload MP3 in Files', 'آپلود MP3 در فایل‌ها')}
                            </span>
                        </div>
                        <span className="text-center text-xs text-muted-foreground" aria-hidden="true">
                            {locale === 'fa' ? '←' : '→'}
                        </span>
                        <div className="flex min-w-0 items-center gap-2 rounded-lg border border-emerald-500/30 bg-emerald-500/10 px-2.5 py-2 text-[11px] text-emerald-800 dark:text-emerald-200">
                            <Music className="size-4 shrink-0" />
                            <span className="truncate font-medium">
                                {t('Add audio file in Music', 'افزودن فایل صوتی')}
                            </span>
                        </div>
                    </div>
                )}

                {mode === 'music' && currentScene.id === 'play' && (
                    <div
                        key="music-play"
                        className="tab-panel-arrive mx-auto w-full max-w-sm space-y-2.5 rounded-xl border border-border/80 bg-card p-3.5 shadow-xs"
                    >
                        <div className="flex items-center gap-3">
                            <div className="flex size-10 shrink-0 items-center justify-center rounded-lg bg-primary/15 text-primary">
                                <Volume2 className="size-5" aria-hidden="true" />
                            </div>
                            <div className="min-w-0 flex-1">
                                <p dir="ltr" className="truncate text-xs font-semibold text-foreground">
                                    Midnight Drive
                                </p>
                                <p className="truncate text-[11px] text-muted-foreground">
                                    {t('Streaming directly from Telegram', 'پخش آنلاین مستقیم از تلگرام')}
                                </p>
                            </div>
                            <div className="flex h-5 shrink-0 items-end gap-0.5" aria-hidden="true">
                                <span
                                    className="welcome-eq-bar w-1 rounded-full bg-primary"
                                    style={{ animationDelay: '0ms' }}
                                />
                                <span
                                    className="welcome-eq-bar w-1 rounded-full bg-primary/80"
                                    style={{ animationDelay: '180ms' }}
                                />
                                <span
                                    className="welcome-eq-bar w-1 rounded-full bg-primary/65"
                                    style={{ animationDelay: '340ms' }}
                                />
                            </div>
                        </div>
                        <div className="h-1.5 w-full overflow-hidden rounded-full bg-muted">
                            <div
                                className="h-full rounded-full bg-primary transition-[width] duration-150"
                                style={{ width: `${playing ? Math.max(15, Math.min(92, progressPct)) : 45}%` }}
                            />
                        </div>
                    </div>
                )}
            </div>

            <div className="space-y-2 border-t border-border/65 bg-background/95 px-3 py-2.5">
                <div
                    className="flex items-center gap-1.5"
                    role="group"
                    aria-label={t('Walkthrough scenes', 'مراحل آموزش')}
                >
                    {scenes.map((scene, idx) => {
                        const width = idx < sceneIndex ? 100 : idx === sceneIndex ? progressPct : 0;
                        return (
                            <button
                                key={scene.id}
                                type="button"
                                data-tutorial-scene={idx}
                                aria-label={t(
                                    `Scene ${idx + 1}: ${scene.titleEn}`,
                                    `مرحله ${toDisplayDigits(idx + 1, 'fa')}: ${scene.titleFa}`,
                                )}
                                aria-pressed={idx === sceneIndex}
                                onClick={() => jumpToScene(idx)}
                                className="h-2 min-w-0 flex-1 overflow-hidden rounded-full bg-muted transition-opacity hover:opacity-85 focus-visible:outline-2 focus-visible:outline-ring"
                            >
                                <span
                                    className="block h-full rounded-full bg-primary transition-[width] duration-100"
                                    style={{ width: `${width}%` }}
                                />
                            </button>
                        );
                    })}
                </div>
                <div className="flex items-start justify-between gap-2">
                    <div className="min-w-0 flex-1">
                        <p className="text-xs font-semibold text-foreground">
                            <span className="tabular-nums text-muted-foreground">
                                {toDisplayDigits(sceneIndex + 1, locale)}/{toDisplayDigits(scenes.length, locale)}
                            </span>
                            {' · '}
                            {t(currentScene.titleEn, currentScene.titleFa)}
                        </p>
                        <figcaption className="text-[11px] leading-5 text-muted-foreground">
                            {t(currentScene.captionEn, currentScene.captionFa)}
                        </figcaption>
                    </div>
                    <div className="flex shrink-0 items-center gap-1">
                        <button
                            type="button"
                            data-tutorial-toggle
                            aria-label={
                                playing ? t('Pause walkthrough', 'توقف آموزش') : t('Play walkthrough', 'پخش آموزش')
                            }
                            onClick={() => setPlaying((prev) => !prev)}
                            className="inline-flex size-7 items-center justify-center rounded-lg border border-border/75 bg-card text-foreground hover:bg-accent"
                        >
                            {playing ? (
                                <Pause className="size-3.5" aria-hidden="true" />
                            ) : (
                                <Play className="size-3.5" aria-hidden="true" />
                            )}
                        </button>
                        <button
                            type="button"
                            data-tutorial-replay
                            aria-label={t('Replay walkthrough', 'پخش دوباره آموزش')}
                            onClick={replay}
                            className="inline-flex size-7 items-center justify-center rounded-lg border border-border/75 bg-card text-foreground hover:bg-accent"
                        >
                            <RotateCcw className="size-3.5" aria-hidden="true" />
                        </button>
                    </div>
                </div>
            </div>
        </figure>
    );
}
