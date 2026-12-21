import assert from 'node:assert/strict';
import { writeFile } from 'node:fs/promises';
import { join } from 'node:path';

export async function chooseLocale({ evaluate, wait }, locale) {
    if (await evaluate('document.documentElement.lang === ' + JSON.stringify(locale))) return;
    await evaluate(`document.querySelector('header [data-preferences="language"]').click()`);
    await wait(`!!document.querySelector('[data-locale-choice="${locale}"]')`);
    await evaluate(`document.querySelector('[data-locale-choice="${locale}"]').click()`);
    await wait('document.documentElement.lang === ' + JSON.stringify(locale));
    await wait(`!document.querySelector('[role="menu"]')`);
}

export async function chooseTheme({ evaluate, wait }, theme) {
    if (
        await evaluate(
            `document.querySelector('header [data-preferences="theme"]').getAttribute('data-theme') === ${JSON.stringify(theme)}`,
        )
    )
        return;
    await evaluate(`document.querySelector('header [data-preferences="theme"]').click()`);
    await wait(`!!document.querySelector('[data-theme-choice="${theme}"]')`);
    await evaluate(`document.querySelector('[data-theme-choice="${theme}"]').click()`);
    await wait(
        `document.querySelector('header [data-preferences="theme"]').getAttribute('data-theme') === ${JSON.stringify(theme)}`,
    );
    await wait(`!document.querySelector('[role="menu"]')`);
}

// Verify the font that rendered the glyphs, including content portalled outside a page.
export async function inspectPersianFont({ cdp, evaluate }, selector) {
    await evaluate('document.fonts.ready.then(() => true)');
    await cdp('DOM.enable');
    await cdp('CSS.enable');
    const { root } = await cdp('DOM.getDocument', { depth: 0 });
    const sampleSelector = await evaluate(`(() => {
        const preferred = document.querySelector(${JSON.stringify(selector)});
        const hasPersian = element => element && Array.from(element.childNodes)
            .some(node => node.nodeType === Node.TEXT_NODE && /[\\u0600-\\u06ff]/.test(node.textContent));
        const candidates = Array.from((preferred || document).querySelectorAll('h1, h2, p, label, button, a, [role="menuitem"], [role="menuitemradio"], span[lang]'));
        const sample = hasPersian(preferred) ? preferred : candidates
            .find(element => element.getClientRects().length && hasPersian(element)) ||
            Array.from(document.querySelectorAll('p, label, button, a')).find(element => element.getClientRects().length && hasPersian(element));
        if (!sample) return null;
        sample.setAttribute('data-persian-font-sample', '');
        return '[data-persian-font-sample]';
    })()`);
    assert.ok(sampleSelector, 'visible Persian font sample: ' + selector);
    const { nodeId } = await cdp('DOM.querySelector', { nodeId: root.nodeId, selector: sampleSelector });
    assert.ok(nodeId, 'font sample exists: ' + selector);
    const { fonts } = await cdp('CSS.getPlatformFontsForNode', { nodeId });
    await evaluate(`document.querySelector('[data-persian-font-sample]').removeAttribute('data-persian-font-sample')`);
    assert.ok(
        fonts.some((font) => font.isCustomFont && font.familyName === 'IRANYekanWeb' && font.glyphCount > 0),
        'IRANYekan Web renders Persian in ' + selector + ': ' + JSON.stringify(fonts),
    );
    return fonts;
}

// A focused accessibility and layout smoke check, not an automated WCAG certification.
export async function inspectUX({ cdp, evaluate, wait, sleep }, name, { locale, theme, width, height }) {
    await cdp('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false });
    await wait('innerWidth===' + width + '&&innerHeight===' + height);
    await chooseLocale({ evaluate, wait }, locale);
    await wait(
        'document.documentElement.lang===' +
            JSON.stringify(locale) +
            '&&document.documentElement.dir===' +
            JSON.stringify(locale === 'fa' ? 'rtl' : 'ltr'),
    );
    await chooseTheme({ evaluate, wait }, theme);
    await wait('document.documentElement.classList.contains("dark")===' + String(theme === 'dark'));
    const fonts = locale === 'fa' ? await inspectPersianFont({ cdp, evaluate }, 'h1') : null;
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
        return {overflow:root.scrollWidth-innerWidth,rootOverflow:content?root.scrollHeight-innerHeight:0,contentOverflow:content?content.scrollWidth-content.clientWidth:0,fit,h1:h1.length,main:mains.length,contrast:{text:ratio('--foreground','--background'),card:ratio('--card-foreground','--card'),popover:ratio('--popover-foreground','--popover'),primary:ratio('--primary-foreground','--primary'),secondary:ratio('--secondary-foreground','--secondary'),muted:ratio('--muted-foreground','--background'),mutedSurface:ratio('--muted-foreground','--muted'),accent:ratio('--accent-foreground','--accent'),danger:ratio('--destructive-foreground','--background'),sidebar:ratio('--sidebar-foreground','--sidebar'),sidebarAccent:ratio('--sidebar-accent-foreground','--sidebar-accent'),ring:ratio('--ring','--background'),input:ratio('--input','--background')}};
    })()`);
    const tag = name + ' ' + locale + ' ' + theme + ' ' + width + 'x' + height;
    assert.ok(
        layout.overflow <= 1 && layout.contentOverflow <= 1,
        tag + ' horizontal overflow ' + JSON.stringify(layout),
    );
    assert.equal(layout.fit, true, tag + ' shell overlap');
    assert.ok(layout.rootOverflow <= 1, tag + ' root scroll outside shell: ' + layout.rootOverflow);
    assert.equal(layout.main, 1, tag + ' main landmark');
    // Existing Files uses contextual title, all other views should expose a single H1.
    assert.ok(layout.h1 <= 1, tag + ' duplicate visible H1');
    for (const k of [
        'text',
        'card',
        'popover',
        'primary',
        'secondary',
        'muted',
        'mutedSurface',
        'accent',
        'danger',
        'sidebar',
        'sidebarAccent',
    ])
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
        fonts,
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
    const workspaceLayouts = new Map();
    for (const [path, name, ready] of [
        [
            '/',
            'welcome',
            'document.querySelector("h1")?.textContent.includes("Your personal cloud")||document.querySelector("h1")?.textContent.includes("ابر شخصی شما")',
        ],
        [
            '/missing-page',
            'error',
            'document.body.innerText.includes("404")&&document.body.innerText.includes("Fixture missing resource")',
        ],
        ['/login', 'login', '!!document.querySelector("#auth-email")'],
        ['/register', 'register', '!!document.querySelector("#auth-name")'],
        ['/forgot-password', 'forgot', '!!document.querySelector("#auth-email")'],
        ['/reset-password/fixture-token', 'reset', '!!document.querySelector("#auth-password_confirmation")'],
        ['/verify-account', 'verify', '!!document.querySelector("main form")'],
        ['/reset-password/expired', 'expired', '!!document.querySelector("main a")'],
        ['/files', 'files', '!!document.querySelector("[data-shell-content] table")'],
        ['/search', 'search', '!!document.querySelector("main input[type=search]")'],
        ['/sharing', 'sharing', '!!document.querySelector("main section")'],
        ['/sharing/workspaces', 'workspaces', '!!document.querySelector("main section")'],
        ['/music', 'music-prod', '!!document.querySelector("main section")'],
        ['/gallery', 'gallery-prod', '!!document.querySelector("main section")'],
        ['/account', 'account', '!!document.querySelector("main form")'],
        ['/admin', 'admin-dashboard', '!!document.querySelector("main table")'],
        ['/admin/users', 'admin', '!!document.querySelector("main section")'],
    ]) {
        await cdp('Page.navigate', { url: base + path });
        await wait('location.pathname===' + JSON.stringify(path) + '&&!!document.body&&(' + ready + ')');
        for (const mode of modes) {
            checks.push(await inspectUX({ cdp, evaluate, wait, sleep }, name, mode));
            const position = await evaluate(`(() => {
                const content = document.querySelector('[data-shell-content]');
                if (!content) return null;
                const frame = content.querySelector('main > .workspace-frame');
                const heading = frame.querySelector('header').getBoundingClientRect();
                const path = document.querySelector('[data-slot="breadcrumb-list"]').getBoundingClientRect();
                const bounds = content.getBoundingClientRect();
                return {
                    left: heading.left,
                    right: heading.right,
                    pathLeft: path.left,
                    pathRight: path.right,
                    topInset: heading.top - bounds.top,
                };
            })()`);
            if (name === 'files') {
                const gap = await evaluate(`document.querySelector('table').parentElement.getBoundingClientRect().top -
                    document.querySelector('main header').getBoundingClientRect().bottom`);
                assert.ok(gap >= 0 && gap <= 8, 'catalog toolbar gap: ' + gap);
                assert.equal(
                    await evaluate(
                        `document.querySelector('main [role="group"][aria-label="Selection actions"], main [role="group"][aria-label="عملیات انتخاب"]') === null`,
                    ),
                    true,
                    'empty selection has no action row',
                );
            }
            if (position) {
                assert.equal(position.left, position.pathLeft, name + ' left breadcrumb alignment');
                assert.equal(position.right, position.pathRight, name + ' right breadcrumb alignment');
                const key = JSON.stringify(mode);
                if (!workspaceLayouts.has(key)) workspaceLayouts.set(key, position);
                assert.deepEqual(position, workspaceLayouts.get(key), name + ' shared workspace spacing');
            }
        }
        await writeFile(
            join(temp, 'ux-audit-' + name + '-fa-dark.png'),
            Buffer.from((await cdp('Page.captureScreenshot', { format: 'png' })).data, 'base64'),
        );
    }
    await cdp('Page.navigate', { url: base + '/account' });
    await wait('!!document.querySelector("main nav")');
    for (const [english, persian] of [
        ['Profile', 'پروفایل'],
        ['Security & sessions', 'امنیت و نشست‌ها'],
        ['Telegram connections', 'اتصالات تلگرام'],
        ['Proxies', 'پروکسی‌ها'],
        ['Encryption & vault', 'رمزنگاری و گاوصندوق'],
        ['Storage & appearance', 'فضا و ظاهر'],
    ]) {
        await evaluate(`Array.from(document.querySelectorAll('main nav button')).find(button =>
            [${JSON.stringify(english)}, ${JSON.stringify(persian)}].some(t => button.textContent.includes(t))).click()`);
        const name = 'account-' + english.toLowerCase().replaceAll(/[^a-z]+/g, '-');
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
    assert.ok(
        await evaluate(
            '["Files","Music","Gallery","فایل‌ها","موسیقی","گالری"].filter(t => Array.from(document.querySelectorAll("header [data-slot=\\"segmented-control-item\\"]")).some(el => el.textContent?.trim() === t)).length === 3',
        ),
        'production workspace switcher exposes Files, Music and Gallery',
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

export async function runMenuUXAudit({ cdp, evaluate, wait, base, temp, sleep }) {
    const checks = [];
    async function key(key, code) {
        await cdp('Input.dispatchKeyEvent', { type: 'rawKeyDown', key, code: key, windowsVirtualKeyCode: code });
        await cdp('Input.dispatchKeyEvent', { type: 'keyUp', key, code: key, windowsVirtualKeyCode: code });
        if (key === 'Escape') await wait('!document.querySelector(\'[role="menu"]\')');
    }
    async function capture(name, selector, contained = false) {
        await wait('!!document.querySelector(' + JSON.stringify(selector) + ')');
        await evaluate(`Promise.all(document.querySelector(${JSON.stringify(selector)}).getAnimations({ subtree: true })
            .filter(animation => animation.effect.getTiming().iterations !== Infinity)
            .map(animation => animation.finished.catch(() => null))).then(() => true)`);
        const fonts = await inspectPersianFont({ cdp, evaluate }, selector);
        if (contained) {
            assert.equal(
                await evaluate(`(() => {
                const element = document.querySelector(${JSON.stringify(selector)});
                const rect = element.getBoundingClientRect();
                return rect.left >= 0 && rect.top >= 0 && rect.right <= innerWidth + 1 && rect.bottom <= innerHeight + 1
                    && element.scrollWidth <= element.clientWidth + 1;
            })()`),
                true,
                name + ' stays inside viewport',
            );
        }
        await writeFile(
            join(temp, 'ux-menu-' + name + '.png'),
            Buffer.from((await cdp('Page.captureScreenshot', { format: 'png' })).data, 'base64'),
        );
        checks.push({ name, fonts });
    }
    async function click(text, scope = 'document') {
        await evaluate(
            `Array.from(${scope}.querySelectorAll('button')).find(button => button.textContent.trim() === ${JSON.stringify(text)}).click()`,
        );
    }
    for (const mode of [
        { locale: 'fa', theme: 'light', width: 390, height: 844 },
        { locale: 'fa', theme: 'dark', width: 1280, height: 800 },
    ]) {
        const suffix = mode.width + '-' + mode.theme;
        await cdp('Page.navigate', { url: base + '/files' });
        await wait('location.pathname === "/files" && !!document.querySelector("tr[data-entry]")');
        await inspectUX({ cdp, evaluate, wait, sleep }, 'file-menus', mode);
        await evaluate(`document.querySelector('header [data-preferences="language"]').click()`);
        await capture('language-' + suffix, '[role="menu"]', true);
        await key('Escape', 27);
        await evaluate(`document.querySelector('header [data-preferences="theme"]').click()`);
        await capture('theme-' + suffix, '[role="menu"]', true);
        await key('Escape', 27);
        await evaluate(`document.querySelector('button[aria-label="ابزارهای فایل"]').click()`);
        await capture('file-tools-' + suffix, '[role="menu"]', true);
        await key('Escape', 27);
        await wait(`document.activeElement?.getAttribute('aria-label') === 'ابزارهای فایل'`);

        await evaluate(
            `Array.from(document.querySelector('tr[data-entry]').querySelectorAll('button')).at(-1).click()`,
        );
        await capture('entry-actions-' + suffix, '[aria-label="عملیات آیتم"]', true);
        await click('بستن', 'document.querySelector(\'[aria-label="عملیات آیتم"]\')');
        await click('پوشه جدید', 'document.querySelector("main header")');
        await capture('new-folder-' + suffix, 'dialog[open]', true);
        await key('Escape', 27);
        await wait('!document.querySelector("dialog[open]")');

        if (mode.width < 1024) {
            await evaluate(`document.querySelector('header button[aria-haspopup="dialog"]').click()`);
            await wait('!!document.querySelector("dialog[open]")');
            await capture('mobile-navigation-' + suffix, 'dialog[open]', true);
        }
        const profileScope = mode.width < 1024 ? 'dialog' : 'aside';
        await evaluate(`document.querySelector('${profileScope} button[aria-label="منوی پروفایل"]').click()`);
        await capture('profile-' + suffix, '[role="menu"]', true);
        await key('Escape', 27);
        if (mode.width < 1024) await key('Escape', 27);

        await cdp('Page.navigate', { url: base + '/search' });
        await wait('location.pathname === "/search" && !!document.querySelector("main input[type=search]")');
        await click('نماهای ذخیره‌شده', 'document.querySelector("main header")');
        await capture('search-panels-' + suffix, 'main label');
        await evaluate(
            `Array.from(document.querySelectorAll('main button')).find(button => button.textContent.includes('فیلترها')).click()`,
        );
        await capture('search-filters-' + suffix, '[role="dialog"]', true);
        await click('انجام شد', 'document.querySelector("[role=dialog]")');
        await wait('!document.querySelector("[role=dialog]")');

        await cdp('Page.navigate', { url: base + '/admin/users' });
        await wait('location.pathname === "/admin/users" && !!document.querySelector("main article")');
        await click('ویرایش', 'document.querySelector("main article")');
        await wait('!!document.querySelector("main form")');
        await capture('admin-edit-' + suffix, 'main form label');
    }
    await writeFile(join(temp, 'ux-menu-review.json'), JSON.stringify(checks, null, 2));
    await cdp('Page.navigate', { url: base + '/files' });
    await wait('location.pathname === "/files" && !!document.querySelector("table")');
    console.log(
        'PASS: ' +
            checks.length +
            ' Persian menu/panel reviews, actual IRANYekan Web glyph rendering, containment and keyboard dismissal. Evidence: ' +
            temp,
    );
}
