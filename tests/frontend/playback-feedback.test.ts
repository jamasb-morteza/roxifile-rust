import assert from 'node:assert/strict';
import test from 'node:test';
import {
    bufferedMs,
    watchPlayback,
    feedbackPath,
    type PlaybackSample,
} from '../../resources/js/lib/playback-feedback.ts';

function media(ranges: [number, number][], currentTime: number, duration: number, playbackRate = 1) {
    return {
        buffered: { length: ranges.length, start: (i: number) => ranges[i][0], end: (i: number) => ranges[i][1] },
        currentTime,
        duration,
        playbackRate,
    };
}
void test('buffer uses contiguous playable time at the current position, not later disjoint ranges', () => {
    assert.equal(
        bufferedMs(
            media(
                [
                    [0, 2],
                    [4, 8],
                ],
                1,
                10,
            ),
        ),
        1000,
    );
    assert.equal(
        bufferedMs(
            media(
                [
                    [0, 2],
                    [4, 8],
                ],
                3,
                10,
            ),
        ),
        0,
    );
    assert.equal(
        bufferedMs(
            media(
                [
                    [0, 2],
                    [4, 8],
                ],
                5,
                10,
                2,
            ),
        ),
        1500,
    );
});
void test('fully buffered tail is safe and measurements remain bounded', () => {
    assert.equal(bufferedMs(media([[0, 1]], 0.9, 1)), 60000);
    assert.equal(bufferedMs(media([[0, 500]], 1, 1000)), 60000);
    assert.equal(bufferedMs(media([], 0, NaN)), 0);
});

void test('measures waiting time, ignores buffered network stalls, ends seek waits, and stops on pause or cleanup', async (t) => {
    let now = 0;
    t.mock.method(performance, 'now', () => now);
    let timer: (() => void) | undefined;
    const savedWindow = Object.getOwnPropertyDescriptor(globalThis, 'window');
    Object.defineProperty(globalThis, 'window', {
        configurable: true,
        value: {
            setInterval(fn: () => void) {
                timer = fn;
                return 1;
            },
            clearInterval() {
                timer = undefined;
            },
        },
    });
    try {
        const player = Object.assign(new EventTarget(), media([[0, 10]], 1, 20), {
            paused: true,
            ended: false,
            error: null,
            readyState: 4,
        });
        const samples: PlaybackSample[] = [];
        let signal: AbortSignal | undefined;
        const stop = watchPlayback(player as unknown as HTMLAudioElement, async (sample, s) => {
            samples.push(sample);
            signal = s;
        });
        const flush = async () => {
            await Promise.resolve();
            await Promise.resolve();
            await Promise.resolve();
        };
        timer?.();
        assert.equal(samples.length, 0);
        player.paused = false;
        player.dispatchEvent(new Event('play'));
        await flush();
        now = 100;
        player.dispatchEvent(new Event('playing'));
        now = 4000;
        timer?.();
        await flush();
        assert.equal(samples.at(-1)?.wait_ms, 100);
        now = 4200;
        player.dispatchEvent(new Event('stalled'));
        now = 8000;
        timer?.();
        await flush();
        assert.equal(samples.at(-1)?.wait_ms, 0);
        now = 8200;
        player.dispatchEvent(new Event('seeking'));
        now = 8300;
        player.dispatchEvent(new Event('seeked'));
        now = 12000;
        timer?.();
        await flush();
        assert.equal(samples.at(-1)?.wait_ms, 100);
        now = 12200;
        player.dispatchEvent(new Event('waiting'));
        now = 16000;
        timer?.();
        await flush();
        assert.equal(samples.at(-1)?.wait_ms, 3800);
        player.paused = true;
        player.dispatchEvent(new Event('pause'));
        const count = samples.length;
        now = 20000;
        timer?.();
        assert.equal(samples.length, count);
        stop();
        assert.equal(signal?.aborted, true);
        assert.equal(timer, undefined);
        player.paused = false;
        player.dispatchEvent(new Event('play'));
        assert.equal(samples.length, count);
    } finally {
        if (savedWindow) Object.defineProperty(globalThis, 'window', savedWindow);
        else Reflect.deleteProperty(globalThis, 'window');
    }
});

void test('feedback targets only a storage preview and preserves its version pin', () => {
    assert.equal(
        feedbackPath('/files/123/preview?version=2&object=99'),
        '/files/123/playback-feedback?version=2&object=99',
    );
    for (const source of [
        'https://outside.test/files/123/preview',
        '//outside.test/files/123/preview',
        'blob:abc',
        '/files/0/preview',
        '/files/2/download',
        '/files/2/preview#other',
    ]) {
        assert.equal(feedbackPath(source), null);
    }
});
