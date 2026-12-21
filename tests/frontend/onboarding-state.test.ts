import assert from 'node:assert/strict';
import { test } from 'node:test';
import {
    completedOnboardingCount,
    emptyOnboardingProgress,
    isOnboardingDismissed,
    resolveInitialOnboardingStep,
    setOnboardingDismissed,
    shouldAutoOpenOnboarding,
} from '../../resources/js/components/onboarding/onboarding-state.ts';

void test('resolveInitialOnboardingStep walks Telegram -> Drive -> Upload -> Music -> done', () => {
    const base = emptyOnboardingProgress();
    assert.equal(resolveInitialOnboardingStep(base), 'telegram');
    assert.equal(completedOnboardingCount(base), 0);

    const withTg = { ...base, hasTelegramAccount: true };
    assert.equal(resolveInitialOnboardingStep(withTg), 'drive');
    assert.equal(completedOnboardingCount(withTg), 1);

    const withDrive = { ...withTg, hasDrive: true };
    assert.equal(resolveInitialOnboardingStep(withDrive), 'upload');
    assert.equal(completedOnboardingCount(withDrive), 2);

    const withUpload = { ...withDrive, hasUploadedFile: true };
    assert.equal(resolveInitialOnboardingStep(withUpload), 'music');
    assert.equal(completedOnboardingCount(withUpload), 3);

    const done = { ...withUpload, hasMusicChannel: true };
    assert.equal(resolveInitialOnboardingStep(done), 'done');
    assert.equal(completedOnboardingCount(done), 4);
});

void test('shouldAutoOpenOnboarding opens only for fresh owners on Files root when not dismissed', () => {
    const fresh = emptyOnboardingProgress();
    assert.equal(shouldAutoOpenOnboarding({ owner: '7', isFilesRoot: true, dismissed: false, progress: fresh }), true);
    assert.equal(
        shouldAutoOpenOnboarding({ owner: null, isFilesRoot: true, dismissed: false, progress: fresh }),
        false,
    );
    assert.equal(
        shouldAutoOpenOnboarding({ owner: '7', isFilesRoot: false, dismissed: false, progress: fresh }),
        false,
    );
    assert.equal(shouldAutoOpenOnboarding({ owner: '7', isFilesRoot: true, dismissed: true, progress: fresh }), false);
    assert.equal(
        shouldAutoOpenOnboarding({
            owner: '7',
            isFilesRoot: true,
            dismissed: false,
            progress: { ...fresh, hasTelegramAccount: true },
        }),
        false,
    );
    assert.equal(
        shouldAutoOpenOnboarding({
            owner: '7',
            isFilesRoot: true,
            dismissed: false,
            progress: { ...fresh, hasUploadedFile: true },
        }),
        false,
    );
});

void test('onboarding dismissal is scoped per owner in localStorage', () => {
    const original = (globalThis as { localStorage?: Storage }).localStorage;
    const store = new Map<string, string>();
    (globalThis as { localStorage?: Partial<Storage> }).localStorage = {
        getItem: (key: string) => store.get(key) ?? null,
        setItem: (key: string, value: string) => {
            store.set(key, value);
        },
        removeItem: (key: string) => {
            store.delete(key);
        },
    };
    try {
        assert.equal(isOnboardingDismissed(null), true);
        assert.equal(isOnboardingDismissed('11'), false);
        setOnboardingDismissed('11', true);
        assert.equal(isOnboardingDismissed('11'), true);
        assert.equal(isOnboardingDismissed('22'), false);
        setOnboardingDismissed('11', false);
        assert.equal(isOnboardingDismissed('11'), false);
    } finally {
        (globalThis as { localStorage?: Storage }).localStorage = original;
    }
});
