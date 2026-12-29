import assert from 'node:assert/strict';
import test from 'node:test';
import { bufferedSegments } from '../../resources/js/components/music/player-state.ts';
import {
    activeLrcLineIndex,
    ambientArtworkPalette,
    buildPlaybackFaviconDataUrl,
    clearPlaybackResume,
    computeCrossfadeGains,
    EQUALIZER_PRESETS,
    formatPlaybackDocumentTitle,
    isPlaybackFormattedTitle,
    loadEqualizerPreset,
    loadPlaybackResume,
    loadVisualizerPreferences,
    OfflineMusicStore,
    parseLrcLyrics,
    parsePlaybackSyncEvent,
    resolvePlayerKeyboardAction,
    sampleVisualizerFrame,
    saveEqualizerPreset,
    savePlaybackResume,
    saveVisualizerPreferences,
    syncMediaSession,
    type KeyValueStorage,
    type MediaSessionLike,
} from '../../resources/js/lib/media-player-engine.ts';
import { createMemoryDriver } from '../../resources/js/lib/offline-storage-arch.ts';
import { Sha256 } from '../../resources/js/lib/offlineSha256.ts';

function memoryKeyValueStorage(): KeyValueStorage {
    const store = new Map<string, string>();
    return {
        getItem: (key) => store.get(key) ?? null,
        setItem: (key, value) => void store.set(key, value),
        removeItem: (key) => void store.delete(key),
    };
}

function sha256Hex(bytes: Uint8Array): string {
    const hash = new Sha256();
    hash.update(bytes);
    return hash.finish();
}

void test('playback resume isolates accounts, persists state, and parses cross-tab sync events', () => {
    const storage = memoryKeyValueStorage();
    savePlaybackResume(storage, {
        ownerKey: 'user:101',
        trackId: '42',
        positionSeconds: 95.5,
        volume: 1.4,
        repeat: 'all',
        shuffle: true,
        crossfadeSeconds: 4,
        updatedAtMs: 1700000000000,
    });

    const loaded = loadPlaybackResume(storage, 'user:101');
    assert.ok(loaded);
    assert.equal(loaded.trackId, '42');
    assert.equal(loaded.positionSeconds, 95.5);
    assert.equal(loaded.volume, 1);
    assert.equal(loaded.repeat, 'all');
    assert.equal(loaded.shuffle, true);
    assert.equal(loaded.crossfadeSeconds, 4);

    assert.equal(loadPlaybackResume(storage, 'user:202'), null);

    const synced = parsePlaybackSyncEvent(
        'roxifile.media-resume.v1:user:101',
        JSON.stringify({ ...loaded, trackId: '77', positionSeconds: 12 }),
        'user:101',
    );
    assert.equal(synced?.trackId, '77');
    assert.equal(parsePlaybackSyncEvent('roxifile.media-resume.v1:user:101', '{}', 'user:202'), null);

    clearPlaybackResume(storage, 'user:101');
    assert.equal(loadPlaybackResume(storage, 'user:101'), null);

    savePlaybackResume(storage, {
        ownerKey: 'user:101',
        trackId: '42',
        positionSeconds: 18,
        volume: 0.6,
        repeat: 'off',
        shuffle: false,
        crossfadeSeconds: 2,
        updatedAtMs: 1700000001000,
        tabId: 'tab-a',
        isPlaying: true,
        track: {
            id: '42',
            title: 'Safe Track',
            artist: 'Artist',
            album: 'Album',
            duration: 120,
            source: '/telegram/documents/8801/stream',
            artwork: '/files/14/preview',
            playlistId: '1101',
        },
    });
    const withSafeTrack = loadPlaybackResume(storage, 'user:101');
    assert.equal(withSafeTrack?.track?.source, '/telegram/documents/8801/stream');
    assert.equal(withSafeTrack?.track?.artwork, '/files/14/preview');
    assert.equal(withSafeTrack?.track?.playlistId, '1101');
    assert.equal(withSafeTrack?.tabId, 'tab-a');
    assert.equal(withSafeTrack?.isPlaying, true);

    const parsedCrossTab = parsePlaybackSyncEvent(
        'roxifile.media-resume.v1:user:101',
        JSON.stringify({
            ...withSafeTrack,
            tabId: 'tab-b',
            isPlaying: false,
            track: {
                ...withSafeTrack?.track,
                source: 'javascript:alert(1)',
                artwork: 'https://evil.example/cover.png',
            },
        }),
        'user:101',
    );
    assert.equal(parsedCrossTab?.tabId, 'tab-b');
    assert.equal(parsedCrossTab?.isPlaying, false);
    assert.equal(parsedCrossTab?.track, undefined);
});

void test('crossfade gains preserve equal power and keyboard shortcuts ignore editable elements', () => {
    const start = computeCrossfadeGains(0, 4);
    assert.ok(Math.abs(start.outgoing - 1) < 1e-6);
    assert.ok(Math.abs(start.incoming) < 1e-6);

    const mid = computeCrossfadeGains(2, 4);
    assert.ok(Math.abs(mid.outgoing * mid.outgoing + mid.incoming * mid.incoming - 1) < 1e-6);

    const end = computeCrossfadeGains(4, 4);
    assert.ok(Math.abs(end.outgoing) < 1e-6);
    assert.ok(Math.abs(end.incoming - 1) < 1e-6);

    assert.equal(resolvePlayerKeyboardAction({ key: ' ' }), 'toggle');
    assert.equal(resolvePlayerKeyboardAction({ key: 'ArrowLeft' }), 'seek-back');
    assert.equal(resolvePlayerKeyboardAction({ key: 'ArrowRight', shiftKey: true }), 'next');
    assert.equal(resolvePlayerKeyboardAction({ key: 'k' }), 'next');
    assert.equal(resolvePlayerKeyboardAction({ key: 'm' }), 'mute');
    assert.equal(resolvePlayerKeyboardAction({ key: 'f' }), 'focus-current');
    assert.equal(resolvePlayerKeyboardAction({ key: ' ', target: { tagName: 'INPUT' } }), null);
    assert.equal(resolvePlayerKeyboardAction({ key: ' ', target: { tagName: 'DIV', isContentEditable: true } }), null);
});

void test('media session, dynamic document title, and playback favicon update deterministically', () => {
    assert.equal(syncMediaSession(undefined, { title: 'Echo' }, true), false);

    const bound: Record<string, unknown> = {};
    const session: MediaSessionLike = {
        metadata: null,
        playbackState: 'none',
        setActionHandler(action, handler) {
            bound[action] = handler;
        },
    };
    let played = false;
    assert.equal(
        syncMediaSession(session, { title: 'Dawn', artist: 'Kiasmos', album: 'Blurred' }, true, {
            onPlay: () => void (played = true),
        }),
        true,
    );
    assert.equal(session.playbackState, 'playing');
    (bound.play as (() => void) | undefined)?.();
    assert.equal(played, true);

    assert.equal(
        formatPlaybackDocumentTitle('RoxiFile', { title: 'Dawn', artist: 'Kiasmos' }, true),
        '▶ Dawn — Kiasmos · RoxiFile',
    );
    assert.equal(formatPlaybackDocumentTitle('RoxiFile', { title: 'Dawn' }, false), '❚❚ Dawn · RoxiFile');
    assert.equal(
        formatPlaybackDocumentTitle('  RoxiFile  ', { title: 'Test  Song ', artist: '  A \n B  ' }, false),
        '❚❚ Test Song — A B · RoxiFile',
    );
    assert.equal(formatPlaybackDocumentTitle('', { title: 'Song', artist: 'Artist' }, true), '▶ Song — Artist');
    assert.equal(formatPlaybackDocumentTitle('  Files — RoxiFile  ', { title: '   \t\n ' }, true), 'Files — RoxiFile');
    assert.equal(isPlaybackFormattedTitle('▶ Dawn — Kiasmos · RoxiFile'), true);
    assert.equal(isPlaybackFormattedTitle('❚❚ Dawn · RoxiFile'), true);
    assert.equal(isPlaybackFormattedTitle('Files — RoxiFile'), false);
    assert.ok(buildPlaybackFaviconDataUrl(true).startsWith('data:image/svg+xml;utf8,'));
    assert.notEqual(buildPlaybackFaviconDataUrl(true), buildPlaybackFaviconDataUrl(false));
});

void test('seek buffer preserves gaps, clips to media length and ignores unavailable duration', () => {
    const spans = [
        [-1, 20],
        [40, 45],
        [80, 103],
        [105, 110],
    ];
    const ranges = {
        length: spans.length,
        start: (index: number) => spans[index][0],
        end: (index: number) => spans[index][1],
    };
    assert.deepEqual(bufferedSegments(ranges, 100), [
        { start: 0, end: 0.2 },
        { start: 0.4, end: 0.45 },
        { start: 0.8, end: 1 },
    ]);
    for (const duration of [0, -1, Infinity, NaN]) assert.deepEqual(bufferedSegments(ranges, duration), []);
    assert.deepEqual(bufferedSegments({ ...ranges, length: 0 }, 100), []);
});

void test('each waveform style and off persist only for the selected playback owner', () => {
    const storage = memoryKeyValueStorage();
    for (const mode of ['wave', 'bars', 'pulse', 'mirror', 'dots', 'off'] as const) {
        saveVisualizerPreferences(storage, 'user:1', { ...loadVisualizerPreferences(storage, 'user:1'), mode });
        assert.equal(loadVisualizerPreferences(storage, 'user:1').mode, mode);
        assert.equal(loadVisualizerPreferences(storage, 'user:2').mode, 'wave');
    }
});

void test('visualizer uses the audio signal for ribbons and pulse levels and mirrors the spectrum', () => {
    const storage = memoryKeyValueStorage();
    assert.equal(loadVisualizerPreferences(storage, 'user:1').mode, 'wave');

    saveVisualizerPreferences(storage, 'user:1', {
        mode: 'mirror',
        fftSize: 512,
        smoothing: 0.6,
        reducedMotionFallback: false,
    });
    const prefs = loadVisualizerPreferences(storage, 'user:1');
    assert.equal(prefs.mode, 'mirror');
    assert.equal(prefs.fftSize, 512);
    assert.equal(prefs.reducedMotionFallback, false);

    const td = new Uint8Array([128, 255, 0, 128]);
    const freq = new Uint8Array([255, 128, 64, 0]);
    assert.equal(sampleVisualizerFrame('off', td, freq, 16).length, 0);
    const bars = sampleVisualizerFrame('bars', td, freq, 4);
    assert.equal(bars.length, 4);
    assert.ok(bars.every((v) => v >= 0 && v <= 1));
    assert.ok(bars[0] > bars[3]);
    const wave = sampleVisualizerFrame('wave', td, freq, 4);
    assert.equal(wave[0], 0.5);
    assert.ok(wave[1] > 0.9 && wave[2] < 0.1);
    const mirror = sampleVisualizerFrame('mirror', td, freq, 12);
    assert.deepEqual(mirror, mirror.slice().reverse());
    const pulse = sampleVisualizerFrame('pulse', td, freq, 4);
    assert.deepEqual(pulse, [0, 1, 1, 0]);
    assert.deepEqual(sampleVisualizerFrame('dots', td, freq, 4), pulse);
    assert.equal(sampleVisualizerFrame('pulse', td, freq, 0, pulse), pulse);
    assert.equal(pulse.length, 0);
});

void test('OfflineMusicStore caches storage/chat tracks with progress, verifies SHA-256, resolves offline playlists, and detects corruption', async () => {
    const driver = createMemoryDriver('indexeddb');
    const store = new OfflineMusicStore(driver, '55');

    const audio1 = new Uint8Array(64).map((_, i) => (i * 7) & 0xff);
    const audio2 = new Uint8Array(48).map((_, i) => (i * 13) & 0xff);
    const sha1 = sha256Hex(audio1);
    const sha2 = sha256Hex(audio2);

    const progresses: number[] = [];
    async function* splitChunks(buf: Uint8Array): AsyncIterable<Uint8Array> {
        yield buf.slice(0, buf.length / 2);
        yield buf.slice(buf.length / 2);
    }

    await store.downloadTrack(
        {
            trackId: 't1',
            title: 'Storage Song',
            sourceKind: 'storage',
            playlistIds: ['pl-1'],
            expectedSha256: sha1,
            expectedSize: audio1.byteLength,
            mimeType: 'audio/mpeg',
        },
        splitChunks(audio1),
        (p) => progresses.push(p.percent),
    );
    assert.deepEqual(progresses, [50, 100]);

    await store.downloadTrack(
        {
            trackId: 't2',
            title: 'Channel Song',
            sourceKind: 'chat',
            playlistIds: ['pl-1'],
            expectedSha256: sha2,
            expectedSize: audio2.byteLength,
            mimeType: 'audio/ogg',
        },
        [audio2],
    );

    const verified = await store.readVerifiedTrack('t1');
    assert.deepEqual(verified.bytes, audio1);
    assert.equal(verified.record.mimeType, 'audio/mpeg');

    const pl = await store.resolveOfflinePlaylist('pl-1', ['t1', 't3', 't2']);
    assert.deepEqual(pl.availableTrackIds, ['t1', 't2']);
    assert.deepEqual(pl.missingTrackIds, ['t3']);

    const summary = await store.summarizeStorage();
    assert.equal(summary.totalTracks, 2);
    assert.equal(summary.storageTracks, 1);
    assert.equal(summary.chatTracks, 1);
    assert.equal(summary.totalBytes, 112);

    // Reject wrong checksum during download.
    await assert.rejects(
        store.downloadTrack(
            {
                trackId: 't-bad',
                title: 'Bad Digest',
                sourceKind: 'storage',
                expectedSha256: '0'.repeat(64),
                expectedSize: audio1.byteLength,
                mimeType: 'audio/mpeg',
            },
            [audio1],
        ),
        /SHA-256 verification failed/,
    );

    // Detect post-write corruption on read.
    await driver.write('55', 'music-t2.bin', new Uint8Array(audio2.byteLength));
    await assert.rejects(store.readVerifiedTrack('t2'), /SHA-256 verification failed/);

    await store.evictTrack('t2');
    const afterEvict = await store.summarizeStorage();
    assert.equal(afterEvict.totalTracks, 1);
});

void test('parseLrcLyrics and activeLrcLineIndex handle multi-tag, fractional, and unsorted LRC lines', () => {
    const raw = [
        '[ar:Test Artist]',
        '[00:12.50][01:02.00] Chorus line',
        '[00:05.0] Opening line',
        '[00:65.00] Invalid seconds ignored',
        '[00:18.250]   ',
        'Plain non-timed line ignored',
    ].join('\n');

    const lines = parseLrcLyrics(raw);
    assert.deepEqual(lines, [
        { timeSeconds: 5, text: 'Opening line' },
        { timeSeconds: 12.5, text: 'Chorus line' },
        { timeSeconds: 62, text: 'Chorus line' },
    ]);

    assert.equal(activeLrcLineIndex([], 10), -1);
    assert.equal(activeLrcLineIndex(lines, 1), -1);
    assert.equal(activeLrcLineIndex(lines, 4.9), 0);
    assert.equal(activeLrcLineIndex(lines, 13), 1);
    assert.equal(activeLrcLineIndex(lines, 99), 2);
});

void test('equalizer presets persist per owner and ambient artwork palettes remain deterministic', () => {
    assert.equal(EQUALIZER_PRESETS.flat.gains.length, 5);
    assert.deepEqual(EQUALIZER_PRESETS.flat.gains, [0, 0, 0, 0, 0]);
    assert.ok(EQUALIZER_PRESETS.bass_boost.gains[0] > 0);

    const storage = memoryKeyValueStorage();
    assert.equal(loadEqualizerPreset(storage, 'user:1'), 'flat');
    saveEqualizerPreset(storage, 'user:1', 'vocal');
    assert.equal(loadEqualizerPreset(storage, 'user:1'), 'vocal');
    assert.equal(loadEqualizerPreset(storage, 'user:2'), 'flat');
    storage.setItem('roxifile.music.eq.user:3', 'unknown-preset');
    assert.equal(loadEqualizerPreset(storage, 'user:3'), 'flat');

    const p1 = ambientArtworkPalette('Midnight Echo');
    const p2 = ambientArtworkPalette('Midnight Echo');
    assert.deepEqual(p1, p2);
    assert.match(p1.from, /^#[0-9a-f]{6}$/i);
    assert.match(p1.via, /^#[0-9a-f]{6}$/i);
    assert.match(p1.accent, /^#[0-9a-f]{6}$/i);
});
