// Real Chromium, real application endpoints and real session/CSRF cookies.
// Spawned exclusively by the disposable PostgreSQL integration test.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { documentCases } from './document-fixture.ts';
import { mediaCases, unsafeText } from './media-fixture.mjs';
import { readFile, mkdir, access } from 'node:fs/promises';
import { join } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';

const root = process.env.ROXI_E2E_ROOT;
const base = process.env.ROXI_E2E_BASE;
assert.match(root, /^\/tmp\/roxifile-crash-[a-zA-Z0-9]+$/);
assert.match(base, /^http:\/\/127\.0\.0\.1:[0-9]+$/);
await access(join(root, 'db/PG_VERSION'));
const profile = join(root, 'browser-profile');
const downloadPath = join(root, 'browser-downloads');
await mkdir(downloadPath);
const child = spawn(
    process.env.CHROMIUM ?? 'chromium',
    [
        '--headless',
        '--disable-gpu',
        '--disable-dev-shm-usage',
        '--no-first-run',
        '--no-default-browser-check',
        '--disable-background-networking',
        '--no-proxy-server',
        '--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1',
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
            if (child.exitCode !== null) throw Error(stderr);
            await sleep(100);
        }
    }
    assert.ok(port);
    const tabs = await (await fetch('http://127.0.0.1:' + port + '/json/list')).json();
    ws = new WebSocket(tabs.find((t) => t.type === 'page').webSocketDebuggerUrl);
    await new Promise((ok, fail) => {
        ws.addEventListener('open', ok, { once: true });
        ws.addEventListener('error', fail, { once: true });
    });
    const pending = new Map(),
        errors = [],
        downloads = [],
        complete = new Set(),
        requests = [],
        externalDocumentRequests = [],
        previewRanges = [];
    let seq = 0;
    ws.addEventListener('message', (e) => {
        const msg = JSON.parse(e.data);
        if (msg.id) {
            const p = pending.get(msg.id);
            pending.delete(msg.id);
            if (msg.error) p?.reject(Error(JSON.stringify(msg.error)));
            else p?.resolve(msg.result);
        }
        if (
            msg.method === 'Network.responseReceived' &&
            msg.params.response.url.startsWith(base + '/') &&
            new URL(msg.params.response.url).pathname.endsWith('/preview') &&
            msg.params.response.status === 206
        )
            previewRanges.push(new URL(msg.params.response.url).pathname);
        if (msg.method === 'Runtime.exceptionThrown')
            errors.push(msg.params.exceptionDetails.exception?.description ?? msg.params.exceptionDetails.text);
        if (msg.method === 'Browser.downloadWillBegin') downloads.push(msg.params);
        if (msg.method === 'Browser.downloadProgress' && msg.params.state === 'completed')
            complete.add(msg.params.guid);
        if (msg.method === 'Network.requestWillBeSent' && msg.params.request.url.includes('invalid.example'))
            externalDocumentRequests.push(msg.params.request.url);
        if (msg.method === 'Network.requestWillBeSent' && msg.params.request.url.startsWith(base + '/'))
            requests.push([msg.params.request.method, new URL(msg.params.request.url).pathname]);
    });
    function cdp(method, params = {}) {
        return new Promise((resolve, reject) => {
            const id = ++seq;
            pending.set(id, { resolve, reject });
            ws.send(JSON.stringify({ id, method, params }));
        });
    }
    async function ev(expression) {
        const r = await cdp('Runtime.evaluate', {
            expression,
            returnByValue: true,
            awaitPromise: true,
            userGesture: true,
        });
        if (r.exceptionDetails) throw Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text);
        return r.result.value;
    }
    async function wait(expression) {
        for (let i = 0; i < 250; i++) {
            // Navigation can discard the current execution context.
            try {
                if (await ev(expression)) return;
            } catch (e) {
                if (!/context|navigat/i.test(String(e))) throw e;
            }
            await sleep(100);
        }
        throw Error(
            'Timed out: ' + expression + '\n' + (await ev('document.body.innerText')) + '\n' + errors.join('\n'),
        );
    }
    async function marker(name) {
        for (let i = 0; i < 250; i++) {
            try {
                await access(join(root, name));
                return;
            } catch {
                await sleep(100);
            }
        }
        throw Error('missing fixture checkpoint ' + name);
    }
    const row = (key) => 'document.querySelector(' + JSON.stringify('tr[data-entry="' + key + '"]') + ')';
    const findRow = (name, kind) =>
        'Array.from(document.querySelectorAll("tr[data-entry]")).find(r=>r.dataset.entry.startsWith(' +
        JSON.stringify(kind + ':') +
        ') && r.cells[1].innerText.includes(' +
        JSON.stringify(name) +
        '))';
    const keyOf = async (name, kind) => {
        const exp = findRow(name, kind);
        await wait('!!' + exp);
        return await ev(exp + '.dataset.entry');
    };
    const buttonExpr = (label, scope = 'document') =>
        'Array.from(' +
        scope +
        '.querySelectorAll("button")).find(b=>b.textContent.trim()===' +
        JSON.stringify(label) +
        ')';
    async function button(label, scope = 'document') {
        if (scope === 'document' && ['Properties', 'Preview', 'Bulk metadata'].includes(label)) {
            const trigger = 'document.querySelector(\'button[aria-label="File tools"]\')';
            await wait(trigger + ' !== null && !' + trigger + '.disabled');
            await ev(trigger + '.click()');
            const item =
                'Array.from(document.querySelectorAll(\'[role="menuitem"]\')).find(item=>item.textContent.trim()===' +
                JSON.stringify(label) +
                ')';
            await wait('!!(' + item + ') && ' + item + '.getAttribute("aria-disabled") !== "true"');
            await ev(item + '.click()');
            return;
        }
        const exp = buttonExpr(label, scope);
        await wait('!!(' + scope + ') && !!' + exp + ' && !' + exp + '.disabled');
        await ev(exp + '.click()');
    }
    async function openGlobalTrash() {
        const link = 'document.querySelector(' + JSON.stringify('aside a[href="/files?trash=1&trash_scope=all"]') + ')';
        await wait('!!' + link);
        await ev(link + '.click()');
    }
    async function input(selector, value) {
        await wait('!!document.querySelector(' + JSON.stringify(selector) + ')');
        await ev(
            '(()=>{const e=document.querySelector(' +
                JSON.stringify(selector) +
                ');Object.getOwnPropertyDescriptor(e instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype,"value").set.call(e,' +
                JSON.stringify(value) +
                ');e.dispatchEvent(new Event("input",{bubbles:true}));})()',
        );
    }
    const clickRow = (key, ctrl = false) =>
        wait(
            '(()=>{const target=' +
                row(key) +
                ';if(!target?.cells[1] || target.closest("table")?.getAttribute("aria-busy")==="true")return false;' +
                'target.cells[1].dispatchEvent(new MouseEvent("click",{bubbles:true,ctrlKey:' +
                ctrl +
                '}));return true;})()',
        );
    const confirm = () => button('Confirm', 'document.querySelector("dialog")');
    const ready = async () =>
        wait('!document.querySelector("dialog[open]") && !document.querySelector("main [aria-busy=true]")');
    async function folder(name) {
        await button('New folder');
        await input('dialog input', name);
        await confirm();
        return await keyOf(name, 'directory');
    }
    async function navigate(path) {
        await cdp('Page.navigate', { url: base + path });
        await wait(
            'location.pathname===' + JSON.stringify(path.split('?')[0]) + ' && !!document.querySelector("main")',
        );
    }
    async function openFolder(key) {
        await ev(row(key) + '.querySelector("a").click()');
        await wait('new URLSearchParams(location.search).get("directory")===' + JSON.stringify(key.split(':')[1]));
        await wait('document.querySelector("h1")?.textContent.trim()==="Files"');
    }
    async function selectOnly(key) {
        await clickRow(key);
        await wait(
            row(key) +
                '?.getAttribute("aria-selected")==="true" && document.querySelectorAll("tr[aria-selected=true]").length===1',
        );
    }
    const dialog = 'document.querySelector("dialog")';
    const propPath = (key) => '/files/' + key.split(':')[1] + '/properties';
    const metaPath = (key) => '/files/' + key.split(':')[1] + '/metadata';
    async function request(path, method = 'GET', body) {
        return ev(
            '(async()=>{const r=await fetch(' +
                JSON.stringify(path) +
                ',{method:' +
                JSON.stringify(method) +
                ',headers:{"Accept":"application/json","Content-Type":"application/json","X-CSRF-TOKEN":document.querySelector(' +
                JSON.stringify('meta[name="csrf-token"]') +
                ').content}' +
                (body === undefined ? '' : ',body:' + JSON.stringify(JSON.stringify(body))) +
                '});return {status:r.status,body:await r.json()};})()',
        );
    }
    async function properties(key) {
        const response = await request(propPath(key));
        assert.equal(response.status, 200);
        return response.body;
    }
    async function openProperties(key) {
        await selectOnly(key);
        await button('Properties');
        await wait('!!' + dialog + '?.querySelector("dl")');
    }
    async function closeProperties() {
        await button('Close', dialog);
        await ready();
    }
    async function saveMetadata() {
        await button('Save metadata', dialog);
        await wait(dialog + '?.innerText.includes("Metadata saved.")');
    }
    const description = 'dialog textarea';
    const tagsInput = 'dialog input[dir="auto"]';
    const customKey = 'dialog input[dir="ltr"]';
    const customValue = 'dialog input:not([dir])';
    const labels = (key) => row(key) + '?.querySelector(' + JSON.stringify('[aria-label="Tags"]') + ')?.innerText';
    async function login() {
        await navigate('/login');
        await input('input[name=email]', process.env.ROXI_E2E_EMAIL);
        await input('input[name=password]', 'password');
        await button('Sign in');
        await wait('location.pathname==="/files" && document.querySelector("h1")?.textContent.trim()==="Files"');
    }
    await cdp('Runtime.enable');
    await cdp('Page.enable');
    await cdp('Page.addScriptToEvaluateOnNewDocument', {
        source: `try { if (localStorage.getItem('roxifile.locale') === null) localStorage.setItem('roxifile.locale', 'en'); } catch {}`,
    });
    await cdp('Network.enable');
    await cdp('Network.setBlockedURLs', { urls: ['https://*', 'http://fonts.*', 'http://localhost:*'] });
    await cdp('Browser.setDownloadBehavior', { behavior: 'allow', downloadPath, eventsEnabled: true });
    await login();
    console.log('E2E: authenticated via actual login form');
    if (process.env.ROXI_E2E_MEDIA === '1') {
        const node = (selector) => 'document.querySelector(' + JSON.stringify('dialog ' + selector) + ')';
        const pixel = (index) => node('canvas') + '?.getContext("2d").getImageData(20,20,1,1).data[' + index + ']';
        for (const media of mediaCases) {
            const key = await keyOf(media.name, 'file');
            await selectOnly(key);
            const before = requests.filter(
                ([method, path]) => method === 'POST' && path.endsWith('/download-status'),
            ).length;
            await button('Preview');
            if (media.kind === 'image') {
                await wait(node('img') + '?.naturalWidth===1 && ' + node('img') + '?.naturalHeight===1');
            } else if (media.kind === 'audio' || media.kind === 'video') {
                if (media.kind === 'video') {
                    await wait(dialog + '?.innerText.includes("Not cached")');
                    assert.equal(
                        requests.filter(([method, path]) => method === 'POST' && path.endsWith('/download-status'))
                            .length,
                        before,
                    );
                    await button('Prepare preview', dialog);
                }
                const m = node(media.kind === 'audio' ? 'audio' : 'video');
                await wait(m + '?.readyState>=2 && ' + m + '.duration>=7.8');
                if (media.kind === 'video') assert.equal(await ev(m + '.videoWidth'), 320);
                await ev(m + '.play()');
                await wait(m + '.currentTime>0.15 && !' + m + '.paused');
                await ev(m + '.pause()');
                await ev(m + '.currentTime=6');
                await wait('!' + m + '.seeking && ' + m + '.readyState>=2 && Math.abs(' + m + '.currentTime-6)<0.2');
                await ev(m + '.play()');
                await wait(m + '.currentTime>6.15 && !' + m + '.paused');
                await ev(m + '.pause()');
                assert.ok(
                    previewRanges.includes('/files/' + key.split(':')[1] + '/preview'),
                    'native range response required',
                );
                if (media.kind === 'video')
                    assert.equal(
                        requests.filter(([method, path]) => method === 'POST' && path.endsWith('/download-status'))
                            .length,
                        before + 1,
                    );
            } else if (media.kind === 'pdf') {
                await wait(
                    node('canvas') +
                        '?.width>0 && !' +
                        node('canvas') +
                        '.parentElement.hidden && ' +
                        pixel(0) +
                        '===255 && ' +
                        pixel(2) +
                        '===0',
                );
                await button('Next page', dialog);
                await wait(
                    '!' + node('canvas') + '.parentElement.hidden && ' + pixel(0) + '===0 && ' + pixel(2) + '===255',
                );
                const width = await ev(node('canvas') + '.width');
                await button('Zoom in', dialog);
                await wait('!' + node('canvas') + '.parentElement.hidden && ' + node('canvas') + '.width>' + width);
                assert.ok(await ev('!' + node('iframe')));
            } else if (media.kind === 'text') {
                await wait(node('pre') + '?.innerText===' + JSON.stringify(unsafeText));
                assert.ok(await ev('window.previewExecuted===undefined && !' + node('pre script')));
            } else if (media.kind === 'invalid-pdf') {
                await wait(
                    dialog + '?.querySelector("[role=alert]")?.innerText.includes("cannot be displayed safely")',
                );
            } else {
                await wait(dialog + '?.querySelector("[role=alert]")?.innerText.includes("Preview unavailable")');
            }
            assert.ok(await ev('!!' + dialog + '?.querySelector("a[download]")'));
            await button('Close', dialog);
            await ready();
            assert.ok(await ev('!document.querySelector("dialog audio,dialog video,dialog canvas")'));
            console.log('MEDIA_E2E:', media.kind, 'passed');
        }
        assert.equal(
            requests.filter(([method, path]) => method === 'POST' && path.endsWith('/download-status')).length,
            1,
        );
        assert.deepEqual(errors, []);
        console.log(
            'MEDIA_E2E: five actual previews, two safe rejections, explicit remote-cache admission, audio/video seek and native ranges passed',
        );
    } else if (process.env.ROXI_E2E_DOCUMENTS === '1') {
        for (const doc of documentCases) {
            const key = await keyOf(doc.name, 'file');
            await selectOnly(key);
            await button('Preview');
            if (doc.expected === null) {
                await wait(
                    dialog + '?.querySelector("[role=alert]")?.innerText.includes("could not be displayed safely")',
                );
                assert.ok(await ev('!' + dialog + '?.querySelector("pre")'));
            } else {
                await wait(dialog + '?.querySelector("pre")?.innerText === ' + JSON.stringify(doc.expected));
                assert.ok(await ev('!document.querySelector("dialog pre script,dialog pre a,dialog iframe")'));
            }
            assert.ok(await ev('!!' + dialog + '?.querySelector("a[download]")'));
            await button('Close', dialog);
            await ready();
        }
        assert.ok(!requests.some(([method, path]) => method === 'POST' && path.endsWith('/download-status')));
        assert.deepEqual(externalDocumentRequests, []);
        assert.deepEqual(errors, []);
        console.log(
            'DOCUMENT_E2E: six document types rendered, nine malformed/unsafe packages rejected through real authenticated downloads',
        );
    } else {
        const a = await folder('Browser uploads');
        const b = await folder('Browser destination');
        await openFolder(a);
        await ev('document.querySelector("aside[aria-label=\\\"Transfer manager\\\"] > button").click()');
        await wait(
            '!!document.querySelector(' +
                JSON.stringify('aside select option[value="' + process.env.ROXI_E2E_SESSION + '"]') +
                ')',
        );
        await ev(
            '(()=>{const s=document.querySelector("aside select");s.value=' +
                JSON.stringify(process.env.ROXI_E2E_SESSION) +
                ';s.dispatchEvent(new Event("change",{bubbles:true}));})()',
        );
        const fileSelector = 'aside input[type=file]:not([webkitdirectory])';
        await wait(
            '!!document.querySelector(' +
                JSON.stringify(fileSelector) +
                ') && !document.querySelector(' +
                JSON.stringify(fileSelector) +
                ').disabled',
        );
        const doc = await cdp('DOM.getDocument');
        const node = await cdp('DOM.querySelector', { nodeId: doc.root.nodeId, selector: fileSelector });
        await cdp('DOM.setFileInputFiles', { nodeId: node.nodeId, files: [join(root, 'browser-source.bin')] });
        await marker('browser-retired');
        await ev('document.querySelector("aside[aria-label=\\\"Transfer manager\\\"] > button").click()');
        await button('Refresh');
        const original = await keyOf('browser-source.bin', 'file');
        assert.ok(requests.some(([m, p]) => m === 'POST' && p === '/tus'));
        assert.ok(requests.some(([m, p]) => m === 'PATCH' && p.startsWith('/tus/')));
        console.log('E2E: browser TUS upload published, verified and retired');
        await button('Prepare download', row(original));
        await wait('!!' + row(original) + '?.querySelector("a[download]")');
        await ev(row(original) + '.querySelector("a[download]").click()');
        for (let i = 0; i < 250 && !downloads.some((d) => complete.has(d.guid)); i++) await sleep(100);
        const saved = downloads.find((d) => complete.has(d.guid));
        assert.ok(saved, 'download did not complete');
        assert.equal(saved.suggestedFilename, 'browser-source.bin');
        assert.deepEqual(
            await readFile(join(downloadPath, saved.suggestedFilename)),
            await readFile(join(root, 'browser-source.bin')),
        );
        console.log('E2E: browser saved exact verified remote-cache bytes');
        // Real properties projection and a competing HTTP write against the open dialog.
        const expectedBytes = await readFile(join(root, 'browser-source.bin'));
        const digest = createHash('sha256').update(expectedBytes).digest('hex');
        await openProperties(original);
        const initial = await properties(original);
        assert.equal(initial.id, original.split(':')[1]);
        assert.equal(initial.name, 'browser-source.bin');
        assert.equal(initial.original_name, initial.name);
        assert.equal(initial.extension, 'bin');
        assert.equal(initial.size_bytes, String(expectedBytes.length));
        assert.equal(initial.sha256, digest);
        assert.equal(initial.mime_type, 'application/octet-stream');
        assert.equal(initial.mime_source, 'unknown');
        assert.equal(initial.provider, 'telegram');
        assert.equal(initial.connection_id, process.env.ROXI_E2E_SESSION);
        assert.equal(initial.connection_kind, 'personal');
        assert.equal(initial.connection_state, 'authorized');
        assert.equal(initial.encryption_status, 'not_managed');
        assert.equal(initial.metadata_revision, '0');
        for (const field of ['created_at_unix', 'updated_at_unix', 'verified_at_unix'])
            assert.match(initial[field], /^\d+$/);
        for (const field of [
            'telegram_account_id',
            'account_id',
            'encrypted_snapshot',
            'file_identifier',
            'spool_key',
            'owner_token',
            'proxy_url',
        ])
            assert.ok(!(field in initial));
        for (const visible of [
            digest,
            initial.size_bytes,
            'application/octet-stream',
            'Not managed by RoxiFile',
            'Authorized (not a live health check)',
        ])
            assert.ok(await ev(dialog + '.innerText.includes(' + JSON.stringify(visible) + ')'));
        await input(description, 'Original description');
        await input(tagsInput, 'notes, فارسی');
        await button('Add field', dialog);
        await input(customKey, 'project');
        await input(customValue, '<script>window.metadataExecuted=true</script>');
        await saveMetadata();
        let snapshot = await properties(original);
        assert.equal(snapshot.metadata_revision, '1');
        assert.deepEqual(snapshot.tags, ['notes', 'فارسی']);
        assert.equal(snapshot.custom_metadata.project, '<script>window.metadataExecuted=true</script>');
        assert.equal(await ev('window.metadataExecuted===undefined'), true);
        // Browser validation counts UTF-8 bytes, not just characters.
        await input(customValue, 'آ'.repeat(129));
        assert.ok(await ev(buttonExpr('Save metadata', dialog) + '.disabled'));
        await input(customValue, 'Local unsaved value');
        const remoteEntries = Object.entries(snapshot.custom_metadata).map(([key, value]) => ({
            key,
            value: key === 'project' ? 'Competing request' : value,
        }));
        const competing = await request(metaPath(original), 'PATCH', { revision: '1', entries: remoteEntries });
        assert.equal(competing.status, 200);
        assert.equal(competing.body.metadata_revision, '2');
        await button('Save metadata', dialog);
        await wait(dialog + '?.innerText.includes("No partial bulk changes")');
        snapshot = await properties(original);
        assert.equal(snapshot.custom_metadata.project, 'Competing request');
        assert.equal(snapshot.metadata_revision, '2');
        await button('Reload properties', dialog);
        await wait('document.querySelector(' + JSON.stringify(customValue) + ')?.value==="Competing request"');
        // A real server-side validation failure cannot change the revision.
        assert.equal(
            (
                await request(metaPath(original), 'PATCH', {
                    revision: '2',
                    entries: [{ key: 'project', value: 'آ'.repeat(129) }],
                })
            ).status,
            422,
        );
        assert.equal((await properties(original)).metadata_revision, '2');
        await closeProperties();
        await wait(labels(original) + '?.includes("فارسی")');
        console.log('METADATA_E2E: projection, validation, competing write, reload and row synchronization passed');

        await selectOnly(original);
        await button('Rename');
        await input('dialog input', 'Renamed browser.bin');
        await confirm();
        await wait(row(original) + '?.cells[1].innerText.includes("Renamed browser.bin")');
        await ready();
        await selectOnly(original);
        await button('Copy');
        await input('dialog input', 'Independent browser copy.bin');
        await button('My files', 'document.querySelector("dialog")');
        await button('Browser destination', 'document.querySelector("dialog")');
        await button('Choose this folder', 'document.querySelector("dialog")');
        await ready();
        await wait('!!' + row(original));
        await selectOnly(original);
        await button('Move');
        await button('My files', 'document.querySelector("dialog")');
        await button('Browser destination', 'document.querySelector("dialog")');
        await button('Choose this folder', 'document.querySelector("dialog")');
        await wait('!' + row(original) + ' && !document.querySelector("dialog[open]")');
        await navigate('/files?directory=' + b.split(':')[1]);
        const copy = await keyOf('Independent browser copy.bin', 'file');
        await wait('!!' + row(original));
        assert.notEqual(copy, original);
        let copied = await properties(copy);
        let unchanged = await properties(original);
        assert.equal(copied.metadata_revision, '0');
        assert.equal(unchanged.metadata_revision, '2');
        assert.equal(unchanged.name, 'Renamed browser.bin');
        assert.equal(copied.original_name, initial.original_name);
        assert.equal(copied.sha256, digest);
        assert.deepEqual(copied.custom_metadata, unchanged.custom_metadata);
        await openProperties(copy);
        await input(description, 'Independent description');
        await input(tagsInput, 'copy-only, فارسی');
        await saveMetadata();
        await closeProperties();
        await wait(labels(copy) + '?.includes("copy-only")');
        assert.ok(await ev(labels(original) + '?.includes("notes")'));
        assert.equal((await properties(original)).custom_metadata.description, 'Original description');
        // No page refresh: the newly saved revision must work in the next bulk edit.
        await selectOnly(original);
        await clickRow(copy, true);
        await button('Bulk metadata');
        await input('dialog input[dir="ltr"]', 'review');
        await input('dialog input:not([dir]):not([type=checkbox])', 'approved');
        await button('Apply metadata', dialog);
        await ready();
        await wait('!!' + row(original) + ' && !!' + row(copy));
        unchanged = await properties(original);
        copied = await properties(copy);
        assert.equal(unchanged.metadata_revision, '3');
        assert.equal(copied.metadata_revision, '2');
        assert.equal(unchanged.custom_metadata.review, 'approved');
        assert.equal(copied.custom_metadata.review, 'approved');
        assert.equal(copied.custom_metadata.description, 'Independent description');
        // Stale selection in the actual bulk dialog: an independent HTTP
        // request changes one row, and the bulk operation must change neither.
        await selectOnly(original);
        await clickRow(copy, true);
        await button('Bulk metadata');
        const changed = await request(metaPath(copy), 'PATCH', {
            revision: copied.metadata_revision,
            entries: Object.entries(copied.custom_metadata).map(([key, value]) => ({
                key,
                value: key === 'review' ? 'external' : value,
            })),
        });
        assert.equal(changed.status, 200);
        await input('dialog input[dir="ltr"]', 'review');
        await input('dialog input:not([dir]):not([type=checkbox])', 'must-not-commit');
        await button('Apply metadata', dialog);
        await wait(dialog + '?.innerText.includes("No partial bulk changes")');
        assert.deepEqual((await properties(original)).custom_metadata, unchanged.custom_metadata);
        assert.equal((await properties(original)).metadata_revision, '3');
        assert.equal((await properties(copy)).custom_metadata.review, 'external');
        await button('Cancel', dialog);
        await button('Refresh');
        await wait('!!' + row(original) + ' && !!' + row(copy));
        await selectOnly(original);
        await clickRow(copy, true);
        await button('Bulk metadata');
        await input('dialog input[dir="ltr"]', 'review');
        await ev('document.querySelector("dialog input[type=checkbox]").click()');
        await button('Apply metadata', dialog);
        await ready();
        await wait('!!' + row(original) + ' && !!' + row(copy));
        unchanged = await properties(original);
        copied = await properties(copy);
        assert.equal(unchanged.metadata_revision, '4');
        assert.equal(copied.metadata_revision, '4');
        assert.ok(!('review' in unchanged.custom_metadata) && !('review' in copied.custom_metadata));
        assert.deepEqual(unchanged.tags, ['notes', 'فارسی']);
        assert.deepEqual(copied.tags, ['copy-only', 'فارسی']);
        assert.equal(copied.custom_metadata.description, 'Independent description');
        console.log('METADATA_E2E: independent copy, immediate bulk set, atomic stale rejection, bulk remove passed');

        await selectOnly(original);
        await clickRow(copy, true);
        await wait('document.querySelectorAll("tr[aria-selected=true]").length===2');
        await button('Move to trash');
        await confirm();
        await wait('!' + row(copy) + ' && !' + row(original) + ' && !document.querySelector("dialog[open]")');
        await openGlobalTrash();
        await wait('location.search.includes("trash_scope=all") && !!' + row(copy) + ' && !!' + row(original));
        assert.ok(await ev(row(original) + '.innerText.includes("/Browser destination")'));
        await openProperties(original);
        assert.equal((await properties(original)).trashed, true);
        assert.ok(await ev('document.querySelector("dialog textarea").disabled'));
        assert.equal(await ev('!!' + buttonExpr('Save metadata', dialog)), false);
        assert.equal((await request(metaPath(original), 'PATCH', { revision: '4', entries: [] })).status, 404);
        await closeProperties();

        await selectOnly(original);
        await clickRow(copy, true);
        await button('Restore');
        await confirm();
        await wait('!' + row(copy) + ' && !' + row(original) + ' && !document.querySelector("dialog[open]")');
        await navigate('/files?directory=' + b.split(':')[1]);
        await wait('!!' + row(copy) + ' && !!' + row(original));
        // Guest/foreign checks happen in the Rust harness while the objects exist.
        await marker('browser-owner-isolation');
        await selectOnly(original);
        await clickRow(copy, true);
        await button('Move to trash');
        await confirm();
        await wait('!' + row(copy) + ' && !' + row(original) + ' && !document.querySelector("dialog[open]")');
        await openGlobalTrash();
        await wait('!!' + row(copy) + ' && !!' + row(original));
        await selectOnly(copy);
        await button('Delete permanently');
        await wait('!!document.querySelector("dialog input")');
        assert.ok(await ev(buttonExpr('Confirm', 'document.querySelector("dialog")') + '.disabled'));
        await input('dialog input', 'PERMANENTLY_DELETE');
        await confirm();
        await wait('!' + row(copy) + ' && !!' + row(original) + ' && !document.querySelector("dialog[open]")');
        assert.ok(await ev('document.body.innerText.includes("Pending provider requests: 0")'));
        await selectOnly(original);
        await button('Delete permanently');
        await input('dialog input', 'PERMANENTLY_DELETE');
        await confirm();
        await wait('!' + row(original) + ' && document.body.innerText.includes("Pending provider requests: 1")');
        await button('Deletion requests');
        await wait('document.body.innerText.includes("Pending provider deletion")');
        await marker('browser-pending');
        assert.deepEqual(errors, []);
        console.log('E2E: rename/copy/move/mixed trash/restore/confirmed purge and deletion receipt passed');
    }
} finally {
    ws?.close();
    child.kill();
    await new Promise((resolve) => {
        if (child.exitCode !== null || child.signalCode !== null) resolve();
        else child.once('exit', resolve);
    });
}
