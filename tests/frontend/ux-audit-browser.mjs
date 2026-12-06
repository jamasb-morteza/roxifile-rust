import assert from 'node:assert/strict';
import { writeFile } from 'node:fs/promises';
import { join } from 'node:path';

// A focused accessibility and layout smoke check, not an automated WCAG certification.
export async function inspectUX({ cdp, evaluate, wait, sleep }, name, { locale, theme, width, height }) {
    await cdp('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false });
    await wait('innerWidth===' + width + '&&innerHeight===' + height);
    const setTheme =
        '(()=>{const e=Array.from(document.querySelectorAll("select")).find(s=>s.getAttribute("aria-label")==="Appearance"||s.getAttribute("aria-label")==="ظاهر");if(!e)throw Error("Theme control absent");e.value=' +
        JSON.stringify(theme) +
        ';e.dispatchEvent(new Event("change",{bubbles:true}));})()';
    if ((await evaluate('document.documentElement.lang')) !== locale) {
        await evaluate(
            'Array.from(document.querySelectorAll("button")).find(b=>b.textContent.trim()===' +
                JSON.stringify(locale === 'fa' ? 'فارسی' : 'English') +
                ').click()',
        );
    }
    await wait(
        'document.documentElement.lang===' +
            JSON.stringify(locale) +
            '&&document.documentElement.dir===' +
            JSON.stringify(locale === 'fa' ? 'rtl' : 'ltr'),
    );
    await evaluate(setTheme);
    await wait('document.documentElement.classList.contains("dark")===' + String(theme === 'dark'));
    await sleep(60);
    const layout = await evaluate(`(()=>{
        const root=document.documentElement, content=document.querySelector('[data-shell-content]'), player=document.querySelector('[data-player-slot]'), transfers=document.querySelector('[data-transfer-slot]');
        const fit=!(content&&player&&transfers)||(content.getBoundingClientRect().bottom<=player.getBoundingClientRect().top+1&&player.getBoundingClientRect().bottom<=transfers.getBoundingClientRect().top+1&&transfers.getBoundingClientRect().bottom<=innerHeight+1&&content.clientHeight>0);
        const h1=Array.from(document.querySelectorAll('h1')).filter(e=>e.getClientRects().length);
        const mains=Array.from(document.querySelectorAll('main')).filter(e=>e.getClientRects().length);
        const ratio=(a,b)=>{const canvas=document.createElement('canvas');canvas.width=canvas.height=1;const ctx=canvas.getContext('2d',{willReadFrequently:true});const css=getComputedStyle(root);
            function lum(v){ctx.fillStyle=css.getPropertyValue(v).trim();ctx.fillRect(0,0,1,1);const c=Array.from(ctx.getImageData(0,0,1,1).data).slice(0,3).map(n=>n/255).map(n=>n<=.04045?n/12.92:((n+.055)/1.055)**2.4);return c[0]*.2126+c[1]*.7152+c[2]*.0722;}
            const x=lum(a),y=lum(b);return (Math.max(x,y)+.05)/(Math.min(x,y)+.05);
        };
        return {overflow:root.scrollWidth-innerWidth,contentOverflow:content?content.scrollWidth-content.clientWidth:0,fit,h1:h1.length,main:mains.length,contrast:{text:ratio('--foreground','--background'),muted:ratio('--muted-foreground','--background'),danger:ratio('--destructive-foreground','--background'),ring:ratio('--ring','--background'),input:ratio('--input','--background')}};
    })()`);
    const tag = name + ' ' + locale + ' ' + theme + ' ' + width + 'x' + height;
    assert.ok(
        layout.overflow <= 1 && layout.contentOverflow <= 1,
        tag + ' horizontal overflow ' + JSON.stringify(layout),
    );
    assert.equal(layout.fit, true, tag + ' shell overlap');
    assert.equal(layout.main, 1, tag + ' main landmark');
    // Existing Files uses contextual title, all other views should expose a single H1.
    assert.ok(layout.h1 <= 1, tag + ' duplicate visible H1');
    for (const k of ['text', 'muted', 'danger'])
        assert.ok(layout.contrast[k] >= 4.5, tag + ' contrast ' + k + ' ' + layout.contrast[k]);
    for (const k of ['ring', 'input'])
        assert.ok(layout.contrast[k] >= 3, tag + ' contrast ' + k + ' ' + layout.contrast[k]);
    const ax = await cdp('Accessibility.getFullAXTree');
    const controlRoles = new Set([
        'button',
        'link',
        'textbox',
        'searchbox',
        'combobox',
        'checkbox',
        'slider',
        'spinbutton',
        'radio',
        'switch',
    ]);
    const unnamed = ax.nodes.filter(
        (n) =>
            !n.ignored &&
            controlRoles.has(n.role?.value) &&
            !String(n.name?.value ?? '').trim() &&
            n.properties?.some((p) => p.name === 'focusable' && p.value?.value === true),
    );
    if (unnamed.length) {
        const nodes = [];
        for (const n of unnamed) {
            if (n.backendDOMNodeId) {
                try {
                    const d = await cdp('DOM.describeNode', { backendNodeId: n.backendDOMNodeId });
                    nodes.push({ role: n.role.value, tag: d.node.nodeName, attrs: d.node.attributes });
                } catch {
                    nodes.push({ role: n.role.value });
                }
            } else nodes.push({ role: n.role.value });
        }
        throw Error(tag + ' unnamed focusable controls: ' + JSON.stringify(nodes));
    }
    return {
        name,
        locale,
        theme,
        width,
        height,
        layout,
        focusable: ax.nodes.filter(
            (n) => !n.ignored && n.properties?.some((p) => p.name === 'focusable' && p.value?.value === true),
        ).length,
    };
}
export async function runProductionUXAudit({ cdp, evaluate, wait, base, temp, sleep }) {
    const checks = [];
    const modes = [
        { locale: 'en', theme: 'light', width: 1280, height: 800 },
        { locale: 'en', theme: 'dark', width: 320, height: 568 },
        { locale: 'fa', theme: 'light', width: 390, height: 844 },
        { locale: 'fa', theme: 'dark', width: 1280, height: 800 },
    ];
    for (const [path, name, ready] of [
        [
            '/',
            'welcome',
            'document.querySelector("h1")?.textContent.includes("Your files")||document.querySelector("h1")?.textContent.includes("فایل‌های شما")',
        ],
        [
            '/missing-page',
            'error',
            'document.body.innerText.includes("404")&&document.body.innerText.includes("Fixture missing resource")',
        ],
        ['/login', 'login', '!!document.querySelector("#auth-email")'],
        ['/files', 'files', '!!document.querySelector("[data-shell-content] table")'],
        ['/search', 'search', '!!document.querySelector("main input[type=search]")'],
        ['/account', 'account', '!!document.querySelector("main form")'],
    ]) {
        await cdp('Page.navigate', { url: base + path });
        await wait('location.pathname===' + JSON.stringify(path) + '&&(' + ready + ')');
        for (const mode of modes) checks.push(await inspectUX({ cdp, evaluate, wait, sleep }, name, mode));
        await writeFile(
            join(temp, 'ux-audit-' + name + '-fa-dark.png'),
            Buffer.from((await cdp('Page.captureScreenshot', { format: 'png' })).data, 'base64'),
        );
    }
    // Real keyboard focus order: first Tab reveals the skip link and Enter moves focus.
    await cdp('Page.navigate', { url: base + '/files' });
    await wait('!!document.querySelector("a[href=\\\"#shell-content\\\"]")');
    await evaluate('document.activeElement?.blur()');
    await cdp('Input.dispatchKeyEvent', { type: 'rawKeyDown', key: 'Tab', code: 'Tab', windowsVirtualKeyCode: 9 });
    await cdp('Input.dispatchKeyEvent', { type: 'keyUp', key: 'Tab', code: 'Tab', windowsVirtualKeyCode: 9 });
    await wait('document.activeElement?.getAttribute("href")==="#shell-content"');
    assert.equal(await evaluate('getComputedStyle(document.activeElement).outlineStyle'), 'solid');
    await cdp('Input.dispatchKeyEvent', { type: 'rawKeyDown', key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13 });
    await cdp('Input.dispatchKeyEvent', { type: 'keyUp', key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13 });
    await wait('document.activeElement?.id==="shell-content"');
    assert.equal(
        await evaluate('document.querySelectorAll("header select").length'),
        1,
        'production only Files workspace',
    );
    await writeFile(join(temp, 'ux-audit-production.json'), JSON.stringify(checks, null, 2));
    console.log(
        'PASS: ' +
            checks.length +
            ' production UX combinations, sampled semantic-token contrast, accessible focusable control names, main landmarks, 320px layout, RTL, keyboard skip-to-content. Evidence: ' +
            temp +
            '/ux-audit-production.json',
    );
}

export async function runDesignUXAudit({ cdp, evaluate, wait, base, evidence, sleep }) {
    const checks = [];
    const modes = [
        { locale: 'en', theme: 'light', width: 1280, height: 800 },
        { locale: 'en', theme: 'dark', width: 320, height: 568 },
        { locale: 'fa', theme: 'light', width: 390, height: 844 },
        { locale: 'fa', theme: 'dark', width: 1280, height: 800 },
    ];
    for (const [path, name, ready] of [
        ['/music', 'music', '!!document.querySelector("[data-music-track]")'],
        ['/gallery', 'gallery', '!!document.querySelector("[data-gallery-asset]")'],
        ['/gallery?view=albums', 'albums', '!!document.querySelector("[data-gallery-album]")'],
        ['/sharing', 'sharing', '!!document.querySelector("[data-share-id]")'],
        ['/sharing?view=requests', 'requests', '!!document.querySelector("[data-request-id]")'],
        ['/workspaces?id=team', 'workspace', '!!document.querySelector("[data-workspace-panel] h1")'],
    ]) {
        await cdp('Page.navigate', { url: base + path });
        await wait('location.pathname+location.search===' + JSON.stringify(path) + '&&(' + ready + ')');
        for (const mode of modes) checks.push(await inspectUX({ cdp, evaluate, wait, sleep }, name, mode));
        await writeFile(
            join(evidence, 'ux-audit-' + name + '-fa-dark.png'),
            Buffer.from((await cdp('Page.captureScreenshot', { format: 'png' })).data, 'base64'),
        );
    }
    await writeFile(join(evidence, 'ux-audit-design.json'), JSON.stringify(checks, null, 2));
    console.log(
        'PASS: ' +
            checks.length +
            ' isolated design UX combinations, sampled contrast, named focusable controls, layout and RTL. Evidence: ' +
            evidence +
            '/ux-audit-design.json',
    );
}
