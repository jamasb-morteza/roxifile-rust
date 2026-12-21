import { Link, usePage } from '@inertiajs/react';
import { Check, ChevronLeft, ChevronRight, ListMusic, Search } from 'lucide-react';
import { useEffect, useState } from 'react';
import { useAccountText } from '@/components/account/AccountFields';
import { Button } from '@/components/ui/button';
import { Dialog, DialogContent, DialogDescription, DialogHeader, DialogTitle } from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { errorLabel, json, mutate } from '@/lib/catalog-ui';
import { useLocale } from '@/lib/ui-preferences';
import type { PlaylistDetail, PlaylistSummary, TrackListResponse, TrackSummary } from '@/pages/Music/Index';
import Artwork from './Artwork';

export type PlaylistTarget = { playlist: PlaylistDetail; track?: never } | { track: TrackSummary; playlist?: never };
type Props = {
    target: PlaylistTarget;
    onClose: () => void;
    onAdded: (playlistName: string) => void;
};

export function PlaylistTracksDialog({ target, onClose, onAdded }: Props) {
    const t = useAccountText();
    const locale = useLocale();
    const { props } = usePage();
    const [query, setQuery] = useState('');
    const [page, setPage] = useState(1);
    const [library, setLibrary] = useState<TrackListResponse | null>(null);
    const [playlists, setPlaylists] = useState<PlaylistSummary[]>([]);
    const [selected, setSelected] = useState<string[]>([]);
    const [listId, setListId] = useState('');
    const [copyAuthorized, setCopyAuthorized] = useState(false);
    const [loading, setLoading] = useState(true);
    const [saving, setSaving] = useState(false);
    const [error, setError] = useState('');
    const { playlist, track } = target;
    const existing = new Set(playlist?.tracks.map((item) => item.id));
    const destination = playlist?.playlist ?? playlists.find((p) => p.id === listId);
    const chosen = track ? [track.id] : selected;
    const showCopyOptIn = Boolean(
        playlist &&
        playlist.playlist.kind === 'manual' &&
        playlist.playlist.allow_contributor_copy &&
        !playlist.playlist.encrypted &&
        playlist.role !== 'owner',
    );

    useEffect(() => {
        const controller = new AbortController();
        const { signal } = controller;
        async function load() {
            setLoading(true);
            setError('');
            try {
                if (playlist) {
                    const params = new URLSearchParams({
                        q: query.trim(),
                        page: String(page),
                        per_page: '25',
                        sort: 'recent',
                    });
                    const data = await json<TrackListResponse>(`/media/tracks?${params}`, { signal });
                    if (!signal.aborted) setLibrary(data);
                } else {
                    const { data } = await json<{ data: PlaylistSummary[] }>('/media/playlists?kind=manual', {
                        signal,
                    });
                    if (!signal.aborted)
                        setPlaylists(
                            data.filter(
                                (item) =>
                                    item.kind === 'manual' &&
                                    (item.owner_id === props.playbackOwner || item.collaborative),
                            ),
                        );
                }
            } catch (err) {
                if (!signal.aborted) setError(errorLabel(err, locale));
            } finally {
                if (!signal.aborted) setLoading(false);
            }
        }
        const timer = window.setTimeout(() => void load(), query ? 220 : 0);
        return () => {
            window.clearTimeout(timer);
            controller.abort();
        };
    }, [playlist, props.playbackOwner, page, query, locale]);

    async function save() {
        if (!destination || !chosen.length || saving) return;
        const ids = chosen.map(Number);
        if (ids.some((id) => !Number.isSafeInteger(id) || id <= 0)) {
            setError(t('Invalid track identifier.', 'شناسه قطعه معتبر نیست.'));
            return;
        }
        setSaving(true);
        setError('');
        try {
            await mutate(`/media/playlists/${destination.id}/tracks`, 'POST', {
                op: 'add',
                track_ids: ids,
                ...(showCopyOptIn && copyAuthorized ? { copy_authorized: true } : {}),
            });
            onAdded(destination.name);
        } catch (err) {
            setError(errorLabel(err, locale));
            setSaving(false);
        }
    }

    return (
        <Dialog
            open
            onOpenChange={(open) => {
                if (!open && !saving) onClose();
            }}
        >
            <DialogContent
                data-playlist-picker
                className="max-h-[90dvh] grid-cols-[minmax(0,1fr)] overflow-y-auto p-4 sm:p-6"
            >
                <DialogHeader className="pe-5 text-start">
                    <DialogTitle>
                        {playlist ? t('Add tracks', 'افزودن قطعه‌ها') : t('Add to playlist', 'افزودن به لیست پخش')}
                    </DialogTitle>
                    <DialogDescription className="truncate">
                        <bdi>{playlist?.playlist.name ?? track?.title}</bdi>
                    </DialogDescription>
                </DialogHeader>
                {error && (
                    <p role="alert" className="text-sm text-danger-text">
                        {error}
                    </p>
                )}
                {playlist && (
                    <div className="relative">
                        <Search className="absolute start-3 top-2.5 size-4 text-muted-foreground" aria-hidden="true" />
                        <Input
                            type="search"
                            aria-label={t('Search library', 'جست‌وجو در کتابخانه')}
                            className="ps-9"
                            disabled={saving}
                            placeholder={t('Search title, artist, album…', 'جست‌وجوی عنوان، هنرمند، آلبوم…')}
                            value={query}
                            onChange={(e) => {
                                setPage(1);
                                setQuery(e.target.value);
                                setLoading(true);
                            }}
                        />
                    </div>
                )}
                <div className="max-h-[45dvh] min-w-0 space-y-1 overflow-y-auto overscroll-contain" key={page}>
                    {loading ? (
                        <p role="status" className="p-3 text-sm text-muted-foreground">
                            {t('Loading…', 'در حال دریافت…')}
                        </p>
                    ) : playlist ? (
                        <>
                            {library?.data.map((item) => {
                                const present = existing.has(item.id);
                                const checked = selected.includes(item.id);
                                return (
                                    <label
                                        key={item.id}
                                        className="flex items-center gap-3 rounded-lg p-2 hover:bg-muted has-checked:bg-primary/5"
                                    >
                                        <input
                                            type="checkbox"
                                            data-playlist-choice={item.id}
                                            checked={checked || present}
                                            disabled={saving || present || (!checked && selected.length >= 200)}
                                            onChange={() =>
                                                setSelected((prev) =>
                                                    checked ? prev.filter((id) => id !== item.id) : [...prev, item.id],
                                                )
                                            }
                                        />
                                        <Artwork
                                            seed={item.album || item.artist || item.title}
                                            source={
                                                item.cover_file_id ? `/files/${item.cover_file_id}/preview` : undefined
                                            }
                                            className="size-8"
                                        />
                                        <span className="min-w-0 flex-1 text-sm">
                                            <bdi className="block truncate">{item.title}</bdi>
                                            <bdi className="block truncate text-xs text-muted-foreground">
                                                {item.artist}
                                            </bdi>
                                        </span>
                                        {present && (
                                            <span className="text-xs text-muted-foreground">
                                                {t('Added', 'اضافه شده')}
                                            </span>
                                        )}
                                    </label>
                                );
                            })}
                            {library?.data.length === 0 && (
                                <p className="p-3 text-sm text-muted-foreground">
                                    {t('No matching tracks.', 'قطعه‌ای پیدا نشد.')}
                                </p>
                            )}
                        </>
                    ) : (
                        <>
                            {playlists.map((item) => (
                                <Button
                                    key={item.id}
                                    type="button"
                                    className="w-full justify-start"
                                    variant={listId === item.id ? 'secondary' : 'ghost'}
                                    aria-pressed={listId === item.id}
                                    disabled={saving}
                                    onClick={() => setListId(item.id)}
                                    data-playlist-choice={item.id}
                                >
                                    <ListMusic />
                                    <bdi className="truncate">{item.name}</bdi>
                                    {listId === item.id && <Check className="ms-auto" />}
                                </Button>
                            ))}
                            {!playlists.length && !error && (
                                <Link
                                    href="/music?view=playlists"
                                    className="text-sm text-primary underline underline-offset-2"
                                >
                                    {t('Create a manual playlist first', 'ابتدا یک لیست پخش دستی بسازید')}
                                </Link>
                            )}
                        </>
                    )}
                </div>
                {playlist && (page > 1 || library?.has_more) && (
                    <div className="flex items-center justify-between text-sm">
                        <Button
                            type="button"
                            size="sm"
                            variant="outline"
                            disabled={saving || loading || page === 1}
                            onClick={() => setPage(page - 1)}
                        >
                            <ChevronLeft className="rtl:rotate-180" />
                            {t('Previous', 'قبلی')}
                        </Button>
                        {page}
                        <Button
                            type="button"
                            size="sm"
                            variant="outline"
                            disabled={saving || loading || !library?.has_more}
                            onClick={() => setPage(page + 1)}
                        >
                            {t('Next', 'بعدی')}
                            <ChevronRight className="rtl:rotate-180" />
                        </Button>
                    </div>
                )}
                {showCopyOptIn && (
                    <label className="flex items-start gap-2 rounded-lg border bg-muted/30 p-2.5 text-xs">
                        <input
                            type="checkbox"
                            className="mt-0.5"
                            data-playlist-copy-authorized
                            checked={copyAuthorized}
                            disabled={saving}
                            onChange={(e) => setCopyAuthorized(e.target.checked)}
                        />
                        <span>
                            {t(
                                'Authorize playlist members to copy these tracks to their own library.',
                                'به اعضای این لیست اجازه می‌دهم این قطعات را به کتابخانهٔ خود کپی کنند.',
                            )}
                        </span>
                    </label>
                )}
                <div className="flex flex-wrap justify-end gap-2">
                    <Button type="button" variant="outline" disabled={saving} onClick={onClose}>
                        {t('Cancel', 'انصراف')}
                    </Button>
                    <Button
                        type="button"
                        data-playlist-save
                        disabled={saving || !chosen.length || !destination}
                        onClick={() => void save()}
                    >
                        {t('Add', 'افزودن')}
                        {playlist && chosen.length > 0 && ` (${chosen.length})`}
                    </Button>
                </div>
            </DialogContent>
        </Dialog>
    );
}
