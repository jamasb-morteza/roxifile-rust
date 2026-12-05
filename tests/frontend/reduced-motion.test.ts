import assert from 'node:assert/strict';
import test from 'node:test';
import { watchReducedMotion } from '../../resources/js/lib/reduced-motion.ts';

void test('tracks reduced-motion changes and removes the media listener on cleanup', () => {
    let registered: ((event: MediaQueryListEvent) => void) | undefined;
    let removed = false;
    const query = {
        matches: false,
        addEventListener: (_type: string, listener: (event: MediaQueryListEvent) => void) => {
            registered = listener;
        },
        removeEventListener: (_type: string, listener: (event: MediaQueryListEvent) => void) => {
            assert.equal(listener, registered);
            registered = undefined;
            removed = true;
        },
    } as unknown as MediaQueryList;
    const changes: boolean[] = [];
    const cleanup = watchReducedMotion(query, (reduced) => changes.push(reduced));
    registered?.({ matches: true } as MediaQueryListEvent);
    cleanup();

    assert.deepEqual(changes, [false, true]);
    assert.equal(removed, true);
    assert.equal(registered, undefined);
});
