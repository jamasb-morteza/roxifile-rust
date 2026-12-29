import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { mutate, type Locale } from '../../lib/catalog-ui';
import {
    buildPlaybackFaviconDataUrl,
    formatPlaybackDocumentTitle,
    isPlaybackFormattedTitle,
    resolvePlayerKeyboardAction,
} from '../../lib/media-player-engine';
import MusicPlayerBar from './MusicPlayerBar';
import { NowPlayingDrawer, type NowPlayingTab } from './NowPlayingDrawer';
import { useMusicPlayer, type MusicPlayer, type PlayEventReport } from './useMusicPlayer';

export const FOCUS_CURRENT_TRACK_EVENT = 'roxifile:music-focus-current';

type PlaybackControls = Pick<
    MusicPlayer,
    | 'select'
    | 'togglePlay'
    | 'track'
    | 'playing'
    | 'playingOffline'
    | 'loading'
    | 'playNextInQueue'
    | 'updateTrackMeta'
    | 'seek'
> & {
    requestFocusCurrent: () => void;
    openNowPlaying: (tab?: NowPlayingTab) => void;
};
const Playback = createContext<PlaybackControls | null>(null);

export function usePlayback() {
    const controls = useContext(Playback);
    if (!controls) throw new Error('Music requires the application player.');
    return controls;
}

export function MusicPlayback({
    children,
    locale,
    ownerKey = null,
    player,
}: {
    children: ReactNode;
    locale: Locale;
    ownerKey?: string | null;
    player?: ReactNode;
}) {
    const reportPlay = useCallback((report: PlayEventReport) => {
        if (!/^[1-9]\d*$/.test(report.track.id)) return;
        const endpoint = report.track.playlistId
            ? `/media/playlists/${report.track.playlistId}/tracks/${report.track.id}/plays`
            : `/media/tracks/${report.track.id}/plays`;
        void mutate(endpoint, 'POST', {
            listened_seconds: report.listenedSeconds,
            completed: report.completed,
            skipped: report.skipped,
        }).catch(() => {});
    }, []);

    const playback = useMusicPlayer({ ownerKey, onPlayReport: reportPlay });
    const {
        select,
        togglePlay,
        track,
        playing,
        playingOffline,
        loading,
        position,
        seek,
        step,
        toggleMute,
        playNextInQueue,
        updateTrackMeta,
    } = playback;

    const [nowPlayingOpen, setNowPlayingOpen] = useState(false);
    const [nowPlayingTab, setNowPlayingTab] = useState<NowPlayingTab>('lyrics');

    const openNowPlaying = useCallback((nextTab: NowPlayingTab = 'lyrics') => {
        setNowPlayingTab(nextTab);
        setNowPlayingOpen(true);
    }, []);

    const requestFocusCurrent = useCallback(() => {
        window.dispatchEvent(new CustomEvent(FOCUS_CURRENT_TRACK_EVENT));
    }, []);

    const controls = useMemo(
        () => ({
            select,
            togglePlay,
            track,
            playing,
            playingOffline,
            loading,
            playNextInQueue,
            updateTrackMeta,
            seek,
            requestFocusCurrent,
            openNowPlaying,
        }),
        [
            select,
            togglePlay,
            track,
            playing,
            playingOffline,
            loading,
            playNextInQueue,
            updateTrackMeta,
            seek,
            requestFocusCurrent,
            openNowPlaying,
        ],
    );

    const baseTitleRef = useRef<string>(typeof document !== 'undefined' ? document.title.trim() : 'RoxiFile');
    const lastAppliedTitleRef = useRef<string | null>(null);
    const observerRef = useRef<MutationObserver | null>(null);
    const applyingTitleRef = useRef(false);
    const originalFaviconsRef = useRef<Array<{ el: HTMLLinkElement; href: string | null; type: string | null }> | null>(
        null,
    );
    const createdFaviconRef = useRef<HTMLLinkElement | null>(null);
    const trackRef = useRef(track);
    const playingRef = useRef(playing);
    trackRef.current = track;
    playingRef.current = playing;

    const applyDocumentTitle = useCallback((nextTitle: string) => {
        if (typeof document === 'undefined') return;
        applyingTitleRef.current = true;
        try {
            if (document.title !== nextTitle) {
                document.title = nextTitle;
            }
            // Store the browser's canonical getter value so whitespace normalization cannot re-trigger the observer.
            lastAppliedTitleRef.current = document.title;
        } finally {
            observerRef.current?.takeRecords();
            applyingTitleRef.current = false;
        }
    }, []);

    useEffect(() => {
        if (!document.head) return;
        const observer = new MutationObserver(() => {
            if (applyingTitleRef.current) return;
            const current = document.title.trim();
            if (!current || current === lastAppliedTitleRef.current) return;
            if (isPlaybackFormattedTitle(current)) {
                lastAppliedTitleRef.current = document.title;
                return;
            }
            baseTitleRef.current = current;
            if (trackRef.current) {
                applyDocumentTitle(formatPlaybackDocumentTitle(current, trackRef.current, playingRef.current));
            }
        });
        observerRef.current = observer;
        observer.observe(document.head, { childList: true, characterData: true, subtree: true });
        return () => {
            observer.disconnect();
            if (observerRef.current === observer) observerRef.current = null;
        };
    }, [applyDocumentTitle]);

    useEffect(() => {
        if (!track) {
            if (lastAppliedTitleRef.current !== null && document.title === lastAppliedTitleRef.current) {
                applyDocumentTitle(baseTitleRef.current);
            }
            lastAppliedTitleRef.current = null;
            return;
        }
        applyDocumentTitle(formatPlaybackDocumentTitle(baseTitleRef.current, track, playing));
    }, [track, playing, applyDocumentTitle]);

    useEffect(() => {
        if (!document.head) return;
        const restoreFavicons = () => {
            if (createdFaviconRef.current) {
                createdFaviconRef.current.remove();
                createdFaviconRef.current = null;
            }
            for (const saved of originalFaviconsRef.current ?? []) {
                if (saved.href === null) saved.el.removeAttribute('href');
                else saved.el.setAttribute('href', saved.href);
                if (saved.type === null) saved.el.removeAttribute('type');
                else saved.el.setAttribute('type', saved.type);
            }
        };
        if (!track) {
            restoreFavicons();
            return;
        }
        const dataUrl = buildPlaybackFaviconDataUrl(playing);
        if (originalFaviconsRef.current === null) {
            const existing = Array.from(document.querySelectorAll<HTMLLinkElement>('link[rel="icon"]')).filter(
                (el) => !el.hasAttribute('data-playback-favicon'),
            );
            originalFaviconsRef.current = existing.map((el) => ({
                el,
                href: el.getAttribute('href'),
                type: el.getAttribute('type'),
            }));
        }
        if (originalFaviconsRef.current.length > 0) {
            for (const saved of originalFaviconsRef.current) {
                saved.el.setAttribute('type', 'image/svg+xml');
                saved.el.setAttribute('href', dataUrl);
            }
        } else {
            let created = createdFaviconRef.current;
            if (!created) {
                created = document.createElement('link');
                created.rel = 'icon';
                created.type = 'image/svg+xml';
                created.setAttribute('data-playback-favicon', 'true');
                document.head.appendChild(created);
                createdFaviconRef.current = created;
            }
            created.setAttribute('href', dataUrl);
        }
    }, [track, playing]);

    useEffect(() => {
        return () => {
            if (lastAppliedTitleRef.current !== null && document.title === lastAppliedTitleRef.current) {
                document.title = baseTitleRef.current;
            }
            if (createdFaviconRef.current) {
                createdFaviconRef.current.remove();
                createdFaviconRef.current = null;
            }
            for (const saved of originalFaviconsRef.current ?? []) {
                if (saved.href === null) saved.el.removeAttribute('href');
                else saved.el.setAttribute('href', saved.href);
                if (saved.type === null) saved.el.removeAttribute('type');
                else saved.el.setAttribute('type', saved.type);
            }
        };
    }, []);

    useEffect(() => {
        if (!track) return;
        const onKeyDown = (event: KeyboardEvent) => {
            if (event.defaultPrevented) return;
            if (document.querySelector('dialog[open], [role="dialog"]')) return;
            const target = event.target instanceof HTMLElement ? event.target : null;
            if (target) {
                const tag = target.tagName.toUpperCase();
                if (
                    tag === 'INPUT' ||
                    tag === 'TEXTAREA' ||
                    tag === 'SELECT' ||
                    tag === 'BUTTON' ||
                    tag === 'A' ||
                    target.isContentEditable
                ) {
                    return;
                }
            }
            const action = resolvePlayerKeyboardAction({
                key: event.key,
                shiftKey: event.shiftKey,
                ctrlKey: event.ctrlKey,
                metaKey: event.metaKey,
                altKey: event.altKey,
                target,
            });
            if (!action) return;
            const onMusicRoute = window.location.pathname === '/music';
            if (
                !onMusicRoute &&
                (action === 'toggle' ||
                    action === 'seek-back' ||
                    action === 'seek-forward' ||
                    action === 'focus-current')
            ) {
                return;
            }
            event.preventDefault();
            switch (action) {
                case 'toggle':
                    togglePlay();
                    break;
                case 'seek-back':
                    seek(position - 5);
                    break;
                case 'seek-forward':
                    seek(position + 5);
                    break;
                case 'prev':
                    step(-1);
                    break;
                case 'next':
                    step(1);
                    break;
                case 'mute':
                    toggleMute();
                    break;
                case 'focus-current':
                    requestFocusCurrent();
                    break;
            }
        };
        window.addEventListener('keydown', onKeyDown);
        return () => window.removeEventListener('keydown', onKeyDown);
    }, [track, togglePlay, seek, position, step, toggleMute, requestFocusCurrent]);

    return (
        <Playback.Provider value={controls}>
            {children}
            <div data-player-slot className="shrink-0">
                {player ?? (
                    <>
                        <div hidden={!track}>
                            <MusicPlayerBar
                                player={playback}
                                locale={locale}
                                onFocusCurrent={requestFocusCurrent}
                                onOpenNowPlaying={openNowPlaying}
                            />
                        </div>
                        {track && (
                            <NowPlayingDrawer
                                open={nowPlayingOpen}
                                initialTab={nowPlayingTab}
                                player={playback}
                                locale={locale}
                                onClose={() => setNowPlayingOpen(false)}
                            />
                        )}
                    </>
                )}
            </div>
        </Playback.Provider>
    );
}
