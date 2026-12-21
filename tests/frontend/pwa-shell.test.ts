import assert from 'node:assert/strict';
import test from 'node:test';
import {
    extractStaticAssetUrlsFromShellHtml,
    isCacheableStaticAsset,
    registerPwaServiceWorker,
    requestServiceWorkerUpdate,
} from '../../resources/js/lib/pwa-shell.ts';

void test('PWA cache policy allows versioned static shell assets only and refuses private plaintext routes', () => {
    assert.equal(isCacheableStaticAsset('/build/assets/app-1234.js'), true);
    assert.equal(isCacheableStaticAsset('/manifest.webmanifest'), true);
    assert.equal(isCacheableStaticAsset('/favicon.ico'), true);
    assert.equal(isCacheableStaticAsset('/offline-shell'), true);

    assert.equal(isCacheableStaticAsset('/api/v1/files'), false);
    assert.equal(isCacheableStaticAsset('/files/7/download'), false);
    assert.equal(isCacheableStaticAsset('/files/7/preview'), false);
    assert.equal(isCacheableStaticAsset('/search/results'), false);
    assert.equal(isCacheableStaticAsset('/sharing/links'), false);
    assert.equal(isCacheableStaticAsset('/account'), false);
    assert.equal(isCacheableStaticAsset('/build/assets/app-1234.js', 'POST'), false);
    assert.equal(isCacheableStaticAsset('/build/assets/app-1234.js', 'GET', true), false);
});

void test('extractStaticAssetUrlsFromShellHtml extracts only safe deduplicated build assets', () => {
    const html = `
        <link rel="stylesheet" href="/build/assets/app-abc.css">
        <script type="module" src="/build/assets/app-def.js"></script>
        <script type="module" src="/build/assets/app-def.js"></script>
        <link rel="stylesheet" href="/build/assets/../secret.css">
        <script src="/api/v1/private.js"></script>
        <link rel="icon" href="/favicon.ico">
    `;
    assert.deepEqual(extractStaticAssetUrlsFromShellHtml(html), [
        '/build/assets/app-abc.css',
        '/build/assets/app-def.js',
    ]);
});

void test('PWA registration and update signaling degrade safely across environments', async () => {
    assert.equal(await registerPwaServiceWorker(undefined), null);

    let registeredUrl = '';
    let posted: unknown = null;
    const reg = await registerPwaServiceWorker({
        async register(url) {
            registeredUrl = url;
            return {
                waiting: {
                    postMessage(msg) {
                        posted = msg;
                    },
                },
            };
        },
    });
    assert.equal(registeredUrl, '/sw.js');
    assert.equal(requestServiceWorkerUpdate(reg), true);
    assert.deepEqual(posted, { type: 'SKIP_WAITING' });
    assert.equal(requestServiceWorkerUpdate({ waiting: null }), false);
});
