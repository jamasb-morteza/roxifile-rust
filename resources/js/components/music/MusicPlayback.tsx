import { createContext, useContext, useMemo, type ReactNode } from 'react';
import { mutate, type Locale } from '../../lib/catalog-ui';
import MusicPlayerBar from './MusicPlayerBar';
import { useMusicPlayer, type MusicPlayer } from './useMusicPlayer';

type PlaybackControls = Pick<MusicPlayer, 'select' | 'togglePlay' | 'track' | 'playing' | 'loading'>;
const Playback = createContext<PlaybackControls | null>(null);

export function usePlayback() {
    const controls = useContext(Playback);
    if (!controls) throw new Error('Music requires the application player.');
    return controls;
}

export function MusicPlayback({
    children,
    locale,
    player,
}: {
    children: ReactNode;
    locale: Locale;
    player?: ReactNode;
}) {
    const playback = useMusicPlayer();
    const { select, togglePlay, track, playing, loading } = playback;
    const controls = useMemo(
        () => ({ select, togglePlay, track, playing, loading }),
        [select, togglePlay, track, playing, loading],
    );

    function completed() {
        if (track) {
            void mutate(`/media/tracks/${track.id}/plays`, 'POST', {
                listened_seconds: Math.max(1, Math.round(playback.duration || track.duration || 1)),
                completed: true,
            }).catch(() => {});
        }
        playback.events.onEnded();
    }

    return (
        <Playback.Provider value={controls}>
            {children}
            <div data-player-slot className="shrink-0">
                {player ?? (
                    <div hidden={!track}>
                        <MusicPlayerBar
                            player={{ ...playback, events: { ...playback.events, onEnded: completed } }}
                            locale={locale}
                        />
                    </div>
                )}
            </div>
        </Playback.Provider>
    );
}
