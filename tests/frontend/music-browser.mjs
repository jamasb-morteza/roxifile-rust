import { chooseLocale, chooseTheme, runDesignUXAudit } from './ux-audit-browser.mjs';
// Isolated UI design fixture. Builds only under a temporary directory, never public/build.
import assert from 'node:assert/strict';
import { createGalleryMedia } from './gallery-media-fixture.mjs';
import { runGalleryChecks } from './gallery-browser-checks.mjs';
import { runSharingChecks } from './sharing-browser-checks.mjs';
import { createServer } from 'node:http';
import { spawn, execFileSync } from 'node:child_process';
import { mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve, extname } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
const temp = await mkdtemp(join(tmpdir(), 'roxifile-music-design-'));
const profile = join(temp, 'profile');
const root = join(temp, 'build');
const evidence = join(tmpdir(), 'roxifile-music-evidence-' + process.pid);
await import('node:fs/promises').then((fs) => fs.mkdir(evidence, { recursive: true }));
execFileSync(
    'node_modules/.bin/vp',
    ['build', '--config', 'tests/frontend/music-fixture/vite.config.ts', '--outDir', root],
    { stdio: 'inherit' },
);
const html = await readFile(join(root, 'index.html'), 'utf8');
const galleryMedia = createGalleryMedia();
let failure;
let toneRequests = 0;
function wav(id) {
    // Original generated test tones, not music recordings. 30 seconds, mono PCM.
    const rate = 8000,
        samples = rate * 30,
        data = Buffer.alloc(44 + samples * 2);
    data.write('RIFF');
    data.writeUInt32LE(data.length - 8, 4);
    data.write('WAVEfmt ', 8);
    data.writeUInt32LE(16, 16);
    data.writeUInt16LE(1, 20);
    data.writeUInt16LE(1, 22);
    data.writeUInt32LE(rate, 24);
    data.writeUInt32LE(rate * 2, 28);
    data.writeUInt16LE(2, 32);
    data.writeUInt16LE(16, 34);
    data.write('data', 36);
    data.writeUInt32LE(samples * 2, 40);
    for (let i = 0; i < samples; i++)
        data.writeInt16LE(Math.round(6000 * Math.sin((i * 2 * Math.PI * (220 + id * 13)) / rate)), 44 + i * 2);
    return data;
}
const send = (res, status, data, headers = {}) => {
    res.writeHead(status, { 'Content-Type': 'application/json', ...headers });
    res.end(JSON.stringify(data));
};
const server = createServer(async (req, res) => {
    try {
        const u = new URL(req.url, 'http://127.0.0.1');
        if (u.pathname.startsWith('/assets/')) {
            const file = resolve(root, '.' + u.pathname);
            assert.ok(file.startsWith(root + '/'));
            res.writeHead(200, {
                'Content-Type':
                    { '.js': 'text/javascript', '.css': 'text/css', '.mjs': 'text/javascript' }[extname(file)] ??
                    'application/octet-stream',
            });
            res.end(await readFile(file));
            return;
        }
        if (galleryMedia.serve(req, res, u)) return;
        const tone = /^\/tones\/(\d+)\.wav$/.exec(u.pathname);
        if (tone) {
            toneRequests++;
            const data = wav(Number(tone[1]));
            const range = /^bytes=(\d+)-(\d*)$/.exec(req.headers.range ?? '');
            if (range) {
                const start = Number(range[1]),
                    end = Math.min(data.length - 1, range[2] ? Number(range[2]) : data.length - 1);
                if (start > end) {
                    res.writeHead(416, { 'Content-Range': 'bytes */' + data.length });
                    res.end();
                    return;
                }
                res.writeHead(206, {
                    'Content-Type': 'audio/wav',
                    'Accept-Ranges': 'bytes',
                    'Content-Range': 'bytes ' + start + '-' + end + '/' + data.length,
                    'Content-Length': end - start + 1,
                });
                res.end(data.subarray(start, end + 1));
            } else {
                res.writeHead(200, {
                    'Content-Type': 'audio/wav',
                    'Accept-Ranges': 'bytes',
                    'Content-Length': data.length,
                });
                res.end(data);
            }
            return;
        }
        if (
            u.pathname === '/music' ||
            u.pathname === '/files' ||
            u.pathname === '/gallery' ||
            u.pathname === '/sharing' ||
            u.pathname === '/workspaces'
        ) {
            const music = u.pathname === '/music';
            const gallery = u.pathname === '/gallery';
            const sharing = u.pathname === '/sharing',
                workspace = u.pathname === '/workspaces';
            const page = {
                component: music
                    ? 'MusicFixture/Library'
                    : gallery
                      ? 'GalleryFixture/Library'
                      : sharing
                        ? 'SharingFixture/Links'
                        : workspace
                          ? 'SharingFixture/Workspaces'
                          : 'Files/Index',
                props: music
                    ? {
                          view: u.searchParams.get('view') ?? 'all',
                          collectionId: u.searchParams.get('collection') ?? undefined,
                          errors: {},
                      }
                    : gallery
                      ? {
                            view: u.searchParams.get('view') ?? 'photos',
                            albumId: u.searchParams.get('album') ?? undefined,
                            fixtureStatus: u.searchParams.get('status') ?? 'ready',
                            sizes: galleryMedia.sizes,
                            errors: {},
                        }
                      : sharing || workspace
                        ? {
                              view: u.searchParams.get('view') ?? 'outgoing',
                              workspaceId: u.searchParams.get('id') ?? undefined,
                              errors: {},
                          }
                        : { directory: null, trash: false, collection: null, errors: {} },
                url: u.pathname + u.search,
                version: 'music-design-fixture',
                clearHistory: false,
                encryptHistory: false,
            };
            if (req.headers['x-inertia']) send(res, 200, page, { 'X-Inertia': 'true', Vary: 'X-Inertia' });
            else {
                res.writeHead(200, { 'Content-Type': 'text/html' });
                res.end(html.replace('__FIXTURE_PAGE__', JSON.stringify(page)));
            }
            return;
        }
        if (u.pathname === '/transfers/status') {
            send(res, 200, {
                owner: '9007199254740993',
                connections: ['42'],
                uploads: [],
                downloads: [
                    {
                        object_id: '9007199254740995',
                        file_id: '7',
                        name: 'sample.bin',
                        state: 'ready',
                        total_bytes: '10',
                        confirmed_bytes: '10',
                        retry_seconds: null,
                        retry_remaining_ms: null,
                        flood_remaining_ms: null,
                    },
                ],
                truncated: false,
            });
            return;
        }
        if (u.pathname === '/directories' || u.pathname === '/files/verified') {
            send(res, 200, { data: [], next_cursor: null });
            return;
        }
        if (u.pathname === '/files/offline-owner') {
            send(res, 200, { owner: '9007199254740993' });
            return;
        }
        if (u.pathname === '/favicon.ico') {
            res.writeHead(204);
            res.end();
            return;
        }
        send(res, 404, { error: 'unknown fixture route' });
    } catch (error) {
        failure = error;
        if (!res.headersSent) send(res, 500, { error: String(error) });
        else res.destroy();
    }
});
await new Promise((r) => server.listen(0, '127.0.0.1', r));
const base = 'http://127.0.0.1:' + server.address().port;
const launchBrowser = () =>
    spawn(
        process.env.CHROMIUM ?? 'chromium',
        [
            '--headless',
            '--disable-gpu',
            '--disable-dev-shm-usage',
            '--no-first-run',
            '--no-default-browser-check',
            '--disable-background-networking',
            '--remote-debugging-address=127.0.0.1',
            '--remote-debugging-port=0',
            '--user-data-dir=' + profile,
            '--window-size=1280,900',
            'about:blank',
        ],
        { stdio: ['ignore', 'ignore', 'pipe'] },
    );
let child;
let stderr = '';
let ws;
const pending = new Map();
let sequence = 0;
const runtimeErrors = [];
async function connectBrowser() {
    stderr = '';
    child = launchBrowser();
    child.stderr.on('data', (d) => {
        stderr = (stderr + d).slice(-4096);
    });
    let port;
    for (let i = 0; i < 100; i++) {
        try {
            port = (await readFile(join(profile, 'DevToolsActivePort'), 'utf8')).split('\n')[0];
            break;
        } catch {
            if (child.exitCode !== null) throw new Error(stderr);
            await sleep(100);
        }
    }
    assert.ok(port, 'Chromium debugger did not start');
    const tabs = await (await fetch('http://127.0.0.1:' + port + '/json/list')).json();
    ws = new WebSocket(tabs.find((t) => t.type === 'page').webSocketDebuggerUrl);
    await new Promise((ok, fail) => {
        ws.addEventListener('open', ok, { once: true });
        ws.addEventListener('error', fail, { once: true });
    });
    ws.addEventListener('message', (e) => {
        const msg = JSON.parse(e.data);
        if (msg.id) {
            const p = pending.get(msg.id);
            pending.delete(msg.id);
            if (msg.error) p?.reject(Error(JSON.stringify(msg.error)));
            else p?.resolve(msg.result);
        }
        if (msg.method === 'Runtime.exceptionThrown')
            runtimeErrors.push(
                msg.params.exceptionDetails.text + ' ' + (msg.params.exceptionDetails.exception?.description ?? ''),
            );
    });
}
function cdp(method, params = {}) {
    return new Promise((resolve, reject) => {
        const id = ++sequence;
        pending.set(id, { resolve, reject });
        ws.send(JSON.stringify({ id, method, params }));
    });
}
async function evaluate(expression) {
    const r = await cdp('Runtime.evaluate', { expression, returnByValue: true, awaitPromise: true });
    if (r.exceptionDetails) throw Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text);
    return r.result.value;
}
async function wait(expression, attempts = 100) {
    for (let i = 0; i < attempts; i++) {
        if (await evaluate(expression)) return;
        await sleep(100);
    }
    throw Error(
        'Timed out: ' +
            expression +
            '\n' +
            (await evaluate('document.body.innerText')) +
            '\n' +
            'Fixture server failure: ' +
            String(failure) +
            '\n' +
            runtimeErrors.join('\n'),
    );
}

const player = 'document.querySelector("[data-music-player]")';
const audio = player + '.querySelector("audio")';
const button = (name, scope = 'document') =>
    'Array.from(' +
    scope +
    '.querySelectorAll("button")).find(b=>b.getAttribute("aria-label")===' +
    JSON.stringify(name) +
    '||b.textContent.trim()===' +
    JSON.stringify(name) +
    ')';
async function click(name, scope = 'document') {
    if (name === 'فارسی' || name === 'English') return chooseLocale({ evaluate, wait }, name === 'فارسی' ? 'fa' : 'en');
    const b = button(name, scope);
    await wait('Boolean(' + b + ') && !' + b + '.disabled');
    const clicked = await cdp('Runtime.evaluate', {
        expression: b + '.click()',
        userGesture: true,
        returnByValue: true,
    });
    if (clicked.exceptionDetails)
        throw Error(clicked.exceptionDetails.exception?.description ?? clicked.exceptionDetails.text);
}
async function screenshot(name) {
    await writeFile(
        join(evidence, name + '.png'),
        Buffer.from((await cdp('Page.captureScreenshot', { format: 'png' })).data, 'base64'),
    );
}
async function search(value) {
    await evaluate(
        '(()=>{const e=document.querySelector("main input[type=search]");Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,"value").set.call(e,' +
            JSON.stringify(value) +
            ');e.dispatchEvent(new Event("input",{bubbles:true}));})()',
    );
}
try {
    await connectBrowser();
    await cdp('Page.enable');
    await cdp('Runtime.enable');
    await cdp('Page.navigate', { url: base + '/music' });
    await wait('document.querySelectorAll("[data-music-track]").length===20');
    assert.equal(await evaluate(audio + '.paused'), true);
    assert.equal(toneRequests, 0, 'no autoplay');
    await screenshot('music-library-desktop');
    await search('Paper planes');
    await wait('document.querySelectorAll("[data-music-track]").length===1');
    await search('no such track');
    await wait('document.body.innerText.includes("No matching tracks")');
    await search('');
    await wait('document.querySelectorAll("[data-music-track]").length===20');
    await click('Next', 'document.querySelector("main")');
    await wait('document.querySelectorAll("[data-music-track]").length===6');
    await click('Previous', 'document.querySelector("main")');
    await wait('document.querySelectorAll("[data-music-track]").length===20');
    await click('Play: Paper planes', 'document.querySelector("main")');
    await wait(
        audio +
            '.currentTime>0 && !' +
            audio +
            '.paused && document.querySelector(`[data-music-track="2"]`).getAttribute("aria-current")==="true"',
    );
    await evaluate(
        'window.__musicAudio=' +
            audio +
            ';window.__transfer=document.querySelector("[data-transfer-slot] aside"); true;',
    );
    await wait(
        '!!' +
            player +
            '.querySelector("[data-wave-seek] canvas") && !!' +
            player +
            '.querySelector("[data-buffered-range]")',
    );
    assert.equal(
        await evaluate(player + '.offsetHeight<=56 && !!' + player + '.querySelector("[data-player-crossfade]")'),
        true,
    );
    await click('Pause', player);
    await wait(audio + '.paused');
    await evaluate(
        '(()=>{const e=' +
            player +
            '.querySelector("input[aria-label=Seek]");Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,"value").set.call(e,"12");e.dispatchEvent(new Event("input",{bubbles:true}));})()',
    );
    await wait('Math.abs(' + audio + '.currentTime-12)<0.2');
    // Model a seek across two disjoint cached regions on the real, paused 30s player.
    await evaluate(`(() => {
        const element = ${audio};
        Object.defineProperty(element, 'buffered', { configurable: true, value: {
            length: 2, start: i => [0, 15][i], end: i => [6, 21][i],
        } });
        element.dispatchEvent(new Event("progress"));
    })()`);
    await wait(`${player}.querySelector('[data-buffered-label]')?.textContent==='40%'`);
    assert.deepEqual(
        await evaluate(
            `Array.from(${player}.querySelectorAll('[data-buffered-range]'),r=>[parseFloat(r.style.left),Math.round(parseFloat(r.style.width))])`,
        ),
        [
            [0, 20],
            [50, 20],
        ],
    );
    assert.ok(
        await evaluate(
            `${player}.querySelector('[aria-label=Seek]').getAttribute("aria-valuetext").includes("40% buffered")`,
        ),
    );
    await evaluate(`(() => {
        const element = ${audio};
        delete element.buffered;
        element.dispatchEvent(new Event("progress"));
        const seek = ${player}.querySelector('[aria-label=Seek]');
        seek.focus();
        seek.dispatchEvent(new KeyboardEvent('keydown',{key:'ArrowRight',bubbles:true,cancelable:true}));
    })()`);
    await wait('Math.abs(' + audio + '.currentTime-17)<0.2');
    await click('Play', player);
    await wait('!' + audio + '.paused && ' + audio + '.currentTime>12');
    await click('Queue', player);
    await wait('!!' + player + '.querySelector(`section[aria-label="Playback queue"]`)');
    await screenshot('music-queue-desktop');
    await click('Close panel', player);
    await click('Next track', player);
    await wait(audio + '.src.endsWith(".wav") && !' + audio + '.paused && !' + audio + '.src.endsWith("/2.wav")');
    await click('Previous track', player);
    await wait(audio + '.src.endsWith("/2.wav") && !' + audio + '.paused');
    await click('Player options', player);
    await click('Shuffle', player);
    assert.equal(await evaluate(button('Shuffle', player) + '.getAttribute("aria-pressed")'), 'true');
    await click('Repeat: Off', player);
    await wait('Boolean(' + button('Repeat: All', player) + ')');
    await click('Advanced waveform settings', player);
    await wait('!!' + player + '.querySelector("[data-wave-seek] canvas")');
    await wait(
        '(()=>{const c=' +
            player +
            '.querySelector("[data-wave-seek] canvas");const d=c.getContext("2d").getImageData(0,0,c.width,c.height).data;let y=new Set();for(let i=3;i<d.length;i+=4)if(d[i])y.add(Math.floor(i/4/c.width));return y.size>10;})()',
    );
    for (const mode of ['pulse', 'dots', 'bars', 'mirror', 'off', 'wave']) {
        await evaluate(`${player}.querySelector('[data-visualizer-mode="${mode}"]').click()`);
        await wait(`${player}.querySelector('[data-visualizer-mode="${mode}"]').getAttribute("aria-pressed")==="true"`);
        assert.equal(await evaluate('!!' + player + '.querySelector("[data-wave-seek] canvas")'), mode !== 'off');
        assert.equal(await evaluate('!!' + player + '.querySelector("[data-wave-seek] [data-buffered-range]")'), true);
    }
    await screenshot('music-waveform-desktop');
    await cdp('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value: 'reduce' }] });
    await sleep(100);
    const still = await evaluate(player + '.querySelector("[data-wave-seek] canvas").toDataURL()');
    await sleep(200);
    assert.equal(await evaluate(player + '.querySelector("[data-wave-seek] canvas").toDataURL()'), still);
    await cdp('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value: 'no-preference' }] });
    await click('Close panel', player);
    await evaluate('document.querySelector(`aside a[href="/files"]`).click()');
    await wait('location.pathname==="/files" && document.body.innerText.includes("This folder is empty.")');
    assert.equal(await evaluate(audio + '===window.__musicAudio && !' + audio + '.paused'), true);
    assert.equal(await evaluate('document.querySelector("[data-transfer-slot] aside")===window.__transfer'), true);
    await evaluate('document.querySelector("header [data-workspace-id=\\"music\\"]")?.click()');
    await wait('location.pathname==="/music" && !!document.querySelector("[data-music-track]")');
    assert.equal(await evaluate(audio + '===window.__musicAudio && !' + audio + '.paused'), true);
    await click('Current track', 'document.querySelector("main")');
    await wait('document.activeElement?.getAttribute("data-music-track")==="2"');
    await evaluate('document.querySelector(`aside a[href="/music?view=favorites"]`).click()');
    await wait('location.search.includes("favorites")&&document.querySelectorAll("[data-music-track]").length===1');
    await evaluate('document.querySelector(`aside a[href="/music?view=playlist&collection=desk"]`).click()');
    await wait(
        'location.search.includes("collection=desk")&&document.querySelectorAll("[data-music-track]").length===3',
    );
    await evaluate('document.querySelector("[data-transfer-slot] aside > button").click()');
    await wait('document.querySelector("[data-transfer-slot] aside > button").getAttribute("aria-expanded")==="true"');
    const fit =
        '(()=>{const a=document.querySelector("[data-shell-content]").getBoundingClientRect(),b=document.querySelector("[data-player-slot]").getBoundingClientRect(),c=document.querySelector("[data-transfer-slot]").getBoundingClientRect();return a.bottom<=b.top+1&&b.bottom<=c.top+1&&c.bottom<=innerHeight+1;})()';
    assert.equal(await evaluate(fit), true);
    await screenshot('music-transfer-desktop');
    await evaluate('document.querySelector("[data-transfer-slot] aside > button").click()');
    await cdp('Emulation.setDeviceMetricsOverride', { width: 390, height: 844, deviceScaleFactor: 1, mobile: false });
    await click('فارسی');
    await wait('document.documentElement.dir==="rtl"&&innerWidth===390');
    assert.equal(await evaluate(fit), true);
    assert.equal(
        await evaluate(
            'document.querySelector("[data-shell-content]").scrollWidth<=document.querySelector("[data-shell-content]").clientWidth&&' +
                player +
                '.scrollWidth<=' +
                player +
                '.clientWidth',
        ),
        true,
    );
    await screenshot('music-rtl-mobile');
    await chooseTheme({ evaluate, wait }, 'dark');
    await wait('document.documentElement.classList.contains("dark")');
    // Button text color is animated by the starter kit. Capture after the transition.
    await sleep(300);
    await screenshot('music-dark-rtl-mobile');
    await click('صف پخش', player);
    await evaluate('document.querySelector("[data-transfer-slot] aside > button").click()');
    await wait('document.querySelector("[data-transfer-slot] aside > button").getAttribute("aria-expanded")==="true"');
    assert.equal(await evaluate(fit), true);
    assert.ok(await evaluate('document.querySelector("[data-shell-content]").clientHeight>0'));
    await screenshot('music-rtl-mobile-queue-transfers');

    await runGalleryChecks({
        evaluate,
        wait,
        click,
        cdp,
        screenshot,
        search,
        fit,
        audio,
        player,
        base,
        temp,
        galleryMedia,
        sleep,
    });
    await runSharingChecks({ evaluate, wait, click, cdp, screenshot, base, sleep, fit });
    await evaluate('window.dispatchEvent(new Event("roxifile:offline-owner-change"))');
    await wait(audio + '.paused && !' + audio + '.getAttribute("src")');
    assert.equal(failure, undefined);
    assert.deepEqual(runtimeErrors, []);
    console.log(
        'PASS: isolated Music design fixture, real audio playback/seek/queue/next/previous, search/pagination, waveform, persistent audio and transfer DOM over Inertia Files/Music navigation, favorites/playlist views, focus-current, no overlap, RTL/dark mobile, scope reset. Screenshots: ' +
            evidence,
    );
    await runDesignUXAudit({ cdp, evaluate, wait, base, evidence, sleep });
    assert.deepEqual(runtimeErrors, []);
} finally {
    ws?.close();
    child?.kill('SIGTERM');
    server.closeAllConnections();
    await new Promise((r) => server.close(r));
    await sleep(250);
    await rm(temp, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
}
