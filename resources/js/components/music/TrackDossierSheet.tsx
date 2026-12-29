import {
    BookOpen,
    Clock,
    Globe,
    Heart,
    Lightbulb,
    Lock,
    MessageSquare,
    Music2,
    Pencil,
    Plus,
    Send,
    Sparkles,
    Star,
    Trash2,
    UserRound,
} from 'lucide-react';
import { useCallback, useEffect, useState } from 'react';
import { toast } from '@ui-sdk/react/toast';
import { useAccountText } from '@/components/account/AccountFields';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
} from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { SegmentedControl, SegmentedControlItem } from '@/components/ui/segmented-control';
import { Switch } from '@/components/ui/switch';
import { errorLabel, json, mutate } from '@/lib/catalog-ui';
import { ambientArtworkPalette } from '@/lib/media-player-engine';
import { useLocale } from '@/lib/ui-preferences';
import Artwork from './Artwork';
import { timeLabel } from './player-state';
import { StarRatingControl } from './StarRatingControl';

export type TrackCreditItem = {
    role: string;
    name: string;
};

export type TrackDossierSummary = {
    track_id: string;
    title: string;
    artist: string;
    album: string;
    genre: string;
    duration_seconds: number;
    cover_file_id: string | null;
    is_owner: boolean;
    can_play: boolean;
    author_name: string;
    is_public_showcase: boolean;
    headline: string;
    story: string;
    artist_bio: string;
    fun_facts: string[];
    credits: TrackCreditItem[];
    release_year: number | null;
    mood: string;
    instruments: string;
    lyrics: string;
    lyrics_format: string;
    has_lyrics: boolean;
    like_count: number;
    rating_average: number | null;
    rating_count: number;
    actor_liked: boolean;
    actor_rating: number | null;
    comment_count: number;
    published_at_unix: string | null;
    updated_at_unix: string | null;
};

export type TrackCommentSummary = {
    id: string;
    track_id: string;
    author_name: string;
    is_author: boolean;
    can_delete: boolean;
    body: string;
    timestamp_seconds: number | null;
    created_at_unix: string;
};

export type TrackDossierDetailResponse = {
    dossier: TrackDossierSummary;
    comments: TrackCommentSummary[];
};

export type ShowcaseListResponse = {
    data: TrackDossierSummary[];
    total: number;
    page: number;
    per_page: number;
    has_more: boolean;
    genres: string[];
    moods: string[];
};

export type TrackDossierDraftResponse = {
    source: string;
    headline: string;
    story: string;
    artist_bio: string;
    fun_facts: string[];
    mood: string;
    instruments: string;
};

export function TrackDossierSheet({
    trackId,
    initialMode = 'read',
    onClose,
    onSaved,
    onFilterByName,
    onSeekTimestamp,
}: {
    trackId: string | null;
    initialMode?: 'read' | 'edit';
    onClose: () => void;
    onSaved?: (detail: TrackDossierDetailResponse) => void;
    onFilterByName?: (name: string) => void;
    onSeekTimestamp?: (seconds: number) => void;
}) {
    const t = useAccountText();
    const locale = useLocale();
    const [detail, setDetail] = useState<TrackDossierDetailResponse | null>(null);
    const [loading, setLoading] = useState(false);
    const [saving, setSaving] = useState(false);
    const [drafting, setDrafting] = useState(false);
    const [error, setError] = useState<string | null>(null);
    const [mode, setMode] = useState<'read' | 'edit'>(initialMode);

    // Editor form state
    const [isPublic, setIsPublic] = useState(false);
    const [headline, setHeadline] = useState('');
    const [story, setStory] = useState('');
    const [artistBio, setArtistBio] = useState('');
    const [funFacts, setFunFacts] = useState<string[]>([]);
    const [credits, setCredits] = useState<TrackCreditItem[]>([]);
    const [releaseYear, setReleaseYear] = useState('');
    const [mood, setMood] = useState('');
    const [instruments, setInstruments] = useState('');
    const [lyrics, setLyrics] = useState('');
    const [lyricsFormat, setLyricsFormat] = useState<'plain' | 'lrc'>('plain');

    // Comments state
    const [commentBody, setCommentBody] = useState('');
    const [commentTs, setCommentTs] = useState('');

    const hydrateEditor = useCallback((d: TrackDossierSummary) => {
        setIsPublic(d.is_public_showcase);
        setHeadline(d.headline);
        setStory(d.story);
        setArtistBio(d.artist_bio);
        setFunFacts(d.fun_facts.length > 0 ? [...d.fun_facts] : []);
        setCredits(d.credits.length > 0 ? d.credits.map((c) => ({ ...c })) : []);
        setReleaseYear(d.release_year ? String(d.release_year) : '');
        setMood(d.mood);
        setInstruments(d.instruments);
        setLyrics(d.lyrics);
        setLyricsFormat(d.lyrics_format === 'lrc' ? 'lrc' : 'plain');
    }, []);

    useEffect(() => {
        if (!trackId) {
            setDetail(null);
            return;
        }
        let cancelled = false;
        setLoading(true);
        setError(null);
        setMode(initialMode);
        void json<TrackDossierDetailResponse>(`/media/tracks/${trackId}/dossier`)
            .then((res) => {
                if (cancelled) return;
                setDetail(res);
                hydrateEditor(res.dossier);
                if (initialMode === 'edit' && !res.dossier.is_owner) setMode('read');
            })
            .catch((err) => {
                if (!cancelled) setError(errorLabel(err, locale));
            })
            .finally(() => {
                if (!cancelled) setLoading(false);
            });
        return () => {
            cancelled = true;
        };
    }, [trackId, initialMode, hydrateEditor, locale]);

    const handleSave = async () => {
        if (!detail || saving) return;
        setSaving(true);
        setError(null);
        try {
            const parsedYear = releaseYear.trim() ? Number(releaseYear.trim()) : null;
            const res = await mutate<TrackDossierDetailResponse>(
                `/media/tracks/${detail.dossier.track_id}/dossier`,
                'PUT',
                {
                    is_public_showcase: isPublic,
                    headline: headline.trim(),
                    story: story.trim(),
                    artist_bio: artistBio.trim(),
                    fun_facts: funFacts.map((s) => s.trim()).filter(Boolean),
                    credits: credits
                        .map((c) => ({ role: c.role.trim(), name: c.name.trim() }))
                        .filter((c) => c.role || c.name),
                    release_year: parsedYear !== null && Number.isFinite(parsedYear) ? parsedYear : null,
                    mood: mood.trim(),
                    instruments: instruments.trim(),
                    lyrics,
                    lyrics_format: lyricsFormat,
                },
            );
            setDetail(res);
            hydrateEditor(res.dossier);
            setMode('read');
            onSaved?.(res);
            toast.success(t('Music guide & lyrics saved.', 'معرفی‌نامه و متن شعر ذخیره شد.'));
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setSaving(false);
        }
    };

    const handleAiDraft = async () => {
        if (!detail || drafting) return;
        setDrafting(true);
        setError(null);
        try {
            const draft = await mutate<TrackDossierDraftResponse>(
                `/media/tracks/${detail.dossier.track_id}/dossier/draft`,
                'POST',
                { locale },
            );
            setHeadline(draft.headline);
            setStory(draft.story);
            setArtistBio(draft.artist_bio);
            setFunFacts(draft.fun_facts);
            if (draft.mood) setMood(draft.mood);
            if (draft.instruments) setInstruments(draft.instruments);
            toast.success(
                draft.source === 'ollama'
                    ? t(
                          'AI draft generated via Ollama. Review before saving.',
                          'پیش‌نویس هوشمند توسط Ollama آماده شد؛ پیش از ذخیره بازبینی کنید.',
                      )
                    : t(
                          'Structured starter draft ready. Customize with your story.',
                          'پیش‌نویس اولیه آماده شد؛ آن را با داستان خودتان تکمیل کنید.',
                      ),
            );
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setDrafting(false);
        }
    };

    const handleReaction = async (patch: { liked?: boolean; rating?: number | null }) => {
        if (!detail || saving) return;
        setSaving(true);
        setError(null);
        try {
            const body: Record<string, unknown> = {};
            if (patch.liked !== undefined) body.liked = patch.liked;
            if (patch.rating !== undefined) {
                if (patch.rating === null) body.clear_rating = true;
                else body.rating = patch.rating;
            }
            const updated = await mutate<TrackDossierSummary>(
                `/media/tracks/${detail.dossier.track_id}/showcase-reaction`,
                'PUT',
                body,
            );
            const next: TrackDossierDetailResponse = { dossier: updated, comments: detail.comments };
            setDetail(next);
            onSaved?.(next);
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setSaving(false);
        }
    };

    const handleAddComment = async () => {
        if (!detail || !commentBody.trim() || saving) return;
        setSaving(true);
        setError(null);
        try {
            const tsVal = commentTs.trim() ? Math.max(0, Math.round(Number(commentTs.trim()))) : null;
            const created = await mutate<TrackCommentSummary>(
                `/media/tracks/${detail.dossier.track_id}/comments`,
                'POST',
                {
                    body: commentBody.trim(),
                    timestamp_seconds: tsVal !== null && Number.isFinite(tsVal) ? tsVal : null,
                },
            );
            const next: TrackDossierDetailResponse = {
                dossier: { ...detail.dossier, comment_count: detail.dossier.comment_count + 1 },
                comments: [created, ...detail.comments],
            };
            setDetail(next);
            setCommentBody('');
            setCommentTs('');
            onSaved?.(next);
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setSaving(false);
        }
    };

    const handleDeleteComment = async (commentId: string) => {
        if (!detail || saving) return;
        setSaving(true);
        setError(null);
        try {
            await mutate(`/media/tracks/${detail.dossier.track_id}/comments/${commentId}`, 'DELETE', {});
            const next: TrackDossierDetailResponse = {
                dossier: { ...detail.dossier, comment_count: Math.max(0, detail.dossier.comment_count - 1) },
                comments: detail.comments.filter((c) => c.id !== commentId),
            };
            setDetail(next);
            onSaved?.(next);
        } catch (err) {
            setError(errorLabel(err, locale));
        } finally {
            setSaving(false);
        }
    };

    const dossier = detail?.dossier;
    const palette = ambientArtworkPalette(dossier?.album || dossier?.artist || dossier?.title || 'music');
    const coverUrl = dossier?.cover_file_id ? `/files/${dossier.cover_file_id}/preview` : undefined;

    return (
        <Dialog
            open={trackId !== null}
            onOpenChange={(next) => {
                if (!next && !saving && !drafting) onClose();
            }}
        >
            <DialogContent
                dir={locale === 'fa' ? 'rtl' : 'ltr'}
                lang={locale}
                data-dossier-sheet
                className="max-h-[92dvh] w-[min(46rem,calc(100vw-1rem))] max-w-3xl overflow-y-auto p-0"
            >
                {dossier ? (
                    <div
                        className="relative overflow-hidden border-b px-5 pt-5 pb-4"
                        style={{
                            background: `linear-gradient(135deg, ${palette.from}28, ${palette.via}1c 55%, transparent)`,
                        }}
                    >
                        <DialogHeader className="space-y-0">
                            <div className="flex flex-wrap items-start gap-4 pe-6">
                                <Artwork
                                    source={coverUrl}
                                    seed={dossier.album || dossier.artist || dossier.title}
                                    className="size-20 rounded-xl shadow-md sm:size-24"
                                />
                                <div className="min-w-0 flex-1 space-y-1.5">
                                    <div className="flex flex-wrap items-center gap-1.5">
                                        {dossier.is_public_showcase ? (
                                            <Badge className="gap-1 border-emerald-500/30 bg-emerald-500/15 text-emerald-800 dark:text-emerald-200">
                                                <Globe className="size-3" aria-hidden="true" />
                                                {t('Public Music Guide', 'منتشرشده در معرفی موسیقی')}
                                            </Badge>
                                        ) : (
                                            <Badge variant="outline" className="gap-1">
                                                <Lock className="size-3" aria-hidden="true" />
                                                {t('Private note', 'یادداشت خصوصی')}
                                            </Badge>
                                        )}
                                        {dossier.release_year && (
                                            <Badge variant="secondary" className="tabular-nums">
                                                {dossier.release_year}
                                            </Badge>
                                        )}
                                        {dossier.mood && <Badge variant="secondary">{dossier.mood}</Badge>}
                                        {dossier.genre && <Badge variant="outline">{dossier.genre}</Badge>}
                                    </div>
                                    <DialogTitle className="text-lg font-semibold leading-snug">
                                        <bdi>{dossier.headline || dossier.title}</bdi>
                                    </DialogTitle>
                                    <DialogDescription className="text-xs sm:text-sm">
                                        <bdi>{dossier.title}</bdi> ·{' '}
                                        <bdi>{dossier.artist || t('Unknown artist', 'هنرمند نامشخص')}</bdi>
                                        {dossier.album ? ` · ${dossier.album}` : ''}
                                        {dossier.duration_seconds > 0
                                            ? ` · ${timeLabel(dossier.duration_seconds)}`
                                            : ''}
                                    </DialogDescription>
                                    <p className="text-[11px] text-muted-foreground">
                                        {t('Curated by ', 'معرفی‌شده توسط ')}
                                        <strong className="font-medium text-foreground">{dossier.author_name}</strong>
                                    </p>
                                </div>
                            </div>
                        </DialogHeader>

                        <div className="mt-4 flex flex-wrap items-center justify-between gap-2">
                            <div className="flex flex-wrap items-center gap-2">
                                <Button
                                    type="button"
                                    size="sm"
                                    variant={dossier.actor_liked ? 'secondary' : 'outline'}
                                    disabled={saving}
                                    data-dossier-like
                                    onClick={() => void handleReaction({ liked: !dossier.actor_liked })}
                                >
                                    <Heart
                                        className={
                                            dossier.actor_liked ? 'size-3.5 fill-rose-500 text-rose-500' : 'size-3.5'
                                        }
                                        aria-hidden="true"
                                    />
                                    <span className="tabular-nums">{dossier.like_count}</span>
                                </Button>
                                <div className="flex items-center gap-1.5 rounded-lg border bg-card/85 px-2 py-1">
                                    <StarRatingControl
                                        value={dossier.actor_rating}
                                        disabled={saving}
                                        locale={locale}
                                        onChange={(next) => void handleReaction({ rating: next })}
                                    />
                                    {dossier.rating_average !== null && (
                                        <span className="text-xs tabular-nums text-muted-foreground">
                                            {dossier.rating_average.toFixed(1)} ({dossier.rating_count})
                                        </span>
                                    )}
                                </div>
                            </div>

                            {dossier.is_owner && (
                                <SegmentedControl
                                    value={mode}
                                    onValueChange={(next) => setMode(next as 'read' | 'edit')}
                                >
                                    <SegmentedControlItem value="read" data-dossier-mode-read>
                                        <BookOpen className="size-3.5" aria-hidden="true" />
                                        {t('Read', 'مطالعه')}
                                    </SegmentedControlItem>
                                    <SegmentedControlItem value="edit" data-dossier-mode-edit>
                                        <Pencil className="size-3.5" aria-hidden="true" />
                                        {t('Edit', 'ویرایش')}
                                    </SegmentedControlItem>
                                </SegmentedControl>
                            )}
                        </div>
                    </div>
                ) : (
                    <DialogHeader className="px-5 pt-5">
                        <DialogTitle>{t('Music guide & lyrics', 'معرفی‌نامه و متن شعر')}</DialogTitle>
                        <DialogDescription>
                            {loading ? t('Loading track story…', 'در حال بارگذاری معرفی‌نامه…') : ''}
                        </DialogDescription>
                    </DialogHeader>
                )}

                <div className="space-y-5 px-5 py-4">
                    {error && (
                        <p
                            role="alert"
                            className="rounded-lg border border-destructive/40 bg-destructive/10 p-3 text-xs text-danger-text"
                        >
                            {error}
                        </p>
                    )}

                    {loading && !dossier && (
                        <p role="status" className="py-8 text-center text-sm text-muted-foreground">
                            {t('Loading music guide…', 'در حال بارگذاری معرفی‌نامه…')}
                        </p>
                    )}

                    {dossier && mode === 'read' && (
                        <div className="space-y-5">
                            {dossier.story ? (
                                <section className="space-y-2">
                                    <h3 className="flex items-center gap-1.5 text-xs font-semibold uppercase tracking-wide text-muted-foreground">
                                        <BookOpen className="size-3.5" aria-hidden="true" />
                                        {t('The story behind the track', 'داستان این آهنگ')}
                                    </h3>
                                    <p className="whitespace-pre-line text-sm leading-7 text-foreground/95">
                                        {dossier.story}
                                    </p>
                                </section>
                            ) : (
                                <div className="rounded-xl border border-dashed p-4 text-center text-xs text-muted-foreground">
                                    {dossier.is_owner
                                        ? t(
                                              'No story written yet. Switch to Edit to add liner notes, trivia, credits, and synced lyrics.',
                                              'هنوز داستان و معرفی‌نامه‌ای ثبت نشده است. به حالت «ویرایش» بروید تا داستان، نکات جالب، عوامل و متن شعر را اضافه کنید.',
                                          )
                                        : t('No liner notes added yet.', 'هنوز یادداشتی ثبت نشده است.')}
                                </div>
                            )}

                            {dossier.fun_facts.length > 0 && (
                                <section className="space-y-2">
                                    <h3 className="flex items-center gap-1.5 text-xs font-semibold uppercase tracking-wide text-muted-foreground">
                                        <Lightbulb className="size-3.5 text-amber-500" aria-hidden="true" />
                                        {t('Notable facts & trivia', 'نکات جالب و دانستنی‌ها')}
                                    </h3>
                                    <div className="grid gap-2 sm:grid-cols-2">
                                        {dossier.fun_facts.map((fact, idx) => (
                                            <article
                                                key={idx}
                                                className="rounded-xl border border-amber-500/25 bg-amber-500/[0.06] p-3 text-xs leading-6"
                                            >
                                                <span className="me-1.5 font-semibold text-amber-700 dark:text-amber-300">
                                                    {idx + 1}.
                                                </span>
                                                {fact}
                                            </article>
                                        ))}
                                    </div>
                                </section>
                            )}

                            {dossier.artist_bio && (
                                <section className="space-y-2 rounded-xl border bg-muted/25 p-3.5">
                                    <h3 className="flex items-center gap-1.5 text-xs font-semibold uppercase tracking-wide text-muted-foreground">
                                        <UserRound className="size-3.5" aria-hidden="true" />
                                        {t('About the artist', 'دربارهٔ هنرمند')}
                                    </h3>
                                    <p className="whitespace-pre-line text-sm leading-6 text-foreground/90">
                                        {dossier.artist_bio}
                                    </p>
                                </section>
                            )}

                            {(dossier.credits.length > 0 || dossier.instruments) && (
                                <section className="space-y-2">
                                    <h3 className="flex items-center gap-1.5 text-xs font-semibold uppercase tracking-wide text-muted-foreground">
                                        <Music2 className="size-3.5" aria-hidden="true" />
                                        {t('Credits & instrumentation', 'عوامل و سازبندی')}
                                    </h3>
                                    {dossier.instruments && (
                                        <p className="text-xs text-muted-foreground">
                                            <strong className="font-medium text-foreground">
                                                {t('Instruments: ', 'سازها: ')}
                                            </strong>
                                            {dossier.instruments}
                                        </p>
                                    )}
                                    {dossier.credits.length > 0 && (
                                        <div className="flex flex-wrap gap-1.5">
                                            {dossier.credits.map((credit, idx) => (
                                                <button
                                                    key={`${credit.role}-${credit.name}-${idx}`}
                                                    type="button"
                                                    onClick={() => {
                                                        if (onFilterByName) {
                                                            onFilterByName(credit.name);
                                                            onClose();
                                                        }
                                                    }}
                                                    className="inline-flex items-center gap-1 rounded-full border bg-card px-2.5 py-1 text-xs transition-colors hover:border-primary/40 hover:bg-primary/5"
                                                >
                                                    <span className="text-muted-foreground">{credit.role}:</span>
                                                    <span className="font-medium">{credit.name}</span>
                                                </button>
                                            ))}
                                        </div>
                                    )}
                                </section>
                            )}

                            {dossier.lyrics && (
                                <section className="space-y-2">
                                    <div className="flex items-center justify-between gap-2">
                                        <h3 className="text-xs font-semibold uppercase tracking-wide text-muted-foreground">
                                            {t('Lyrics', 'متن شعر')}
                                        </h3>
                                        <Badge variant="outline" className="text-[10px]">
                                            {dossier.lyrics_format === 'lrc'
                                                ? t('Time-synced (LRC)', 'همگام با زمان (LRC)')
                                                : t('Plain text', 'متن ساده')}
                                        </Badge>
                                    </div>
                                    <pre className="max-h-56 overflow-y-auto whitespace-pre-wrap rounded-xl border bg-muted/20 p-3 font-sans text-xs leading-7">
                                        {dossier.lyrics}
                                    </pre>
                                </section>
                            )}

                            <section className="space-y-3 border-t pt-4">
                                <h3 className="flex items-center gap-1.5 text-xs font-semibold uppercase tracking-wide text-muted-foreground">
                                    <MessageSquare className="size-3.5" aria-hidden="true" />
                                    {t('Listener notes & comments', 'یادداشت‌ها و نظرات')} (
                                    {detail?.comments.length ?? 0})
                                </h3>
                                <div className="flex flex-col gap-2 sm:flex-row">
                                    <Input
                                        value={commentBody}
                                        maxLength={1000}
                                        placeholder={t(
                                            'Write a thought or memory…',
                                            'دیدگاه یا خاطرهٔ خودتان را بنویسید…',
                                        )}
                                        onChange={(e) => setCommentBody(e.target.value)}
                                        className="flex-1"
                                    />
                                    <Input
                                        value={commentTs}
                                        type="number"
                                        min={0}
                                        max={86400}
                                        placeholder={t('Sec (opt)', 'ثانیه')}
                                        onChange={(e) => setCommentTs(e.target.value)}
                                        className="w-24"
                                    />
                                    <Button
                                        type="button"
                                        size="sm"
                                        disabled={saving || !commentBody.trim()}
                                        onClick={() => void handleAddComment()}
                                    >
                                        <Send className="size-3.5" aria-hidden="true" />
                                        {t('Post', 'ثبت')}
                                    </Button>
                                </div>
                                {(detail?.comments.length ?? 0) > 0 && (
                                    <ul className="space-y-2">
                                        {detail!.comments.map((comment) => (
                                            <li
                                                key={comment.id}
                                                className="flex items-start justify-between gap-2 rounded-lg border bg-muted/15 p-2.5 text-xs"
                                            >
                                                <div className="min-w-0 space-y-1">
                                                    <div className="flex flex-wrap items-center gap-1.5">
                                                        <strong className="font-semibold">{comment.author_name}</strong>
                                                        {comment.timestamp_seconds !== null && (
                                                            <button
                                                                type="button"
                                                                onClick={() => {
                                                                    if (onSeekTimestamp && dossier.can_play) {
                                                                        onSeekTimestamp(comment.timestamp_seconds!);
                                                                    }
                                                                }}
                                                                className="inline-flex items-center gap-0.5 rounded bg-primary/10 px-1.5 py-0.5 font-mono text-[10px] font-medium text-primary hover:bg-primary/20"
                                                            >
                                                                <Clock className="size-2.5" aria-hidden="true" />
                                                                {timeLabel(comment.timestamp_seconds)}
                                                            </button>
                                                        )}
                                                    </div>
                                                    <p className="whitespace-pre-line leading-5 text-foreground/90">
                                                        {comment.body}
                                                    </p>
                                                </div>
                                                {comment.can_delete && (
                                                    <Button
                                                        type="button"
                                                        size="icon"
                                                        variant="ghost"
                                                        className="size-7 shrink-0 text-muted-foreground hover:text-destructive"
                                                        aria-label={t('Delete comment', 'حذف نظر')}
                                                        disabled={saving}
                                                        onClick={() => void handleDeleteComment(comment.id)}
                                                    >
                                                        <Trash2 className="size-3.5" aria-hidden="true" />
                                                    </Button>
                                                )}
                                            </li>
                                        ))}
                                    </ul>
                                )}
                            </section>
                        </div>
                    )}

                    {dossier && mode === 'edit' && dossier.is_owner && (
                        <div className="space-y-4">
                            <div className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-indigo-500/25 bg-indigo-500/[0.06] p-3">
                                <p className="text-xs leading-5 text-foreground/90">
                                    {t(
                                        'Need a starting point? Generate an editable story & trivia draft (requires AI consent or AI preferences).',
                                        'برای شروع کمک می‌خواهید؟ یک پیش‌نویس قابل ویرایش از داستان و نکات جالب بسازید (نیازمند رضایت یا تنظیمات AI).',
                                    )}
                                </p>
                                <Button
                                    type="button"
                                    size="sm"
                                    variant="outline"
                                    loading={drafting}
                                    disabled={drafting || saving}
                                    data-dossier-ai-draft
                                    onClick={() => void handleAiDraft()}
                                >
                                    <Sparkles className="size-3.5 text-indigo-500" aria-hidden="true" />
                                    {t('Generate starter draft', 'پیش‌نویس هوشمند')}
                                </Button>
                            </div>

                            <label className="flex items-center justify-between gap-3 rounded-xl border bg-muted/20 p-3">
                                <div className="space-y-0.5">
                                    <span className="block text-sm font-medium">
                                        {t(
                                            'Publish to «Music Guide» showcase',
                                            'انتشار در کاتالوگ عمومی «معرفی موسیقی»',
                                        )}
                                    </span>
                                    <span className="block text-xs text-muted-foreground">
                                        {t(
                                            'Shares only your editorial text, metadata & lyrics—never your private audio stream, file ID, or Telegram account. Protected (ROXIF001) tracks are blocked.',
                                            'فقط متن معرفی، مشخصات و شعر نمایش داده می‌شود؛ فایل صوتی، شناسه فایل یا اطلاعات تلگرام هرگز منتشر نمی‌شوند. فایل‌های محافظت‌شده (ROXIF001) مسدود هستند.',
                                        )}
                                    </span>
                                </div>
                                <Switch
                                    checked={isPublic}
                                    disabled={saving}
                                    data-dossier-public-switch
                                    onCheckedChange={setIsPublic}
                                />
                            </label>

                            <div className="grid gap-3 sm:grid-cols-2">
                                <div className="space-y-1 sm:col-span-2">
                                    <Label htmlFor="dossier-headline" className="text-xs">
                                        {t('Magazine headline', 'تیتر معرفی‌نامه')}
                                    </Label>
                                    <Input
                                        id="dossier-headline"
                                        maxLength={200}
                                        value={headline}
                                        placeholder={t(
                                            'e.g. A midnight tape recorded in one take',
                                            'مثلاً اثری ساخته‌شده در یک شب بارانی',
                                        )}
                                        onChange={(e) => setHeadline(e.target.value)}
                                    />
                                </div>
                                <div className="space-y-1">
                                    <Label htmlFor="dossier-year" className="text-xs">
                                        {t('Release year', 'سال انتشار')}
                                    </Label>
                                    <Input
                                        id="dossier-year"
                                        type="number"
                                        min={1850}
                                        max={2100}
                                        value={releaseYear}
                                        placeholder="2024"
                                        onChange={(e) => setReleaseYear(e.target.value)}
                                    />
                                </div>
                                <div className="space-y-1">
                                    <Label htmlFor="dossier-mood" className="text-xs">
                                        {t('Mood / atmosphere', 'حال‌وهوا / اتمسفر')}
                                    </Label>
                                    <Input
                                        id="dossier-mood"
                                        maxLength={64}
                                        value={mood}
                                        placeholder={t('e.g. Melancholic, Nocturnal', 'مثلاً نوستالژیک، شبانه')}
                                        onChange={(e) => setMood(e.target.value)}
                                    />
                                </div>
                                <div className="space-y-1 sm:col-span-2">
                                    <Label htmlFor="dossier-instruments" className="text-xs">
                                        {t('Key instruments & sonic texture', 'سازهای کلیدی و بافت صوتی')}
                                    </Label>
                                    <Input
                                        id="dossier-instruments"
                                        maxLength={200}
                                        value={instruments}
                                        placeholder={t(
                                            'e.g. Acoustic piano, tar, warm tape synth',
                                            'مثلاً پیانو، تار، سینت‌سایزر گرم',
                                        )}
                                        onChange={(e) => setInstruments(e.target.value)}
                                    />
                                </div>
                            </div>

                            <div className="space-y-1">
                                <Label htmlFor="dossier-story" className="text-xs">
                                    {t('Story behind the song (liner notes)', 'داستان و معرفی آهنگ')}
                                </Label>
                                <textarea
                                    id="dossier-story"
                                    rows={4}
                                    value={story}
                                    onChange={(e) => setStory(e.target.value)}
                                    placeholder={t(
                                        'Share how it was written, recorded, or why it stands out…',
                                        'داستان ساخت، ضبط یا نکتهٔ خاص این اثر را بنویسید…',
                                    )}
                                    className="w-full rounded-lg border border-input bg-background px-3 py-2 text-sm leading-6 focus-visible:outline-2 focus-visible:outline-ring"
                                />
                            </div>

                            <div className="space-y-1">
                                <Label htmlFor="dossier-bio" className="text-xs">
                                    {t('Artist biography', 'معرفی هنرمند')}
                                </Label>
                                <textarea
                                    id="dossier-bio"
                                    rows={3}
                                    value={artistBio}
                                    onChange={(e) => setArtistBio(e.target.value)}
                                    placeholder={t(
                                        'Brief background on the artist or band…',
                                        'معرفی کوتاهی از هنرمند یا گروه…',
                                    )}
                                    className="w-full rounded-lg border border-input bg-background px-3 py-2 text-sm leading-6 focus-visible:outline-2 focus-visible:outline-ring"
                                />
                            </div>

                            <div className="space-y-2">
                                <div className="flex items-center justify-between gap-2">
                                    <Label className="text-xs">
                                        {t('Fun facts & trivia (up to 12)', 'نکات جالب و دانستنی‌ها (تا ۱۲ مورد)')}
                                    </Label>
                                    <Button
                                        type="button"
                                        size="sm"
                                        variant="outline"
                                        disabled={funFacts.length >= 12}
                                        onClick={() => setFunFacts((prev) => [...prev, ''])}
                                    >
                                        <Plus className="size-3.5" aria-hidden="true" />
                                        {t('Add fact', 'افزودن نکته')}
                                    </Button>
                                </div>
                                {funFacts.map((fact, idx) => (
                                    <div key={idx} className="flex items-center gap-2">
                                        <Input
                                            value={fact}
                                            maxLength={320}
                                            placeholder={t(`Fun fact #${idx + 1}`, `نکتهٔ جالب ${idx + 1}`)}
                                            onChange={(e) =>
                                                setFunFacts((prev) =>
                                                    prev.map((item, i) => (i === idx ? e.target.value : item)),
                                                )
                                            }
                                        />
                                        <Button
                                            type="button"
                                            size="icon"
                                            variant="ghost"
                                            aria-label={t('Remove fact', 'حذف نکته')}
                                            onClick={() => setFunFacts((prev) => prev.filter((_, i) => i !== idx))}
                                        >
                                            <Trash2 className="size-3.5" aria-hidden="true" />
                                        </Button>
                                    </div>
                                ))}
                            </div>

                            <div className="space-y-2">
                                <div className="flex items-center justify-between gap-2">
                                    <Label className="text-xs">
                                        {t(
                                            'Credits (composer, lyricist, producer…)',
                                            'عوامل (آهنگساز، ترانه‌سرا، تنظیم‌کننده…)',
                                        )}
                                    </Label>
                                    <Button
                                        type="button"
                                        size="sm"
                                        variant="outline"
                                        disabled={credits.length >= 20}
                                        onClick={() => setCredits((prev) => [...prev, { role: '', name: '' }])}
                                    >
                                        <Plus className="size-3.5" aria-hidden="true" />
                                        {t('Add credit', 'افزودن عامل')}
                                    </Button>
                                </div>
                                {credits.map((credit, idx) => (
                                    <div
                                        key={idx}
                                        className="grid grid-cols-[minmax(0,0.8fr)_minmax(0,1.2fr)_auto] gap-2"
                                    >
                                        <Input
                                            value={credit.role}
                                            maxLength={48}
                                            placeholder={t('Role', 'نقش')}
                                            onChange={(e) =>
                                                setCredits((prev) =>
                                                    prev.map((c, i) =>
                                                        i === idx ? { ...c, role: e.target.value } : c,
                                                    ),
                                                )
                                            }
                                        />
                                        <Input
                                            value={credit.name}
                                            maxLength={100}
                                            placeholder={t('Name', 'نام')}
                                            onChange={(e) =>
                                                setCredits((prev) =>
                                                    prev.map((c, i) =>
                                                        i === idx ? { ...c, name: e.target.value } : c,
                                                    ),
                                                )
                                            }
                                        />
                                        <Button
                                            type="button"
                                            size="icon"
                                            variant="ghost"
                                            aria-label={t('Remove credit', 'حذف عامل')}
                                            onClick={() => setCredits((prev) => prev.filter((_, i) => i !== idx))}
                                        >
                                            <Trash2 className="size-3.5" aria-hidden="true" />
                                        </Button>
                                    </div>
                                ))}
                            </div>

                            <div className="space-y-2">
                                <div className="flex flex-wrap items-center justify-between gap-2">
                                    <Label htmlFor="dossier-lyrics" className="text-xs">
                                        {t('Lyrics', 'متن شعر')}
                                    </Label>
                                    <SegmentedControl
                                        value={lyricsFormat}
                                        onValueChange={(next) => setLyricsFormat(next as 'plain' | 'lrc')}
                                    >
                                        <SegmentedControlItem value="plain">{t('Plain', 'ساده')}</SegmentedControlItem>
                                        <SegmentedControlItem value="lrc">LRC</SegmentedControlItem>
                                    </SegmentedControl>
                                </div>
                                <textarea
                                    id="dossier-lyrics"
                                    rows={6}
                                    value={lyrics}
                                    onChange={(e) => setLyrics(e.target.value)}
                                    placeholder={
                                        lyricsFormat === 'lrc'
                                            ? '[00:12.00] First line of lyrics\n[00:16.50] Second line synced to audio'
                                            : t('Paste lyrics here…', 'متن شعر را اینجا وارد کنید…')
                                    }
                                    className="w-full rounded-lg border border-input bg-background px-3 py-2 font-sans text-xs leading-6 focus-visible:outline-2 focus-visible:outline-ring"
                                />
                            </div>
                        </div>
                    )}
                </div>

                <DialogFooter className="border-t bg-muted/20 px-5 py-3">
                    <Button type="button" size="sm" variant="outline" disabled={saving || drafting} onClick={onClose}>
                        {t('Close', 'بستن')}
                    </Button>
                    {dossier && mode === 'edit' && dossier.is_owner && (
                        <Button
                            type="button"
                            size="sm"
                            loading={saving}
                            disabled={saving || drafting}
                            data-dossier-save
                            onClick={() => void handleSave()}
                        >
                            <Star className="size-3.5" aria-hidden="true" />
                            {t('Save guide & lyrics', 'ذخیره معرفی‌نامه و شعر')}
                        </Button>
                    )}
                </DialogFooter>
            </DialogContent>
        </Dialog>
    );
}
