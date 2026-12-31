// Real built React/Inertia assets against a synthetic loopback TUS contract.
import assert from 'node:assert/strict';
import { chooseLocale, inspectPersianFont } from './ux-audit-browser.mjs';
import { createServer } from 'node:http';
import { createHash } from 'node:crypto';
import { spawn } from 'node:child_process';
import { mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve, extname } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';
const root = resolve('public/build');
const manifest = JSON.parse(await readFile(join(root, 'manifest.json'), 'utf8'));
const app = manifest['resources/js/app.tsx'];
const id = '12345678-1234-4321-8765-123456789abc';
const managedId = 'f2345678-1234-4321-8765-123456789abc';
const size = 1048579;
let upload = null,
    creations = 0,
    heads = 0,
    patches = [],
    etaPoll = 0,
    retryDeadline = null,
    statusPolls = 0,
    manualRetryFailures = 0,
    capacityBlocked = true,
    capacityFailures = 0,
    manualRemoteRequests = 0,
    manualRemoteState = 'paused',
    blocked = true,
    dropped = false,
    verified = false,
    notificationProbeState = 'transferring',
    retryNotificationProbeState = 'transferring',
    disabledNotificationProbeState = 'transferring';
let measuredRequests = 0;
let measuredResponse = null;
let measuredOwner = '9007199254740993';
const measuredBytes = Buffer.from('0123456789');
let managedDriveOption = null;
let personalDrives = [];
let directHeaders;
let managedCreatedHeaders = null;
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
        if (path === '/transfers/b2345678-1234-4321-8765-123456789abc/retry' && req.method === 'POST') {
            assert.equal(req.headers['x-csrf-token'], 'fixture-token');
            const chunks = [];
            for await (const chunk of req) chunks.push(chunk);
            assert.deepEqual(JSON.parse(Buffer.concat(chunks).toString()), { fence: '9007199254740997' });
            assert.equal(manualRemoteState, 'paused');
            manualRemoteRequests++;
            manualRemoteState = 'queued';
            res.writeHead(204);
            res.end();
            return;
        }
        if (path === '/files/offline-owner') {
            send(res, 200, { owner: measuredOwner }, { 'Cache-Control': 'private, no-store' });
            return;
        }
        if (path === '/files/7/download' && req.method === 'GET') {
            assert.equal(new URL(req.url, 'http://127.0.0.1').searchParams.get('object'), '9007199254740995');
            assert.equal(req.headers.range, undefined, 'retry restarts from zero');
            measuredRequests++;
            res.writeHead(200, {
                'Content-Type': 'application/octet-stream',
                'Content-Disposition': 'attachment; filename="cached.bin"',
                'Content-Length': '10',
                'Cache-Control': 'private, no-store',
            });
            res.flushHeaders();
            measuredResponse = res;
            // Keep the second half pending until the browser has drawn the first half.
            setTimeout(() => {
                if (!res.destroyed) res.write(measuredBytes.subarray(0, 5));
            }, 350);
            res.on('close', () => {
                if (measuredResponse === res) measuredResponse = null;
            });
            return;
        }
        if (path === '/transfers/history') {
            const cursor = new URL(req.url, 'http://127.0.0.1').searchParams.get('before');
            send(res, 200, {
                data: [
                    {
                        transfer_id: cursor
                            ? '62345678-1234-4321-8765-123456789abc'
                            : '72345678-1234-4321-8765-123456789abc',
                        name: cursor ? 'archive-oldest.bin' : 'archive-older.bin',
                        size_bytes: '8',
                        completed_at_unix: '1760000000',
                    },
                ],
                next_cursor: cursor ? null : '100',
            });
            return;
        }
        if (path === '/directories' && req.method === 'POST') {
            assert.equal(req.headers['x-csrf-token'], 'fixture-token');
            const chunks = [];
            for await (const chunk of req) chunks.push(chunk);
            assert.deepEqual(JSON.parse(Buffer.concat(chunks).toString()), { name: 'album', parent_id: null });
            send(res, 200, { id: '77' });
            return;
        }
        if (path === '/account') {
            const urlObj = new URL(req.url, 'http://127.0.0.1');
            const page = {
                component: 'Auth/AccountSettings',
                props: {
                    name: 'Fixture User',
                    email: 'fixture@example.test',
                    verified: true,
                    session_inventory_supported: true,
                    sessions: [],
                    telegram_connections: [],
                    owner_id: '9007199254740993',
                    playbackOwner: '9007199254740993',
                    errors: {},
                },
                url: urlObj.pathname + urlObj.search,
                version: 'fixture',
                clearHistory: false,
                encryptHistory: false,
            };
            if (req.headers['x-inertia']) {
                send(res, 200, page, { 'X-Inertia': 'true', Vary: 'X-Inertia' });
                return;
            }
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
        if (path === '/files') {
            const urlObj = new URL(req.url, 'http://127.0.0.1');
            const page = {
                component: 'Files/Index',
                props: {
                    directory: null,
                    trash: false,
                    collection: null,
                    playbackOwner: '9007199254740993',
                    errors: {},
                },
                url: urlObj.pathname + urlObj.search,
                version: 'fixture',
                clearHistory: false,
                encryptHistory: false,
            };
            if (req.headers['x-inertia']) {
                send(res, 200, page, { 'X-Inertia': 'true', Vary: 'X-Inertia' });
                return;
            }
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
            const etaSample = etaPoll++;
            statusPolls++;
            retryDeadline ??= performance.now() + 120000;
            const retryMs = Math.max(0, Math.ceil(retryDeadline - performance.now()));
            send(res, 200, {
                owner: '9007199254740993',
                connections: ['42'],
                drives: personalDrives,
                managed_drive: managedDriveOption,
                managed_drives: managedDriveOption ? [managedDriveOption] : [],
                uploads: [
                    ...(upload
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
                                  active_part_claims: 2,
                                  concurrency: {
                                      requested: 2,
                                      worker_cap: 8,
                                      effective: 2,
                                      adaptive_target: 2,
                                      reasons: ['music_playback'],
                                      music_pressure: 'active',
                                      music_cap: 2,
                                      measured_batch: {
                                          acknowledged_bytes: 1048576,
                                          elapsed_ms: 1000,
                                          bytes_per_second: 1048576,
                                      },
                                      global: { configured: 16, granted: 2 },
                                      account: { configured: 8, granted: 2 },
                                      connection: { configured: 8, granted: 2 },
                                      dc: { configured: 8, granted: 2 },
                                  },
                                  concurrency_age_seconds: 1,
                                  retry_seconds: null,
                                  retry_remaining_ms: null,
                                  flood_remaining_ms: null,
                                  retry_class: null,
                                  directory: '77',
                              },
                          ]
                        : []),
                    {
                        id: '22345678-1234-4321-8765-123456789abc',
                        name: 'failed.bin',
                        fingerprint: null,
                        client_id: null,
                        state: 'failed',
                        total_bytes: '10',
                        ingress_bytes: '4',
                        confirmed_bytes: '0',
                        verified: false,
                        terminated: false,
                        expired: false,
                        configured_concurrency: 4,
                        active_part_claims: 0,
                        retry_seconds: null,
                        retry_remaining_ms: null,
                        flood_remaining_ms: null,
                        retry_class: null,
                        directory: null,
                    },
                    {
                        id: '32345678-1234-4321-8765-123456789abc',
                        name: 'cancelled.bin',
                        fingerprint: null,
                        client_id: null,
                        state: 'cancelled',
                        total_bytes: '10',
                        ingress_bytes: '8',
                        confirmed_bytes: '6',
                        verified: false,
                        terminated: true,
                        expired: false,
                        configured_concurrency: 4,
                        active_part_claims: 0,
                        retry_seconds: null,
                        retry_remaining_ms: null,
                        flood_remaining_ms: null,
                        retry_class: null,
                        directory: null,
                    },
                    {
                        id: '42345678-1234-4321-8765-123456789abc',
                        name: 'ingress-eta.bin',
                        fingerprint: null,
                        client_id: null,
                        state: 'transferring',
                        total_bytes: '1000000',
                        ingress_bytes: String((etaSample + 1) * 1000),
                        confirmed_bytes: '0',
                        verified: false,
                        terminated: false,
                        expired: false,
                        configured_concurrency: 4,
                        active_part_claims: 0,
                        retry_seconds: null,
                        retry_remaining_ms: null,
                        flood_remaining_ms: null,
                        retry_class: null,
                        directory: null,
                    },
                    {
                        id: '52345678-1234-4321-8765-123456789abc',
                        name: 'forwarding-eta.bin',
                        fingerprint: null,
                        client_id: null,
                        state: 'transferring',
                        total_bytes: '1000000',
                        ingress_bytes: '1000000',
                        confirmed_bytes: String((etaSample + 1) * 1000),
                        verified: false,
                        terminated: false,
                        expired: false,
                        configured_concurrency: 4,
                        active_part_claims: 0,
                        retry_seconds: null,
                        retry_remaining_ms: null,
                        flood_remaining_ms: null,
                        retry_class: null,
                        directory: null,
                    },
                    ...[
                        {
                            id: 'b2345678-1234-4321-8765-123456789abc',
                            name: 'safe-manual-retry.bin',
                            state: manualRemoteState,
                            manual_retry_token: manualRemoteState === 'paused' ? '9007199254740997' : null,
                        },
                        {
                            id: 'c2345678-1234-4321-8765-123456789abc',
                            name: 'uncertain-manual-retry.bin',
                            state: 'paused',
                            manual_retry_token: null,
                        },
                    ].map((row) => ({
                        ...row,
                        fingerprint: null,
                        client_id: null,
                        total_bytes: '10',
                        ingress_bytes: '10',
                        confirmed_bytes: '5',
                        verified: false,
                        terminated: false,
                        expired: false,
                        configured_concurrency: 4,
                        active_part_claims: 0,
                        retry_seconds: null,
                        retry_remaining_ms: null,
                        flood_remaining_ms: null,
                        retry_class: 'network',
                        directory: null,
                    })),
                    {
                        id: '62345678-1234-4321-8765-123456789abc',
                        name: 'retry-countdown.bin',
                        fingerprint: null,
                        client_id: null,
                        state: 'retry_waiting',
                        total_bytes: '10000',
                        ingress_bytes: '10000',
                        confirmed_bytes: '5000',
                        verified: false,
                        terminated: false,
                        expired: false,
                        configured_concurrency: 4,
                        active_part_claims: 0,
                        retry_seconds: Math.ceil(retryMs / 1000),
                        retry_remaining_ms: retryMs,
                        flood_remaining_ms: null,
                        retry_class: 'temporary_provider',
                        directory: null,
                    },
                    {
                        id: '82345678-1234-4321-8765-123456789abc',
                        name: 'notification-probe.bin',
                        fingerprint: null,
                        client_id: null,
                        state: notificationProbeState,
                        total_bytes: '10',
                        ingress_bytes: '10',
                        confirmed_bytes: '10',
                        verified: false,
                        terminated: false,
                        expired: false,
                        configured_concurrency: 4,
                        active_part_claims: 0,
                        retry_seconds: null,
                        retry_remaining_ms: null,
                        flood_remaining_ms: null,
                        retry_class: null,
                        directory: null,
                    },
                    {
                        id: '92345678-1234-4321-8765-123456789abc',
                        name: 'disabled-notification-probe.bin',
                        fingerprint: null,
                        client_id: null,
                        state: disabledNotificationProbeState,
                        total_bytes: '10',
                        ingress_bytes: '10',
                        confirmed_bytes: '10',
                        verified: false,
                        terminated: false,
                        expired: false,
                        configured_concurrency: 4,
                        active_part_claims: 0,
                        retry_seconds: null,
                        retry_remaining_ms: null,
                        flood_remaining_ms: null,
                        retry_class: null,
                        directory: null,
                    },
                    {
                        id: 'a2345678-1234-4321-8765-123456789abc',
                        name: 'retry-notification-probe.bin',
                        fingerprint: null,
                        client_id: null,
                        state: retryNotificationProbeState,
                        total_bytes: '10',
                        ingress_bytes: '10',
                        confirmed_bytes: '5',
                        verified: false,
                        terminated: false,
                        expired: false,
                        configured_concurrency: 4,
                        active_part_claims: 0,
                        retry_seconds: retryNotificationProbeState === 'retry_waiting' ? 5 : null,
                        retry_remaining_ms: retryNotificationProbeState === 'retry_waiting' ? 5000 : null,
                        flood_remaining_ms: null,
                        retry_class: 'temporary_provider',
                        directory: null,
                    },
                ],
                downloads: [
                    {
                        object_id: '9007199254740995',
                        file_id: '7',
                        name: 'cached.bin',
                        concurrency: {
                            configured: 4,
                            effective: 1,
                            phase: 'drained',
                            committed_bytes: 10,
                            elapsed_ms: 100,
                            bytes_per_second: 100,
                        },
                        concurrency_age_seconds: 1,
                        total_bytes: '10',
                        confirmed_bytes: '10',
                        state: 'ready',
                        retry_seconds: null,
                        retry_remaining_ms: null,
                        flood_remaining_ms: null,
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
            if (req.headers['roxifile-telegram-recipient']) {
                directHeaders = { ...req.headers };
                tus(res, 201, { Location: '/tus/' + managedId });
                return;
            }
            if (req.headers['roxifile-managed-drive']) {
                assert.equal(req.headers['roxifile-telegram-session'], undefined);
                assert.equal(req.headers['roxifile-telegram-drive'], undefined);
                managedCreatedHeaders = { ...req.headers };
                tus(res, 201, { Location: '/tus/' + managedId });
                return;
            }
            assert.equal(req.headers['roxifile-telegram-session'], '42');
            assert.equal(req.headers['roxifile-directory'], '77');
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
        if (path === '/tus/' + managedId && req.method === 'HEAD') {
            tus(res, 200, { 'Upload-Length': '16', 'Upload-Offset': '16' });
            return;
        }
        if (path === '/tus/' + managedId && req.method === 'PATCH') {
            const chunks = [];
            for await (const chunk of req) chunks.push(chunk);
            tus(res, 204, { 'Upload-Offset': String(Buffer.concat(chunks).length) });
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
            if (upload.offset && manualRetryFailures < 7) {
                manualRetryFailures++;
                tus(res, 503, { 'Retry-After': '0' });
                return;
            }
            if (upload.offset && capacityBlocked) {
                capacityFailures++;
                tus(res, 507, { 'Upload-Offset': String(upload.offset) });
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
async function notificationPreference(enabled) {
    const btnSel = `Array.from(document.querySelectorAll('[data-transfer-history-panel] button')).find(b => b.getAttribute('aria-pressed') !== null && (b.textContent.includes('Browser alerts') || b.textContent.includes('Alerts on') || b.textContent.includes('Alerts blocked')))`;
    await wait(`Boolean(${btnSel})`);
    const pressed = await evaluate(`${btnSel}.getAttribute('aria-pressed') === 'true'`);
    if (pressed !== enabled) {
        await evaluate(`${btnSel}.click()`);
        await wait(`${btnSel}.getAttribute('aria-pressed') === ${JSON.stringify(String(enabled))}`);
    }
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

async function preparePage(startPath = '/files') {
    await cdp('Page.enable');
    await cdp('Runtime.enable');
    await cdp('Page.addScriptToEvaluateOnNewDocument', {
        source: `
            try { if (localStorage.getItem('roxifile.locale') === null) localStorage.setItem('roxifile.locale', 'en'); } catch {}
            // Simulate only the OS picker. Chromium's actual OPFS writable stream
            // performs the incremental writes and commit/abort semantics.
            window.__pickerCalls = 0;
            window.__pickerCancel = false;
            Object.defineProperty(window,'showSaveFilePicker',{configurable:true,value:async options=>{
                window.__pickerCalls++;
                if(window.__pickerCancel) throw new DOMException('Cancelled','AbortError');
                if(options.suggestedName !== 'cached.bin') throw new Error('Unexpected suggested filename');
                const root = await navigator.storage.getDirectory();
                return root.getFileHandle('measured-fixture.bin',{create:true});
            }});
            window.__notifications = [];
            window.__permissionRequests = 0;
            class MockNotification {
                static permission = localStorage.getItem('__mock_notification_permission') ?? 'default';
                static async requestPermission() {
                    window.__permissionRequests++;
                    MockNotification.permission = 'granted';
                    localStorage.setItem('__mock_notification_permission', 'granted');
                    return MockNotification.permission;
                }
                constructor(title, options) {
                    window.__notifications.push({ title, options });
                }
                close() {}
            }
            Object.defineProperty(window, 'Notification', { value: MockNotification, configurable: true });
            Object.defineProperty(document, 'hidden', { configurable: true, get: () => window.__docHidden ?? false });
        `,
    });
    await cdp('Page.navigate', { url: base + startPath });
}
try {
    await connectBrowser();
    await preparePage();
    const aside = 'document.querySelector("[data-transfer-history-panel]")';
    const toastSel = 'document.querySelector("[data-transfer-toast]")';
    const uploadDialog = 'document.querySelector("[data-upload-dialog]")';
    const openUploadBtn =
        'Array.from(document.querySelectorAll("[data-transfer-history-panel] button")).find(b => b.textContent.includes("Upload files"))';
    const pickSelect = async (selector, value) => {
        await wait(`!!document.querySelector(${JSON.stringify(selector)})`);
        await evaluate(`document.querySelector(${JSON.stringify(selector)}).click()`);
        const optSel = `[role="option"][data-select-option-value=${JSON.stringify(String(value))}]`;
        await wait(`!!document.querySelector(${JSON.stringify(optSel)})`);
        await evaluate(`document.querySelector(${JSON.stringify(optSel)}).click()`);
        await wait(
            `document.querySelector(${JSON.stringify(selector)})?.getAttribute("data-select-value") === ${JSON.stringify(String(value))}`,
        );
    };
    await wait('document.querySelector("[data-transfer-engine]") !== null');
    await wait(toastSel + ' !== null');
    // Verify floating toast drag-and-drop repositioning and compact mode on /files.
    const beforeRect = await evaluate(
        `(() => { const r = ${toastSel}.getBoundingClientRect(); return { x: Math.round(r.left), y: Math.round(r.top) }; })()`,
    );
    await evaluate(
        `(() => {
            const h = document.querySelector("[data-transfer-toast-handle]");
            const r = h.getBoundingClientRect();
            const sx = r.left + r.width / 2, sy = r.top + r.height / 2;
            h.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true, button: 0, pointerId: 1, clientX: sx, clientY: sy }));
            h.dispatchEvent(new PointerEvent("pointermove", { bubbles: true, button: 0, pointerId: 1, clientX: sx - 180, clientY: sy - 140 }));
            h.dispatchEvent(new PointerEvent("pointerup", { bubbles: true, button: 0, pointerId: 1, clientX: sx - 180, clientY: sy - 140 }));
        })()`,
    );
    const afterRect = await evaluate(
        `(() => { const r = ${toastSel}.getBoundingClientRect(); return { x: Math.round(r.left), y: Math.round(r.top) }; })()`,
    );
    assert.ok(afterRect.x < beforeRect.x - 40 && afterRect.y < beforeRect.y - 40, 'toast dragged to new coordinates');
    await evaluate('document.querySelector("[data-transfer-toast-compact-toggle]").click()');
    await wait(`${toastSel}.getAttribute("data-transfer-toast-compact") === "true"`);
    await evaluate('document.querySelector("[data-transfer-toast-handle]").click()');
    await wait(`${toastSel}.getAttribute("data-transfer-toast-compact") === "false"`);
    // Navigate via Inertia from toast History link into Settings -> History & reports.
    await evaluate('document.querySelector("[data-transfer-toast-history-link]").click()');
    await wait(aside + ' !== null');
    assert.equal(await evaluate(toastSel), null, 'floating toast hides while viewing Settings -> History & reports');
    await evaluate(`${openUploadBtn}.click()`);
    await wait(
        uploadDialog + '!==null && ' + uploadDialog + '.querySelector("[data-upload-connection-card=\\"42\\"]")!==null',
    );
    assert.equal(
        await evaluate(uploadDialog + '.querySelectorAll("select").length'),
        0,
        'UploadDialog uses ChoiceCards with zero native selects',
    );
    await evaluate(uploadDialog + '.querySelector("[data-upload-connection-card=\\"42\\"]").click()');
    await wait(
        uploadDialog +
            '.querySelector("[data-upload-connection-card=\\"42\\"]").getAttribute("aria-checked") === "true"',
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
    const dropFile = (wrong = false) =>
        evaluate(
            '(()=>{const dt=new DataTransfer();const bytes=new Uint8Array(' +
                size +
                ');bytes[0]=' +
                Number(wrong) +
                ';const file=new File([bytes],"fixture.bin");dt.items.add(file);' +
                'const fileEntry={name:file.name,isFile:true,isDirectory:false,file:done=>done(file)};' +
                'let reads=0;const folder={name:"album",isFile:false,isDirectory:true,createReader:()=>({readEntries:done=>done(reads++===0?[fileEntry]:[])})};' +
                'Object.defineProperty(dt,"items",{value:[{kind:"file",getAsFile:()=>null,webkitGetAsEntry:()=>folder}]});' +
                'window.dispatchEvent(new CustomEvent("roxifile:drop-files",{detail:{files:[{file,folders:["album"]}]}}));})()',
        );
    await wait('!' + uploadDialog + '.querySelector("input[type=file]").disabled');
    await evaluate(
        `Array.from(document.querySelectorAll('[data-upload-dialog] button')).find(b => b.textContent.trim() === 'Close').click()`,
    );
    await wait('!' + uploadDialog);
    await dropFile();
    await wait(aside + '.innerText.includes("Retry waiting")');
    await wait(
        'Boolean(Array.from(' + aside + '.querySelectorAll("button")).find(b=>b.textContent.trim()==="Pause browser"))',
    );
    for (let i = 0; i < 100 && upload?.offset !== 1048576; i++) await sleep(100);
    assert.equal(upload?.offset, 1048576, String(failure));
    await wait(aside + '.innerText.includes("Retry waiting")');
    await cdp('Network.enable');
    await cdp('Network.emulateNetworkConditions', {
        offline: true,
        latency: 0,
        downloadThroughput: 0,
        uploadThroughput: 0,
    });
    await wait('navigator.onLine===false');
    await wait(aside + '.innerText.includes("Waiting for network")');
    const offlineHeads = heads;
    await sleep(1500);
    assert.equal(heads, offlineHeads, 'no HEAD requests during offline wait');
    assert.deepEqual(patches, [0]);
    assert.equal(creations, 1);
    await cdp('Network.emulateNetworkConditions', {
        offline: false,
        latency: 0,
        downloadThroughput: -1,
        uploadThroughput: -1,
    });
    await wait('navigator.onLine===true');
    for (let i = 0; i < 100 && heads === offlineHeads; i++) await sleep(100);
    assert.ok(heads > offlineHeads, 'reconnection must automatically reconcile HEAD');
    assert.equal(creations, 1);
    assert.equal(upload.offset, 1048576);
    assert.deepEqual(patches, [0]);
    await wait('!' + aside + '.innerText.includes("Waiting for network")');

    await evaluate('window.dispatchEvent(new Event("roxifile:transfer-refresh"))');
    await wait('Array.from(' + aside + '.querySelectorAll("article")).some(a=>a.innerText.includes("fixture.bin"))');
    assert.equal(await evaluate(aside + '.innerText.includes("Active part claims: 2")'), false);
    await evaluate(
        'Array.from(' +
            aside +
            '.querySelectorAll("article")).find(a=>a.innerText.includes("fixture.bin")).querySelector("details").open=true',
    );
    await wait(aside + '.innerText.includes("Active part claims: 2")');
    await wait(aside + '.innerText.includes("Effective concurrency")');
    assert.ok(await evaluate(aside + '.innerText.includes("Adaptive concurrency")'));
    assert.ok(await evaluate(aside + '.innerText.includes("Measured batch speed")'));
    assert.ok(await evaluate(aside + '.innerText.includes("Music playback")'));
    assert.ok(await evaluate(aside + '.innerText.includes("Scope limits (granted / configured)")'));
    assert.ok(await evaluate(aside + '.innerText.includes("2 / 16")'));
    assert.equal(await evaluate('window.__permissionRequests'), 0, 'notification permission waits for user consent');
    await notificationPreference(true);
    assert.equal(await evaluate('window.__permissionRequests'), 1);
    await wait(aside + '.innerText.includes("Ingress ETA:") && ' + aside + '.innerText.includes("Forwarding ETA:")');
    const etaText = await evaluate(aside + '.innerText');
    assert.match(etaText, /Ingress ETA: [1-9][0-9]*s/);
    assert.match(etaText, /Forwarding ETA: [1-9][0-9]*s/);
    const ingressSpeed = await evaluate(
        'Array.from(' +
            aside +
            '.querySelectorAll("article")).find(a=>a.innerText.includes("ingress-eta.bin")).querySelector("progress[aria-label^=Browser]").parentElement.innerText',
    );
    const forwardingSpeed = await evaluate(
        'Array.from(' +
            aside +
            '.querySelectorAll("article")).find(a=>a.innerText.includes("forwarding-eta.bin")).querySelector("progress[aria-label*=Telegram]").parentElement.innerText',
    );
    assert.match(ingressSpeed, /[1-9][0-9]* B\/s/);
    assert.match(forwardingSpeed, /[1-9][0-9]* B\/s/);
    const uploadTrack =
        'Array.from(' +
        aside +
        '.querySelectorAll("article")).find(a=>a.innerText.includes("forwarding-eta.bin")).querySelector("[data-dual-track]")';
    assert.equal(await evaluate(uploadTrack + '.children.length'), 2);
    assert.equal(
        await evaluate(
            uploadTrack +
                '.children[0].getBoundingClientRect().top === ' +
                uploadTrack +
                '.children[1].getBoundingClientRect().top',
        ),
        true,
    );
    assert.equal(await evaluate(uploadTrack + '.children[0].style.width'), '100%');
    assert.equal(
        await evaluate(
            'parseFloat(' +
                uploadTrack +
                '.children[1].style.width) > 0 && parseFloat(' +
                uploadTrack +
                '.children[1].style.width) < 100',
        ),
        true,
    );
    assert.equal(
        await evaluate(
            'getComputedStyle(' +
                uploadTrack +
                '.children[0]).backgroundColor !== getComputedStyle(' +
                uploadTrack +
                '.children[1]).backgroundColor',
        ),
        true,
    );

    await wait(
        'Array.from(' +
            aside +
            '.querySelectorAll("article")).some(a=>a.innerText.includes("retry-countdown.bin") && /Retry waiting · [1-9][0-9]*s/.test(a.innerText))',
    );
    const countdown =
        'Array.from(' +
        aside +
        '.querySelectorAll("article")).find(a=>a.innerText.includes("retry-countdown.bin")).querySelector("[data-retry-countdown]")';
    await evaluate('window.dispatchEvent(new Event("roxifile:transfer-refresh"))');
    await wait(countdown + '!==null');
    const beforePolls = statusPolls;
    const before = Number(await evaluate(countdown + '.dataset.retryCountdown'));
    await evaluate('window.__realDateNow=Date.now;Date.now=()=>window.__realDateNow()+864000000');
    await wait('Number(' + countdown + '.dataset.retryCountdown)<' + before, 22);
    assert.equal(statusPolls, beforePolls, 'countdown advances without a status poll');
    await evaluate('Date.now=window.__realDateNow');
    const retryButton = (name) =>
        'Array.from(Array.from(' +
        aside +
        '.querySelectorAll("article")).find(a=>a.innerText.includes(' +
        JSON.stringify(name) +
        ')).querySelectorAll("button")).find(b=>b.textContent.includes("Retry Telegram transfer"))';
    await wait('Boolean(' + retryButton('safe-manual-retry.bin') + ')');
    assert.equal(await evaluate('Boolean(' + retryButton('uncertain-manual-retry.bin') + ')'), false);
    await evaluate(
        'window.__retryConfirm=window.confirm;window.confirm=()=>true;' +
            retryButton('safe-manual-retry.bin') +
            '.click();window.confirm=window.__retryConfirm',
    );
    await wait('!Boolean(' + retryButton('safe-manual-retry.bin') + ')');
    assert.equal(manualRemoteRequests, 1);

    await evaluate(
        '(()=>{const a=Array.from(' +
            aside +
            '.querySelectorAll("article")).find(x=>x.innerText.includes("fixture.bin"));a.querySelector("details").open=true;})()',
    );
    await wait(aside + '.innerText.includes("Browser client ID")');
    const transferDetails = await evaluate(
        'Array.from(' + aside + '.querySelectorAll("article")).find(x=>x.innerText.includes("fixture.bin")).innerText',
    );
    assert.ok(transferDetails.includes(id));
    assert.ok(transferDetails.includes(upload.meta['roxifile-client-id']));
    assert.ok(transferDetails.includes(upload.meta['roxifile-fingerprint']));
    assert.ok(transferDetails.includes('77'));
    await evaluate(
        'Array.from(' +
            aside +
            '.querySelectorAll("nav button")).find(button=>button.textContent.trim()==="History").click()',
    );
    await wait(aside + '.innerText.includes("archive-older.bin")');
    await evaluate(
        'Array.from(' +
            aside +
            '.querySelectorAll("button")).find(b=>b.textContent.includes("Load older completions")).click()',
    );
    await wait(aside + '.innerText.includes("archive-oldest.bin")');
    const viewButton = (label) =>
        'Array.from(' +
        aside +
        '.querySelectorAll("nav button")).find(b=>b.textContent.trim()===' +
        JSON.stringify(label) +
        ')';
    await evaluate(viewButton('Downloads') + '.click()');
    await wait(aside + '.innerText.includes("Shared download cache")');
    assert.equal(await evaluate(aside + '.innerText.includes("fixture.bin")'), false);
    await evaluate(viewButton('History') + '.click()');
    await wait(aside + '.innerText.includes("archive-oldest.bin")');
    assert.equal(await evaluate(aside + '.innerText.includes("Shared download cache")'), false);
    await evaluate(viewButton('Uploads') + '.click()');
    await wait(aside + '.innerText.includes("fixture.bin")');
    assert.equal(await evaluate(aside + '.innerText.includes("archive-oldest.bin")'), false);
    await pickSelect('[data-upload-filter-select]', 'attention');
    await wait(aside + '.innerText.includes("failed.bin")');
    assert.equal(await evaluate(aside + '.innerText.includes("cancelled.bin")'), false);
    await pickSelect('[data-upload-filter-select]', 'all');
    await evaluate(viewButton('All') + '.click()');
    await wait(aside + '.innerText.includes("cancelled.bin")');
    assert.equal(upload.offset, 1048576);
    assert.equal(creations, 1);
    await evaluate(uploadTrack + '.scrollIntoView({block:"center"})');
    const transferScreenshot = join(tmpdir(), 'roxifile-transfer-ux07-desktop-' + process.pid + '.png');
    await writeFile(
        transferScreenshot,
        Buffer.from((await cdp('Page.captureScreenshot', { format: 'png' })).data, 'base64'),
    );
    console.log(
        'PASS: transfer view filters, active/attention separation, retained history and unchanged upload offset. Screenshot: ' +
            transferScreenshot,
    );

    await evaluate(
        'Array.from(' +
            aside +
            '.querySelectorAll("article")).find(a=>a.innerText.includes("fixture.bin")).querySelector("details").open=true',
    );
    assert.ok(
        await evaluate(aside + '.innerText.includes("Active part claims: 2")'),
        await evaluate(aside + '.innerText'),
    );
    assert.equal(
        await evaluate(
            'Array.from(' +
                aside +
                '.querySelectorAll("section")).some(s=>s.querySelector("h3")?.textContent==="Failed / expired" && s.innerText.includes("failed.bin"))',
        ),
        true,
    );
    assert.equal(
        await evaluate(
            'Array.from(' +
                aside +
                '.querySelectorAll("section")).some(s=>s.querySelector("h3")?.textContent==="Cancelled" && s.innerText.includes("cancelled.bin") && s.innerText.includes("Telegram already confirmed 6 B"))',
        ),
        true,
    );
    await cdp('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: 'dark' }] });
    await wait(
        'matchMedia("(prefers-color-scheme: dark)").matches && document.documentElement.classList.contains("dark")',
    );
    const darkPanel = await evaluate('getComputedStyle(document.querySelector("main section")).backgroundColor');
    const darkCardBorder = await evaluate('getComputedStyle(' + aside + '.querySelector("article")).borderTopColor');
    const darkFailure = await evaluate(
        'getComputedStyle(Array.from(' +
            aside +
            '.querySelectorAll("section")).find(s=>s.querySelector("h3")?.textContent==="Failed / expired").querySelector("h3")).color',
    );
    await cdp('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: 'light' }] });
    await wait(
        'matchMedia("(prefers-color-scheme: light)").matches && !document.documentElement.classList.contains("dark")',
    );
    const lightPanel = await evaluate('getComputedStyle(document.querySelector("main section")).backgroundColor');
    const lightCardBorder = await evaluate('getComputedStyle(' + aside + '.querySelector("article")).borderTopColor');
    const lightFailure = await evaluate(
        'getComputedStyle(Array.from(' +
            aside +
            '.querySelectorAll("section")).find(s=>s.querySelector("h3")?.textContent==="Failed / expired").querySelector("h3")).color',
    );
    assert.notEqual(darkPanel, lightPanel);
    assert.notEqual(darkCardBorder, lightCardBorder);
    assert.notEqual(darkFailure, lightFailure);
    assert.equal(creations, 1);
    assert.equal(upload.offset, 1048576);
    assert.ok(heads >= 1);
    await evaluate(
        'Array.from(' + aside + '.querySelectorAll("button")).find(b=>b.textContent.trim()==="Pause browser").click()',
    );
    await wait(aside + '.innerText.includes("Reselect exact source")');
    await cdp('Page.reload', { ignoreCache: true });
    await wait(aside + '!==null');
    await wait(aside + '.innerText.includes("Reselect exact source")');
    const reselect =
        'Array.from(' +
        aside +
        '.querySelectorAll("label")).find(l=>l.textContent.includes("Reselect exact source")).querySelector("input")';
    await selectFile(reselect, true);
    await wait(aside + '.innerText.includes("Selected file does not match the original source")');
    assert.equal(upload.offset, 1048576);
    // Reload is not a browser restart: terminate the entire Chromium process,
    // start a new one with the same profile and no restored page session.
    const oldPid = child.pid;
    const exited = new Promise((resolve) => child.once('exit', resolve));
    ws.close();
    child.kill('SIGTERM');
    await exited;
    await rm(join(profile, 'DevToolsActivePort'), { force: true });
    await connectBrowser();
    assert.notEqual(child.pid, oldPid);
    await preparePage('/account?section=history');
    await wait(aside + '!==null');
    assert.equal(await evaluate('sessionStorage.getItem("roxifile.transfer-queue.v1:9007199254740993")'), null);
    assert.equal(creations, 1);
    const remoteReselect =
        'Array.from(' +
        aside +
        '.querySelectorAll("label")).find(l=>l.textContent.includes("Resume with exact file")).querySelector("input")';
    await wait(
        'Boolean(Array.from(' +
            aside +
            '.querySelectorAll("label")).find(l=>l.textContent.includes("Resume with exact file"))?.querySelector("input:not(:disabled)"))',
    );
    const headsBeforeWrongFile = heads;
    await selectFile(remoteReselect, true);
    await wait(aside + '.innerText.includes("Selected file does not match the original source")');
    assert.equal(heads, headsBeforeWrongFile, 'wrong source must be rejected before any TUS request');
    assert.deepEqual(patches, [0]);
    assert.equal(upload.offset, 1048576);
    assert.equal(creations, 1);
    blocked = false;
    await selectFile(reselect);
    await wait('Array.from(' + aside + '.querySelectorAll("button")).some(b=>b.textContent==="Retry upload")', 400);
    assert.equal(manualRetryFailures, 7, 'all automatic transient retries are exhausted before manual retry');
    await evaluate(
        'Array.from(' + aside + '.querySelectorAll("button")).find(b=>b.textContent==="Retry upload").click()',
    );
    await wait(aside + '.innerText.includes("Free capacity before retrying.")');
    assert.equal(capacityFailures, 1);
    await sleep(1200);
    assert.equal(capacityFailures, 1, '507 must not trigger automatic retries');
    assert.equal(upload.offset, 1048576);
    assert.equal(creations, 1);
    capacityBlocked = false;
    await evaluate(
        'Array.from(' + aside + '.querySelectorAll("button")).find(b=>b.textContent==="Retry upload").click()',
    );
    await wait(
        aside + '.innerText.includes("fixture.bin\\n99%") && ' + aside + '.innerText.includes("Verifying destination")',
    );
    assert.equal(upload.offset, size);
    assert.equal(creations, 1);
    assert.deepEqual(patches, [0, 1048576]);
    // The restarted profile may not have flushed the prior consent preference.
    // Grant consent explicitly before testing background notification delivery.
    await notificationPreference(true);
    await evaluate('window.__docHidden=true');
    verified = true;
    await evaluate('window.dispatchEvent(new Event("roxifile:transfer-refresh"))');
    await wait(
        aside + '.innerText.includes("fixture.bin\\n100%") && ' + aside + '.innerText.includes("Verified complete")',
    );
    await evaluate(aside + '.querySelector("[data-transfer-notices]").open=true');
    await wait(aside + '.innerText.includes("fixture.bin: Verified complete")');
    await wait('window.__notifications.length===1');
    assert.equal(await evaluate('window.__notifications[0].title'), 'Transfer complete');
    assert.equal(await evaluate('window.__notifications[0].options.body'), 'A transfer has been verified.');
    await evaluate('window.dispatchEvent(new Event("roxifile:transfer-refresh"))');
    await sleep(250);
    assert.equal(await evaluate('window.__notifications.length'), 1, 'the same terminal transition is deduplicated');
    notificationProbeState = 'failed';
    await evaluate('window.dispatchEvent(new Event("roxifile:transfer-refresh"))');
    await wait('window.__notifications.length===2');
    assert.equal(await evaluate('window.__notifications[1].title'), 'Transfer failed');
    await wait(aside + '.innerText.includes("notification-probe.bin: Failed")');
    await evaluate('window.dispatchEvent(new Event("roxifile:transfer-refresh"))');
    await sleep(250);
    assert.equal(await evaluate('window.__notifications.length'), 2, 'the failure transition is also deduplicated');
    retryNotificationProbeState = 'retry_waiting';
    await evaluate('window.dispatchEvent(new Event("roxifile:transfer-refresh"))');
    await wait('window.__notifications.length===3');
    assert.equal(await evaluate('window.__notifications[2].title'), 'Transfer retrying');
    assert.equal(await evaluate('window.__notifications[2].options.body'), 'A transfer will be retried automatically.');
    await wait(aside + '.innerText.includes("retry-notification-probe.bin: Retry waiting")');
    await evaluate('window.dispatchEvent(new Event("roxifile:transfer-refresh"))');
    await sleep(250);
    assert.equal(await evaluate('window.__notifications.length'), 3, 'retry transition is deduplicated');
    await notificationPreference(false);
    await evaluate('window.__docHidden=false');
    disabledNotificationProbeState = 'failed';
    await evaluate('window.dispatchEvent(new Event("roxifile:transfer-refresh"))');
    await wait(aside + '.innerText.includes("disabled-notification-probe.bin: Failed")');
    assert.equal(
        await evaluate('window.__notifications.length'),
        3,
        'disabled native notices leave in-app notices active',
    );
    assert.ok(await evaluate(aside + '.innerText.includes("Cache verified; ready to download")'));
    const downloadRow =
        'Array.from(' + aside + '.querySelectorAll("article")).find(a=>a.innerText.includes("cached.bin"))';
    await evaluate(downloadRow + '.querySelector("details").open=true');
    await wait(downloadRow + '.innerText.includes("Remaining chunks")');
    assert.ok(await evaluate(downloadRow + '.innerText.includes("Not applicable — read-only")'));
    assert.equal(await evaluate(downloadRow + '.querySelector("[data-dual-track]").children.length'), 1);
    assert.equal(await evaluate(downloadRow + '.querySelector("progress").value'), 100);
    assert.equal(await evaluate(downloadRow + '.querySelectorAll("progress").length'), 1);
    assert.ok(
        await evaluate(
            downloadRow +
                '.innerText.includes("RoxiFile → Browser") && ' +
                downloadRow +
                '.innerText.includes("progress unavailable")',
        ),
    );

    assert.equal(
        await evaluate(aside + '.querySelector("a[href=\\\"/files/7/download?object=9007199254740995\\\"]")?.download'),
        'cached.bin',
    );
    await evaluate(viewButton('Downloads') + '.click()');
    const measuredButton = (label) =>
        'Array.from(' +
        downloadRow +
        '.querySelectorAll("button")).find(b=>b.textContent.trim()===' +
        JSON.stringify(label) +
        ')';
    const localProgress = downloadRow + '.querySelectorAll("progress")[1]';
    await wait(
        'Boolean(' +
            measuredButton('Download with progress') +
            ') && !' +
            measuredButton('Download with progress') +
            '.disabled',
    );
    // Cancelling the picker sends no HTTP request.
    await evaluate('window.__pickerCancel=true');
    await evaluate(measuredButton('Download with progress') + '.click()');
    await wait(downloadRow + '.innerText.includes("Browser download cancelled")');
    assert.equal(measuredRequests, 0);
    await evaluate('window.__pickerCancel=false');
    // Seed existing destination content to prove partial writes do not replace it.
    await evaluate(
        '(async()=>{const h=await (await navigator.storage.getDirectory()).getFileHandle("measured-fixture.bin",{create:true});const w=await h.createWritable();await w.write("original");await w.close();})()',
    );
    await evaluate(measuredButton('Download again with progress') + '.click()');
    await wait(localProgress + '?.value===50');
    assert.equal(await evaluate(downloadRow + '.querySelector("[data-dual-track]").children.length'), 2);
    assert.equal(await evaluate(downloadRow + '.querySelector("[data-progress-stage=first]").style.width'), '100%');
    assert.equal(await evaluate(downloadRow + '.querySelector("[data-progress-stage=second]").style.width'), '50%');
    assert.ok(await evaluate(downloadRow + '.innerText.includes("Receiving in browser")'));
    assert.equal(await evaluate(measuredButton('Download again with progress') + '.disabled'), true);
    await evaluate(downloadRow + '.scrollIntoView({block:"center"})');
    const downloadScreenshot = join(tmpdir(), 'roxifile-download-dual-progress-' + process.pid + '.png');
    await writeFile(
        downloadScreenshot,
        Buffer.from((await cdp('Page.captureScreenshot', { format: 'png' })).data, 'base64'),
    );
    console.log('Measured download 50% screenshot: ' + downloadScreenshot);
    await evaluate(measuredButton('Cancel browser download') + '.click()');
    await wait(downloadRow + '.innerText.includes("Browser download cancelled")');
    assert.equal(
        await evaluate(
            '(async()=>await (await (await (await navigator.storage.getDirectory()).getFileHandle("measured-fixture.bin")).getFile()).text())()',
        ),
        'original',
    );
    assert.equal(measuredRequests, 1);
    // Retry from byte zero, exact content and commit.
    await evaluate(measuredButton('Download again with progress') + '.click()');
    await wait(localProgress + '?.value===50');
    assert.ok(measuredResponse && !measuredResponse.destroyed);
    measuredResponse.end(measuredBytes.subarray(5));
    await wait(downloadRow + '.innerText.includes("Saved to device")');
    assert.equal(await evaluate(localProgress + '.value'), 100);
    assert.equal(
        await evaluate(
            '(async()=>await (await (await (await navigator.storage.getDirectory()).getFileHandle("measured-fixture.bin")).getFile()).text())()',
        ),
        '0123456789',
    );
    assert.equal(measuredRequests, 2);
    // Owner changed after receipt: fail closed instead of committing.
    await evaluate(measuredButton('Download again with progress') + '.click()');
    await wait(localProgress + '?.value===50');
    measuredOwner = '42';
    assert.ok(measuredResponse && !measuredResponse.destroyed);
    measuredResponse.end(measuredBytes.subarray(5));
    await wait(downloadRow + '.innerText.includes("Browser download failed")');
    assert.equal(
        await evaluate(
            '(async()=>await (await (await (await navigator.storage.getDirectory()).getFileHandle("measured-fixture.bin")).getFile()).text())()',
        ),
        '0123456789',
    );
    measuredOwner = '9007199254740993';
    assert.equal(measuredRequests, 3);
    // Simulate explicit logout/scope invalidation during a fourth attempt.
    await evaluate(measuredButton('Download again with progress') + '.click()');
    await wait(localProgress + '?.value===50');
    await evaluate('window.dispatchEvent(new Event("roxifile:offline-owner-change"))');
    await wait(downloadRow + '.querySelectorAll("progress").length===1');
    assert.equal(
        await evaluate(
            '(async()=>await (await (await (await navigator.storage.getDirectory()).getFileHandle("measured-fixture.bin")).getFile()).text())()',
        ),
        '0123456789',
    );
    console.log(
        'PASS: measured download actual Chromium writable stream, 50% overlapping layer, picker cancel, cancellation preserves existing file, exact retry commit, owner recheck, and scope invalidation.',
    );
    await evaluate(viewButton('All') + '.click()');
    managedDriveOption = {
        id: '98',
        label: 'Archive Vault',
        destination_kind: 'channel',
        destination_title: 'My Private Archive',
    };
    await evaluate('window.dispatchEvent(new Event("roxifile:transfer-refresh"))');
    await evaluate(viewButton('Uploads') + '.click()');
    await evaluate(`${openUploadBtn}.click()`);
    await wait(
        uploadDialog + '!==null && ' + uploadDialog + '.querySelector("[data-managed-drive-card=\\"98\\"]")!==null',
    );
    await evaluate(uploadDialog + '.querySelector("[data-managed-drive-card=\\"98\\"]").click()');
    await wait(
        uploadDialog +
            '.innerText.includes("Private Channel") && !' +
            uploadDialog +
            '.querySelector("input[type=file]").disabled',
    );
    assert.equal(
        await evaluate(
            uploadDialog + '.querySelectorAll("[data-upload-drive-card], [data-upload-connection-card]").length',
        ),
        0,
        'personal storage cards must hide when managed drive is chosen',
    );
    await evaluate(
        '(()=>{const dt=new DataTransfer();dt.items.add(new File([new Uint8Array(16)],"managed.bin"));const input=' +
            uploadDialog +
            '.querySelector("input[type=file]");input.files=dt.files;input.dispatchEvent(new Event("change",{bubbles:true}));})()',
    );
    await wait('!' + uploadDialog);
    for (let i = 0; i < 100 && !managedCreatedHeaders; i++) await sleep(100);
    assert.equal(managedCreatedHeaders?.['roxifile-managed-drive'], '98');
    assert.equal(managedCreatedHeaders?.['roxifile-telegram-session'], undefined);
    managedDriveOption = null;
    await evaluate(`${openUploadBtn}.click()`);
    await wait(uploadDialog + '!==null');
    await evaluate(
        '(()=>{const c=' + uploadDialog + '.querySelector("[data-managed-drive-card=\\"\\"]"); if (c) c.click();})()',
    );
    await evaluate(
        `Array.from(document.querySelectorAll('[data-upload-dialog] button')).find(b => b.textContent.trim() === 'Close').click()`,
    );
    await wait('!' + uploadDialog);
    console.log('PASS: TransferManager managed drive selection enables upload inputs and isolates TUS headers.');
    personalDrives = [
        {
            id: '97',
            session_id: '42',
            account_label: 'Work',
            label: 'Example bot',
            destination_title: 'Example bot',
            destination_kind: 'bot_chat',
            recipient_id: '880013',
            is_default: false,
        },
    ];
    await evaluate('window.dispatchEvent(new Event("roxifile:transfer-refresh"))');
    const openManualComposer = () => evaluate('window.dispatchEvent(new Event("roxifile:open-upload"))');
    const manualCard = `document.querySelector('[data-upload-drive-card="97"]')`;
    const manualInput = uploadDialog + '.querySelector("input[type=file]")';
    await openManualComposer();
    await wait(manualCard + '?.getAttribute("aria-checked")==="false" && ' + manualInput + '.disabled');
    await evaluate(manualCard + '.click()');
    await wait(
        'document.querySelector("[data-upload-recipient]")?.innerText.includes("880013") && !' +
            manualInput +
            '.disabled',
    );
    await evaluate(
        `Array.from(document.querySelectorAll('[data-upload-dialog] button')).find(b=>b.textContent.trim()==='Close').click()`,
    );
    await wait('!' + uploadDialog);
    await openManualComposer();
    await wait(manualCard + '?.getAttribute("aria-checked")==="false" && ' + manualInput + '.disabled');
    await evaluate(manualCard + '.click()');
    await wait('!' + manualInput + '.disabled');
    await evaluate(
        '(()=>{const dt=new DataTransfer();dt.items.add(new File([new Uint8Array(16)],"manual.bin"));const input=' +
            manualInput +
            ';input.files=dt.files;input.dispatchEvent(new Event("change",{bubbles:true}));})()',
    );
    await wait('!' + uploadDialog);
    for (let i = 0; i < 100 && !directHeaders; i++) await sleep(100);
    assert.equal(directHeaders?.['roxifile-telegram-recipient'], '880013');
    assert.equal(directHeaders?.['roxifile-telegram-session'], '42');
    assert.equal(directHeaders?.['roxifile-telegram-drive'], '97');
    assert.equal(directHeaders?.['roxifile-managed-drive'], undefined);
    await openManualComposer();
    await wait(manualCard + '?.getAttribute("aria-checked")==="false" && ' + manualInput + '.disabled');
    await evaluate(
        `Array.from(document.querySelectorAll('[data-upload-dialog] button')).find(b=>b.textContent.trim()==='Close').click()`,
    );
    await wait('!' + uploadDialog);
    console.log(
        'PASS: Recipient drive needs explicit selection, discloses recipient and resets on close and after a batch.',
    );
    await evaluate(viewButton('All') + '.click()');
    await cdp('Emulation.setDeviceMetricsOverride', { width: 390, height: 844, deviceScaleFactor: 1, mobile: true });
    await chooseLocale({ evaluate, wait }, 'fa');
    await wait('document.querySelector("[data-transfer-history-panel][dir=rtl]")!==null');
    await inspectPersianFont({ cdp, evaluate }, '[data-transfer-history-panel]');
    assert.ok(
        await evaluate(
            'document.querySelector("[data-transfer-history-panel]").getBoundingClientRect().width <= innerWidth',
        ),
    );
    const mobileTransfer = join(tmpdir(), 'roxifile-transfer-ux07-rtl-mobile-' + process.pid + '.png');
    await writeFile(
        mobileTransfer,
        Buffer.from((await cdp('Page.captureScreenshot', { format: 'png' })).data, 'base64'),
    );
    console.log('Transfer RTL mobile screenshot: ' + mobileTransfer);
    assert.equal(failure, undefined);
    assert.deepEqual(runtimeErrors, []);
    console.log(
        'PASS: Chromium TUS transfer details and paginated history, independent speeds and ETAs, retry countdown, guarded browser and server-authorized Telegram manual retry after transient failure, consent-gated deduplicated browser notifications, interrupted PATCH, Chromium offline/online recovery, 507 capacity recovery, current-lease part claims, failed/cancelled outcomes, confirmed-byte receipt, browser download filename, theme contrast, pause/reselection, full Chromium process restart without sessionStorage, wrong-source rejection, verified completion, cache distinction, RTL/mobile.',
    );
} finally {
    ws?.close();
    child?.kill('SIGTERM');
    server.closeAllConnections();
    await new Promise((r) => server.close(r));
    await sleep(250);
    await rm(temp, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
}
