// Real built React/Inertia assets against a synthetic loopback TUS contract.
import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { createHash } from 'node:crypto';
import { spawn } from 'node:child_process';
import { mkdtemp, readFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve, extname } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
const root = resolve('public/build');
const manifest = JSON.parse(await readFile(join(root, 'manifest.json'), 'utf8'));
const app = manifest['resources/js/app.tsx'];
const id = '12345678-1234-4321-8765-123456789abc';
const size = 1048579;
let upload = null,
    creations = 0,
    heads = 0,
    patches = [],
    blocked = true,
    dropped = false,
    verified = false;
let failure;
const send = (res, status, data, headers = {}) => {
    res.writeHead(status, { 'Content-Type': 'application/json', ...headers });
    res.end(JSON.stringify(data));
};
const tus = (res, status, headers = {}) => {
    res.writeHead(status, { 'Tus-Resumable': '1.0.0', ...headers });
    res.end();
};
const server = createServer(async (req, res) => {
    try {
        const path = new URL(req.url, 'http://127.0.0.1').pathname;
        if (path.startsWith('/build/')) {
            const file = resolve(root, path.slice(7));
            assert.ok(file.startsWith(root + '/'));
            res.writeHead(200, {
                'Content-Type':
                    { '.js': 'text/javascript', '.mjs': 'text/javascript', '.css': 'text/css' }[extname(file)] ??
                    'application/octet-stream',
            });
            res.end(await readFile(file));
            return;
        }
        if (path === '/files') {
            const page = {
                component: 'Files/Index',
                props: { directory: null, trash: false, collection: null, errors: {} },
                url: '/files',
                version: 'fixture',
                clearHistory: false,
                encryptHistory: false,
            };
            res.writeHead(200, { 'Content-Type': 'text/html' });
            res.end(
                '<!doctype html><html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><meta name="csrf-token" content="fixture-token">' +
                    app.css.map((c) => '<link rel="stylesheet" href="/build/' + c + '">').join('') +
                    '<script type="module" src="/build/' +
                    app.file +
                    '"></script></head><body><script data-page="app" type="application/json">' +
                    JSON.stringify(page) +
                    '</script><div id="app"></div></body></html>',
            );
            return;
        }
        if (path === '/transfers/status') {
            send(res, 200, {
                owner: '9007199254740993',
                connections: ['42'],
                uploads: upload
                    ? [
                          {
                              id,
                              name: 'fixture.bin',
                              fingerprint: upload.meta['roxifile-fingerprint'],
                              client_id: upload.meta['roxifile-client-id'],
                              state: verified ? 'completed' : upload.offset === size ? 'verifying' : 'transferring',
                              total_bytes: String(size),
                              ingress_bytes: String(upload.offset),
                              confirmed_bytes: String(upload.offset),
                              verified,
                              terminated: false,
                              expired: false,
                              configured_concurrency: 4,
                              retry_seconds: null,
                              retry_class: null,
                              directory: null,
                          },
                      ]
                    : [],
                downloads: [
                    {
                        object_id: '9007199254740995',
                        file_id: '7',
                        name: 'cached.bin',
                        total_bytes: '10',
                        confirmed_bytes: '10',
                        state: 'ready',
                        retry_seconds: null,
                    },
                ],
                truncated: false,
            });
            return;
        }
        if (path === '/tus' && req.method === 'OPTIONS') {
            tus(res, 204, { 'Tus-Version': '1.0.0', 'Tus-Max-Size': String(size) });
            return;
        }
        if (path === '/tus' && req.method === 'POST') {
            assert.equal(req.headers['x-csrf-token'], 'fixture-token');
            assert.equal(req.headers['roxifile-telegram-session'], '42');
            assert.equal(req.headers['upload-length'], String(size));
            creations++;
            const raw = req.headers['upload-metadata'];
            upload = {
                raw,
                meta: Object.fromEntries(
                    raw.split(',').map((p) => {
                        const [k, v] = p.split(' ');
                        return [k, Buffer.from(v, 'base64').toString()];
                    }),
                ),
                offset: 0,
            };
            tus(res, 201, { Location: '/tus/' + id });
            return;
        }
        if (path === '/tus/' + id && req.method === 'HEAD') {
            heads++;
            tus(res, 200, {
                'Upload-Length': String(size),
                'Upload-Offset': String(upload.offset),
                'Upload-Metadata': upload.raw,
            });
            return;
        }
        if (path === '/tus/' + id && req.method === 'PATCH') {
            const chunks = [];
            for await (const chunk of req) chunks.push(chunk);
            const bytes = Buffer.concat(chunks);
            assert.equal(req.headers['x-csrf-token'], 'fixture-token');
            assert.ok(bytes.length <= 1048576);
            assert.equal(
                req.headers['upload-checksum'],
                'sha256 ' + createHash('sha256').update(bytes).digest('base64'),
            );
            if (Number(req.headers['upload-offset']) !== upload.offset) {
                tus(res, 409, { 'Upload-Offset': String(upload.offset) });
                return;
            }
            if (upload.offset && blocked) {
                tus(res, 429, { 'Retry-After': '1' });
                return;
            }
            patches.push(upload.offset);
            upload.offset += bytes.length;
            if (!dropped) {
                dropped = true;
                res.destroy();
                return;
            }
            tus(res, 204, { 'Upload-Offset': String(upload.offset) });
            return;
        }
        send(res, 200, { data: [], next_cursor: null });
    } catch (e) {
        failure = e;
        if (!res.headersSent) send(res, 500, { error: String(e) });
        else res.destroy();
    }
});
await new Promise((r) => server.listen(0, '127.0.0.1', r));
const base = 'http://127.0.0.1:' + server.address().port;
const temp = await mkdtemp(join(tmpdir(), 'roxifile-transfer-browser-'));
const profile = join(temp, 'profile');
const child = spawn(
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
let stderr = '';
child.stderr.on('data', (d) => {
    stderr = (stderr + d).slice(-4096);
});
let ws;
try {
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
    const pending = new Map();
    let sequence = 0;
    const runtimeErrors = [];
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
    async function wait(expression) {
        for (let i = 0; i < 100; i++) {
            if (await evaluate(expression)) return;
            await sleep(100);
        }
        throw Error(
            'Timed out: ' +
                expression +
                '\n' +
                (await evaluate('document.body.innerText')) +
                '\n' +
                runtimeErrors.join('\n'),
        );
    }

    await cdp('Page.enable');
    await cdp('Runtime.enable');
    await cdp('Page.navigate', { url: base + '/files' });
    const aside = 'document.querySelector(' + JSON.stringify('aside[aria-label="Transfer manager"]') + ')';
    await wait(aside + '!==null');
    await evaluate(aside + '.querySelector("button").click()');
    await wait(aside + '.querySelector(' + JSON.stringify('select option[value="42"]') + ')!==null');
    await evaluate(
        '(()=>{const s=' +
            aside +
            '.querySelector("select"); s.value="42"; s.dispatchEvent(new Event("change",{bubbles:true}));})()',
    );
    const selectFile = (selector, wrong = false) =>
        evaluate(
            '(()=>{const dt=new DataTransfer();const bytes=new Uint8Array(' +
                size +
                ');bytes[0]=' +
                Number(wrong) +
                ';dt.items.add(new File([bytes],"fixture.bin"));const input=' +
                selector +
                ';input.files=dt.files;input.dispatchEvent(new Event("change",{bubbles:true}));})()',
        );
    await wait('!' + aside + '.querySelector("input[type=file]").disabled');
    await selectFile(aside + '.querySelector("input[type=file]")');
    await wait(aside + '.innerText.includes("Retry waiting")');
    assert.equal(creations, 1);
    assert.equal(upload.offset, 1048576);
    assert.ok(heads >= 1);
    await evaluate(
        'Array.from(' + aside + '.querySelectorAll("button")).find(b=>b.textContent.trim()==="Pause browser").click()',
    );
    await wait(aside + '.innerText.includes("Reselect exact source")');
    await cdp('Page.reload', { ignoreCache: true });
    await wait(aside + '!==null');
    if (!(await evaluate(aside + '.querySelector("button").getAttribute("aria-expanded")==="true"')))
        await evaluate(aside + '.querySelector("button").click()');
    await wait(aside + '.innerText.includes("Reselect exact source")');
    const reselect =
        'Array.from(' +
        aside +
        '.querySelectorAll("label")).find(l=>l.textContent.includes("Reselect exact source")).querySelector("input")';
    await selectFile(reselect, true);
    await wait(aside + '.innerText.includes("Selected file does not match the original source")');
    assert.equal(upload.offset, 1048576);
    blocked = false;
    await selectFile(reselect);
    await wait(
        aside + '.innerText.includes("fixture.bin · 99%") && ' + aside + '.innerText.includes("Verifying destination")',
    );
    assert.equal(upload.offset, size);
    assert.equal(creations, 1);
    assert.deepEqual(patches, [0, 1048576]);
    verified = true;
    await wait(
        aside + '.innerText.includes("fixture.bin · 100%") && ' + aside + '.innerText.includes("Verified complete")',
    );
    assert.ok(await evaluate(aside + '.innerText.includes("Cache verified; ready to download")'));
    await cdp('Emulation.setDeviceMetricsOverride', { width: 390, height: 844, deviceScaleFactor: 1, mobile: true });
    await evaluate(
        'localStorage.setItem("roxifile.locale","fa");window.dispatchEvent(new Event("roxifile:locale-change"))',
    );
    await wait('document.querySelector("aside[dir=rtl]")!==null');
    assert.ok(await evaluate('document.querySelector("aside[dir=rtl]").getBoundingClientRect().width <= innerWidth'));
    assert.equal(failure, undefined);
    assert.deepEqual(runtimeErrors, []);
    console.log(
        'PASS: Chromium TUS interrupted committed PATCH, pause, reload/reselection, wrong-source rejection, verified completion, cache distinction, RTL/mobile.',
    );
} finally {
    ws?.close();
    child.kill('SIGTERM');
    server.closeAllConnections();
    await new Promise((r) => server.close(r));
    await sleep(250);
    await rm(temp, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
}
