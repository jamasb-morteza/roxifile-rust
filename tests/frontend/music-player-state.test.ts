import test from 'node:test';
import assert from 'node:assert/strict';
import { nextTrack, shuffleQueue, timeLabel } from '../../resources/js/components/music/player-state.ts';
void test('queue respects explicit boundaries and repeat modes', () => {
    const q = ['a', 'b', 'c'];
    assert.equal(nextTrack(q, 'a', 1, 'off'), 'b');
    assert.equal(nextTrack(q, 'c', 1, 'off'), null);
    assert.equal(nextTrack(q, 'a', -1, 'all'), 'c');
    assert.equal(nextTrack(q, 'c', 1, 'all'), 'a');
    assert.equal(nextTrack(q, 'b', 1, 'one', true), 'b');
    assert.equal(nextTrack(q, 'b', 1, 'one'), 'c');
    assert.equal(nextTrack([], 'b', 1, 'all'), null);
});
void test('shuffle keeps current identity and all tracks exactly once', () => {
    const q = ['a', 'b', 'c', 'd'];
    const shuffled = shuffleQueue(q, 'c', () => 0);
    assert.equal(shuffled[0], 'c');
    assert.deepEqual([...shuffled].sort(), q);
    assert.deepEqual(q, ['a', 'b', 'c', 'd']);
});
void test('duration formatting rejects unknown or nonfinite media time', () => {
    assert.equal(timeLabel(null), '—');
    assert.equal(timeLabel(Infinity), '—');
    assert.equal(timeLabel(-1), '—');
    assert.equal(timeLabel(65.9), '1:05');
});
