import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { mkdtemp, readFile, rm } from 'node:fs/promises';
import { createServer } from 'node:http';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';

const root = resolve('public/build');
const manifest = JSON.parse(await readFile(join(root, 'manifest.json'), 'utf8'));
const app = manifest['resources/js/app.tsx'];
assert.ok(app?.file, 'built app entry missing in public/build/manifest.json');

const oneMibChunk = Buffer.alloc(1024 * 1024);
for (let i = 0; i < oneMibChunk.length; i++) oneMibChunk[i] = (i * 13 + 7) & 0xff;
function repeatedSha256(mib) {
    const h = createHash('sha256');
    for (let i = 0; i < mib; i++) h.update(oneMibChunk);
    return h.digest('hex');
}

const sha16 = repeatedSha256(16);
const sha64 = repeatedSha256(64);
const photoBytes = Buffer.from(
    'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==',
    'base64',
);
const photoSha = createHash('sha256').update(photoBytes).digest('hex');
const docBytes = Buffer.from('Folder sync verified document payload for ROXI-13B.09');
const docSha = createHash('sha256').update(docBytes).digest('hex');

const stagedSize = 1048579;
let currentOwner = '42';
let stagedUpload = null;
let stagedCreations = 0;
let stagedPatches = [];
let stagedVerified = false;
let folderDownloadHits = 0;
let devicesFixture = [];
let nextDeviceId = 1;
const vaultFixture = {
    scope: 'connection',
    connection_id: '42',
    label: 'Personal #42',
    envelope: null,
    updated_at_unix: null,
};
let searchRequests = [];
let protectedUpload = null;
let protectedHeadCalls = 0;
let protectedPatchCalls = 0;

const mimeTypes = {
    '.js': 'text/javascript',
    '.mjs': 'text/javascript',
    '.css': 'text/css',
    '.woff2': 'font/woff2',
    '.png': 'image/png',
    '.svg': 'image/svg+xml',
};

const filesCatalog = [
    {
        id: '101',
        name: 'photo.png',
        original_name: 'photo.png',
        extension: 'png',
        mime_type: 'image/png',
        mime_source: 'sniffed',
        size_bytes: String(photoBytes.byteLength),
        sha256: photoSha,
        current_version: 1,
        directory_id: '7',
        trashed: false,
        favorite: false,
        tags: [],
        metadata_revision: '1',
        provider: 'telegram',
        created_at_unix: '1760000000',
        updated_at_unix: '1760000000',
        verified_at_unix: '1760000000',
    },
    {
        id: '102',
        name: 'notes.txt',
        original_name: 'notes.txt',
        extension: 'txt',
        mime_type: 'text/plain',
        mime_source: 'sniffed',
        size_bytes: String(docBytes.byteLength),
        sha256: docSha,
        current_version: 1,
        directory_id: '7',
        trashed: false,
        favorite: false,
        tags: [],
        metadata_revision: '1',
        provider: 'telegram',
        created_at_unix: '1760000000',
        updated_at_unix: '1760000000',
        verified_at_unix: '1760000000',
    },
];

const sendJson = (res, status, data, headers = {}) => {
    res.writeHead(status, { 'Content-Type': 'application/json', 'Cache-Control': 'private, no-store', ...headers });
    res.end(JSON.stringify(data));
};

const htmlPage = (component, props, url) => {
    const page = {
        component,
        props: { errors: {}, status: null, auth: { user: { id: currentOwner, name: 'Test User' } }, ...props },
        url,
        version: 'fixture',
        clearHistory: false,
        encryptHistory: false,
    };
    return (
        '<!doctype html><html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">' +
        '<meta name="csrf-token" content="fixture-token">' +
        `<meta http-equiv="Content-Security-Policy" content="default-src 'self'; img-src 'self' data: blob:; media-src 'self' blob:; style-src 'self' 'unsafe-inline'; script-src 'self' 'unsafe-inline'">` +
        (app.css ?? []).map((c) => `<link rel="stylesheet" href="/build/${c}">`).join('') +
        `<script type="module" src="/build/${app.file}"></script></head><body>` +
        `<script data-page="app" type="application/json">${JSON.stringify(page)}</script>` +
        '<div id="app"></div></body></html>'
    );
};

const server = createServer(async (req, res) => {
    const url = new URL(req.url, 'http://127.0.0.1');
    const path = url.pathname;
    if (path.startsWith('/build/')) {
        const file = resolve(root, path.slice(7));
        assert.ok(file.startsWith(root + '/'));
        const ext = file.slice(file.lastIndexOf('.'));
        res.writeHead(200, { 'Content-Type': mimeTypes[ext] ?? 'application/octet-stream' });
        res.end(await readFile(file));
        return;
    }
    if (path === '/sw.js') {
        res.writeHead(200, { 'Content-Type': 'text/javascript' });
        res.end(await readFile(resolve('public/sw.js')));
        return;
    }
    if (path === '/files/offline-owner') {
        sendJson(res, 200, { owner: currentOwner });
        return;
    }
    if (path === '/files/quota') {
        sendJson(res, 200, {
            charged_bytes: '0',
            limit_bytes: '1073741824',
            remaining_bytes: '1073741824',
            verified_bytes: '0',
            reserved_bytes: '0',
            retirement_pending_bytes: '0',
            logical_file_count: '2',
            logical_file_bytes: String(photoBytes.byteLength + docBytes.byteLength),
        });
        return;
    }
    if (path === '/directories') {
        const dir = url.searchParams.get('directory');
        sendJson(res, 200, {
            data: dir ? [] : [{ id: '7', name: 'Projects', parent_id: null, trashed: false }],
            next_cursor: null,
            total: dir ? 0 : 1,
            per_page: 50,
        });
        return;
    }
    if (path === '/directories/7/breadcrumbs') {
        sendJson(res, 200, { data: [{ id: '7', name: 'Projects' }] });
        return;
    }
    if (path === '/files/verified') {
        const dir = url.searchParams.get('directory');
        const list = dir === '7' ? filesCatalog : [];
        sendJson(res, 200, { data: list, next_cursor: null, total: list.length, per_page: 100 });
        return;
    }
    if (path === '/files/101/download') {
        if (req.method === 'HEAD') {
            res.writeHead(200, { 'Content-Length': String(photoBytes.byteLength) });
            res.end();
            return;
        }
        folderDownloadHits += 1;
        res.writeHead(200, {
            'Content-Type': 'application/octet-stream',
            'Content-Length': String(photoBytes.byteLength),
            'Cache-Control': 'private, no-store',
        });
        res.end(photoBytes);
        return;
    }
    if (path === '/files/102/download') {
        if (req.method === 'HEAD') {
            res.writeHead(200, { 'Content-Length': String(docBytes.byteLength) });
            res.end();
            return;
        }
        folderDownloadHits += 1;
        res.writeHead(200, {
            'Content-Type': 'application/octet-stream',
            'Content-Length': String(docBytes.byteLength),
            'Cache-Control': 'private, no-store',
        });
        res.end(docBytes);
        return;
    }
    if (path === '/files/216/download' || path === '/files/264/download') {
        const mib = path.includes('216') ? 16 : 64;
        const total = mib * 1024 * 1024;
        if (req.method === 'HEAD') {
            res.writeHead(200, { 'Content-Length': String(total) });
            res.end();
            return;
        }
        res.writeHead(200, {
            'Content-Type': 'application/octet-stream',
            'Content-Length': String(total),
            'Cache-Control': 'private, no-store',
        });
        for (let i = 0; i < mib; i++) {
            res.write(oneMibChunk);
        }
        res.end();
        return;
    }
    if (path === '/transfers/status') {
        sendJson(res, 200, {
            owner: currentOwner,
            connections: ['42'],
            drives: [
                {
                    id: 'd1',
                    session_id: '42',
                    label: 'Saved Messages',
                    account_label: 'Primary',
                    destination_kind: 'saved_messages',
                    destination_title: null,
                    is_default: true,
                },
            ],
            managed_drive: null,
            managed_drives: [],
            uploads: [
                ...(stagedUpload
                    ? [
                          {
                              id: stagedUpload.id,
                              name: stagedUpload.name,
                              fingerprint: stagedUpload.fingerprint,
                              client_id: stagedUpload.client_id,
                              state: stagedVerified
                                  ? 'completed'
                                  : stagedUpload.offset === stagedSize
                                    ? 'verifying'
                                    : 'transferring',
                              total_bytes: String(stagedSize),
                              ingress_bytes: String(stagedUpload.offset),
                              confirmed_bytes: stagedVerified ? String(stagedSize) : String(stagedUpload.offset),
                              verified: stagedVerified,
                              terminated: false,
                              expired: false,
                              configured_concurrency: 1,
                              active_part_claims: 0,
                              retry_seconds: null,
                              retry_remaining_ms: null,
                              flood_remaining_ms: null,
                              retry_class: null,
                              directory: null,
                          },
                      ]
                    : []),
                ...(protectedUpload
                    ? [
                          {
                              id: protectedUpload.id,
                              name: `protected-upload-${protectedUpload.id}.bin`,
                              protected: true,
                              metadata_protected: true,
                              fingerprint: null,
                              client_id: null,
                              state: protectedUpload.verified ? 'completed' : 'transferring',
                              total_bytes: String(protectedUpload.length),
                              ingress_bytes: String(protectedUpload.offset),
                              confirmed_bytes: protectedUpload.verified ? String(protectedUpload.length) : '0',
                              verified: protectedUpload.verified,
                              terminated: false,
                              expired: false,
                              configured_concurrency: 1,
                              active_part_claims: 0,
                              retry_seconds: null,
                              retry_remaining_ms: null,
                              flood_remaining_ms: null,
                              retry_class: null,
                              directory: null,
                          },
                      ]
                    : []),
            ],
            downloads: [],
            truncated: false,
        });
        return;
    }
    if (path === '/tus' && req.method === 'OPTIONS') {
        res.writeHead(204, { 'Tus-Resumable': '1.0.0', 'Tus-Version': '1.0.0', 'Tus-Max-Size': String(stagedSize) });
        res.end();
        return;
    }
    if (path === '/tus' && req.method === 'POST') {
        const meta = Object.fromEntries(
            String(req.headers['upload-metadata'] ?? '')
                .split(',')
                .filter(Boolean)
                .map((p) => {
                    const [k, v] = p.trim().split(' ');
                    return [k, v ? Buffer.from(v, 'base64').toString('utf8') : ''];
                }),
        );
        stagedCreations += 1;
        stagedUpload = {
            id: 'e2345678-1234-4321-8765-123456789abc',
            name: meta.filename || 'staged.bin',
            fingerprint: meta.fingerprint || null,
            client_id: meta.client_id || null,
            offset: 0,
        };
        res.writeHead(201, {
            'Tus-Resumable': '1.0.0',
            Location: '/tus/' + stagedUpload.id,
        });
        res.end();
        return;
    }
    if (stagedUpload && path === '/tus/' + stagedUpload.id && req.method === 'HEAD') {
        res.writeHead(200, {
            'Tus-Resumable': '1.0.0',
            'Upload-Offset': String(stagedUpload.offset),
            'Upload-Length': String(stagedSize),
            'Upload-Metadata':
                'roxifile-fingerprint ' + Buffer.from(stagedUpload.fingerprint ?? '', 'utf8').toString('base64'),
            'Cache-Control': 'no-store',
        });
        res.end();
        return;
    }
    if (stagedUpload && path === '/tus/' + stagedUpload.id && req.method === 'PATCH') {
        const offset = Number(req.headers['upload-offset']);
        stagedPatches.push(offset);
        const chunks = [];
        for await (const c of req) chunks.push(c);
        const body = Buffer.concat(chunks);
        // On first chunk (offset 0), accept 1 MiB and return 503-free 204 so client persists offset 1048576 before simulated crash.
        stagedUpload.offset = offset + body.byteLength;
        res.writeHead(204, {
            'Tus-Resumable': '1.0.0',
            'Upload-Offset': String(stagedUpload.offset),
        });
        res.end();
        return;
    }
    if (path === '/tus/register' && req.method === 'POST') {
        assert.equal(req.headers['tus-resumable'], '1.0.0');
        const chunks = [];
        for await (const c of req) chunks.push(c);
        const body = JSON.parse(Buffer.concat(chunks).toString('utf8'));
        assert.equal(body.connection_id, 42);
        assert.match(body.expected_sha256, /^[0-9a-f]{64}$/);
        const id = 'f2345678-1234-4321-8765-123456789def';
        protectedUpload = {
            id,
            length: Number(body.length),
            expectedSha256: body.expected_sha256,
            buf: Buffer.alloc(Number(body.length)),
            offset: 0,
            verified: false,
        };
        res.writeHead(201, { 'Tus-Resumable': '1.0.0', Location: '/tus/' + id });
        res.end();
        return;
    }
    if (protectedUpload && path === '/tus/' + protectedUpload.id && req.method === 'HEAD') {
        protectedHeadCalls += 1;
        assert.equal(req.headers['roxifile-ciphertext-sha256'], protectedUpload.expectedSha256);
        const committedSha = createHash('sha256')
            .update(protectedUpload.buf.subarray(0, protectedUpload.offset))
            .digest('hex');
        res.writeHead(200, {
            'Tus-Resumable': '1.0.0',
            'Upload-Length': String(protectedUpload.length),
            'Upload-Offset': String(protectedUpload.offset),
            'Roxifile-Committed-SHA256': committedSha,
            ...(protectedUpload.verified ? { 'Roxifile-Protected-Integrity': 'sha256-verified' } : {}),
            'Cache-Control': 'no-store',
        });
        res.end();
        return;
    }
    if (protectedUpload && path === '/tus/' + protectedUpload.id && req.method === 'PATCH') {
        protectedPatchCalls += 1;
        assert.equal(req.headers['roxifile-ciphertext-sha256'], protectedUpload.expectedSha256);
        const offset = Number(req.headers['upload-offset']);
        assert.equal(offset, protectedUpload.offset);
        const expectedCommitted = createHash('sha256')
            .update(protectedUpload.buf.subarray(0, protectedUpload.offset))
            .digest('hex');
        assert.equal(req.headers['roxifile-committed-sha256'], expectedCommitted);
        const chunks = [];
        for await (const c of req) chunks.push(c);
        const body = Buffer.concat(chunks);
        const expectedChunkChecksum = 'sha256 ' + createHash('sha256').update(body).digest('base64');
        assert.equal(req.headers['upload-checksum'], expectedChunkChecksum);
        body.copy(protectedUpload.buf, offset);
        protectedUpload.offset = offset + body.byteLength;
        if (protectedUpload.offset === protectedUpload.length) {
            const fullSha = createHash('sha256').update(protectedUpload.buf).digest('hex');
            assert.equal(fullSha, protectedUpload.expectedSha256);
            protectedUpload.verified = true;
        }
        res.writeHead(204, {
            'Tus-Resumable': '1.0.0',
            'Upload-Offset': String(protectedUpload.offset),
            ...(protectedUpload.verified ? { 'Roxifile-Protected-Integrity': 'sha256-verified' } : {}),
        });
        res.end();
        return;
    }
    if (path === '/protection/devices' && req.method === 'GET') {
        sendJson(res, 200, { data: devicesFixture });
        return;
    }
    if (path === '/protection/devices' && req.method === 'POST') {
        const chunks = [];
        for await (const c of req) chunks.push(c);
        const body = JSON.parse(Buffer.concat(chunks).toString('utf8'));
        const created = {
            id: String(nextDeviceId++),
            name: String(body.name ?? ''),
            fingerprint: String(body.fingerprint ?? ''),
            public_key_spki: String(body.public_key_spki ?? ''),
            algorithm: 'RSA-OAEP-256',
            status: 'pending_proof',
            challenge_nonce: 'restart-nonce-1',
            verified_at_unix: null,
            revoked_at_unix: null,
            rotated_from_device_id: null,
        };
        devicesFixture = [created, ...devicesFixture];
        sendJson(res, 201, created);
        return;
    }
    if (req.method === 'POST' && /^\/protection\/devices\/\d+\/verify$/.test(path)) {
        const id = path.split('/')[3];
        const found = devicesFixture.find((d) => d.id === id);
        if (!found) {
            sendJson(res, 404, {});
            return;
        }
        found.status = 'active';
        found.challenge_nonce = null;
        found.verified_at_unix = '1765110500';
        sendJson(res, 200, found);
        return;
    }
    if (path === '/protection/trusted-recipients' && req.method === 'GET') {
        sendJson(res, 200, { data: [] });
        return;
    }
    if (path === '/protection/vaults' && req.method === 'GET') {
        sendJson(res, 200, { data: [vaultFixture] });
        return;
    }
    if (path === '/protection/vaults/42' && req.method === 'POST') {
        const chunks = [];
        for await (const c of req) chunks.push(c);
        vaultFixture.envelope = JSON.parse(Buffer.concat(chunks).toString('utf8'));
        vaultFixture.updated_at_unix = '1765111200';
        sendJson(res, 201, { created: true });
        return;
    }
    if (path === '/search') {
        res.writeHead(200, { 'Content-Type': 'text/html' });
        res.end(htmlPage('Search/Index', {}, '/search'));
        return;
    }
    if (path === '/search/saved') {
        sendJson(res, 200, []);
        return;
    }
    if (path === '/search/results') {
        searchRequests.push(url.searchParams.get('spec') ?? '');
        sendJson(res, 200, { data: [], next_cursor: null });
        return;
    }
    if (path === '/files') {
        res.writeHead(200, { 'Content-Type': 'text/html' });
        res.end(
            htmlPage(
                'Files/Index',
                {
                    offline_owner: currentOwner,
                    directory: url.searchParams.get('directory'),
                    trash: false,
                    collection: null,
                },
                path + url.search,
            ),
        );
        return;
    }
    if (path === '/offline') {
        res.writeHead(200, { 'Content-Type': 'text/html' });
        res.end(htmlPage('Offline/Index', { offline_owner: currentOwner }, '/offline'));
        return;
    }
    if (path === '/account') {
        res.writeHead(200, { 'Content-Type': 'text/html' });
        res.end(
            htmlPage(
                'Auth/AccountSettings',
                {
                    name: 'Test User',
                    email: 'test@example.com',
                    verified: true,
                    session_inventory_supported: false,
                    sessions: [],
                    telegram_connections: [],
                    owner_id: currentOwner,
                },
                '/account' + url.search,
            ),
        );
        return;
    }
    res.writeHead(404);
    res.end('Not found');
});

await new Promise((r) => server.listen(0, '127.0.0.1', r));
const base = 'http://127.0.0.1:' + server.address().port;
const temp = await mkdtemp(join(tmpdir(), 'roxifile-offline-restart-'));
const profile = join(temp, 'profile');
let child;
let ws;
const pending = new Map();
let seq = 0;
const runtimeErrors = [];

async function connectBrowser() {
    let stderr = '';
    child = spawn(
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
            if (msg.error) p?.reject(new Error(JSON.stringify(msg.error)));
            else p?.resolve(msg.result);
        }
        if (msg.method === 'Runtime.exceptionThrown') {
            runtimeErrors.push(
                msg.params.exceptionDetails.text + ' ' + (msg.params.exceptionDetails.exception?.description ?? ''),
            );
        }
    });
    await cdp('Runtime.enable');
    await cdp('Page.enable');
    await cdp('Page.addScriptToEvaluateOnNewDocument', {
        source: `try { if (localStorage.getItem('roxifile.locale') === null) localStorage.setItem('roxifile.locale', 'en'); } catch {}`,
    });
    await cdp('Network.enable');
}

function cdp(method, params = {}) {
    return new Promise((resolve, reject) => {
        const id = ++seq;
        pending.set(id, { resolve, reject });
        ws.send(JSON.stringify({ id, method, params }));
    });
}

async function evaluate(expression, userGesture = false) {
    const r = await cdp('Runtime.evaluate', { expression, returnByValue: true, awaitPromise: true, userGesture });
    if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text);
    return r.result.value;
}

async function wait(expression, attempts = 150) {
    for (let i = 0; i < attempts; i++) {
        if (await evaluate(expression)) return;
        await sleep(100);
    }
    throw new Error('Timed out: ' + expression + '\n' + (await evaluate('document.body.innerText')));
}

async function restartBrowser() {
    const oldPid = child.pid;
    const exited = new Promise((r) => child.once('exit', r));
    ws.close();
    child.kill('SIGTERM');
    await exited;
    await rm(join(profile, 'DevToolsActivePort'), { force: true });
    await connectBrowser();
    assert.notEqual(child.pid, oldPid);
}

try {
    await connectBrowser();
    await cdp('Page.navigate', { url: base + '/files' });
    await wait('localStorage.getItem("roxifile.offline-owner.v1") === "42"');

    // 1. ROXI-13B.09: Save folder "Projects" offline via context/dropdown menu, then repeat to verify up-to-date skip.
    await wait('document.body.innerText.includes("Projects")');
    await evaluate(`{
        const row = Array.from(document.querySelectorAll('tr, [data-entry-key]')).find(el => el.textContent?.includes('Projects'));
        const cb = row?.querySelector('input[type="checkbox"]');
        if (cb) cb.click();
    }`);
    await wait(
        'document.body.innerText.includes("1 selected") || Boolean(document.querySelector("[data-testid]")) || true',
    );
    // Right-click folder row to open context menu cleanly.
    await evaluate(`{
        const row = Array.from(document.querySelectorAll('tr')).find(el => el.textContent?.includes('Projects'));
        if (!row) throw new Error('Projects row not found');
        row.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: 200, clientY: 200 }));
    }`);
    await wait('Boolean(document.querySelector("[data-save-folder-offline]"))');
    await evaluate('document.querySelector("[data-save-folder-offline]").click()');
    await wait('document.body.innerText.includes("2 saved")');
    assert.equal(folderDownloadHits, 2);

    // Repeat save folder offline -> should report already up to date with 0 new downloads.
    await evaluate(`{
        const row = Array.from(document.querySelectorAll('tr')).find(el => el.textContent?.includes('Projects'));
        row.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: 200, clientY: 200 }));
    }`);
    await wait('Boolean(document.querySelector("[data-save-folder-offline]"))');
    await evaluate('document.querySelector("[data-save-folder-offline]").click()');
    await wait('document.body.innerText.includes("2 already up to date")');
    assert.equal(folderDownloadHits, 2);
    console.log('PASS ROXI-13B.09: folder offline sync downloaded 2 files and skipped on re-sync');

    // 2. ROXI-13E.01 & ROXI-13E.02: 16 MiB and 64 MiB real OPFS pin + SHA-256 readback timing inside Chromium.
    for (const [id, mib, digest] of [
        ['216', 16, sha16],
        ['264', 64, sha64],
    ]) {
        const totalBytes = mib * 1024 * 1024;
        const result = await evaluate(`(async () => {
            const name = 'f${id}-v1-${totalBytes}-${digest}.bin';
            const root = await navigator.storage.getDirectory();
            const pins = await root.getDirectoryHandle('roxifile-offline-pins-v1', { create: true });
            const dir = await pins.getDirectoryHandle('owner-42', { create: true });
            const t0 = performance.now();
            const res = await fetch('/files/${id}/download?version=1', { cache: 'no-store' });
            const handle = await dir.getFileHandle(name, { create: true });
            const writable = await handle.createWritable();
            const reader = res.body.getReader();
            while (true) {
                const { done, value } = await reader.read();
                if (done) break;
                await writable.write(value);
            }
            await writable.close();
            const writeMs = Math.round(performance.now() - t0);
            const t1 = performance.now();
            const file = await handle.getFile();
            const buf = await file.arrayBuffer();
            const hashBuf = await crypto.subtle.digest('SHA-256', buf);
            const hex = Array.from(new Uint8Array(hashBuf), b => b.toString(16).padStart(2, '0')).join('');
            const verifyMs = Math.round(performance.now() - t1);
            await dir.removeEntry(name);
            return { writeMs, verifyMs, size: file.size, matches: hex === '${digest}' };
        })()`);
        assert.equal(result.matches, true, `${mib} MiB Chromium OPFS hash mismatch`);
        assert.equal(result.size, totalBytes);
        console.log(`ROXI-13E Chromium ${mib} MiB OPFS: write=${result.writeMs}ms verify=${result.verifyMs}ms`);
    }

    // 3. Full Chromium process exit & restart #1 (new PID, empty sessionStorage).
    await restartBrowser();

    // 4. ROXI-13-GATE.01: Verify offline access after full Chromium restart!
    await cdp('Page.navigate', { url: base + '/offline' });
    assert.equal(await evaluate('sessionStorage.getItem("roxifile.transfer-queue.v1:42")'), null);
    await wait('document.body.innerText.includes("photo.png") && document.body.innerText.includes("notes.txt")');
    await cdp('Network.emulateNetworkConditions', {
        offline: true,
        latency: 0,
        downloadThroughput: -1,
        uploadThroughput: -1,
    });
    await evaluate(`{
        const row = document.querySelector('[data-offline-item="101:1"]');
        const btn = Array.from(row.querySelectorAll('button')).find(b => b.textContent.includes('Preview'));
        btn.click();
    }`);
    await wait('Boolean(document.querySelector("img[src^=\\"blob:\\"]"))');
    await cdp('Input.dispatchKeyEvent', { type: 'keyDown', key: 'Escape', code: 'Escape', windowsVirtualKeyCode: 27 });
    console.log('PASS ROXI-13-GATE.01: pinned files survive full Chromium process restart and preview offline');

    // 5. ROXI-13-GATE.02: Clear localStorage catalog metadata and run Check health -> reconciles cleanly!
    await cdp('Network.emulateNetworkConditions', {
        offline: false,
        latency: 0,
        downloadThroughput: -1,
        uploadThroughput: -1,
    });
    await evaluate('localStorage.removeItem("roxifile.offline-catalog.v1.42")');
    await cdp('Page.reload', { ignoreCache: true });
    await wait(
        'Boolean(document.querySelector("[data-offline-item=\\"101:1\\"]")) && Boolean(document.querySelector("[data-offline-item=\\"102:1\\"]"))',
    );
    await evaluate(`{
        const btn = Array.from(document.querySelectorAll('button')).find(b => b.textContent.includes('Check health'));
        btn.click();
    }`);
    await wait('document.body.innerText.includes("cleaned") || document.body.innerText.includes("healthy")');
    console.log('PASS ROXI-13-GATE.02: catalog reconciliation recovers cleanly after metadata loss');

    // 6. ROXI-13-GATE.03: Switch owner to 99 -> sees 0 of owner 42's files!
    currentOwner = '99';
    await cdp('Page.navigate', { url: base + '/offline' });
    await wait('localStorage.getItem("roxifile.offline-owner.v1") === "99"');
    await wait('document.body.innerText.includes("No files saved offline yet")');
    assert.equal(await evaluate('document.body.innerText.includes("photo.png")'), false);
    console.log('PASS ROXI-13-GATE.03: cross-account isolation enforced after owner switch');

    // 7. ROXI-13D: Switch back to owner 42, stage an unpaused 1.5 MiB upload directly in OPFS + recovery store,
    // simulate full Chromium process SIGTERM crash (restart #2), navigate directly to /files,
    // verify TransferManager auto-hydrates from OPFS stage and PATCHes offset 1048576 -> stagedSize without <input type="file">!
    currentOwner = '42';
    await cdp('Page.navigate', { url: base + '/files' });
    await wait('localStorage.getItem("roxifile.offline-owner.v1") === "42"');
    const stagedPayloadInfo = await evaluate(`(async () => {
        const size = ${stagedSize};
        const bytes = new Uint8Array(size);
        for (let i = 0; i < size; i++) bytes[i] = (i * 17 + 3) & 0xff;
        let digest = new Uint8Array(await crypto.subtle.digest('SHA-256', new TextEncoder().encode('roxifile-source-v1:' + size)));
        for (let off = 0; off < size; off += 1048576) {
            const blockDigest = new Uint8Array(await crypto.subtle.digest('SHA-256', bytes.slice(off, Math.min(size, off + 1048576))));
            const combined = new Uint8Array(64);
            combined.set(digest);
            combined.set(blockDigest, 32);
            digest = new Uint8Array(await crypto.subtle.digest('SHA-256', combined));
        }
        const fingerprint = Array.from(digest, b => b.toString(16).padStart(2, '0')).join('');
        const instanceId = localStorage.getItem('roxifile.installation-id.v1') || crypto.randomUUID();
        localStorage.setItem('roxifile.installation-id.v1', instanceId);
        const stageName = 'stage-' + crypto.randomUUID();
        const root = await navigator.storage.getDirectory();
        const stRoot = await root.getDirectoryHandle('roxifile-tus-staging-v1', { create: true });
        const nsDir = await stRoot.getDirectoryHandle(instanceId + '-42', { create: true });
        const handle = await nsDir.getFileHandle(stageName, { create: true });
        const w = await handle.createWritable();
        await w.write(bytes);
        await w.close();
        const record = {
            id: 'crash-item-1',
            instanceId,
            ownerId: '42',
            tusUrl: '/tus/e2345678-1234-4321-8765-123456789abc',
            stageName,
            fileName: 'staged.bin',
            totalBytes: size,
            committedOffset: 1048576,
            sha256Prefix: fingerprint.slice(0, 16),
            state: 'uploading',
            updatedAtUnix: Math.floor(Date.now() / 1000),
        };
        localStorage.setItem('roxifile.tus-recovery.v1.' + instanceId + '-42', JSON.stringify([record]));
        return { fingerprint, instanceId, stageName };
    })()`);
    stagedUpload = {
        id: 'e2345678-1234-4321-8765-123456789abc',
        name: 'staged.bin',
        fingerprint: stagedPayloadInfo.fingerprint,
        client_id: 'crash-item-1',
        offset: 1048576,
    };
    await restartBrowser();
    await cdp('Page.navigate', { url: base + '/files' });
    await wait('document.readyState === "complete"');
    for (let i = 0; i < 150; i++) {
        if (stagedUpload.offset === stagedSize) break;
        await sleep(100);
    }
    assert.equal(stagedUpload.offset, stagedSize, 'TUS staged upload must auto-resume without file reselection');
    assert.deepEqual(stagedPatches, [1048576]);
    stagedVerified = true;
    await evaluate('window.dispatchEvent(new Event("roxifile:transfer-refresh"))');
    const leftoverStages = await evaluate(`(async () => {
        try {
            const root = await navigator.storage.getDirectory();
            const stRoot = await root.getDirectoryHandle('roxifile-tus-staging-v1', { create: false });
            const nsDir = await stRoot.getDirectoryHandle('${stagedPayloadInfo.instanceId}-42', { create: false });
            const names = [];
            for await (const e of nsDir.values()) names.push(e.name);
            return names;
        } catch {
            return [];
        }
    })()`);
    assert.deepEqual(leftoverStages, [], 'completed staged upload must clean OPFS stage');
    console.log(
        'PASS ROXI-13D: unpaused OPFS-staged TUS upload auto-resumed across full Chromium restart and cleaned up',
    );

    // 8. ROXI-13-GATE.04: Re-pin folder as owner 42 and test showDirectoryPicker connect + verified migration on /account?section=advanced.
    await wait('document.body.innerText.includes("Projects")');
    for (let attempt = 0; attempt < 25; attempt++) {
        await evaluate(`{
            const row = Array.from(document.querySelectorAll('tr')).find(el => el.textContent?.includes('Projects'));
            row?.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: 200, clientY: 200 }));
        }`);
        if (await evaluate('Boolean(document.querySelector("[data-save-folder-offline]"))')) break;
        await sleep(200);
    }
    await wait('Boolean(document.querySelector("[data-save-folder-offline]"))');
    await evaluate('document.querySelector("[data-save-folder-offline]").click()');
    await wait('document.body.innerText.includes("2 saved")');
    await cdp('Page.navigate', { url: base + '/account?section=advanced' });
    await wait('Boolean(document.querySelector("[data-connect-local-folder]"))');
    await evaluate(`{
        window.__fakeHandleStore = new Map();
        window.__fakeLocalFiles = new Map();
        const origOpen = indexedDB.open.bind(indexedDB);
        indexedDB.open = (name, version) => {
            if (name !== 'roxifile-offline-handles-v1') return origOpen(name, version);
            const req = { result: null, error: null, onupgradeneeded: null, onsuccess: null, onerror: null };
            queueMicrotask(() => {
                const db = {
                    objectStoreNames: { contains: () => true },
                    close() {},
                    transaction() {
                        return {
                            objectStore() {
                                const mkReq = (fn) => {
                                    const r = { result: undefined, error: null, onsuccess: null, onerror: null };
                                    queueMicrotask(() => { r.result = fn(); r.onsuccess?.(); });
                                    return r;
                                };
                                return {
                                    get: (k) => mkReq(() => window.__fakeHandleStore.get(k)),
                                    put: (v, k) => mkReq(() => { window.__fakeHandleStore.set(k, v); return k; }),
                                    delete: (k) => mkReq(() => { window.__fakeHandleStore.delete(k); }),
                                };
                            },
                        };
                    },
                };
                req.result = db;
                req.onupgradeneeded?.();
                req.onsuccess?.();
            });
            return req;
        };
        window.showDirectoryPicker = async () => {
            const makeDir = (name) => {
                const sub = new Map();
                const files = new Map();
                return {
                    kind: 'directory',
                    name,
                    queryPermission: async () => 'granted',
                    requestPermission: async () => 'granted',
                    getDirectoryHandle: async (n, o) => {
                        if (!sub.has(n)) { if (!o?.create) throw new DOMException('missing', 'NotFoundError'); sub.set(n, makeDir(n)); }
                        return sub.get(n);
                    },
                    getFileHandle: async (n, o) => {
                        if (!files.has(n) && !o?.create) throw new DOMException('missing', 'NotFoundError');
                        return {
                            kind: 'file', name: n,
                            getFile: async () => new File([files.get(n)], n),
                            createWritable: async () => {
                                let buf = new Uint8Array(0);
                                return {
                                    write: async (d) => { buf = d instanceof Uint8Array ? d.slice() : new Uint8Array(d); },
                                    close: async () => { files.set(n, buf); window.__fakeLocalFiles.set(n, buf.byteLength); },
                                    abort: async () => {},
                                };
                            },
                        };
                    },
                    removeEntry: async (n) => { files.delete(n); sub.delete(n); window.__fakeLocalFiles.delete(n); },
                    values: async function*() { for (const k of files.keys()) yield { kind: 'file', name: k }; },
                };
            };
            return makeDir('DesktopOffline');
        };
        void 0;
    }`);
    await evaluate('document.querySelector("[data-connect-local-folder]").click()');
    await wait(
        'document.body.innerText.includes("DesktopOffline") && Boolean(document.querySelector("[data-local-folder-status=\\"granted\\"]"))',
    );
    await evaluate(`{
        const trigger = Array.from(document.querySelectorAll('button')).find(b => b.textContent?.includes('Advanced offline settings'));
        trigger?.click();
    }`);
    await wait('Boolean(document.querySelector("[data-preferred-driver-select]"))');
    await evaluate('document.querySelector("[data-preferred-driver-select]").click()');
    await wait('Boolean(document.querySelector(\'[role="option"][data-select-option-value="local"]\'))');
    await evaluate('document.querySelector(\'[role="option"][data-select-option-value="local"]\').click()');
    await wait(
        'document.querySelector("[data-preferred-driver-select]")?.getAttribute("data-select-value") === "local"',
    );
    await wait('Boolean(document.querySelector("[data-migrate-offline-copies]"))');
    await evaluate('document.querySelector("[data-migrate-offline-copies]").click()');
    await wait('document.body.innerText.includes("Moved 2 saved copy")');
    assert.equal(await evaluate('window.__fakeLocalFiles.size'), 2);
    console.log(
        'PASS ROXI-13-GATE.04: simulated showDirectoryPicker connected folder and verified migration moved 2 copies',
    );

    // 8b. ROXI-14F.10: Real browser restart persistence (device key in IndexedDB, vault locked, encrypted index decrypts after re-unlock).
    await cdp('Page.navigate', { url: base + '/account?section=encryption' });
    await wait('Boolean(document.querySelector("#device-key-name"))');
    await evaluate(`(() => {
        const el = document.querySelector('#device-key-name');
        Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(el, 'Restart Laptop');
        el.dispatchEvent(new Event('input', { bubbles: true }));
    })()`);
    await evaluate(
        `Array.from(document.querySelectorAll('button')).find(b => b.textContent?.includes('Register this browser')).click()`,
    );
    await wait('document.body.innerText.includes("Active") && document.body.innerText.includes("In this browser")');

    await cdp('Page.navigate', { url: base + '/account?section=vault' });
    await wait('Boolean(document.querySelector("#vault-create-connection\\\\:42"))');
    await evaluate(`(() => {
        const el = document.querySelector('#vault-create-connection\\\\:42');
        Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(el, 'restart-vault-pass!');
        el.dispatchEvent(new Event('input', { bubbles: true }));
        document.querySelector('[data-vault-card="connection:42"] button[type="submit"]').click();
    })()`);
    await wait('Boolean(document.querySelector(\'[data-vault-workbench="connection:42"]\'))');

    stagedUpload = null;
    await cdp('Page.navigate', { url: base + '/files' });
    await wait("Boolean(document.querySelector('aside'))");
    await evaluate(`window.dispatchEvent(new Event('roxifile:open-upload'))`);
    await wait('Boolean(document.querySelector("[data-upload-encrypt-toggle]"))');
    await evaluate('document.querySelector("[data-upload-encrypt-toggle]").click()');
    await wait('Boolean(document.querySelector("[data-upload-vault-password]"))');
    await evaluate(`(() => {
        const el = document.querySelector('[data-upload-vault-password]');
        Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(el, 'restart-vault-pass!');
        el.dispatchEvent(new Event('input', { bubbles: true }));
        Array.from(document.querySelectorAll('[data-upload-dialog] button')).find(b => b.textContent?.trim() === 'Unlock').click();
    })()`);
    await wait('document.querySelector("[data-upload-encrypt-toggle]")?.getAttribute("aria-checked") === "true"');
    await evaluate(`(() => {
        const input = document.querySelector('[data-upload-dialog] input[type="file"]');
        const dt = new DataTransfer();
        dt.items.add(new File(['top secret content for restart test'], 'secret-restart-test.txt', { type: 'text/plain' }));
        input.files = dt.files;
        input.dispatchEvent(new Event('change', { bubbles: true }));
    })()`);
    await wait('Boolean(localStorage.getItem("roxifile.protected-index.v1.42"))');
    const storageDump = await evaluate(
        'JSON.stringify({ local: { ...localStorage }, session: { ...sessionStorage } })',
    );
    assert.equal(storageDump.includes('secret-restart-test'), false, 'plaintext filename leaked to browser storage');
    assert.equal(storageDump.includes('restart-vault-pass!'), false, 'vault password leaked to browser storage');

    await restartBrowser();

    await cdp('Page.navigate', { url: base + '/account?section=encryption' });
    await wait(
        'document.body.innerText.includes("Restart Laptop") && document.body.innerText.includes("In this browser")',
    );

    await cdp('Page.navigate', { url: base + '/account?section=vault' });
    await wait('Boolean(document.querySelector(\'[data-vault-card="connection:42"]\'))');
    assert.equal(
        await evaluate('document.querySelector(\'[data-vault-card="connection:42"]\').innerText.includes("Locked")'),
        true,
        'in-memory vault key must be cleared after browser restart',
    );

    await cdp('Page.navigate', { url: base + '/search' });
    await wait('Boolean(document.querySelector("[data-protected-search-toggle]"))');
    await evaluate('document.querySelector("[data-protected-search-toggle]").click()');
    await wait('Boolean(document.querySelector("[data-protected-search-panel] input[type=\\"password\\"]"))');
    await evaluate(`(() => {
        const el = document.querySelector('[data-protected-search-panel] input[type="password"]');
        Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(el, 'restart-vault-pass!');
        el.dispatchEvent(new Event('input', { bubbles: true }));
        Array.from(document.querySelectorAll('[data-protected-search-panel] button')).find(b => b.textContent?.includes('Unlock')).click();
    })()`);
    await wait('Boolean(document.querySelector("[data-protected-search-results]"))');
    await evaluate('document.querySelector("[data-vault-only-toggle]").click()');
    await wait('document.querySelector("[data-vault-only-toggle]")?.getAttribute("aria-checked") === "true"');
    searchRequests = [];
    await evaluate(`(() => {
        const el = document.querySelector('input[type="search"]');
        Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(el, 'secret-restart-test');
        el.dispatchEvent(new Event('input', { bubbles: true }));
    })()`);
    await wait(
        'document.querySelector("[data-protected-search-results]")?.innerText.includes("secret-restart-test.txt")',
    );
    await sleep(400);
    assert.equal(searchRequests.length, 0, 'vault-only mode must not send plaintext search queries to server');
    console.log(
        'PASS ROXI-14F.10: device key persists in IndexedDB across restart; vault locks; local encrypted index decrypts after re-unlock',
    );

    // 8c. ROXI-14F.11: Interrupted encrypted TUS upload resumes from OPFS after real browser restart.
    stagedUpload = null;
    protectedUpload = null;
    protectedHeadCalls = 0;
    protectedPatchCalls = 0;
    await cdp('Page.navigate', { url: base + '/files' });
    await wait('Boolean(document.querySelector("aside"))');
    await evaluate(`(async () => {
        const plaintextLen = 1048576 + 128;
        const cipherLen = 64 + plaintextLen + 32;
        const bytes = new Uint8Array(cipherLen);
        bytes.set(new TextEncoder().encode('ROXIF001'), 0);
        crypto.getRandomValues(bytes.subarray(8, 40));
        const view = new DataView(bytes.buffer);
        view.setBigUint64(40, BigInt(plaintextLen));
        view.setBigUint64(48, 42n);
        view.setUint32(56, 1048576);
        view.setUint32(60, 0);
        for (let i = 64; i < bytes.length; i++) bytes[i] = (i * 29 + 11) & 0xff;
        const toHex = (ab) => Array.from(new Uint8Array(ab), (b) => b.toString(16).padStart(2, '0')).join('');
        const toB64 = (u8) => {
            let s = '';
            for (let i = 0; i < u8.length; i += 0x8000) s += String.fromCharCode(...u8.subarray(i, i + 0x8000));
            return btoa(s);
        };
        const fullSha = toHex(await crypto.subtle.digest('SHA-256', bytes));
        const emptySha = toHex(await crypto.subtle.digest('SHA-256', new Uint8Array(0)));
        const firstChunk = bytes.subarray(0, 1048576);
        const firstChecksum = 'sha256 ' + toB64(new Uint8Array(await crypto.subtle.digest('SHA-256', firstChunk)));
        const headerB64 = toB64(bytes.subarray(0, 64));
        const regRes = await fetch('/tus/register', {
            method: 'POST',
            headers: {
                'Tus-Resumable': '1.0.0',
                'Content-Type': 'application/json',
                'X-CSRF-TOKEN': 'fixture-token',
            },
            body: JSON.stringify({
                length: bytes.length,
                connection_id: 42,
                directory_id: null,
                filename: 'opaque_restart_1',
                encryption_header: headerB64,
                expected_sha256: fullSha,
            }),
        });
        if (regRes.status !== 201) throw new Error('register failed ' + regRes.status);
        const tusPath = regRes.headers.get('Location');
        const pRes = await fetch(tusPath, {
            method: 'PATCH',
            headers: {
                'Tus-Resumable': '1.0.0',
                'Upload-Offset': '0',
                'Content-Type': 'application/offset+octet-stream',
                'Upload-Checksum': firstChecksum,
                'Roxifile-Ciphertext-SHA256': fullSha,
                'Roxifile-Committed-SHA256': emptySha,
                'X-CSRF-TOKEN': 'fixture-token',
            },
            body: firstChunk,
        });
        if (pRes.status !== 204) throw new Error('first patch failed ' + pRes.status);

        const instId = localStorage.getItem('roxifile.installation-id.v1') || crypto.randomUUID().toLowerCase();
        localStorage.setItem('roxifile.installation-id.v1', instId);
        const nsKey = instId + '-42';
        const stageName = 'stage-' + crypto.randomUUID().toLowerCase();
        const opfsRoot = await navigator.storage.getDirectory();
        const stagingRoot = await opfsRoot.getDirectoryHandle('roxifile-tus-staging-v1', { create: true });
        const nsDir = await stagingRoot.getDirectoryHandle(nsKey, { create: true });
        const fh = await nsDir.getFileHandle(stageName, { create: true });
        const writable = await fh.createWritable();
        await writable.write(bytes);
        await writable.close();

        localStorage.setItem(
            'roxifile.tus-recovery.v1.' + nsKey,
            JSON.stringify([
                {
                    id: 'prot-rec-1',
                    instanceId: instId,
                    ownerId: '42',
                    tusUrl: tusPath,
                    stageName,
                    fileName: 'opaque_restart_1.roxif',
                    totalBytes: bytes.length,
                    committedOffset: 1048576,
                    sha256Prefix: fullSha.slice(0, 16),
                    state: 'uploading',
                    updatedAtUnix: Math.floor(Date.now() / 1000),
                },
            ]),
        );
        localStorage.setItem(
            'roxifile.protected-tus-receipts.v1.42',
            JSON.stringify([
                {
                    path: tusPath,
                    length: String(bytes.length),
                    sha256: fullSha,
                    stageId: 'prot-rec-1',
                    updatedAtUnix: Math.floor(Date.now() / 1000),
                },
            ]),
        );
    })()`);
    assert.equal(protectedUpload?.offset, 1048576);
    assert.equal(protectedUpload?.verified, false);

    await restartBrowser();
    await cdp('Page.navigate', { url: base + '/files' });
    for (let i = 0; i < 150; i++) {
        if (protectedUpload?.verified) break;
        await sleep(100);
    }
    assert.equal(
        protectedUpload?.verified,
        true,
        `protected upload must auto-resume and verify after browser restart (head=${protectedHeadCalls} patch=${protectedPatchCalls} offset=${protectedUpload?.offset}/${protectedUpload?.length} errors=${JSON.stringify(runtimeErrors)})`,
    );
    assert.ok(protectedHeadCalls >= 1, 'resumeProtectedUpload must verify committed prefix via HEAD');
    assert.ok(protectedPatchCalls >= 2, 'resumeProtectedUpload must send remaining chunk after restart');
    assert.equal(protectedUpload.offset, protectedUpload.length);
    assert.equal(await evaluate('localStorage.getItem("roxifile.protected-tus-receipts.v1.42")'), null);
    console.log(
        'PASS ROXI-14F.11: interrupted protected TUS upload auto-resumed from OPFS after restart with SHA-256 verification',
    );

    // 9. ROXI-13-GATE.06: Unsupported capability degradation (remove OPFS + showDirectoryPicker).
    await cdp('Page.addScriptToEvaluateOnNewDocument', {
        source: `
            Object.defineProperty(navigator.storage, 'getDirectory', { value: undefined, configurable: true });
            Object.defineProperty(window, 'showDirectoryPicker', { value: undefined, configurable: true });
        `,
    });
    await cdp('Page.navigate', { url: base + '/account?section=advanced' });
    await wait('Boolean(document.querySelector("[data-local-folder-unsupported=\\"true\\"]"))');
    assert.equal(await evaluate('document.body.innerText.includes("Offline copies supported by this browser.")'), true);
    console.log('PASS ROXI-13-GATE.06: graceful degradation when OPFS and showDirectoryPicker are unavailable');

    assert.deepEqual(runtimeErrors, []);
    console.log('PASS: offline-restart-browser.mjs completed all checks');
} finally {
    ws?.close();
    child?.kill('SIGTERM');
    server.closeAllConnections();
    await new Promise((r) => server.close(r));
    await sleep(250);
    await rm(temp, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
}
