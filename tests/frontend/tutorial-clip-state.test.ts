import assert from 'node:assert/strict';
import test from 'node:test';
import {
    TUTORIAL_SCENE_DURATION_MS,
    clampTutorialScene,
    getTutorialScenes,
    nextTutorialScene,
} from '../../resources/js/components/onboarding/tutorial-clip-state.ts';

void test('upload and music walkthroughs each provide three bilingual scenes', () => {
    assert.ok(TUTORIAL_SCENE_DURATION_MS >= 1000);
    for (const mode of ['upload', 'music'] as const) {
        const scenes = getTutorialScenes(mode);
        assert.equal(scenes.length, 3);
        for (const scene of scenes) {
            assert.ok(scene.id.length > 0);
            assert.ok(scene.titleEn.length > 0 && scene.titleFa.length > 0);
            assert.ok(scene.captionEn.length > 0 && scene.captionFa.length > 0);
        }
    }
});

void test('tutorial scene indexing clamps and wraps cleanly', () => {
    assert.equal(clampTutorialScene(-2, 3), 0);
    assert.equal(clampTutorialScene(1.9, 3), 1);
    assert.equal(clampTutorialScene(9, 3), 2);
    assert.equal(clampTutorialScene(Number.NaN, 3), 0);
    assert.equal(clampTutorialScene(2, 0), 0);

    assert.equal(nextTutorialScene(0, 3), 1);
    assert.equal(nextTutorialScene(1, 3), 2);
    assert.equal(nextTutorialScene(2, 3), 0);
    assert.equal(nextTutorialScene(0, 0), 0);
});
